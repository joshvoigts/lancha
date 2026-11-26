//! Everything that talks to launchd.
//!
//! Each scan merges two independent sources of truth:
//!
//! * the plist directories, which say what *could* run, and
//! * `launchctl`, which says what *is* loaded and running.
//!
//! Nothing is cached between scans, so the table can never drift from reality.

use plist::{Dictionary, Value};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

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

/// One scan's worth of data.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub jobs: Vec<Job>,
    /// Label prefix of jobs this user created, e.g. `com.example.`
    pub owned_prefix: String,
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

/// The login name, resolved once, used to spot jobs the user created.
static USERNAME: LazyLock<String> = LazyLock::new(|| {
    let whoami = Command::new("/usr/bin/whoami")
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|name| !name.is_empty());

    whoami.unwrap_or_else(|| std::env::var("USER").unwrap_or_default())
});

/// Reverse-DNS prefix the user's own jobs are expected to share.
pub fn owned_prefix() -> String {
    prefix_for(&USERNAME)
}

fn prefix_for(user: &str) -> String {
    format!("com.{user}.")
}

/// Read every plist and merge in what launchctl knows about it.
pub fn scan() -> Snapshot {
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
    Snapshot {
        jobs,
        owned_prefix: owned_prefix(),
    }
}

/// The plist's `Label`, or the file name for plists we cannot parse.
fn label_of(path: &Path) -> Option<String> {
    let label = Value::from_file(path)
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
        let (Some(pid), Some(code), Some(label), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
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

        statuses
            .entry(label.trim_matches('"').to_owned())
            .or_insert(Status {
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
            disabled.insert(
                domain,
                parse_disabled(&String::from_utf8_lossy(&output.stdout)),
            );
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
    // File verbs, not launchctl ones.
    if action == "reveal" || action == "edit" {
        let mut open = Command::new("/usr/bin/open");
        if action == "reveal" {
            open.arg("-R");
        }
        open.arg(path).output().map_err(|error| error.to_string())?;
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

// Reading and writing plists

/// The subset of a plist the form edits. Every other key in the file is left
/// alone on save, so hand-written plists survive a round trip.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    /// Existing plist; empty when the job is new.
    pub path: String,
    /// Where a new plist goes: `user-agent`, `global-agent` or `global-daemon`.
    pub scope: String,
    pub label: String,
    pub program: String,
    pub arguments: Vec<String>,
    pub working_directory: String,
    pub run_at_load: bool,
    pub keep_alive: bool,
    pub start_interval: Option<u64>,
    pub stdout_path: String,
    pub stderr_path: String,
}

const MANAGED: [&str; 9] = [
    "Label",
    "Program",
    "ProgramArguments",
    "RunAtLoad",
    "KeepAlive",
    "StartInterval",
    "WorkingDirectory",
    "StandardOutPath",
    "StandardErrorPath",
];

/// Fill a draft from a plist on disk.
pub fn read_job(path: &str) -> Result<Draft, String> {
    let value = Value::from_file(path).map_err(|error| error.to_string())?;
    let dict = value
        .as_dictionary()
        .ok_or_else(|| format!("{path} is not a plist dictionary"))?;
    let scope = scope_for_path(Path::new(path)).map_or("user-agent", |scope| scope.slug);

    // `ProgramArguments[0]` is argv[0], so it is the executable when `Program`
    // is absent — never an argument. Everything after it is a real argument.
    let (program, arguments) = program_and_arguments(dict);

    Ok(Draft {
        path: path.to_string(),
        scope: scope.to_string(),
        label: text(dict, "Label"),
        program,
        arguments,
        working_directory: text(dict, "WorkingDirectory"),
        run_at_load: flag(dict, "RunAtLoad"),
        keep_alive: flag(dict, "KeepAlive"),
        start_interval: dict
            .get("StartInterval")
            .and_then(|value| value.as_unsigned_integer()),
        stdout_path: text(dict, "StandardOutPath"),
        stderr_path: text(dict, "StandardErrorPath"),
    })
}

/// Write a draft back, reloading the job if launchd already had it.
pub fn save_job(draft: Draft) -> Result<String, String> {
    let label = draft.label.trim().to_owned();
    if label.is_empty() {
        return Err("a job needs a label".to_string());
    }
    if label.contains('/') || label.contains(char::is_whitespace) {
        return Err("labels cannot contain spaces or slashes".to_string());
    }
    if draft.program.trim().is_empty() {
        return Err("a job needs a program, e.g. /usr/local/bin/thing".to_string());
    }

    let (path, scope) = destination(&draft, &label)?;
    if draft.path.is_empty() && path.exists() {
        return Err(format!(
            "{} already exists — open that row and press Edit instead",
            path.display()
        ));
    }

    // Start from the file as it is now: keys the form does not show are not ours to drop.
    let mut dict = Value::from_file(&path)
        .ok()
        .and_then(|value| value.into_dictionary())
        .unwrap_or_default();
    let previous_label = text(&dict, "Label");
    let loaded = !previous_label.is_empty() && is_loaded(&scope.domain, &previous_label);

    if loaded && previous_label != label {
        // launchd knows the job by its old name; drop that before re-adding it.
        let stale = format!("{}/{}", scope.domain, previous_label);
        let _ = launchctl(&["bootout", stale.as_str()], true);
    }

    patch(&mut dict, &draft, &label);

    let mut xml = Vec::new();
    Value::Dictionary(dict)
        .to_writer_xml(&mut xml)
        .map_err(|error| error.to_string())?;
    write(&path, &xml)?;

    if loaded {
        let location = path.to_string_lossy().into_owned();
        if previous_label == label {
            let service = format!("{}/{}", scope.domain, label);
            launchctl(&["bootout", service.as_str()], true)?;
        }
        launchctl(
            &["bootstrap", scope.domain.as_str(), location.as_str()],
            true,
        )?;
        return Ok(with_warning(
            format!("saved and reloaded {}", path.display()),
            &draft,
        ));
    }

    Ok(with_warning(format!("saved {}", path.display()), &draft))
}

/// Overwrite the keys the form owns, leaving the rest of the dictionary alone.
fn patch(dict: &mut Dictionary, draft: &Draft, label: &str) {
    for key in MANAGED {
        let _ = dict.remove(key);
    }

    set(dict, "Label", Value::from(label));

    // launchd wants an absolute executable in `Program`; `ProgramArguments[0]`
    // is argv[0], so repeat the program there and append only real arguments.
    let program = draft.program.trim();
    let mut argv = vec![Value::from(program)];
    argv.extend(
        draft
            .arguments
            .iter()
            .map(|arg| arg.trim())
            .filter(|arg| !arg.is_empty())
            .map(|arg| Value::from(arg.to_string())),
    );
    set(dict, "Program", Value::from(program));
    set(dict, "ProgramArguments", Value::Array(argv));

    if draft.run_at_load {
        set(dict, "RunAtLoad", Value::from(true));
    }
    if draft.keep_alive {
        set(dict, "KeepAlive", Value::from(true));
    }
    if let Some(interval) = draft.start_interval.filter(|seconds| *seconds > 0) {
        set(dict, "StartInterval", Value::from(interval));
    }

    for (key, value) in [
        ("WorkingDirectory", draft.working_directory.trim()),
        ("StandardOutPath", draft.stdout_path.trim()),
        ("StandardErrorPath", draft.stderr_path.trim()),
    ] {
        if !value.is_empty() {
            set(dict, key, Value::from(value));
        }
    }
}

fn set(dict: &mut Dictionary, key: &str, value: Value) {
    let _ = dict.insert(key.to_string(), value);
}

/// Where a draft should be written, and the domain that owns it.
fn destination(draft: &Draft, label: &str) -> Result<(PathBuf, Scope), String> {
    if !draft.path.is_empty() {
        let path = PathBuf::from(&draft.path);
        let scope = scope_for_path(&path)
            .ok_or_else(|| format!("{} is outside the launchd folders", path.display()))?;
        return Ok((path, scope));
    }

    let scope = scopes()
        .into_iter()
        .find(|scope| scope.slug == draft.scope)
        .ok_or_else(|| format!("unknown location `{}`", draft.scope))?;
    let path = scope.dir.join(format!("{label}.plist"));
    Ok((path, scope))
}

fn scope_for_path(path: &Path) -> Option<Scope> {
    scopes()
        .into_iter()
        .find(|scope| path.starts_with(&scope.dir))
}

fn is_loaded(domain: &str, label: &str) -> bool {
    Command::new(LAUNCHCTL)
        .args(["print", &format!("{domain}/{label}")])
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Write the plist, installing it as root when launchd's folder refuses us.
fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    // ~/Library/LaunchAgents does not exist on a fresh account.
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    match std::fs::write(path, bytes) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::PermissionDenied => install(path, bytes),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn install(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let staging =
        std::env::temp_dir().join(format!("launchd-manager-{}.plist", std::process::id()));
    std::fs::write(&staging, bytes).map_err(|error| error.to_string())?;

    let source = staging.to_string_lossy().into_owned();
    let destination = path.to_string_lossy().into_owned();
    let result = shell(&quoted(
        "/usr/bin/install",
        &[
            "-m",
            "0644",
            "-o",
            "root",
            "-g",
            "wheel",
            source.as_str(),
            destination.as_str(),
        ],
    ));

    let _ = std::fs::remove_file(&staging);
    result.map(|_| ())
}

/// Split a plist into the executable and the arguments after argv[0].
fn program_and_arguments(dict: &Dictionary) -> (String, Vec<String>) {
    let argv: Vec<String> = dict
        .get("ProgramArguments")
        .and_then(|value| value.as_array())
        .map(|args| {
            args.iter()
                .filter_map(|arg| arg.as_string().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();

    let program = match text(dict, "Program") {
        given if !given.is_empty() => given,
        _ => argv.first().cloned().unwrap_or_default(),
    };

    (program, argv.into_iter().skip(1).collect())
}

fn text(dict: &Dictionary, key: &str) -> String {
    dict.get(key)
        .and_then(|value| value.as_string())
        .unwrap_or_default()
        .to_string()
}

fn flag(dict: &Dictionary, key: &str) -> bool {
    dict.get(key)
        .and_then(|value| value.as_boolean())
        .unwrap_or(false)
}

// Explaining a failure

/// What the inspect sheet shows: where launchd stands, and what the job printed.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inspection {
    /// A few `launchctl print` lines — `state` and `last exit code` live here.
    pub status: String,
    /// `None` when the plist does not point at a file.
    pub stderr: Option<String>,
    pub stdout: Option<String>,
}

/// Best effort: a missing log or a job launchd has never heard of is not an
/// error, it is information.
pub fn inspect(path: &str, label: &str, domain: &str) -> Inspection {
    let dict = Value::from_file(path)
        .ok()
        .and_then(|value| value.into_dictionary())
        .unwrap_or_default();

    Inspection {
        status: print_summary(domain, label),
        stderr: log_for(&dict, "StandardErrorPath"),
        stdout: log_for(&dict, "StandardOutPath"),
    }
}

fn log_for(dict: &Dictionary, key: &str) -> Option<String> {
    let path = text(dict, key);
    (!path.is_empty()).then(|| tail(&path, 60))
}

/// launchd inherits none of your privacy grants, so a program — or a script it
/// is handed, or the log it writes — living in a cloud folder or a TCC-protected
/// folder fails with `Operation not permitted`. Symlinks are resolved first:
/// `~/bin` is very often a link into Dropbox.
fn access_warning(draft: &Draft) -> Option<&'static str> {
    let home = std::env::var("HOME").unwrap_or_default();

    std::iter::once(draft.program.trim())
        .chain(draft.arguments.iter().map(|argument| argument.trim()))
        .chain([
            draft.working_directory.trim(),
            draft.stdout_path.trim(),
            draft.stderr_path.trim(),
        ])
        .filter(|path| path.contains('/'))
        .find_map(|path| protected(path, &home))
}

/// The folder a path resolves into, if launchd cannot read it.
fn protected(path: &str, home: &str) -> Option<&'static str> {
    let resolved = std::fs::canonicalize(path)
        .map(|real| real.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string());

    if resolved.contains("/Library/CloudStorage/")
        || resolved.contains("/Library/Mobile Documents/")
    {
        return Some("launchd cannot access cloud folders without Full Disk Access");
    }
    for folder in ["Desktop", "Documents", "Downloads"] {
        if resolved.starts_with(&format!("{home}/{folder}/")) {
            return Some(
                "launchd cannot access Desktop/Documents/Downloads without Full Disk Access",
            );
        }
    }
    None
}

fn with_warning(message: String, draft: &Draft) -> String {
    match access_warning(draft) {
        Some(warning) => format!("{message} — heads up: {warning}"),
        None => message,
    }
}

/// The handful of `launchctl print` lines that answer "why did it fail".
fn print_summary(domain: &str, label: &str) -> String {
    let service = format!("{domain}/{label}");
    let Ok(output) = Command::new(LAUNCHCTL)
        .args(["print", service.as_str()])
        .output()
    else {
        return String::new();
    };

    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            ["state =", "runs =", "last exit", "program =", "path =", "pid ="]
                .iter()
                .any(|key| line.starts_with(key))
        })
        .map(|line| line.trim().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The last `lines` lines of a file, without slurping a gigabyte of log.
fn tail(path: &str, lines: usize) -> String {
    const WINDOW: u64 = 512 * 1024;

    if path.is_empty() {
        return String::new();
    }
    let Ok(mut file) = File::open(path) else {
        return String::new();
    };
    let Ok(metadata) = file.metadata() else {
        return String::new();
    };
    // A FIFO would block forever and a device like /dev/zero never reaches EOF.
    if !metadata.is_file() {
        return String::new();
    }

    let length = metadata.len();
    if length > WINDOW {
        let _ = file.seek(SeekFrom::End(-(WINDOW as i64)));
    }

    let mut bytes = Vec::new();
    let _ = file.read_to_end(&mut bytes);
    let mut content = String::from_utf8_lossy(&bytes).into_owned();

    if length > WINDOW {
        // The seek probably landed mid-line; drop what is left of it.
        if let Some(newline) = content.find('\n') {
            content.drain(..=newline);
        }
    }

    let all: Vec<&str> = content.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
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
    shell(&quoted(LAUNCHCTL, args))
}

/// Run one shell command as root, prompting for the password if needed.
fn shell(command: &str) -> Result<String, String> {
    let script = format!(
        "do shell script \"{}\" with administrator privileges",
        apple_quote(command)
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

/// A shell command line with every word single-quoted.
fn quoted(program: &str, args: &[&str]) -> String {
    std::iter::once(program)
        .chain(args.iter().copied())
        .map(shell_quote)
        .collect::<Vec<_>>()
        .join(" ")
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
        let quoted_line = quoted(
            LAUNCHCTL,
            &["bootstrap", "system", "/Library/LaunchDaemons/a b.plist"],
        );

        assert_eq!(
            quoted_line,
            "'/bin/launchctl' 'bootstrap' 'system' '/Library/LaunchDaemons/a b.plist'"
        );
        assert_eq!(apple_quote("a \\\"b"), "a \\\\\\\"b");
    }

    fn draft(path: &str, scope: &str, label: &str) -> Draft {
        Draft {
            path: path.to_string(),
            scope: scope.to_string(),
            label: label.to_string(),
            program: String::new(),
            arguments: Vec::new(),
            working_directory: String::new(),
            run_at_load: false,
            keep_alive: false,
            start_interval: None,
            stdout_path: String::new(),
            stderr_path: String::new(),
        }
    }

    #[test]
    fn new_jobs_land_in_the_chosen_folder() {
        let (path, scope) = destination(
            &draft("", "user-agent", "com.example.job"),
            "com.example.job",
        )
        .unwrap();

        assert_eq!(scope.slug, "user-agent");
        assert!(path.ends_with("Library/LaunchAgents/com.example.job.plist"));
        assert!(scope.domain.starts_with("gui/"));

        let (path, scope) = destination(
            &draft("", "global-daemon", "com.example.job"),
            "com.example.job",
        )
        .unwrap();
        assert_eq!(scope.domain, "system");
        assert_eq!(
            path,
            PathBuf::from("/Library/LaunchDaemons/com.example.job.plist")
        );
    }

    #[test]
    fn rejects_unknown_folders() {
        assert!(destination(&draft("", "nowhere", "com.example.job"), "com.example.job").is_err());
    }

    #[test]
    fn keeps_keys_the_form_does_not_show() {
        let mut dict = Dictionary::new();
        set(&mut dict, "Label", Value::from("com.example.old"));
        set(&mut dict, "RunAtLoad", Value::from(true));
        set(&mut dict, "Sockets", Value::Dictionary(Dictionary::new()));

        let mut edited = draft("", "user-agent", "com.example.new");
        edited.program = "/bin/echo".to_string();
        edited.arguments = vec!["hello".to_string(), " ".to_string()];
        patch(&mut dict, &edited, "com.example.new");

        assert_eq!(text(&dict, "Label"), "com.example.new");
        assert_eq!(text(&dict, "Program"), "/bin/echo");
        assert!(dict.contains_key("Sockets"), "unknown keys must survive");
        assert!(!flag(&dict, "RunAtLoad"), "unchecking clears the key");
        assert_eq!(
            dict.get("ProgramArguments"),
            Some(&Value::Array(vec![
                Value::from("/bin/echo"),
                Value::from("hello"),
            ]))
        );
    }

    #[test]
    fn program_arguments_without_a_program_name_the_executable() {
        let mut dict = Dictionary::new();
        set(
            &mut dict,
            "ProgramArguments",
            Value::Array(vec![
                Value::from("/usr/local/bin/mw"),
                Value::from("--tick"),
            ]),
        );

        let (program, arguments) = program_and_arguments(&dict);

        assert_eq!(program, "/usr/local/bin/mw");
        assert_eq!(arguments, ["--tick"]);
    }

    #[test]
    fn argv0_is_never_an_argument() {
        let mut dict = Dictionary::new();
        set(&mut dict, "Program", Value::from("/opt/homebrew/bin/mw"));
        set(
            &mut dict,
            "ProgramArguments",
            Value::Array(vec![Value::from("mw"), Value::from("--tick")]),
        );

        let (program, arguments) = program_and_arguments(&dict);

        assert_eq!(program, "/opt/homebrew/bin/mw", "Program wins");
        assert_eq!(arguments, ["--tick"], "argv[0] is not an argument");
    }

    #[test]
    fn a_draft_survives_a_round_trip() {
        let mut dict = Dictionary::new();
        let mut source = draft("", "user-agent", "com.example.job");
        source.program = "/usr/local/bin/mw".to_string();
        source.arguments = vec!["--tick".to_string(), "--quiet".to_string()];

        patch(&mut dict, &source, "com.example.job");

        let (program, arguments) = program_and_arguments(&dict);
        assert_eq!(program, source.program);
        assert_eq!(arguments, source.arguments);
    }

    #[test]
    fn tail_reads_the_end_of_a_file() {
        let path = std::env::temp_dir().join(format!(
            "launchd-manager-tail-{}.log",
            std::process::id()
        ));
        std::fs::write(&path, "one\ntwo\nthree\n").unwrap();
        let name = path.to_string_lossy().into_owned();

        assert_eq!(tail(&name, 2), "two\nthree");
        assert_eq!(tail(&name, 10), "one\ntwo\nthree");
        assert_eq!(tail("", 5), "");
        assert_eq!(tail("/nonexistent/launchd-manager.log", 5), "");

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn tail_drops_the_partial_first_line_of_a_big_file() {
        let path = std::env::temp_dir().join(format!(
            "launchd-manager-tail-big-{}.log",
            std::process::id()
        ));
        // Well past the 512 KB window, so the seek lands mid-line.
        let mut content = String::new();
        for index in 0..8000 {
            content.push_str(&format!("{index:06} {}\n", "x".repeat(80)));
        }
        std::fs::write(&path, &content).unwrap();
        let name = path.to_string_lossy().into_owned();

        let text = tail(&name, 2);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("007998 "), "a whole line, not a tail end");
        assert!(lines[1].starts_with("007999 "));

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn warns_about_folders_launchd_cannot_read() {
        let home = "/Users/example";
        assert!(protected("/Users/example/Desktop/job.sh", home).is_some());
        assert!(protected("/Users/example/Documents/scripts/job.sh", home).is_some());
        assert!(protected("/Users/example/Downloads/job.sh", home).is_some());
        assert!(protected("/Users/example/Library/CloudStorage/Dropbox/job.sh", home).is_some());
        assert!(protected("/Users/example/Library/Mobile Documents/job.sh", home).is_some());
        assert!(protected("/Users/example/Library/LaunchAgents/job.plist", home).is_none());
        assert!(protected("/usr/local/bin/job.sh", home).is_none());
    }

    #[test]
    fn checks_arguments_and_log_paths_not_just_the_program() {
        let mut job = draft("", "user-agent", "com.example.job");
        job.program = "/bin/sh".to_string();
        job.arguments = vec![
            "-c".to_string(),
            "/Users/x/Library/CloudStorage/Dropbox/job.sh".to_string(),
        ];
        assert!(access_warning(&job).is_some(), "a script in argv counts");

        job.arguments.clear();
        job.stdout_path = "/Users/x/Library/CloudStorage/Dropbox/job.log".to_string();
        assert!(access_warning(&job).is_some(), "log paths count too");
    }

    #[test]
    fn prefixes_owned_labels_with_the_login_name() {
        assert_eq!(prefix_for("example"), "com.example.");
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
