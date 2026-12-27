//! What the plug-ins of `settings/pages/reply_extras_page.rs` do. Reply with
//! Quote replies with the selected piece of a message quoted; Text to
//! Speech File says what's written after `/wav` into a .wav file staged
//! in the composer; GIF Frame Viewer steps through a GIF's frames in a
//! dialog and saves one as a PNG.

use std::{path::PathBuf, sync::Arc};

use backcord_core::{application::Action, chat::ChatMessage};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Task,
    keyboard::key,
    widget::{container, image::Handle, text},
};

use crate::{
    app::{App, Message},
    composer::Writing,
    controls::{self, Kind, action},
    ctx::Ctx,
    dialog::buttons,
    layout::Prefs,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::reply_extras_page::{self as plugins, ReplyExtras},
};

/// The rows' keys, as `MenuAct::ReplyExtras` carries them; GIF Frame Viewer's is
/// followed by the attachment's place.
const QUOTE: &str = "quote";
const FRAMES: &str = "frames:";
pub const GAME: &str = "game";
/// Text to Speech File's commands, before the text.
pub const SPEECH: [&str; 2] = ["/wav", "/ttsfile"];
/// The largest GIF the viewer takes, and the most frames it counts.
const GIF_LIMIT: usize = 25 * 1024 * 1024;
const GIF_FRAMES: usize = 5000;
/// The frame viewer's dialog and the most room its picture takes.
const WIDTH: f32 = 600.0;
const SHOWN: (f32, f32) = (560.0, 380.0);

#[derive(Clone, Debug)]
pub enum Event {
    /// Text to Speech File's file was made, or why not: the room it was asked
    /// in, and what was written there.
    Spoken(String, String, Result<PathBuf, String>),
    /// GIF Frame Viewer: the GIF came with its frames counted and its
    /// first one; a step by so many, or to one; that frame came; Save
    /// This Frame, where its dialog said to put that opening's frame, and
    /// how it went.
    Gif(u64, Result<Gif, String>),
    FrameStep(isize),
    FrameTo(usize),
    Frame(u64, usize, Result<Frame, String>),
    FrameSave,
    FramePath(u64, usize, Option<PathBuf>),
    FrameSaved(Result<(), String>),
    /// Mermaid Diagrams: a diagram's picture came, by its key and address
    /// (`mermaid.rs`).
    Diagram(u64, String, Result<Frame, String>),
    /// Game Mentions' search and profile (`game_mentions.rs`).
    Game(crate::game_mentions::Event),
    /// Saved Groups' copies (`saved_groups.rs`).
    Group(crate::saved_groups::Event),
    /// The dialog closes.
    Close,
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// GIF Frame Viewer's dialog, and how many it opened.
    pub frames: Option<Frames>,
    opened: u64,
    /// Game Mentions' dialog (`game_mentions.rs`).
    pub game: Option<crate::game_mentions::Dialog>,
    /// Saved Groups' dialog: the copy open (`saved_groups.rs`).
    pub group: Option<crate::saved_groups::Key>,
}

impl State {
    /// The account was left: its GIF, its search or its saved group closes.
    pub(crate) fn account_left(&mut self) {
        let Self {
            frames,
            game,
            group,
            // Counts on, so a late answer isn't taken for the next one's.
            opened: _,
        } = self;
        *frames = None;
        *game = None;
        *group = None;
    }
}

/// A GIF as it came: its bytes and how many frames it has.
#[derive(Clone)]
pub struct Gif {
    bytes: Arc<[u8]>,
    count: usize,
    first: Frame,
}

impl std::fmt::Debug for Gif {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "Gif({} frames)", self.count)
    }
}

/// One frame, as RGBA.
#[derive(Clone)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "Frame({}x{})", self.width, self.height)
    }
}

/// GIF Frame Viewer's dialog: the GIF, the frame shown and the one asked
/// for. Only the frame shown is kept decoded.
pub struct Frames {
    /// The file's name, without its ending.
    name: String,
    bytes: Option<Arc<[u8]>>,
    pub count: usize,
    pub index: usize,
    shown: Option<(Handle, u32, u32)>,
    pub error: Option<String>,
    /// Which opening it is, so a late answer for another is dropped.
    opening: u64,
}

