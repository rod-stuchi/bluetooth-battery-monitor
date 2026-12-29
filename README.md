# Bluetooth Battery Monitor

A Rust-based Bluetooth device monitor that tracks connection status for configured devices (keyboards, mice, etc.) and provides desktop notifications with battery percentage information on Linux/Wayland systems. Features Waybar integration with JSON output for status bar display.

## Features

- 🔌 **Real-time Connection Monitoring** - Tracks Bluetooth device connections via D-Bus/BlueZ
- 🔋 **Battery Percentage Display** - Shows battery level in notifications (when supported by device)
- 💾 **Smart Caching** - 15-minute battery cache to minimize D-Bus queries
- 🔔 **Desktop Notifications** - Uses notify-send with custom icons and dunst integration
- 📊 **Waybar Integration** - JSON output with Pango markup for status bar display
- 🔄 **Device Cycling** - Automatically cycles through multiple devices of the same type
- 🧵 **Parallel Battery Queries** - Multi-threaded battery updates for better performance
- 🔌 **Unix Socket IPC** - Client-server architecture for efficient status queries
- ⚙️ **Configuration-Driven** - Easy YAML-based device management with Nerd Font icons
- 🔍 **Verbose Logging** - Optional detailed logging with `--verbose` flag
- 🖱️ **On-Demand Refresh** - Send `SIGUSR1` to refresh connected-device batteries immediately
- 🏷️ **Release Build Numbers** - Embeds a locally incrementing build number in release binaries

## Requirements

- Linux with Wayland
- BlueZ daemon running
- `notify-send` (libnotify/dunst)
- `pkill` command
- Rust toolchain (for building)
- Waybar (optional, for status bar integration)

### BlueZ Configuration

For battery percentage to work, BlueZ needs experimental features enabled. Edit `/etc/bluetooth/main.conf`:

```ini
[General]
Experimental = true
```

Then restart the Bluetooth service:
```bash
sudo systemctl restart bluetooth
```

## Installation

1. Clone the repository:
```bash
git clone <repository-url>
cd bluetooth-battery-monitor
```

2. Build the project:
```bash
cargo build --release
```

Each release-profile Cargo invocation increments the local `.build-number`
counter, including repeated builds where no source files changed. The counter is
not committed and is embedded alongside the package version:

```bash
./target/release/bluetooth-battery-monitor --version
# bluetooth-battery-monitor 0.1.0+build.1
```

Debug builds use the current counter without incrementing it.

3. Set up notification icons (optional):
```bash
mkdir -p ~/.scripts
# Place your on/off icons at:
# ~/.scripts/keyboard-google-ai-on.jpeg
# ~/.scripts/keyboard-google-ai-off.jpeg
```

### Run as a systemd user service

Create `~/.config/systemd/user/bluetooth-battery-monitor.service`:

```ini
[Unit]
Description=Bluetooth Battery Monitor (Waybar widget)
PartOf=graphical-session.target
After=graphical-session.target

[Service]
ExecStart=%h/.local/bin/bluetooth-battery-monitor
Restart=on-failure

[Install]
WantedBy=graphical-session.target
```

Then deploy and enable it:

```bash
just deploy
systemctl --user enable bluetooth-battery-monitor.service
```

`just deploy` bumps the patch version in `Cargo.toml`, builds the release
binary, copies it to `~/.local/bin/bluetooth-battery-monitor`, reloads the
systemd user daemon, restarts the service and checks that it is running. The
binary is swapped in with a rename, so a running Waybar client keeps working
during the copy.

## Configuration

The monitor reads `$XDG_CONFIG_HOME/bluetooth-battery-monitor/devices.yaml`, or
`~/.config/bluetooth-battery-monitor/devices.yaml` when `XDG_CONFIG_HOME` is unset.

### Generate it from your paired devices

Pair your devices first (`bluetoothctl`), then let the monitor write the file:

