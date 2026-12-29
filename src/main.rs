mod battery;
mod init;
mod ipc;
mod notification;
mod status;

use battery::{BATTERY_REFRESH_INTERVAL, BatteryCache, query_battery_percentage};
use chrono::Local;
use clap::Parser;
use ipc::{query_status, start_server};
use notification::{DeviceChange, DeviceInfo, Notifier, icon_for_type, trigger_waybar_refresh};
use serde::{Deserialize, Serialize};
use signal_hook::consts::SIGUSR1;
use signal_hook::iterator::Signals;
use status::StatusManager;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::Connection;

/// Global verbose flag
static VERBOSE: OnceLock<bool> = OnceLock::new();

const APP_VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "+build.", env!("BUILD_NUMBER"));

/// Check if verbose mode is enabled
pub fn is_verbose() -> bool {
    *VERBOSE.get().unwrap_or(&false)
}

/// CLI Arguments
#[derive(Parser, Debug)]
#[command(name = "bluetooth-battery-monitor")]
#[command(about = "Monitor Bluetooth device connections and battery levels", long_about = None)]
#[command(version = APP_VERSION)]
struct Args {
    /// Enable verbose logging
    #[arg(short, long)]
    verbose: bool,

    /// Run in waybar client mode (query status and exit)
    #[arg(long)]
    waybar: bool,

    /// Create devices.yaml from the devices paired with BlueZ, then exit
    #[arg(long, conflicts_with = "waybar")]
    init: bool,

    /// With --init, print the config to stdout instead of writing the file
    #[arg(long, requires = "init")]
    out: bool,

    /// With --init, replace an existing devices.yaml
    #[arg(long, requires = "init", conflicts_with = "out")]
    force: bool,
}

/// Get current timestamp formatted for logging
fn timestamp() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// Log message (always shown) - outputs to stderr
macro_rules! log {
    ($($arg:tt)*) => {
        eprintln!("[{}] {}", timestamp(), format!($($arg)*))
    };
}

/// Log verbose message (only shown with --verbose flag) - outputs to stderr
macro_rules! log_verbose {
    ($($arg:tt)*) => {
        if is_verbose() {
            eprintln!("[{}] {}", timestamp(), format!($($arg)*))
        }
    };
}

/// Device level 1 configuration from the YAML file
#[derive(Debug, Deserialize, Serialize, Clone)]
struct DeviceConfig {
    mac: String,       // MAC address in "XX:XX:XX:XX:XX:XX" format
    name: String,      // Friendly name of the device
    shortname: String, // Short name for display (e.g., waybar)
    icon: String,      // Nerd Font icon for the device type
    #[serde(rename = "type")]
    device_type: String, // Device type: keyboard, mouse, earphone, etc.
    /// Optional icon name or image path for notifications; defaults by type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notification_icon: Option<String>,
}

impl DeviceConfig {
    /// What notifications show about this device.
    fn notification_info(&self) -> DeviceInfo {
        DeviceInfo {
            mac: self.mac.clone(),
            name: self.name.clone(),
            glyph: self.icon.trim().to_string(),
            notification_icon: self
                .notification_icon
                .clone()
                .unwrap_or_else(|| icon_for_type(&self.device_type).to_string()),
        }
    }
}

/// How a device's connection state compares with the previous poll.
#[derive(Debug, PartialEq)]
enum PollOutcome {
    /// First time the device was checked: record it without notifying.
    Initial,
    Changed,
    Unchanged,
}

fn poll_outcome(previous: Option<bool>, connected: bool) -> PollOutcome {
    match previous {
        None => PollOutcome::Initial,
        Some(previous) if previous != connected => PollOutcome::Changed,
        Some(_) => PollOutcome::Unchanged,
    }
}

/// Root configuration structure for the YAML file.
#[derive(Debug, Deserialize, Serialize)]
struct DevicesConfig {
    /// A `devices:` key whose entries are all commented out parses as null.
    #[serde(deserialize_with = "null_as_empty")]
    devices: Vec<DeviceConfig>,
}

fn null_as_empty<'de, D>(deserializer: D) -> Result<Vec<DeviceConfig>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Clone, Copy)]
enum BatteryRefreshTrigger {
    Periodic,
    Signal,
}

impl BatteryRefreshTrigger {
    fn label(self) -> &'static str {
        match self {
            Self::Periodic => "periodic timer",
            Self::Signal => "SIGUSR1",
        }
    }
}

struct PidFile {
    path: PathBuf,
    pid: u32,
}

impl PidFile {
    fn create() -> Result<Self, Box<dyn std::error::Error>> {
        let path = runtime_pid_path();
        let pid = std::process::id();
        fs::write(&path, format!("{pid}\n"))
            .map_err(|e| format!("Failed to write PID file {}: {e}", path.display()))?;
        Ok(Self { path, pid })
    }
}

