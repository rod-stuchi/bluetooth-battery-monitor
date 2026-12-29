# Bluetooth Battery Monitor

A Rust-based Bluetooth device monitor that tracks connection status for configured devices (keyboards, mice, etc.) and provides desktop notifications with battery percentage information on Linux/Wayland systems. Features Waybar integration with JSON output for status bar display.

## Features

- 🔌 **Real-time Connection Monitoring** - Tracks Bluetooth device connections via D-Bus/BlueZ
- 🔋 **Battery Percentage Display** - Shows battery level in notifications (when supported by device)
- 💾 **Smart Caching** - 15-minute battery cache to minimize D-Bus queries
- 🔔 **Desktop Notifications** - One notification per burst of connection changes, sent over D-Bus to any notification daemon
- 📊 **Waybar Integration** - JSON output with Pango markup for status bar display
- 🔄 **Device Cycling** - Automatically cycles through multiple devices of the same type
- 🧵 **Parallel Battery Queries** - Multi-threaded battery updates for better performance
- 🔌 **Unix Socket IPC** - Client-server architecture for efficient status queries
- ⚙️ **Configuration-Driven** - Easy YAML-based device management with Nerd Font icons
- 🔍 **Verbose Logging** - Optional detailed logging with `--verbose` flag
- 🖱️ **On-Demand Refresh** - Send `SIGUSR1` to refresh connected-device batteries immediately
- 🏷️ **Release Build Numbers** - Embeds a locally incrementing build number in release binaries
- 🧰 **Config Generator** - `--init` builds `devices.yaml` from the devices paired with BlueZ
- 🪫 **Low Battery Alerts** - A device at 20% or less stands out in Waybar and raises an alert at 20%, 10% and 5%
- 🚀 **One-Command Deploy** - `just deploy` installs to `~/.local/bin` and restarts the systemd service

## Requirements

