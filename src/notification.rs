//! Desktop notifications over D-Bus (`org.freedesktop.Notifications`).
//!
//! A background thread owns the session-bus connection, so a slow or missing
//! notification daemon never stalls device monitoring. Connection changes are
//! merged into one notification while it is still on screen, and low battery
//! levels raise their own alert.

use std::collections::HashMap;
use std::io;
use std::process::{Command, ExitStatus};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use zbus::blocking::Connection;
use zbus::zvariant::Value;

use crate::status::LOW_BATTERY_THRESHOLD;

const APP_NAME: &str = "bluetooth-battery-monitor";
const NOTIFICATIONS_NAME: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";

/// How long a connection notification stays up when a device connected.
const CONNECTED_TIMEOUT: Duration = Duration::from_secs(4);
/// How long it stays up when every listed device disconnected.
const DISCONNECTED_TIMEOUT: Duration = Duration::from_millis(1800);

/// Battery levels that each raise one alert, from the first warning down.
const LOW_BATTERY_LEVELS: [u8; 3] = [LOW_BATTERY_THRESHOLD, 10, 5];
/// Alerts re-arm once the battery charges above this level.
const LOW_BATTERY_RESET_ABOVE: u8 = LOW_BATTERY_THRESHOLD + 5;

/// Icon for a list of devices that don't share one icon.
const GENERIC_ICON: &str = "network-bluetooth";
const LOW_BATTERY_ICON: &str = "battery-caution";

/// Standard icon name for a device type from `devices.yaml`.
pub fn icon_for_type(device_type: &str) -> &'static str {
    match device_type {
        "keyboard" => "input-keyboard",
        "mouse" => "input-mouse",
        "earphone" | "earphones" | "headphones" => "audio-headphones",
        "headset" => "audio-headset",
        "gamepad" => "input-gaming",
        _ => GENERIC_ICON,
    }
}

/// What a notification shows about a device.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceInfo {
    pub mac: String,
    pub name: String,
    /// Nerd Font glyph from `devices.yaml`, shown before the name.
    pub glyph: String,
    /// Icon name or image path for the notification itself.
    pub notification_icon: String,
}

/// A device whose connection state changed.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceChange {
    pub device: DeviceInfo,
    pub connected: bool,
    pub battery: Option<u8>,
}

enum Event {
    Changes(Vec<DeviceChange>),
    Battery { device: DeviceInfo, percentage: u8 },
}

/// Handle to the notification thread. Sending never blocks.
#[derive(Clone)]
pub struct Notifier {
    sender: Sender<Event>,
}

impl Notifier {
    pub fn start() -> Self {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || run(receiver, Bus::default()));
        Self { sender }
    }

    /// Announce connection changes found in one poll of the devices.
    pub fn devices_changed(&self, changes: Vec<DeviceChange>) {
        if !changes.is_empty() {
            let _ = self.sender.send(Event::Changes(changes));
        }
    }

    /// Report a connected device's battery level, for low-battery alerts.
    pub fn battery_level(&self, device: DeviceInfo, percentage: u8) {
        let _ = self.sender.send(Event::Battery { device, percentage });
    }
}

