//! What the small tools of `settings/pages/small_tools_page.rs` do: Discord
//! Status asks discordstatus.com for Discord's open incidents and says
//! so in the notice over the conversation; World Clock writes the title
//! bar's clock; Voice State Export writes the call to a file as it
//! changes; Copy Spotify Song copies a song and saves its cover; Image
//! Colour Picker reads a point of the viewer's picture.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, PoisonError, mpsc},
    time::Duration,
};

use backcord_core::application::Action;
use backcord_iced_kit::i18n::{t, tr};
use iced::{Subscription, Task};

use crate::app::{App, Message};
use crate::layout::Prefs;
use crate::settings::small_tools_page::{self as plugins, SmallTools};

/// Discord's status page, and its incidents not yet resolved.
pub const STATUS_PAGE: &str = "https://discordstatus.com";
const STATUS_API: &str = "https://discordstatus.com/api/v2/incidents/unresolved.json";
/// How often it's asked, and how soon the first time.
const STATUS_EVERY: Duration = Duration::from_secs(300);
const STATUS_FIRST: Duration = Duration::from_secs(10);
/// What Discord Status's dialog says of the last answer, and where Voice
/// State Export last wrote: for the moment only.
pub const STATUS_SAID: &str = "~status_said";
pub const VOICE_WRITTEN: &str = "~voice_written";
/// Voice State Export's file in the data folder, unless another is set.
pub const VOICE_FILE: &str = "voice-state.json";
/// The most places World Clock shows.
const CLOCK_MOST: usize = 4;

/// One of Discord's incidents, as its status page lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incident {
    pub id: String,
    pub name: String,
    /// `investigating`, `identified`, `monitoring` and the like.
    pub status: String,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Discord Status: time to ask, and what came.
    StatusDue,
    StatusCame(Result<Vec<Incident>, String>),
    /// World Clock's clock moved on.
    ClockTick,
    /// Words to the clipboard.
    Copy(String),
    /// Copy Spotify Song's Save Cover: the cover's address and a name for
    /// its file; where the dialog said to put it; how it went.
    SaveCover(String, String),
    CoverPath(String, Option<PathBuf>),
    CoverSaved(Result<(), String>),
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// Discord Status: asked once, asking now, and the incidents told.
    status_asked: bool,
    status_asking: bool,
    told: Vec<String>,
    /// Voice State Export: the file.
    voice: Option<PathBuf>,
}

/// Image Colour Picker in the viewer: picking, and the colour picked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pick {
    pub on: bool,
    pub picked: Option<[u8; 3]>,
}

fn on(prefs: &Prefs, plugin: SmallTools) -> bool {
    plugins::is_on(prefs, plugin)
}

/// Their clocks, while on: Discord Status's, in the main window of a
/// real account, and World Clock's.
pub fn subscriptions(app: &App) -> Vec<Subscription<Message>> {
    let prefs = &app.layout.prefs;
    let mut subscriptions = Vec::new();
    if on(prefs, SmallTools::DiscordStatus)
        && !app.client.state().preview
        && !crate::chatwin::is_child()
    {
        let every = if app.small_tools.status_asked {
            STATUS_EVERY
        } else {
            STATUS_FIRST
        };
        subscriptions.push(iced::time::every(every).map(|_| Message::SmallTools(Event::StatusDue)));
    }
    // World Clock's line in the title bar, moved on while the window
    // shows, once a minute: in the tray nothing draws it.
    if on(prefs, SmallTools::WorldClock)
        && app.window_shows()
        && !zones(plugins::text_of(prefs, plugins::CLOCK_ZONES)).is_empty()
    {
        subscriptions.push(
            iced::time::every(Duration::from_secs(20))
                .with(minute())
                .filter_map(|(shown, _)| {
                    (minute() != shown).then_some(Message::SmallTools(Event::ClockTick))
                }),
        );
    }
    subscriptions
}

