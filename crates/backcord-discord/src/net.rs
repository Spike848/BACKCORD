//! How BACKCORD reaches Discord, as Settings' Security page sets it: through
//! a proxy (HTTP, HTTPS or SOCKS5, with a name and password if it asks),
//! and looking names up over encrypted DNS (DNS over HTTPS) instead of the
//! system's. HTTPS requests take both through reqwest; the WebSockets (the
//! gateway, voice's signalling, Spotify's dealer, linking by QR code) open
//! their connection here, in TLS to an `https://` proxy as reqwest does. A call's sound
//! and video go over UDP straight to Discord's voice servers, or through a
//! SOCKS5 server's UDP relay with Voice Relay (`voice_relay.rs`). Set once as BACKCORD starts: a change takes effect on the
//! next start. A proxy or tunnel that is on and can't be used closes the
//! network instead ([`block`]): nothing goes straight behind the person's back.
//! Web views go the same way, at a door of theirs ([`web_way`]).

use std::{
    collections::HashMap,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    pin::Pin,
    sync::{
        Arc, Condvar, Mutex, OnceLock, RwLock, Weak,
        atomic::{AtomicBool, AtomicU16, Ordering},
    },
    task::{Context, Poll},
    time::{Duration, Instant},
};

use futures_util::{StreamExt, stream::FuturesUnordered};
use rustls::{ClientConfig, pki_types::ServerName};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf},
    net::TcpStream,
    sync::oneshot,
};

/// The proxy's address, such as `socks5://127.0.0.1:1080`, and the
/// DNS-over-HTTPS server's (its JSON API), when set.
static PROXY: RwLock<Option<String>> = RwLock::new(None);
static DOH: RwLock<Option<String>> = RwLock::new(None);
/// Whether the network is closed ([`block`]).
static BLOCKED: AtomicBool = AtomicBool::new(false);
/// The proxy of a closed network, which nothing answers at.
const DEAD: &str = "http://127.0.0.1:9";
/// What a connection refused by a closed network says.
const CLOSED: &str = "the proxy or tunnel set in BACKCORD isn't working, so nothing connects";

/// Sets the proxy and the encrypted DNS server every connection from now on
/// goes through; none for straight connections and the system's lookups. A
/// proxy that isn't one [`valid_proxy`] takes closes the network.
pub fn set(proxy: Option<String>, doh: Option<String>) {
    if proxy.as_deref().is_some_and(|proxy| !valid_proxy(proxy)) {
        block();
    }
    let proxy = proxy
        .filter(|proxy| valid_proxy(proxy))
        .map(|proxy| names_at_proxy(&proxy));
    let doh = doh.filter(|doh| doh.starts_with("https://"));
    tracing::info!(
        proxy = proxy.is_some(),
        encrypted_dns = doh.is_some(),
        "network settings"
    );
    *PROXY
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = proxy;
    *DOH.write().unwrap_or_else(|poisoned| poisoned.into_inner()) = doh;
}

/// `proxy` with its names looked up at the proxy: `socks5://` has reqwest
/// look each host up on this computer first, which tells the network's DNS
/// where BACKCORD goes; `socks5h://` hands the proxy the name.
fn names_at_proxy(proxy: &str) -> String {
    const LOCAL: &str = "socks5://";
    let proxy = proxy.trim();
    match proxy.get(..LOCAL.len()) {
        Some(scheme) if scheme.eq_ignore_ascii_case(LOCAL) => {
            format!("socks5h://{}", &proxy[LOCAL.len()..])
        }
        _ => proxy.to_owned(),
    }
}

/// Closes the network until BACKCORD starts again: the proxy or tunnel the
/// person turned on can't be used, and going straight would show their
/// network what they hid from it. Every request and WebSocket fails.
pub fn block() {
    BLOCKED.store(true, Ordering::Relaxed);
}

/// Whether the settings below are still being read, and what tells once they
/// aren't: see [`hold`].
static HELD: Mutex<bool> = Mutex::new(false);
static RELEASED: Condvar = Condvar::new();
/// Whether what's held waits for VLESS Tunnel to open its door
/// ([`hold_for_tunnel`]).
static OPENING: AtomicBool = AtomicBool::new(false);

/// Keeps what connects as BACKCORD starts waiting until [`release`]: the
/// account's files are read beside the window's settings, and a client made
/// before those say the proxy, the encrypted DNS or the request firewall
/// would go around them for as long as it lives. Dropped while still held,
/// as when the window fails to open, nothing connects any more.
#[must_use = "dropped, it closes the network"]
pub struct Held(());

pub fn hold() -> Held {
    *HELD.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = true;
    Held(())
}

/// As [`hold`], while VLESS Tunnel's door, set as the proxy already, opens:
/// the window is up meanwhile, and nothing it asks for goes to a door that
/// isn't there yet, nor around it. Dropped while still held, as when the
/// thread that opens it dies, nothing connects any more.
pub fn hold_for_tunnel() -> Held {
    OPENING.store(true, Ordering::SeqCst);
    hold()
}

/// Whether VLESS Tunnel's door is still to open.
pub fn opening() -> bool {
    OPENING.load(Ordering::SeqCst)
}

/// Waits while VLESS Tunnel's door opens; at once when none does.
pub async fn tunnel_opened() {
    while opening() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The settings are in place: what waited connects as they say.
pub fn release() {
    OPENING.store(false, Ordering::SeqCst);
    *HELD.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = false;
    RELEASED.notify_all();
}

impl Drop for Held {
    fn drop(&mut self) {
        if *HELD.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) {
            block();
            release();
        }
    }
}

/// Waits, blocking this thread, until the settings connections go by are in
/// place; at once when nothing holds them. Never on the window's thread,
/// which puts them there.
pub fn wait_released() {
    let held = HELD.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    drop(
        RELEASED
            .wait_while(held, |held| *held)
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    );
}

/// Whether the network is closed ([`block`]).
pub fn blocked() -> bool {
    BLOCKED.load(Ordering::Relaxed)
}

