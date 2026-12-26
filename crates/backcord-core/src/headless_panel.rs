//! Headless Mode's web panel (`outside_window`): a small page served by BACKCORD
//! itself, on 127.0.0.1 unless the setting names another address, that
//! shows how the headless BACKCORD is doing (its session, custom plug-ins
//! and their console, IRC Bridge and Folder Mirror), sends a message, and
//! shows and stops Bulk Actions' deletions of the account's own messages,
//! which go on here from where the window left them.
//! Every request needs the panel's key, made once and kept in
//! `mr4-panel.key` in the data folder. The key only signs in: from there
//! the browser has words of this run alone, one in a cookie and one in the
//! forms, so another site can't post to the panel through the browser. A
//! cookie goes to every port of its address, so it's the browser's for a
//! path nobody else's page is on: another program's page on this computer
//! doesn't get it.

use std::{
    collections::VecDeque,
    fmt::Write as _,
    net::SocketAddr,
    path::Path,
    sync::{Arc, Mutex},
};

use backcord_discord::api::Api;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{Notify, mpsc::UnboundedSender, oneshot},
};

use crate::headless_mode::{Deleting, Deletion, Status};

/// The file the key is kept in, in the data folder.
pub const KEY_FILE: &str = "mr4-panel.key";
/// The most a request may be.
const LARGEST: usize = 64 * 1024;
/// How long a request may take to come, and its answer to go.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(30);
/// The most connections still sending their request at once.
const READING: usize = 64;

/// The page's own script: it loads the page again every 20 seconds while
/// nothing is typed. A file, so that [`POLICY`] lets no script written into
/// the page run.
const SCRIPT: &str = "setInterval(()=>{if(![...document.querySelectorAll('[name=channel],textarea')].some(e=>e.value))location.replace('./')},20000)";
/// What the browser may do on the panel: only its own script and forms, in no
/// other page's frame, and nothing from anywhere else.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

/// What the panel shows and acts on.
pub struct Panel {
    pub status: Arc<Mutex<Status>>,
    pub key: String,
    pub stop: Arc<Notify>,
    /// Where the Stop of a deletion goes: the session's loop.
    stop_run: UnboundedSender<Deleting>,
    /// This run's words: the path the panel is on, its cookie and what its
    /// forms carry.
    place: String,
    cookie: String,
    form: String,
}

impl Panel {
    pub fn new(
        status: Arc<Mutex<Status>>,
        key: String,
        stop: Arc<Notify>,
        stop_run: UnboundedSender<Deleting>,
    ) -> Self {
        Self {
            status,
            key,
            stop,
            stop_run,
            place: random(),
            cookie: random(),
            form: random(),
        }
    }
}

/// Twenty-four random bytes, in hex.
fn random() -> String {
    let mut bytes = [0u8; 24];
    rand::fill(&mut bytes);
    bytes.iter().fold(String::new(), |mut word, byte| {
        let _ = write!(word, "{byte:02x}");
        word
    })
}

/// The panel's key: the one kept, or a new one.
pub fn key(root: &Path) -> std::io::Result<String> {
    let path = root.join(KEY_FILE);
    if let Ok(kept) = std::fs::read_to_string(&path) {
        let kept = kept.trim();
        if kept.len() >= 32 {
            // One kept before was readable by everyone on this computer.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            }
            return Ok(kept.to_owned());
        }
    }
    let key = random();
    std::fs::create_dir_all(root)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(&path)?, key.as_bytes())?;
    Ok(key)
}

/// A request, read.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub cookie_key: Option<String>,
    pub form: Vec<(String, String)>,
}

impl Request {
    fn query(&self, name: &str) -> Option<&str> {
        find(&self.query, name)
    }

    fn form(&self, name: &str) -> Option<&str> {
        find(&self.form, name)
    }
}

fn find<'a>(pairs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// `a=1&b=x+y` as pairs, decoded.
pub fn decode_form(text: &str) -> Vec<(String, String)> {
    text.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (unescape(key), unescape(value))
        })
        .collect()
}

