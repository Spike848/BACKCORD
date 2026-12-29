//! Security's Advanced protection, at the foot of its page in Settings:
//! a client mod's hardening plug-in (credits in THIRD_PARTY.md) as it
//! means something in a native client. BACKCORD has no browser inside,
//! so what DiscordHardened does against browser fingerprinting (the user
//! agent, Chrome and Windows spoofs, WebGL and WebGPU, client hints, WebUSB,
//! HID, serial and Bluetooth, Electron's navigation, webviews and IPC, the
//! content security policy) has nothing to act on here and is left out, as
//! is its proxy: Security's own "Use a proxy" is that.
//!
//! The block goes in order: attachments and embeds, the request firewall and
//! its security log, the request log, the microphone and media, and links.
//! Switches that overlap BACKCORD's own settings are those settings:
//! Suspicious Files, Messages' GIF playing and Silent Typing.
//! The protections themselves are `backcord_core::hardening` (embeds,
//! devices, links), `backcord_discord::firewall` (requests) and
//! `backcord_core::push_to_talk` (its time limit).

use std::{cell::RefCell, collections::HashSet, path::PathBuf, sync::OnceLock, time::Duration};

use backcord_core::{
    application::Action,
    backcord_discord::firewall::{self, Blocked, Kind as Rule, Seen},
    hardening::{self, Device},
    push_to_talk,
    voice::{self, CameraPhase, Command},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Subscription, Task,
    widget::{Space, column, container, row, text, text_editor},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action, choices_within},
    ctx::{Ctx, Cx},
    elide::elide,
    form::{self, switch},
    layout::{Animate, Prefs},
    settings::{Event as SettingsEvent, Pref, Section},
};

/// How long the request log keeps what it saw, as offered; none until
/// cleared. 15 minutes unless chosen.
pub const RETENTIONS: [(&str, Option<u64>); 6] = [
    ("5 min", Some(5 * 60)),
    ("15 min", Some(15 * 60)),
    ("1 h", Some(60 * 60)),
    ("6 h", Some(6 * 60 * 60)),
    ("24 h", Some(24 * 60 * 60)),
    ("Until cleared", None),
];
pub const RETENTION_DEFAULT: usize = 1;
/// The most requests a page of the log shows.
pub const PAGE: usize = 50;
/// The choices' width inside the page.
const CHOICES_WIDTH: f32 = 600.0;
/// The fields' ids.
const SEARCH_FIELD: &str = "hardening-search";
const PTT_FIELD: &str = "hardening-ptt-limit";
const LIMIT_FIELD: &str = "hardening-log-limit";
/// The request log's states and the security log's categories, as their
/// choices name them.
const STATES: [&str; 3] = ["All", "Allowed", "Blocked"];
const CATEGORIES: [&str; 4] = [
    "All",
    "Blocked URLs",
    "Wildcard blocklist",
    "Blocked patterns",
];

/// A list written a line at a time on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    EmbedDomains,
    BlockedUrls,
    AllowedUrls,
    Wildcards,
    BlockedPatterns,
    AllowedPatterns,
}

impl List {
    pub const ALL: [List; 6] = [
        List::EmbedDomains,
        List::BlockedUrls,
        List::AllowedUrls,
        List::Wildcards,
        List::BlockedPatterns,
        List::AllowedPatterns,
    ];

    fn at(self) -> usize {
        self as usize
    }

    /// Its key in `layout.json`.
    fn key(self) -> &'static str {
        match self {
            List::EmbedDomains => "embed_domains",
            List::BlockedUrls => "firewall_blocked_urls",
            List::AllowedUrls => "firewall_allowed_urls",
            List::Wildcards => "firewall_wildcards",
            List::BlockedPatterns => "firewall_blocked_patterns",
            List::AllowedPatterns => "firewall_allowed_patterns",
        }
    }

    fn kept(self, prefs: &mut Prefs) -> &mut Option<String> {
        match self {
            List::EmbedDomains => &mut prefs.embed_domains,
            List::BlockedUrls => &mut prefs.firewall_blocked_urls,
            List::AllowedUrls => &mut prefs.firewall_allowed_urls,
            List::Wildcards => &mut prefs.firewall_wildcards,
            List::BlockedPatterns => &mut prefs.firewall_blocked_patterns,
            List::AllowedPatterns => &mut prefs.firewall_allowed_patterns,
        }
    }

    /// What it holds unless written.
    fn default_lines(self) -> &'static [&'static str] {
        match self {
            List::EmbedDomains => &hardening::EMBED_DOMAINS,
            List::BlockedUrls | List::AllowedUrls => &[],
            List::Wildcards => &firewall::WILDCARDS,
            List::BlockedPatterns => &firewall::BLOCKED_PATTERNS,
            List::AllowedPatterns => &firewall::ALLOWED_PATTERNS,
        }
    }

    /// The most it keeps, in bytes.
    fn most(self) -> usize {
        match self {
            List::EmbedDomains => hardening::EMBED_DOMAINS_MOST,
            _ => firewall::EXACT_BYTES,
        }
    }

    /// Its text as written in `prefs`, if it was.
    fn written(self, prefs: &Prefs) -> Option<&String> {
        match self {
            List::EmbedDomains => prefs.embed_domains.as_ref(),
            List::BlockedUrls => prefs.firewall_blocked_urls.as_ref(),
            List::AllowedUrls => prefs.firewall_allowed_urls.as_ref(),
            List::Wildcards => prefs.firewall_wildcards.as_ref(),
            List::BlockedPatterns => prefs.firewall_blocked_patterns.as_ref(),
            List::AllowedPatterns => prefs.firewall_allowed_patterns.as_ref(),
        }
    }

    /// Its text as `prefs` have it, or its default.
    pub fn text(self, prefs: &Prefs) -> String {
        self.written(prefs)
            .cloned()
            .unwrap_or_else(|| self.default_lines().join("\n"))
    }
}

/// A browser links can open in: its name and its program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Browser {
    pub name: String,
    pub path: PathBuf,
}

/// What a request's entry in the log does to the exact lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exact {
    Block,
    Allow,
    Reset,
}

/// A setting of the page, as it changes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    BlockEmbeds(bool),
    /// Don't autoplay GIFs: Messages' GIF playing, on the pointer or
    /// always.
    NoAutoplayGifs(bool),
    Firewall(bool),
    LogBlocks(bool),
    RequestLog(bool),
    Retention(usize),
    LogLimit(usize),
    Allow(Device, bool),
    MicOutsideCalls(bool),
    PttRelease(bool),
    PttLimit(u32),
    BlockUnsafeLinks(bool),
    /// The browser links open in; none for the system's.
    Browser(Option<Browser>),
    /// A list as written; none for its default.
    List(List, Option<String>),
}

