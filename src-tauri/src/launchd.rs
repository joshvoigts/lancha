//! Everything that talks to launchd.
//!
//! Each scan merges two independent sources of truth:
//!
//! * the plist directories, which say what *could* run, and
//! * `launchctl`, which says what *is* loaded and running.
//!
//! Nothing is cached between scans, so the table can never drift from reality.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

const LAUNCHCTL: &str = "/bin/launchctl";

/// A single job, as the table displays it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub label: String,
    /// Absolute path of the plist on disk.
    pub path: String,
    /// Which directory the plist came from.
    pub scope: &'static str,
    /// The launchd domain the plist belongs to: `gui/<uid>` or `system`.
    pub domain: String,
    pub pid: Option<u32>,
    pub last_exit: Option<i32>,
    /// Present in launchd's view of the domain, i.e. bootstrapped.
    pub loaded: bool,
    /// Marked disabled in launchd's overrides database.
    pub disabled: bool,
}

/// A plist directory together with the domain its jobs live in.
struct Scope {
    slug: &'static str,
    dir: PathBuf,
    domain: String,
}

fn scopes() -> Vec<Scope> {
    let home = std::env::var("HOME").unwrap_or_default();
    let gui = format!("gui/{}", unsafe { libc::getuid() });

    vec![
        Scope {
            slug: "user-agent",
            dir: PathBuf::from(home).join("Library/LaunchAgents"),
            domain: gui.clone(),
        },
        Scope {
            slug: "global-agent",
            dir: PathBuf::from("/Library/LaunchAgents"),
            domain: gui.clone(),
        },
        // Agents shipped by the system still run once per logged-in user.
        Scope {
            slug: "system-agent",
            dir: PathBuf::from("/System/Library/LaunchAgents"),
            domain: gui,
        },
        Scope {
            slug: "global-daemon",
            dir: PathBuf::from("/Library/LaunchDaemons"),
            domain: "system".to_string(),
        },
        Scope {
            slug: "system-daemon",
            dir: PathBuf::from("/System/Library/LaunchDaemons"),
            domain: "system".to_string(),
        },
    ]
}

fn domains() -> Vec<String> {
    let mut seen = HashSet::new();
    scopes()
        .into_iter()
        .map(|scope| scope.domain)
        .filter(|domain| seen.insert(domain.clone()))
        .collect()
}

/// Read every plist and merge in what launchctl knows about it.
pub fn scan() -> Vec<Job> {
    let statuses = statuses();
    let disabled = disabled_services();
    let mut jobs = Vec::new();

    for scope in scopes() {
        let Ok(entries) = std::fs::read_dir(&scope.dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("plist") {
                continue;
            }
            let Some(label) = label_of(&path) else {
                continue;
            };

            let status = statuses.get(&label).copied().unwrap_or_default();
            jobs.push(Job {
                disabled: disabled
                    .get(&scope.domain)
                    .is_some_and(|set| set.contains(&label)),
                loaded: status.loaded,
                pid: status.pid,
                last_exit: status.last_exit,
                path: path.to_string_lossy().into_owned(),
                scope: scope.slug,
                domain: scope.domain.clone(),
                label,
            });
        }
    }

    jobs.sort_by_cached_key(|job| job.label.to_lowercase());
    jobs
}

/// The plist's `Label`, or the file name for plists we cannot parse.
fn label_of(path: &Path) -> Option<String> {
    let label = plist::Value::from_file(path)
        .ok()
        .as_ref()
        .and_then(|value| value.as_dictionary())
        .and_then(|dict| dict.get("Label"))
        .and_then(|value| value.as_string())
        .map(str::to_owned);

    label.or_else(|| path.file_stem()?.to_str().map(str::to_owned))
}

#[derive(Debug, Default, Clone, Copy)]
struct Status {
    loaded: bool,
    pid: Option<u32>,
    last_exit: Option<i32>,
}

/// Live state for both domains, keyed by label.
fn statuses() -> HashMap<String, Status> {
    let mut statuses = HashMap::new();

    // `launchctl list` covers the caller's own (gui) domain.
    if let Ok(output) = Command::new(LAUNCHCTL).arg("list").output() {
        parse_list(&String::from_utf8_lossy(&output.stdout), &mut statuses);
    }

    // The system domain needs `print system`; it is readable without root.
    if let Ok(output) = Command::new(LAUNCHCTL).args(["print", "system"]).output() {
        if output.status.success() {
            parse_print(&String::from_utf8_lossy(&output.stdout), &mut statuses);
        }
    }

    statuses
}