/// Whether connections go through a proxy or tunnel, or nowhere as it can't
/// be used: what BACKCORD can't send that way is refused, or asked about.
pub fn proxied() -> bool {
    blocked() || proxy().is_some()
}

/// An error while the network is closed, for what connects by itself.
pub(crate) fn open_network() -> io::Result<()> {
    if blocked() {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, CLOSED));
    }
    if opening() {
        return Err(io::Error::new(
            io::ErrorKind::NotConnected,
            "the tunnel set in BACKCORD is still starting",
        ));
    }
    Ok(())
}

pub(crate) fn proxy() -> Option<String> {
    PROXY
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

fn doh() -> Option<String> {
    DOH.read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// How a stream's worker or a chat window, a process of its own with its own
/// connection to Discord, is told how this one connects ([`for_worker`]).
pub const WORKER_ENV: &str = "BACKCORD_WORKER_NETWORK";

/// The proxy, the encrypted DNS and Voice Relay as set here, for a worker's
/// environment; none while everything goes straight.
pub fn for_worker() -> Option<String> {
    let (proxy, doh, (mode, server)) = (proxy(), doh(), crate::voice_relay::setting());
    if proxy.is_none() && doh.is_none() && mode == "off" && !blocked() {
        return None;
    }
    Some(
        serde_json::json!({
            "proxy": proxy,
            "doh": doh,
            "relay": mode,
            "relay_server": server,
            "blocked": blocked(),
        })
        .to_string(),
    )
}

/// A stream's worker or a chat window: connects as the BACKCORD that started
/// it does. One
/// that can't read how connects nowhere.
pub fn worker_from_env() {
    let Ok(told) = std::env::var(WORKER_ENV) else {
        return;
    };
    let Ok(told) = serde_json::from_str::<serde_json::Value>(&told) else {
        block();
        return;
    };
    let word = |key: &str| told[key].as_str().map(str::to_owned);
    if told["blocked"].as_bool().unwrap_or(false) {
        block();
    }
    set(word("proxy"), word("doh"));
    crate::voice_relay::set_from(
        told["relay"].as_str().unwrap_or("off"),
        word("relay_server"),
    );
}

/// Whether `address` is a proxy BACKCORD can use: `http://`, `https://`,
/// `socks5://` or `socks5h://`, a host and a port, perhaps a name and
/// password.
pub fn valid_proxy(address: &str) -> bool {
    url::Url::parse(address.trim()).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https" | "socks5" | "socks5h")
            && url.host_str().is_some_and(|host| !host.is_empty())
            && url.port_or_known_default().is_some()
    })
}

/// `builder` with the proxy and the encrypted DNS, as set, and with
/// Hardening's request firewall (`firewall.rs`) first while it or the
/// request log is on. Only then: any proxy added turns off reqwest's use
/// of the system's, which BACKCORD otherwise keeps.
pub(crate) fn configure(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    configure_as(until_opened(builder), proxy().as_deref(), blocked())
}

/// `builder` for a client that may be made while VLESS Tunnel's door opens
/// and lives on: until it's open its requests fail, before the door's
/// address is asked, which another program could answer at.
fn until_opened(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    if !opening() {
        return builder;
    }
    builder.proxy(dead_while(|| opening() || blocked()))
}

/// The proxy nothing answers at while `shut`; the next one a client was
/// given after.
fn dead_while(shut: impl Fn() -> bool + Send + Sync + 'static) -> reqwest::Proxy {
    reqwest::Proxy::custom(move |_| shut().then(|| url::Url::parse(DEAD).expect("a fixed address")))
}

/// [`configure`] with `address` as the proxy, or with the network closed.
fn configure_as(
    mut builder: reqwest::ClientBuilder,
    address: Option<&str>,
    closed: bool,
) -> reqwest::ClientBuilder {
    if closed {
        return builder.proxy(dead());
    }
    if crate::firewall::hooked() {
        builder = builder.proxy(crate::firewall::proxy());
    }
    if let Some(address) = address {
        builder = builder.proxy(reqwest::Proxy::all(address.trim()).unwrap_or_else(|error| {
            tracing::warn!(%error, "BACKCORD can't use that proxy; nothing connects");
            dead()
        }));
    }
    if doh().is_some() {
        builder = builder.dns_resolver(Arc::new(Doh));
    }
    builder
}

/// The proxy nothing answers at, so a request fails instead of going
/// straight.
fn dead() -> reqwest::Proxy {
    reqwest::Proxy::all(DEAD).expect("a fixed address")
}

/// A client's builder for requests that aren't the account's, such as the
/// update check's: with what [`configure`] sets, over HTTPS alone, also
/// where a redirect leads.
pub fn https_client() -> reqwest::ClientBuilder {
    // It can be made before any other request has chosen rustls' provider.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    configure(reqwest::Client::builder()).https_only(true)
}

/// A client's builder for a plug-in's own requests, with what [`configure`]
/// sets. With `listed`, for a plug-in kept to the sites it lists, never
/// through the system's proxy, which would look their names up itself.
pub fn plugin_client(listed: bool) -> reqwest::ClientBuilder {
    // A plug-in can ask before any other request has chosen rustls' provider.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    if listed {
        configure(reqwest::Client::builder().no_proxy())
    } else {
        configure(reqwest::Client::builder())
    }
}

/// How a web view connects ([`web_way`]); kept for as long as the view lives.
pub struct WebWay {
    /// What to add to the browser's arguments, with a space before it: none
    /// for a straight connection.
    arguments: String,
    /// The door it goes through, which closes with the last view.
    door: Option<Arc<Door>>,
}

/// WebView2's switches as wry gives them, less its own turning SmartScreen
/// off: Windows' check of the pages a view opens stays on.
const WEB_FEATURES: &str = "--disable-features=msWebOOUI,msPdfOOUI";

impl WebWay {
    /// The browser's arguments for a view that connects this way, with its
    /// `own`. Through the proxy SmartScreen is off: it asks Microsoft about
    /// each page, and nothing says it asks through the proxy.
    pub fn browser_arguments(&self, own: &str) -> String {
        let smart_screen = if self.door.is_some() {
            ",msSmartScreenProtection"
        } else {
            ""
        };
        format!("{WEB_FEATURES}{smart_screen} {own}{}", self.arguments)
    }
}