/// Whether the clients started with the firewall's hook, which a change
/// takes up only as BACKCORD starts again.
static STARTED_HOOKED: OnceLock<bool> = OnceLock::new();

/// The firewall's settings as `prefs` have them.
pub fn firewall_settings(prefs: &Prefs) -> firewall::Settings {
    firewall::Settings {
        firewall: prefs.firewall.unwrap_or(false),
        record_blocks: prefs.firewall_log_blocks.unwrap_or(true),
        record_requests: prefs.request_log.unwrap_or(false),
        blocked_urls: prefs.firewall_blocked_urls.clone().unwrap_or_default(),
        allowed_urls: prefs.firewall_allowed_urls.clone().unwrap_or_default(),
        wildcards: prefs.firewall_wildcards.clone(),
        blocked_patterns: prefs.firewall_blocked_patterns.clone(),
        allowed_patterns: prefs.firewall_allowed_patterns.clone(),
        retention: RETENTIONS
            .get(prefs.request_log_retention.unwrap_or(RETENTION_DEFAULT))
            .and_then(|(_, seconds)| seconds.map(Duration::from_secs)),
        limit: prefs
            .request_log_limit
            .unwrap_or(firewall::REQUEST_LOG_DEFAULT),
    }
}

fn allowed(prefs: &Prefs, device: Device) -> bool {
    match device {
        Device::Camera => prefs.allow_camera,
        Device::Microphone => prefs.allow_microphone,
        Device::Screen => prefs.allow_screen,
    }
    .unwrap_or(true)
}

/// Hands the page's settings to the core, as BACKCORD starts and as each
/// changes.
pub fn apply(prefs: &Prefs) {
    hardening::set_embeds(
        prefs.block_embeds.unwrap_or(false),
        prefs.embed_domains.as_deref(),
    );
    firewall::set(&firewall_settings(prefs));
    STARTED_HOOKED.get_or_init(firewall::hooked);
    for device in Device::ALL {
        hardening::set_allowed(device, allowed(prefs, device));
    }
    hardening::set_mic_outside_calls(prefs.block_mic_outside_calls.unwrap_or(false));
    push_to_talk::set_limit(prefs.ptt_limit.unwrap_or(push_to_talk::DEFAULT_LIMIT));
    hardening::set_block_unsafe_links(prefs.block_unsafe_links.unwrap_or(true));
    crate::browser::choose(
        prefs
            .links_browser
            .clone()
            .zip(prefs.links_browser_path.as_deref().map(PathBuf::from)),
    );
}

/// What stops what `device` opened, as `voice` is now: the camera, the
/// stream, or the microphone of a call (muted).
fn stops(device: Device, voice: &voice::State) -> Option<Action> {
    let command = match device {
        Device::Camera if voice.camera_phase != CameraPhase::Off => Command::Video(false),
        Device::Screen if voice.sharing.is_some() => Command::StopLive,
        Device::Microphone if voice.active() && !voice.muted => Command::Mute(true),
        _ => return None,
    };
    Some(Action::Voice(command))
}

/// Changes a setting, keeps it in `layout.json` and hands it to the core.
pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::BlockEmbeds(on) => {
            prefs.block_embeds = Some(on);
            cx.keep("block_embeds", on);
        }
        Setting::NoAutoplayGifs(on) => {
            let animate = if on {
                Animate::Pointed
            } else {
                Animate::Always
            };
            prefs.animate = animate;
            cx.keep("animate", animate);
        }
        Setting::Firewall(on) => {
            prefs.firewall = Some(on);
            cx.keep("firewall", on);
        }
        Setting::LogBlocks(on) => {
            prefs.firewall_log_blocks = Some(on);
            cx.keep("firewall_log_blocks", on);
        }
        Setting::RequestLog(on) => {
            prefs.request_log = Some(on);
            cx.keep("request_log", on);
        }
        Setting::Retention(index) => {
            let index = index.min(RETENTIONS.len() - 1);
            prefs.request_log_retention = Some(index);
            cx.keep("request_log_retention", index);
        }
        Setting::LogLimit(limit) => {
            let limit = limit.clamp(firewall::REQUEST_LOG_FEWEST, firewall::REQUEST_LOG_MOST);
            prefs.request_log_limit = Some(limit);
            cx.keep("request_log_limit", limit);
        }
        Setting::Allow(device, on) => {
            let (kept, key) = match device {
                Device::Camera => (&mut prefs.allow_camera, "allow_camera"),
                Device::Microphone => (&mut prefs.allow_microphone, "allow_microphone"),
                Device::Screen => (&mut prefs.allow_screen, "allow_screen"),
            };
            *kept = Some(on);
            cx.keep(key, on);
            // Turned off, what it has open stops at once: in a call, and
            // the voice message, dictation or microphone test going on.
            if !on && !hardening::grant_left(device).is_some() {
                cx.requests.push(crate::ctx::Request::StopDevice(device));
            }
        }
        Setting::MicOutsideCalls(on) => {
            prefs.block_mic_outside_calls = Some(on);
            cx.keep("block_mic_outside_calls", on);
        }
        Setting::PttRelease(on) => {
            prefs.ptt_release_on_blur = Some(on);
            cx.keep("ptt_release_on_blur", on);
        }
        Setting::PttLimit(seconds) => {
            let seconds = seconds.clamp(push_to_talk::FEWEST_LIMIT, push_to_talk::MOST_LIMIT);
            prefs.ptt_limit = Some(seconds);
            cx.keep("ptt_limit", seconds);
        }
        Setting::BlockUnsafeLinks(on) => {
            prefs.block_unsafe_links = Some(on);
            cx.keep("block_unsafe_links", on);
        }
        Setting::Browser(browser) => {
            let (name, path) = browser
                .map(|browser| (browser.name, browser.path.to_string_lossy().into_owned()))
                .unzip();
            prefs.links_browser.clone_from(&name);
            prefs.links_browser_path.clone_from(&path);
            cx.keep("links_browser", name);
            cx.keep("links_browser_path", path);
        }
        Setting::List(list, written) => {
            let cut = written
                .as_ref()
                .is_some_and(|written| written.len() > list.most());
            let written = written.map(|mut written| {
                let mut end = written.len().min(list.most());
                while !written.is_char_boundary(end) {
                    end -= 1;
                }
                written.truncate(end);
                written
            });
            list.kept(prefs).clone_from(&written);
            cx.keep(list.key(), written);
            if cut {
                cx.dispatch(backcord_core::application::Action::Notice(
                    tr("That list is too long: only its first part is kept.").to_owned(),
                ));
            }
        }
    }
    apply(&cx.layout.prefs);
}

