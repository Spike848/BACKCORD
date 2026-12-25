//! What the status plug-ins do while the window runs
//! (`settings/pages/presence_plugins.rs` keeps their switches): Wellbeing's
//! count and break reminder, Steam Status Sync, DeArrow's titles as they
//! come, and Spotify Activity Toggle's button on the account card.

use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use backcord_core::wellbeing::{self, Day, Wellbeing};
use backcord_iced_kit::i18n::tr;
use iced::{Subscription, Task};

use crate::{
    app::{App, Message},
    ctx::{Ctx, Pref as Shown, Request},
    layout,
    pictures::Icon,
    settings::presence_plugins::{self, Plugin, SPOTIFY_HIDDEN},
};

/// How often it looks.
const EVERY: Duration = Duration::from_secs(5);
/// Ticks this far apart, in milliseconds, weren't late: the computer slept
/// between them, or Wellbeing was off.
const MISSED_MS: u64 = 60_000;
/// Wellbeing's day is kept this often.
const KEEP_EVERY_SECS: u64 = 60;
/// Wellbeing's day, in `presence_text`.
const WELLBEING_DAY: &str = "wellbeing_day";

/// What's done.
#[derive(Clone, Debug)]
pub enum Event {
    Tick,
    /// Spotify Activity Toggle's button.
    ToggleSpotify,
}

/// What it remembers between ticks.
#[derive(Default)]
struct Running {
    wellbeing: Option<Wellbeing>,
    /// When Wellbeing last ticked, in Unix milliseconds: that clock goes on
    /// while the computer sleeps, on every system.
    ticked: Option<u64>,
    /// Seconds since the day was last kept.
    unkept: u64,
    /// The data folder of what was counted since, for [`keep_last`].
    counted: Option<PathBuf>,
    /// The status Steam was last told.
    steam: Option<String>,
    /// DeArrow's answers already shown.
    dearrow: u64,
}

impl Running {
    /// What was counted in the day since it was last kept, to keep: the data
    /// folder it goes in, and the day.
    fn take_kept(&mut self) -> Option<(PathBuf, String)> {
        let root = self.counted.take()?;
        let day = &self.wellbeing.as_ref()?.today;
        Some((root, serde_json::to_string(day).ok()?))
    }
}

static RUNNING: LazyLock<Mutex<Running>> = LazyLock::new(Mutex::default);

fn running() -> std::sync::MutexGuard<'static, Running> {
    RUNNING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// The seconds nothing told Wellbeing of between its tick at `ticked` and
/// the one `now`.
fn missed_secs(ticked: Option<u64>, now: u64) -> u64 {
    let gap = ticked.map_or(0, |ticked| now.saturating_sub(ticked));
    if gap < MISSED_MS {
        return 0;
    }
    gap / 1000 - EVERY.as_secs()
}

/// Wellbeing's day as kept, or a new one.
fn wellbeing_of<'r>(running: &'r mut Running, app: &App) -> &'r mut Wellbeing {
    running.wellbeing.get_or_insert_with(|| {
        let kept =
            serde_json::from_str::<Day>(presence_plugins::text(&app.layout.prefs, WELLBEING_DAY))
                .ok();
        Wellbeing::new(kept, &today())
    })
}

/// Ticks while one of them needs the window's time.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let prefs = &app.layout.prefs;
    let needed =
        Plugin::Wellbeing.on(prefs) || Plugin::SteamSync.on(prefs) || Plugin::DeArrow.on(prefs);
    needed.then(|| iced::time::every(EVERY).map(|_| Message::StatusPlugins(Event::Tick)))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Tick => tick(app),
        Event::ToggleSpotify => {
            if !Plugin::SpotifyToggle.on(&app.layout.prefs) {
                return Task::none();
            }
            let hidden = presence_plugins::spotify_hidden(&app.layout.prefs);
            let mut cx = crate::ctx::cx!(app);
            presence_plugins::set(
                presence_plugins::Setting::Choice(SPOTIFY_HIDDEN, !hidden),
                &mut cx,
            );
            Task::none()
        }
    }
}