/// The way a web view opened now connects: straight, or through the proxy,
/// at a door on this computer, as Chromium signs in to no SOCKS5 proxy. An
/// error while the network is closed, or when the door can't open; the view
/// then mustn't.
pub fn web_way() -> io::Result<WebWay> {
    static OPEN: Mutex<Weak<Door>> = Mutex::new(Weak::new());
    /// The door's port, the same for the whole run where it can be: WebView2
    /// takes no other arguments while its last browser is still ending.
    static PORT: AtomicU16 = AtomicU16::new(0);
    open_network()?;
    let Some(proxy) = proxy() else {
        return Ok(WebWay {
            arguments: String::new(),
            door: None,
        });
    };
    let mut open = OPEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let door = if let Some(door) = open.upgrade() {
        door
    } else {
        let door = Arc::new(Door::open(proxy, PORT.load(Ordering::Relaxed))?);
        PORT.store(door.port, Ordering::Relaxed);
        *open = Arc::downgrade(&door);
        door
    };
    Ok(WebWay {
        arguments: web_arguments(door.port),
        door: Some(door),
    })
}

/// Chromium's arguments to go through the door at `port` alone: no lookups
/// of its own, and no WebRTC around it over UDP. It reaches this computer's
/// own addresses, where the captcha's page is served, without a proxy.
fn web_arguments(port: u16) -> String {
    format!(
        " --proxy-server=socks5://127.0.0.1:{port} \
         --host-resolver-rules=\"MAP * ~NOTFOUND , EXCLUDE 127.0.0.1 , EXCLUDE localhost\" \
         --force-webrtc-ip-handling-policy=disable_non_proxied_udp"
    )
}

/// A SOCKS5 server on this computer's loopback address, without a login,
/// that hands each connection to the proxy: open only while a web view uses
/// it, and on Windows only to BACKCORD's own ([`crate::web_door`]).
struct Door {
    port: u16,
    /// Dropped to close it.
    stop: Option<oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Door {
    /// Opens it at `port`, or at a free one when that's 0 or taken.
    fn open(proxy: String, port: u16) -> io::Result<Self> {
        let bind = |port| std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port));
        let listener = bind(port).or_else(|_| bind(0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let tls = crate::websocket::config().map_err(io::Error::other)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (stop, stopped) = oneshot::channel();
        let thread = std::thread::Builder::new()
            .name("backcord-web-door".into())
            .spawn(move || {
                runtime.block_on(web_door(listener, proxy.into(), tls, stopped));
                // Its connections end with it; a lookup going on isn't
                // waited for.
                runtime.shutdown_background();
            })?;
        Ok(Self {
            port,
            stop: Some(stop),
            thread: Some(thread),
        })
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        drop(self.stop.take());
        // Waited for, so its port is free again for the next view.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Takes the web views' connections until `stopped`.
async fn web_door(
    listener: std::net::TcpListener,
    proxy: Arc<str>,
    tls: Arc<ClientConfig>,
    mut stopped: oneshot::Receiver<()>,
) {
    let port = listener.local_addr().map_or(0, |address| address.port());
    let listener = match tokio::net::TcpListener::from_std(listener) {
        Ok(listener) => listener,
        Err(error) => return tracing::warn!(%error, "the web views' door can't open"),
    };
    let mut refused = false;
    loop {
        tokio::select! {
            _ = &mut stopped => return,
            accepted = listener.accept() => match accepted {
                Ok((_, from)) if !crate::web_door::is_our_web_view(from, port) => {
                    // Once, as another program can knock as often as it likes.
                    if !std::mem::replace(&mut refused, true) {
                        tracing::warn!("refused a program at the web views' door that isn't ours");
                    }
                }
                Ok((stream, _)) => {
                    let (proxy, tls) = (proxy.clone(), tls.clone());
                    tokio::spawn(async move {
                        if let Err(error) = web_visit(stream, &proxy, tls).await {
                            tracing::debug!(%error, "a web view's connection ended");
                        }
                    });
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            },
        }
    }
}

/// One connection of a web view's, through the proxy.
async fn web_visit(mut inside: TcpStream, proxy: &str, tls: Arc<ClientConfig>) -> io::Result<()> {
    let _ = inside.set_nodelay(true);
    let (host, port) =
        tokio::time::timeout(Duration::from_secs(10), web_ask(&mut inside)).await??;
    let opened = tokio::time::timeout(Duration::from_secs(30), through(proxy, &host, port, tls))
        .await
        .unwrap_or_else(|late| Err(late.into()));
    let mut outside = match opened {
        Ok(outside) => outside,
        Err(error) => {
            inside.write_all(&web_answer(1)).await?;
            return Err(error);
        }
    };
    inside.write_all(&web_answer(0)).await?;
    tokio::io::copy_bidirectional(&mut inside, &mut outside).await?;
    Ok(())
}

/// The door's answer to what was asked of it, by SOCKS5's codes: 0 is done.
fn web_answer(code: u8) -> [u8; 10] {
    [5, code, 0, 1, 0, 0, 0, 0, 0, 0]
}

/// Where a SOCKS5 client on `stream` asks to go: a host, an IPv6 address in
/// brackets, and a port. Only a connection is taken, never SOCKS5's UDP or
/// listening.
async fn web_ask<S: AsyncRead + AsyncWrite + Unpin>(stream: &mut S) -> io::Result<(String, u16)> {
    let strange = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_owned());
    let mut hello = [0u8; 2];
    stream.read_exact(&mut hello).await?;
    if hello[0] != 5 {
        return Err(strange("not SOCKS5"));
    }
    let mut ways = vec![0u8; usize::from(hello[1])];
    stream.read_exact(&mut ways).await?;
    if !ways.contains(&0) {
        stream.write_all(&[5, 0xff]).await?;
        return Err(strange("a login the door has none for"));
    }
    stream.write_all(&[5, 0]).await?;
    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await?;
    let host = match head[3] {
        1 => {
            let mut ip = [0u8; 4];
            stream.read_exact(&mut ip).await?;
            Ipv4Addr::from(ip).to_string()
        }
        3 => {
            let mut length = [0u8; 1];
            stream.read_exact(&mut length).await?;
            let mut name = vec![0u8; usize::from(length[0])];
            stream.read_exact(&mut name).await?;
            // It can go into an HTTP proxy's CONNECT line: no spaces, no
            // line ends.
            if name.is_empty() || !name.iter().all(u8::is_ascii_graphic) {
                return Err(strange("no host's name"));
            }
            String::from_utf8_lossy(&name).into_owned()
        }
        4 => {
            let mut ip = [0u8; 16];
            stream.read_exact(&mut ip).await?;
            format!("[{}]", Ipv6Addr::from(ip))
        }
        _ => return Err(strange("an address of no known kind")),
    };
    let mut port = [0u8; 2];
    stream.read_exact(&mut port).await?;
    if head[0] != 5 || head[1] != 1 {
        stream.write_all(&web_answer(7)).await?;
        return Err(strange("only connections are taken"));
    }
    Ok((host, u16::from_be_bytes(port)))
}

/// A connection to a host, as [`through`] opens it: plain TCP, or the TLS
/// an `https://` proxy speaks with the tunnel to the host inside it. A
/// WebSocket's own TLS to the host goes on top of either.
pub enum Stream {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_read(cx, buf),
            Self::Tls(stream) => Pin::new(&mut **stream).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_write(cx, buf),
            Self::Tls(stream) => Pin::new(&mut **stream).poll_write(cx, buf),
        }
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_write_vectored(cx, bufs),
            Self::Tls(stream) => Pin::new(&mut **stream).poll_write_vectored(cx, bufs),
        }
    }