/// The page while it shows: the lists' editors, what's typed in its
/// number fields, the logs as last read, and the log's search and filters.
#[derive(Default)]
pub struct Page {
    editors: Vec<text_editor::Content>,
    ptt_typed: Option<String>,
    limit_typed: Option<String>,
    pub query: String,
    /// The request log's state shown, by its place in [`STATES`].
    pub state: usize,
    /// The security log's category shown, by its place in [`CATEGORIES`].
    pub category: usize,
    pub page: usize,
    requests: Vec<Seen>,
    blocks: Vec<Blocked>,
    version: Option<u64>,
    /// Set by tests, which give the logs their own entries.
    pinned: bool,
    /// The browsers found, once looked for.
    pub browsers: Option<Vec<Browser>>,
    /// How the last export went.
    note: Option<String>,
}

impl Page {
    /// Reads the lists and the logs again, as the page opens, and looks for
    /// the browsers the first time.
    pub fn open(&mut self, prefs: &Prefs) -> Task<Message> {
        self.editors = List::ALL
            .iter()
            .map(|list| text_editor::Content::with_text(&list.text(prefs)))
            .collect();
        self.ptt_typed = Some(
            prefs
                .ptt_limit
                .unwrap_or(push_to_talk::DEFAULT_LIMIT)
                .to_string(),
        );
        self.limit_typed = Some(
            prefs
                .request_log_limit
                .unwrap_or(firewall::REQUEST_LOG_DEFAULT)
                .to_string(),
        );
        self.read();
        if self.browsers.is_none() {
            look_for_browsers()
        } else {
            Task::none()
        }
    }

    fn read(&mut self) {
        if self.pinned {
            return;
        }
        self.version = Some(firewall::version());
        self.requests = firewall::requests();
        self.blocks = firewall::blocks();
    }

    fn fresh(&mut self) {
        if self.version != Some(firewall::version()) {
            self.read();
        }
    }

    /// The requests the search and filter keep, the newest first.
    pub fn found(&self) -> Vec<&Seen> {
        let words = self.query.trim().to_lowercase();
        self.requests
            .iter()
            .filter(|seen| match self.state {
                1 => !seen.blocked,
                2 => seen.blocked,
                _ => true,
            })
            .filter(|seen| words.is_empty() || seen.url.to_lowercase().contains(&words))
            .collect()
    }

    /// The requests on the page shown, and how many pages there are.
    pub fn shown(&self) -> (Vec<&Seen>, usize) {
        let found = self.found();
        let pages = found.len().div_ceil(PAGE).max(1);
        let page = self.page.min(pages - 1);
        (
            found.into_iter().skip(page * PAGE).take(PAGE).collect(),
            pages,
        )
    }

    /// Shows `requests` (the newest first) and `blocks` in place of the logs'.
    #[cfg(test)]
    pub fn pin(&mut self, requests: Vec<Seen>, blocks: Vec<Blocked>) {
        self.requests = requests;
        self.blocks = blocks;
        self.pinned = true;
    }
}

/// Something done on the page.
#[derive(Clone, Debug)]
pub enum Event {
    /// A look for changes to the logs.
    Tick,
    Edit(List, text_editor::Action),
    /// A list back to its default.
    Reset(List),
    PttLimit(String),
    LogLimit(String),
    Query(String),
    State(usize),
    Category(usize),
    Page(usize),
    /// Block request, Allow request or Reset rule, on a request's address.
    Rule(String, Exact),
    Export,
    Exported(Option<Result<String, String>>),
    ClearRequests,
    ClearBlocks,
    /// A device turned off allowed for these minutes, or no longer.
    Grant(Device, u64),
    Revoke(Device),
    /// The browser picked, by its place among those found; none for the
    /// system's.
    Browser(Option<usize>),
    RefreshBrowsers,
    /// Those a look found.
    Browsers(Vec<Browser>),
}

pub fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::Hardening(event))
}

fn setting(setting: Setting) -> Message {
    Message::Settings(SettingsEvent::Pref(Pref::Hardening(setting)))
}

pub fn update(page: &mut Page, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
    page.fresh();
    match event {
        Event::Tick => {}
        Event::Edit(list, action) => {
            let Some(editor) = page.editors.get_mut(list.at()) else {
                return Task::none();
            };
            let edits = action.is_edit();
            editor.perform(action);
            if edits {
                let written = editor.text();
                set(Setting::List(list, Some(written)), cx);
            }
        }
        Event::Reset(list) => {
            crate::settings::backup::copies::before_reset(cx.client.root());
            set(Setting::List(list, None), cx);
            if let Some(editor) = page.editors.get_mut(list.at()) {
                *editor = text_editor::Content::with_text(&list.text(&cx.layout.prefs));
            }
        }
        Event::PttLimit(typed) => {
            if let Ok(seconds) = typed.trim().parse::<u32>()
                && (push_to_talk::FEWEST_LIMIT..=push_to_talk::MOST_LIMIT).contains(&seconds)
            {
                set(Setting::PttLimit(seconds), cx);
            }
            page.ptt_typed = Some(typed);
        }
        Event::LogLimit(typed) => {
            if let Ok(limit) = typed.trim().parse::<usize>()
                && (firewall::REQUEST_LOG_FEWEST..=firewall::REQUEST_LOG_MOST).contains(&limit)
            {
                set(Setting::LogLimit(limit), cx);
            }
            page.limit_typed = Some(typed);
        }
        Event::Query(query) => {
            page.query = query;
            page.page = 0;
        }
        Event::State(state) => {
            page.state = state.min(STATES.len() - 1);
            page.page = 0;
        }
        Event::Category(category) => page.category = category.min(CATEGORIES.len() - 1),
        Event::Page(at) => page.page = at,
        Event::Rule(url, exact) => {
            let prefs = &cx.layout.prefs;
            let (blocked, allowed) = ruled(
                &List::BlockedUrls.text(prefs),
                &List::AllowedUrls.text(prefs),
                &url,
                exact,
            );
            for (list, written) in [(List::BlockedUrls, blocked), (List::AllowedUrls, allowed)] {
                if let Some(editor) = page.editors.get_mut(list.at()) {
                    *editor = text_editor::Content::with_text(&written);
                }
                set(Setting::List(list, Some(written)), cx);
            }
        }
        Event::Export => return export(page),
        Event::Exported(outcome) => {
            page.note = match outcome {
                None => None,
                Some(Ok(path)) => Some(t(format!("Saved to {path}."))),
                Some(Err(why)) => Some(t(format!("Couldn't save the logs: {why}"))),
            };
        }
        Event::ClearRequests => {
            firewall::clear_requests();
            page.read();
        }
        Event::ClearBlocks => {
            firewall::clear_blocks();
            page.read();
        }
        Event::Grant(device, minutes) => hardening::grant(device, minutes),
        // Revoked, the permission ends now: the window's tick stops all
        // it opened, as at the end of its time.
        Event::Revoke(device) => {
            hardening::revoke(device);
            return Task::done(Message::Hardening(Global::Tick));
        }
        Event::Browser(at) => {
            let chosen = at.and_then(|at| page.browsers.as_ref()?.get(at).cloned());
            set(Setting::Browser(chosen), cx);
        }
        Event::RefreshBrowsers => return look_for_browsers(),
        Event::Browsers(found) => page.browsers = Some(found),
    }
    Task::none()
}