fn tick(app: &mut App) -> Task<Message> {
    let prefs = &app.layout.prefs;
    let mut running = running();
    let mut keep = None;
    let mut remind = false;
    if Plugin::Wellbeing.on(prefs) {
        let after = presence_plugins::text(prefs, "wellbeing_break_minutes")
            .trim()
            .parse::<u64>()
            .unwrap_or(60);
        let in_front = app.shell.focused;
        let secs = EVERY.as_secs();
        let now = backcord_core::clock::now_ms();
        let missed = missed_secs(running.ticked.replace(now), now);
        let wellbeing = wellbeing_of(&mut running, app);
        wellbeing.missed(missed);
        remind = wellbeing.tick(&today(), secs, in_front, after.saturating_mul(60));
        running.counted = Some(app.client.root().to_owned());
        running.unkept += secs;
        if running.unkept >= KEEP_EVERY_SECS {
            running.unkept = 0;
            keep = running.take_kept().map(|(_, day)| day);
        }
    }
    let mut steam = None;
    if Plugin::SteamSync.on(prefs) {
        let status = app.client.state().discord_presence.clone();
        if status.is_some() && status != running.steam {
            steam = status.as_deref().map(steam_status);
            running.steam = status;
        }
    } else {
        running.steam = None;
    }
    let mut rows = false;
    if Plugin::DeArrow.on(prefs) {
        let version = backcord_core::dearrow::version();
        rows = std::mem::replace(&mut running.dearrow, version) != version;
    }
    drop(running);
    if let Some(status) = steam {
        tell_steam(status);
    }
    if remind {
        app.client.notify(backcord_core::chat::Alert {
            room: String::new(),
            title: tr("Time for a break").to_owned(),
            body: tr("You've been in front of BACKCORD a while: stand up, stretch, look away from the screen.").to_owned(),
            picture: None,
            call: false,
            mention: false,
            relationship: false,
            friend: None,
            event: true,
            notice: None,
            english_body: false,
        });
    }
    let mut cx = crate::ctx::cx!(app);
    if let Some(day) = keep {
        cx.layout
            .prefs
            .presence_text
            .insert(WELLBEING_DAY.to_owned(), day);
        cx.keep("presence_text", &cx.layout.prefs.presence_text);
    }
    if rows {
        cx.request(Request::Changed(Shown::Rows));
    }
    if remind {
        app.shell_sync()
    } else {
        Task::none()
    }
}

/// A message was sent: Wellbeing counts it.
pub fn sent(app: &App) {
    if Plugin::Wellbeing.on(&app.layout.prefs) {
        let mut running = running();
        wellbeing_of(&mut running, app).sent(&today());
        running.counted = Some(app.client.root().to_owned());
    }
}

/// Keeps what Wellbeing counted since it last did, as BACKCORD closes: the
/// day's last minute, with the messages sent in it. `layout.json` has it once
/// [`layout::flush_all`] writes it.
pub fn keep_last() {
    let counted = running().take_kept();
    if let Some((root, day)) = counted {
        keep_day(&root, day);
    }
}

fn keep_day(root: &Path, day: String) {
    layout::store_in(root, "presence_text", WELLBEING_DAY, day);
}

/// Wellbeing's panel: today's lines, in English for the window to translate.
pub fn wellbeing_lines() -> Vec<String> {
    let running = running();
    let Some(wellbeing) = running.wellbeing.as_ref() else {
        return vec!["Nothing counted yet: it counts while it's on.".to_owned()];
    };
    let day = &wellbeing.today;
    vec![
        format!("Open: {}", wellbeing::duration_words(day.open_secs)),
        format!("In front: {}", wellbeing::duration_words(day.active_secs)),
        format!(
            "Since your last break: {}",
            wellbeing::duration_words(wellbeing.since_break)
        ),
        format!("Messages sent: {}", day.sent),
        format!("Breaks taken: {}", day.breaks),
    ]
}

/// Steam's status for a Discord one.
pub fn steam_status(discord: &str) -> &'static str {
    match discord {
        "online" => "online",
        "idle" => "away",
        "dnd" | "invisible" => "invisible",
        _ => "offline",
    }
}