fn on(prefs: &Prefs, plugin: ReplyExtras) -> bool {
    plugins::is_on(prefs, plugin)
}

fn message(event: Event) -> Message {
    Message::ReplyExtras(event)
}

fn row(key: String, label: &'static str, icon: Icon) -> MenuRow {
    MenuRow {
        key,
        ..MenuRow::new(MenuAct::ReplyExtras, tr(label), icon)
    }
}

// ---------------------------------------------------------------------------
// Menus

/// Reply with Quote's row in `message`'s menu: while some of its text,
/// and only its, is selected.
pub fn message_rows(app: &App, message: &ChatMessage) -> Vec<MenuRow> {
    let mut rows = Vec::new();
    if on(&app.layout.prefs, ReplyExtras::ReplyQuote)
        && message.can_reply
        && app.client.state().can_write()
        && crate::timeline::selection::selected_in(app, &message.item).is_some()
    {
        rows.push(row(QUOTE.to_owned(), "Reply with Quote", Icon::Reply));
    }
    rows
}

/// GIF Frame Viewer's row in the menu of the message `item`'s attachment
/// `index`, when it's a GIF.
pub fn media_row(app: &App, rows: &mut Vec<MenuRow>, item: &str, index: usize) {
    if !on(&app.layout.prefs, ReplyExtras::GifFrames) {
        return;
    }
    let gif = app
        .client
        .state()
        .message(item)
        .and_then(|message| message.attachments.get(index))
        .and_then(gif_of);
    if gif.is_some() {
        rows.push(row(
            format!("{FRAMES}{index}"),
            "View Frame by Frame",
            Icon::Gif,
        ));
    }
}

/// A row of theirs was chosen, for the message `item` if it's a message's.
pub fn menu_act(
    app: &mut App,
    key: &str,
    item: Option<String>,
    focus: Task<Message>,
) -> Task<Message> {
    if key == GAME {
        return crate::game_mentions::update(app, crate::game_mentions::Event::Search);
    }
    let Some(item) = item else {
        return focus;
    };
    if key == QUOTE {
        return reply_quoting(app, item, focus);
    }
    if let Some(index) = key
        .strip_prefix(FRAMES)
        .and_then(|index| index.parse().ok())
    {
        return open_frames(app, &item, index);
    }
    focus
}

// ---------------------------------------------------------------------------
// Reply with Quote