/// The exact lists `blocked` and `allowed` with `url` (without its
/// query) blocked, allowed, or in neither.
pub fn ruled(blocked: &str, allowed: &str, url: &str, exact: Exact) -> (String, String) {
    let url = firewall::exact(url).unwrap_or_else(|| url.to_owned());
    let without = |written: &str| -> Vec<String> {
        written
            .lines()
            .filter(|line| {
                !line.trim().is_empty() && firewall::exact(line.trim()).as_deref() != Some(&url)
            })
            .map(str::to_owned)
            .collect()
    };
    let (mut blocked, mut allowed) = (without(blocked), without(allowed));
    match exact {
        Exact::Block => blocked.push(url),
        Exact::Allow => allowed.push(url),
        Exact::Reset => {}
    }
    (blocked.join("\n"), allowed.join("\n"))
}

/// Export filtered logs: the requests the search and filter keep, as JSON,
/// to a file picked.
fn export(page: &Page) -> Task<Message> {
    let found: Vec<Seen> = page.found().into_iter().cloned().collect();
    let name = format!(
        "backcord-requests-{}.json",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    Task::perform(
        async move {
            let file = crate::file_dialog::new()
                .set_title(tr("Export filtered logs"))
                .set_file_name(&name)
                .add_filter("JSON", &["json"])
                .save_file()
                .await?;
            let path = file.path().to_owned();
            let written = tokio::task::spawn_blocking(move || {
                let bytes = serde_json::to_vec_pretty(&found).map_err(|error| error.to_string())?;
                crate::small_tools::write_whole(&path, bytes).map_err(|error| error.to_string())?;
                Ok(path.display().to_string())
            });
            Some(written.await.unwrap_or_else(|error| Err(error.to_string())))
        },
        |outcome| message(Event::Exported(outcome)),
    )
}

/// Looks for changes to the logs while Security's page shows: only one has
/// it built again.
pub fn subscription(app: &App) -> Vec<Subscription<Message>> {
    let mut subscriptions = Vec::new();
    if look(app).is_some()
        && let Some(settings) = app.win.settings.get()
    {
        subscriptions.push(
            iced::time::every(Duration::from_secs(1))
                .with(settings.hardening.version)
                .filter_map(|(shown, _)| looked(shown)),
        );
    }
    // A permission for a while counts down where Settings show it, and ends.
    if let Some(ends) = hardening::grant_ends() {
        subscriptions.push(grant_seconds(
            ends,
            app.window_shows() && app.win.settings.is_open(),
        ));
    }
    // A link refused says why at once.
    subscriptions.push(
        Subscription::run(crate::browser::refusals).map(|()| Message::Hardening(Global::Tick)),
    );
    subscriptions
}

/// A look at the logs, while Security's page and the window show.
pub fn look(app: &App) -> Option<Message> {
    let settings = app.win.settings.get().filter(|_| app.window_shows())?;
    (settings.section() == Section::Security).then(|| message(Event::Tick))
}

/// The seconds of a permission for a while that `ends` then: each one wakes
/// the window while its countdown may show (`shown`), else only the end, slept
/// to.
pub(crate) fn grant_seconds(ends: std::time::Instant, shown: bool) -> Subscription<Message> {
    if shown {
        return iced::time::every(Duration::from_secs(1)).map(|_| Message::Hardening(Global::Tick));
    }
    let ends = crate::moments::Moment::Counted(ends);
    crate::moments::from_then_on(ends, Duration::ZERO).map(|()| Message::Hardening(Global::Tick))
}

/// A look at the logs, whose version `shown` shows.
fn looked(shown: Option<u64>) -> Option<Message> {
    (shown != Some(firewall::version())).then(|| message(Event::Tick))
}

/// What Hardening does outside its page.
#[derive(Clone, Debug)]
pub enum Global {
    /// A permission's countdown, or a refused link's notice.
    Tick,
    /// A hidden embed shown this once, by its message's id and place.
    ShowEmbed(String, usize),
}

thread_local! {
    /// The hidden embeds shown once, by their message's id and place.
    static SHOWN: RefCell<HashSet<(String, usize)>> = RefCell::new(HashSet::new());
}

pub fn global(app: &mut App, event: Global) -> Task<Message> {
    match event {
        Global::Tick => {
            if let Some(why) = crate::browser::take_refusal() {
                app.client.app.state.notice = Some(t(why));
            }
            let ended = hardening::take_ended();
            if !ended.is_empty() {
                stop_devices(app, &ended);
            }
        }
        Global::ShowEmbed(id, place) => {
            SHOWN.with_borrow_mut(|shown| shown.insert((id, place)));
        }
    }
    app.sync()
}

/// Stops what the devices whose permission just ended opened: in a call,
/// and the voice message, dictation or microphone test going on.
fn stop_devices(app: &mut App, ended: &[Device]) {
    for device in ended {
        stop_device(app, *device);
    }
    app.client.app.state.notice =
        Some(tr("A permission for a while ended: what it opened was stopped.").to_owned());
}

/// Stops what `device` opened: in a call, and for the microphone the voice
/// message, dictation or microphone test going on.
pub fn stop_device(app: &mut App, device: Device) {
    if let Some(stop) = stops(device, &app.client.state().voice) {
        app.client.dispatch(stop);
    }
    if device == Device::Microphone {
        // One made already holds no microphone: it waits on to go.
        app.composer.voice.take_if(|note| !note.made());
        app.mic_recording = None;
        // The input menu's level.
        app.call.meter = None;
        if app.call.mic_test.is_some() {
            crate::call::popups::stop_mic_test(app);
        }
    }
}

/// The host that hides `message`'s embed at `place`, unless shown once.
pub fn hidden_embed(
    message: &backcord_core::chat::ChatMessage,
    place: usize,
    embed: &backcord_core::chat::Embed,
) -> Option<String> {
    let host = hardening::hidden_embed(embed)?;
    let shown = SHOWN.with_borrow(|shown| shown.contains(&(message.id.clone(), place)));
    (!shown).then_some(host)
}

/// Why the microphone isn't opened now for a voice message, a test or
/// dictation, in Hardening's words; none when it is.
pub fn mic_refused(app: &App) -> Option<String> {
    hardening::mic_refusal(app.client.state().voice.active()).map(|why| tr(why).to_owned())
}

/// Release push-to-talk when BACKCORD loses focus.
pub fn window_unfocused(prefs: &Prefs) {
    if prefs.ptt_release_on_blur.unwrap_or(false) {
        push_to_talk::hold(false);
        push_to_talk::hold_priority(false);
    }
}

/// Looks for the browsers off the window's thread: Windows' registry is
/// asked by a program run for each one not found in its folder.
fn look_for_browsers() -> Task<Message> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(installed)
                .await
                .unwrap_or_default()
        },
        |found| message(Event::Browsers(found)),
    )
}

