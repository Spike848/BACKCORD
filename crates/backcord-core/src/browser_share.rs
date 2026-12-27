//! Share to a Browser (web_extras, `settings/pages/web_extras_page.rs`): while
//! BACKCORD shares a screen, a window or a camera with Go Live, the same
//! picture also goes to up to three people who open a link in Chrome,
//! Edge or Firefox, with no account: a small web server of BACKCORD's own
//! in the stream worker serves a page and the picture as Motion JPEG
//! (`multipart/x-mixed-replace`), which every browser shows in an image.
//!
//! The link carries a random key, and a password can be asked as well
//! (the browser's own sign-in box, HTTP Basic). It's plain HTTP: on the
//! same network, or from outside through a port forwarded on the router.
//! Nothing of the account is served; frames are made only while someone
//! watches, smaller than the stream, a few each second, and the server
//! stops with the stream. The window sets the [`Config`]; a stream worker
//! started while it's set hears it through [`ENV`].

use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

/// The configuration as JSON, for a stream worker.
pub const ENV: &str = "BACKCORD_MR2_WEB";
/// The most people watching at once.
pub const VIEWERS: usize = 3;
/// The port when none is typed.
pub const DEFAULT_PORT: u16 = 8787;
/// The largest picture served, either side, and how many each second.
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const DEFAULT_FPS: u32 = 10;
/// JPEG's quality, out of 100.
const QUALITY: u8 = 70;
/// The longest a request's head may be, and may take.
const HEAD: usize = 8 * 1024;
const HEAD_TIME: Duration = Duration::from_secs(5);
/// The longest a client may leave what it's sent untaken.
const SEND_TIME: Duration = Duration::from_secs(10);

/// The most wrong passwords an address may send in [`TRIES_TIME`]: past them
/// none of its is looked at until that's over, so one whose link got about
/// isn't guessed.
const TRIES: u32 = 10;
const TRIES_TIME: Duration = Duration::from_secs(60);

/// What the server serves on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub port: u16,
    /// The random key in the link.
    pub key: String,
    /// Asked by the browser too, when not empty.
    #[serde(default)]
    pub password: String,
    /// Pictures each second, 1 to 30.
    #[serde(default = "default_fps")]
    pub fps: u32,
}

fn default_fps() -> u32 {
    DEFAULT_FPS
}

impl Config {
    /// The page's address on `host`.
    pub fn link(&self, host: &str) -> String {
        let host = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.to_owned()
        };
        format!("http://{host}:{}/s/{}", self.port, self.key)
    }
}

#[cfg(not(any(test, feature = "test-fixtures")))]
fn with_config<T>(with: impl FnOnce(&mut Option<Config>) -> T) -> T {
    static CONFIG: Mutex<Option<Config>> = Mutex::new(None);
    with(
        &mut CONFIG
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    )
}

/// Each test has its own, on its thread: they run side by side.
#[cfg(any(test, feature = "test-fixtures"))]
fn with_config<T>(with: impl FnOnce(&mut Option<Config>) -> T) -> T {
    thread_local! {
        static CONFIG: std::cell::RefCell<Option<Config>> = const { std::cell::RefCell::new(None) };
    }
    CONFIG.with_borrow_mut(with)
}

/// Sets what a share from now on serves on; none turns it off.
pub fn set(config_to: Option<Config>) {
    with_config(|config| *config = config_to);
}

pub fn get() -> Option<Config> {
    with_config(|config| config.clone())
}

/// The configuration as a stream worker's [`ENV`], while it's on.
pub fn for_worker() -> Option<String> {
    serde_json::to_string(&get()?).ok()
}

/// A new random key, for this and BACKCORD's other doors on this computer
/// (Socket, the MCP server): 128 bits from the system's own cryptographic
/// randomness, as 32 hex digits. Not from `RandomState`, whose seeds are
/// made for hash tables: a thread's next ones follow from its first.
pub fn new_key() -> String {
    format!("{:032x}", rand::random::<u128>())
}

