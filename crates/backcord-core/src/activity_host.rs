//! Discord's Activities (Putt Party, Watch Together, ...) run in BACKCORD as
//! Discord's desktop client runs them: the shelf lists them, starting one
//! asks Discord to launch it in the voice channel, and its page from
//! `{application}.discordsays.com` opens in a web view of the desktop's.
//!
//! The page holds Discord's Embedded App SDK, which talks to the client
//! that frames it by `postMessage`. Here the page is the web view's own,
//! not framed: [`SCRIPT`], run in it before its own scripts, takes what the
//! SDK posts to its parent (the page itself) to BACKCORD, and posts
//! BACKCORD's answers to the page from its own origin, which the SDK
//! trusts. [`Bridge`] answers: the handshake, the commands an Activity
//! needs (authorizing it for its own sign-in, the channel, who plays) and
//! the events it subscribes to. The account's token never reaches the page:
//! an authorization asks Discord here and hands the page only its code, once
//! the person allowed it in BACKCORD's window ([`Asking`]).

use std::{
    collections::BTreeMap,
    sync::{
        Arc, LazyLock, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use backcord_discord::api::Api;
use serde_json::{Value, json};

use crate::application::ActivityConsent;

/// What runs in an Activity's page before its own scripts: the SDK's posts
/// to its parent go to BACKCORD (wry's `ipc`), and `__backcord.deliver`
/// posts BACKCORD's answers to the page from its own origin.
pub const SCRIPT: &str = r#"(() => {
  if (window.__backcord || window.top !== window) return;
  const own = window.postMessage.bind(window);
  const toHost = (text) => {
    if (window.ipc && window.ipc.postMessage) return window.ipc.postMessage(text);
    if (window.chrome && window.chrome.webview) return window.chrome.webview.postMessage(text);
  };
  Object.defineProperty(window, "__backcord", {
    // To the page, and to the frames in it of its origin: an Activity whose
    // game runs in a frame of its own has its SDK there, posting to this
    // page as its parent and listening for the answers in that frame.
    value: Object.freeze({
      deliver: (message) => {
        const origin = window.location.origin;
        own(message, origin);
        const walk = (parent, depth) => {
          if (depth > 3) return;
          for (let i = 0; i < parent.frames.length; i++) {
            const frame = parent.frames[i];
            try { frame.postMessage(message, origin); } catch (_) {}
            try { walk(frame, depth + 1); } catch (_) {}
          }
        };
        try { walk(window, 0); } catch (_) {}
      },
    }),
  });
  // Answered here, without a trip to BACKCORD: what the SDK asks often
  // (a line for each of the page's console lines) and needs nothing for.
  const local = {
    ENCOURAGE_HW_ACCELERATION: () => ({ enabled: true }),
    GET_PLATFORM_BEHAVIORS: () => ({}),
    SET_ORIENTATION_LOCK_STATE: () => null,
    SET_CONFIG: (args) => args,
    SEND_ANALYTICS_EVENT: () => null,
  };
  // What goes wrong in the page, to BACKCORD's log: errors with their
  // stack, and the page's own requests refused (where, how, a little of
  // why), as a page's sign-in fails there.
  const report = (line) => {
    try { toHost(JSON.stringify([1, { cmd: "CAPTURE_LOG", args: { level: "error", message: String(line).slice(0, 600) }, nonce: null }])); } catch (_) {}
  };
  const describe = (value) => {
    if (value instanceof Error) return value.name + ": " + value.message + " " + (value.stack || "");
    if (typeof value === "string") return value;
    try { return JSON.stringify(value); } catch (_) { return String(value); }
  };
  window.addEventListener("error", (event) => report("error: " + describe(event.error || event.message)));
  window.addEventListener("unhandledrejection", (event) => report("rejection: " + describe(event.reason)));
  const consoleError = console.error.bind(console);
  console.error = (...values) => { report("console: " + values.map(describe).join(" ")); consoleError(...values); };
  // The frames the page made, once it has had time to: where an
  // Activity's game runs.
  setTimeout(() => {
    try {
      const frames = Array.from(document.querySelectorAll("iframe")).map((frame) => String(frame.src).split("?")[0]);
      report("frames: " + frames.length + " " + frames.join(" "));
    } catch (_) {}
  }, 8000);
  const ownFetch = window.fetch.bind(window);
  window.fetch = async (...args) => {
    const where = String(args[0] && args[0].url ? args[0].url : args[0]).split("?")[0];
    let response;
    try { response = await ownFetch(...args); } catch (error) { report("fetch failed " + where + " " + describe(error)); throw error; }
    if (!response.ok) {
      response.clone().text().then((body) => report("fetch " + response.status + " " + where + " " + body.slice(0, 300))).catch(() => {});
    }
    return response;
  };
  const origin = window.location.origin;
  const seen = new Set();
  window.postMessage = function (message, target, transfer) {
    if (Array.isArray(message) && message.length === 2 && typeof message[0] === "number"
        && message[1] !== null && typeof message[1] === "object") {
      const frame = message[1];
      // Each command once: one posted twice would be answered, and done,
      // twice (two sign-ins, the second undoing the first).
      if (message[0] === 1 && frame.nonce != null) {
        if (seen.has(frame.nonce)) return;
        seen.add(frame.nonce);
        if (seen.size > 512) seen.delete(seen.values().next().value);
      }
      // The page's console lines: answered here, its errors also go to
      // BACKCORD's log.
      if (message[0] === 1 && frame.cmd === "CAPTURE_LOG") {
        queueMicrotask(() => own([1, { cmd: frame.cmd, data: null, evt: null, nonce: frame.nonce }], origin));
        if (!frame.args || frame.args.level !== "error") return;
        try { toHost(JSON.stringify([1, { cmd: "CAPTURE_LOG", args: frame.args, nonce: null }])); } catch (_) {}
        return;
      }
      if (message[0] === 1 && Object.prototype.hasOwnProperty.call(local, frame.cmd)) {
        const data = local[frame.cmd](frame.args);
        queueMicrotask(() => own([1, { cmd: frame.cmd, data, evt: null, nonce: frame.nonce }], origin));
        return;
      }
      try { toHost(JSON.stringify(message)); } catch (_) {}
      return;
    }
    return own(message, target, transfer);
  };
})();"#;

