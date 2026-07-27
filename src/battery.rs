use chrono::Local;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use zbus::blocking::Connection;

/// Get current timestamp formatted for logging
fn timestamp() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// Check if verbose mode is enabled (from main)
fn is_verbose() -> bool {
    crate::is_verbose()
}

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

/// Cache timeout duration - 15 minutes
pub const BATTERY_CACHE_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// Battery refresh interval for connected devices
pub const BATTERY_REFRESH_INTERVAL: Duration = Duration::from_secs(2 * 60);

/// Battery information for a device
#[derive(Debug, Clone)]
pub struct BatteryInfo {
    pub percentage: u8,
    pub cached_at: Instant,
}

impl BatteryInfo {
    /// Check if the cached battery info is still valid
    pub fn is_valid(&self) -> bool {
        self.cached_at.elapsed() < BATTERY_CACHE_TIMEOUT
    }
}

/// Battery cache for all monitored devices
pub struct BatteryCache {
    cache: HashMap<String, BatteryInfo>,
}

impl BatteryCache {
    /// Create a new empty battery cache
    pub fn new() -> Self {
        Self {
            cache: HashMap::new(),
        }
    }

    /// Get battery percentage for a device (if cached and valid)
    pub fn get(&self, mac: &str) -> Option<u8> {
        self.cache.get(mac).and_then(|info| {
            if info.is_valid() {
                Some(info.percentage)
            } else {
                None
            }
        })
    }

    /// Update battery percentage for a device
    pub fn update(&mut self, mac: String, name: &str, percentage: u8) {
        // Check if percentage has changed from previous value
        let is_changed = self
            .cache
            .get(&mac)
            .map(|old_info| old_info.percentage != percentage)
            .unwrap_or(true); // Consider it changed if no previous value exists

        if is_changed {
            // Print with yellow background for changed values
            log!(
                "\x1b[93m[Battery Cache] Updated {} -> {:3}% ({})\x1b[0m",
                mac,
                percentage,
                name
            );
        } else {
            log!(
                "[Battery Cache] Updated {} -> {:3}% ({})",
                mac,
                percentage,
                name
            );
        }

        self.cache.insert(
            mac,
            BatteryInfo {
                percentage,
                cached_at: Instant::now(),
            },
        );
    }

    /// Remove a device from cache (e.g., when disconnected)
    pub fn remove(&mut self, mac: &str) {
        if self.cache.remove(mac).is_some() {
            log_verbose!("[Battery Cache] Removed {} (device disconnected)", mac);
        }
    }
}

/// Query battery percentage from a Bluetooth device via D-Bus
///
/// Returns `None` if the device doesn't support battery reporting or if query fails
pub fn query_battery_percentage(
    connection: &Connection,
    mac: &str,
    device_name: &str,
) -> Option<u8> {
    let device_path = format!("/org/bluez/hci0/dev_{}", mac.replace(':', "_"));

    // Try Method 1: Battery1 interface (standard BlueZ battery interface)
    // Sometimes the Battery1 interface takes a moment to become available after connection
    // So we'll retry multiple times with increasing delays
    let retry_delays = [0, 500, 1000, 1500, 2000]; // milliseconds

    for (attempt, &delay) in retry_delays.iter().enumerate() {
        if delay > 0 {
            if attempt == 1 {
                log_verbose!(
                    "[Battery] {} ({}) waiting for Battery1 interface...",
                    device_name,
                    mac
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(delay));
        }

        if let Ok(battery_proxy) = zbus::blocking::Proxy::new(
            connection,
            "org.bluez",
            device_path.clone(),
            "org.bluez.Battery1",
        ) {
            if let Ok(percentage) = battery_proxy.get_property::<u8>("Percentage") {
                if attempt > 0 {
                    log_verbose!(
                        "[Battery] Battery1 interface became available after {}ms",
                        delay
                    );
                }
                log_verbose!(
                    "[Battery] {} ({}) battery level: {}% (via Battery1)",
                    device_name,
                    mac,
                    percentage
                );
                return Some(percentage);
            }
        }
    }

    // Try Method 2: Check Device1 interface for Battery property
    // Some devices expose battery info directly on the Device1 interface
    if let Ok(device_proxy) = zbus::blocking::Proxy::new(
        connection,
        "org.bluez",
        device_path.clone(),
        "org.bluez.Device1",
    ) {
        // Try to get "Percentage" property directly
        if let Ok(percentage) = device_proxy.get_property::<u8>("Percentage") {
            log_verbose!(
                "[Battery] {} ({}) battery level: {}% (via Device1.Percentage)",
                device_name,
                mac,
                percentage
            );
            return Some(percentage);
        }
    }

    log_verbose!(
        "[Battery] {} ({}) does not expose battery information via BlueZ",
        device_name,
        mac
    );
    None
}
