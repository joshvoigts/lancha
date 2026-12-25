# Development

Lancha uses Rust and Tauri 2. The frontend is plain HTML, CSS, and JavaScript in `ui/`; no Node bundler is required.

## Build and run

From the repository root:

```sh
cd src-tauri
cargo run
```

The UI is embedded into the binary at compile time, so rebuild after changing it.

## Hot reload

Install the Tauri CLI once:

```sh
cargo install tauri-cli
```

The checked-in configuration uses `frontendDist`. To hot reload, serve `ui/` locally, add the corresponding `devUrl` to `src-tauri/tauri.conf.json`, and run:

```sh
cargo tauri dev
```

## Tests and lint

```sh
cd src-tauri
cargo test
cargo clippy -- -D warnings
```

## Example job

`examples/heartbeat.sh` writes a timestamped line and sleeps for three seconds. Copy it outside protected folders, then create a job with a label such as `com.example.heartbeat`, the script as its program, and a log path such as `/tmp/com.example.heartbeat.log`. Save the job and press **Load**.

To see the failure state, temporarily add `exit 3` and press **Restart**. To make the PID transient, remove `sleep 3` and press **Restart**; the three-second refresh may miss it.

## Icons

The source icon is `src-tauri/icons/boat.png`. Regenerate the bundled icons, including `icon.icns`, with:

```sh
cd src-tauri
cargo tauri icon icons/boat.png
```

This requires `tauri-cli`.