/// The scopes an Activity may be authorized for here: its sign-in, and
/// what it reads of the call. Any other it asks for is left out.
const SCOPES: &[&str] = &[
    "identify",
    "guilds",
    "guilds.members.read",
    "rpc.voice.read",
    "rpc.activities.write",
    "applications.commands",
    "applications.entitlements",
];

/// An Activity on the shelf.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub application: String,
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
    /// Whether Discord marks it as only for those of age.
    pub age_gated: bool,
}

/// What an Activity opened in BACKCORD is and where: its application, the
/// voice channel and its server, the instance Discord launched, this
/// account and those in the channel, as the SDK's users (`{id, username,
/// discriminator, global_name, avatar}`), and those of them in it.
#[derive(Clone, Debug, Default)]
pub struct Launch {
    pub application: String,
    pub name: String,
    pub channel: String,
    pub channel_name: String,
    pub guild: Option<String>,
    /// The `composite_instance_id`, `i-{instance}-{location}`.
    pub instance: String,
    /// The `instance_id`.
    pub launch_id: String,
    pub me: Value,
    pub people: Vec<Value>,
    pub players: Vec<String>,
    pub locale: String,
}

/// What a page is answered with: a message to post to it, or None to close.
pub type Deliver = Arc<dyn Fn(Option<String>) + Send + Sync>;

/// The runtime Activities' requests go on, kept for the run: its
/// connection to Discord stays open between them, as a browser's does.
static RUNTIME: LazyLock<Option<tokio::runtime::Runtime>> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("backcord-activities")
        .enable_all()
        .build()
        .ok()
});

/// The API they ask with, made again only when the login changes.
static API: Mutex<Option<(String, Arc<Api>)>> = Mutex::new(None);

pub(crate) fn api() -> Result<Arc<Api>, String> {
    let token = backcord_discord::token::load().map_err(|error| error.to_string())?;
    let mut kept = API.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((known, api)) = kept.as_ref()
        && *known == token
    {
        return Ok(api.clone());
    }
    let api = Arc::new(Api::new(token.clone()).map_err(|error| error.to_string())?);
    *kept = Some((token, api.clone()));
    Ok(api)
}

fn runtime() -> Result<&'static tokio::runtime::Runtime, String> {
    RUNTIME
        .as_ref()
        .ok_or_else(|| "could not start the Activities' runtime".to_owned())
}

/// Runs `work` on the Activities' runtime, from a thread outside any.
fn block_on<T>(work: impl std::future::Future<Output = T>) -> Result<T, String> {
    Ok(runtime()?.block_on(work))
}

/// Runs `work` on the Activities' runtime, from any async code.
pub(crate) async fn on_runtime<T: Send + 'static>(
    work: impl std::future::Future<Output = Result<T, String>> + Send + 'static,
) -> Result<T, String> {
    runtime()?
        .spawn(work)
        .await
        .map_err(|error| error.to_string())?
}

/// The Activities Discord offers in `guild` (or a DM's call), as its shelf
/// lists them, in its order.
pub async fn shelf(guild: Option<String>) -> Result<Vec<Listed>, String> {
    on_runtime(async move {
        let api = api()?;
        let shelf = api
            .activity_shelf(guild.as_deref())
            .await
            .map_err(|error| error.to_string())?;
        Ok(listed(&shelf))
    })
    .await
}

