//! VLESS Tunnel (Settings → Plugins): BACKCORD reaches Discord through
//! the person's own VLESS server, where their provider blocks Discord. It
//! doesn't speak VLESS itself: it writes a config for Xray-core, which the
//! person installs, from their `vless://` link, starts it with a SOCKS5
//! door on this PC only, which asks for a name and password made for this
//! run, and sends its connections through that door as Security's proxy
//! does. Xray stops when BACKCORD closes.

use std::{
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Child,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

use serde_json::{Value, json};

/// How long Xray has to open its door.
const OPENS_WITHIN: Duration = Duration::from_secs(8);

/// The SOCKS5 door Xray opens on this PC: its port, and the name and
/// password it asks for, so no other program here goes through the
/// person's server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Door {
    pub port: u16,
    pub user: String,
    pub password: String,
}

impl Door {
    /// A door on the port `asked` names, or on a free one when it's empty,
    /// with a login of its own.
    pub fn new(asked: &str) -> Result<Self, String> {
        let port = match asked.trim() {
            "" => 0,
            port => port
                .parse::<u16>()
                .ok()
                .filter(|port| *port > 0)
                .ok_or("the local port isn't a number from 1 to 65535")?,
        };
        // Free now: what already answers there isn't the person's Xray, or
        // is one BACKCORD can't tell from another program.
        let free = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .and_then(|listener| listener.local_addr())
            .map_err(|_| format!("another program uses the local port {port}"))?;
        Ok(Self {
            port: free.port(),
            user: uuid::Uuid::new_v4().simple().to_string(),
            password: uuid::Uuid::new_v4().simple().to_string(),
        })
    }

    /// Its address, as Security's proxy is written.
    pub fn proxy(&self) -> String {
        format!(
            "socks5h://{}:{}@127.0.0.1:{}",
            self.user, self.password, self.port
        )
    }
}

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

/// Xray-core's config for `link`: `door` on 127.0.0.1, and everything
/// through the VLESS server.
pub fn xray_config(link: &Link, door: &Door) -> Value {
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
            "port": door.port,
            "protocol": "socks",
            "settings": {
                "auth": "password",
                "accounts": [{ "user": door.user, "pass": door.password }],
                "udp": true,
            },
        }],
        "outbounds": [
            {
                "tag": "vless",
                "protocol": "vless",
                "settings": { "vnext": [{ "address": link.host, "port": link.port, "users": [user] }] },
                "streamSettings": stream,
            },
        ],
    })
}

/// Xray's config in the data folder, while Xray starts.
const CONFIG: &str = "vless-tunnel.json";

/// The Xray BACKCORD started.
static XRAY: Mutex<Running> = Mutex::new(Running {
    child: None,
    config: None,
    closed: false,
});

struct Running {
    /// From the moment it starts, its door open or not.
    child: Option<Child>,
    /// Its config, until it has read it.
    config: Option<PathBuf>,
    /// BACKCORD ends: none starts any more.
    closed: bool,
}

impl Running {
    fn end(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        // It names the person's server and the door's login.
        if let Some(config) = self.config.take() {
            let _ = std::fs::remove_file(config);
        }
    }
}

fn running() -> MutexGuard<'static, Running> {
    XRAY.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn listening(port: u16) -> bool {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&address, Duration::from_millis(150)).is_ok()
}

/// A tunnel about to open: its door's address is known before Xray runs, so
/// what connects can be set to go through it at once.
pub struct Opening {
    xray: PathBuf,
    config: Value,
    door: Door,
}

impl Opening {
    /// As VLESS Tunnel's fields say, `link` the person's server, `port` the
    /// door's (empty for a free one) and `xray` the program (empty for the
    /// one on the PATH). Starts nothing.
    pub fn new(link: &str, port: &str, xray: &str) -> Result<Self, String> {
        let link = parse(link)?;
        let door = Door::new(port)?;
        let xray = match xray.trim() {
            "" => "xray",
            path => path.trim_matches('"'),
        };
        Ok(Self {
            xray: xray.into(),
            config: xray_config(&link, &door),
            door,
        })
    }

    /// The proxy address to use, once it's open.
    pub fn proxy(&self) -> String {
        self.door.proxy()
    }

    /// Starts Xray and waits for its door, [`OPENS_WITHIN`] at most: never
    /// on the window's thread.
    pub fn open(self, root: &Path) -> Result<(), String> {
        let config_file = root.join(CONFIG);
        let started = start(&self.xray, &config_file, &self.config, self.door.port);
        // Xray has read it.
        if let Some(config) = running().config.take() {
            let _ = std::fs::remove_file(config);
        }
        started
    }
}

/// Opens the tunnel and gives the proxy address to use, for a start without
/// a window; the fields as [`Opening::new`] takes them.
pub fn open(root: &Path, link: &str, port: &str, xray: &str) -> Result<String, String> {
    let opening = Opening::new(link, port, xray)?;
    let proxy = opening.proxy();
    opening.open(root).map(|()| proxy)
}

/// Writes `config` for this account of the computer alone.
fn write_config(file: &Path, config: &Value) -> std::io::Result<()> {
    use std::io::Write;
    let _ = std::fs::remove_file(file);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .open(file)?
        .write_all(&serde_json::to_vec_pretty(config)?)
}