/// The browsers on this computer links can open in, in the order offered.
pub fn installed() -> Vec<Browser> {
    if cfg!(test) {
        return Vec::new();
    }
    #[cfg(windows)]
    return windows_browsers();
    #[cfg(not(windows))]
    path_browsers()
}

/// The browsers offered, by name, and the programs each installs on
/// Windows: under Program Files, the user's programs or desktop, and as
/// the registry's App Paths name them.
#[cfg(windows)]
const WINDOWS_BROWSERS: [(&str, &[&str], Option<&str>); 11] = [
    (
        "LibreWolf",
        &[r"LibreWolf\librewolf.exe"],
        Some("librewolf.exe"),
    ),
    (
        "Waterfox",
        &[r"Waterfox\waterfox.exe"],
        Some("waterfox.exe"),
    ),
    (
        "Floorp",
        &[r"Ablaze Floorp\floorp.exe", r"Floorp\floorp.exe"],
        Some("floorp.exe"),
    ),
    ("Tor Browser", &[r"Tor Browser\Browser\firefox.exe"], None),
    (
        "Zen",
        &[r"Zen Browser\zen.exe", r"Zen\zen.exe"],
        Some("zen.exe"),
    ),
    (
        "Helium",
        &[
            r"imput\Helium\Application\chrome.exe",
            r"Helium\Application\chrome.exe",
        ],
        None,
    ),
    (
        "Brave",
        &[r"BraveSoftware\Brave-Browser\Application\brave.exe"],
        Some("brave.exe"),
    ),
    (
        "Cromite",
        &[r"Cromite\Application\chrome.exe", r"Cromite\chrome.exe"],
        None,
    ),
    (
        "Firefox",
        &[r"Mozilla Firefox\firefox.exe"],
        Some("firefox.exe"),
    ),
    (
        "Chrome",
        &[r"Google\Chrome\Application\chrome.exe"],
        Some("chrome.exe"),
    ),
    (
        "Edge",
        &[r"Microsoft\Edge\Application\msedge.exe"],
        Some("msedge.exe"),
    ),
];

#[cfg(windows)]
fn windows_browsers() -> Vec<Browser> {
    let folders: Vec<PathBuf> = [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "LOCALAPPDATA",
    ]
    .iter()
    .filter_map(|name| std::env::var_os(name).map(PathBuf::from))
    .chain(std::env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join("Programs")))
    .chain(std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("Desktop")))
    .collect();
    WINDOWS_BROWSERS
        .iter()
        .filter_map(|(name, places, app_path)| {
            let found = places
                .iter()
                .flat_map(|place| folders.iter().map(move |folder| folder.join(place)))
                .find(|path| path.is_file())
                .or_else(|| app_path.and_then(backcord_core::registry::app_path));
            found.map(|path| Browser {
                name: (*name).to_owned(),
                path,
            })
        })
        .collect()
}

/// The browsers offered, by name, and their programs' names on `PATH`.
#[cfg(not(windows))]
const PATH_BROWSERS: [(&str, &[&str]); 11] = [
    ("LibreWolf", &["librewolf"]),
    ("Waterfox", &["waterfox"]),
    ("Floorp", &["floorp"]),
    ("Tor Browser", &["torbrowser-launcher", "tor-browser"]),
    ("Zen", &["zen-browser", "zen"]),
    ("Helium", &["helium-browser", "helium"]),
    ("Brave", &["brave-browser", "brave"]),
    ("Cromite", &["cromite"]),
    ("Firefox", &["firefox"]),
    (
        "Chrome",
        &["google-chrome-stable", "google-chrome", "chromium"],
    ),
    ("Edge", &["microsoft-edge-stable", "microsoft-edge"]),
];

#[cfg(not(windows))]
fn path_browsers() -> Vec<Browser> {
    let folders: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    PATH_BROWSERS
        .iter()
        .filter_map(|(name, programs)| {
            let path = programs
                .iter()
                .flat_map(|program| folders.iter().map(move |folder| folder.join(program)))
                .find(|path| path.is_file())?;
            Some(Browser {
                name: (*name).to_owned(),
                path,
            })
        })
        .collect()
}

/// `left` as minutes and seconds.
fn countdown(left: Duration) -> String {
    let seconds = left.as_secs() + u64::from(left.subsec_nanos() > 0);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// A switch with its description.
fn flip<'a>(
    cx: Ctx<'a>,
    label: &'a str,
    description: &'a str,
    on: bool,
    change: Message,
) -> Element<'a, Message> {
    switch(label, on, Some(change))
        .description(description)
        .view(cx.look)
}

/// Advanced protection's block on Security's page, in order: what it is,
/// attachments and embeds, network protection, the request log, the
/// microphone and media, and links.
pub fn page<'a>(page: &'a Page, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let mut parts = vec![form::note(
        theme,
        tr(
            "Protections that apply to BACKCORD. BACKCORD has no browser inside, so browser fingerprint protections aren't needed, and Security's Use a proxy is its proxy.",
        ),
    )];
    parts.extend(embeds_part(page, cx));
    parts.extend(network_part(page, cx));
    parts.extend(request_log_part(page, cx));
    parts.extend(media_part(page, cx));
    parts.extend(links_part(page, cx));
    parts
}