/// This PC's address on its network: the one the system would send from
/// to the internet (nothing is sent).
pub fn lan_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let address = socket.local_addr().ok()?.ip();
    (!address.is_unspecified() && !address.is_loopback()).then_some(address)
}

/// The latest picture as JPEG, and its number, which the watchers wait on.
#[derive(Default)]
struct Latest {
    jpeg: Option<Arc<Vec<u8>>>,
    number: u64,
    /// How many times what was offered was forgotten: a picture from before
    /// isn't shown ([`Server::forget`]).
    turn: u64,
}

struct Shared {
    config: Config,
    latest: Mutex<Latest>,
    came: Condvar,
    watching: AtomicUsize,
    stop: AtomicBool,
    wrong: Mutex<Wrong>,
}

/// The wrong passwords each address sent, and since when.
#[derive(Default)]
struct Wrong(HashMap<IpAddr, (u32, Instant)>);

impl Wrong {
    /// Whether `from` sent too many lately.
    fn held(&self, from: IpAddr, now: Instant) -> bool {
        self.0.get(&from).is_some_and(|(count, since)| {
            *count >= TRIES && now.saturating_duration_since(*since) < TRIES_TIME
        })
    }

    /// Counts one more of `from`'s, and lets go of the old ones.
    fn count(&mut self, from: IpAddr, now: Instant) {
        self.0
            .retain(|_, (_, since)| now.saturating_duration_since(*since) < TRIES_TIME);
        self.0.entry(from).or_insert((0, now)).0 += 1;
    }
}