    fn is_write_vectored(&self) -> bool {
        match self {
            Self::Plain(stream) => stream.is_write_vectored(),
            Self::Tls(stream) => stream.is_write_vectored(),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_flush(cx),
            Self::Tls(stream) => Pin::new(&mut **stream).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_shutdown(cx),
            Self::Tls(stream) => Pin::new(&mut **stream).poll_shutdown(cx),
        }
    }
}

/// A connection to `host` at `port` through the proxy at `address`:
/// SOCKS5, or HTTP CONNECT, in TLS first for an `https://` proxy, which
/// `tls` checks as it does Discord's certificates.
pub(crate) async fn through(
    address: &str,
    host: &str,
    port: u16,
    tls: Arc<ClientConfig>,
) -> io::Result<Stream> {
    let url = url::Url::parse(address.trim())
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    let proxy_host = url.host_str().unwrap_or_default().to_owned();
    let proxy_port = url.port_or_known_default().unwrap_or(1080);
    let user = (!url.username().is_empty()).then(|| {
        let decode = |part: &str| percent_decode(part);
        (
            decode(url.username()),
            decode(url.password().unwrap_or_default()),
        )
    });
    let mut stream = connect_any(&proxy_host, proxy_port).await?;
    match url.scheme() {
        "socks5" | "socks5h" => {
            socks5(&mut stream, host, port, user.as_ref()).await?;
            Ok(Stream::Plain(stream))
        }
        "https" => {
            let name = match url.host() {
                Some(url::Host::Ipv4(ip)) => ServerName::from(IpAddr::V4(ip)),
                Some(url::Host::Ipv6(ip)) => ServerName::from(IpAddr::V6(ip)),
                _ => ServerName::try_from(proxy_host)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?,
            };
            let mut stream = tokio_rustls::TlsConnector::from(tls)
                .connect(name, stream)
                .await
                .map_err(|error| {
                    io::Error::new(
                        error.kind(),
                        format!("HTTPS proxy: no secure connection to it ({error})"),
                    )
                })?;
            http_connect(&mut stream, host, port, user.as_ref()).await?;
            Ok(Stream::Tls(Box::new(stream)))
        }
        _ => {
            http_connect(&mut stream, host, port, user.as_ref()).await?;
            Ok(Stream::Plain(stream))
        }
    }
}

/// How long an address has to answer before the next is tried beside it:
/// what browsers wait (RFC 8305, "Happy Eyeballs").
const APART: Duration = Duration::from_millis(250);

/// Connects to the first of `host`'s addresses that answers. One that says
/// nothing holds the rest up for [`APART`] alone: a network whose IPv6 leads
/// nowhere took 21 s to say so on Windows, longer than the gateway waits to
/// connect, so it never reached the addresses that worked.
pub(crate) async fn connect_any(host: &str, port: u16) -> io::Result<TcpStream> {
    let addresses = by_turns(resolve(host).await?);
    let connect = |ip| TcpStream::connect(SocketAddr::new(ip, port));
    let stream = first_to_answer(addresses, APART, connect)
        .await
        .unwrap_or_else(|| {
            Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("no address for {host}"),
            ))
        })?;
    let _ = stream.set_nodelay(true);
    Ok(stream)
}

/// `addresses` with IPv6 and IPv4 in turn, the kind the system put first
/// still first: a kind that doesn't work holds up the other for one turn.
fn by_turns(addresses: Vec<IpAddr>) -> Vec<IpAddr> {
    let six = addresses.first().is_some_and(IpAddr::is_ipv6);
    let (first, other): (Vec<_>, Vec<_>) =
        addresses.into_iter().partition(|ip| ip.is_ipv6() == six);
    let (mut first, mut other) = (first.into_iter(), other.into_iter());
    let mut turns = Vec::with_capacity(first.len() + other.len());
    loop {
        let (one, two) = (first.next(), other.next());
        if one.is_none() && two.is_none() {
            return turns;
        }
        turns.extend(one.into_iter().chain(two));
    }
}