/// A list's editor, its Reset to default, and what's wrong with it.
fn list_editor<'a>(
    page: &'a Page,
    cx: Ctx<'a>,
    list: List,
    heading: &'static str,
) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let prefs = &cx.layout.prefs;
    let Some(content) = page.editors.get(list.at()) else {
        return Vec::new();
    };
    let written = list.text(prefs);
    let mut parts = vec![form::beside(
        text(tr(heading))
            .size(12)
            .font(crate::fonts::BOLD)
            .color(theme.secondary),
        action(
            theme,
            tr("Reset"),
            Kind::Ghost,
            (list.written(prefs).is_some() && !list.default_lines().is_empty())
                .then(|| message(Event::Reset(list))),
        )
        .small(),
    )];
    let (ground, edge) = (theme.sunken, theme.line);
    parts.push(
        container(
            text_editor(content)
                .on_action(move |action| message(Event::Edit(list, action)))
                .height(Length::Fixed(110.0))
                .size(13),
        )
        .style(move |_| crate::style::outlined(ground, edge, 6.0))
        .into(),
    );
    let problem = match list {
        List::EmbedDomains => {
            let bad = hardening::bad_domains(&written);
            (!bad.is_empty())
                .then(|| t(format!("Not a site's name, so ignored: {}", bad.join(", "))))
        }
        List::BlockedUrls | List::AllowedUrls => firewall::exact_problem(&written).map(t),
        List::Wildcards => None,
        List::BlockedPatterns | List::AllowedPatterns => {
            let bad = firewall::invalid_patterns(&written);
            (!bad.is_empty()).then(|| t(format!("Invalid, so ignored: {}", bad.join(", "))))
        }
    };
    if let Some(problem) = problem {
        parts.push(form::error(theme, problem).into());
    }
    parts
}

fn embeds_part<'a>(page: &'a Page, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let prefs = &cx.layout.prefs;
    let suspicious = prefs.suspicious_files.unwrap_or(true);
    let block = prefs.block_embeds.unwrap_or(false);
    let still = matches!(prefs.animate, Animate::Pointed | Animate::Never);
    let mut parts = vec![
        form::heading(theme, tr("ATTACHMENTS AND EMBEDS")),
        flip(
            cx,
            tr("Warn about suspicious attachments"),
            tr(
                "Security's Suspicious Files: a warning on attachments whose names are programs, hide one behind a document's name, carry macros, or hide characters, slashes or trailing dots. Only names are checked, never what's inside.",
            ),
            suspicious,
            Message::Settings(SettingsEvent::Pref(Pref::SuspiciousFiles(!suspicious))),
        ),
        flip(
            cx,
            tr("Block embeds from unknown sites"),
            tr(
                "A link preview or bot card shows only when every address in it is https, without a name, password or port, on a site allowed below (or under it). A hidden one says so and shows when clicked.",
            ),
            block,
            setting(Setting::BlockEmbeds(!block)),
        ),
    ];
    if block {
        let mut group = list_editor(page, cx, List::EmbedDomains, "ALLOWED EMBED DOMAINS");
        group.push(form::note(theme, tr("One site a line, such as youtube.com; its subdomains are allowed too. No wildcards.")));
        parts.push(form::group(group));
    }
    parts.push(flip(
        cx,
        tr("Don't autoplay GIFs"),
        tr("Messages' GIF playing: GIFs, animated emoji and stickers play only under the pointer. Off, they always play."),
        still,
        setting(Setting::NoAutoplayGifs(!still)),
    ));
    parts.push(form::note(
        theme,
        tr("Don't autoplay videos: BACKCORD never plays a video by itself. Each waits for a click; live streams are watched only when asked."),
    ));
    parts
}

fn network_part<'a>(page: &'a Page, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let prefs = &cx.layout.prefs;
    let on = prefs.firewall.unwrap_or(false);
    let log_blocks = prefs.firewall_log_blocks.unwrap_or(true);
    let silent = !prefs.share_typing.unwrap_or(false);
    let mut parts = vec![
        form::heading(theme, tr("NETWORK PROTECTION")),
        flip(
            cx,
            tr("Request firewall"),
            tr(
                "Blocks BACKCORD's own requests to the addresses below: Discord's telemetry, error reports and trackers unless changed. Discord's API is checked request by request; other sites by their address as each connection opens.",
            ),
            on,
            setting(Setting::Firewall(!on)),
        ),
    ];
    if on {
        let mut group = list_editor(page, cx, List::BlockedUrls, "BLOCKED URLS");
        group.extend(list_editor(page, cx, List::AllowedUrls, "ALLOWED URLS"));
        group.push(form::note(theme, tr("Exact addresses, one a line, their query ignored: allowed ones go even when a rule below blocks them. Up to 200 lines.")));
        group.extend(list_editor(page, cx, List::Wildcards, "WILDCARD BLOCKLIST"));
        group.push(form::note(theme, tr("* stands for anything. Discord's list of detectable games is left out: BACKCORD's game detection reads it.")));
        group.extend(list_editor(
            page,
            cx,
            List::BlockedPatterns,
            "BLOCKED PATTERNS",
        ));
        group.extend(list_editor(
            page,
            cx,
            List::AllowedPatterns,
            "ALLOWED PATTERNS",
        ));
        group.push(form::note(theme, tr("Regular expressions, any case. An address that matches a blocked pattern goes only if it matches an allowed one too.")));
        parts.push(form::group(group));
    }
    if STARTED_HOOKED
        .get()
        .is_some_and(|started| *started != firewall::hooked())
    {
        parts.push(form::note_in(
            tr("Connections to sites other than Discord's API take this up when BACKCORD restarts."),
            theme.secondary,
        ));
    }
    parts.push(flip(
        cx,
        tr("Record blocked events"),
        tr("Keeps the last 100 blocks in memory, those of the same rule within 10 seconds counted together, for the security log below."),
        log_blocks,
        setting(Setting::LogBlocks(!log_blocks)),
    ));
    if log_blocks {
        parts.push(form::title(theme, tr("Security log")));
        parts.push(choices_within(
            theme,
            &CATEGORIES.map(tr),
            page.category,
            CHOICES_WIDTH,
            |index| message(Event::Category(index)),
        ));
        let kind = match page.category {
            1 => Some(Rule::Url),
            2 => Some(Rule::Wildcard),
            3 => Some(Rule::Pattern),
            _ => None,
        };
        let shown: Vec<&Blocked> = page
            .blocks
            .iter()
            .filter(|blocked| kind.is_none_or(|kind| blocked.kind == kind))
            .collect();
        if shown.is_empty() {
            parts.push(form::note(theme, tr("Nothing blocked yet.")));
        }
        let twelve_hour = prefs.twelve_hour_clock;
        for blocked in shown {
            let category = match blocked.kind {
                Rule::Url => tr("Blocked URL"),
                Rule::Wildcard => tr("Wildcard blocklist"),
                Rule::Pattern => tr("Blocked pattern"),
            };
            let count = if blocked.count > 1 {
                format!(" · ×{}", blocked.count)
            } else {
                String::new()
            };
            let detail = format!("{category} · {}{count}", when(blocked.at, twelve_hour));
            parts.push(
                column![
                    elide(blocked.rule.clone()).size(14).color(theme.text),
                    text(detail).size(12).color(theme.muted),
                ]
                .spacing(2)
                .into(),
            );
        }
        parts.push(crate::dialog::buttons([action(
            theme,
            tr("Clear"),
            Kind::Plain,
            (!page.blocks.is_empty()).then(|| message(Event::ClearBlocks)),
        )
        .into()]));
    }
    parts.push(flip(
        cx,
        tr("Don't send typing status"),
        tr("Silent Typing: Discord isn't told when you're typing."),
        silent,
        Message::Settings(SettingsEvent::Pref(Pref::ShareTyping(silent))),
    ));
    parts
}