impl Shared {
    fn latest(&self) -> std::sync::MutexGuard<'_, Latest> {
        self.latest
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// A running server; dropped, it stops, and so do its watchers.
pub struct Server {
    shared: Arc<Shared>,
    port: u16,
    /// RGBA pictures to make JPEG of, one at a time, each with the turn it
    /// was offered in.
    pictures: mpsc::SyncSender<(u64, u32, u32, Vec<u8>)>,
    last: Mutex<Option<Instant>>,
    /// A picture is wanted though nobody watches, in place of those
    /// forgotten.
    owed: AtomicBool,
    /// The last picture there was isn't the one shown: it came while nobody
    /// watched, or too soon.
    behind: AtomicBool,
}

impl Server {
    /// Starts serving on all of this PC's addresses at `config`'s port
    /// (0: one the system picks).
    pub fn start(config: Config) -> std::io::Result<Self> {
        let listener = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], config.port)))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared {
            config,
            latest: Mutex::default(),
            came: Condvar::new(),
            watching: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            wrong: Mutex::default(),
        });
        let (pictures, made) = mpsc::sync_channel::<(u64, u32, u32, Vec<u8>)>(1);
        let encoder = shared.clone();
        std::thread::Builder::new()
            .name("backcord-web-share-jpeg".into())
            .spawn(move || {
                while let Ok((turn, width, height, rgba)) = made.recv() {
                    if let Some(jpeg) = jpeg(width, height, &rgba) {
                        let mut latest = encoder.latest();
                        if latest.turn != turn {
                            continue;
                        }
                        latest.jpeg = Some(Arc::new(jpeg));
                        latest.number += 1;
                        encoder.came.notify_all();
                    }
                }
            })?;
        let listening = shared.clone();
        std::thread::Builder::new()
            .name("backcord-web-share".into())
            .spawn(move || accept(&listener, &listening))?;
        tracing::info!(port, "Share to a Browser is serving");
        Ok(Self {
            shared,
            port,
            pictures,
            last: Mutex::new(None),
            owed: AtomicBool::new(false),
            behind: AtomicBool::new(true),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// How many watch now.
    pub fn watching(&self) -> usize {
        self.shared.watching.load(Ordering::Relaxed)
    }

    /// The size the next picture is wanted at, fitting a picture
    /// `width` by `height`: none while nobody watches or it isn't due, but
    /// for the first after [`Server::forget`].
    pub fn wanted(&self, width: u32, height: u32) -> Option<(u32, u32)> {
        // Until it's taken.
        self.behind.store(true, Ordering::Relaxed);
        let idle = self.watching() == 0 && !self.owed.load(Ordering::Relaxed);
        if idle || width == 0 || height == 0 {
            return None;
        }
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if last.is_some_and(|at| at.elapsed() < self.every()) {
            return None;
        }
        *last = Some(Instant::now());
        Some(fit(width, height))
    }

    /// How far apart its pictures are.
    fn every(&self) -> Duration {
        Duration::from_secs(1) / self.shared.config.fps.clamp(1, 30)
    }

    /// Whether a picture is due that whoever watches lacks, for what gives
    /// none by itself while nothing in it changes.
    pub fn missing(&self) -> bool {
        let owed = self.owed.load(Ordering::Relaxed);
        if !owed && (self.watching() == 0 || !self.behind.load(Ordering::Relaxed)) {
            return false;
        }
        let last = self
            .last
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        last.is_none_or(|at| at.elapsed() >= self.every())
    }

    /// Hands over a picture of RGBA pixels; dropped while the last is still
    /// being made into a JPEG.
    pub fn offer(&self, width: u32, height: u32, rgba: Vec<u8>) {
        let turn = self.shared.latest().turn;
        if self.pictures.try_send((turn, width, height, rgba)).is_ok() {
            self.owed.store(false, Ordering::Relaxed);
            self.behind.store(false, Ordering::Relaxed);
        }
    }

    /// Shows nobody any more of what was offered until now, not even one
    /// still being made: the stream was paused or blurred.
    pub fn forget(&self) {
        {
            let mut latest = self.shared.latest();
            latest.jpeg = None;
            latest.turn += 1;
        }
        *self
            .last
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        self.owed.store(true, Ordering::Relaxed);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.shared.came.notify_all();
    }
}

/// `width` by `height` made to fit [`WIDTH`] by [`HEIGHT`], each even.
pub fn fit(width: u32, height: u32) -> (u32, u32) {
    let scale = (f64::from(WIDTH) / f64::from(width))
        .min(f64::from(HEIGHT) / f64::from(height))
        .min(1.0);
    let even = |size: f64| ((size as u32).max(2)) & !1;
    (
        even(f64::from(width) * scale),
        even(f64::from(height) * scale),
    )
}

/// RGBA pixels as a JPEG.
fn jpeg(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    if rgba.len() != (width * height * 4) as usize {
        return None;
    }
    let rgb: Vec<u8> = rgba
        .chunks_exact(4)
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    let mut out = Vec::with_capacity(rgb.len() / 10);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, QUALITY)
        .encode(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .ok()?;
    Some(out)
}

/// The most clients answered at once, about.
const CLIENTS: usize = 40;

fn accept(listener: &TcpListener, shared: &Arc<Shared>) {
    while !shared.stop.load(Ordering::Relaxed) {
        match listener.accept() {
            // Each client has a thread: past enough of them, none is taken.
            Ok(_) if Arc::strong_count(shared) > CLIENTS => {}
            Ok((stream, _)) => {
                let shared = shared.clone();
                let _ = std::thread::Builder::new()
                    .name("backcord-web-share-client".into())
                    .spawn(move || answer(stream, &shared));
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(150));
            }
            Err(error) => {
                tracing::debug!(%error, "Share to a Browser: a connection failed");
                std::thread::sleep(Duration::from_millis(150));
            }
        }
    }
}

/// What a request asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Asked {
    Page,
    Stream,
    Still,
    /// A wrong key, another path or method.
    Nothing,
    /// The key is right but the password missing or wrong.
    Password,
    /// The key is right, and its address sent too many wrong passwords
    /// ([`held_back`]).
    Later,
}