```bash
bluetooth-battery-monitor --init          # write devices.yaml
bluetooth-battery-monitor --init --out    # print it to stdout instead
bluetooth-battery-monitor --init --force  # replace an existing devices.yaml
```

`--init` lists the devices paired with `hci0` and uses the device type BlueZ
reports to fill in `type` and `icon`:

| BlueZ device type                    | `type`     |
|--------------------------------------|------------|
| `input-keyboard`                     | `keyboard` |
| `input-mouse`                        | `mouse`    |
| `input-gaming`                       | `gamepad`  |
| `audio-headset`, `audio-headphones`  | `earphone` |

Other devices, such as phones and speakers, are written commented out so you can
enable them by deleting the `# `. The default `shortname` is the first word of
the device name, cut to 5 characters. Review the file before starting the
monitor. Without `--force`, `--init` never replaces an existing file.

### Write it by hand

The file looks like this:

```yaml
devices:
  - mac: "AA:BB:CC:DD:EE:FF"
    name: "My Wireless Keyboard"
    shortname: "KB1"
    icon: "⌨"  # Nerd Font icon
    type: keyboard
  - mac: "11:22:33:44:55:66"
    name: "Office Keyboard"
    shortname: "KB2"
    icon: ""  # Nerd Font alternative
    type: keyboard
  - mac: "99:88:77:66:55:44"
    name: "Bluetooth Mouse"
    shortname: "Mouse"
    icon: ""  # Nerd Font mouse icon
    type: mouse
  - mac: "77:88:99:AA:BB:CC"
    name: "Wireless Earbuds"
    shortname: "Buds"
    icon: ""  # Nerd Font headphone icon
    type: earphone
```

### Configuration Fields