/// When something happened, as the clock shows times.
fn when(at: u64, twelve_hour: bool) -> String {
    let Some(time) = chrono::DateTime::from_timestamp_millis(at as i64) else {
        return String::new();
    };
    let format = if twelve_hour {
        "%I:%M:%S %p"
    } else {
        "%H:%M:%S"
    };
    time.with_timezone(&chrono::Local)
        .format(format)
        .to_string()
}

fn request_log_part<'a>(page: &'a Page, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let prefs = &cx.layout.prefs;
    let on = prefs.request_log.unwrap_or(false);
    let mut parts = vec![
        form::heading(theme, tr("REQUEST LOG")),
        flip(
            cx,
            tr("Record network requests"),
            tr(
                "Keeps in memory the address (without its query), method, state, source and time of BACKCORD's own requests the firewall sees. Never what they carry, their headers or your login.",
            ),
            on,
            setting(Setting::RequestLog(!on)),
        ),
    ];
    if !on {
        return parts;
    }
    let names = RETENTIONS.map(|(name, _)| tr(name));
    let typed = page.limit_typed.as_deref().unwrap_or_default();
    let mut group = vec![
        form::heading(theme, tr("KEEP REQUESTS FOR")),
        choices_within(
            theme,
            &names,
            prefs
                .request_log_retention
                .unwrap_or(RETENTION_DEFAULT)
                .min(RETENTIONS.len() - 1),
            CHOICES_WIDTH,
            |index| setting(Setting::Retention(index)),
        ),
        form::heading(theme, tr("KEEP AT MOST")),
        form::field(theme, LIMIT_FIELD, "2000", typed)
            .on_input(|typed| message(Event::LogLimit(typed)))
            .into(),
    ];
    let in_range = typed.trim().parse::<usize>().is_ok_and(|limit| {
        (firewall::REQUEST_LOG_FEWEST..=firewall::REQUEST_LOG_MOST).contains(&limit)
    });
    if !in_range {
        group.push(form::error(theme, tr("From 100 to 10000 requests.")).into());
    }
    parts.push(form::group(group));
    parts.push(form::title(theme, tr("Requests")));
    parts.push(
        form::field(theme, SEARCH_FIELD, tr("Search by address"), &page.query)
            .on_input(|query| message(Event::Query(query)))
            .into(),
    );
    parts.push(choices_within(
        theme,
        &STATES.map(tr),
        page.state,
        CHOICES_WIDTH,
        |index| message(Event::State(index)),
    ));
    let (shown, pages) = page.shown();
    if shown.is_empty() {
        parts.push(form::note(
            theme,
            if page.requests.is_empty() {
                tr("No requests recorded yet.")
            } else {
                tr("No recorded requests match.")
            },
        ));
    }
    let blocked_list = List::BlockedUrls.text(prefs);
    let allowed_list = List::AllowedUrls.text(prefs);
    let listed = |written: &str, url: &str| {
        written
            .lines()
            .any(|line| firewall::exact(line.trim()).as_deref() == Some(url))
    };
    for seen in shown {
        let state = if seen.blocked {
            tr("Blocked")
        } else {
            tr("Allowed")
        };
        let detail = format!(
            "{} · {state} · {} · {}",
            seen.method.as_deref().unwrap_or("—"),
            tr(seen.source),
            when(seen.at, prefs.twelve_hour_clock)
        );
        let ruled = listed(&blocked_list, &seen.url) || listed(&allowed_list, &seen.url);
        let buttons: Element<'a, Message> = if ruled {
            action(
                theme,
                tr("Reset rule"),
                Kind::Ghost,
                Some(message(Event::Rule(seen.url.clone(), Exact::Reset))),
            )
            .small()
            .into()
        } else {
            row![
                action(
                    theme,
                    tr("Block request"),
                    Kind::Ghost,
                    Some(message(Event::Rule(seen.url.clone(), Exact::Block))),
                )
                .small(),
                action(
                    theme,
                    tr("Allow request"),
                    Kind::Ghost,
                    Some(message(Event::Rule(seen.url.clone(), Exact::Allow))),
                )
                .small(),
            ]
            .spacing(4)
            .into()
        };
        let ink = if seen.blocked {
            theme.danger_text
        } else {
            theme.text
        };
        parts.push(
            row![
                column![
                    elide(seen.url.clone()).size(14).color(ink),
                    text(detail).size(12).color(theme.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                buttons,
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
        );
    }
    if pages > 1 {
        let at = page.page.min(pages - 1);
        parts.push(
            row![
                action(
                    theme,
                    tr("Previous"),
                    Kind::Plain,
                    (at > 0).then(|| message(Event::Page(at - 1)))
                )
                .small(),
                text(t(format!("Page {} of {pages}", at + 1)))
                    .size(13)
                    .color(theme.secondary),
                action(
                    theme,
                    tr("Next"),
                    Kind::Plain,
                    (at + 1 < pages).then(|| message(Event::Page(at + 1)))
                )
                .small(),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .into(),
        );
    }
    if let Some(note) = &page.note {
        parts.push(form::note_in(note.as_str(), theme.secondary));
    }
    parts.push(
        row![
            Space::new().width(Length::Fill),
            action(
                theme,
                tr("Export filtered logs"),
                Kind::Plain,
                (!page.found().is_empty()).then(|| message(Event::Export)),
            ),
            action(
                theme,
                tr("Clear logs"),
                Kind::Danger,
                (!page.requests.is_empty()).then(|| message(Event::ClearRequests)),
            ),
        ]
        .spacing(8)
        .into(),
    );
    parts
}

fn media_part<'a>(page: &'a Page, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let prefs = &cx.layout.prefs;
    let outside = prefs.block_mic_outside_calls.unwrap_or(false);
    let release = prefs.ptt_release_on_blur.unwrap_or(false);
    let mut parts = vec![form::heading(theme, tr("MICROPHONE AND MEDIA"))];
    for (device, label, description) in [
        (
            Device::Camera,
            "Allow camera",
            "Off, BACKCORD doesn't open the camera: not in calls, nor for its preview.",
        ),
        (
            Device::Microphone,
            "Allow microphone",
            "Off, BACKCORD doesn't open the microphone: calls are joined without it, and voice messages, the mic test and dictation say why they can't start.",
        ),
        (
            Device::Screen,
            "Allow screen sharing",
            "Off, Go Live doesn't start.",
        ),
    ] {
        let on = allowed(prefs, device);
        parts.push(flip(
            cx,
            tr(label),
            tr(description),
            on,
            setting(Setting::Allow(device, !on)),
        ));
        if !on {
            parts.push(grant_row(cx, device));
        }
    }
    parts.push(form::note(
        theme,
        tr("Lock the microphone while muted: BACKCORD already does. Muted, the microphone is closed and nothing is sent."),
    ));
    parts.push(flip(
        cx,
        tr("Block the microphone outside calls"),
        tr("Voice messages, the mic test and dictation don't open the microphone unless you're in a call."),
        outside,
        setting(Setting::MicOutsideCalls(!outside)),
    ));
    parts.push(form::note(
        theme,
        tr("Release the microphone on disconnect: BACKCORD always closes the microphone as it leaves a call."),
    ));
    parts.push(flip(
        cx,
        tr("Release push-to-talk when BACKCORD loses focus"),
        tr("BACKCORD's push-to-talk works in any window, so this is off unless you want it: on, switching to another window lets go of the key."),
        release,
        setting(Setting::PttRelease(!release)),
    ));
    let typed = page.ptt_typed.as_deref().unwrap_or_default();
    let mut group = vec![
        form::heading(theme, tr("PUSH-TO-TALK TIME LIMIT")),
        form::field(theme, PTT_FIELD, "60", typed)
            .on_input(|typed| message(Event::PttLimit(typed)))
            .into(),
    ];
    let in_range = typed.trim().parse::<u32>().is_ok_and(|seconds| {
        (push_to_talk::FEWEST_LIMIT..=push_to_talk::MOST_LIMIT).contains(&seconds)
    });
    if in_range {
        group.push(form::note(theme, tr("Seconds. Held longer, push-to-talk stops sending until you let go and press it again.")));
    } else {
        group.push(form::error(theme, tr("From 5 to 600 seconds.")).into());
    }
    parts.push(form::group(group));
    parts
}

/// A device turned off: allowed for 1, 5 or 15 minutes, or, while it is,
/// what's left and Revoke.
fn grant_row<'a>(cx: Ctx<'a>, device: Device) -> Element<'a, Message> {
    let theme = cx.look.theme;
    if let Some(left) = hardening::grant_left(device) {
        return form::beside(
            text(t(format!("Allowed for {} more.", countdown(left))))
                .size(14)
                .color(theme.text),
            action(
                theme,
                tr("Revoke"),
                Kind::Danger,
                Some(message(Event::Revoke(device))),
            )
            .small(),
        );
    }
    let mut buttons = row![text(tr("Allow for")).size(14).color(theme.secondary)]
        .spacing(8)
        .align_y(Alignment::Center);
    for minutes in hardening::GRANTS {
        buttons = buttons.push(
            action(
                theme,
                t(format!("{minutes} min")),
                Kind::Plain,
                Some(message(Event::Grant(device, minutes))),
            )
            .small(),
        );
    }
    buttons.into()
}