/// The minutes since 1970, which the places' clocks all turn with.
fn minute() -> u64 {
    backcord_core::clock::now_ms() / 60_000
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::StatusDue => {
            if !on(&app.layout.prefs, SmallTools::DiscordStatus) || app.small_tools.status_asking {
                return Task::none();
            }
            app.small_tools.status_asking = true;
            Task::perform(
                async {
                    let body =
                        backcord_core::backcord_discord::plugin_fetch::get(STATUS_API.to_owned())
                            .await?;
                    incidents(&body)
                },
                |came| Message::SmallTools(Event::StatusCame(came)),
            )
        }
        Event::StatusCame(came) => {
            app.small_tools.status_asking = false;
            app.small_tools.status_asked = true;
            let said = match came {
                Ok(open) => {
                    let over = plugins::text_of(&app.layout.prefs, plugins::STATUS_OVER) != "off";
                    let (notice, said) = status_news(&mut app.small_tools.told, &open, over);
                    if let Some(notice) = notice
                        && on(&app.layout.prefs, SmallTools::DiscordStatus)
                    {
                        app.client.dispatch(Action::Notice(notice));
                    }
                    said
                }
                Err(error) => t(error),
            };
            app.layout
                .prefs
                .mp6_text
                .insert(STATUS_SAID.to_owned(), said);
            app.sync()
        }
        Event::ClockTick => Task::none(),
        Event::Copy(words) => iced::clipboard::write(words),
        Event::SaveCover(url, name) => Task::perform(
            async move {
                crate::file_dialog::new()
                    .set_title(tr("Save picture"))
                    .set_file_name(name)
                    .save_file()
                    .await
                    .map(|file| file.path().to_owned())
            },
            move |path| Message::SmallTools(Event::CoverPath(url, path)),
        ),
        Event::CoverPath(url, path) => {
            let Some(path) = path else {
                return Task::none();
            };
            Task::perform(
                async move {
                    let bytes = backcord_core::backcord_discord::plugin_fetch::get(url).await?;
                    backcord_core::saved_files::write(&path, bytes)
                        .map_err(|_| "Could not write the file. Choose another folder.".to_owned())
                },
                |saved| Message::SmallTools(Event::CoverSaved(saved)),
            )
        }
        Event::CoverSaved(saved) => {
            let notice = match saved {
                Ok(()) => tr("Cover saved.").to_owned(),
                Err(error) => t(error),
            };
            app.client.dispatch(Action::Notice(notice));
            app.sync()
        }
    }
}

// Discord Status.

/// The incidents of the status page's answer.
pub fn incidents(body: &[u8]) -> Result<Vec<Incident>, String> {
    let unread = || "discordstatus.com's answer couldn't be read.".to_owned();
    let answer: serde_json::Value = serde_json::from_slice(body).map_err(|_| unread())?;
    let listed = answer["incidents"].as_array().ok_or_else(unread)?;
    Ok(listed
        .iter()
        .filter_map(|incident| {
            let words = |key: &str| incident[key].as_str().unwrap_or_default().to_owned();
            Some(Incident {
                id: incident["id"].as_str()?.to_owned(),
                name: words("name"),
                status: words("status"),
            })
        })
        .collect())
}

/// An incident's status in words.
fn status_words(status: &str) -> &'static str {
    match status {
        "investigating" => "being looked into",
        "identified" => "cause found",
        "monitoring" => "fixed, being watched",
        "resolved" | "postmortem" => "over",
        _ => "open",
    }
}

/// What to say of the incidents `open` now: a notice for those not in
/// `told`, or, with `over`, for the last of them ending; and the dialog's
/// line. `told` becomes the open ones.
pub fn status_news(
    told: &mut Vec<String>,
    open: &[Incident],
    over: bool,
) -> (Option<String>, String) {
    let line =
        |incident: &Incident| format!("{} ({})", incident.name, tr(status_words(&incident.status)));
    let new: Vec<String> = open
        .iter()
        .filter(|incident| !told.contains(&incident.id))
        .map(line)
        .collect();
    let ended = !told.is_empty() && open.is_empty();
    *told = open.iter().map(|incident| incident.id.clone()).collect();
    let notice = if !new.is_empty() {
        Some(t(format!("Discord is having problems: {}", new.join("; "))))
    } else if ended && over {
        Some(tr("Discord's problems are over.").to_owned())
    } else {
        None
    };
    let said = if open.is_empty() {
        tr("Discord reports no problems.").to_owned()
    } else {
        open.iter().map(line).collect::<Vec<_>>().join("\n")
    };
    (notice, said)
}

// World Clock.

/// Hours from UTC as written (`+1`, `-5:30`, `UTC+2`), in minutes.
fn offset(written: &str) -> Option<i32> {
    let written = written
        .strip_prefix("UTC")
        .or_else(|| written.strip_prefix("GMT"))
        .unwrap_or(written);
    let (sign, rest) = match written.as_bytes().first()? {
        b'-' => (-1, &written[1..]),
        b'+' => (1, &written[1..]),
        _ => (1, written),
    };
    let (hours, minutes) = rest.split_once(':').unwrap_or((rest, "0"));
    let hours: i32 = hours.parse().ok()?;
    let minutes: i32 = minutes.parse().ok()?;
    ((0..=14).contains(&hours) && (0..60).contains(&minutes)).then(|| sign * (hours * 60 + minutes))
}

