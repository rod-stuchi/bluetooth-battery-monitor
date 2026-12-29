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

refresh:
    pid_file="${XDG_RUNTIME_DIR:-/tmp}/keyboard-bluetooth-monitor.pid"; test -r "$pid_file" && kill -USR1 "$(cat "$pid_file")"

daemon-reload:
    systemctl --user daemon-reload

restart-service: daemon-reload
    systemctl --user restart bluetooth-battery-monitor.service

logs:
    journalctl --follow --user-unit bluetooth-battery-monitor.service

inspect:
    cargo build --bin inspect_device

run-inspect MAC:
    cargo build --bin inspect_device
    ./target/debug/inspect_device {{MAC}}