/// `selected` as a quote: each line after "> ", then a line to write on.
pub fn quoted(selected: &str) -> String {
    let mut out = String::new();
    for line in selected.trim().lines() {
        out.push_str("> ");
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

/// A reply to `item` that starts with what's selected of it, quoted, before
/// anything already written.
fn reply_quoting(app: &mut App, item: String, focus: Task<Message>) -> Task<Message> {
    let Some(selected) = crate::timeline::selection::selected_in(app, &item) else {
        return focus;
    };
    app.timeline.selection = None;
    app.client.dispatch(Action::Reply(item));
    let sync = app.sync();
    let quote = quoted(&selected);
    let written = app.composer.draft.text();
    let caret = if written.trim().is_empty() {
        quote.len()
    } else {
        quote.len() + written.len()
    };
    crate::composer::replace_text(app, Writing::Draft, format!("{quote}{written}"), caret);
    Task::batch([
        sync,
        iced::widget::operation::focus(crate::composer::COMPOSER),
    ])
}

// ---------------------------------------------------------------------------
// Text to Speech File

/// The text after Text to Speech File's command, when `written` starts
/// with it: empty when nothing follows.
pub fn speech_text(written: &str) -> Option<&str> {
    let written = written.trim();
    SPEECH.iter().find_map(|command| {
        let head = written.get(..command.len())?;
        let rest = &written[command.len()..];
        (head.eq_ignore_ascii_case(command)
            && (rest.is_empty() || rest.starts_with(char::is_whitespace)))
        .then(|| rest.trim())
    })
}

/// Text to Speech File, at Enter in the composer: its command's text is
/// said into a file, which is staged when it's made. None for anything
/// else written, which goes as ever.
pub fn speech(app: &mut App, written: &str) -> Option<Task<Message>> {
    if !on(&app.layout.prefs, ReplyExtras::SpeechFile) {
        return None;
    }
    let said = speech_text(written)?.to_owned();
    if said.is_empty() {
        app.client.dispatch(Action::Notice(
            tr("Write what to say after /wav.").to_owned(),
        ));
        return Some(app.sync());
    }
    let voice = plugins::text_of(&app.layout.prefs, plugins::SPEECH_VOICE)
        .trim()
        .to_owned();
    let room = app.client.state().selected.clone().unwrap_or_default();
    let written = written.to_owned();
    crate::composer::replace_text(app, Writing::Draft, String::new(), 0);
    Some(Task::perform(
        async move {
            tokio::task::spawn_blocking(move || speech_file(&said, &voice))
                .await
                .unwrap_or_else(|_| Err("The voice stopped before it finished.".to_owned()))
        },
        move |made| message(Event::Spoken(room, written, made)),
    ))
}

/// `said` as a new .wav file in the system's temporary folder.
fn speech_file(said: &str, voice: &str) -> Result<PathBuf, String> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let folder = std::env::temp_dir().join("backcord-speech");
    std::fs::create_dir_all(&folder).map_err(|_| "Could not make the voice's file.".to_owned())?;
    let path = folder.join(format!("speech-{stamp}.wav"));
    speak_into(said, voice, &path)?;
    match std::fs::metadata(&path) {
        Ok(file) if file.len() > 44 => Ok(path),
        _ => Err("The voice made no sound.".to_owned()),
    }
}

/// Windows' speech writes the file through PowerShell, the 32-bit one when
/// there is one, which sees the 32-bit voices too; the text and the voice
/// go in the environment, never in the script.
#[cfg(windows)]
fn speak_into(said: &str, voice: &str, path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    /// CREATE_NO_WINDOW: no console flashes up.
    const NO_WINDOW: u32 = 0x0800_0000;
    let script = "$ErrorActionPreference = 'Stop'; \
         Add-Type -AssemblyName System.Speech; \
         $voice = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
         if ($env:BACKCORD_SAY_VOICE) { $voice.SelectVoice($env:BACKCORD_SAY_VOICE) }; \
         $voice.SetOutputToWaveFile($env:BACKCORD_SAY_FILE); \
         $voice.Speak($env:BACKCORD_SAY); \
         $voice.Dispose()";
    let made = std::process::Command::new(backcord_core::system_program::powershell_32())
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("BACKCORD_SAY", said)
        .env("BACKCORD_SAY_VOICE", voice)
        .env("BACKCORD_SAY_FILE", path)
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|_| "Could not start Windows' speech.".to_owned())?;
    if made.status.success() {
        Ok(())
    } else if voice.is_empty() {
        Err("Windows' speech couldn't say it.".to_owned())
    } else {
        Err("Windows' speech couldn't say it. Check the voice's name.".to_owned())
    }
}

/// Elsewhere espeak-ng writes it, or espeak, the text going in on its
/// input.
#[cfg(not(windows))]
fn speak_into(said: &str, voice: &str, path: &std::path::Path) -> Result<(), String> {
    use std::io::Write;
    for program in ["espeak-ng", "espeak"] {
        let mut command = std::process::Command::new(program);
        if !voice.is_empty() {
            command.arg("-v").arg(voice);
        }
        let started = command
            .arg("-w")
            .arg(path)
            .arg("--stdin")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        let Ok(mut child) = started else {
            continue;
        };
        if let Some(mut input) = child.stdin.take()
            && input.write_all(said.as_bytes()).is_err()
        {
            return Err("espeak-ng couldn't say it.".to_owned());
        }
        return match child.wait() {
            Ok(status) if status.success() => Ok(()),
            _ if voice.is_empty() => Err("espeak-ng couldn't say it.".to_owned()),
            _ => Err("espeak-ng couldn't say it. Check the voice's name.".to_owned()),
        };
    }
    Err("No voice here: install espeak-ng.".to_owned())
}

// ---------------------------------------------------------------------------
// GIF Frame Viewer

