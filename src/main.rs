use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::process::Command;
use std::thread;
use std::time::Duration;
use zbus::blocking::Connection;

/// Device level 1 configuration from the YAML file
#[derive(Debug, Deserialize, Serialize, Clone)]
struct DeviceConfig {
    mac: String,  // MAC address in "XX:XX:XX:XX:XX:XX" format
    name: String, // Friendly name of the device
}

/// Root configuration structure for the YAML file.
#[derive(Debug, Deserialize, Serialize)]
struct DevicesConfig {
    devices: Vec<DeviceConfig>,
}

/// Load device configurations from the YAML file.
fn load_devices_configs() -> Result<Vec<DeviceConfig>, Box<dyn std::error::Error>> {
    let config_content = fs::read_to_string("devices.yaml")
        .map_err(|e| format!("Failed to read devices.yaml: {}", e))?;

    let config: DevicesConfig = serde_yml::from_str(&config_content)
        .map_err(|e| format!("Failed to parse devices.yaml: {}", e))?;

    Ok(config.devices)
}

fn main() -> zbus::Result<()> {
    // Load devices configurations from YAML file
    let devices = match load_devices_configs() {
        Ok(configs) => configs,
        Err(e) => {
            eprintln!("Error loading devices configurations: {}", e);
            eprintln!(
                "Make sure devices.yaml exists in the current directory with the correct format."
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

    let connection = Connection::system()?;
    let mut previous_states: HashMap<String, bool> = HashMap::new();

    println!("Monitoring Bluetooth devices connections...");

    // Main event loop to monitor device connections
    loop {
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
                    let msg_text = if connected {
                        format!("{} Connected!", kb.name)
                    } else {
                        format!("{} disconnected", kb.name)
                    };

                    // Determine the notification icon based on connection status.
                    let home_dir = env::var("HOME").unwrap_or_else(|_| "/".to_string());
                    let icon_path = if connected {
                        format!("{}/.scripts/keyboard-google-ai-on.jpeg", home_dir)
                    } else {
                        format!("{}/.scripts/keyboard-google-ai-off.jpeg", home_dir)
                    };

                    println!("{}", msg_text);

                    // Send desktop notification using notify-send.
                    Command::new("notify-send")
                        .arg("-u")
                        .arg("low")
                        .arg("-i")
                        .arg(&icon_path)
                        .arg("-t")
                        .arg(if connected { "500" } else { "1800" })
                        .arg("-h")
                        .arg("string:x-dunst-stack-tag:wireless-keyboard")
                        .arg(&msg_text)
                        .spawn()
                        .expect("Failed to execute notify-send");

                    // Send SIGRTMIN+19 to waybar to trigger a refresh.
                    Command::new("pkill")
                        .arg("-SIGRTMIN+19")
                        .arg("waybar")
                        .spawn()
                        .expect("Failed to execute pkill waybar");

                    // Replicate the original script's loop for "Connected" messages.
                    if connected {
                        let end_time = std::time::Instant::now() + Duration::from_secs(4);
                        while std::time::Instant::now() < end_time {
                            Command::new("notify-send")
                                .arg("-u")
                                .arg("low")
                                .arg("-i")
                                .arg(&icon_path)
                                .arg("-t")
                                .arg("500")
                                .arg("-h")
                                .arg("string:x-dunst-stack-tag:wireless-keyboard")
                                .arg(&msg_text)
                                .spawn()
                                .expect("Failed to execute notify-send in loop");
                            Command::new("pkill")
                                .arg("-SIGRTMIN+19")
                                .arg("waybar")
                                .spawn()
                                .expect("Failed to execute pkill waybar in loop");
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
