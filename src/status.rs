use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Device state information
#[derive(Debug, Clone)]
pub struct DeviceState {
    #[allow(dead_code)]
    pub mac: String,
    pub name: String,
    pub shortname: String,
    pub icon: String,
    pub device_type: String,
    pub connected: bool,
    pub battery_percentage: Option<u8>,
    #[allow(dead_code)]
    pub last_updated: Instant,
}

/// Waybar output format
#[derive(Serialize)]
pub struct WaybarOutput {
    pub text: String,
    pub alt: String,
    pub tooltip: String,
    pub class: String,
}

/// Shared status manager for all devices
pub struct StatusManager {
    devices: Arc<Mutex<HashMap<String, DeviceState>>>,
    cycle_indices: Arc<Mutex<HashMap<String, usize>>>, // cycle index per device type
}

impl StatusManager {
    pub fn new() -> Self {
        Self {
            devices: Arc::new(Mutex::new(HashMap::new())),
            cycle_indices: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Update device state
    pub fn update_device(
        &self,
        mac: String,
        name: String,
        shortname: String,
        icon: String,
        device_type: String,
        connected: bool,
        battery_percentage: Option<u8>,
    ) {
        let mut devices = self.devices.lock().unwrap();
        devices.insert(
            mac.clone(),
            DeviceState {
                mac,
                name,
                shortname,
                icon,
                device_type,
                connected,
                battery_percentage,
                last_updated: Instant::now(),
            },
        );
    }

    /// Increment cycle index for all device types (called every 2 seconds)
    pub fn cycle(&self) {
        let devices = self.devices.lock().unwrap();
        let mut cycle_indices = self.cycle_indices.lock().unwrap();

        // Group devices by type and count connected devices
        let mut type_counts: HashMap<String, usize> = HashMap::new();
        for device in devices.values() {
            if device.connected {
                *type_counts.entry(device.device_type.clone()).or_insert(0) += 1;
            }
        }

        // Increment cycle index for types with multiple connected devices
        for (device_type, count) in type_counts.iter() {
            if *count > 1 {
                let current_index = cycle_indices.entry(device_type.clone()).or_insert(0);
                *current_index = (*current_index + 1) % count;
            }
        }
    }

    /// Format output as Waybar JSON with Pango markup
    pub fn format_waybar_output(&self) -> WaybarOutput {
        let devices = self.devices.lock().unwrap();
        let cycle_indices = self.cycle_indices.lock().unwrap();

        // Group devices by type
        let mut by_type: HashMap<String, Vec<DeviceState>> = HashMap::new();
        for device in devices.values() {
            by_type
                .entry(device.device_type.clone())
                .or_insert_with(Vec::new)
                .push(device.clone());
        }

        // Sort types for consistent ordering
        let mut types: Vec<String> = by_type.keys().cloned().collect();
        types.sort();

        let mut segments = Vec::new();
        let mut tooltip_lines = Vec::new();

        for device_type in types {
            let devices_of_type = by_type.get(&device_type).unwrap();

            // Separate connected and disconnected
            let connected: Vec<_> = devices_of_type
                .iter()
                .filter(|d| d.connected)
                .collect();
            let disconnected: Vec<_> = devices_of_type
                .iter()
                .filter(|d| !d.connected)
                .collect();

            // Determine which device to show (cycling)
            let cycle_index = cycle_indices.get(&device_type).copied().unwrap_or(0);

            let device_to_show = if !connected.is_empty() {
                connected.get(cycle_index % connected.len()).unwrap()
            } else if !disconnected.is_empty() {
                disconnected.first().unwrap()
            } else {
                continue;
            };

            // Format segment with Pango markup
            let segment = if device_to_show.connected {
                // Connected: bright icon + normal text + battery
                let battery_text = device_to_show
                    .battery_percentage
                    .map(|p| format!(" {}%", p))
                    .unwrap_or_default();

                format!(
                    "<span weight=\"bold\" foreground=\"#FFFFFF\">{}</span> {} {}",
                    device_to_show.icon,
                    device_to_show.shortname,
                    battery_text
                )
            } else {
                // Disconnected: faded icon + shortname, no battery
                format!(
                    "<span alpha=\"50%\">{} {}</span>",
                    device_to_show.icon,
                    device_to_show.shortname
                )
            };

            segments.push(segment);

            // Add to tooltip (show all devices of this type)
            for device in devices_of_type {
                let status = if device.connected {
                    let battery = device
                        .battery_percentage
                        .map(|p| format!(" ({}%)", p))
                        .unwrap_or_default();
                    format!("✓ {}{}", device.name, battery)
                } else {
                    format!("✗ {} (disconnected)", device.name)
                };
                tooltip_lines.push(format!("{} {}", device.icon, status));
            }
        }

        let text = if segments.is_empty() {
            String::from("No devices")
        } else {
            segments.join(" | ")
        };

        let tooltip = if tooltip_lines.is_empty() {
            String::from("No devices configured")
        } else {
            tooltip_lines.join("\n")
        };

        WaybarOutput {
            text,
            alt: String::new(),
            tooltip,
            class: String::new(),
        }
    }
}