/// The address of `attachment`'s .gif, and its name without the ending:
/// an attached .gif, or a linked GIF's own file.
fn gif_of(attachment: &backcord_core::chat::Attachment) -> Option<(String, String)> {
    let is_gif = |address: &str| {
        let path = address.split(['?', '#']).next().unwrap_or(address);
        // Bytes, as an address can end inside a letter of more than one.
        path.len() >= 4 && path.as_bytes()[path.len() - 4..].eq_ignore_ascii_case(b".gif")
    };
    let address = attachment
        .gif
        .as_ref()
        .map(|gif| gif.gif_src.as_str())
        .filter(|address| is_gif(address))
        .or_else(|| attachment.url.as_deref().filter(|address| is_gif(address)))
        .filter(|address| address.starts_with("https://"))?;
    let name = attachment
        .name
        .rsplit_once('.')
        .map_or(attachment.name.as_str(), |(name, _)| name);
    let name = if name.trim().is_empty() { "gif" } else { name };
    Some((address.to_owned(), name.to_owned()))
}

/// The dialog opens on the message `item`'s attachment `index`, whose GIF is
/// asked for with nothing of the account.
fn open_frames(app: &mut App, item: &str, index: usize) -> Task<Message> {
    let Some((address, name)) = app
        .client
        .state()
        .message(item)
        .and_then(|message| message.attachments.get(index))
        .and_then(gif_of)
    else {
        return Task::none();
    };
    let opening = open_empty(app, &name);
    Task::batch([
        iced::widget::operation::focus(crate::app::NOBODY),
        Task::perform(
            async move {
                let bytes =
                    backcord_core::backcord_discord::plugin_fetch::get_up_to(address, GIF_LIMIT)
                        .await?;
                tokio::task::spawn_blocking(move || read_gif(bytes.into()))
                    .await
                    .unwrap_or_else(|_| Err(UNREAD.to_owned()))
            },
            move |came| message(Event::Gif(opening, came)),
        ),
    ])
}

/// The dialog open on a GIF called `name` that hasn't come yet: which
/// opening it is.
pub fn open_empty(app: &mut App, name: &str) -> u64 {
    app.reply_extras.opened += 1;
    let opening = app.reply_extras.opened;
    app.reply_extras.frames = Some(Frames {
        name: name.to_owned(),
        bytes: None,
        count: 0,
        index: 0,
        shown: None,
        error: None,
        opening,
    });
    opening
}

const UNREAD: &str = "This GIF couldn't be read.";
/// The largest side, and the most pixels, of a GIF that's read, as for the
/// GIFs in messages.
const GIF_SIDE: u32 = 8192;
const GIF_PIXELS: u64 = 4096 * 4096;

fn gif_frames(bytes: &[u8]) -> Result<image::Frames<'_>, String> {
    use image::{AnimationDecoder, ImageDecoder};
    let read = || {
        let mut decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).ok()?;
        // Each frame is drawn at the full size, and a tiny file can claim a
        // huge one.
        let (width, height) = decoder.dimensions();
        if width > GIF_SIDE
            || height > GIF_SIDE
            || u64::from(width) * u64::from(height) > GIF_PIXELS
        {
            return None;
        }
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(GIF_SIDE);
        limits.max_image_height = Some(GIF_SIDE);
        limits.max_alloc = Some(256 * 1024 * 1024);
        decoder.set_limits(limits).ok()?;
        Some(decoder.into_frames())
    };
    read().ok_or_else(|| UNREAD.to_owned())
}

fn frame_of(frame: image::Frame) -> Frame {
    let buffer = frame.into_buffer();
    Frame {
        width: buffer.width(),
        height: buffer.height(),
        rgba: buffer.into_raw(),
    }
}

/// A GIF's frames counted, and its first.
pub fn read_gif(bytes: Arc<[u8]>) -> Result<Gif, String> {
    let mut frames = gif_frames(&bytes)?;
    let first = frames
        .next()
        .and_then(Result::ok)
        .map(frame_of)
        .ok_or_else(|| UNREAD.to_owned())?;
    // A frame that can't be read ends the GIF there.
    let count = 1 + frames
        .take(GIF_FRAMES - 1)
        .take_while(Result::is_ok)
        .count();
    Ok(Gif {
        bytes,
        count,
        first,
    })
}