/// What the first of `addresses` to answer gives, the next tried once the
/// last failed or has been silent for `apart`; the last failure when none
/// answers, and none for no addresses.
async fn first_to_answer<T, F: Future<Output = io::Result<T>>>(
    addresses: Vec<IpAddr>,
    apart: Duration,
    connect: impl Fn(IpAddr) -> F,
) -> Option<io::Result<T>> {
    let mut waiting = addresses.into_iter();
    let mut trying = FuturesUnordered::new();
    trying.push(connect(waiting.next()?));
    loop {
        let next = tokio::select! {
            answer = trying.next() => match answer? {
                Ok(connected) => return Some(Ok(connected)),
                Err(error) => match waiting.next() {
                    None if trying.is_empty() => return Some(Err(error)),
                    next => next,
                },
            },
            () = tokio::time::sleep(apart), if !waiting.as_slice().is_empty() => waiting.next(),
        };
        if let Some(ip) = next {
            trying.push(connect(ip));
        }
    }
}

/// `host`'s addresses: itself if it's one, this computer for its own name,
/// else from the encrypted DNS when one is set, else the system's. The
/// system's never stands in for an encrypted DNS that fails: the lookup
/// would show on the network, or be answered by what the person avoids.
/// Only the proxy's own name may be the local network's.
pub(crate) async fn resolve(host: &str) -> io::Result<Vec<IpAddr>> {
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        return Ok(vec![ip]);
    }
    if let Some(server) = doh().filter(|_| !is_this_computer(host)) {
        let failed = match lookup(&server, host).await {
            Ok(found) if !found.is_empty() => return Ok(found),
            Ok(_) => io::Error::new(
                io::ErrorKind::NotFound,
                format!("the encrypted DNS knows no address for {host}"),
            ),
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), host, "encrypted DNS failed");
                io::Error::other(format!(
                    "the encrypted DNS didn't answer for {host}: {error:#}"
                ))
            }
        };
        if !proxy().is_some_and(|proxy| is_host_of(&proxy, host)) {
            return Err(failed);
        }
    }
    Ok(tokio::net::lookup_host((host, 0))
        .await?
        .map(|address| address.ip())
        .collect())
}

/// Whether `host` is a name of this computer's own, which no DNS server is
/// asked about.
fn is_this_computer(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host == "localhost" || host.ends_with(".localhost")
}

/// Whether `host` is where the proxy at `address` listens.
pub(crate) fn is_host_of(address: &str, host: &str) -> bool {
    url::Url::parse(address.trim()).is_ok_and(|url| {
        url.host_str()
            .is_some_and(|named| named.eq_ignore_ascii_case(host))
    })
}

/// Each host's addresses, and until when they hold.
type Kept = Mutex<Option<HashMap<String, (Vec<IpAddr>, Instant)>>>;

/// The addresses DNS over HTTPS gives for `host`, kept for as long as it
/// says they hold (a minute at least, an hour at most).
async fn lookup(server: &str, host: &str) -> anyhow::Result<Vec<IpAddr>> {
    static KEPT: Kept = Mutex::new(None);
    if let Some((found, until)) = KEPT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get_or_insert_with(HashMap::new)
        .get(host)
        && *until > Instant::now()
    {
        return Ok(found.clone());
    }
    let mut found = Vec::new();
    let mut ttl = 3600u64;
    for kind in ["A", "AAAA"] {
        let mut url = url::Url::parse(server)?;
        url.query_pairs_mut()
            .append_pair("name", host)
            .append_pair("type", kind);
        let answer = doh_client()?
            .get(url)
            .header("accept", "application/dns-json")
            .send()
            .await?
            .error_for_status()?;
        let answer = dns_answer(answer).await?;
        // A failed lookup (SERVFAIL and the like) still comes as HTTP 200,
        // with no answer: an error, not "no address".
        if let Some(status) = answer["Status"].as_u64()
            && status != 0
        {
            anyhow::bail!("the encrypted DNS answered with status {status}");
        }
        for record in answer["Answer"].as_array().into_iter().flatten() {
            if let Some(ip) = record["data"]
                .as_str()
                .and_then(|data| data.parse::<IpAddr>().ok())
            {
                found.push(ip);
                ttl = ttl.min(record["TTL"].as_u64().unwrap_or(300));
            }
        }
        if !found.is_empty() {
            break;
        }
    }
    // No address isn't kept: for an hour, one passing failure would keep
    // that host out of reach.
    if found.is_empty() {
        return Ok(found);
    }
    let until = Instant::now() + Duration::from_secs(ttl.clamp(60, 3600));
    KEPT.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(host.to_owned(), (found.clone(), until));
    Ok(found)
}

/// What the encrypted DNS answered. A DNS message is at most 64 KiB, and its
/// JSON a few times that.
async fn dns_answer(answer: reqwest::Response) -> anyhow::Result<serde_json::Value> {
    const LARGEST: usize = 1024 * 1024;
    let answer = crate::file_fetch::read(answer, LARGEST).await?;
    Ok(serde_json::from_slice(&answer)?)
}

/// The client that asks the encrypted DNS: through the proxy, if any, and
/// the system's lookups for a server named rather than numbered. Over HTTPS
/// alone, also where a redirect leads: the names asked would show otherwise.
/// Without one no name is asked: a client of another kind would go around the
/// proxy.
fn doh_client() -> anyhow::Result<&'static reqwest::Client> {
    static CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let mut builder = until_opened(
            reqwest::Client::builder()
                .timeout(Duration::from_secs(8))
                .https_only(true),
        );
        if blocked() {
            builder = builder.proxy(dead());
        } else if let Some(address) = proxy() {
            builder = builder.proxy(reqwest::Proxy::all(address.trim()).unwrap_or_else(|_| dead()));
        }
        builder
            .build()
            .inspect_err(|error| tracing::error!(%error, "no client for the encrypted DNS"))
            .ok()
    });
    client
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("the encrypted DNS can't be asked"))
}

/// reqwest's lookups, over the encrypted DNS.
struct Doh;

impl reqwest::dns::Resolve for Doh {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let found = resolve(&host).await?;
            let addresses: reqwest::dns::Addrs =
                Box::new(found.into_iter().map(|ip| SocketAddr::new(ip, 0)));
            Ok(addresses)
        })
    }
}