/// The shelf's Activities, each with its application's name and icon,
/// those Discord hasn't launched for everyone left out.
pub fn listed(shelf: &Value) -> Vec<Listed> {
    let applications = shelf["applications"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut activities: Vec<&Value> = shelf["activities"]
        .as_array()
        .map(|list| list.iter().collect())
        .unwrap_or_default();
    activities.sort_by_key(|activity| activity["shelf_rank"].as_i64().unwrap_or(i64::MAX));
    activities
        .into_iter()
        .filter(|activity| {
            activity["client_platform_config"]["web"]["release_phase"]
                .as_str()
                .is_none_or(|phase| {
                    matches!(
                        phase,
                        "global_launch" | "soft_launch" | "soft_launch_multi_geo"
                    )
                })
        })
        .filter_map(|activity| {
            let id = activity["application_id"].as_str()?;
            let application = applications
                .iter()
                .find(|app| app["id"].as_str() == Some(id));
            let name = application
                .and_then(|app| app["name"].as_str())
                .unwrap_or(id)
                .trim()
                .to_owned();
            let icon = application
                .and_then(|app| app["icon"].as_str())
                .map(|icon| {
                    format!("https://cdn.discordapp.com/app-icons/{id}/{icon}.png?size=64")
                });
            Some(Listed {
                application: id.to_owned(),
                name,
                description: application
                    .and_then(|app| app["description"].as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
                icon,
                age_gated: activity["requires_age_gate"].as_bool().unwrap_or_default(),
            })
        })
        .collect()
}

/// Starts `application`'s Activity in the voice `channel`, or joins the one
/// going on there.
pub async fn launch(channel: String, application: String) -> Result<(), String> {
    on_runtime(async move {
        let session = backcord_discord::activity::gateway_session()
            .ok_or_else(|| "Not connected to Discord yet.".to_owned())?;
        let api = api()?;
        api.launch_activity(&channel, &application, &session)
            .await
            .map_err(|error| error.to_string())
    })
    .await
}

/// The location in a `composite_instance_id`: `gc-{guild}-{channel}` or
/// `pc-{channel}` after `i-{instance}-`.
pub fn location_of(instance: &str) -> Option<&str> {
    let rest = instance.strip_prefix("i-")?;
    let (_, location) = rest.split_once('-')?;
    (location.starts_with("gc-") || location.starts_with("pc-")).then_some(location)
}

/// The code in the address an authorization sent back.
fn code_in(address: &str) -> Option<String> {
    let query = address.split_once('?')?.1;
    let query = query.split('#').next().unwrap_or(query);
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix("code="))
        .filter(|code| !code.is_empty())
        .map(str::to_owned)
}

/// The scopes asked for (a list or one string, spaces between), those
/// allowed here, joined with spaces.
fn allowed_scopes(args: &Value) -> String {
    let asked: Vec<String> = match args.get("scope").or_else(|| args.get("scopes")) {
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        Some(Value::String(text)) => text.split_whitespace().map(str::to_owned).collect(),
        _ => Vec::new(),
    };
    let mut kept: Vec<&str> = Vec::new();
    for scope in &asked {
        if let Some(allowed) = SCOPES.iter().find(|allowed| **allowed == scope.as_str())
            && !kept.contains(allowed)
        {
            kept.push(allowed);
        }
    }
    if kept.is_empty() {
        kept.push("identify");
    }
    kept.join(" ")
}

/// The most of a page's sign-ins under way at once. An SDK asks for one; each
/// is a thread and a few requests to Discord with this account.
const MOST_SIGN_INS: usize = 4;
/// The longest a text of its activity shows, as Discord takes it.
const LONGEST_SHOWN: usize = 128;

/// `playing` with what the page `given` says of it. Only what Discord takes
/// goes on: it ends the connection of an account that sends it anything
/// else, or too much.
fn shown_activity(mut playing: Value, given: &Value) -> Value {
    let short = |text: &Value| -> Option<String> {
        let text: String = text.as_str()?.chars().take(LONGEST_SHOWN).collect();
        (!text.is_empty()).then_some(text)
    };
    for key in ["details", "state"] {
        if let Some(text) = short(&given[key]) {
            playing[key] = json!(text);
        }
    }
    let mut times = serde_json::Map::new();
    for key in ["start", "end"] {
        if let Some(time) = given["timestamps"][key].as_u64() {
            // In seconds, or in milliseconds already, as the Gateway has it.
            let time = if time < 1_000_000_000_000 {
                time * 1000
            } else {
                time
            };
            times.insert(key.to_owned(), json!(time));
        }
    }
    if !times.is_empty() {
        playing["timestamps"] = Value::Object(times);
    }
    let mut party = serde_json::Map::new();
    if let Some(id) = short(&given["party"]["id"]) {
        party.insert("id".to_owned(), json!(id));
    }
    let size = &given["party"]["size"];
    if let (Some(now), Some(most)) = (size[0].as_u64(), size[1].as_u64())
        && (1..=i32::MAX as u64).contains(&most)
        && now <= most
    {
        party.insert("size".to_owned(), json!([now, most]));
    }
    if !party.is_empty() {
        playing["party"] = Value::Object(party);
    }
    if let Some(kind) = given["type"]
        .as_u64()
        .filter(|kind| matches!(kind, 0 | 2 | 3 | 5))
    {
        playing["type"] = json!(kind);
    }
    playing
}

/// What a page hears when the person doesn't let it be authorized: OAuth2's
/// `access_denied`, under the RPC error 5000 (OAuth2 error).
const DENIED: &str =
    "OAuth2 Error: access_denied: The resource owner or authorization server denied the request";
/// How long a question waits for its answer, and how often meanwhile it's
/// seen whether the Activity's window closed.
const ANSWER_WAIT: Duration = Duration::from_secs(5 * 60);
const ANSWER_LOOK: Duration = Duration::from_millis(250);

/// What the window hears of an Activity that asks to be authorized.
#[derive(Clone, Debug)]
pub enum Asking {
    /// To put to the person, then [`answer`]. Nothing is authorized, and
    /// nothing installed, before their Allow.
    Question(ActivityConsent),
    /// Its answer isn't waited for any longer.
    Withdrawn(u64),
}

/// Where an Activity's questions go.
pub type Ask = Box<dyn Fn(Asking) + Send + Sync>;

/// The id of the next question.
static NEXT: AtomicU64 = AtomicU64::new(1);

/// The questions waiting for their answers, by id.
type Waiting = BTreeMap<u64, mpsc::Sender<Option<bool>>>;

fn waiting() -> MutexGuard<'static, Waiting> {
    static WAITING: Mutex<Waiting> = Mutex::new(BTreeMap::new());
    WAITING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Answers the question of this id: what the person said, or none when they
/// couldn't be asked, which refuses it this once.
pub fn answer(id: u64, said: Option<bool>) {
    let asked = waiting().remove(&id);
    if let Some(asked) = asked {
        let _ = asked.send(said);
    }
}

/// The page's side of an Activity open in BACKCORD.
pub struct Bridge {
    /// Its number among those opened ([`OPENED`]).
    number: u64,
    launch: Launch,
    frame: String,
    /// Its sign-ins under way ([`MOST_SIGN_INS`]).
    signing_in: AtomicUsize,
    ask: Ask,
    /// Held while a question waits: one at a time.
    asking: Mutex<()>,
    /// The person said no, which lasts until its window closes.
    refused: AtomicBool,
    closed: AtomicBool,
    /// When it opened, in Unix milliseconds: since when it's played.
    started: u64,
}

impl Bridge {
    pub fn new(launch: Launch, ask: Ask) -> Arc<Self> {
        let started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as u64);
        let number = opened().open(&launch.instance);
        let bridge = Arc::new(Self {
            number,
            launch,
            frame: uuid::Uuid::new_v4().to_string(),
            signing_in: AtomicUsize::new(0),
            ask,
            asking: Mutex::new(()),
            refused: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            started,
        });
        // Played from the moment it opens, as in Discord's client.
        backcord_discord::own_activity::set_embedded(Some(bridge.playing()));
        bridge
    }

    /// Its window closed: a question it asked is taken back.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
    }

    /// The account it opened with.
    fn account(&self) -> &str {
        self.launch.me["id"].as_str().unwrap_or_default()
    }

    /// Whether the person lets it be authorized for `scopes`, waiting for
    /// their answer. The window answers by itself what was allowed before.
    fn consented(&self, scopes: &str) -> bool {
        let _one = self
            .asking
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.refused.load(Ordering::Relaxed) || self.closed.load(Ordering::Relaxed) {
            return false;
        }
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let (answer, answered) = mpsc::channel();
        waiting().insert(id, answer);
        (self.ask)(Asking::Question(ActivityConsent {
            id,
            account: self.account().to_owned(),
            application: self.launch.application.clone(),
            name: self.launch.name.clone(),
            scopes: scopes.split(' ').map(str::to_owned).collect(),
        }));
        let until = Instant::now() + ANSWER_WAIT;
        let said = loop {
            match answered.recv_timeout(ANSWER_LOOK) {
                Ok(said) => break said,
                Err(mpsc::RecvTimeoutError::Timeout)
                    if !self.closed.load(Ordering::Relaxed) && Instant::now() < until => {}
                Err(_) => {
                    waiting().remove(&id);
                    (self.ask)(Asking::Withdrawn(id));
                    break None;
                }
            }
        };
        if said == Some(false) {
            self.refused.store(true, Ordering::Relaxed);
        }
        said == Some(true) && !self.closed.load(Ordering::Relaxed)
    }

    /// Its page's address, as Discord's client frames it.
    pub fn url(&self) -> String {
        let launch = &self.launch;
        let mut url = format!(
            "https://{}.discordsays.com/?instance_id={}&channel_id={}&frame_id={}&platform=desktop",
            launch.application, launch.instance, launch.channel, self.frame
        );
        if let Some(location) = location_of(&launch.instance) {
            url.push_str("&location_id=");
            url.push_str(location);
        }
        if !launch.launch_id.is_empty() {
            url.push_str("&launch_id=");
            url.push_str(&launch.launch_id);
        }
        if let Some(guild) = &launch.guild {
            url.push_str("&guild_id=");
            url.push_str(guild);
        }
        url
    }

    /// What the account shows it plays while the Activity is open.
    fn playing(&self) -> Value {
        json!({
            "type": 0,
            "name": self.launch.name,
            "application_id": self.launch.application,
            "timestamps": {"start": self.started},
        })
    }

    /// The page's own origin: where it may go in the web view.
    pub fn origin(&self) -> String {
        format!("https://{}.discordsays.com", self.launch.application)
    }

    pub fn title(&self) -> &str {
        &self.launch.name
    }

    fn players(&self) -> Vec<Value> {
        let mut players: Vec<Value> = self
            .launch
            .people
            .iter()
            .filter(|person| {
                person["id"]
                    .as_str()
                    .is_some_and(|id| self.launch.players.iter().any(|player| player == id))
            })
            .cloned()
            .collect();
        let me = self.launch.me["id"].as_str();
        if !players.iter().any(|person| person["id"].as_str() == me) {
            players.push(self.launch.me.clone());
        }
        players
            .into_iter()
            .map(|mut person| {
                for (key, value) in [
                    ("flags", json!(0)),
                    ("public_flags", json!(0)),
                    ("bot", json!(false)),
                    ("avatar_decoration_data", Value::Null),
                ] {
                    if person.get(key).is_none() {
                        person[key] = value;
                    }
                }
                person
            })
            .collect()
    }

    /// What the page posted, `[opcode, payload]`, answered through
    /// `deliver`; `open` opens a link it asks for in the browser.
    pub fn hear(self: &Arc<Self>, message: &str, deliver: &Deliver, open: fn(&str)) {
        let Ok(Value::Array(parts)) = serde_json::from_str::<Value>(message) else {
            return;
        };
        let (Some(opcode), Some(payload)) = (parts.first().and_then(Value::as_u64), parts.get(1))
        else {
            return;
        };
        let send = |value: Value| deliver(Some(value.to_string()));
        match opcode {
            // The handshake: READY, or closing it on another's.
            0 => {
                if payload["client_id"].as_str() != Some(self.launch.application.as_str()) {
                    send(json!([2, {"code": 4000, "message": "Invalid client ID"}]));
                    return;
                }
                send(json!([1, {
                    "cmd": "DISPATCH",
                    "evt": "READY",
                    "nonce": null,
                    "data": {
                        "v": 1,
                        "config": {
                            "cdn_host": "cdn.discordapp.com",
                            "api_endpoint": "//discord.com/api",
                            "environment": "production",
                        },
                        "user": self.launch.me,
                    },
                }]));
            }
            1 => self.command(payload, deliver, open),
            // The page asks to close.
            2 => {
                tracing::info!(
                    application = %self.launch.application,
                    code = %printable(&payload["code"].to_string(), 40),
                    message = %printable(&payload["message"].to_string(), 400),
                    "an Activity asked to close"
                );
                deliver(None);
            }
            _ => {}
        }
    }

    fn command(self: &Arc<Self>, payload: &Value, deliver: &Deliver, open: fn(&str)) {
        // As much of it as any command has: the page can send anything, and
        // it goes in the log.
        let cmd: String = payload["cmd"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(64)
            .collect();
        let nonce = payload["nonce"].clone();
        let args = payload["args"].clone();
        let ok = {
            let (cmd, nonce) = (cmd.clone(), nonce.clone());
            move |data: Value| {
                json!([1, {"cmd": cmd, "data": data, "evt": null, "nonce": nonce}]).to_string()
            }
        };
        let fail = {
            let (cmd, nonce) = (cmd.clone(), nonce);
            move |code: u32, message: &str| {
                json!([1, {
                    "cmd": cmd,
                    "evt": "ERROR",
                    "nonce": nonce,
                    "data": {"code": code, "message": message},
                }])
                .to_string()
            }
        };
        let dispatch = |evt: &str, data: Value| {
            json!([1, {"cmd": "DISPATCH", "evt": evt, "nonce": null, "data": data}]).to_string()
        };
        let launch = &self.launch;
        // The page's console errors, which SCRIPT already answered.
        if cmd == "CAPTURE_LOG" && payload["nonce"].is_null() {
            let line = printable(args["message"].as_str().unwrap_or_default(), 400);
            // An Activity can write there without end.
            tracing::debug!(application = %launch.application, %line, "an Activity's console");
            return;
        }
        tracing::info!(application = %launch.application, command = ?cmd, "an Activity asked");
        let answer = match cmd.as_str() {
            "AUTHORIZE" => {
                let refuse = fail.clone();
                let begun = self.sign_in(deliver, move |bridge| match bridge.authorize(&args) {
                    Ok(code) => {
                        tracing::info!("an Activity was authorized");
                        ok(json!({"code": code}))
                    }
                    Err(error) => {
                        tracing::warn!(%error, "an Activity could not be authorized");
                        fail(5000, &error)
                    }
                });
                if begun {
                    return;
                }
                refuse(5000, "Too many sign-ins at once")
            }
            "AUTHENTICATE" => {
                let refuse = fail.clone();
                let begun = self.sign_in(deliver, move |_| {
                    let token = args["access_token"].as_str().unwrap_or_default().to_owned();
                    let check = || {
                        api().and_then(|api| {
                            block_on(api.activity_token_owner(&token))?
                                .map_err(|error| error.to_string())
                        })
                    };
                    // A token just made may not be known everywhere yet: once
                    // more, a moment after.
                    let answer = check().or_else(|_| {
                        std::thread::sleep(std::time::Duration::from_millis(600));
                        check()
                    });
                    let answer = answer.map(|mut owner| {
                        owner["access_token"] = json!(token);
                        owner
                    });
                    match answer {
                        Ok(owner) => {
                            tracing::info!("an Activity's sign-in was checked");
                            ok(owner)
                        }
                        Err(error) => {
                            tracing::warn!(%error, "an Activity's sign-in didn't check out");
                            fail(4009, &error)
                        }
                    }
                });
                if begun {
                    return;
                }
                refuse(4009, "Too many sign-ins at once")
            }
            "GET_CHANNEL" => {
                if args["channel_id"].as_str() == Some(launch.channel.as_str()) {
                    let states: Vec<Value> = launch
                        .people
                        .iter()
                        .map(|person| {
                            json!({
                                "mute": false,
                                "nick": person["global_name"].as_str().or(person["username"].as_str()),
                                "user": person,
                                "voice_state": {
                                    "mute": false, "deaf": false, "self_mute": false,
                                    "self_deaf": false, "suppress": false,
                                },
                                "volume": 100,
                            })
                        })
                        .collect();
                    ok(json!({
                        "id": launch.channel,
                        "type": if launch.guild.is_some() { 2 } else { 1 },
                        "guild_id": launch.guild,
                        "name": launch.channel_name,
                        "topic": "",
                        "bitrate": 64000,
                        "user_limit": 0,
                        "position": 0,
                        "voice_states": states,
                        "messages": [],
                    }))
                } else {
                    fail(4005, "Invalid channel")
                }
            }
            "GET_ACTIVITY_INSTANCE_CONNECTED_PARTICIPANTS" => {
                ok(json!({"participants": self.players()}))
            }
            "SUBSCRIBE" => {
                let evt = payload["evt"].as_str().unwrap_or_default().to_owned();
                deliver(Some(ok(json!({"evt": evt}))));
                // What it subscribed to as it is now, as Discord sends it.
                let now = match evt.as_str() {
                    "ACTIVITY_INSTANCE_PARTICIPANTS_UPDATE" => {
                        Some(json!({"participants": self.players()}))
                    }
                    "ACTIVITY_LAYOUT_MODE_UPDATE" => Some(json!({"layout_mode": 0})),
                    "CURRENT_USER_UPDATE" => Some(launch.me.clone()),
                    _ => None,
                };
                if let Some(now) = now {
                    deliver(Some(dispatch(&evt, now)));
                }
                return;
            }
            "UNSUBSCRIBE" => {
                let evt = payload["evt"].as_str().unwrap_or_default();
                ok(json!({"evt": evt}))
            }
            "SET_ACTIVITY" => {
                // As Discord's client takes it: a game played (type 0 unless
                // it says), under the Activity's name, shown on the profile
                // as Rich Presence is; its pictures' keys mean nothing here.
                let given = &args["activity"];
                if given.is_null() {
                    backcord_discord::own_activity::set_embedded(Some(self.playing()));
                    ok(Value::Null)
                } else {
                    let activity = shown_activity(self.playing(), given);
                    backcord_discord::own_activity::set_embedded(Some(activity.clone()));
                    ok(activity)
                }
            }
            "ENCOURAGE_HW_ACCELERATION" => ok(json!({"enabled": true})),
            "CAPTURE_LOG" | "SET_ORIENTATION_LOCK_STATE" => ok(Value::Null),
            "SET_CONFIG" => ok(args),
            "GET_PLATFORM_BEHAVIORS" => ok(json!({})),
            "OPEN_EXTERNAL_LINK" => {
                let url = args["url"].as_str().unwrap_or_default();
                if url.starts_with("https://") || url.starts_with("http://") {
                    open(url);
                    ok(json!({"opened": true}))
                } else {
                    ok(json!({"opened": false}))
                }
            }
            "USER_SETTINGS_GET_LOCALE" => ok(json!({"locale": launch.locale})),
            "GET_CHANNEL_PERMISSIONS" => {
                // View, connect, speak, video and use Activities.
                let permissions: u64 = (1 << 10) | (1 << 20) | (1 << 21) | (1 << 9) | (1 << 39);
                ok(json!({"permissions": permissions.to_string()}))
            }
            "GET_CURRENT_USER" => ok(launch.me.clone()),
            "GET_USER" => {
                let id = args["id"].as_str();
                match launch
                    .people
                    .iter()
                    .chain(std::iter::once(&launch.me))
                    .find(|person| person["id"].as_str() == id)
                {
                    Some(person) => ok(person.clone()),
                    None => fail(4010, "Invalid user"),
                }
            }
            // What it sells and what this account owns of it: nothing bought
            // here; an Activity takes empty lists and plays on.
            "GET_SKUS_EMBEDDED" | "GET_SKUS" => ok(json!({"skus": []})),
            "GET_ENTITLEMENTS_EMBEDDED" | "GET_ENTITLEMENTS" => ok(json!({"entitlements": []})),
            "GET_RELATIONSHIPS" => ok(json!({"relationships": []})),
            "GET_QUEST_ENROLLMENT_STATUS" => ok(json!({"enrolled": false})),
            "OPEN_INVITE_DIALOG" | "OPEN_SHARE_MOMENT_DIALOG" | "QUEST_START_TIMER" => {
                ok(Value::Null)
            }
            "SHARE_LINK" => {
                ok(json!({"success": false, "didCopyLink": false, "didSendMessage": false}))
            }
            "SET_USER_VOICE_SETTINGS" | "SET_USER_VOICE_SETTINGS_2" => ok(args),
            "START_PURCHASE" | "INITIATE_IMAGE_UPLOAD" => fail(4000, "Not available in BACKCORD"),
            "GET_CONTEXT" => ok(json!({
                "surface": {"type": 1, "channel_id": launch.channel, "guild_id": launch.guild},
                "launch": {},
                "platform": "desktop",
            })),
            other => {
                tracing::info!(application = %launch.application, command = ?other, "an Activity asked for a command BACKCORD doesn't know");
                fail(4002, "Invalid command")
            }
        };
        deliver(Some(answer));
    }

    /// Does `work`, one of the page's sign-ins, on a thread of its own and
    /// delivers its answer; false when as many as may be are under way.
    fn sign_in(
        self: &Arc<Self>,
        deliver: &Deliver,
        work: impl FnOnce(&Self) -> String + Send + 'static,
    ) -> bool {
        let room = self
            .signing_in
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |now| {
                (now < MOST_SIGN_INS).then_some(now + 1)
            });
        if room.is_err() {
            return false;
        }
        let (bridge, deliver) = (self.clone(), deliver.clone());
        let started = std::thread::Builder::new()
            .name("backcord-activity".into())
            .spawn(move || {
                let answer = work(&bridge);
                bridge.signing_in.fetch_sub(1, Ordering::Relaxed);
                deliver(Some(answer));
            });
        if started.is_err() {
            self.signing_in.fetch_sub(1, Ordering::Relaxed);
        }
        started.is_ok()
    }

    /// Authorizes the Activity's application for the scopes allowed of
    /// those it asked: the code Discord gave.
    fn authorize(&self, args: &Value) -> Result<String, String> {
        if args["client_id"]
            .as_str()
            .is_some_and(|id| id != self.launch.application)
        {
            return Err("Invalid client ID".to_owned());
        }
        let scopes = allowed_scopes(args);
        if !self.consented(&scopes) {
            return Err(DENIED.to_owned());
        }
        // Allowed for the account it opened with, not one switched to since.
        if self.account() != backcord_discord::plugin_feed::me() {
            return Err("The account changed".to_owned());
        }
        let challenge = args["code_challenge"].as_str().map(|challenge| {
            (
                challenge,
                args["code_challenge_method"].as_str().unwrap_or("S256"),
            )
        });
        let context = json!({
            "guild_id": self.launch.guild,
            "channel_id": self.launch.channel,
            "channel_type": if self.launch.guild.is_some() { 2 } else { 1 },
        });
        let api = api()?;
        // Installed for the account first, which needs no server; then in
        // the call's server; then without `applications.commands`, which
        // only that installing needs and an Activity plays without.
        let mut tries = vec![(scopes.clone(), json!({"integration_type": 1}))];
        if let Some(guild) = &self.launch.guild {
            tries.push((
                scopes.clone(),
                json!({"integration_type": 0, "guild_id": guild, "permissions": "0"}),
            ));
        }
        let fewer = scopes
            .split(' ')
            .filter(|scope| *scope != "applications.commands")
            .collect::<Vec<_>>()
            .join(" ");
        if fewer != scopes {
            tries.push((fewer, json!({})));
        }
        let mut last = String::from("Discord gave no code.");
        let mut answer = None;
        for (scopes, install) in tries {
            match block_on(api.authorize_activity(
                &self.launch.application,
                &scopes,
                args["state"].as_str(),
                challenge,
                &context,
                &install,
            ))? {
                Ok(given) => {
                    answer = Some(given);
                    break;
                }
                Err(error) => {
                    tracing::debug!(%error, %install, "an Activity's authorizing was refused; trying another way");
                    last = error.to_string();
                }
            }
        }
        let answer = answer.ok_or(last)?;
        answer["location"]
            .as_str()
            .or_else(|| answer["url"].as_str())
            .and_then(code_in)
            .ok_or_else(|| "Discord gave no code.".to_owned())
    }
}

