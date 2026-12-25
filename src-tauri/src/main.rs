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