fn unescape(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'+' => out.push(b' '),
            b'%' if at + 2 < bytes.len() => {
                match std::str::from_utf8(&bytes[at + 1..at + 3])
                    .ok()
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                {
                    Some(byte) => {
                        out.push(byte);
                        at += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            byte => out.push(byte),
        }
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Text as HTML shows it.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// Reads a request from what came: its head, and a form body after it.
pub fn parse(bytes: &[u8]) -> Option<Request> {
    let text = std::str::from_utf8(bytes).ok()?;
    let (head, body) = text.split_once("\r\n\r\n")?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_owned();
    let target = first.next()?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut request = Request {
        method,
        path: path.to_owned(),
        query: decode_form(query),
        ..Request::default()
    };
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("cookie") {
            request.cookie_key = value
                .split(';')
                .filter_map(|cookie| cookie.trim().strip_prefix("bkpanel="))
                .next()
                .map(str::to_owned);
        }
    }
    if request.method == "POST" {
        request.form = decode_form(body);
    }
    Some(request)
}

/// How many bytes the body needs, from the head's Content-Length.
fn wanted_length(head: &str) -> usize {
    head.split("\r\n")
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse().ok())
        .unwrap_or(0)
}

/// Whether `given` is the key, compared in the same time whatever it is.
fn same(given: &str, key: &str) -> bool {
    given.len() == key.len()
        && given
            .bytes()
            .zip(key.bytes())
            .fold(0u8, |differ, (a, b)| differ | (a ^ b))
            == 0
}

/// An answer: its status line, type, extra headers and body.
#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: &'static str,
    pub kind: &'static str,
    pub headers: Vec<String>,
    pub body: String,
}

impl Answer {
    fn html(body: String) -> Self {
        Self {
            status: "200 OK",
            kind: "text/html; charset=utf-8",
            headers: Vec::new(),
            body,
        }
    }

    fn redirect(to: &str) -> Self {
        Self {
            status: "303 See Other",
            kind: "text/plain",
            headers: vec![format!("Location: {to}")],
            body: String::new(),
        }
    }

