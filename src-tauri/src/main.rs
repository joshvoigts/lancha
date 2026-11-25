// No frontend build step: the files in `../ui` are embedded at compile time and
// served over Tauri's own protocol.

// launchd is macOS-only, but this module is plain Rust — it shells out to
// `launchctl` and never touches Tauri — so its tests run on any host. Only the
// shell in `app` is platform-bound.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod launchd;

#[cfg(target_os = "macos")]
mod app;

#[cfg(target_os = "macos")]
fn main() {
    app::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("launchd only exists on macOS");
    std::process::exit(1);
}