/// `launchctl list` prints `PID<TAB>Status<TAB>Label`, with `-` for no PID.
fn parse_list(text: &str, statuses: &mut HashMap<String, Status>) {
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        let (Some(pid), Some(code), Some(label), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            continue;
        };
        if pid == "PID" {
            continue;
        }

        statuses.insert(
            label.to_owned(),
            Status {
                loaded: true,
                pid: pid.parse().ok(),
                last_exit: code.parse().ok(),
            },
        );
    }
}

/// `launchctl print <domain>` lists `PID<TAB>Label` inside its `services` block.
/// Services with state print a nested block instead; we only need the flat lines.
fn parse_print(text: &str, statuses: &mut HashMap<String, Status>) {
    let mut inside = false;
    let mut depth = 0usize;

    for line in text.lines() {
        let line = line.trim();

        if !inside {
            inside = line.starts_with("services = {");
            continue;
        }
        if line == "}" {
            if depth == 0 {
                break;
            }
            depth -= 1;
            continue;
        }
        if line.ends_with('{') {
            depth += 1;
            continue;
        }

        let fields: Vec<&str> = line.split_whitespace().collect();
        let Some(label) = fields.last() else {
            continue;
        };
        let pid = fields[0];
        if pid != "-" && pid.parse::<u32>().is_err() {
            continue;
        }

        statuses.entry(label.trim_matches('"').to_owned()).or_insert(Status {
            loaded: true,
            pid: pid.parse().ok(),
            last_exit: if fields.len() == 3 {
                fields[1].parse().ok()
            } else {
                None
            },
        });
    }
}

/// Labels launchd refuses to bootstrap, per domain.
fn disabled_services() -> HashMap<String, HashSet<String>> {
    let mut disabled = HashMap::new();

    for domain in domains() {
        let Ok(output) = Command::new(LAUNCHCTL)
            .args(["print-disabled", domain.as_str()])
            .output()
        else {
            continue;
        };
        if output.status.success() {
            disabled.insert(domain, parse_disabled(&String::from_utf8_lossy(&output.stdout)));
        }
    }

    disabled
}

/// `launchctl print-disabled` prints `"label" => disabled` per service.
fn parse_disabled(text: &str) -> HashSet<String> {
    text.lines()
        .filter_map(|line| {
            let (label, state) = line.split_once("=>")?;
            (state.trim() == "disabled").then(|| label.trim().trim_matches('"').to_owned())
        })
        .collect()
}

/// Run one of the verbs the UI exposes.
pub fn action(action: &str, path: &str, label: &str, domain: &str) -> Result<String, String> {
    if action == "reveal" {
        Command::new("/usr/bin/open")
            .args(["-R", path])
            .output()
            .map_err(|error| error.to_string())?;
        return Ok(String::new());
    }

    let service = format!("{domain}/{label}");
    let args: Vec<&str> = match action {
        "load" => vec!["bootstrap", domain, path],
        "unload" => vec!["bootout", domain, path],
        "start" => vec!["kickstart", service.as_str()],
        "stop" => vec!["kill", "SIGTERM", service.as_str()],
        "restart" => vec!["kickstart", "-k", service.as_str()],
        "enable" => vec!["enable", service.as_str()],
        "disable" => vec!["disable", service.as_str()],
        other => return Err(format!("unknown action `{other}`")),
    };

    launchctl(&args, domain == "system")
}

/// Try as the current user first; escalate only when launchd says we may not.
fn launchctl(args: &[&str], privileged: bool) -> Result<String, String> {
    let output = Command::new(LAUNCHCTL)
        .args(args)
        .output()
        .map_err(|error| error.to_string())?;

    if output.status.success() {
        return Ok(trimmed(&output.stdout));
    }

    let error = trimmed(&output.stderr);
    let error = if error.is_empty() {
        trimmed(&output.stdout)
    } else {
        error
    };

    if privileged && needs_root(&error) {
        return escalate(args);
    }

    Err(error)
}

fn needs_root(error: &str) -> bool {
    let error = error.to_lowercase();
    ["permission", "not permitted", "denied"]
        .iter()
        .any(|needle| error.contains(needle))
}