/// Whether a request's head gives a password, right or wrong.
fn gives_password(head: &str) -> bool {
    head.lines()
        .skip(1)
        .filter_map(|line| line.split_once(':'))
        .any(|(name, _)| name.trim().eq_ignore_ascii_case("authorization"))
}

/// What `head` asks, from `from`: [`asked`], but [`Asked::Later`] for a
/// password, right or wrong, of an address that sent too many wrong ones.
fn held_back(head: &str, from: Option<IpAddr>, shared: &Shared, now: Instant) -> Asked {
    let what = asked(head, &shared.config);
    let Some(from) = from else {
        return what;
    };
    if shared.config.password.is_empty() || what == Asked::Nothing || !gives_password(head) {
        return what;
    }
    let mut wrong = shared
        .wrong
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if wrong.held(from, now) {
        return Asked::Later;
    }
    if what == Asked::Password {
        wrong.count(from, now);
    }
    what
}

/// What a request's head asks of a server at `config`.
pub fn asked(head: &str, config: &Config) -> Asked {
    let mut lines = head.lines();
    let Some(first) = lines.next() else {
        return Asked::Nothing;
    };
    let mut parts = first.split_whitespace();
    let (Some("GET"), Some(path)) = (parts.next(), parts.next()) else {
        return Asked::Nothing;
    };
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let Some(rest) = path.strip_prefix("/s/") else {
        return Asked::Nothing;
    };
    let (key, what) = rest.split_once('/').unwrap_or((rest, ""));
    if config.key.is_empty() || !same(key.as_bytes(), config.key.as_bytes()) {
        return Asked::Nothing;
    }
    if !config.password.is_empty() {
        let given = lines
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.trim().eq_ignore_ascii_case("authorization"))
            .and_then(|(_, value)| basic_password(value.trim()));
        if !given.is_some_and(|given| same(given.as_bytes(), config.password.as_bytes())) {
            return Asked::Password;
        }
    }
    match what {
        "" => Asked::Page,
        "stream" => Asked::Stream,
        "still.jpg" => Asked::Still,
        _ => Asked::Nothing,
    }
}

/// Whether two keys are the same, taking as long whichever byte differs.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |differ, (x, y)| differ | (x ^ y)) == 0
}

/// The password of a Basic `Authorization` header; the name before it
/// can be anything.
pub fn basic_password(value: &str) -> Option<String> {
    let encoded = value
        .strip_prefix("Basic ")
        .or_else(|| value.strip_prefix("basic "))?;
    let decoded = base64_decode(encoded.trim())?;
    let decoded = String::from_utf8(decoded).ok()?;
    decoded
        .split_once(':')
        .map(|(_, password)| password.to_owned())
}

/// Standard base64, padding optional.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let value = |byte: u8| -> Option<u32> {
        Some(match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut count) = (0u32, 0);
    for byte in text.bytes().filter(|byte| *byte != b'=') {
        bits = (bits << 6) | value(byte)?;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Some(out)
}

/// The page a link opens: the picture, filling the window, with how to
/// make it full screen.
fn page(config: &Config) -> String {
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta name=\"referrer\" content=\"no-referrer\">\
         <title>BACKCORD</title><style>html,body{{margin:0;height:100%;background:#111;\
         color:#ccc;font:14px system-ui,sans-serif}}img{{width:100%;height:100%;\
         object-fit:contain;display:block}}p{{position:fixed;left:8px;bottom:4px;margin:0;\
         opacity:.6}}</style></head><body><img src=\"/s/{key}/stream\" alt=\"\" \
         ondblclick=\"this.requestFullscreen&&this.requestFullscreen()\">\
         <p>BACKCORD · double-click for full screen</p></body></html>",
        key = config.key
    )
}