fn run(receiver: Receiver<Event>, mut bus: Bus) {
    let mut summary = ChangeSummary::default();
    let mut alerts = LowBatteryAlerts::default();

    for event in receiver {
        match event {
            Event::Changes(changes) => {
                let now = Instant::now();
                summary.merge(changes, now);
                let message = summary.render();
                match bus.notify(summary.visible_id(now), &message) {
                    Ok(id) => summary.shown(id, now + message.timeout),
                    Err(e) => eprintln!("[Notification] Failed to show notification: {e}"),
                }
            }
            Event::Battery { device, percentage } => match alerts.update(&device.mac, percentage) {
                AlertUpdate::Alert(_) => {
                    let message = low_battery_message(&device, percentage);
                    match bus.notify(alerts.id(&device.mac), &message) {
                        Ok(id) => alerts.set_id(&device.mac, id),
                        Err(e) => eprintln!("[Notification] Failed to show low battery alert: {e}"),
                    }
                }
                AlertUpdate::Recovered(Some(id)) => bus.close(id),
                AlertUpdate::Recovered(None) | AlertUpdate::Unchanged => {}
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Urgency {
    Low = 0,
    Critical = 2,
}

/// One notification, ready to send.
#[derive(Debug, Clone, PartialEq)]
struct Message {
    summary: String,
    body: String,
    icon: String,
    urgency: Urgency,
    /// `Duration::ZERO` keeps the notification up until it is dismissed.
    timeout: Duration,
    /// Progress bar value (0–100), drawn by daemons that support it.
    progress: Option<u8>,
}

/// Arguments of `org.freedesktop.Notifications.Notify`.
type NotifyArgs<'a> = (
    &'a str,
    u32,
    &'a str,
    &'a str,
    &'a str,
    Vec<&'a str>,
    HashMap<&'a str, Value<'a>>,
    i32,
);

impl Message {
    fn notify_args(&self, replaces_id: u32) -> NotifyArgs<'_> {
        let mut hints = HashMap::new();
        hints.insert("urgency", Value::U8(self.urgency as u8));
        if let Some(progress) = self.progress {
            hints.insert("value", Value::I32(i32::from(progress)));
        }
        let timeout_ms = i32::try_from(self.timeout.as_millis()).unwrap_or(i32::MAX);
        (
            APP_NAME,
            replaces_id,
            &self.icon,
            &self.summary,
            &self.body,
            Vec::new(),
            hints,
            timeout_ms,
        )
    }
}

/// Session-bus connection, opened on first use and reopened after an error.
#[derive(Default)]
struct Bus {
    connection: Option<Connection>,
}

impl Bus {
    fn connection(&mut self) -> zbus::Result<&Connection> {
        if self.connection.is_none() {
            self.connection = Some(Connection::session()?);
        }
        Ok(self.connection.as_ref().expect("connection was just set"))
    }

    /// Show `message`, replacing notification `replaces_id` (0 for a new one).
    fn notify(&mut self, replaces_id: u32, message: &Message) -> zbus::Result<u32> {
        let result = self.connection().and_then(|connection| {
            connection
                .call_method(
                    Some(NOTIFICATIONS_NAME),
                    NOTIFICATIONS_PATH,
                    Some(NOTIFICATIONS_NAME),
                    "Notify",
                    &message.notify_args(replaces_id),
                )?
                .body()
                .deserialize::<u32>()
        });
        if result.is_err() {
            self.connection = None;
        }
        result
    }

    /// Close a notification. It may already be gone, so errors are ignored.
    fn close(&mut self, id: u32) {
        if let Ok(connection) = self.connection() {
            let _ = connection.call_method(
                Some(NOTIFICATIONS_NAME),
                NOTIFICATIONS_PATH,
                Some(NOTIFICATIONS_NAME),
                "CloseNotification",
                &(id,),
            );
        }
    }
}

/// The connection notification: changes merge into it while it is on screen.
#[derive(Default)]
struct ChangeSummary {
    /// Latest change per device, in the order devices first changed.
    entries: Vec<DeviceChange>,
    id: u32,
    visible_until: Option<Instant>,
}

impl ChangeSummary {
    fn is_visible(&self, now: Instant) -> bool {
        self.visible_until.is_some_and(|until| now < until)
    }

    /// The notification to replace, if it should still be on screen.
    fn visible_id(&self, now: Instant) -> u32 {
        if self.is_visible(now) { self.id } else { 0 }
    }

    fn merge(&mut self, changes: Vec<DeviceChange>, now: Instant) {
        if !self.is_visible(now) {
            self.entries.clear();
        }
        for change in changes {
            match self
                .entries
                .iter_mut()
                .find(|entry| entry.device.mac == change.device.mac)
            {
                Some(entry) => *entry = change,
                None => self.entries.push(change),
            }
        }
    }

    fn shown(&mut self, id: u32, until: Instant) {
        self.id = id;
        self.visible_until = Some(until);
    }

    fn render(&self) -> Message {
        let connected = self.entries.iter().filter(|e| e.connected).count();
        let disconnected = self.entries.len() - connected;

        let summary = match (self.entries.len(), connected) {
            (1, 1) => String::from("Connected"),
            (1, _) => String::from("Disconnected"),
            _ => [(connected, "connected"), (disconnected, "disconnected")]
                .iter()
                .filter(|(count, _)| *count > 0)
                .map(|(count, label)| format!("{count} {label}"))
                .collect::<Vec<_>>()
                .join(" · "),
        };

        let body = self
            .entries
            .iter()
            .map(|entry| {
                let line = format!(
                    "{} {}",
                    escape_markup(&entry.device.glyph),
                    escape_markup(&entry.device.name)
                );
                match (entry.connected, entry.battery) {
                    (true, Some(battery)) => format!("{line}  {battery}%"),
                    (true, None) => line,
                    (false, _) => format!("<span alpha=\"50%\">{line}</span>"),
                }
            })
            .collect::<Vec<_>>()
            .join("\n");

        let first_icon = self.entries.first().map(|e| &e.device.notification_icon);
        let icon = match first_icon {
            Some(icon)
                if self
                    .entries
                    .iter()
                    .all(|e| &e.device.notification_icon == icon) =>
            {
                icon.clone()
            }
            _ => String::from(GENERIC_ICON),
        };

        Message {
            summary,
            body,
            icon,
            urgency: Urgency::Low,
            timeout: if connected > 0 {
                CONNECTED_TIMEOUT
            } else {
                DISCONNECTED_TIMEOUT
            },
            progress: None,
        }
    }
}

fn low_battery_message(device: &DeviceInfo, percentage: u8) -> Message {
    Message {
        summary: format!("Low battery · {percentage}%"),
        body: format!(
            "{} {}",
            escape_markup(&device.glyph),
            escape_markup(&device.name)
        ),
        icon: String::from(LOW_BATTERY_ICON),
        urgency: Urgency::Critical,
        timeout: Duration::ZERO,
        progress: Some(percentage),
    }
}

#[derive(Debug, PartialEq)]
enum AlertUpdate {
    /// The battery reached a new, lower alert level.
    Alert(u8),
    /// The battery charged above the reset level; carries the alert to close.
    Recovered(Option<u32>),
    Unchanged,
}

/// Per-device low battery alert state.
#[derive(Default)]
struct LowBatteryAlerts {
    /// The lowest level already alerted for each device.
    levels: HashMap<String, u8>,
    ids: HashMap<String, u32>,
}

impl LowBatteryAlerts {
    fn update(&mut self, mac: &str, percentage: u8) -> AlertUpdate {
        let last = self.levels.get(mac).copied();
        match next_alert_level(last, percentage) {
            (Some(level), Some(_)) => {
                self.levels.insert(mac.to_string(), level);
                AlertUpdate::Alert(level)
            }
            (None, _) if last.is_some() => {
                self.levels.remove(mac);
                AlertUpdate::Recovered(self.ids.remove(mac))
            }
            _ => AlertUpdate::Unchanged,
        }
    }

    fn id(&self, mac: &str) -> u32 {
        self.ids.get(mac).copied().unwrap_or(0)
    }

    fn set_id(&mut self, mac: &str, id: u32) {
        self.ids.insert(mac.to_string(), id);
    }
}

/// Given the lowest level already alerted, return the new state and the level
/// to alert now, if any. Each level alerts once; charging above
/// [`LOW_BATTERY_RESET_ABOVE`] re-arms them all.
fn next_alert_level(last: Option<u8>, percentage: u8) -> (Option<u8>, Option<u8>) {
    if percentage > LOW_BATTERY_RESET_ABOVE {
        return (None, None);
    }
    let level = LOW_BATTERY_LEVELS
        .iter()
        .copied()
        .filter(|level| percentage <= *level)
        .min();
    match level {
        Some(level) if last.is_none_or(|last| level < last) => (Some(level), Some(level)),
        _ => (last, None),
    }
}

/// Escape text for Pango markup in the notification body.
fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Start `command` without blocking the caller, and wait for it on a background
/// thread. Waiting is what lets the kernel release a finished child: without it
/// every exited process stays behind as a zombie for as long as the monitor runs.
fn spawn_reaped(mut command: Command) -> io::Result<JoinHandle<io::Result<ExitStatus>>> {
    let mut child = command.spawn()?;
    Ok(thread::spawn(move || child.wait()))
}

/// Trigger a waybar refresh by sending SIGRTMIN+19 signal
pub fn trigger_waybar_refresh() {
    let mut command = Command::new("pkill");
    command.arg("-SIGRTMIN+19").arg("waybar");

    if let Err(e) = spawn_reaped(command) {
        eprintln!("[Notification] Failed to run pkill for waybar: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;
    use std::sync::{Arc, Mutex};
    use zbus::zvariant::{OwnedValue, Type};

    fn device(mac: &str, name: &str, icon: &str) -> DeviceInfo {
        DeviceInfo {
            mac: mac.to_string(),
            name: name.to_string(),
            glyph: String::from("G"),
            notification_icon: icon.to_string(),
        }
    }

    fn change(mac: &str, name: &str, connected: bool, battery: Option<u8>) -> DeviceChange {
        DeviceChange {
            device: device(mac, name, "input-keyboard"),
            connected,
            battery,
        }
    }

    #[test]
    fn notify_arguments_match_the_freedesktop_signature() {
        assert_eq!(NotifyArgs::SIGNATURE.to_string(), "(susssasa{sv}i)");
    }

    #[test]
    fn single_connection_shows_name_and_battery() {
        let mut summary = ChangeSummary::default();
        summary.merge(
            vec![change("A", "Keyboard", true, Some(95))],
            Instant::now(),
        );
        let message = summary.render();

        assert_eq!(message.summary, "Connected");
        assert_eq!(message.body, "G Keyboard  95%");
        assert_eq!(message.icon, "input-keyboard");
        assert_eq!(message.timeout, CONNECTED_TIMEOUT);
    }

    #[test]
    fn single_disconnection_is_faded_and_short() {
        let mut summary = ChangeSummary::default();
        summary.merge(vec![change("A", "Keyboard", false, None)], Instant::now());
        let message = summary.render();

        assert_eq!(message.summary, "Disconnected");
        assert_eq!(message.body, "<span alpha=\"50%\">G Keyboard</span>");
        assert_eq!(message.timeout, DISCONNECTED_TIMEOUT);
    }

    #[test]
    fn changes_merge_while_the_notification_is_visible() {
        let start = Instant::now();
        let mut summary = ChangeSummary::default();
        summary.merge(vec![change("A", "Keyboard", true, Some(95))], start);
        summary.shown(7, start + CONNECTED_TIMEOUT);

        let later = start + Duration::from_secs(1);
        summary.merge(vec![change("B", "Mouse", true, Some(100))], later);

        assert_eq!(summary.visible_id(later), 7);
        let message = summary.render();
        assert_eq!(message.summary, "2 connected");
        assert_eq!(message.body, "G Keyboard  95%\nG Mouse  100%");
    }

    #[test]
    fn a_device_keeps_one_line_with_its_latest_state() {
        let start = Instant::now();
        let mut summary = ChangeSummary::default();
        summary.merge(
            vec![
                change("A", "Keyboard", true, Some(95)),
                change("B", "Mouse", true, None),
            ],
            start,
        );
        summary.shown(7, start + CONNECTED_TIMEOUT);
        summary.merge(vec![change("A", "Keyboard", false, None)], start);

        let message = summary.render();
        assert_eq!(message.summary, "1 connected · 1 disconnected");
        assert_eq!(
            message.body,
            "<span alpha=\"50%\">G Keyboard</span>\nG Mouse"
        );
    }

    #[test]
    fn a_new_burst_after_the_notification_expired_starts_fresh() {
        let start = Instant::now();
        let mut summary = ChangeSummary::default();
        summary.merge(vec![change("A", "Keyboard", true, Some(95))], start);
        summary.shown(7, start + CONNECTED_TIMEOUT);

        let later = start + CONNECTED_TIMEOUT + Duration::from_millis(1);
        summary.merge(vec![change("B", "Mouse", true, None)], later);

        assert_eq!(summary.visible_id(later), 0);
        assert_eq!(summary.render().body, "G Mouse");
    }

    #[test]
    fn mixed_device_types_use_the_generic_icon() {
        let mut summary = ChangeSummary::default();
        let mut mouse = change("B", "Mouse", true, None);
        mouse.device.notification_icon = String::from("input-mouse");
        summary.merge(
            vec![change("A", "Keyboard", true, None), mouse],
            Instant::now(),
        );

        assert_eq!(summary.render().icon, GENERIC_ICON);
    }

    #[test]
    fn device_names_are_escaped_for_markup() {
        let mut summary = ChangeSummary::default();
        summary.merge(
            vec![change("A", "Tom & Jerry <Pro>", true, None)],
            Instant::now(),
        );
        assert_eq!(summary.render().body, "G Tom &amp; Jerry &lt;Pro&gt;");
    }

    #[test]
    fn low_battery_alerts_once_per_level_and_rearm_after_charging() {
        let mut alerts = LowBatteryAlerts::default();
        let readings = [50, 21, 20, 18, 10, 12, 9, 5, 3, 22, 26, 19];
        let updates: Vec<_> = readings
            .iter()
            .map(|percentage| alerts.update("A", *percentage))
            .collect();

        use AlertUpdate::*;
        assert_eq!(
            updates,
            [
                Unchanged,       // 50
                Unchanged,       // 21
                Alert(20),       // 20
                Unchanged,       // 18
                Alert(10),       // 10
                Unchanged,       // 12
                Unchanged,       // 9
                Alert(5),        // 5
                Unchanged,       // 3
                Unchanged,       // 22: not charged enough to re-arm
                Recovered(None), // 26
                Alert(20),       // 19
            ]
        );
    }

    #[test]
    fn recovering_returns_the_alert_to_close() {
        let mut alerts = LowBatteryAlerts::default();
        assert_eq!(alerts.update("A", 15), AlertUpdate::Alert(20));
        alerts.set_id("A", 42);
        assert_eq!(alerts.update("A", 80), AlertUpdate::Recovered(Some(42)));
        assert_eq!(alerts.id("A"), 0);
    }

    #[test]
    fn low_battery_message_is_critical_persistent_with_a_progress_bar() {
        let message = low_battery_message(&device("A", "Mouse", "input-mouse"), 9);
        assert_eq!(message.summary, "Low battery · 9%");
        assert_eq!(message.urgency, Urgency::Critical);
        assert_eq!(message.timeout, Duration::ZERO);
        assert_eq!(message.progress, Some(9));
    }

    #[test]
    fn device_types_map_to_standard_icon_names() {
        assert_eq!(icon_for_type("keyboard"), "input-keyboard");
        assert_eq!(icon_for_type("mouse"), "input-mouse");
        assert_eq!(icon_for_type("earphone"), "audio-headphones");
        assert_eq!(icon_for_type("gamepad"), "input-gaming");
        assert_eq!(icon_for_type("speaker"), GENERIC_ICON);
    }

    /// One `Notify` call as the fake daemon received it.
    struct Call {
        replaces_id: u32,
        icon: String,
        summary: String,
        body: String,
        hints: HashMap<String, OwnedValue>,
        timeout: i32,
    }

    /// A stand-in notification daemon that records every Notify call.
    #[derive(Clone, Default)]
    struct FakeDaemon {
        calls: Arc<Mutex<Vec<Call>>>,
    }

    #[zbus::interface(name = "org.freedesktop.Notifications")]
    impl FakeDaemon {
        #[allow(clippy::too_many_arguments)]
        fn notify(
            &self,
            _app_name: String,
            replaces_id: u32,
            app_icon: String,
            summary: String,
            body: String,
            _actions: Vec<String>,
            hints: HashMap<String, OwnedValue>,
            expire_timeout: i32,
        ) -> u32 {
            let mut calls = self.calls.lock().unwrap();
            calls.push(Call {
                replaces_id,
                icon: app_icon,
                summary,
                body,
                hints,
                timeout: expire_timeout,
            });
            calls.len() as u32
        }
    }

    /// Connect a `Bus` to a `FakeDaemon` over a private socket pair.
    fn fake_bus() -> (Bus, FakeDaemon) {
        let daemon = FakeDaemon::default();
        let (client, server) = UnixStream::pair().unwrap();
        let served = daemon.clone();
        let server = thread::spawn(move || {
            zbus::blocking::connection::Builder::unix_stream(server)
                .server(zbus::Guid::generate())
                .unwrap()
                .p2p()
                .serve_at(NOTIFICATIONS_PATH, served)
                .unwrap()
                .build()
                .unwrap()
        });
        let client = zbus::blocking::connection::Builder::unix_stream(client)
            .p2p()
            .build()
            .unwrap();
        // Keep the server connection alive for the rest of the test.
        std::mem::forget(server.join().unwrap());
        (
            Bus {
                connection: Some(client),
            },
            daemon,
        )
    }

    #[test]
    fn notifications_reach_the_daemon_over_dbus() {
        let (mut bus, daemon) = fake_bus();

        let low = low_battery_message(&device("A", "Mouse", "input-mouse"), 9);
        assert_eq!(bus.notify(0, &low).unwrap(), 1);

        let mut summary = ChangeSummary::default();
        summary.merge(
            vec![change("A", "Keyboard", true, Some(95))],
            Instant::now(),
        );
        assert_eq!(bus.notify(1, &summary.render()).unwrap(), 2);

        let calls = daemon.calls.lock().unwrap();
        let alert = &calls[0];
        assert_eq!(alert.replaces_id, 0);
        assert_eq!(alert.icon, LOW_BATTERY_ICON);
        assert_eq!(alert.summary, "Low battery · 9%");
        assert_eq!(alert.timeout, 0);
        assert_eq!(u8::try_from(&alert.hints["urgency"]).unwrap(), 2);
        assert_eq!(i32::try_from(&alert.hints["value"]).unwrap(), 9);

        let connected = &calls[1];
        assert_eq!(connected.replaces_id, 1);
        assert_eq!(connected.icon, "input-keyboard");
        assert_eq!(connected.summary, "Connected");
        assert_eq!(connected.body, "G Keyboard  95%");
        assert_eq!(connected.timeout, 4000);
        assert_eq!(u8::try_from(&connected.hints["urgency"]).unwrap(), 0);
        assert!(!connected.hints.contains_key("value"));
    }

    #[test]
    fn spawned_command_is_waited_for_and_reports_its_exit_status() {
        let mut command = Command::new("sh");
        command.args(["-c", "exit 3"]);

        let status = spawn_reaped(command).unwrap().join().unwrap().unwrap();

        // `wait()` returning the status means the child was reaped.
        assert_eq!(status.code(), Some(3));
    }

    #[test]
    fn missing_program_returns_an_error_instead_of_panicking() {
        let command = Command::new("bluetooth-battery-monitor-test-no-such-program");
        assert!(spawn_reaped(command).is_err());
    }
}
