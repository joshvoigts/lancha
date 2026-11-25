# Launchd Manager (Tauri)

A deliberately small front end for `launchd`: one table of every LaunchAgent and
LaunchDaemon on the machine, a live status dot, and the handful of `launchctl`
verbs that matter. No editor, no plist builder — browse, start, stop, reload.

The UI is plain HTML/CSS/JS with no bundler, and the backend is ~350 lines of
Rust that shells out to `launchctl`. There is no state to get out of sync: every
scan re-reads the plist directories and re-asks `launchctl`, so what you see is
what the system currently reports.

## Run

```sh
cd src-tauri
cargo run
```

No Node, npm or Tauri CLI required: the files in `ui/` are embedded into the
binary at compile time and served over Tauri's own protocol. Editing the UI
means recompiling (it is instant after the first build).

To get hot reload instead, install the CLI once with `cargo install tauri-cli`,
add a `devUrl` to `tauri.conf.json`, then use `cargo tauri dev`.

## What it does

**Scans** `~/Library/LaunchAgents`, `/Library/LaunchAgents`,
`/System/Library/LaunchAgents`, `/Library/LaunchDaemons` and
`/System/Library/LaunchDaemons`, reading each plist's `Label` (falling back to
the file name).

**Splits them into tabs.** The first tab, `Mine` (the default), keeps only jobs
whose label starts with `com.<your login name>.` — the prefix is read once from
`whoami` and sent along with each scan, so the filter is exactly the reverse-DNS
convention you would use for your own jobs. `All` and the five plist locations
follow.

**Merges in live state** from `launchctl list` (the `gui/<uid>` domain) and
`launchctl print system`, plus `launchctl print-disabled` for both domains. The
table refreshes every three seconds.

**Status dots** are derived from that state, not stored: green = running,
orange = loaded but idle, red = loaded and failed (nonzero last exit), grey =
not loaded.

| Button | `launchctl` call |
| --- | --- |
| Load / Unload | `bootstrap <domain> <plist>` / `bootout <domain> <plist>` |
| Start | `kickstart <domain>/<label>` |
| Stop | `kill SIGTERM <domain>/<label>` |
| Restart | `kickstart -k <domain>/<label>` |
| Enable / Disable | `enable` / `disable <domain>/<label>` |
| Edit | opens the plist in the form below |

Clicking a job's label reveals the plist in Finder.

## Adding or editing a job

`+ New` (⌘N) opens a form that writes a plist into one of three folders —
`~/Library/LaunchAgents` (just you), `/Library/LaunchAgents` (all users) or
`/Library/LaunchDaemons` (root). A new job's label is pre-filled with
`com.<your login>.` so it lands in the `Mine` tab.

The form covers `Label`, `Program`, `ProgramArguments`, `RunAtLoad`,
`KeepAlive`, `StartInterval`, `WorkingDirectory`, `StandardOutPath` and
`StandardErrorPath`. Everything else in the file — `Sockets`,
`StartCalendarInterval`, `EnvironmentVariables`, whatever you wrote by hand — is
read from disk and written back untouched, so editing a job in the app will not
silently strip it. Use `Open raw` when a key you need isn't in the form.

Saving a job that launchd already has loaded boots it out and back in, so the
change takes effect immediately. Saving a new job only writes the file; press
`Load` to start it. Daemons land in `/Library/LaunchDaemons` as `root:wheel`
mode `0644` via a single password prompt.

Under the hood:

| Action | How |
| --- | --- |
| Write a plist | `plist` crate → XML, straight to the folder |
| Write into `/Library/...` | staging file, then `install -m 0644 -o root -g wheel` as root |
| Apply an edit to a loaded job | `bootout <domain>/<label>` then `bootstrap <domain> <plist>` |

A form filled in with program `/usr/local/bin/mw`, argument `--tick`, "run at
load" and an interval of 300 writes:

```xml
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

The repeated path is deliberate: `ProgramArguments[0]` is argv[0], not an
argument. Reading a plist back, the app takes `Program` (or `ProgramArguments[0]`
when `Program` is missing) as the executable and everything after index 0 as
arguments, so a job round-trips unchanged.

Keys you need that the form doesn't show (`UserName`, `Sockets`,
`StartCalendarInterval`, …) go in by hand — `Open raw`, edit, then `Unload` and
`Load` in the app, or just leave them alone: they survive the next save from the
form.

Jobs in the `system` domain are attempted as the current user first; if launchd
answers "operation not permitted" the command is retried through `osascript` so
macOS shows its normal password prompt. Only privilege errors escalate — other
failures are reported in the footer as-is.

## Notes

- macOS only; paths and domains are hard-coded.
- The UI follows the system appearance (`prefers-color-scheme`), including
  native form controls, and switches live when you toggle Light/Dark in System
  Settings.
- `launchctl print-disabled system` needs root, so Enable/Disable state shown
  for daemons assumes "enabled" unless the app happens to be running as root.
- `/System/Library/...` entries are SIP-protected. They are read-only in
  practice and launchd will refuse the verbs above.
- The icon is drawn by `build.rs` (Tauri refuses to compile without
  `icons/icon.png`). For a bundled `.app` with a real icon, run
  `cargo tauri icon path/to/app-icon.png` and add `icons/icon.icns` to
  `bundle.icon`.

## Layout

```
ui/                       static frontend (index.html, main.js, style.css)
src-tauri/src/main.rs     entry point and the platform gate
src-tauri/src/app.rs      the Tauri window and its four commands (macOS only)
src-tauri/src/launchd.rs  scanning, launchctl, plist read/write, tests
src-tauri/build.rs        draws the placeholder icon, runs tauri-build
```

Only `app.rs` and the two macOS-only build steps are platform-bound: the `tauri`
and `tauri-build` dependencies are declared under
`[target.'cfg(target_os = "macos")']`, so `cargo test` builds and runs the
`launchd` tests on Linux too (and doesn't drag in GTK or dbus). On other
platforms the binary compiles to a stub that exits with a message.