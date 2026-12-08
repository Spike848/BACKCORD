//! XSOverlay, in Plugins: notifications go to XSOverlay too, the VR
//! overlay, through the notification API it listens for on this PC (UDP
//! port 42069). Nothing leaves the PC.

/// The port XSOverlay takes notifications on.
const PORT: u16 = 42069;

/// A notification as XSOverlay reads it.
pub fn payload(title: &str, body: &str) -> String {
    // A taller card for a longer body, as XSOverlay sizes none itself.
    let height = if body.chars().count() > 100 {
        250.0
    } else {
        175.0
    };
    serde_json::json!({
        "messageType": 1,
        "index": 0,
        "timeout": 5.0,
        "height": height,
        "opacity": 1.0,
        "volume": 0.7,
        "audioPath": "default",
        "title": title,
        "content": body,
        "useBase64Icon": false,
        "icon": "default",
        "sourceApp": "BACKCORD",
    })
    .to_string()
}

/// Hands XSOverlay a notification; nothing happens when it isn't running.
pub fn send(title: &str, body: &str) {
    let payload = payload(title, body);
    if let Ok(socket) = std::net::UdpSocket::bind(("127.0.0.1", 0)) {
        socket.send_to(payload.as_bytes(), ("127.0.0.1", PORT)).ok();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_notification_is_xsoverlays_json() {
        let sent: serde_json::Value =
            serde_json::from_str(&super::payload("Alice", "hi \"there\"")).unwrap();
        assert_eq!(sent["messageType"], 1);
        assert_eq!(sent["title"], "Alice");
        assert_eq!(sent["content"], "hi \"there\"");
        assert_eq!(sent["sourceApp"], "BACKCORD");
    }
}
