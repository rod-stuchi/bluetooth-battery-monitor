use std::process::Command;

/// Send a desktop notification using notify-send
///
/// # Arguments
/// * `title` - The notification title/message
/// * `icon_path` - Path to the icon file
/// * `timeout_ms` - Notification timeout in milliseconds
pub fn send_notification(title: &str, body: &str, icon_path: &str, timeout_ms: u32) {
    Command::new("notify-send")
        .arg("--app-name")
        .arg("bluetooth-battery-monitor")
        .arg("-u")
        .arg("low")
        .arg("-i")
        .arg(icon_path)
        .arg("-t")
        .arg(timeout_ms.to_string())
        .arg("-h")
        .arg("string:x-dunst-stack-tag:bluetooth-battery-monitor")
        .arg(title)
        .arg(body)
        .spawn()
        .expect("Failed to execute notify-send");
}

/// Trigger a waybar refresh by sending SIGRTMIN+19 signal
pub fn trigger_waybar_refresh() {
    Command::new("pkill")
        .arg("-SIGRTMIN+19")
        .arg("waybar")
        .spawn()
        .expect("Failed to execute pkill waybar");
}
