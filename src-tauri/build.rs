//! The icon is committed art: `icons/boat.png` is the 1024 px source, and
//! `cargo tauri icon icons/boat.png` regenerates every size plus `icon.icns`
//! from it. Nothing is drawn at build time, so a stale render cannot appear.
//!
//! What is left is `tauri-build`, which lives under
//! `[target.'cfg(target_os = "macos")'.build-dependencies]`: the dependency does
//! not exist on other hosts, so the call is gated and `main` is a no-op there.

fn main() {
    #[cfg(target_os = "macos")]
    tauri_build::build();
}