/// A GIF's frame `index`, drawn over those before it as the GIF says.
pub fn read_frame(bytes: &[u8], index: usize) -> Result<Frame, String> {
    gif_frames(bytes)?
        .nth(index)
        .and_then(Result::ok)
        .map(frame_of)
        .ok_or_else(|| UNREAD.to_owned())
}

fn png(frame: &Frame) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(
            &frame.rgba,
            frame.width,
            frame.height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|_| "Could not make the picture.".to_owned())?;
    Ok(out)
}

impl Frames {
    fn show(&mut self, index: usize, frame: Frame) {
        self.index = index;
        self.shown = Some((
            crate::paint::straight_handle(frame.width, frame.height, frame.rgba),
            frame.width,
            frame.height,
        ));
    }
}

/// The frame `index` of the open GIF is asked for.
fn ask_frame(app: &mut App, index: usize) -> Task<Message> {
    let Some(frames) = &mut app.reply_extras.frames else {
        return Task::none();
    };
    let Some(bytes) = frames.bytes.clone() else {
        return Task::none();
    };
    if index >= frames.count || index == frames.index {
        return Task::none();
    }
    // The count moves at once; the picture follows.
    frames.index = index;
    let opening = frames.opening;
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || read_frame(&bytes, index))
                .await
                .unwrap_or_else(|_| Err(UNREAD.to_owned()))
        },
        move |came| message(Event::Frame(opening, index, came)),
    )
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Spoken(room, written, made) => {
            match made {
                Ok(path) => app.client.dispatch(Action::StageIn {
                    room,
                    paths: vec![path],
                }),
                Err(error) => {
                    // What was to be said comes back, unless something else
                    // was written there since.
                    let state = app.client.state();
                    let empty = state.draft_in(&room).trim().is_empty();
                    // With a command being written there, the composer is its
                    // option's: the text waits as the draft behind it.
                    if empty
                        && state.selected.as_deref() == Some(room.as_str())
                        && state.command_draft().is_none()
                    {
                        let caret = written.len();
                        crate::composer::replace_text(app, Writing::Draft, written, caret);
                    } else if empty {
                        app.client.dispatch(Action::KeepDraft {
                            room,
                            body: written,
                        });
                    }
                    app.client.dispatch(Action::Notice(t(error)));
                }
            }
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::Gif(opening, came) => {
            let Some(frames) = app
                .reply_extras
                .frames
                .as_mut()
                .filter(|frames| frames.opening == opening)
            else {
                return Task::none();
            };
            match came {
                Ok(gif) => {
                    frames.bytes = Some(gif.bytes);
                    frames.count = gif.count;
                    frames.show(0, gif.first);
                }
                Err(error) => frames.error = Some(error),
            }
            Task::none()
        }
        Event::FrameStep(by) => {
            let Some(frames) = &app.reply_extras.frames else {
                return Task::none();
            };
            let count = isize::try_from(frames.count.max(1)).unwrap_or(1);
            let at = isize::try_from(frames.index).unwrap_or(0);
            let index = usize::try_from((at + by).rem_euclid(count)).unwrap_or(0);
            ask_frame(app, index)
        }
        Event::FrameTo(index) => ask_frame(app, index),
        Event::Frame(opening, index, came) => {
            // One asked for since is on its way: this one isn't shown.
            if let Some(frames) = app
                .reply_extras
                .frames
                .as_mut()
                .filter(|frames| frames.opening == opening && frames.index == index)
            {
                match came {
                    Ok(frame) => frames.show(index, frame),
                    Err(error) => frames.error = Some(error),
                }
            }
            Task::none()
        }
        Event::FrameSave => {
            let Some(frames) = app
                .reply_extras
                .frames
                .as_ref()
                .filter(|frames| frames.count > 0)
            else {
                return Task::none();
            };
            let (opening, index) = (frames.opening, frames.index);
            let name = crate::image_viewer::suggested_name(&frames.name);
            let name = format!("{name}-frame-{}.png", index + 1);
            Task::perform(
                async move {
                    crate::file_dialog::new()
                        .set_title(tr("Save picture"))
                        .set_file_name(name)
                        .save_file()
                        .await
                        .map(|file| file.path().to_owned())
                },
                move |path| message(Event::FramePath(opening, index, path)),
            )
        }
        Event::FramePath(opening, index, path) => {
            // Another GIF may be open by now: its frame isn't the one asked
            // for.
            let bytes = app
                .reply_extras
                .frames
                .as_ref()
                .filter(|frames| frames.opening == opening)
                .and_then(|frames| frames.bytes.clone());
            let (Some(path), Some(bytes)) = (path, bytes) else {
                return Task::none();
            };
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let picture = png(&read_frame(&bytes, index)?)?;
                        backcord_core::saved_files::write(&path, picture).map_err(|_| {
                            "Could not write the file. Choose another folder.".to_owned()
                        })
                    })
                    .await
                    .unwrap_or_else(|_| Err(UNREAD.to_owned()))
                },
                |saved| message(Event::FrameSaved(saved)),
            )
        }
        Event::FrameSaved(saved) => {
            let notice = match saved {
                Ok(()) => tr("Frame saved.").to_owned(),
                Err(error) => t(error),
            };
            app.client.dispatch(Action::Notice(notice));
            app.sync()
        }
        Event::Diagram(key, address, came) => {
            crate::mermaid::came(key, address, came);
            crate::mermaid::sync(app)
        }
        Event::Game(event) => crate::game_mentions::update(app, event),
        Event::Group(event) => crate::saved_groups::update(app, event),
        Event::Close => {
            app.reply_extras.group = None;
            app.reply_extras.game = None;
            app.reply_extras.frames = None;
            crate::composer::refocus(app)
        }
    }
}