/// The Activities open, by number and instance: as one takes another's
/// place, the one before closes after it opened.
#[derive(Default)]
struct Opened {
    count: u64,
    open: Vec<(u64, String)>,
}

/// How an Activity's window closing leaves the others.
#[derive(Debug, PartialEq, Eq)]
struct Left {
    /// None opened after it: no Activity is played now.
    last: bool,
    /// The same instance shows in another window.
    shown_still: bool,
}

impl Opened {
    fn open(&mut self, instance: &str) -> u64 {
        self.count += 1;
        self.open.push((self.count, instance.to_owned()));
        self.count
    }

    fn close(&mut self, number: u64, instance: &str) -> Left {
        self.open.retain(|(open, _)| *open != number);
        Left {
            last: self.open.iter().all(|(open, _)| *open < number),
            shown_still: self.open.iter().any(|(_, other)| other == instance),
        }
    }
}

static OPENED: Mutex<Opened> = Mutex::new(Opened {
    count: 0,
    open: Vec::new(),
});

fn opened() -> std::sync::MutexGuard<'static, Opened> {
    OPENED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Drop for Bridge {
    /// Its window closed: this account leaves the Activity, unless a newer
    /// window shows it too.
    fn drop(&mut self) {
        let launch = std::mem::take(&mut self.launch);
        let left = opened().close(self.number, &launch.instance);
        if left.last {
            backcord_discord::own_activity::set_embedded(None);
        }
        if left.shown_still {
            return;
        }
        let Some(location) = location_of(&launch.instance).map(str::to_owned) else {
            return;
        };
        backcord_discord::threads::on_its_own("backcord-activity-left", move || {
            let Some(session) = backcord_discord::activity::gateway_session() else {
                return;
            };
            let id = if launch.launch_id.is_empty() {
                launch
                    .instance
                    .strip_prefix("i-")
                    .and_then(|rest| rest.split_once('-'))
                    .map(|(id, _)| id.to_owned())
                    .unwrap_or_default()
            } else {
                launch.launch_id.clone()
            };
            let left = api().and_then(|api| {
                block_on(api.leave_activity(&launch.application, &location, &id, &session))?
                    .map_err(|error| error.to_string())
            });
            if let Err(error) = left {
                tracing::warn!(%error, "could not leave an Activity");
            }
        });
    }
}