/// World Clock's places as written: each a name and its offset from UTC,
/// in minutes. A place whose offset can't be read is left out.
pub fn zones(written: &str) -> Vec<(&str, i32)> {
    written
        .split([',', ';', '\n'])
        .filter_map(|place| {
            let (name, hours) = place.trim().rsplit_once(char::is_whitespace)?;
            let name = name.trim();
            (!name.is_empty()).then_some((name, offset(hours)?))
        })
        .collect()
}

/// The places' times at `now` (Unix milliseconds), in a line.
pub fn clock_line(written: &str, now: u64, twelve_hour: bool) -> Option<String> {
    let places: Vec<String> = zones(written)
        .into_iter()
        .take(CLOCK_MOST)
        .map(|(name, offset)| {
            format!(
                "{name} {}",
                crate::user_colors::local_time(now, offset, twelve_hour)
            )
        })
        .collect();
    (!places.is_empty()).then(|| places.join("  ·  "))
}

/// The title bar's clock, while World Clock is on and has places.
pub fn clock(prefs: &Prefs) -> Option<String> {
    on(prefs, SmallTools::WorldClock)
        .then(|| {
            clock_line(
                plugins::text_of(prefs, plugins::CLOCK_ZONES),
                backcord_core::clock::now_ms(),
                prefs.twelve_hour_clock,
            )
        })
        .flatten()
}

// Voice State Export.

/// The call as the file says it. Who speaks is read as it is now: the lights
/// that turn are written by [`voice_turned`], with nothing told to the
/// window.
fn voice_said(voice: &backcord_core::voice::State) -> serde_json::Value {
    let people: Vec<serde_json::Value> = voice
        .participants
        .iter()
        .map(|person| {
            serde_json::json!({
                "id": person.person,
                "name": person.user,
                "local": person.local,
                "speaking": person.speaking.now() && person.connected,
                "muted": person.muted,
                "deafened": person.deafened,
                "streaming": person.streaming,
                "camera": person.video.is_some(),
                "avatar": person.avatar,
            })
        })
        .collect();
    serde_json::json!({
        "connected": voice.active(),
        "channel_id": voice.room,
        "channel": voice.name,
        "muted": voice.muted,
        "deafened": voice.deafened,
        "participants": people,
    })
}

/// Where the file goes: what's set, else the data folder's.
pub fn voice_path(prefs: &Prefs, root: &Path) -> PathBuf {
    let set = plugins::text_of(prefs, plugins::VOICE_PATH).trim();
    if set.is_empty() {
        root.join(VOICE_FILE)
    } else {
        PathBuf::from(set)
    }
}

/// Writes `bytes` whole: beside the file, then in its place, so a reader
/// never finds half of it, and a full disk leaves the one that was there.
pub(crate) fn write_whole(path: &Path, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    backcord_core::backcord_discord::kept_file::replace(path, bytes)
}

/// What Voice State Export's files are to say, by file: only the last of
/// each, however far behind a slow disk is.
static VOICE_WAITING: Mutex<BTreeMap<PathBuf, String>> = Mutex::new(BTreeMap::new());
/// The last file that couldn't be written, and why, for its card.
static VOICE_FAILED: Mutex<Option<(PathBuf, String)>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Told when a file couldn't be written, or is again: the thread that writes
/// them finds out after the window last looked ([`voice_sync`]).
static VOICE_TELL: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);

/// Has `tell` hear when what [`voice_sync`] says of the file changed.
pub fn on_voice_failed(tell: impl Fn() + Send + 'static) {
    *lock(&VOICE_TELL) = Some(Box::new(tell));
}

/// Writes what waits, one thread at a time, so an older one never lands last.
fn write_voice() {
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = lock(&WRITING);
    let waiting = std::mem::take(&mut *lock(&VOICE_WAITING));
    let before = lock(&VOICE_FAILED).clone();
    for (path, json) in waiting {
        let written = write_whole(&path, json);
        let mut failed = lock(&VOICE_FAILED);
        match written {
            Err(error) => *failed = Some((path, error.to_string())),
            Ok(()) if failed.as_ref().is_some_and(|(at, _)| *at == path) => *failed = None,
            Ok(()) => {}
        }
    }
    let changed = *lock(&VOICE_FAILED) != before;
    if changed && let Some(tell) = &*lock(&VOICE_TELL) {
        tell();
    }
}