/// Whether their dialog is open.
pub fn open(state: &State) -> bool {
    state.frames.is_some() || state.game.is_some() || state.group.is_some()
}

/// The dialog's keys: Left and Right step through the frames.
pub fn key(app: &mut App, named: Option<key::Named>) -> Task<Message> {
    match named {
        Some(key::Named::ArrowLeft) => update(app, Event::FrameStep(-1)),
        Some(key::Named::ArrowRight) => update(app, Event::FrameStep(1)),
        _ => Task::none(),
    }
}

/// GIF Frame Viewer's dialog, over everything.
pub fn view<'a>(state: &'a State, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    if let Some(game) = &state.game {
        return Some(crate::game_mentions::view(game, ctx));
    }
    if let Some(group) = &state.group {
        return Some(crate::saved_groups::view(group, ctx));
    }
    let frames = state.frames.as_ref()?;
    let theme = ctx.look.theme;
    let mut body: Vec<Element<'a, Message>> = vec![
        ctx.look
            .dialog_head(tr("Frame by Frame"), message(Event::Close)),
    ];
    if let Some(error) = &frames.error {
        body.push(
            text(t(error.clone()))
                .size(15)
                .color(theme.secondary)
                .into(),
        );
        return Some(ctx.look.framed(body, WIDTH, message(Event::Close)));
    }
    let Some((handle, width, height)) = &frames.shown else {
        body.push(
            text(tr("Loading the GIF..."))
                .size(15)
                .color(theme.secondary)
                .into(),
        );
        return Some(ctx.look.framed(body, WIDTH, message(Event::Close)));
    };
    #[expect(clippy::cast_precision_loss, reason = "a picture's sides in pixels")]
    let (wide, tall) = (*width as f32, *height as f32);
    let scale = (SHOWN.0 / wide.max(1.0))
        .min(SHOWN.1 / tall.max(1.0))
        .min(1.0);
    let ground = theme.sunken;
    body.push(
        container(
            iced::widget::image(handle.clone())
                .width(wide * scale)
                .height(tall * scale),
        )
        .width(Length::Fill)
        .height(SHOWN.1)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_| crate::style::rounded(ground, 6.0))
        .into(),
    );
    let last = u32::try_from(frames.count.saturating_sub(1)).unwrap_or(0);
    let at = u32::try_from(frames.index).unwrap_or(0);
    let shown = t(format!("Frame {} of {}", frames.index + 1, frames.count));
    if last > 0 {
        body.push(
            controls::slider(tr("Frame"), at, last, |frame| {
                message(Event::FrameTo(frame as usize))
            })
            .step(1)
            .mark(false)
            .shown(shown)
            .view(theme),
        );
    } else {
        body.push(text(shown).size(14).color(theme.secondary).into());
    }
    let step = |by| (last > 0).then(|| message(Event::FrameStep(by)));
    body.push(buttons(vec![
        action(theme, tr("Previous"), Kind::Plain, step(-1)).into(),
        action(theme, tr("Next"), Kind::Plain, step(1)).into(),
        action(
            theme,
            tr("Save This Frame"),
            Kind::Primary,
            Some(message(Event::FrameSave)),
        )
        .into(),
    ]));
    Some(ctx.look.framed(body, WIDTH, message(Event::Close)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On the CPU, which the tests draw with, a frame shows in BGRA; the
    /// one saved as a PNG stays as it was read.
    #[test]
    fn a_gifs_frame_keeps_its_colours() {
        let mut frames = Frames {
            name: "cat".into(),
            bytes: None,
            count: 1,
            index: 0,
            shown: None,
            error: None,
            opening: 0,
        };
        frames.show(
            0,
            Frame {
                width: 1,
                height: 1,
                rgba: vec![255, 0, 0, 255],
            },
        );
        let Some((Handle::Rgba { pixels, .. }, ..)) = &frames.shown else {
            panic!("no frame");
        };
        assert_eq!(&pixels[..], &[0, 0, 255, 255]);
    }

    #[test]
    fn a_selection_is_quoted_line_by_line() {
        assert_eq!(quoted("free after dinner"), "> free after dinner\n");
        assert_eq!(quoted(" one \ntwo\n"), "> one\n> two\n");
    }

    #[test]
    fn only_an_address_ending_in_gif_is_a_gif_whatever_its_last_letters() {
        let attachment = |url: &str| backcord_core::chat::Attachment {
            name: "cat.gif".into(),
            size: None,
            image: true,
            dimensions: None,
            preview: None,
            preview_failed: false,
            placeholder: None,
            shown_size: None,
            placement: Default::default(),
            spoiler: false,
            video: false,
            gif: None,
            url: Some(url.into()),
            description: None,
            ..Default::default()
        };
        assert_eq!(
            gif_of(&attachment("https://cdn.example/cat.GIF?x=1")),
            Some(("https://cdn.example/cat.GIF?x=1".into(), "cat".into()))
        );
        // A letter of several bytes at the end is no reason to stop.
        assert_eq!(gif_of(&attachment("https://cdn.example/caf\u{e9}")), None);
        assert_eq!(gif_of(&attachment("https://cdn.example/\u{1F600}")), None);
    }

    #[test]
    fn the_speech_command_is_read_with_its_text() {
        assert_eq!(speech_text("/wav hello there"), Some("hello there"));
        assert_eq!(speech_text(" /TTSFile  ciao "), Some("ciao"));
        assert_eq!(speech_text("/wav"), Some(""));
        assert_eq!(speech_text("/wave hello"), None);
        assert_eq!(speech_text("hello /wav"), None);
    }

    #[test]
    fn a_gifs_frames_are_counted_and_read_one_at_a_time() {
        let gif = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/gifs/hello.gif"
        );
        let bytes: Arc<[u8]> = std::fs::read(gif).expect("the fixture").into();
        let read = read_gif(bytes.clone()).expect("a GIF");
        assert!(read.count > 1, "{} frames", read.count);
        let last = read_frame(&bytes, read.count - 1).expect("the last frame");
        assert_eq!(
            (last.width, last.height),
            (read.first.width, read.first.height)
        );
        assert_eq!(last.rgba.len(), (last.width * last.height * 4) as usize);
        assert!(read_frame(&bytes, read.count).is_err(), "past the end");
        let picture = png(&last).expect("a PNG");
        assert!(picture.starts_with(b"\x89PNG"));
        assert!(read_gif(Arc::from(&b"not a gif"[..])).is_err());
    }
}