/// Asks a SOCKS5 proxy on `stream` for a connection to `host` at `port`,
/// with a name and password if given. The proxy looks the name up.
async fn socks5(
    stream: &mut TcpStream,
    host: &str,
    port: u16,
    user: Option<&(String, String)>,
) -> io::Result<()> {
    let refused = |what: &str| {
        io::Error::new(
            io::ErrorKind::ConnectionRefused,
            format!("SOCKS5 proxy: {what}"),
        )
    };
    socks5_sign_in(stream, user).await?;
    let mut ask = vec![5, 1, 0];
    match host.trim_matches(['[', ']']).parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            ask.push(1);
            ask.extend(ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            ask.push(4);
            ask.extend(ip.octets());
        }
        Err(_) => {
            ask.push(3);
            ask.push(host.len().min(255) as u8);
            ask.extend(host.as_bytes().iter().take(255));
        }
    }
    ask.extend(port.to_be_bytes());
    stream.write_all(&ask).await?;
    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await?;
    if head[1] != 0 {
        return Err(refused(&format!(
            "refused the connection (code {})",
            head[1]
        )));
    }
    let rest = match head[3] {
        1 => 4,
        4 => 16,
        3 => {
            let mut length = [0u8; 1];
            stream.read_exact(&mut length).await?;
            usize::from(length[0])
        }
        _ => return Err(refused("answered strangely")),
    };
    let mut bound = vec![0u8; rest + 2];
    stream.read_exact(&mut bound).await?;
    Ok(())
}

/// Greets a SOCKS5 proxy on `stream` and signs in, with a name and
/// password if given; what to ask of it comes next.
pub(crate) async fn socks5_sign_in(
    stream: &mut TcpStream,
    user: Option<&(String, String)>,
) -> io::Result<()> {
    let refused = |what: &str| {
        io::Error::new(
            io::ErrorKind::ConnectionRefused,
            format!("SOCKS5 proxy: {what}"),
        )
    };
    match user {
        Some(_) => stream.write_all(&[5, 2, 0, 2]).await?,
        None => stream.write_all(&[5, 1, 0]).await?,
    }
    let mut chosen = [0u8; 2];
    stream.read_exact(&mut chosen).await?;
    match (chosen[1], user) {
        (0, _) => {}
        (2, Some((name, password))) => {
            let mut hello = vec![1, name.len().min(255) as u8];
            hello.extend(name.as_bytes().iter().take(255));
            hello.push(password.len().min(255) as u8);
            hello.extend(password.as_bytes().iter().take(255));
            stream.write_all(&hello).await?;
            let mut answer = [0u8; 2];
            stream.read_exact(&mut answer).await?;
            if answer[1] != 0 {
                return Err(refused("wrong name or password"));
            }
        }
        _ => return Err(refused("no way to sign in it accepts")),
    }
    Ok(())
}

/// Asks an HTTP proxy on `stream` to CONNECT to `host` at `port`, with a
/// name and password if given. Any 2xx answer opens the tunnel.
async fn http_connect<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    host: &str,
    port: u16,
    user: Option<&(String, String)>,
) -> io::Result<()> {
    use base64::Engine;
    use std::fmt::Write as _;
    let mut ask = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n");
    if let Some((name, password)) = user {
        let token = base64::engine::general_purpose::STANDARD.encode(format!("{name}:{password}"));
        let _ = write!(ask, "Proxy-Authorization: Basic {token}\r\n");
    }
    ask.push_str("\r\n");
    stream.write_all(ask.as_bytes()).await?;
    let mut answer = Vec::new();
    let mut byte = [0u8; 1];
    while !answer.ends_with(b"\r\n\r\n") {
        if answer.len() > 8192 || stream.read(&mut byte).await? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::ConnectionRefused,
                "HTTP proxy: no answer",
            ));
        }
        answer.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&answer);
    let mut words = head.lines().next().unwrap_or_default().splitn(3, ' ');
    let status = words.nth(1).unwrap_or_default();
    let reason = words.next().unwrap_or_default().trim();
    match status {
        "407" if user.is_some() => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "HTTP proxy: it refused the name and password (407)",
        )),
        "407" => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "HTTP proxy: it asks for a name and password (407); write them in its address",
        )),
        _ if status.len() == 3 && status.starts_with('2') => Ok(()),
        _ => Err(io::Error::new(
            io::ErrorKind::ConnectionRefused,
            if reason.is_empty() {
                format!("HTTP proxy refused the connection ({status})")
            } else {
                format!("HTTP proxy refused the connection ({status} {reason})")
            },
        )),
    }
}