/// Has `json` written to `path` on a thread of its own: it changes each time
/// someone in the call speaks, and the folder chosen may be a slow disk's or a
/// network's. The tests' are written at once.
fn write_voice_soon(path: &Path, json: String) {
    static WRITER: OnceLock<Option<mpsc::Sender<()>>> = OnceLock::new();
    lock(&VOICE_WAITING).insert(path.to_owned(), json);
    if cfg!(test) {
        return write_voice();
    }
    let writer = WRITER.get_or_init(|| {
        let (sender, asked) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("backcord-voice-export".into())
            .spawn(move || {
                while asked.recv().is_ok() {
                    write_voice();
                }
            });
        spawned.is_ok().then_some(sender)
    });
    if !writer
        .as_ref()
        .is_some_and(|writer| writer.send(()).is_ok())
    {
        write_voice();
    }
}

/// A file Voice State Export writes.
struct Export {
    path: PathBuf,
    /// The call as it was last written there.
    said: serde_json::Value,
    written: String,
    /// The light of each of its people, in its order, and whether they're
    /// connected.
    lights: Vec<(backcord_core::voice::Light, bool)>,
}

/// The files Voice State Export writes. Whatever writes one holds it from
/// reading the call to handing over the words, so an older one never goes
/// last.
static EXPORTED: Mutex<Vec<Export>> = Mutex::new(Vec::new());

/// What the file says once no call is on.
fn no_call() -> String {
    voice_said(&Default::default()).to_string()
}

/// The file at `path` isn't written any more: it's left saying so.
fn left(path: &Path) {
    let mut exported = lock(&EXPORTED);
    exported.retain(|export| export.path != path);
    write_voice_soon(path, no_call());
}

/// Someone in the call began to speak, or stopped: the files say so, at
/// once and whether or not the window shows, without a view built for it.
pub fn voice_turned() {
    for export in lock(&EXPORTED).iter_mut() {
        let people = export.said["participants"].as_array_mut();
        for (person, (light, connected)) in people.into_iter().flatten().zip(&export.lights) {
            person["speaking"] = (light.now() && *connected).into();
        }
        let json = export.said.to_string();
        if json != export.written {
            write_voice_soon(&export.path, json.clone());
            export.written = json;
        }
    }
}

/// BACKCORD ends, and its call with it: Voice State Export's files don't go
/// on saying one is on.
pub fn voice_ended() {
    for export in std::mem::take(&mut *lock(&EXPORTED)) {
        lock(&VOICE_WAITING).insert(export.path, no_call());
    }
    // Here, as nothing waits for the thread once BACKCORD ends: with none
    // exported now too, as one just turned off may still be waiting.
    write_voice();
}

/// Has `json` wait for `path` as while the thread is behind, for the tests.
#[cfg(test)]
pub fn voice_waits(path: &Path, json: &str) {
    lock(&VOICE_WAITING).insert(path.to_owned(), json.to_owned());
}

/// After each change: writes the call again when what the file says of it
/// changed, in the main window; who speaks, [`voice_turned`] writes. Turned
/// off, or set to another file, the one before is left saying no call is on.
pub fn voice_sync(app: &mut App) {
    if crate::chatwin::is_child() {
        return;
    }
    if !on(&app.layout.prefs, SmallTools::VoiceExport) {
        if let Some(path) = app.small_tools.voice.take() {
            left(&path);
        }
        return;
    }
    let path = voice_path(&app.layout.prefs, app.client.root());
    // Where it's written, or why it couldn't be the last time.
    let shown = match &*lock(&VOICE_FAILED) {
        Some((at, error)) if *at == path => format!("{}: {error}", path.display()),
        _ => path.display().to_string(),
    };
    if plugins::text_of(&app.layout.prefs, VOICE_WRITTEN) != shown {
        app.layout
            .prefs
            .mp6_text
            .insert(VOICE_WRITTEN.to_owned(), shown);
    }
    if app.small_tools.voice.as_ref() != Some(&path)
        && let Some(before) = app.small_tools.voice.replace(path.clone())
    {
        left(&before);
    }
    let voice = &app.client.state().voice;
    let mut exported = lock(&EXPORTED);
    let said = voice_said(voice);
    let written = said.to_string();
    let lights = voice
        .participants
        .iter()
        .map(|person| (person.speaking.clone(), person.connected))
        .collect();
    let export = Export {
        path,
        said,
        written,
        lights,
    };
    match exported.iter_mut().find(|one| one.path == export.path) {
        Some(before) => {
            if before.written != export.written {
                write_voice_soon(&export.path, export.written.clone());
            }
            *before = export;
        }
        None => {
            write_voice_soon(&export.path, export.written.clone());
            exported.push(export);
        }
    }
}

