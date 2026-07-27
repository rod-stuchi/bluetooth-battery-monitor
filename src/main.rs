mod battery;
mod ipc;
mod notification;
mod status;

use battery::{BATTERY_REFRESH_INTERVAL, BatteryCache, query_battery_percentage};
use chrono::Local;
use clap::Parser;
use ipc::{query_status, start_server};
use notification::{send_notification, trigger_waybar_refresh};
use serde::{Deserialize, Serialize};
use status::StatusManager;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::Connection;

/// Global verbose flag
static VERBOSE: OnceLock<bool> = OnceLock::new();

/// Check if verbose mode is enabled
pub fn is_verbose() -> bool {
    *VERBOSE.get().unwrap_or(&false)
}

/// CLI Arguments
#[derive(Parser, Debug)]
#[command(name = "keyboard-bluetooth-monitor")]
#[command(about = "Monitor Bluetooth device connections and battery levels", long_about = None)]
struct Args {
    /// Enable verbose logging
    #[arg(short, long)]
    verbose: bool,

    /// Run in waybar client mode (query status and exit)
    #[arg(long)]
    waybar: bool,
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
}

/// Root configuration structure for the YAML file.
#[derive(Debug, Deserialize, Serialize)]
struct DevicesConfig {
    devices: Vec<DeviceConfig>,
}

/// Resolve the path to the devices configuration file.
///
/// Uses `$XDG_CONFIG_HOME/bt-device-monitor/devices.yaml`, falling back to
/// `$HOME/.config/bt-device-monitor/devices.yaml` when `XDG_CONFIG_HOME` is
/// unset or empty.
fn config_path() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let config_home = match env::var("XDG_CONFIG_HOME") {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        _ => {
            let home = env::var("HOME").map_err(|_| "HOME environment variable not set")?;
            PathBuf::from(home).join(".config")
        }
    };
    Ok(config_home.join("bt-device-monitor").join("devices.yaml"))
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

    // Server mode: monitor devices
    run_server_mode()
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
                "Make sure ~/.config/bt-device-monitor/devices.yaml exists with the correct format."
            );
            std::process::exit(1);
        }
    };

    if devices.is_empty() {
        eprintln!("No devices configured in devices.yaml");
        std::process::exit(1);
    }

    println!("Loaded {} devices(s) from configuration:", devices.len());
    for kb in &devices {
        println!("  - {} ({})", kb.name, kb.mac);
    }

    // Initialize status manager
    let status_manager = Arc::new(StatusManager::new());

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

    log!("Monitoring Bluetooth devices connections...");
    log_verbose!("[Battery Cache] Initialized with 15-minute timeout");
    log!(
        "[Battery Refresh] Periodic refresh enabled (interval: {} minutes)",
        BATTERY_REFRESH_INTERVAL.as_secs() / 60
    );

    // Main event loop to monitor device connections
    loop {
        // Periodic battery refresh for connected devices (parallel using threads)
        if last_battery_refresh.elapsed() >= BATTERY_REFRESH_INTERVAL {
            // log!("[Battery Refresh] Starting periodic battery refresh for connected devices");

            // Collect connected devices first
            let mut connected_devices = Vec::new();
            for kb in &devices {
                let device_path = format!("/org/bluez/hci0/dev_{}", kb.mac.replace(':', "_"));
                if let Ok(device_proxy) = zbus::blocking::Proxy::new(
                    &connection,
                    "org.bluez",
                    device_path,
                    "org.bluez.Device1",
                ) {
                    if let Ok(connected) = device_proxy.get_property::<bool>("Connected") {
                        if connected {
                            connected_devices.push(kb.clone());
                        }
                    }
                }
            }

            // Spawn threads to query battery in parallel
            let handles: Vec<_> = connected_devices
                .into_iter()
                .map(|device| {
                    thread::spawn(move || {
                        // Each thread creates its own D-Bus connection
                        if let Ok(conn) = Connection::system() {
                            if let Some(percentage) =
                                query_battery_percentage(&conn, &device.mac, &device.name)
                            {
                                return Some((device, percentage));
                            }
                        }
                        None
                    })
                })
                .collect();

            // Collect results and update cache + status manager
            for handle in handles {
                if let Ok(Some((device, percentage))) = handle.join() {
                    battery_cache.update(device.mac.clone(), &device.name, percentage);

                    // Update status manager
                    status_manager.update_device(
                        device.mac,
                        device.name,
                        device.shortname,
                        device.icon,
                        device.device_type,
                        true, // connected
                        Some(percentage),
                    );
                }
            }

            last_battery_refresh = Instant::now();
            // log!("[Battery Refresh] Completed");
        }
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
                let previous_state = previous_states.get(&kb.mac).copied().unwrap_or(false);

                // Only notify if state has changed
                if connected != previous_state {
                    // Handle battery percentage
                    let battery_percentage = if connected {
                        // Device connected - query battery or use cache
                        battery_cache.get(&kb.mac).or_else(|| {
                            // Cache miss or expired - query from device
                            let percentage =
                                query_battery_percentage(&connection, &kb.mac, &kb.name);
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

                    // Update status manager
                    status_manager.update_device(
                        kb.mac.clone(),
                        kb.name.clone(),
                        kb.shortname.clone(),
                        kb.icon.clone(),
                        kb.device_type.clone(),
                        connected,
                        battery_percentage,
                    );

                    let battery_text = battery_percentage
                        .map(|pct| format!(" ({:<4})", format!("{}%", pct)))
                        .unwrap_or_default();

                    let title_notify = if connected {
                        format!("Connected! 🔋{battery_text}")
                    } else {
                        String::from("Disconnected")
                    };

                    let body_notify = if connected {
                        format!("{}", kb.name)
                    } else {
                        format!("{}", kb.name)
                    };

                    // Determine the notification icon based on connection status.
                    let home_dir = env::var("HOME").unwrap_or_else(|_| "/".to_string());
                    let icon_path = if connected {
                        format!("{}/.scripts/keyboard-google-ai-on.jpeg", home_dir)
                    } else {
                        format!("{}/.scripts/keyboard-google-ai-off.jpeg", home_dir)
                    };

                    log!("[Device] {} {}", title_notify, body_notify);

                    let timeout_ms = if connected { 500 } else { 1800 };

                    // Send desktop notification
                    send_notification(&title_notify, &body_notify, &icon_path, timeout_ms);
                    trigger_waybar_refresh();

                    // Replicate the original script's loop for "Connected" messages.
                    if connected {
                        let end_time = std::time::Instant::now() + Duration::from_secs(4);
                        while std::time::Instant::now() < end_time {
                            send_notification(&title_notify, &body_notify, &icon_path, 500);
                            trigger_waybar_refresh();
                            thread::sleep(Duration::from_millis(100));
                        }
                    }

                    // Update the previous state
                    previous_states.insert(kb.mac.clone(), connected);
                }
            }
        }

        // Sleep for a bit before checking again (polling approach)
        thread::sleep(Duration::from_millis(500));
    }
}