- **mac**: Bluetooth MAC address in `XX:XX:XX:XX:XX:XX` format (required)
- **name**: Friendly device name for notifications (required)
- **shortname**: Short display name for status bar (required, keep it concise 3-5 chars)
- **icon**: Nerd Font icon character for the device (required, see [Nerd Fonts](https://www.nerdfonts.com/cheat-sheet))
- **type**: Device type for grouping (required: `keyboard`, `mouse`, `earphone`, etc.)

### Finding Your Device MAC Address

You can find MAC addresses using:
```bash
bluetoothctl devices
```

Or inspect a connected device:
```bash
just run-inspect <MAC_ADDRESS>
```

## Usage

### Server Mode (Default)

Run the monitor as a server to track device connections and serve status via Unix socket:

Using just (recommended):
```bash
just run
```

Or directly:
```bash
./target/debug/bluetooth-battery-monitor
```

With verbose logging:
```bash
./target/debug/bluetooth-battery-monitor --verbose
# or
./target/debug/bluetooth-battery-monitor -v
```

The server will:
1. Load configured devices from `devices.yaml`
2. Monitor connection status every 500ms
3. Send desktop notifications on state changes
4. Display battery percentage (if available)
5. Start Unix socket server on `/tmp/bluetooth-battery-monitor.sock`
6. Cycle through devices every 2 seconds (for multiple devices of same type)
7. Refresh battery info every 15 minutes

### Refresh Battery Data on Demand

The server writes its process ID to
`${XDG_RUNTIME_DIR}/bluetooth-battery-monitor.pid`, or to
`/tmp/bluetooth-battery-monitor.pid` when `XDG_RUNTIME_DIR` is unavailable.
Send `SIGUSR1` to that process to immediately query fresh battery data for all
connected configured devices:

```bash
pid_file="${XDG_RUNTIME_DIR:-/tmp}/bluetooth-battery-monitor.pid"
kill -USR1 "$(cat "$pid_file")"
```

Disconnected devices are skipped. If a battery query fails, the last known
value remains displayed. Every `SIGUSR1` delivered to the server is logged;
multiple pending signals may be combined into one battery refresh.

### Client Mode (Waybar Integration)

Run in client mode to continuously output JSON status (updates every second):

```bash
./target/debug/bluetooth-battery-monitor --waybar
```

The client will continuously output JSON to stdout, one line per second, until terminated.

**Example JSON output:**
```json
{"text":" <span weight=\"bold\">󰌌 </span> Logi  85% | <span weight=\"bold\">󰍽 </span> Logi 100% ","alt":"","tooltip":"󰌌  ✓ Logitech K380s (85%)\n󰍽  ✓ Logitech M720 Triathlon (100%)","class":""}
```

**Disconnected device (faded):**
```json
{"text":"<span alpha=\"50%\"> 󰌌  Logi </span>| <span weight=\"bold\">󰍽 </span> Logi 100% ","alt":"","tooltip":"󰌌  ✗ Logitech K380s (disconnected)\n󰍽  ✓ Logitech M720 Triathlon (100%)","class":""}
```

**Visible device with low battery (20% or less):**
```json
{"text":"<span background=\"#ffd60a\" foreground=\"#000000\"> <span weight=\"bold\">󰌌 </span> Logi  20% </span>","alt":"","tooltip":"󰌌  ✓ Logitech K380s (20%)","class":""}
```

### Waybar Configuration

Add to your `~/.config/waybar/config`:

```json
"custom/bluetooth-devices": {
    "exec": "$HOME/.local/bin/bluetooth-battery-monitor --waybar",
    "return-type": "json",
    "format": "{}",
    "tooltip": true,
    "on-click": "sh -c 'pid_file=\"${XDG_RUNTIME_DIR:-/tmp}/bluetooth-battery-monitor.pid\"; test -r \"$pid_file\" && kill -USR1 \"$(cat \"$pid_file\")\"'"
}
```

**Note:** Do not set `"interval"` in the waybar config - the `--waybar` mode outputs continuously every second. Waybar will automatically update when it receives new output.

Add to your `~/.config/waybar/style.css` (optional):

```css
#custom-bluetooth-devices {
    padding: 0 10px;
    font-family: "FiraCode Nerd Font";
}
```

### Output Format

The Waybar output uses Pango markup:
- **Connected devices**: Bold icons + normal text + battery percentage
- **Disconnected devices**: 50% alpha (faded) icon + shortname, no battery
- **Low battery**: A visible connected device at 20% or less gets its own yellow background and black foreground
- **Stable connected width**: Each device type reserves space for its longest configured short name and a three-digit percentage
- **Multiple devices of same type**: Automatically cycles every 2 seconds
- **Grouping**: Devices grouped by type, separated by `|`

Example display:
```
⌨ KB1 85% | 🖱 Mouse 100% | 🎧 Buds 95%
```

### Desktop Notifications

When a device connects:
```
My Wireless Keyboard Connected! (Battery: 85%)
```

When a device disconnects:
```
My Wireless Keyboard disconnected
```

## Development

### Build Commands

```bash
just build              # Build debug version
just release            # Build release version
just run                # Run the monitor
just inspect            # Build diagnostic tool
just run-inspect <MAC>  # Inspect device properties
just bump-patch         # Bump the patch version in Cargo.toml
just install            # Build release and copy it to ~/.local/bin
just deploy             # bump-patch + install + restart the systemd service
just logs               # Follow the service logs
```

### Project Structure

```
src/
├── main.rs            # Main application logic and server/client modes
├── init.rs            # --init: generate devices.yaml from paired BlueZ devices
├── battery.rs         # Battery querying and caching
├── notification.rs    # Notification system (notify-send, waybar)
├── status.rs          # Device state management and JSON formatting
└── ipc.rs             # Unix socket IPC (server/client communication)
```

## Troubleshooting

### Battery Percentage Not Showing

1. **Check if device supports battery reporting:**
   ```bash
   just run-inspect AA:BB:CC:DD:EE:FF
   ```

2. **Enable BlueZ experimental features** (see Requirements section above)

3. **Check logs** - The application logs battery query attempts:
   ```
   [Battery] My Wireless Keyboard (AA:BB:CC:DD:EE:FF) battery level: 85% (via Battery1)
   [Battery Cache] Updated AA:BB:CC:DD:EE:FF -> 85%
   ```

### Device Not Detected

1. Ensure the device is paired and connected:
   ```bash
   bluetoothctl info <MAC_ADDRESS>
   ```

2. Verify the MAC address format in `devices.yaml` uses colons (`:`)

3. Check BlueZ is running:
   ```bash
   systemctl status bluetooth
   ```

### Notifications Not Appearing

1. Ensure `notify-send` is installed
2. Check dunst or your notification daemon is running
3. Verify icon paths exist (or remove icon references)

### Waybar Not Showing Devices

1. **Check server is running:**
   ```bash
   ps aux | grep bluetooth-battery-monitor
   ```
   You should see two processes: one for the server (no flags) and one for waybar client (`--waybar`)

2. **Test waybar client manually:**
   ```bash
   ./target/debug/bluetooth-battery-monitor --waybar
   ```
   You should see JSON output every second. Press Ctrl+C to stop.

3. **Test Unix socket manually:**
   ```bash
   echo "GET" | nc -U /tmp/bluetooth-battery-monitor.sock
   ```

4. **Check socket exists:**
   ```bash
   ls -la /tmp/bluetooth-battery-monitor.sock
   ```

5. **Verify devices.yaml has all required fields** (shortname, icon, type)

6. **Check waybar logs:**
   ```bash
   journalctl --user -u waybar -f
   ```

## Logging

All logs are written to **stderr** (stdout is reserved for JSON output in client mode).

### Log Levels

**Default logging** (stderr):
- `[Battery Refresh]` - Periodic refresh start/completion
- `[Device]` - Connection state changes
- `[IPC]` - Unix socket server events

**Verbose logging** (`--verbose` flag, stderr):
- `[Battery Cache]` - Cache updates and removals
- `[Battery]` - Battery query operations and details

### Example Output

**Normal mode:**
```
[2025-10-31 14:23:15] Monitoring Bluetooth devices connections...
[2025-10-31 14:23:15] [Battery Refresh] Periodic refresh enabled (interval: 15 minutes)
[2025-10-31 14:25:30] [Device] My Wireless Keyboard Connected! (Battery: 85%)
[2025-10-31 14:38:30] [Battery Refresh] Starting periodic battery refresh for connected devices
[2025-10-31 14:38:32] [Battery Refresh] Completed
```

**Verbose mode** (`-v`):
```
[2025-10-31 14:23:15] Monitoring Bluetooth devices connections...
[2025-10-31 14:23:15] [Battery Cache] Initialized with 15-minute timeout
[2025-10-31 14:23:15] [Battery Refresh] Periodic refresh enabled (interval: 15 minutes)
[2025-10-31 14:25:30] [Battery] My Wireless Keyboard (AA:BB:CC:DD:EE:FF) waiting for Battery1 interface...
[2025-10-31 14:25:31] [Battery] Battery1 interface became available after 1000ms
[2025-10-31 14:25:31] [Battery] My Wireless Keyboard (AA:BB:CC:DD:EE:FF) battery level: 85% (via Battery1)
[2025-10-31 14:25:31] [Battery Cache] Updated AA:BB:CC:DD:EE:FF -> 85%
[2025-10-31 14:25:31] [Device] My Wireless Keyboard Connected! (Battery: 85%)
```

### Redirecting Logs

Since logs go to stderr, you can easily redirect them:

```bash
# Redirect logs to file, keep JSON output on stdout
./target/debug/bluetooth-battery-monitor 2> monitor.log

# Suppress logs (quiet mode)
./target/debug/bluetooth-battery-monitor 2>/dev/null

# Separate logs and output
./target/debug/bluetooth-battery-monitor --waybar > status.json 2> logs.txt
```

## License

[Add your license here]