fn links_part<'a>(page: &'a Page, cx: Ctx<'a>) -> Vec<Element<'a, Message>> {
    let theme = cx.look.theme;
    let prefs = &cx.layout.prefs;
    let strict = prefs.block_unsafe_links.unwrap_or(true);
    let mut parts = vec![
        form::heading(theme, tr("LINKS")),
        flip(
            cx,
            tr("Block unsafe links"),
            tr(
                "Only web, mail and Discord links open, and none with a name or password in them; others are refused with a notice. Off, other apps' links open too. Links to files and scripts never do.",
            ),
            strict,
            setting(Setting::BlockUnsafeLinks(!strict)),
        ),
        form::heading(theme, tr("OPEN LINKS IN")),
    ];
    let found: &[Browser] = page.browsers.as_deref().unwrap_or_default();
    let mut names: Vec<&str> = vec![tr("System default")];
    names.extend(found.iter().map(|browser| browser.name.as_str()));
    let chosen = prefs.links_browser.as_deref();
    let current = chosen
        .and_then(|name| found.iter().position(|browser| browser.name == name))
        .map_or(0, |at| at + 1);
    if page.browsers.is_some() {
        parts.push(choices_within(
            theme,
            &names,
            current,
            CHOICES_WIDTH,
            |index| message(Event::Browser(index.checked_sub(1))),
        ));
    } else {
        parts.push(form::note(theme, tr("Loading...")));
    }
    let missing = chosen.filter(|_| {
        !prefs
            .links_browser_path
            .as_deref()
            .is_some_and(|path| std::path::Path::new(path).is_file())
    });
    if let Some(name) = missing {
        parts.push(form::error(theme, t(format!("{name} isn't installed any more: links stay blocked until you choose another browser."))).into());
    } else {
        parts.push(form::note(
            theme,
            tr("System default opens links as your computer does."),
        ));
    }
    parts.push(crate::dialog::buttons([action(
        theme,
        tr("Refresh installed browsers"),
        Kind::Plain,
        Some(message(Event::RefreshBrowsers)),
    )
    .into()]));
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A look that finds the logs as they're shown builds nothing again.
    #[test]
    fn only_changed_logs_are_shown_again() {
        assert!(looked(None).is_some());
        let version = firewall::version();
        assert!(looked(Some(version.wrapping_sub(1))).is_some());
        // Other tests may log meanwhile.
        assert!((0..100).any(|_| looked(Some(firewall::version())).is_none()));
    }

    #[test]
    fn block_and_allow_request_edit_the_exact_lists() {
        let (blocked, allowed) = ruled(
            "https://a.com/x",
            "https://b.com/y",
            "https://b.com/y?q=1",
            Exact::Block,
        );
        assert_eq!(blocked, "https://a.com/x\nhttps://b.com/y");
        assert_eq!(allowed, "");
        let (blocked, allowed) = ruled(&blocked, &allowed, "https://a.com/x", Exact::Allow);
        assert_eq!(
            (blocked.as_str(), allowed.as_str()),
            ("https://b.com/y", "https://a.com/x")
        );
        let (blocked, allowed) = ruled(&blocked, &allowed, "https://a.com/x", Exact::Reset);
        assert_eq!(
            (blocked.as_str(), allowed.as_str()),
            ("https://b.com/y", "")
        );
    }

    #[test]
    fn countdowns_round_up_to_the_second() {
        assert_eq!(countdown(Duration::from_millis(59_100)), "1:00");
        assert_eq!(countdown(Duration::from_secs(301)), "5:01");
    }
}
