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

Clicking a job's label reveals the plist in Finder.

Jobs in the `system` domain are attempted as the current user first; if launchd
answers "operation not permitted" the command is retried through `osascript` so
macOS shows its normal password prompt. Only privilege errors escalate — other
failures are reported in the footer as-is.

## Notes

- macOS only; paths and domains are hard-coded.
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
ui/                    static frontend (index.html, main.js, style.css)
src-tauri/src/main.rs  Tauri setup and the two commands
src-tauri/src/launchd.rs  scanning, launchctl parsing, actions
src-tauri/build.rs     draws the placeholder icon, runs tauri-build
```