/// Re-run through AppleScript so macOS shows its standard password prompt.
fn escalate(args: &[&str]) -> Result<String, String> {
    let command = std::iter::once(LAUNCHCTL)
        .chain(args.iter().copied())
        .map(shell_quote)
        .collect::<Vec<_>>()
        .join(" ");
    let script = format!(
        "do shell script \"{}\" with administrator privileges",
        apple_quote(&command)
    );

    let output = Command::new("/usr/bin/osascript")
        .args(["-e", script.as_str()])
        .output()
        .map_err(|error| error.to_string())?;

    if output.status.success() {
        Ok(trimmed(&output.stdout))
    } else {
        Err(trimmed(&output.stderr))
    }
}

fn shell_quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

fn apple_quote(script: &str) -> String {
    script.replace('\\', r"\\").replace('"', "\\\"")
}

fn trimmed(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pid_and_exit_status_from_list() {
        let text = "PID\tStatus\tLabel\n\
                    -\t0\tcom.example.idle\n\
                    1234\t78\tcom.example.running\n";
        let mut statuses = HashMap::new();
        parse_list(text, &mut statuses);

        assert_eq!(statuses.len(), 2);
        let idle = statuses["com.example.idle"];
        assert!(idle.loaded);
        assert_eq!(idle.pid, None);
        assert_eq!(idle.last_exit, Some(0));

        let running = statuses["com.example.running"];
        assert_eq!(running.pid, Some(1234));
        assert_eq!(running.last_exit, Some(78));
    }

    #[test]
    fn reads_services_out_of_print_output() {
        let text = "\
system = {
\ttype = system
\tservices = {
\t\t-\tcom.example.idle
\t\t235\tcom.example.running
\t\t\"com.example.nested\" = {
\t\t\tactive count = 0
\t\t}
\t}
\tother = 1
}
";
        let mut statuses = HashMap::new();
        parse_print(text, &mut statuses);

        assert_eq!(statuses["com.example.idle"].pid, None);
        assert_eq!(statuses["com.example.running"].pid, Some(235));
        assert!(statuses["com.example.running"].loaded);
        // Entries printed as nested blocks are skipped rather than guessed at.
        assert!(!statuses.contains_key("com.example.nested"));
    }

    #[test]
    fn print_does_not_override_list() {
        let mut statuses = HashMap::new();
        parse_list(
            "PID\tStatus\tLabel\n42\t0\tcom.example.agent\n",
            &mut statuses,
        );
        parse_print(
            "system = {\n\tservices = {\n\t\t7\tcom.example.agent\n\t}\n}\n",
            &mut statuses,
        );

        assert_eq!(statuses["com.example.agent"].pid, Some(42));
    }

    #[test]
    fn reads_disabled_overrides() {
        let text = "\
disabled services = {
\t\"com.example.off\" => disabled
\t\"com.example.on\" => enabled
}
";
        let disabled = parse_disabled(text);

        assert!(disabled.contains("com.example.off"));
        assert!(!disabled.contains("com.example.on"));
    }

    #[test]
    fn only_privilege_errors_escalate() {
        assert!(needs_root("Bootstrap failed: 1: Operation not permitted"));
        assert!(needs_root("Permission denied"));
        assert!(!needs_root("Could not find service \"com.example.nope\""));
    }

    #[test]
    fn quotes_a_command_for_applescript() {
        let quoted = std::iter::once(LAUNCHCTL)
            .chain(["bootstrap", "system", "/Library/LaunchDaemons/a b.plist"])
            .map(shell_quote)
            .collect::<Vec<_>>()
            .join(" ");

        assert_eq!(
            quoted,
            "'/bin/launchctl' 'bootstrap' 'system' '/Library/LaunchDaemons/a b.plist'"
        );
        assert_eq!(apple_quote("a \\\"b"), "a \\\\\\\"b");
    }

    #[test]
    fn finds_user_agents_in_the_gui_domain() {
        let scopes = scopes();
        let user = scopes.iter().find(|s| s.slug == "user-agent").unwrap();
        let daemon = scopes.iter().find(|s| s.slug == "global-daemon").unwrap();

        assert!(user.domain.starts_with("gui/"));
        assert_eq!(daemon.domain, "system");
    }
}