/// Tells the Steam client running here its status, by its `steam://` link.
fn tell_steam(status: &str) {
    let uri = format!("steam://friends/status/{status}");
    if cfg!(test) || std::env::var("BACKCORD_FRAMEWORK_ISOLATED_DISPLAY").as_deref() == Ok("1") {
        return tracing::info!(uri, "not telling Steam from the test display");
    }
    #[cfg(windows)]
    backcord_core::system_program::open_link(&uri);
    #[cfg(not(windows))]
    if let Err(error) = std::process::Command::new("xdg-open").arg(&uri).spawn() {
        tracing::warn!(%error, "Steam Status Sync couldn't tell Steam");
    }
}

/// Spotify Activity Toggle's button on the account card, while the plug-in
/// is on and Discord is linked: struck through while the song is hidden.
/// Its icon, what it says, whether it's struck and what it sends.
pub fn spotify_button(ctx: Ctx<'_>, linked: bool) -> Option<(Icon, &'static str, bool, Message)> {
    if !linked || !Plugin::SpotifyToggle.on(&ctx.layout.prefs) {
        return None;
    }
    let hidden = presence_plugins::spotify_hidden(&ctx.layout.prefs);
    let label = if hidden {
        "Show your Spotify activity"
    } else {
        "Hide your Spotify activity"
    };
    Some((
        Icon::Music,
        tr(label),
        hidden,
        Message::StatusPlugins(Event::ToggleSpotify),
    ))
}

/// Better Activities' icons: one for each activity, at most four, with its
/// name; a Hang status has none.
pub fn activity_icons(activities: &[backcord_core::chat::Activity]) -> Vec<(Icon, &str)> {
    use backcord_core::chat::ActivityKind;
    activities
        .iter()
        .filter_map(|activity| {
            let kind = match activity.kind {
                ActivityKind::Playing => 1,
                ActivityKind::Listening => 2,
                ActivityKind::Watching => 3,
                ActivityKind::Streaming => 4,
                ActivityKind::Competing => 5,
                ActivityKind::Hang => return None,
            };
            Some((Icon::activity(kind)?, &*activity.name))
        })
        .take(4)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_long_gap_between_ticks_is_missed_time() {
        let at = 1_000_000;
        assert_eq!(missed_secs(None, at), 0, "the first");
        assert_eq!(missed_secs(Some(at), at + 5_000), 0);
        assert_eq!(missed_secs(Some(at), at + 12_000), 0, "only late");
        assert_eq!(missed_secs(Some(at), at + 3_600_000), 3_595, "asleep");
        assert_eq!(missed_secs(Some(at), at - 9_000), 0, "a clock put back");
    }

    /// What was counted since the day was last kept is kept as BACKCORD
    /// closes, beside the plug-ins' other texts.
    #[test]
    fn the_last_minute_is_kept() {
        let folder = tempfile::tempdir().unwrap();
        let mut wellbeing = Wellbeing::new(None, "2026-12-08");
        wellbeing.sent("2026-12-08");
        let mut running = Running {
            wellbeing: Some(wellbeing),
            ..Running::default()
        };
        assert_eq!(running.take_kept(), None, "nothing since");
        running.counted = Some(folder.path().to_owned());
        layout::store(
            folder.path(),
            "presence_text",
            serde_json::json!({"plex_url": "http://localhost"}),
        );
        let (root, day) = running.take_kept().unwrap();
        keep_day(&root, day);
        assert!(layout::flush(folder.path()));
        let kept = std::fs::read(folder.path().join("layout.json")).unwrap();
        let kept: serde_json::Value = serde_json::from_slice(&kept).unwrap();
        let texts = &kept["presence_text"];
        assert_eq!(texts["plex_url"], "http://localhost");
        let day: Day = serde_json::from_str(texts[WELLBEING_DAY].as_str().unwrap()).unwrap();
        assert_eq!(day.sent, 1);
        assert_eq!(running.take_kept(), None, "once");
    }

    #[test]
    fn steam_follows_discords_statuses() {
        assert_eq!(steam_status("online"), "online");
        assert_eq!(steam_status("idle"), "away");
        assert_eq!(steam_status("dnd"), "invisible");
        assert_eq!(steam_status("invisible"), "invisible");
        assert_eq!(steam_status("offline"), "offline");
    }
}
