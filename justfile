build:
    cargo build

release:
    cargo build --release

run: build
    ./target/debug/keyboard-bluetooth-monitor

run-waybar:
    ./target/debug/keyboard-bluetooth-monitor --waybar

runr:
    ./target/release/keyboard-bluetooth-monitor

inspect:
    cargo build --bin inspect_device

run-inspect MAC:
    cargo build --bin inspect_device
    ./target/debug/inspect_device {{MAC}}
