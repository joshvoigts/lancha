# Lancha (Tauri)

A deliberately small front end for `launchd`: one table of every LaunchAgent and LaunchDaemon on the machine, a live status dot, and the handful of `launchctl` verbs that matter. No editor, no plist builder — browse, start, stop, reload.

The UI is plain HTML/CSS/JS with no bundler, and the backend is \~800 lines of Rust that shells out to `launchctl`. There is no state to get out of sync: every scan re-reads the plist directories and re-asks `launchctl`, so what you see is what the system currently reports.

## Run

``` sh
cd src-tauri
cargo run
```

No Node, npm or Tauri CLI required: the files in `ui/` are embedded into the binary at compile time and served over Tauri’s own protocol. Editing the UI means recompiling (it is instant after the first build).

To get hot reload instead, install the CLI once with `cargo install tauri-cli`, add a `devUrl` to `tauri.conf.json`, then use `cargo tauri dev`.

## What it does

**Scans** `~/Library/LaunchAgents`, `/Library/LaunchAgents`, `/System/Library/LaunchAgents`, `/Library/LaunchDaemons` and `/System/Library/LaunchDaemons`, reading each plist’s `Label` (falling back to the file name).

**Splits them into tabs.** The first tab, `Mine` (the default), keeps only jobs whose label starts with `com.<your login name>.` — the prefix is read once from `whoami` and sent along with each scan, so the filter is exactly the reverse-DNS convention you would use for your own jobs. `All` and the five plist locations follow.

**Merges in live state** from `launchctl list` (the `gui/<uid>` domain) and `launchctl print system`, plus `launchctl print-disabled` for both domains. The table refreshes every three seconds.

**Status dots** are derived from that state, not stored: green = running, orange = loaded but idle, red = loaded and failed (nonzero last exit), grey = not loaded.

| Row button | `launchctl` call |
| --- | --- |
| Load / Unload | `bootstrap <domain> <plist>` / `bootout <domain> <plist>` |
| Start | `kickstart <domain>/<label>` |
| Stop | `kill SIGTERM <domain>/<label>` |
| Restart | `kickstart -k <domain>/<label>` |
| Enable / Disable | `enable` / `disable <domain>/<label>` |

Clicking anywhere else on a row opens that job in the form below. The form’s footer carries the file verbs: `Log` (see below), `Show in Finder` (`open -R <plist>`), and `Open raw`, which opens the plist in whatever app owns `.plist` files so you can edit keys the form does not cover.

**Log** opens a sheet with the handful of `launchctl print` lines that answer “why did it fail” — `state`, `runs`, `last exit code`, `pid` — and the last 60 lines of the job’s `StandardOutPath` and `StandardErrorPath`. The log paths are re-read from the plist each time, so the sheet follows an edit, and it refreshes every 1.5 seconds while open, which is how you watch a job fail in real time.

## Adding or editing a job

`+ New` (⌘N) opens a form that writes a plist into one of three folders — `~/Library/LaunchAgents` (just you), `/Library/LaunchAgents` (all users) or `/Library/LaunchDaemons` (root). A new job’s label is pre-filled with `com.<your login>.` so it lands in the `Mine` tab.

The form covers `Label`, `Program`, `ProgramArguments`, `RunAtLoad`, `KeepAlive`, `StartInterval`, `StartCalendarInterval`, `WorkingDirectory`, `StandardOutPath` and `StandardErrorPath`. Everything else in the file — `Sockets`, `EnvironmentVariables`, whatever you wrote by hand — is read from disk and written back untouched, so editing a job in the app will not silently strip it. Use `Open raw` when a key you need isn’t in the form.

`StartCalendarInterval` stays hidden behind a `+ Add a time` button, so a job with no schedule shows no calendar fields at all. Each click adds one trigger: five optional numbers for month, day, weekday, hour and minute, where a blank column matches any value. Hour 9 with minute 30 is 9:30 every day; a second row gives launchd an array of triggers, and removing every row takes the key out of the plist again. A row you clear out is ignored rather than written as `{}` (which launchd would read as every minute); a job already written that way loads as one blank row and loses that trigger when you save it. Values are checked against launchd’s ranges before the file is written (0–59 minutes, 0–23 hours, 1–31 days, 0–7 weekdays — Sunday is both 0 and 7 — and 1–12 months), because an out-of-range number makes launchd silently never fire.

Saving a job that launchd already has loaded boots it out and back in, so the change takes effect immediately. Saving a new job only writes the file; press `Load` to start it. Daemons land in `/Library/LaunchDaemons` as `root:wheel` mode `0644` via a single password prompt.

Under the hood:

| Action | How |
| --- | --- |
| Write a plist | `plist` crate → XML, straight to the folder |
| Write into `/Library/...` | staging file, then `install -m 0644 -o root -g wheel` as root |
| Apply an edit to a loaded job | `bootout <domain>/<label>` then `bootstrap <domain> <plist>` |