// Copy Spotify Song.

/// A Spotify song on a profile's card: its artist and title, its page,
/// and its cover at 640 px with a name for its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Song {
    pub words: String,
    pub link: Option<String>,
    pub cover: Option<(String, String)>,
}

/// Spotify's covers: their address, and the sizes' marks in it (640, 300
/// and 64 px).
const COVERS: &str = "https://i.scdn.co/image/";
const COVER_640: &str = "ab67616d0000b273";
const COVER_SMALLER: [&str; 2] = ["ab67616d00001e02", "ab67616d00004851"];

/// A Spotify cover's address at 640 px, whatever size `url` asks for; none
/// for another picture.
pub fn cover_640(url: &str) -> Option<String> {
    let id = url.strip_prefix(COVERS)?;
    let smaller = COVER_SMALLER.iter().find_map(|mark| id.strip_prefix(mark));
    Some(match smaller {
        Some(cover) => format!("{COVERS}{COVER_640}{cover}"),
        None => url.to_owned(),
    })
}

/// A name for a file from `words`: without what a file's name can't hold.
fn file_safe(words: &str) -> String {
    let words: String = words.chars().take(120).collect();
    backcord_core::saved_files::safe_name(&words, "cover")
}

/// The song of `activity`'s card, with Copy Spotify Song on and the
/// activity Spotify's.
pub fn song(prefs: &Prefs, activity: &crate::profile::look::ActivityLook) -> Option<Song> {
    if !on(prefs, SmallTools::SpotifyCopy) {
        return None;
    }
    let cover = activity.large.as_deref().and_then(cover_640);
    let link = activity
        .link
        .clone()
        .filter(|link| link.starts_with("https://open.spotify.com/"));
    if cover.is_none() && link.is_none() {
        return None;
    }
    let artist = activity
        .details
        .strip_prefix("by ")
        .unwrap_or(&activity.details);
    let words = if artist.is_empty() {
        activity.name.clone()
    } else {
        format!("{artist} - {}", activity.name)
    };
    let cover = cover.map(|cover| (cover, format!("{}.jpg", file_safe(&words))));
    Some(Song { words, link, cover })
}

// Image Colour Picker.

/// Whether the viewer has its eyedropper.
pub fn picker(prefs: &Prefs) -> bool {
    on(prefs, SmallTools::ColourPicker)
}

/// The colour of `picture` at the point `across` and `down` of it, each
/// from 0 to 1; none outside it.
pub fn colour_at(
    picture: &backcord_core::chat::Picture,
    across: f32,
    down: f32,
) -> Option<[u8; 3]> {
    let order = crate::pictures::byte_order(picture);
    let pixel = pixel_at(&picture.rgba, (picture.width, picture.height), across, down)?;
    crate::pictures::colour_of(pixel, order)
}

/// As [`colour_at`], of the frame a moving picture shows.
pub fn frame_colour_at(
    frame: &iced::advanced::image::Handle,
    across: f32,
    down: f32,
) -> Option<[u8; 3]> {
    let iced::advanced::image::Handle::Rgba {
        width,
        height,
        pixels,
        ..
    } = frame
    else {
        return None;
    };
    let pixel = pixel_at(pixels, (*width, *height), across, down)?;
    crate::pictures::colour_of(pixel, crate::pictures::frame_order())
}

/// The four bytes at a point of `pixels`, `width` by `height`.
fn pixel_at(pixels: &[u8], (width, height): (u32, u32), across: f32, down: f32) -> Option<&[u8]> {
    if !(0.0..1.0).contains(&across) || !(0.0..1.0).contains(&down) {
        return None;
    }
    let x = (across * width as f32) as usize;
    let y = (down * height as f32) as usize;
    let at = (y * width as usize + x) * 4;
    pixels.get(at..at + 4)
}

/// A colour's code, as CSS writes it.
pub fn hex(colour: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", colour[0], colour[1], colour[2])
}