/// Writes `config` and starts `xray` with it, waiting for its door to open.
/// One that ends, as when it can't have its port, or doesn't open it in time
/// is an error, and isn't left running. [`stop`] ends the wait.
fn start(xray: &Path, config_file: &Path, config: &Value, port: u16) -> Result<(), String> {
    const CLOSING: &str = "BACKCORD is closing";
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
    {
        // Held from the look at `closed` to the child kept, so one started as
        // BACKCORD ends is ended too.
        let mut running = running();
        running.end();
        if running.closed {
            return Err(CLOSING.to_owned());
        }
        running.config = Some(config_file.to_owned());
        write_config(config_file, config).map_err(|error| error.to_string())?;
        running.child = Some(command.spawn().map_err(|error| error.to_string())?);
    }
    let since = Instant::now();
    let mut answered = false;
    while since.elapsed() < OPENS_WITHIN {
        // Looked at after the door too: another program that took the port
        // first answers there while Xray ends.
        {
            let mut running = running();
            let Some(child) = &mut running.child else {
                return Err(CLOSING.to_owned());
            };
            if let Ok(Some(status)) = child.try_wait() {
                running.child = None;
                return Err(format!("Xray ended at once ({status})"));
            }
        }
        if answered {
            tracing::info!(port, "VLESS Tunnel: Xray is up");
            return Ok(());
        }
        answered = listening(port);
        std::thread::sleep(Duration::from_millis(100));
    }
    running().end();
    Err("Xray started but didn't open its local port".to_owned())
}

/// Stops the Xray BACKCORD started, its door open yet or not, as BACKCORD
/// ends: none starts after it.
pub fn stop() {
    let mut running = running();
    running.closed = true;
    running.end();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn door() -> Door {
        Door {
            port: 10808,
            user: "me".into(),
            password: "secret".into(),
        }
    }

    /// Each run's door has a login of its own, on a free port; a port
    /// something already listens on is refused, never trusted.
    #[test]
    fn a_door_is_new_each_time_and_never_someone_elses() {
        let (one, other) = (Door::new("").unwrap(), Door::new(" ").unwrap());
        assert!(one.port > 0);
        assert_ne!(one.password, other.password);
        assert_eq!(door().proxy(), "socks5h://me:secret@127.0.0.1:10808");
        let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        assert!(Door::new(&port.to_string()).is_err());
        assert!(Door::new("70000").is_err());
        assert!(Door::new("0").is_err());
    }

    /// Closed while its tunnel was still to open, BACKCORD starts no Xray
    /// that would outlive it, and leaves no config behind.
    #[test]
    fn no_tunnel_opens_once_backcord_ends() {
        let folder = tempfile::tempdir().expect("a folder");
        let missing = folder.path().join("no-xray-here");
        let opening = Opening::new(
            "vless://id@example.org:443",
            "",
            &missing.display().to_string(),
        )
        .expect("read");
        assert!(opening.proxy().starts_with("socks5h://"));
        stop();
        assert_eq!(
            opening.open(folder.path()),
            Err("BACKCORD is closing".to_owned())
        );
        // For the tests beside it.
        running().closed = false;
        assert!(!folder.path().join(CONFIG).exists());
    }

    /// An Xray that isn't there is an error, and leaves no config behind.
    #[test]
    fn a_tunnel_that_cant_start_says_so() {
        let folder = tempfile::tempdir().expect("a folder");
        let missing = folder.path().join("no-xray-here");
        let opened = open(
            folder.path(),
            "vless://id@example.org:443",
            "",
            &missing.display().to_string(),
        );
        assert!(opened.is_err());
        assert!(!folder.path().join(CONFIG).exists());
    }

    #[test]
    fn a_reality_link_becomes_xrays_config() {
        let link = parse(
            "vless://0a1b2c3d-1111-2222-3333-444455556666@example.org:443?encryption=none&security=reality&sni=www.example.com&fp=chrome&pbk=KEY&sid=ab12&type=tcp&flow=xtls-rprx-vision#My%20server",
        )
        .expect("a link");
        assert_eq!(link.host, "example.org");
        assert_eq!(link.port, 443);
        let config = xray_config(&link, &door());
        let inbound = &config["inbounds"][0];
        assert_eq!(inbound["listen"], "127.0.0.1");
        assert_eq!(inbound["port"], 10808);
        assert_eq!(inbound["settings"]["auth"], "password");
        assert_eq!(inbound["settings"]["accounts"][0]["user"], "me");
        assert_eq!(inbound["settings"]["accounts"][0]["pass"], "secret");
        assert_eq!(
            config["outbounds"].as_array().map(Vec::len),
            Some(1),
            "no way out but the tunnel"
        );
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
        let stream = &xray_config(&link, &door())["outbounds"][0]["streamSettings"];
        assert_eq!(stream["network"], "ws");
        assert_eq!(stream["wsSettings"]["path"], "/ws");
        assert_eq!(stream["wsSettings"]["headers"]["Host"], "cdn.example.com");
        assert_eq!(stream["tlsSettings"]["serverName"], "cdn.example.com");
        assert!(parse("vmess://abc").is_err());
        assert!(parse("vless://example.org:443").is_err());
        assert!(parse("vless://id@example.org").is_err());
    }
}