/// `%XX` in a proxy's name or password, as its address writes it.
pub(crate) fn percent_decode(part: &str) -> String {
    let bytes = part.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Some(hex) = part.get(index + 1..index + 3)
            && let Ok(value) = u8::from_str_radix(hex, 16)
        {
            out.push(value);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// For the tests that read BACKCORD's own code.
#[cfg(test)]
pub(crate) use tests::sources;

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_dns_answer_without_end_is_left() {
        use crate::file_fetch::{Unread, endless, ends};
        let answer = endless("200 OK").await.send().await.unwrap();
        let error = ends(dns_answer(answer)).await.unwrap_err();
        assert!(matches!(error.downcast_ref(), Some(Unread::TooLarge)));
    }

    /// Every source of BACKCORD's, but for the tests': its path, with `/`,
    /// and its code without any space.
    pub(crate) fn sources() -> Vec<(String, String)> {
        fn find(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    if path.file_name().is_some_and(|name| name != "tests") {
                        find(&path, found);
                    }
                } else if path.extension().is_some_and(|kind| kind == "rs")
                    && path.file_name().is_some_and(|name| name != "tests.rs")
                {
                    found.push(path);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = Vec::new();
        find(&root.join("src"), &mut files);
        for each in std::fs::read_dir(root.join("crates")).unwrap() {
            let source = each.unwrap().path().join("src");
            if source.is_dir() {
                find(&source, &mut files);
            }
        }
        assert!(files.len() > 100, "the sources are there");
        files
            .into_iter()
            .map(|file| {
                let text: String = std::fs::read_to_string(&file)
                    .unwrap()
                    .split_whitespace()
                    .collect();
                // A file's own tests come last.
                let code = text.split("#[cfg(test)]modtests{").next().unwrap_or("");
                (file.to_string_lossy().replace('\\', "/"), code.to_owned())
            })
            .collect()
    }

    /// The addresses were tried one after the other: a silent one held up
    /// those that worked until the gateway gave up connecting.
    #[tokio::test]
    async fn an_address_that_says_nothing_doesnt_hold_up_the_next() {
        let [silent, refuses, works] =
            ["2001:db8::1", "192.0.2.1", "192.0.2.2"].map(|ip| ip.parse::<IpAddr>().unwrap());
        let connect = |ip: IpAddr| async move {
            if ip == silent {
                std::future::pending::<()>().await;
            }
            if ip == refuses {
                return Err(io::Error::from(io::ErrorKind::ConnectionRefused));
            }
            Ok(ip)
        };
        let soon = Duration::from_millis(10);
        let try_all = |addresses: Vec<IpAddr>| async move {
            tokio::time::timeout(
                Duration::from_secs(5),
                first_to_answer(addresses, soon, connect),
            )
            .await
            .expect("it doesn't wait for the silent one")
        };
        let reached = try_all(vec![silent, refuses, works]).await;
        assert_eq!(reached.unwrap().unwrap(), works);
        let failed = try_all(vec![refuses, refuses]).await.unwrap();
        assert_eq!(failed.unwrap_err().kind(), io::ErrorKind::ConnectionRefused);
        assert!(try_all(Vec::new()).await.is_none());
    }

    #[test]
    fn both_kinds_of_address_are_tried_in_turn() {
        let ips =
            |all: &[&str]| -> Vec<IpAddr> { all.iter().map(|ip| ip.parse().unwrap()).collect() };
        assert_eq!(
            by_turns(ips(&["2001:db8::1", "2001:db8::2", "192.0.2.1"])),
            ips(&["2001:db8::1", "192.0.2.1", "2001:db8::2"])
        );
        assert_eq!(
            by_turns(ips(&["192.0.2.1", "192.0.2.2"])),
            ips(&["192.0.2.1", "192.0.2.2"])
        );
        assert!(by_turns(Vec::new()).is_empty());
    }

    #[test]
    fn proxies_backcord_takes() {
        assert!(valid_proxy("socks5://127.0.0.1:1080"));
        assert!(valid_proxy("http://user:pass@proxy.example:8080"));
        assert!(valid_proxy("https://proxy.example"));
        assert!(!valid_proxy("ftp://proxy.example:21"));
        assert!(!valid_proxy("127.0.0.1:1080"));
        assert!(!valid_proxy(""));
    }

    #[test]
    fn a_socks5_proxy_looks_names_up_itself() {
        assert_eq!(
            names_at_proxy(" SOCKS5://me:p%40ss@127.0.0.1:1080 "),
            "socks5h://me:p%40ss@127.0.0.1:1080"
        );
        for kept in ["socks5h://127.0.0.1:1080", "http://proxy.example:8080", ""] {
            assert_eq!(names_at_proxy(kept), kept);
        }
    }

    /// A SOCKS5 proxy is asked for the host by its name, so this computer
    /// never looks it up: `discord.invalid` has no address to find.
    #[tokio::test]
    async fn a_request_through_socks5_hands_over_the_name() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("socks5://{}", listener.local_addr().unwrap());
        let asked = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut hello = [0u8; 2];
            stream.read_exact(&mut hello).await.unwrap();
            let mut ways = vec![0u8; usize::from(hello[1])];
            stream.read_exact(&mut ways).await.unwrap();
            stream.write_all(&[5, 0]).await.unwrap();
            let mut head = [0u8; 5];
            stream.read_exact(&mut head).await.unwrap();
            assert_eq!(head[3], 3, "a name, not an address");
            let mut name = vec![0u8; usize::from(head[4])];
            stream.read_exact(&mut name).await.unwrap();
            String::from_utf8(name).unwrap()
        });
        let client = configure_as(
            reqwest::Client::builder().timeout(Duration::from_secs(10)),
            Some(&names_at_proxy(&address)),
            false,
        )
        .build()
        .unwrap();
        let _ = client.get("http://discord.invalid/").send().await;
        assert_eq!(asked.await.unwrap(), "discord.invalid");
    }

    /// While the network is closed a request never reaches its host, not
    /// even one that would answer.
    #[tokio::test]
    async fn a_closed_network_reaches_nothing() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = format!("http://{}/", listener.local_addr().unwrap());
        let client = configure_as(
            reqwest::Client::builder().timeout(Duration::from_secs(10)),
            None,
            true,
        )
        .build()
        .unwrap();
        assert!(client.get(host).send().await.is_err());
        let reached = tokio::time::timeout(Duration::from_millis(200), listener.accept()).await;
        assert!(reached.is_err(), "nothing connected to it");
    }

    /// A client made while VLESS Tunnel's door opens asks nothing at the
    /// door's port until it's open, and goes through it from then on.
    #[tokio::test]
    async fn a_client_waits_for_the_tunnels_door() {
        static SHUT: AtomicBool = AtomicBool::new(true);
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let door = format!("http://{}", listener.local_addr().unwrap());
        let client = configure_as(
            reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .proxy(dead_while(|| SHUT.load(Ordering::SeqCst))),
            Some(&door),
            false,
        )
        .build()
        .unwrap();
        assert!(client.get("http://discord.invalid/").send().await.is_err());
        let reached = tokio::time::timeout(Duration::from_millis(200), listener.accept()).await;
        assert!(reached.is_err(), "nothing knocked before it opened");
        SHUT.store(false, Ordering::SeqCst);
        let asked = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut line = [0u8; 27];
            stream.read_exact(&mut line).await.unwrap();
            line
        });
        let _ = client.get("http://discord.invalid/").send().await;
        assert_eq!(&asked.await.unwrap(), b"GET http://discord.invalid/");
    }

    #[test]
    fn this_computers_names_and_the_proxys_stay_off_the_encrypted_dns() {
        assert!(is_this_computer("localhost"));
        assert!(is_this_computer("App.LocalHost."));
        assert!(!is_this_computer("discord.com"));
        assert!(!is_this_computer("localhost.example"));
        assert!(is_host_of("socks5h://me@Router.lan:1080", "router.lan"));
        assert!(!is_host_of("socks5h://router.lan:1080", "discord.com"));
        assert!(!is_host_of("not an address", "discord.com"));
    }

    /// What the door makes of `asked`, after a greeting without a login,
    /// and the last code it answers with, if any.
    async fn asked(asked: &[u8]) -> (io::Result<(String, u16)>, Option<u8>) {
        let (mut browser, mut door) = tokio::io::duplex(1024);
        browser.write_all(&[5, 1, 0]).await.unwrap();
        browser.write_all(asked).await.unwrap();
        let found = web_ask(&mut door).await;
        drop(door);
        let mut answers = Vec::new();
        browser.read_to_end(&mut answers).await.unwrap();
        assert_eq!(answers[..2], [5, 0]);
        (found, answers.get(3).copied())
    }

    #[tokio::test]
    async fn the_web_views_door_takes_connections_alone() {
        let mut name = vec![5, 1, 0, 3, 11];
        name.extend(b"example.com");
        name.extend(443u16.to_be_bytes());
        let (found, _) = asked(&name).await;
        assert_eq!(found.unwrap(), ("example.com".to_owned(), 443));

        let (found, _) = asked(&[5, 1, 0, 1, 192, 0, 2, 7, 0, 80]).await;
        assert_eq!(found.unwrap(), ("192.0.2.7".to_owned(), 80));

        let mut six = vec![5, 1, 0, 4];
        six.extend("2001:db8::1".parse::<Ipv6Addr>().unwrap().octets());
        six.extend([1, 187]);
        let (found, _) = asked(&six).await;
        assert_eq!(found.unwrap(), ("[2001:db8::1]".to_owned(), 443));

        // SOCKS5's UDP, which would go around an HTTP proxy.
        let (found, code) = asked(&[5, 3, 0, 1, 0, 0, 0, 0, 0, 0]).await;
        assert!(found.is_err());
        assert_eq!(code, Some(7));

        // A line of its own for an HTTP proxy.
        let (found, _) = asked(b"\x05\x01\x00\x03\x05a\r\nb:\x00\x50").await;
        assert!(found.is_err());
    }

    /// The door is open while a web view holds it, and no longer.
    #[test]
    fn the_web_views_door_closes_with_the_last_view() {
        let door = Door::open("socks5h://127.0.0.1:9".to_owned(), 0).unwrap();
        let port = door.port;
        assert!(
            web_arguments(port).starts_with(&format!(" --proxy-server=socks5://127.0.0.1:{port} "))
        );
        let connect = || std::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port));
        let held = connect().unwrap();
        // SmartScreen checks a view's pages, but never around the proxy.
        let straight = WebWay {
            arguments: String::new(),
            door: None,
        };
        assert_eq!(
            straight.browser_arguments("--own"),
            "--disable-features=msWebOOUI,msPdfOOUI --own"
        );
        let through = WebWay {
            arguments: web_arguments(port),
            door: Some(Arc::new(door)),
        };
        let arguments = through.browser_arguments("--own");
        assert!(arguments.starts_with(
            "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --own --proxy-server="
        ));
        drop(through);
        assert!(connect().is_err());
        drop(held);
    }

    /// Every HTTP client goes through this module, so none forgets the proxy
    /// or tunnel; the others are named here with why.
    #[test]
    fn no_http_client_goes_around_the_proxy() {
        const OTHERS: [(&str, &str); 6] = [
            ("backcord-discord/src/net.rs", "this module"),
            (
                "backcord-discord/src/translate.rs",
                "a translation server on this computer",
            ),
            ("backcord-core/src/experiment.rs", "Matrix's"),
            ("backcord-core/src/matrix_", "Matrix's"),
            ("backcord-core/src/session/", "Matrix's"),
            ("backcord-core/src/voice_demo.rs", "Matrix's"),
        ];
        let mut around = Vec::new();
        for (name, code) in sources() {
            if OTHERS.iter().any(|(other, _)| name.contains(other)) {
                continue;
            }
            for made in [
                "Client::builder()",
                "ClientBuilder::new()",
                "reqwest::Client::new()",
                "reqwest::get(",
                // The system's DNS, around the encrypted one.
                "tokio::net::lookup_host(",
            ] {
                for (at, _) in code.match_indices(made) {
                    let before = code[..at].trim_end_matches("reqwest::");
                    // Matrix's own client isn't an HTTP one.
                    if !before.ends_with("configure(") && !before.ends_with("matrix_sdk::") {
                        around.push(format!("{name}: {made}"));
                    }
                }
            }
        }
        assert!(
            around.is_empty(),
            "make these with net::configure or net::https_client, and look names up with \
             net::resolve: {around:#?}"
        );
    }

    /// Released only, as dropping it held closes every test's network.
    #[test]
    fn what_connects_waits_for_the_settings() {
        // Nothing held: at once.
        wait_released();
        let held = hold();
        let (connected, heard) = std::sync::mpsc::channel();
        let waiting = std::thread::spawn(move || {
            wait_released();
            connected.send(()).unwrap();
        });
        assert!(
            heard.recv_timeout(Duration::from_millis(50)).is_err(),
            "not before the settings are in place"
        );
        release();
        heard.recv_timeout(Duration::from_secs(5)).unwrap();
        waiting.join().unwrap();
        drop(held);
        assert!(!blocked(), "released, the network stays open");
    }

    #[test]
    fn a_password_with_escapes_reads_as_written() {
        assert_eq!(percent_decode("p%40ss%3Aword"), "p@ss:word");
        assert_eq!(percent_decode("plain"), "plain");
    }
}