A form filled in with program `/usr/local/bin/mw`, argument `--tick`, “run at load” and an interval of 300 writes:

``` xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.example.mw</string>
    <key>Program</key>
    <string>/usr/local/bin/mw</string>
    <key>ProgramArguments</key>
    <array>
        <string>/usr/local/bin/mw</string>
        <string>--tick</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>StartInterval</key>
    <integer>300</integer>
</dict>
</plist>
```

The repeated path is deliberate: `ProgramArguments[0]` is argv\[0\], not an argument. Reading a plist back, the app takes `Program` (or `ProgramArguments[0]` when `Program` is missing) as the executable and everything after index 0 as arguments, so a job round-trips unchanged.

Fill in a calendar row instead of the interval and the same job gets `<key>StartCalendarInterval</key><dict><key>Hour</key><integer>9</integer><key>Minute</key><integer>30</integer></dict>` — one dictionary for one trigger, an array of dictionaries for several.

Keys you need that the form doesn’t show (`UserName`, `Sockets`, `EnvironmentVariables`, …) go in by hand — `Open raw`, edit, then `Unload` and `Load` in the app, or just leave them alone: they survive the next save from the form.

Jobs in the `system` domain are attempted as the current user first; if launchd answers “operation not permitted” the command is retried through `osascript` so macOS shows its normal password prompt. Only privilege errors escalate — other failures are reported in the footer as-is.

## Trying it out

`examples/heartbeat.sh` is a test job with no side effects: one timestamped line per run, then a three second nap so the PID column has something to show.

``` sh
mkdir -p ~/.local/bin
install -m 755 examples/heartbeat.sh ~/.local/bin/heartbeat.sh
```

Copy it out of this folder first. launchd inherits none of your privacy grants, so a job whose program lives in `~/Desktop`, `~/Documents`, `~/Downloads`, or in a cloud folder — `~/Library/CloudStorage/...` for Dropbox and OneDrive, `~/Library/Mobile Documents` for iCloud Drive — dies with `Operation not permitted` and exit code 126, before it ever runs a line. Watch for symlinks: a `~/bin` that points into Dropbox counts as Dropbox, and `ls -l ~/bin` is the quickest way to find out.

Then `+ New`:

| Field | Value |
| --- | --- |
| Label | `com.example.heartbeat` |
| Program | `/Users/you/.local/bin/heartbeat.sh` |
| Schedule | run at load, every 60 seconds |
| Stdout | `/tmp/com.example.heartbeat.log` |

Save, press `Load`, then `tail -f /tmp/com.example.heartbeat.log`. Each tick turns the dot green and fills in a PID for the three seconds the script runs; the table rescans every three seconds, so you may need to watch a tick or two.

Three more states worth seeing:

- **failed** — put `exit 3` at the end of the script; the dot goes red and the Exit column shows `3`.
- **keep alive** — tick “keep alive”; `Stop` stops sticking, because launchd restarts the job about ten seconds later.
- **a real daemon** — the same script with “Save in” set to `/Library/LaunchDaemons`; `Load` costs one password prompt and the job then runs as root.

If you would rather have a notification than a log line, `osascript -e 'display notification "tick" with title "Heartbeat"'` works from a user agent — give it a generous interval, or no interval at all (just “run at load”) so it only fires when you press `Load`.

## Notes

- macOS only; paths and domains are hard-coded.
- The UI follows the system appearance (`prefers-color-scheme`), including native form controls, and switches live when you toggle Light/Dark in System Settings.
- `launchctl print-disabled system` needs root, so Enable/Disable state shown for daemons assumes “enabled” unless the app happens to be running as root.
- `/System/Library/...` entries are SIP-protected. They are read-only in practice and launchd will refuse the verbs above.
- The icon is committed art. `icons/boat.png` is the 1024 px source; `cargo tauri icon icons/boat.png` (needs `cargo install tauri-cli`) regenerates the sizes and `icon.icns` from it. `build.rs` draws nothing — it only runs `tauri-build`. A macOS icon has to carry its own rounded tile and 100 px transparent margin, because the system does not mask it; drawing art edge to edge is what makes an app look like a square in the Dock.

## Layout

    examples/heartbeat.sh     the test job from "Trying it out"
    ui/                       static frontend (index.html, main.js, style.css)
    src-tauri/src/main.rs     entry point and the platform gate
    src-tauri/src/app.rs      the Tauri window and its five commands (macOS only)
    src-tauri/src/launchd.rs  scanning, launchctl, plist read/write, tests
    src-tauri/build.rs        runs tauri-build (macOS only)

Only `app.rs` and the two macOS-only build steps are platform-bound: the `tauri` and `tauri-build` dependencies are declared under `[target.'cfg(target_os = "macos")']`, so `cargo test` builds and runs the `launchd` tests on Linux too (and doesn’t drag in GTK or dbus). On other platforms the binary compiles to a stub that exits with a message.
