build:
    cargo build

release:
    cargo build --release

run:
    ./target/debug/keyboard-bluetooth-monitor

runr:
    ./target/release/keyboard-bluetooth-monitor

inspect:
    cargo build --bin inspect_device

run-inspect MAC:
    cargo build --bin inspect_device
    ./target/debug/inspect_device {{MAC}}