/// Pick Colour in a picture's menu, with the plugin on.
pub fn pick_row(prefs: &Prefs, rows: &mut Vec<crate::menus::MenuRow>, index: usize, video: bool) {
    if picker(prefs) && !video {
        rows.push(
            crate::menus::MenuRow::new(
                crate::menus::MenuAct::SmallToolsPickColour,
                tr("Pick Colour"),
                crate::pictures::Icon::Eyedropper,
            )
            .key(index.to_string()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incidents_are_read_and_told_once() {
        let body = br#"{"page":{"id":"x"},"incidents":[
            {"id":"a1","name":"API errors","status":"investigating","impact":"major"},
            {"name":"no id"}]}"#;
        let open = incidents(body).expect("read");
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].name, "API errors");
        assert!(incidents(b"<html>").is_err());
        assert!(incidents(b"{}").is_err());

        let mut told = Vec::new();
        let (notice, said) = status_news(&mut told, &open, true);
        assert_eq!(
            notice.as_deref(),
            Some("Discord is having problems: API errors (being looked into)")
        );
        assert_eq!(said, "API errors (being looked into)");
        // Asked again, the same incident isn't told twice.
        assert_eq!(status_news(&mut told, &open, true).0, None);
        // Over: told once, unless that's off.
        let (notice, said) = status_news(&mut told, &[], true);
        assert_eq!(notice.as_deref(), Some("Discord's problems are over."));
        assert_eq!(said, "Discord reports no problems.");
        assert_eq!(status_news(&mut told, &[], true).0, None);
        let mut told = vec!["a1".to_owned()];
        assert_eq!(status_news(&mut told, &[], false).0, None);
    }

    #[test]
    fn the_clock_reads_names_and_offsets() {
        assert_eq!(
            zones("Rome +1, New York -5;Delhi UTC+5:30\nnowhere, Mars +40, +2"),
            [("Rome", 60), ("New York", -300), ("Delhi", 330)]
        );
        assert!(zones("Rome +99999999, Oslo +-5, Bonn +1:-30").is_empty());
        assert_eq!(
            clock_line("Rome +1, Tokyo +9", 0, false).as_deref(),
            Some("Rome 01:00  ·  Tokyo 09:00")
        );
        assert_eq!(
            clock_line("a 1,b 2,c 3,d 4,e 5", 0, false).map(|line| line.matches('·').count()),
            Some(3)
        );
        assert_eq!(clock_line("", 0, false), None);
    }

    #[test]
    fn a_cover_is_asked_at_640_px() {
        assert_eq!(
            cover_640("https://i.scdn.co/image/ab67616d00004851abc").as_deref(),
            Some("https://i.scdn.co/image/ab67616d0000b273abc")
        );
        assert_eq!(
            cover_640("https://i.scdn.co/image/ab67616d0000b273abc").as_deref(),
            Some("https://i.scdn.co/image/ab67616d0000b273abc")
        );
        assert_eq!(
            cover_640("https://cdn.discordapp.com/app-assets/1/2.png"),
            None
        );
        assert_eq!(file_safe("AC/DC - Who?"), "AC_DC - Who_");
        assert_eq!(file_safe("..."), "cover");
    }

    #[test]
    fn a_point_of_a_picture_gives_its_colour() {
        use backcord_core::chat::{Picture, Pixels};
        // Two pixels across, one down: red, then blue.
        let picture = Picture {
            width: 2,
            height: 1,
            rgba: Pixels::new(2, 1, vec![255, 0, 0, 255, 0, 16, 255, 255]),
            ..Default::default()
        };
        assert_eq!(colour_at(&picture, 0.2, 0.5), Some([255, 0, 0]));
        assert_eq!(colour_at(&picture, 0.8, 0.5), Some([0, 16, 255]));
        assert_eq!(colour_at(&picture, 1.2, 0.5), None);
        assert_eq!(colour_at(&picture, 0.5, -0.1), None);
        assert_eq!(hex([0, 16, 255]), "#0010FF");
        // As the CPU draws them: blue first, darkened by what shows through.
        use backcord_core::dominant_colour::Order;
        let colour = |pixel: [u8; 4]| crate::pictures::colour_of(&pixel, Order::Bgra);
        assert_eq!(colour([255, 16, 0, 255]), Some([0, 16, 255]));
        assert_eq!(colour([0, 0, 128, 128]), Some([255, 0, 0]));
    }

    #[test]
    fn the_call_is_written_as_json() {
        let json: serde_json::Value = serde_json::from_str(&no_call()).expect("json");
        assert_eq!(json["connected"], false);
        assert_eq!(json["participants"], serde_json::json!([]));
    }
}