/// What a page wrote, for the log: at most `most` characters, with a space
/// for each that breaks a line, drives a terminal or shows nothing.
fn printable(text: &str, most: usize) -> String {
    text.chars()
        .take(most)
        .map(|c| {
            if c.is_control() || crate::links::hidden(c) || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_page_logs_is_one_short_line() {
        assert_eq!(
            printable("a\n2026 ERROR fake\u{1b}[31m\u{202e}b\u{2028}c", 400),
            "a 2026 ERROR fake [31m b c"
        );
        assert_eq!(printable(&"è".repeat(500), 400).chars().count(), 400);
    }

    #[test]
    fn reads_the_location_and_the_code() {
        assert_eq!(
            location_of("i-1420621242070732950-gc-11-22"),
            Some("gc-11-22")
        );
        assert_eq!(location_of("i-5-pc-9"), Some("pc-9"));
        assert_eq!(location_of("nonsense"), None);
        assert_eq!(
            code_in("https://discord.com/oauth2/authorized?code=abc123&state=x").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            allowed_scopes(&json!({"scope": ["identify", "email", "guilds"]})),
            "identify guilds"
        );
    }

    #[test]
    fn a_page_shows_only_what_discord_takes_of_its_activity() {
        let playing = json!({"type": 0, "name": "Putt Party", "timestamps": {"start": 5}});
        let shown = shown_activity(
            playing.clone(),
            &json!({
                "type": 4, "name": "Another", "secrets": {"join": "x"},
                "details": "d".repeat(100_000), "state": {"deep": [1]},
                "timestamps": {"start": "soon", "end": 1_700_000_000},
                "party": {"id": "p", "size": [3, 2], "more": "x"},
            }),
        );
        assert_eq!(
            shown,
            json!({
                "type": 0, "name": "Putt Party",
                "details": "d".repeat(LONGEST_SHOWN),
                "timestamps": {"end": 1_700_000_000_000u64},
                "party": {"id": "p"},
            })
        );
        assert_eq!(shown_activity(playing.clone(), &json!([1])), playing);
    }

    #[test]
    fn an_activity_is_authorized_only_once_the_person_allows_it() {
        // Each question is answered as it comes, by `said`, and kept.
        let bridge = |said: Option<bool>| {
            let asked: Arc<Mutex<Vec<ActivityConsent>>> = Arc::default();
            let kept = asked.clone();
            let launch = Launch {
                application: "77".into(),
                name: "Putt Party".into(),
                me: json!({"id": "1"}),
                ..Launch::default()
            };
            let ask: Ask = Box::new(move |asking| {
                if let Asking::Question(consent) = asking {
                    answer(consent.id, said);
                    kept.lock().unwrap().push(consent);
                }
            });
            (Bridge::new(launch, ask), asked)
        };
        let (allowed, asked) = bridge(Some(true));
        assert!(allowed.consented("identify guilds"));
        {
            let asked = asked.lock().unwrap();
            assert_eq!((asked[0].account.as_str(), asked.len()), ("1", 1));
            assert_eq!(asked[0].application, "77");
            assert_eq!(asked[0].name, "Putt Party");
            assert_eq!(asked[0].scopes, ["identify", "guilds"]);
        }
        // A no is OAuth2's, before anything goes to Discord, and stays.
        let (refused, asked) = bridge(Some(false));
        let args = json!({"client_id": "77", "scope": ["identify"]});
        for _ in 0..2 {
            assert_eq!(refused.authorize(&args), Err(DENIED.to_owned()));
        }
        assert_eq!(asked.lock().unwrap().len(), 1);
        // One that couldn't be asked is refused, and may ask again.
        let (busy, asked) = bridge(None);
        assert!(!busy.consented("identify") && !busy.consented("identify"));
        assert_eq!(asked.lock().unwrap().len(), 2);
        // A closed window's asks nothing.
        let (closed, asked) = bridge(Some(true));
        closed.close();
        assert!(!closed.consented("identify"));
        assert!(asked.lock().unwrap().is_empty());
    }

    #[test]
    fn a_question_is_taken_back_as_the_activitys_window_closes() {
        let (told, tells) = mpsc::channel();
        let told = Mutex::new(told);
        let bridge = Bridge::new(
            Launch::default(),
            Box::new(move |asking| {
                let _ = told.lock().unwrap().send(asking);
            }),
        );
        let waits = bridge.clone();
        let waited = std::thread::spawn(move || waits.consented("identify"));
        let Asking::Question(consent) = tells.recv().unwrap() else {
            panic!("asked first");
        };
        bridge.close();
        assert!(!waited.join().unwrap());
        assert!(matches!(tells.recv().unwrap(), Asking::Withdrawn(id) if id == consent.id));
        // An answer that comes after goes nowhere.
        answer(consent.id, Some(true));
    }

    #[test]
    fn a_page_signs_in_only_so_many_times_at_once() {
        let bridge = Bridge::new(Launch::default(), Box::new(|_| {}));
        let (answered, answers) = std::sync::mpsc::channel();
        let deliver: Deliver = Arc::new(move |answer| {
            let _ = answered.send(answer);
        });
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let wait = Arc::new(Mutex::new(wait));
        let begin = || {
            let wait = wait.clone();
            bridge.sign_in(&deliver, move |_| {
                let _ = wait.lock().unwrap().recv();
                "done".to_owned()
            })
        };
        for _ in 0..MOST_SIGN_INS {
            assert!(begin());
        }
        assert!(!begin());
        go.send(()).unwrap();
        assert_eq!(answers.recv().unwrap().as_deref(), Some("done"));
        assert!(begin(), "one ended");
        drop(go);
    }

    #[test]
    fn answers_the_handshake_and_commands() {
        let bridge = Bridge::new(
            Launch {
                application: "77".into(),
                name: "Putt Party".into(),
                channel: "9".into(),
                instance: "i-5-gc-1-9".into(),
                me: json!({"id": "1", "username": "me"}),
                people: vec![
                    json!({"id": "1", "username": "me"}),
                    json!({"id": "2", "username": "you"}),
                ],
                players: vec!["2".into()],
                locale: "it".into(),
                ..Launch::default()
            },
            Box::new(|_| {}),
        );
        assert!(bridge.url().contains("instance_id=i-5-gc-1-9"));
        assert!(bridge.url().contains("location_id=gc-1-9"));
        let heard: Arc<Mutex<Vec<Option<String>>>> = Arc::default();
        let kept = heard.clone();
        let deliver: Deliver = Arc::new(move |message| kept.lock().unwrap().push(message));
        bridge.hear(
            r#"[0,{"v":1,"client_id":"77","frame_id":"x"}]"#,
            &deliver,
            |_| {},
        );
        bridge.hear(
            r#"[1,{"cmd":"GET_ACTIVITY_INSTANCE_CONNECTED_PARTICIPANTS","nonce":"n1","args":{}}]"#,
            &deliver,
            |_| {},
        );
        bridge.hear(
            r#"[1,{"cmd":"NOPE","nonce":"n2","args":{}}]"#,
            &deliver,
            |_| {},
        );
        bridge.hear(r#"[2,{"code":1000}]"#, &deliver, |_| {});
        let heard = heard.lock().unwrap().clone();
        assert!(heard[0].as_deref().unwrap().contains("\"READY\""));
        let players: Value = serde_json::from_str(heard[1].as_deref().unwrap()).unwrap();
        assert_eq!(players[1]["nonce"], "n1");
        assert_eq!(
            players[1]["data"]["participants"].as_array().unwrap().len(),
            2
        );
        assert!(heard[2].as_deref().unwrap().contains("4002"));
        assert_eq!(heard[3], None);
    }

    /// An Activity opened over another lost its presence as the first
    /// window closed, and the same one opened again was left.
    #[test]
    fn an_activity_taking_anothers_place_stays() {
        let mut opened = Opened::default();
        let first = opened.open("i-1-gc-11-22");
        let second = opened.open("i-2-gc-11-22");
        let left = |last, shown_still| Left { last, shown_still };
        assert_eq!(opened.close(first, "i-1-gc-11-22"), left(false, false));
        let again = opened.open("i-2-gc-11-22");
        assert_eq!(opened.close(second, "i-2-gc-11-22"), left(false, true));
        assert_eq!(opened.close(again, "i-2-gc-11-22"), left(true, false));
    }
}