/// A request's head, up to its empty line; none when it's longer than
/// [`HEAD`] or isn't whole `within` that time. The time is the whole head's:
/// one a client sends a byte at a time would hold its thread for hours, and
/// [`CLIENTS`] of them everyone else's place.
fn read_head(mut stream: &TcpStream, within: Duration) -> Option<String> {
    let until = Instant::now() + within;
    let mut head = Vec::new();
    let mut part = [0; 1024];
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || head.len() >= HEAD {
            return None;
        }
        stream.set_read_timeout(Some(left)).ok()?;
        let room = part.len().min(HEAD - head.len());
        let count = stream.read(&mut part[..room]).ok()?;
        if count == 0 {
            return None;
        }
        // The empty line can have begun in the part before.
        let from = head.len().saturating_sub(2);
        head.extend_from_slice(&part[..count]);
        let new = &head[from..];
        if new.windows(2).any(|pair| pair == b"\n\n")
            || new.windows(3).any(|three| three == b"\n\r\n")
        {
            return Some(String::from_utf8_lossy(&head).into_owned());
        }
    }
}

fn answer(mut writer: TcpStream, shared: &Shared) {
    // On Windows it comes as non-blocking as the listener is, and a picture
    // too large for its buffer would end the connection.
    if writer.set_nonblocking(false).is_err() {
        return;
    }
    let _ = writer.set_write_timeout(Some(SEND_TIME));
    let _ = writer.set_nodelay(true);
    let Some(head) = read_head(&writer, HEAD_TIME) else {
        return;
    };
    let config = &shared.config;
    let from = writer.peer_addr().ok().map(|address| address.ip());
    let _ = match held_back(&head, from, shared, Instant::now()) {
        Asked::Later => writer.write_all(
            b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 60\r\nContent-Length: 0\r\n\
              Connection: close\r\n\r\n",
        ),
        Asked::Nothing => writer
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
        Asked::Password => writer.write_all(
            b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"BACKCORD\"\r\n\
              Content-Length: 0\r\nConnection: close\r\n\r\n",
        ),
        Asked::Page => {
            let body = page(config);
            writer.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
                     Content-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
        }
        Asked::Still => {
            let jpeg = shared.latest().jpeg.clone();
            match jpeg {
                Some(jpeg) => writer
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\
                             Cache-Control: no-store\r\nConnection: close\r\n\r\n",
                            jpeg.len()
                        )
                        .as_bytes(),
                    )
                    .and_then(|()| writer.write_all(&jpeg)),
                None => writer.write_all(
                    b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                ),
            }
        }
        Asked::Stream => {
            stream_to(&mut writer, shared);
            Ok(())
        }
    };
}

/// Counts a watcher while it lives.
struct Watching<'a>(&'a AtomicUsize);

impl Drop for Watching<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Sends each new picture to `writer` until it goes or the server stops;
/// turned away when [`VIEWERS`] already watch.
fn stream_to(writer: &mut TcpStream, shared: &Shared) {
    let taken = shared
        .watching
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |now| {
            (now < VIEWERS).then_some(now + 1)
        });
    if taken.is_err() {
        let _ = writer.write_all(
            b"HTTP/1.1 503 Service Unavailable\r\nContent-Type: text/plain\r\nContent-Length: 39\r\n\
              Connection: close\r\n\r\nThree people already watch this stream.",
        );
        return;
    }
    let _counted = Watching(&shared.watching);
    if writer
        .write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: multipart/x-mixed-replace; boundary=backcordframe\r\n\
              Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        )
        .is_err()
    {
        return;
    }
    let mut seen = 0;
    while !shared.stop.load(Ordering::Relaxed) {
        let jpeg = {
            let mut latest = shared.latest();
            while latest.number == seen && !shared.stop.load(Ordering::Relaxed) {
                let (now, _) = shared
                    .came
                    .wait_timeout(latest, Duration::from_secs(1))
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                latest = now;
            }
            seen = latest.number;
            latest.jpeg.clone()
        };
        let Some(jpeg) = jpeg else { continue };
        let sent = writer
            .write_all(
                format!(
                    "--backcordframe\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
                    jpeg.len()
                )
                .as_bytes(),
            )
            .and_then(|()| writer.write_all(&jpeg))
            .and_then(|()| writer.write_all(b"\r\n"));
        if sent.is_err() {
            return;
        }
    }
}

