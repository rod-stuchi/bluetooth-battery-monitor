use std::collections::HashMap;
use std::env;
use std::process::Command;
use std::thread;
use std::time::Duration;
use zbus::blocking::Connection;

/// Configuration for a specific keyboard.
struct KeyboardConfig {
    mac: String,  // MAC address in "XX:XX:XX:XX:XX:XX" format
    name: String, // Friendly name of the keyboard
}

fn main() -> zbus::Result<()> {
    // Define the keyboards to monitor.
    // Add or remove entries as needed.
    let keyboards = vec![
        KeyboardConfig {
            mac: "AA:BB:CC:DD:EE:FF".to_string(),
            name: "Logitech K380s".to_string(),
        },
        KeyboardConfig {
            mac: "99:88:77:66:55:44".to_string(),
            name: "AK820 MS5.0 Keyboard".to_string(),
        },
        KeyboardConfig {
            mac: "11:22:33:44:55:66".to_string(),
            name: "M720 Triathlon".to_string(),
        },
    ];

    let connection = Connection::system()?;
    let mut previous_states: HashMap<String, bool> = HashMap::new();

    println!("Monitoring Bluetooth keyboard connections...");

    // Main event loop to monitor device connections
    loop {
        for kb in &keyboards {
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