impl Drop for PidFile {
    fn drop(&mut self) {
        let owns_file = fs::read_to_string(&self.path)
            .ok()
            .and_then(|contents| contents.trim().parse::<u32>().ok())
            == Some(self.pid);

        if owns_file {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn runtime_pid_path() -> PathBuf {
    runtime_pid_path_from(env::var_os("XDG_RUNTIME_DIR"))
}

fn runtime_pid_path_from(runtime_dir: Option<std::ffi::OsString>) -> PathBuf {
    runtime_dir
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("bluetooth-battery-monitor.pid")
}

fn select_refresh_trigger(
    signal_requested: bool,
    periodic_due: bool,
) -> Option<BatteryRefreshTrigger> {
    if signal_requested {
        Some(BatteryRefreshTrigger::Signal)
    } else if periodic_due {
        Some(BatteryRefreshTrigger::Periodic)
    } else {
        None
    }
}

/// Resolve the path to the devices configuration file.
///
/// Uses `$XDG_CONFIG_HOME/bluetooth-battery-monitor/devices.yaml`, falling back to
/// `$HOME/.config/bluetooth-battery-monitor/devices.yaml` when `XDG_CONFIG_HOME` is
/// unset or empty.
fn config_path() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let config_home = match env::var("XDG_CONFIG_HOME") {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        _ => {
            let home = env::var("HOME").map_err(|_| "HOME environment variable not set")?;
            PathBuf::from(home).join(".config")
        }
    };
    Ok(config_home
        .join("bluetooth-battery-monitor")
        .join("devices.yaml"))
}

/// Load device configurations from the YAML file.
fn load_devices_configs() -> Result<Vec<DeviceConfig>, Box<dyn std::error::Error>> {
    let path = config_path()?;
    let config_content = fs::read_to_string(&path)
        .map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;

    let config: DevicesConfig = serde_yml::from_str(&config_content)
        .map_err(|e| format!("Failed to parse {}: {}", path.display(), e))?;

    Ok(config.devices)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Parse CLI arguments
    let args = Args::parse();
    VERBOSE.set(args.verbose).unwrap();

    // Client mode: query status and exit
    if args.waybar {
        return run_client_mode();
    }

    if args.init {
        if let Err(e) = run_init(args.out, args.force) {
            eprintln!("Error: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }

    // Server mode: monitor devices
    run_server_mode()
}

/// Init mode: build devices.yaml from the paired devices, then write or print it.
fn run_init(print_to_stdout: bool, force: bool) -> Result<(), Box<dyn std::error::Error>> {
    let connection = Connection::system()?;
    let devices = init::discover_paired_devices(&connection)?;
    if devices.is_empty() {
        return Err("No paired devices found on hci0. Pair them with bluetoothctl first.".into());
    }

    let config = init::render_config(&devices);
    if print_to_stdout {
        print!("{config}");
        return Ok(());
    }

    let path = config_path()?;
    init::write_config(&path, &config, force)?;

    let watched = devices.iter().filter(|d| init::is_recognized(d)).count();
    let commented = devices.len() - watched;
    eprintln!("Wrote {}", path.display());
    eprintln!("  {watched} device(s) to watch, {commented} more commented out.");
    if watched == 0 {
        eprintln!(
            "  None looked like a keyboard, mouse, gamepad or headset: uncomment the ones you want."
        );
    }
    eprintln!("  Review the short names and icons, then start the monitor.");
    Ok(())
}

/// Client mode: continuously query status from server and print JSON every second
fn run_client_mode() -> Result<(), Box<dyn std::error::Error>> {
    loop {
        let json = match query_status() {
            Ok(json) => json,
            Err(e) => {
                // Output error as valid JSON for waybar
                // eprintln!("[Waybar Client] Error querying status: {}", e);
                let error_output = status::WaybarOutput {
                    text: String::from("⚠ Server offline"),
                    alt: String::new(),
                    tooltip: format!("Connection error: {}", e),
                    class: String::from("error"),
                };
                serde_json::to_string(&error_output)?
            }
        };

        println!("{}", json);
        std::io::stdout().flush()?;
        thread::sleep(Duration::from_secs(1));
    }
}

/// Server mode: monitor Bluetooth devices and serve status
fn run_server_mode() -> Result<(), Box<dyn std::error::Error>> {
    // Load devices configurations from YAML file
    let devices = match load_devices_configs() {
        Ok(configs) => configs,
        Err(e) => {
            eprintln!("Error loading devices configurations: {}", e);
            eprintln!(
                "Run `bluetooth-battery-monitor --init` to create it from your paired devices."
            );
            std::process::exit(1);
        }
    };

    if devices.is_empty() {
        let path = config_path()?;
        eprintln!("No devices configured in {}", path.display());
        std::process::exit(1);
    }

    let refresh_requested = Arc::new(AtomicBool::new(false));
    let mut signals = Signals::new([SIGUSR1])?;
    {
        let refresh_requested = Arc::clone(&refresh_requested);
        thread::spawn(move || {
            for _ in signals.forever() {
                log!("[Signal] Received SIGUSR1; battery refresh requested");
                refresh_requested.store(true, Ordering::Release);
            }
        });
    }
    let pid_file = PidFile::create()?;
    log!(
        "[Signal] Send SIGUSR1 to PID {} to refresh battery data",
        pid_file.pid
    );

    println!("Loaded {} devices(s) from configuration:", devices.len());
    for kb in &devices {
        println!("  - {} ({})", kb.name, kb.mac);
    }

    // Initialize status manager
    let status_manager = Arc::new(StatusManager::new());
    let notifier = Notifier::start();

    // Start Unix socket server
    start_server(Arc::clone(&status_manager))?;

    // Initialize device states
    for device in &devices {
        status_manager.update_device(
            device.mac.clone(),
            device.name.clone(),
            device.shortname.clone(),
            device.icon.clone(),
            device.device_type.clone(),
            false,
            None,
        );
    }

    // Start cycling timer (every 2 seconds)
    {
        let status_manager = Arc::clone(&status_manager);
        thread::spawn(move || {
            loop {
                thread::sleep(Duration::from_secs(2));
                status_manager.cycle();
            }
        });
    }

    let connection = Connection::system()?;
    let mut previous_states: HashMap<String, bool> = HashMap::new();
    let mut battery_cache = BatteryCache::new();
    let mut last_battery_refresh = Instant::now();

    log!("Starting bluetooth-battery-monitor {APP_VERSION}");
    log!("Monitoring Bluetooth devices connections...");
    log_verbose!("[Battery Cache] Initialized with 15-minute timeout");
    log!(
        "[Battery Refresh] Periodic refresh enabled (interval: {} minutes)",
        BATTERY_REFRESH_INTERVAL.as_secs() / 60
    );

    // Main event loop to monitor device connections
    loop {
        let signal_requested = refresh_requested.swap(false, Ordering::Acquire);
        let periodic_due = last_battery_refresh.elapsed() >= BATTERY_REFRESH_INTERVAL;
        if let Some(trigger) = select_refresh_trigger(signal_requested, periodic_due) {
            refresh_connected_batteries(
                &devices,
                &connection,
                &status_manager,
                &mut battery_cache,
                &notifier,
                trigger,
            );
            last_battery_refresh = Instant::now();
        }
        let mut changes = Vec::new();
        let mut battery_levels = Vec::new();
        for kb in &devices {
            let device_path = format!("/org/bluez/hci0/dev_{}", kb.mac.replace(':', "_"));

            // Create a proxy for the specific device
            let device_proxy = zbus::blocking::Proxy::new(
                &connection,
                "org.bluez",
                device_path,
                "org.bluez.Device1",
            )?;

            // Check if the device is connected
            if let Ok(connected) = device_proxy.get_property::<bool>("Connected") {
                let outcome = poll_outcome(previous_states.get(&kb.mac).copied(), connected);
                if outcome == PollOutcome::Unchanged {
                    continue;
                }

                let battery_percentage = if connected {
                    // Device connected - query battery or use cache
                    battery_cache.get(&kb.mac).or_else(|| {
                        // Cache miss or expired - query from device
                        let percentage = query_battery_percentage(&connection, &kb.mac, &kb.name);
                        if let Some(pct) = percentage {
                            battery_cache.update(kb.mac.clone(), &kb.name, pct);
                        }
                        percentage
                    })
                } else {
                    // Device disconnected - remove from cache
                    battery_cache.remove(&kb.mac);
                    None
                };

                status_manager.update_device(
                    kb.mac.clone(),
                    kb.name.clone(),
                    kb.shortname.clone(),
                    kb.icon.clone(),
                    kb.device_type.clone(),
                    connected,
                    battery_percentage,
                );

                let state = if connected {
                    "Connected"
                } else {
                    "Disconnected"
                };
                let battery_text = battery_percentage
                    .map(|pct| format!(" ({pct}%)"))
                    .unwrap_or_default();
                if outcome == PollOutcome::Initial {
                    log!(
                        "[Device] Initially {}: {}{battery_text}",
                        state.to_lowercase(),
                        kb.name
                    );
                } else {
                    log!("[Device] {state}: {}{battery_text}", kb.name);
                    changes.push(DeviceChange {
                        device: kb.notification_info(),
                        connected,
                        battery: battery_percentage,
                    });
                }
                if let Some(pct) = battery_percentage {
                    battery_levels.push((kb.notification_info(), pct));
                }

                previous_states.insert(kb.mac.clone(), connected);
            }
        }

        // One notification for everything that changed in this poll, then any
        // low battery alerts, so a device connecting low shows both in order.
        if !changes.is_empty() {
            notifier.devices_changed(changes);
            trigger_waybar_refresh();
        }
        for (device, pct) in battery_levels {
            notifier.battery_level(device, pct);
        }

        // Sleep for a bit before checking again (polling approach)
        thread::sleep(Duration::from_millis(500));
    }
}

fn refresh_connected_batteries(
    devices: &[DeviceConfig],
    connection: &Connection,
    status_manager: &StatusManager,
    battery_cache: &mut BatteryCache,
    notifier: &Notifier,
    trigger: BatteryRefreshTrigger,
) {
    log!(
        "[Battery Refresh] Starting refresh for connected devices (trigger: {})",
        trigger.label()
    );

    let connected_devices: Vec<_> = devices
        .iter()
        .filter(|device| {
            let device_path = format!("/org/bluez/hci0/dev_{}", device.mac.replace(':', "_"));
            zbus::blocking::Proxy::new(connection, "org.bluez", device_path, "org.bluez.Device1")
                .and_then(|proxy| proxy.get_property::<bool>("Connected"))
                .unwrap_or(false)
        })
        .cloned()
        .collect();

    let handles: Vec<_> = connected_devices
        .into_iter()
        .map(|device| {
            thread::spawn(move || {
                let conn = Connection::system().ok()?;
                let percentage = query_battery_percentage(&conn, &device.mac, &device.name)?;
                Some((device, percentage))
            })
        })
        .collect();

    for handle in handles {
        if let Ok(Some((device, percentage))) = handle.join() {
            battery_cache.update(device.mac.clone(), &device.name, percentage);
            notifier.battery_level(device.notification_info(), percentage);
            status_manager.update_device(
                device.mac,
                device.name,
                device.shortname,
                device.icon,
                device.device_type,
                true,
                Some(percentage),
            );
        }
    }

    log!("[Battery Refresh] Completed (trigger: {})", trigger.label());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn runtime_pid_path_uses_xdg_runtime_directory() {
        assert_eq!(
            runtime_pid_path_from(Some(OsString::from("/run/user/1000"))),
            PathBuf::from("/run/user/1000/bluetooth-battery-monitor.pid")
        );
    }

    #[test]
    fn runtime_pid_path_falls_back_to_tmp() {
        assert_eq!(
            runtime_pid_path_from(None),
            PathBuf::from("/tmp/bluetooth-battery-monitor.pid")
        );
    }

    #[test]
    fn signal_refresh_takes_priority_over_periodic_refresh() {
        let trigger = select_refresh_trigger(true, true).unwrap();
        assert!(matches!(trigger, BatteryRefreshTrigger::Signal));
    }

    #[test]
    fn no_refresh_is_selected_when_neither_trigger_is_ready() {
        assert!(select_refresh_trigger(false, false).is_none());
    }

    #[test]
    fn first_poll_records_state_without_notifying() {
        assert_eq!(poll_outcome(None, true), PollOutcome::Initial);
        assert_eq!(poll_outcome(None, false), PollOutcome::Initial);
    }

    #[test]
    fn later_polls_notify_only_on_a_state_change() {
        assert_eq!(poll_outcome(Some(false), true), PollOutcome::Changed);
        assert_eq!(poll_outcome(Some(true), false), PollOutcome::Changed);
        assert_eq!(poll_outcome(Some(true), true), PollOutcome::Unchanged);
    }

    #[test]
    fn notification_icon_defaults_by_type_and_can_be_overridden() {
        let yaml = r#"
devices:
  - mac: "AA:BB:CC:DD:EE:01"
    name: "Mouse"
    shortname: "M"
    icon: "x "
    type: mouse
  - mac: "AA:BB:CC:DD:EE:02"
    name: "Keyboard"
    shortname: "K"
    icon: "y "
    type: keyboard
    notification_icon: "/tmp/keyboard.png"
"#;
        let config: DevicesConfig = serde_yml::from_str(yaml).unwrap();
        let infos: Vec<_> = config
            .devices
            .iter()
            .map(DeviceConfig::notification_info)
            .collect();

        assert_eq!(infos[0].notification_icon, "input-mouse");
        assert_eq!(infos[0].glyph, "x");
        assert_eq!(infos[1].notification_icon, "/tmp/keyboard.png");
    }

    #[test]
    fn app_version_contains_a_numeric_build_number() {
        let (package_version, build_number) = APP_VERSION.split_once("+build.").unwrap();
        assert_eq!(package_version, env!("CARGO_PKG_VERSION"));
        assert!(build_number.parse::<u64>().is_ok());
    }
}
