/// Diagnostic tool to inspect available D-Bus properties for a Bluetooth device
use std::env;
use zbus::blocking::Connection;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();

    if args.len() != 2 {
        eprintln!("Usage: {} <MAC_ADDRESS>", args[0]);
        eprintln!("Example: {} AA:BB:CC:DD:EE:FF", args[0]);
        std::process::exit(1);
    }

    let mac = &args[1];
    let device_path = format!("/org/bluez/hci0/dev_{}", mac.replace(':', "_"));

    println!("Inspecting device: {}", mac);
    println!("D-Bus path: {}", device_path);
    println!("\n=== Checking Device1 interface ===");

    let connection = Connection::system()?;

    // Try Device1 interface
    match zbus::blocking::Proxy::new(
        &connection,
        "org.bluez",
        device_path.clone(),
        "org.bluez.Device1",
    ) {
        Ok(proxy) => {
            println!("✓ Device1 interface is available");

            // List some common properties
            let properties = vec![
                "Name",
                "Alias",
                "Address",
                "Connected",
                "Paired",
                "Trusted",
                "RSSI",
                "TxPower",
                "Percentage",
                "Battery",
            ];

            for prop in properties {
                match proxy.get_property::<zbus::zvariant::OwnedValue>(prop) {
                    Ok(value) => println!("  {} = {:?}", prop, value),
                    Err(_) => println!("  {} = <not available>", prop),
                }
            }
        }
        Err(e) => println!("✗ Device1 interface error: {}", e),
    }

    println!("\n=== Checking Battery1 interface ===");

    // Try Battery1 interface
    match zbus::blocking::Proxy::new(
        &connection,
        "org.bluez",
        device_path.clone(),
        "org.bluez.Battery1",
    ) {
        Ok(proxy) => {
            println!("✓ Battery1 interface is available");

            match proxy.get_property::<u8>("Percentage") {
                Ok(percentage) => println!("  Percentage = {}%", percentage),
                Err(e) => println!("  Percentage = <error: {}>", e),
            }
        }
        Err(e) => println!("✗ Battery1 interface not available: {}", e),
    }

    println!("\n=== Introspection ===");
    println!("You can also run:");
    println!(
        "  dbus-send --system --print-reply --dest=org.bluez {} org.freedesktop.DBus.Introspectable.Introspect",
        device_path
    );
    println!("  busctl introspect org.bluez {}", device_path);

    Ok(())
}
