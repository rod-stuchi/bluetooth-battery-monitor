app := "bluetooth-battery-monitor"
service := app + ".service"
install_dir := env("HOME") + "/.local/bin"

build:
    cargo build

release:
    cargo build --release

run: build
    ./target/debug/{{app}}

run-waybar:
    ./target/debug/{{app}} --waybar

runr:
    ./target/release/{{app}}

refresh:
    pid_file="${XDG_RUNTIME_DIR:-/tmp}/{{app}}.pid"; test -r "$pid_file" && kill -USR1 "$(cat "$pid_file")"

daemon-reload:
    systemctl --user daemon-reload

restart-service: daemon-reload
    systemctl --user restart {{service}}

logs:
    journalctl --follow --user-unit {{service}}

# Bump the patch version in Cargo.toml (e.g. 0.1.1 -> 0.1.2)
bump-patch:
    #!/usr/bin/env bash
    set -euo pipefail
    old=$(awk -F'"' '/^\[/ { pkg = ($0 == "[package]") } pkg && /^version *=/ { print $2; exit }' Cargo.toml)
    if [[ ! "$old" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)$ ]]; then
        echo "Cannot bump version '$old' in Cargo.toml: expected MAJOR.MINOR.PATCH" >&2
        exit 1
    fi
    new="${BASH_REMATCH[1]}.${BASH_REMATCH[2]}.$((BASH_REMATCH[3] + 1))"
    awk -v old="\"$old\"" -v new="\"$new\"" '
        /^\[/ { pkg = ($0 == "[package]") }
        pkg && !done && /^version *=/ { sub(old, new); done = 1 }
        { print }
    ' Cargo.toml > Cargo.toml.tmp
    mv Cargo.toml.tmp Cargo.toml
    echo "Version $old -> $new"

# Build the release binary and copy it to ~/.local/bin
install: release
    install -Dm755 target/release/{{app}} "{{install_dir}}/.{{app}}.new"
    mv -f "{{install_dir}}/.{{app}}.new" "{{install_dir}}/{{app}}"

# Bump the patch version, install to ~/.local/bin and restart the service
deploy: bump-patch install restart-service
    "{{install_dir}}/{{app}}" --version
    sleep 1
    systemctl --user is-active {{service}}

inspect:
    cargo build --bin inspect_device

run-inspect MAC:
    cargo build --bin inspect_device
    ./target/debug/inspect_device {{MAC}}