    fn refused() -> Self {
        Self {
            status: "403 Forbidden",
            kind: "text/plain; charset=utf-8",
            headers: Vec::new(),
            body:
                "BACKCORD's panel needs its key: open it with ?key= and the key in mr4-panel.key."
                    .into(),
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let mut head = format!(
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nContent-Security-Policy: {POLICY}\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n",
            self.status,
            self.kind,
            self.body.len()
        );
        for header in &self.headers {
            head.push_str(header);
            head.push_str("\r\n");
        }
        head.push_str("\r\n");
        let mut bytes = head.into_bytes();
        bytes.extend_from_slice(self.body.as_bytes());
        bytes
    }
}

/// What the panel does with a request, but sending, which [`answer`]
/// does: `Err` holds the channel and text to send.
pub fn route(panel: &Panel, request: &Request) -> Result<Answer, (String, String)> {
    // The key in the address signs in: a cookie of this run stands for it,
    // and the address loses it.
    if let Some(given) = request.query("key") {
        if !same(given, &panel.key) {
            return Ok(Answer::refused());
        }
        let mut answer = Answer::redirect(&format!("/{}/", panel.place));
        answer.headers.push(format!(
            "Set-Cookie: bkpanel={}; HttpOnly; SameSite=Strict; Path=/{}/",
            panel.cookie, panel.place
        ));
        return Ok(answer);
    }
    let Some(path) = request
        .path
        .strip_prefix('/')
        .and_then(|path| path.strip_prefix(panel.place.as_str()))
        .filter(|path| path.starts_with('/'))
    else {
        return Ok(Answer::refused());
    };
    if !request
        .cookie_key
        .as_deref()
        .is_some_and(|given| same(given, &panel.cookie))
    {
        return Ok(Answer::refused());
    }
    if request.method == "POST"
        && !request
            .form("key")
            .is_some_and(|given| same(given, &panel.form))
    {
        return Ok(Answer::refused());
    }
    let status = panel
        .status
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    Ok(match (request.method.as_str(), path) {
        ("GET", "/") => Answer::html(page(
            &status,
            &panel.form,
            request.query("said").unwrap_or(""),
        )),
        ("GET", "/panel.js") => Answer {
            status: "200 OK",
            kind: "text/javascript; charset=utf-8",
            headers: Vec::new(),
            body: SCRIPT.to_owned(),
        },
        ("GET", "/status.json") => Answer {
            status: "200 OK",
            kind: "application/json",
            headers: Vec::new(),
            body: serde_json::to_string(&status).unwrap_or_default(),
        },
        ("POST", "/send") => {
            let channel = request
                .form("channel")
                .unwrap_or_default()
                .trim()
                .to_owned();
            let text = request.form("text").unwrap_or_default().to_owned();
            return Err((channel, text));
        }
        ("POST", "/rescan") => {
            crate::plugins::rescan();
            Answer::redirect("./?said=Plug-ins%20reloaded")
        }
        ("POST", "/stop-dms") => stop_run(panel, Deleting::Dms),
        ("POST", "/stop-servers") => stop_run(panel, Deleting::InServers),
        ("POST", "/stop") => {
            panel.stop.notify_one();
            Answer::html("<p>BACKCORD is stopping.</p>".into())
        }
        _ => Answer {
            status: "404 Not Found",
            kind: "text/plain",
            headers: Vec::new(),
            body: "Not here.".into(),
        },
    })
}

fn stop_run(panel: &Panel, run: Deleting) -> Answer {
    // The loop is gone only while BACKCORD stops, and the run with it.
    let _ = panel.stop_run.send(run);
    Answer::redirect("./?said=The%20deletion%20is%20stopping")
}

/// A deletion as the page shows it, with its Stop while there's something
/// to stop. `of` is what it goes through: servers or chats.
fn deletion(html: &mut String, key: &str, title: &str, of: &str, action: &str, run: &Deletion) {
    let how = if let Some(why) = &run.error {
        format!("Paused: {why}")
    } else if run.ended {
        "Ended".to_owned()
    } else if run.stopping {
        "Stopping…".to_owned()
    } else {
        "Going on".to_owned()
    };
    let _ = write!(
        html,
        "<h2>{title}</h2><p>{}. {} of {} {of} done, {} messages deleted.</p>",
        escape(&how),
        run.done,
        run.total,
        run.deleted
    );
    if run.stops() {
        let _ = write!(
            html,
            "<form method=post action={action}><input type=hidden name=key value='{key}'>\
             <button>Stop deleting</button></form>"
        );
    }
}

/// The panel's page, its forms carrying `key`.
pub fn page(status: &Status, key: &str, said: &str) -> String {
    let mut html = String::from(
        "<!doctype html><html><head><meta charset=utf-8><meta name=viewport content='width=device-width'>\
         <title>BACKCORD headless</title><script src=panel.js></script><style>\
         body{font:14px system-ui,sans-serif;background:#1e1f22;color:#dbdee1;margin:24px;max-width:900px}\
         h1{font-size:20px}h2{font-size:15px;margin-top:22px;color:#b5bac1}td{padding:2px 12px 2px 0}\
         input,textarea,button{font:inherit;background:#2b2d31;color:#dbdee1;border:1px solid #3f4147;border-radius:4px;padding:6px}\
         textarea{width:100%;height:60px}pre{background:#111214;padding:8px;overflow:auto;max-height:300px}\
         .on{color:#23a55a}.off{color:#f23f43}</style></head><body><h1>BACKCORD headless</h1>",
    );
    if !said.is_empty() {
        let _ = write!(html, "<p><b>{}</b></p>", escape(said));
    }
    let online = if status.online {
        "<span class=on>connected</span>"
    } else {
        "<span class=off>not connected</span>"
    };
    let _ = write!(
        html,
        "<table><tr><td>Session</td><td>{online}</td></tr><tr><td>Account</td><td>{}</td></tr>\
         <tr><td>Conversations</td><td>{}</td></tr><tr><td>Events taken in</td><td>{}</td></tr>\
         <tr><td>Running since</td><td>{}</td></tr><tr><td>Notice</td><td>{}</td></tr>\
         <tr><td>IRC Bridge</td><td>{}</td></tr><tr><td>Folder Mirror</td><td>{}</td></tr></table>",
        escape(&status.account),
        status.rooms,
        status.events,
        escape(&status.started),
        escape(&status.notice),
        escape(&or_off(&status.irc)),
        escape(&or_off(&status.mirror)),
    );
    let key = escape(key);
    if let Some(run) = &status.delete_in_servers {
        let title = "Deleting your messages in servers";
        deletion(&mut html, &key, title, "servers", "stop-servers", run);
    }
    if let Some(run) = &status.delete_dms {
        let title = "Deleting your DMs";
        deletion(&mut html, &key, title, "chats", "stop-dms", run);
    }
    let _ = write!(
        html,
        "<h2>Send a message</h2><form method=post action=send><input type=hidden name=key value='{key}'>\
         <p><input name=channel placeholder='Channel id' size=24 required></p>\
         <p><textarea name=text placeholder='Message' required></textarea></p><button>Send</button></form>"
    );
    html.push_str("<h2>Custom plug-ins</h2><table>");
    for plugin in crate::plugins::list() {
        let state = if plugin.running {
            "<span class=on>running</span>"
        } else if plugin.enabled {
            "<span class=off>on, not running</span>"
        } else {
            "off"
        };
        let name = if plugin.manifest.name.is_empty() {
            &plugin.id
        } else {
            &plugin.manifest.name
        };
        let _ = write!(
            html,
            "<tr><td>{}</td><td>{state}</td><td>{}</td></tr>",
            escape(name),
            escape(plugin.error.as_deref().unwrap_or_default())
        );
    }
    let _ = write!(
        html,
        "</table><form method=post action=rescan><input type=hidden name=key value='{key}'><button>Reload plug-ins</button></form>"
    );
    html.push_str("<h2>Plug-in console</h2><pre>");
    let console = crate::plugins::console();
    for line in console.iter().rev().take(60).rev() {
        html.push_str(&escape(line));
        html.push('\n');
    }
    let _ = write!(
        html,
        "</pre><h2>Stop</h2><form method=post action=stop><input type=hidden name=key value='{key}'><button>Stop BACKCORD</button></form></body></html>"
    );
    html
}

fn or_off(said: &str) -> String {
    if said.is_empty() {
        "off".to_owned()
    } else {
        said.to_owned()
    }
}

/// Serves the panel at `address` until dropped.
pub async fn serve(address: SocketAddr, panel: Arc<Panel>) {
    let listener = match TcpListener::bind(address).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("BACKCORD headless: the panel couldn't listen on {address}: {error}");
            return;
        }
    };
    let api = backcord_discord::token::load()
        .and_then(Api::new)
        .ok()
        .map(Arc::new);
    accept(&listener, &panel, api.as_ref()).await;
}