/// The server of the share running in this process.
static SERVING: Mutex<Option<Server>> = Mutex::new(None);

fn serving() -> std::sync::MutexGuard<'static, Option<Server>> {
    SERVING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Holds the share's server; dropped with the share, it stops it.
pub struct Serving;

impl Drop for Serving {
    fn drop(&mut self) {
        let server = serving().take();
        drop(server);
    }
}

/// Starts the server of a share in this process when the configuration
/// is set ([`ENV`] in a stream worker), until what it gives is dropped.
pub fn serve_for_share() -> Option<Serving> {
    let config = std::env::var(ENV)
        .ok()
        .and_then(|json| serde_json::from_str::<Config>(&json).ok())
        .or_else(get)?;
    match Server::start(config) {
        Ok(server) => {
            *serving() = Some(server);
            Some(Serving)
        }
        Err(error) => {
            tracing::warn!(%error, "Share to a Browser couldn't start its server");
            None
        }
    }
}

/// The size the share's next picture is wanted at for its watchers, a
/// picture `width` by `height` made to fit: none without a server, a
/// watcher, or before it's due.
pub fn wanted(width: u32, height: u32) -> Option<(u32, u32)> {
    serving().as_ref()?.wanted(width, height)
}

/// Whether the share's server lacks the last picture ([`Server::missing`]).
pub fn missing() -> bool {
    serving().as_ref().is_some_and(Server::missing)
}

/// The share's server forgets the pictures it was given until now
/// ([`Server::forget`]).
pub fn forget() {
    if let Some(server) = serving().as_ref() {
        server.forget();
    }
}

