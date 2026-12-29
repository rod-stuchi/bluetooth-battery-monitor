use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub(crate) const LOW_BATTERY_THRESHOLD: u8 = 20;

fn display_width(value: &str) -> usize {
    value.chars().count()
}

fn pad_to_width(value: &str, width: usize) -> String {
    let padding = width.saturating_sub(display_width(value));
    format!("{value}{}", " ".repeat(padding))
}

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
            let shortname_width = devices_of_type
                .iter()
                .map(|device| display_width(&device.shortname))
                .max()
                .unwrap_or(0);

            // Separate connected and disconnected
            let connected: Vec<_> = devices_of_type.iter().filter(|d| d.connected).collect();
            let disconnected: Vec<_> = devices_of_type.iter().filter(|d| !d.connected).collect();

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
                // Connected devices with battery data reserve enough space for
                // the longest short name in this device type and for 100%.
                let content = match device_to_show.battery_percentage {
                    Some(percentage) => format!(
                        "<span weight=\"bold\">{}</span> {} {:>3}%",
                        device_to_show.icon,
                        pad_to_width(&device_to_show.shortname, shortname_width),
                        percentage
                    ),
                    None => format!(
                        "<span weight=\"bold\">{}</span> {}",
                        device_to_show.icon, device_to_show.shortname
                    ),
                };
                let content_with_gutter = format!(" {content} ");

                if device_to_show
                    .battery_percentage
                    .is_some_and(|percentage| percentage <= LOW_BATTERY_THRESHOLD)
                {
                    format!(
                        "<span background=\"#ffd60a\" foreground=\"#000000\">{content_with_gutter}</span>"
                    )
                } else {
                    content_with_gutter
                }
            } else {
                // Disconnected devices stay compact but use the same gutter.
                format!(
                    "<span alpha=\"50%\"> {} {} </span>",
                    device_to_show.icon, device_to_show.shortname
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
            segments.join("|")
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

#[cfg(test)]
mod tests {
    use super::*;

    fn visible_text_width(markup: &str) -> usize {
        let mut inside_tag = false;
        markup
            .chars()
            .filter(|character| match character {
                '<' => {
                    inside_tag = true;
                    false
                }
                '>' => {
                    inside_tag = false;
                    false
                }
                _ => !inside_tag,
            })
            .count()
    }

    fn select_device(manager: &StatusManager, device_type: &str, shortname: &str) {
        let index = manager
            .devices
            .lock()
            .unwrap()
            .values()
            .filter(|device| device.connected && device.device_type == device_type)
            .position(|device| device.shortname == shortname)
            .unwrap();
        manager
            .cycle_indices
            .lock()
            .unwrap()
            .insert(String::from(device_type), index);
    }

    fn manager_with_device(connected: bool, battery_percentage: Option<u8>) -> StatusManager {
        let manager = StatusManager::new();
        manager.update_device(
            String::from("AA:BB:CC:DD:EE:FF"),
            String::from("Test Keyboard"),
            String::from("KB"),
            String::from("K"),
            String::from("keyboard"),
            connected,
            battery_percentage,
        );
        manager
    }

    #[test]
    fn styles_twenty_percent_as_low_battery() {
        let output = manager_with_device(true, Some(20)).format_waybar_output();

        assert!(
            output
                .text
                .contains("background=\"#ffd60a\" foreground=\"#000000\"")
        );
        assert!(output.class.is_empty());
    }

    #[test]
    fn does_not_style_twenty_one_percent_as_low_battery() {
        let output = manager_with_device(true, Some(21)).format_waybar_output();

        assert!(!output.text.contains("background="));
    }

    #[test]
    fn ignores_unknown_and_disconnected_battery_levels() {
        let unknown = manager_with_device(true, None).format_waybar_output();
        let disconnected = manager_with_device(false, Some(10)).format_waybar_output();

        assert!(unknown.class.is_empty());
        assert!(disconnected.class.is_empty());
    }

    #[test]
    fn styles_only_the_visible_low_segment() {
        let manager = manager_with_device(true, Some(80));
        manager.update_device(
            String::from("11:22:33:44:55:66"),
            String::from("Test Mouse"),
            String::from("Mouse"),
            String::from("M"),
            String::from("mouse"),
            true,
            Some(15),
        );

        let output = manager.format_waybar_output();
        let low_segment = "<span background=\"#ffd60a\" foreground=\"#000000\">";

        assert_eq!(output.text.matches(low_segment).count(), 1);
        assert!(output.text.contains("KB  80%"));
    }

    #[test]
    fn hidden_low_device_is_not_styled() {
        let manager = manager_with_device(true, Some(80));
        manager.update_device(
            String::from("11:22:33:44:55:66"),
            String::from("Second Keyboard"),
            String::from("KB2"),
            String::from("K"),
            String::from("keyboard"),
            true,
            Some(10),
        );

        select_device(&manager, "keyboard", "KB");

        assert!(!manager.format_waybar_output().text.contains("background="));
    }

    #[test]
    fn cycling_shortnames_and_low_battery_style_keep_the_same_width() {
        let manager = StatusManager::new();
        manager.update_device(
            String::from("AA:BB:CC:DD:EE:FF"),
            String::from("First Keyboard"),
            String::from("Logi"),
            String::from("K"),
            String::from("keyboard"),
            true,
            Some(95),
        );
        manager.update_device(
            String::from("11:22:33:44:55:66"),
            String::from("Second Keyboard"),
            String::from("AK820"),
            String::from("K"),
            String::from("keyboard"),
            true,
            Some(19),
        );

        select_device(&manager, "keyboard", "Logi");
        let normal = manager.format_waybar_output().text;
        select_device(&manager, "keyboard", "AK820");
        let low = manager.format_waybar_output().text;

        assert_eq!(visible_text_width(&normal), visible_text_width(&low));
        assert!(!normal.contains("background="));
        assert!(low.contains("background=\"#ffd60a\""));
    }

    #[test]
    fn battery_percentages_use_a_fixed_width_field() {
        let manager = manager_with_device(true, Some(19));
        let two_digits = manager.format_waybar_output().text;
        manager.update_device(
            String::from("AA:BB:CC:DD:EE:FF"),
            String::from("Test Keyboard"),
            String::from("KB"),
            String::from("K"),
            String::from("keyboard"),
            true,
            Some(100),
        );
        let three_digits = manager.format_waybar_output().text;

        assert_eq!(
            visible_text_width(&two_digits),
            visible_text_width(&three_digits)
        );
    }

    #[test]
    fn missing_battery_and_disconnected_states_stay_compact() {
        let known = manager_with_device(true, Some(100)).format_waybar_output();
        let unknown = manager_with_device(true, None).format_waybar_output();
        let disconnected = manager_with_device(false, None).format_waybar_output();

        assert!(visible_text_width(&unknown.text) < visible_text_width(&known.text));
        assert!(visible_text_width(&disconnected.text) < visible_text_width(&known.text));
    }

    #[test]
    fn device_types_calculate_shortname_widths_independently() {
        let manager = manager_with_device(true, Some(80));
        manager.update_device(
            String::from("11:22:33:44:55:66"),
            String::from("Long Mouse"),
            String::from("MouseLabel"),
            String::from("M"),
            String::from("mouse"),
            true,
            Some(80),
        );

        let output = manager.format_waybar_output();

        assert!(output.text.contains(" KB  80% "));
        assert!(output.text.contains(" MouseLabel  80% "));
    }

    #[test]
    fn connected_markup_inherits_foreground_color_from_waybar() {
        let output = manager_with_device(true, Some(80)).format_waybar_output();

        assert!(!output.text.contains("foreground="));
        assert!(output.text.contains("<span weight=\"bold\">K</span>"));
    }
}
