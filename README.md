# Keyboard Bluetooth Monitor

A Rust-based Bluetooth device monitor that tracks connection status for configured devices (keyboards, mice, etc.) and provides desktop notifications with battery percentage information on Linux/Wayland systems.

## Features

- 🔌 **Real-time Connection Monitoring** - Tracks Bluetooth device connections via D-Bus/BlueZ
- 🔋 **Battery Percentage Display** - Shows battery level in notifications (when supported by device)
- 💾 **Smart Caching** - 15-minute battery cache to minimize D-Bus queries
- 🔔 **Desktop Notifications** - Uses notify-send with custom icons and dunst integration
- 🎯 **Waybar Integration** - Automatically refreshes waybar on device state changes
- ⚙️ **Configuration-Driven** - Easy YAML-based device management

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
cd keyboard-bluetooth-monitor
```

2. Build the project:
```bash
cargo build --release
```

3. Set up notification icons (optional):
```bash
mkdir -p ~/.scripts
# Place your on/off icons at:
# ~/.scripts/keyboard-google-ai-on.jpeg
# ~/.scripts/keyboard-google-ai-off.jpeg
```

## Configuration

Create a `devices.yaml` file in the project root directory with your Bluetooth devices:

```yaml
devices:
  - mac: "AA:BB:CC:DD:EE:FF"
    name: "My Wireless Keyboard"
    type: keyboard
  - mac: "11:22:33:44:55:66"
    name: "Office Keyboard"
    type: keyboard
  - mac: "99:88:77:66:55:44"
    name: "Bluetooth Mouse"
    type: mouse
```

### Configuration Fields

- **mac**: Bluetooth MAC address in `XX:XX:XX:XX:XX:XX` format (required)
- **name**: Friendly device name for notifications (required)
- **type**: Device type (optional, for organization only)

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

### Running the Monitor

Using just (recommended):
```bash
just run
```

Or directly:
```bash
./target/debug/keyboard-bluetooth-monitor
```

The application will:
1. Load configured devices from `devices.yaml`
2. Monitor connection status every 500ms
3. Send notifications on state changes
4. Display battery percentage (if available)
5. Trigger waybar refresh signals

### Example Notification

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
```

### Project Structure

```
src/
├── main.rs            # Main application logic
├── battery.rs         # Battery querying and caching
└── notification.rs    # Notification system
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

## Logging

The application provides detailed logs:

- `[Battery]` - Battery query operations
- `[Battery Cache]` - Cache updates and removals
- `[Device]` - Connection state changes

Example output:
```
Loaded 3 devices(s) from configuration:
  - My Wireless Keyboard (AA:BB:CC:DD:EE:FF)
  - Office Keyboard (11:22:33:44:55:66)
  - Bluetooth Mouse (99:88:77:66:55:44)
Monitoring Bluetooth devices connections...
[Battery Cache] Initialized with 15-minute timeout
[Battery] My Wireless Keyboard (AA:BB:CC:DD:EE:FF) waiting for Battery1 interface...
[Battery] Battery1 interface became available after 1000ms
[Battery] My Wireless Keyboard (AA:BB:CC:DD:EE:FF) battery level: 100% (via Battery1)
[Battery Cache] Updated AA:BB:CC:DD:EE:FF -> 100%
[Device] My Wireless Keyboard Connected! (Battery: 100%)
```

## License

[Add your license here]
