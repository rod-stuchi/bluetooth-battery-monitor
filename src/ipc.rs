use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::Arc;
use std::thread;

use crate::status::StatusManager;

/// Unix socket path
pub const SOCKET_PATH: &str = "/tmp/bluetooth-battery-monitor.sock";

/// Start Unix socket server
pub fn start_server(status_manager: Arc<StatusManager>) -> std::io::Result<()> {
    // Remove socket if it already exists
    let socket_path = Path::new(SOCKET_PATH);
    if socket_path.exists() {
        fs::remove_file(socket_path)?;
    }

    let listener = UnixListener::bind(SOCKET_PATH)?;
    eprintln!("[IPC] Unix socket server listening on {}", SOCKET_PATH);

    // Spawn server thread
    thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    let status_manager = Arc::clone(&status_manager);
                    thread::spawn(move || {
                        if let Err(e) = handle_client(stream, status_manager) {
                            eprintln!("[IPC] Error handling client: {}", e);
                        }
                    });
                }
                Err(e) => {
                    eprintln!("[IPC] Connection error: {}", e);
                }
            }
        }
    });

    Ok(())
}

/// Handle client connection
fn handle_client(
    mut stream: UnixStream,
    status_manager: Arc<StatusManager>,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();

    // Read request
    reader.read_line(&mut line)?;
    let request = line.trim();

    if request == "GET" {
        // Format output and send response
        let output = status_manager.format_waybar_output();
        let json = serde_json::to_string(&output)?;

        stream.write_all(json.as_bytes())?;
        stream.write_all(b"\n")?;
        stream.flush()?;
    }

    Ok(())
}

/// Client: connect to server and get status
pub fn query_status() -> Result<String, Box<dyn std::error::Error>> {
    let mut stream = UnixStream::connect(SOCKET_PATH)?;

    // Send request
    stream.write_all(b"GET\n")?;
    stream.flush()?;

    // Read response
    let mut reader = BufReader::new(stream);
    let mut response = String::new();
    reader.read_line(&mut response)?;

    Ok(response.trim().to_string())
}