- Linux with Wayland
- BlueZ daemon running
- A notification daemon on the session D-Bus (mako, dunst, swaync, …)
- `pkill` command
- Rust toolchain (for building)
- [`just`](https://github.com/casey/just) (for the build and deploy recipes)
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

2. Build and install the binary to `~/.local/bin` (make sure it is on your `PATH`):
```bash
just install
```

Each release-profile Cargo invocation increments the local `.build-number`
counter, including repeated builds where no source files changed. The counter is
not committed and is embedded alongside the package version:

```bash
bluetooth-battery-monitor --version
# bluetooth-battery-monitor 0.1.2+build.8
```

Debug builds use the current counter without incrementing it.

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
- **notification_icon**: Icon name or image path for this device's notifications
  (optional; defaults to an icon for its type, see [Desktop Notifications](#desktop-notifications))

### Finding Your Device MAC Address

You can find MAC addresses using:
```bash
bluetoothctl devices
```

Or inspect a connected device:
```bash
just run-inspect <MAC_ADDRESS>
```

## Run as a systemd user service

Create `~/.config/systemd/user/bluetooth-battery-monitor.service`:

```ini
[Unit]
Description=Bluetooth Battery Monitor (Waybar widget)
PartOf=graphical-session.target
After=graphical-session.target

[Service]
ExecStart=%h/.local/bin/bluetooth-battery-monitor
ExecReload=kill -USR1 $MAINPID
Restart=on-failure

[Install]
WantedBy=graphical-session.target
```

`ExecReload` makes `systemctl --user reload bluetooth-battery-monitor.service`
refresh battery data (see [Refresh Battery Data on Demand](#refresh-battery-data-on-demand)).

Start it once `devices.yaml` is in place:

```bash
systemctl --user daemon-reload
systemctl --user enable --now bluetooth-battery-monitor.service
```

### Updating

```bash
just deploy
```

`just deploy` bumps the patch version in `Cargo.toml`, builds the release
binary, copies it to `~/.local/bin/bluetooth-battery-monitor`, reloads the
systemd user daemon, restarts the service and checks that it is running. The
binary is swapped in with a rename, so a running Waybar client keeps working
during the copy.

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
1. Load configured devices from `~/.config/bluetooth-battery-monitor/devices.yaml`
2. Monitor connection status every 500ms
3. Send desktop notifications on state changes (the state found at startup is recorded silently)
4. Display battery percentage (if available)
5. Start Unix socket server on `/tmp/bluetooth-battery-monitor.sock`
6. Cycle through devices every 2 seconds (for multiple devices of same type)
7. Refresh battery info for connected devices every 2 minutes (cached values expire after 15 minutes)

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

Notifications go straight to the notification daemon over the session D-Bus
(`org.freedesktop.Notifications`), with the app name `bluetooth-battery-monitor`
for daemon rules.

**Connection changes** share one notification. The first change shows at once;
changes that follow while it is still on screen update it in place, so a resume
that reconnects several devices ends up as a single list:

```
2 connected
󰌌 Logitech K380s  95%
󰍽 M720 Triathlon  100%
```

Disconnected devices are faded, and the title counts both (`1 connected ·
1 disconnected`). The notification stays 4 seconds when a device connected, or
1.8 seconds when everything listed disconnected; a click dismisses it. Devices
that are already connected when the monitor starts are recorded without a
notification, so restarts (including `just deploy`) stay quiet.

**Low battery alerts** are separate, critical-urgency notifications with a
battery bar. A connected device alerts once each at 20%, 10% and 5%; the alert
stays until clicked, and closes itself when the device charges above 25%.

**Icons** follow the device type: `input-keyboard`, `input-mouse`,
`audio-headphones` (`earphone`), `input-gaming` (`gamepad`), and
`network-bluetooth` otherwise or for a mixed list. Set `notification_icon` on a
device in `devices.yaml` to use another icon name or an image path.

mako only looks icon names up in `hicolor`, so point it at your icon theme, and
give the critical alerts their own colors:

```ini
[app-name="bluetooth-battery-monitor"]
icon-path=/usr/share/icons/breeze-dark:/usr/share/icons/Adwaita

[app-name="bluetooth-battery-monitor" urgency=critical]
background-color=#bd2c40cc
border-color=#741624c8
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
├── notification.rs    # D-Bus notifications, low battery alerts, waybar refresh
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

3. **Check logs** (`just logs`) - Run with `--verbose` to see battery query attempts:
   ```
   [Battery] My Wireless Keyboard (AA:BB:CC:DD:EE:FF) battery level: 85% (via Battery1)
   [Battery Cache] Updated AA:BB:CC:DD:EE:FF ->  85% (My Wireless Keyboard)
   ```

### Device Not Detected

1. Ensure the device is paired and connected:
   ```bash
   bluetoothctl info <MAC_ADDRESS>
   ```

2. Verify the device is in `devices.yaml` and its MAC address uses colons (`:`).
   `bluetooth-battery-monitor --init --out` prints what BlueZ reports for your
   paired devices, without touching your config.

3. Check BlueZ is running:
   ```bash
   systemctl status bluetooth
   ```

### Notifications Not Appearing

1. Check a notification daemon is on the session bus:
   ```bash
   busctl --user status org.freedesktop.Notifications
   ```
2. Look for `[Notification]` errors in `just logs`
3. Icons missing in mako: set `icon-path` (see [Desktop Notifications](#desktop-notifications))

### Waybar Not Showing Devices

1. **Check server is running.** If the bar shows `⚠ Server offline`, the server
   isn't running or can't be reached:
   ```bash
   systemctl --user status bluetooth-battery-monitor.service
   just logs
   ```
   A missing config is a common cause: run `bluetooth-battery-monitor --init`.

   You should see two processes: one for the server (no flags) and one for the
   waybar client (`--waybar`):
   ```bash
   pgrep -af bluetooth-battery-monitor
   ```

2. **Test waybar client manually:**
   ```bash
   bluetooth-battery-monitor --waybar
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

Logs are written to **stderr**. In client mode stdout carries only the JSON; in
server mode stdout only gets the list of loaded devices at startup.

### Log Levels

**Default logging** (stderr):
- `[Battery Refresh]` - Refresh start/completion and what triggered it
- `[Battery Cache]` - Battery level updates (highlighted in yellow when the value changed)
- `[Device]` - Connection state changes, and each device's state at startup
- `[Notification]` - Failures to reach the notification daemon
- `[Signal]` - `SIGUSR1` refresh requests
- `[IPC]` - Unix socket server events

**Verbose logging** (`--verbose` flag, stderr):
- `[Battery Cache]` - Cache initialization and removals
- `[Battery]` - Battery query operations and details

### Example Output

**Normal mode:**
```
[2025-10-31 14:23:15] [Signal] Send SIGUSR1 to PID 12345 to refresh battery data
[IPC] Unix socket server listening on /tmp/bluetooth-battery-monitor.sock
[2025-10-31 14:23:15] Starting bluetooth-battery-monitor 0.1.2+build.8
[2025-10-31 14:23:15] Monitoring Bluetooth devices connections...
[2025-10-31 14:23:15] [Battery Refresh] Periodic refresh enabled (interval: 2 minutes)
[2025-10-31 14:23:15] [Device] Initially disconnected: My Wireless Keyboard
[2025-10-31 14:25:30] [Battery Cache] Updated AA:BB:CC:DD:EE:FF ->  85% (My Wireless Keyboard)
[2025-10-31 14:25:30] [Device] Connected: My Wireless Keyboard (85%)
[2025-10-31 14:27:15] [Battery Refresh] Starting refresh for connected devices (trigger: periodic timer)
[2025-10-31 14:27:17] [Battery Cache] Updated AA:BB:CC:DD:EE:FF ->  85% (My Wireless Keyboard)
[2025-10-31 14:27:17] [Battery Refresh] Completed (trigger: periodic timer)
```

**Verbose mode** (`-v`):
```
[2025-10-31 14:23:15] Monitoring Bluetooth devices connections...
[2025-10-31 14:23:15] [Battery Cache] Initialized with 15-minute timeout
[2025-10-31 14:23:15] [Battery Refresh] Periodic refresh enabled (interval: 2 minutes)
[2025-10-31 14:25:30] [Battery] My Wireless Keyboard (AA:BB:CC:DD:EE:FF) waiting for Battery1 interface...
[2025-10-31 14:25:31] [Battery] Battery1 interface became available after 1000ms
[2025-10-31 14:25:31] [Battery] My Wireless Keyboard (AA:BB:CC:DD:EE:FF) battery level: 85% (via Battery1)
[2025-10-31 14:25:31] [Battery Cache] Updated AA:BB:CC:DD:EE:FF ->  85% (My Wireless Keyboard)
[2025-10-31 14:25:31] [Device] Connected: My Wireless Keyboard (85%)
```

### Redirecting Logs

Since logs go to stderr, you can easily redirect them:

```bash
# Server: send logs to a file
bluetooth-battery-monitor 2> monitor.log

# Server: suppress logs
bluetooth-battery-monitor 2>/dev/null

# Client: JSON to one file, errors to another
bluetooth-battery-monitor --waybar > status.json 2> logs.txt
```

## License

[Add your license here]