/// Answers each connection until dropped, with at most [`READING`] still
/// sending their request.
async fn accept(listener: &TcpListener, panel: &Arc<Panel>, api: Option<&Arc<Api>>) {
    let mut reading = Reading::default();
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let cut = reading.admit();
                tokio::spawn(answer(stream, panel.clone(), api.cloned(), cut));
            }
            // A connection reset before it was taken, or no descriptor
            // left: the panel goes on.
            Err(error) => {
                tracing::debug!(%error, "the panel couldn't take a connection");
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
        }
    }
}

/// The connections still sending their request, the oldest first.
#[derive(Default)]
struct Reading(VecDeque<oneshot::Sender<()>>);

impl Reading {
    /// Takes one more; past [`READING`] the oldest is closed, rather than the
    /// new one refused: a program that opens many and says nothing can't keep
    /// the person's own browser out. What this gives ends when it's closed,
    /// and is dropped once the request came.
    fn admit(&mut self) -> oneshot::Receiver<()> {
        self.0.retain(|open| !open.is_closed());
        while self.0.len() >= READING {
            self.0.pop_front();
        }
        let (open, cut) = oneshot::channel();
        self.0.push_back(open);
        cut
    }
}

/// The request a client sends, once all of it came.
async fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 4096];
    // The head, then as much body as it says.
    loop {
        let read = stream.read(&mut buffer).await.ok()?;
        if read == 0 {
            return None;
        }
        bytes.extend_from_slice(&buffer[..read]);
        if bytes.len() > LARGEST {
            return None;
        }
        let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&bytes[..end]).into_owned();
        if bytes.len() >= wanted_length(&head).saturating_add(end + 4) {
            return parse(&bytes);
        }
    }
}

