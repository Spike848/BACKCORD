//! VLESS Tunnel (Settings → Plugins): BACKCORD reaches Discord through
//! the person's own VLESS server, where their provider blocks Discord. It
//! doesn't speak VLESS itself: it writes a config for Xray-core, which the
//! person installs, from their `vless://` link, starts it with a SOCKS5
//! door on this PC only, and sends its connections through that door as
//! Security's proxy does. Xray stops when BACKCORD closes.

use std::{
    net::{SocketAddr, TcpStream},
    path::Path,
    process::Child,
    sync::Mutex,
    time::Duration,
};

use serde_json::{Value, json};

/// The local port the SOCKS5 door takes unless another is set.
pub const DEFAULT_PORT: u16 = 10808;

/// A `vless://` link read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub id: String,
    pub host: String,
    pub port: u16,
    /// Its query's fields, as written (`type`, `security`, `sni` and the rest).
    pub fields: Vec<(String, String)>,
}

impl Link {
    fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(field, _)| field.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .filter(|value| !value.is_empty())
    }
}

/// Reads `vless://UUID@host:port?type=...&security=...#name`.
pub fn parse(link: &str) -> Result<Link, String> {
    let link = link.trim();
    let rest = link
        .get(..8)
        .filter(|scheme| scheme.eq_ignore_ascii_case("vless://"))
        .map(|_| &link[8..])
        .ok_or("the link doesn't start with vless://")?;
    let rest = rest.split_once('#').map_or(rest, |(rest, _)| rest);
    let (place, query) = rest.split_once('?').unwrap_or((rest, ""));
    let place = place.trim_end_matches('/');
    let (id, address) = place.split_once('@').ok_or("the link has no id@server")?;
    let (host, port) = address
        .rsplit_once(':')
        .ok_or("the link's server has no port")?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let port: u16 = port.parse().map_err(|_| "the link's port isn't a number")?;
    if id.is_empty() || host.is_empty() || port == 0 {
        return Err("the link has no id, server or port".to_owned());
    }
    let fields = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (field, value) = pair.split_once('=').unwrap_or((pair, ""));
            (field.to_owned(), decode(value))
        })
        .collect();
    Ok(Link {
        id: decode(id),
        host: host.to_owned(),
        port,
        fields,
    })
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Some(byte) = std::str::from_utf8(&bytes[index + 1..index + 3])
                .ok()
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(byte);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Xray-core's config for `link`: a SOCKS5 door on 127.0.0.1:`port`, and
/// everything through the VLESS server.
pub fn xray_config(link: &Link, port: u16) -> Value {
    let network = link.field("type").unwrap_or("tcp");
    let security = link.field("security").unwrap_or("none");
    let mut user =
        json!({ "id": link.id, "encryption": link.field("encryption").unwrap_or("none") });
    if let Some(flow) = link.field("flow") {
        user["flow"] = json!(flow);
    }
    let mut stream = json!({ "network": network, "security": security });
    let server_name = link.field("sni").or_else(|| link.field("host"));
    match security {
        "tls" => {
            let mut tls = json!({});
            if let Some(name) = server_name {
                tls["serverName"] = json!(name);
            }
            if let Some(fingerprint) = link.field("fp") {
                tls["fingerprint"] = json!(fingerprint);
            }
            if let Some(alpn) = link.field("alpn") {
                tls["alpn"] = json!(alpn.split(',').collect::<Vec<_>>());
            }
            stream["tlsSettings"] = tls;
        }
        "reality" => {
            stream["realitySettings"] = json!({
                "serverName": server_name.unwrap_or_default(),
                "fingerprint": link.field("fp").unwrap_or("chrome"),
                "publicKey": link.field("pbk").unwrap_or_default(),
                "shortId": link.field("sid").unwrap_or_default(),
                "spiderX": link.field("spx").unwrap_or_default(),
            });
        }
        _ => {}
    }
    let path = link.field("path").unwrap_or("/");
    match network {
        "ws" => {
            let mut ws = json!({ "path": path });
            if let Some(host) = link.field("host") {
                ws["headers"] = json!({ "Host": host });
            }
            stream["wsSettings"] = ws;
        }
        "grpc" => {
            stream["grpcSettings"] = json!({
                "serviceName": link.field("serviceName").unwrap_or_default(),
                "multiMode": link.field("mode") == Some("multi"),
            });
        }
        "httpupgrade" => {
            stream["httpupgradeSettings"] =
                json!({ "path": path, "host": link.field("host").unwrap_or_default() });
        }
        "xhttp" | "splithttp" => {
            stream["xhttpSettings"] = json!({
                "path": path,
                "host": link.field("host").unwrap_or_default(),
                "mode": link.field("mode").unwrap_or("auto"),
            });
        }
        _ => {}
    }
    json!({
        "log": { "loglevel": "warning" },
        "inbounds": [{
            "listen": "127.0.0.1",
            "port": port,
            "protocol": "socks",
            "settings": { "auth": "noauth", "udp": true },
        }],
        "outbounds": [
            {
                "tag": "vless",
                "protocol": "vless",
                "settings": { "vnext": [{ "address": link.host, "port": link.port, "users": [user] }] },
                "streamSettings": stream,
            },
            { "tag": "direct", "protocol": "freedom" },
        ],
    })
}

