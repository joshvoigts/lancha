# Architecture

Lancha has a small Tauri shell and a Rust launchd module.

| Path | Role |
| --- | --- |
| `src-tauri/src/main.rs` | Selects the macOS app or a non-macOS stub. |
| `src-tauri/src/app.rs` | Defines five Tauri commands and runs the app. |
| `src-tauri/src/launchd.rs` | Scans, parses, writes, and inspects launchd jobs; includes tests. |
| `ui/` | Static HTML, CSS, and JavaScript embedded into the app. |
| `src-tauri/build.rs` | Runs `tauri-build` on macOS. |

## Scanning and state

Lancha reads plists from `~/Library/LaunchAgents`, `/Library/LaunchAgents`, `/System/Library/LaunchAgents`, `/Library/LaunchDaemons`, and `/System/Library/LaunchDaemons`. It uses each plist's `Label`, falling back to the file stem.

Each scan merges plist data with `launchctl list` for the GUI domain, `launchctl print system`, and `launchctl print-disabled` for the GUI and system domains. Job data is not cached between scans; the username is resolved once. Agents run in `gui/<uid>`; daemons run in `system`.

The UI refreshes every three seconds, reuses unchanged rows, and derives status from the PID, loaded state, and last exit code. The **Mine** filter uses `whoami`, falling back to `USER`, to derive a `com.<username>.` prefix.

## Actions and logs

| UI action | Command |
| --- | --- |
| Load / Unload | `bootstrap` / `bootout` |
| Start | `kickstart` |
| Stop | `kill SIGTERM` |
| Restart | `kickstart -k` |
| Enable / Disable | `enable` / `disable` |

The log sheet combines selected `launchctl print` lines with the last 60 lines of `StandardOutPath` and `StandardErrorPath`. It refreshes every 1.5 seconds while open.

## Platform boundaries

The Tauri shell and build dependencies are macOS-only. `launchd.rs` is plain Rust, so its tests can run on other hosts. Non-macOS builds produce a stub that reports that launchd is unavailable.
