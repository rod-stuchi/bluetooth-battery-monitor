# Repository Guidelines

## Project Structure & Module Organization

This Rust 2024 binary monitors Bluetooth devices through BlueZ/D-Bus and exposes status to notifications and Waybar.

- `src/main.rs` handles CLI parsing, configuration loading, and the monitor loop.
- `src/init.rs` builds `devices.yaml` from the devices paired with BlueZ (`--init`).
- `src/battery.rs` queries and caches battery levels.
- `src/status.rs` stores device state and formats Waybar JSON.
- `src/ipc.rs` implements the Unix-socket server and client.
- `src/notification.rs` sends desktop notifications over D-Bus (merged connection changes, low battery alerts) and triggers Waybar refreshes.
- `src/bin/inspect_device.rs` provides the device inspection utility.
- `build.rs` embeds the local release build number (see `docs/rust-build.rs-script.md`).
- `README.md` documents setup; `docs/` holds background notes.

Build artifacts belong in `target/`. Do not commit binaries, local icons, socket files, or device-specific secrets. A `devices.yaml` in the repository root is a personal copy with real MAC addresses: it is git-ignored and the application does not read it.

## Build, Test, and Development Commands

- `just build` or `cargo build`: compile a debug build.
- `just release`: compile an optimized release build.
- `just run`: build and start the monitoring server.
- `just run-waybar`: start the Waybar client against a running server.
- `just run-inspect AA:BB:CC:DD:EE:FF`: inspect BlueZ properties for one device.
- `just install`: build release and copy the binary to `~/.local/bin`.
- `just deploy`: bump the patch version in `Cargo.toml`, install, and restart the `bluetooth-battery-monitor` systemd user service. It changes the live setup, so run it only when asked.
- `just logs`: follow the service logs.
- `cargo test`: run all unit and integration tests.
- `cargo fmt --check`: verify standard Rust formatting.
- `cargo clippy --all-targets --all-features -- -D warnings`: the target is zero warnings. Some existing warnings predate this rule; do not add new ones.

Runtime checks require Linux, BlueZ, system D-Bus, and optionally a notification daemon on the session D-Bus and Waybar. Notification tests use a fake daemon over a private socket, so `cargo test` never shows real notifications.

## Coding Style & Naming Conventions

Use `rustfmt` defaults (four-space indentation). Follow Rust conventions: `snake_case` for functions and modules, `CamelCase` for types and traits, and `SCREAMING_SNAKE_CASE` for constants. Keep D-Bus, IPC, status formatting, and notification concerns in their existing modules. Prefer propagated errors with useful context over unchecked `unwrap()` in runtime paths. Send logs to stderr because Waybar JSON uses stdout.

## Testing Guidelines

Unit tests live in `#[cfg(test)]` modules beside the code they cover (`main.rs`, `status.rs`, `init.rs`). Add tests beside pure logic, especially cache behavior, status formatting, and config generation; keep D-Bus calls out of tests by testing the pure functions around them. Put cross-module tests in `tests/`. Name tests by behavior, for example `formats_disconnected_device_with_faded_markup`. Run `cargo test`, formatting, and Clippy before submitting.

## Commit & Pull Request Guidelines

History uses concise Conventional Commit subjects such as `feat: add parallel battery refresh` and `refactor: extract devices configuration`. Use an imperative subject with an appropriate type (`feat`, `fix`, `refactor`, `docs`, or `test`).

Pull requests should explain behavior, configuration changes, and verification performed. Link related issues. Include a Waybar sample or screenshot when markup changes, and call out BlueZ or desktop-environment assumptions.

## Configuration & Security

The application reads `devices.yaml` from `$XDG_CONFIG_HOME/bluetooth-battery-monitor/` or `~/.config/bluetooth-battery-monitor/`; `--init` creates it. Never include real MAC addresses or personal paths in new examples. The IPC socket is created at `/tmp/bluetooth-battery-monitor.sock` and the PID file at `$XDG_RUNTIME_DIR/bluetooth-battery-monitor.pid`; preserve the local-only Unix-socket design.