/// The Xray BACKCORD started.
static XRAY: Mutex<Option<Child>> = Mutex::new(None);

fn listening(port: u16) -> bool {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&address, Duration::from_millis(150)).is_ok()
}

/// Writes `config` and starts `xray` with it, waiting up to three seconds
/// for its door to open; a door already open on `port` is taken as an
/// Xray still running from before. Gives the proxy address to use.
pub fn start(xray: &Path, config_file: &Path, config: &Value, port: u16) -> Result<String, String> {
    let proxy = format!("socks5://127.0.0.1:{port}");
    if listening(port) {
        tracing::info!(port, "VLESS Tunnel: its port already answers; using it");
        return Ok(proxy);
    }
    let written = serde_json::to_vec_pretty(config).map_err(|error| error.to_string())?;
    std::fs::write(config_file, written).map_err(|error| error.to_string())?;
    let mut command = std::process::Command::new(xray);
    command
        .arg("run")
        .arg("-c")
        .arg(config_file)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes up.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    for _ in 0..30 {
        if listening(port) {
            *XRAY
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(child);
            tracing::info!(port, "VLESS Tunnel: Xray is up");
            return Ok(proxy);
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("Xray ended at once ({status})"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    *XRAY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(child);
    tracing::warn!(
        port,
        "VLESS Tunnel: Xray started but its port doesn't answer yet"
    );
    Ok(proxy)
}

/// Stops the Xray BACKCORD started, if one runs.
pub fn stop() {
    if let Some(mut child) = XRAY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
    {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reality_link_becomes_xrays_config() {
        let link = parse(
            "vless://0a1b2c3d-1111-2222-3333-444455556666@example.org:443?encryption=none&security=reality&sni=www.example.com&fp=chrome&pbk=KEY&sid=ab12&type=tcp&flow=xtls-rprx-vision#My%20server",
        )
        .expect("a link");
        assert_eq!(link.host, "example.org");
        assert_eq!(link.port, 443);
        let config = xray_config(&link, 10808);
        assert_eq!(config["inbounds"][0]["listen"], "127.0.0.1");
        assert_eq!(config["inbounds"][0]["port"], 10808);
        let out = &config["outbounds"][0];
        assert_eq!(out["protocol"], "vless");
        let user = &out["settings"]["vnext"][0]["users"][0];
        assert_eq!(user["id"], "0a1b2c3d-1111-2222-3333-444455556666");
        assert_eq!(user["flow"], "xtls-rprx-vision");
        assert_eq!(out["streamSettings"]["security"], "reality");
        assert_eq!(out["streamSettings"]["realitySettings"]["publicKey"], "KEY");
        assert_eq!(
            out["streamSettings"]["realitySettings"]["serverName"],
            "www.example.com"
        );
    }

    #[test]
    fn a_websocket_tls_link_and_bad_links() {
        let link = parse(
            "vless://id@[2001:db8::1]:8443?type=ws&security=tls&path=%2Fws&host=cdn.example.com",
        )
        .expect("a link");
        assert_eq!(link.host, "2001:db8::1");
        let stream = &xray_config(&link, 1080)["outbounds"][0]["streamSettings"];
        assert_eq!(stream["network"], "ws");
        assert_eq!(stream["wsSettings"]["path"], "/ws");
        assert_eq!(stream["wsSettings"]["headers"]["Host"], "cdn.example.com");
        assert_eq!(stream["tlsSettings"]["serverName"], "cdn.example.com");
        assert!(parse("vmess://abc").is_err());
        assert!(parse("vless://example.org:443").is_err());
        assert!(parse("vless://id@example.org").is_err());
    }
}