async fn answer(
    mut stream: TcpStream,
    panel: Arc<Panel>,
    api: Option<Arc<Api>>,
    cut: oneshot::Receiver<()>,
) {
    // All of it in time, not each piece: one sent a byte at a time would
    // hold the connection for ever.
    let request = tokio::select! {
        request = tokio::time::timeout(PATIENCE, read_request(&mut stream)) => request,
        _ = cut => return,
    };
    let Ok(Some(request)) = request else {
        return;
    };
    let answer = match route(&panel, &request) {
        Ok(answer) => answer,
        Err((channel, text)) => {
            let refusal = Some(&text)
                .filter(|text| !text.trim().is_empty())
                .and_then(|_| crate::security::clear_refusal(&channel));
            let said = match (&api, refusal) {
                (None, _) => "No Discord account is linked".to_owned(),
                (_, Some(why)) => why.to_owned(),
                (Some(api), None) => {
                    match api
                        .outside_window_send(&channel, &text, Vec::new(), None, false)
                        .await
                    {
                        Ok(_) => "Sent".to_owned(),
                        Err(error) => format!("Not sent: {error:#}"),
                    }
                }
            };
            let said: String = said
                .bytes()
                .map(|byte| {
                    if byte.is_ascii_alphanumeric() {
                        char::from(byte).to_string()
                    } else {
                        format!("%{byte:02X}")
                    }
                })
                .collect();
            Answer::redirect(&format!("./?said={said}"))
        }
    };
    let _ = tokio::time::timeout(PATIENCE, async {
        let _ = stream.write_all(&answer.bytes()).await;
        let _ = stream.shutdown().await;
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> Panel {
        Panel::new(
            Arc::new(Mutex::new(Status::default())),
            "k".repeat(48),
            Arc::new(Notify::new()),
            tokio::sync::mpsc::unbounded_channel().0,
        )
    }

    fn request(text: &str) -> Request {
        parse(text.as_bytes()).expect("a request")
    }

    #[test]
    fn forms_and_addresses_are_decoded() {
        assert_eq!(
            decode_form("channel=12&text=hi+there%21%F0%9F%99%82&x"),
            vec![
                ("channel".into(), "12".into()),
                ("text".into(), "hi there!🙂".into()),
                ("x".into(), String::new())
            ]
        );
        assert_eq!(escape("<a href='x'>&"), "&lt;a href=&#39;x&#39;&gt;&amp;");
        let request = request(
            "POST /send?a=1 HTTP/1.1\r\nCookie: x=1; bkpanel=abc\r\nContent-Length: 5\r\n\r\nk=v&w",
        );
        assert_eq!(request.path, "/send");
        assert_eq!(request.cookie_key.as_deref(), Some("abc"));
        assert_eq!(request.form("k"), Some("v"));
    }

    #[test]
    fn nothing_is_shown_or_done_without_the_key() {
        let panel = panel();
        let key = panel.key.clone();
        let refused = route(&panel, &request("GET / HTTP/1.1\r\n\r\n")).expect("an answer");
        assert_eq!(refused.status, "403 Forbidden");
        let wrong = route(&panel, &request("GET /?key=nope HTTP/1.1\r\n\r\n")).expect("an answer");
        assert_eq!(wrong.status, "403 Forbidden");
        let signed = route(
            &panel,
            &request(&format!("GET /?key={key} HTTP/1.1\r\n\r\n")),
        )
        .expect("an answer");
        assert_eq!(signed.status, "303 See Other");
        assert!(
            signed
                .headers
                .iter()
                .any(|header| header.contains("HttpOnly"))
        );
        // Neither the browser nor the page has the key itself.
        assert!(!signed.headers.iter().any(|header| header.contains(&key)));
        let (place, form) = (panel.place.clone(), panel.form.clone());
        let cookie = format!("Cookie: bkpanel={}\r\n", panel.cookie);
        assert!(
            signed
                .headers
                .iter()
                .any(|header| header.ends_with(&format!("Path=/{place}/")))
        );
        let page = route(
            &panel,
            &request(&format!("GET /{place}/ HTTP/1.1\r\n{cookie}\r\n")),
        )
        .expect("an answer");
        assert_eq!(page.status, "200 OK");
        assert!(page.body.contains("BACKCORD headless"));
        assert!(!page.body.contains(&key));
        // The cookie elsewhere, the key as the cookie, and the place alone.
        for asked in [
            format!("GET / HTTP/1.1\r\n{cookie}\r\n"),
            format!("GET /{place}/ HTTP/1.1\r\nCookie: bkpanel={key}\r\n\r\n"),
            format!("GET /{place}/status.json HTTP/1.1\r\n\r\n"),
        ] {
            let refused = route(&panel, &request(&asked)).expect("an answer");
            assert_eq!(refused.status, "403 Forbidden", "{asked}");
        }
        // A form from elsewhere carries the cookie but not the key.
        let forged = route(
            &panel,
            &request(&format!(
                "POST /{place}/send HTTP/1.1\r\n{cookie}\r\nchannel=1&text=x"
            )),
        )
        .expect("an answer");
        assert_eq!(forged.status, "403 Forbidden");
        let send = route(
            &panel,
            &request(&format!(
                "POST /{place}/send HTTP/1.1\r\n{cookie}\r\nkey={form}&channel=1&text=hi"
            )),
        );
        assert_eq!(send.err(), Some(("1".to_owned(), "hi".to_owned())));
    }

    /// Words of a server's, a plug-in's or an account's on the page can't run
    /// as a script there, even if one weren't escaped.
    #[test]
    fn the_page_runs_its_own_script_alone() {
        let panel = panel();
        let (place, cookie) = (&panel.place, &panel.cookie);
        let get = |path: &str| {
            let asked = format!("GET /{place}{path} HTTP/1.1\r\nCookie: bkpanel={cookie}\r\n\r\n");
            route(&panel, &request(&asked)).expect("an answer")
        };
        let page = get("/");
        assert_eq!(page.body.matches("<script").count(), 1);
        assert!(page.body.contains("<script src=panel.js></script>"));
        let sent = String::from_utf8(page.bytes()).expect("text");
        let (head, _) = sent.split_once("\r\n\r\n").expect("a head");
        assert!(head.contains("script-src 'self';"), "{head}");
        assert!(head.contains("X-Content-Type-Options: nosniff"), "{head}");
        let script = get("/panel.js");
        assert_eq!(script.body, SCRIPT);
        assert!(script.kind.starts_with("text/javascript"));
        // As the rest of the panel, only for who signed in.
        let asked = format!("GET /{place}/panel.js HTTP/1.1\r\n\r\n");
        let refused = route(&panel, &request(&asked)).expect("an answer");
        assert_eq!(refused.status, "403 Forbidden");
    }

    /// It went in the clear, where the window sends encrypted.
    #[tokio::test]
    async fn a_message_to_an_encrypted_chat_is_refused_and_says_so() {
        let panel = panel();
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bound");
        let address = listener.local_addr().expect("an address");
        let mut browser = TcpStream::connect(address).await.expect("connected");
        let (stream, _) = listener.accept().await.expect("accepted");
        // Not a number, so nothing would go to Discord whatever happens.
        let form = format!("key={}&channel=panel-secret&text=hi", panel.form);
        let request = format!(
            "POST /{}/send HTTP/1.1\r\nCookie: bkpanel={}\r\nContent-Length: {}\r\n\r\n{form}",
            panel.place,
            panel.cookie,
            form.len()
        );
        browser.write_all(request.as_bytes()).await.expect("sent");
        let api = Arc::new(Api::new("a-token".to_owned()).expect("an API"));
        let room = "discord:1:panel-secret";
        crate::security::test_encrypted_messages(true);
        crate::security::told_secret_chat(room, Some("a shared secret".into()), true);
        let (_open, cut) = oneshot::channel();
        answer(stream, Arc::new(panel), Some(api), cut).await;
        crate::security::told_secret_chat(room, None, false);
        crate::security::test_encrypted_messages(false);
        let mut said = String::new();
        browser.read_to_string(&mut said).await.expect("read");
        assert!(said.contains("go%20encrypted"), "{said}");
    }

    /// Another program that opens connections and says nothing.
    #[tokio::test]
    async fn silent_connections_dont_keep_the_browser_out() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bound");
        let address = listener.local_addr().expect("an address");
        let panel = Arc::new(panel());
        let serving = tokio::spawn(async move { accept(&listener, &panel, None).await });
        let mut silent = Vec::new();
        for _ in 0..READING {
            silent.push(TcpStream::connect(address).await.expect("connected"));
        }
        let mut browser = TcpStream::connect(address).await.expect("connected");
        let asked = b"GET / HTTP/1.1\r\n\r\n";
        browser.write_all(asked).await.expect("sent");
        let mut said = String::new();
        let patience = std::time::Duration::from_secs(10);
        let read = tokio::time::timeout(patience, browser.read_to_string(&mut said));
        read.await.expect("in time").expect("read");
        assert!(said.contains("403 Forbidden"), "{said}");
        // The oldest was closed for it, long before its time ran out.
        let mut byte = [0];
        let closed = tokio::time::timeout(patience, silent[0].read(&mut byte)).await;
        assert!(matches!(closed, Ok(Ok(0) | Err(_))), "{closed:?}");
        serving.abort();
    }

    #[tokio::test]
    async fn only_those_still_sending_count() {
        let mut reading = Reading::default();
        let mut first = reading.admit();
        // Their requests came.
        for _ in 0..READING * 2 {
            drop(reading.admit());
        }
        assert!(first.try_recv() == Err(oneshot::error::TryRecvError::Empty));
        let _kept: Vec<_> = (0..READING).map(|_| reading.admit()).collect();
        assert!(first.try_recv() == Err(oneshot::error::TryRecvError::Closed));
        assert_eq!(reading.0.len(), READING);
    }

    /// Headless goes on with a deletion the window left, so the panel says
    /// how far it is and stops it, for a form of its own page alone.
    #[test]
    fn a_deletion_shows_how_far_it_is_and_stops_from_the_page() {
        let mut panel = panel();
        let (asks, mut asked) = tokio::sync::mpsc::unbounded_channel();
        panel.stop_run = asks;
        let run = Deletion {
            total: 5,
            done: 2,
            deleted: 40,
            ..Deletion::default()
        };
        panel.status.lock().expect("the status").delete_in_servers = Some(run.clone());
        let (place, form) = (panel.place.clone(), panel.form.clone());
        let cookie = format!("Cookie: bkpanel={}\r\n", panel.cookie);
        let get = format!("GET /{place}/ HTTP/1.1\r\n{cookie}\r\n");
        let shown = route(&panel, &request(&get)).expect("an answer").body;
        assert!(shown.contains("2 of 5 servers done, 40 messages deleted"));
        assert!(shown.contains("action=stop-servers"));
        assert!(!shown.contains("stop-dms"), "no DMs are being deleted");
        let post = format!("POST /{place}/stop-servers HTTP/1.1\r\n{cookie}\r\n");
        let forged = route(&panel, &request(&post)).expect("an answer");
        assert_eq!(forged.status, "403 Forbidden");
        assert!(asked.try_recv().is_err(), "nothing stopped");
        let stopped = route(&panel, &request(&format!("{post}key={form}"))).expect("an answer");
        assert_eq!(stopped.status, "303 See Other");
        assert_eq!(asked.try_recv().ok(), Some(Deleting::InServers));
        // Once asked, or ended, there's nothing to press.
        for over in [
            Deletion {
                stopping: true,
                ..run.clone()
            },
            Deletion { ended: true, ..run },
        ] {
            panel.status.lock().expect("the status").delete_in_servers = Some(over);
            let shown = route(&panel, &request(&get)).expect("an answer").body;
            assert!(!shown.contains("action=stop-servers"));
        }
    }

    #[test]
    fn the_key_is_made_once_and_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        let first = key(folder.path()).expect("a key");
        assert_eq!(first.len(), 48);
        assert_eq!(key(folder.path()).expect("the key"), first);
    }

    #[test]
    fn the_page_escapes_what_it_shows() {
        let status = Status {
            account: "<img>".into(),
            ..Status::default()
        };
        let html = page(&status, "key", "<b>");
        assert!(!html.contains("<img>"));
        assert!(html.contains("&lt;img&gt;"));
    }
}