/// Hands the share's server a picture of RGBA pixels at the size
/// [`wanted`] gave.
pub fn offer(width: u32, height: u32, rgba: Vec<u8>) {
    if let Some(server) = serving().as_ref() {
        server.offer(width, height, rgba);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(password: &str) -> Config {
        Config {
            port: 0,
            key: "abc123".into(),
            password: password.into(),
            fps: 30,
        }
    }

    #[test]
    fn requests_need_the_key_and_the_password() {
        let open = config("");
        assert_eq!(
            asked("GET /s/abc123 HTTP/1.1\r\nHost: x\r\n", &open),
            Asked::Page
        );
        assert_eq!(asked("GET /s/abc123/ HTTP/1.1\r\n", &open), Asked::Page);
        assert_eq!(
            asked("GET /s/abc123/stream HTTP/1.1\r\n", &open),
            Asked::Stream
        );
        assert_eq!(
            asked("GET /s/abc123/still.jpg?x=1 HTTP/1.1\r\n", &open),
            Asked::Still
        );
        assert_eq!(asked("GET /s/abc124 HTTP/1.1\r\n", &open), Asked::Nothing);
        assert_eq!(asked("GET /s/abc12 HTTP/1.1\r\n", &open), Asked::Nothing);
        assert_eq!(asked("POST /s/abc123 HTTP/1.1\r\n", &open), Asked::Nothing);
        assert_eq!(asked("GET / HTTP/1.1\r\n", &open), Asked::Nothing);
        let locked = config("pw");
        assert_eq!(
            asked("GET /s/abc123 HTTP/1.1\r\n", &locked),
            Asked::Password
        );
        // "anyone:pw" and "x:nope".
        assert_eq!(
            asked(
                "GET /s/abc123 HTTP/1.1\r\nAuthorization: Basic YW55b25lOnB3\r\n",
                &locked
            ),
            Asked::Page
        );
        assert_eq!(
            asked(
                "GET /s/abc123 HTTP/1.1\r\nauthorization: Basic eDpub3Bl\r\n",
                &locked
            ),
            Asked::Password
        );
        // A wrong key isn't told apart from nothing, password or not.
        assert_eq!(asked("GET /s/nope HTTP/1.1\r\n", &locked), Asked::Nothing);
    }

    #[test]
    fn basic_passwords_decode() {
        assert_eq!(basic_password("Basic YW55b25lOnB3").as_deref(), Some("pw"));
        assert_eq!(basic_password("Basic OnA6cQ==").as_deref(), Some("p:q"));
        assert_eq!(basic_password("Bearer x"), None);
        assert_eq!(basic_password("Basic !!!"), None);
    }

    #[test]
    fn links_sizes_and_keys() {
        let config = Config {
            port: 8787,
            ..config("")
        };
        assert_eq!(
            config.link("192.168.1.5"),
            "http://192.168.1.5:8787/s/abc123"
        );
        assert_eq!(config.link("fe80::1"), "http://[fe80::1]:8787/s/abc123");
        assert_eq!(fit(1920, 1080), (1280, 720));
        assert_eq!(fit(640, 480), (640, 480));
        assert_eq!(fit(1080, 1920), (404, 720));
        let (a, b) = (new_key(), new_key());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
        assert!(a.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }

    fn get_from(port: u16, path: &str) -> TcpStream {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        write!(stream, "GET {path} HTTP/1.1\r\nHost: here\r\n\r\n").unwrap();
        stream
    }

    #[test]
    fn serves_the_page_and_pictures_to_three_at_most() {
        let server = Server::start(config("")).unwrap();
        let port = server.port();
        let mut page = String::new();
        get_from(port, "/s/abc123")
            .read_to_string(&mut page)
            .unwrap();
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        assert!(page.contains("/s/abc123/stream"));
        let mut missing = String::new();
        get_from(port, "/s/wrong")
            .read_to_string(&mut missing)
            .unwrap();
        assert!(missing.starts_with("HTTP/1.1 404"));
        assert_eq!(server.wanted(1920, 1080), None, "nobody watches yet");
        assert!(!server.missing());
        let mut watchers: Vec<TcpStream> = (0..VIEWERS)
            .map(|_| get_from(port, "/s/abc123/stream"))
            .collect();
        let started = Instant::now();
        while server.watching() < VIEWERS && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(server.watching(), VIEWERS);
        let mut turned = String::new();
        get_from(port, "/s/abc123/stream")
            .read_to_string(&mut turned)
            .unwrap();
        assert!(turned.starts_with("HTTP/1.1 503"), "{turned}");
        // What came before they did is wanted again, and once taken no more.
        assert!(server.missing());
        let (width, height) = server.wanted(64, 32).expect("someone watches");
        assert_eq!((width, height), (64, 32));
        server.offer(width, height, vec![200; (width * height * 4) as usize]);
        std::thread::sleep(Duration::from_millis(1100));
        assert!(!server.missing());
        let mut got = vec![0; 512];
        let mut read = 0;
        while read < got.len() {
            match watchers[0].read(&mut got[read..]) {
                Ok(0) | Err(_) => break,
                Ok(count) => read += count,
            }
        }
        let got = String::from_utf8_lossy(&got[..read]);
        assert!(got.contains("multipart/x-mixed-replace"), "{got}");
        assert!(
            got.contains("--backcordframe\r\nContent-Type: image/jpeg"),
            "{got}"
        );
        watchers.clear();
        drop(server);
    }

    #[test]
    fn what_was_offered_before_a_pause_is_shown_to_nobody() {
        let server = Server::start(config("")).unwrap();
        let port = server.port();
        let still = || {
            let mut got = Vec::new();
            get_from(port, "/s/abc123/still.jpg")
                .read_to_end(&mut got)
                .unwrap();
            got.starts_with(b"HTTP/1.1 200")
        };
        let comes = || {
            let started = Instant::now();
            while !still() && started.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(20));
            }
            still()
        };
        server.offer(64, 32, vec![200; 64 * 32 * 4]);
        assert!(comes());
        server.forget();
        assert!(!still());
        // The still picture is taken with nobody watching, then no more is.
        assert_eq!(server.wanted(64, 32), Some((64, 32)));
        server.offer(64, 32, vec![20; 64 * 32 * 4]);
        assert!(comes());
        assert_eq!(server.wanted(64, 32), None);
        // One offered before and only made after isn't shown.
        server.offer(1280, 720, vec![200; 1280 * 720 * 4]);
        server.forget();
        std::thread::sleep(Duration::from_millis(100));
        assert!(!still());
        assert_eq!(server.shared.latest().turn, 2);
        assert!(server.owed.load(Ordering::Relaxed));
    }

    #[test]
    fn a_head_sent_a_byte_at_a_time_is_cut_off() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let mut slow = TcpStream::connect(address).unwrap();
        let (taken, _) = listener.accept().unwrap();
        let sending = std::thread::spawn(move || {
            for _ in 0..250 {
                if slow.write_all(b"a").is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        let started = Instant::now();
        assert_eq!(read_head(&taken, Duration::from_millis(300)), None);
        assert!(started.elapsed() < Duration::from_secs(3));
        drop(taken);
        sending.join().unwrap();
        // One that comes in parts, its empty line split, is whole.
        let mut parts = TcpStream::connect(address).unwrap();
        let (taken, _) = listener.accept().unwrap();
        let sending = std::thread::spawn(move || {
            for part in ["GET / HTTP/1.1\r\nHost: x\r", "\n\r", "\n"] {
                parts.write_all(part.as_bytes()).unwrap();
                std::thread::sleep(Duration::from_millis(30));
            }
        });
        assert_eq!(
            read_head(&taken, Duration::from_secs(5)).as_deref(),
            Some("GET / HTTP/1.1\r\nHost: x\r\n\r\n")
        );
        sending.join().unwrap();
    }

    #[test]
    fn a_password_isnt_guessed() {
        let shared = Shared {
            config: config("pw"),
            latest: Mutex::default(),
            came: Condvar::new(),
            watching: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            wrong: Mutex::default(),
        };
        let (from, now) = (Some(IpAddr::from([192, 168, 1, 9])), Instant::now());
        let none = "GET /s/abc123 HTTP/1.1\r\n";
        // "x:nope" and "anyone:pw".
        let wrong = "GET /s/abc123 HTTP/1.1\r\nauthorization: Basic eDpub3Bl\r\n";
        let right = "GET /s/abc123 HTTP/1.1\r\nAuthorization: Basic YW55b25lOnB3\r\n";
        // The browser's first request has none yet, which isn't a guess.
        for _ in 0..TRIES * 2 {
            assert_eq!(held_back(none, from, &shared, now), Asked::Password);
        }
        for _ in 0..TRIES {
            assert_eq!(held_back(wrong, from, &shared, now), Asked::Password);
        }
        assert_eq!(held_back(wrong, from, &shared, now), Asked::Later);
        assert_eq!(held_back(right, from, &shared, now), Asked::Later);
        let other = Some(IpAddr::from([192, 168, 1, 10]));
        assert_eq!(held_back(right, other, &shared, now), Asked::Page);
        // A wrong key is told nothing of it.
        let nope = "GET /s/nope HTTP/1.1\r\nauthorization: Basic eDpub3Bl\r\n";
        assert_eq!(held_back(nope, from, &shared, now), Asked::Nothing);
        let after = now + TRIES_TIME;
        assert_eq!(held_back(right, from, &shared, after), Asked::Page);
    }

    #[test]
    fn a_password_is_asked_by_the_browser() {
        let server = Server::start(config("secret")).unwrap();
        let mut answer = String::new();
        get_from(server.port(), "/s/abc123")
            .read_to_string(&mut answer)
            .unwrap();
        assert!(answer.starts_with("HTTP/1.1 401"));
        assert!(answer.contains("WWW-Authenticate: Basic"));
    }
}
