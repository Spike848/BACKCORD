//! Files that go with the next message: chosen in the system's file dialog
//! (through the desktop's portal on Linux), pasted (files copied in a file
//! manager, or a picture), or dropped on the window. They wait over the
//! composer's text as tiles: a picture's preview or a file's icon, the name
//! and size, a button that marks it as a spoiler where the room has them,
//! and one that takes it out. A drag over the window shows Discord's card
//! saying where they'd go, and a drop that can't go says why until Got It.
//!
//! The core keeps the files (`Action::Stage`) and checks each against the
//! room's limits; the previews are made off the window's thread, at 240 px
//! at most, and go when their file does.

use crate::widgets::scroll_view;
use std::{path::PathBuf, sync::Arc, time::Duration};

use backcord_core::{
    application::Action,
    chat::{self, Picture},
};
use iced::{
    Alignment, Border, Color, Element, Length, Padding, Size, Task,
    widget::{Space, button, column, container, row, stack, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    after,
    app::{App, Message},
    composer::{self, Event as Write},
    controls::{self, lit_style},
    fonts::{BOLD, MEDIUM},
    media::{Fit, Shot},
    pictures::Icon,
    style::{card_shadow, rounded},
    widgets::sorted::{Slots, Sorted},
};

/// The tray's height over the text, and a tile's size and picture.
pub const TRAY: f32 = 152.0;
const TILE: Size = Size::new(120.0, 140.0);
const TILE_PICTURE: f32 = 86.0;
/// The tiles' round buttons, on a dark disc.
const TILE_BUTTON: f32 = 28.0;
const DISC: Color = crate::style::SMOKE;
/// The drop card's width, and the dim under it, a shade lighter than a
/// dialog's.
const CARD: f32 = 310.0;
const DROP_DIM: f32 = 0xa6 as f32 / 255.0;
/// How long after the first file of a drop the drop is taken whole: a
/// drop comes a file at a time.
const DROP_GATHER: Duration = Duration::from_millis(30);

#[derive(Clone, Debug)]
pub enum Event {
    /// The file dialog, to attach; what it chose, for the room it was opened
    /// in, though another shows by then.
    Attach,
    Chosen(String, Vec<PathBuf>),
    Unstage(usize),
    Spoiler(usize),
    /// Reorder Attachments: (aside, index, later).
    Move(bool, usize, bool),
    /// One dragged to another place: (aside, from, to).
    Place(bool, usize, usize),
    /// One held near an end of the tray, which scrolls so far.
    Edge(bool, f32),
    /// A paste in this room found files or a picture, or nothing to attach
    /// (text): a large picture takes a moment, and another room may show by
    /// then.
    Clipboard(String, Option<Vec<PathBuf>>),
    /// The same for the thread beside the channel's message.
    UnstageAside(usize),
    SpoilerAside(usize),
    ClipboardAside(String, Option<Vec<PathBuf>>),
    /// One of those two, of a picture whose preview is made already.
    Previewed(Arc<Picture>, Box<Event>),
    /// A file's preview was made, or couldn't be.
    Preview(PathBuf, Option<Arc<Picture>>),
    /// Files dragged over the window, dropped (one at a time), the drop
    /// gathered, the drag gone.
    Hovered,
    /// Where they are, in the window, where the desktop says (Wayland).
    Moved(iced::Point),
    /// Where winit says nothing of where (X11, Windows): the platform's
    /// pointer, made as files come over the window, and a look at it.
    Pointer(Following),
    Follow,
    Dropped(PathBuf),
    Drop,
    Left,
    /// The refusal's Got It, or a click on it.
    Understood,
    /// Compress or Split Large Files made ready the files chosen in this
    /// room: all of them, parts in place of the large ones, or why it
    /// couldn't; and whether they were dropped with Shift, to be sent at
    /// once.
    Split(String, bool, Result<Vec<PathBuf>, String>),
    /// Compress Large Files is done with a command option's file, by its
    /// number among [`Uploads::shrinking`]: the smaller copy, or none.
    Shrunk(u64, Option<PathBuf>),
}

/// The platform's pointer over the window, while files hover over it.
#[derive(Clone)]
pub struct Following(pub(crate) Option<Arc<dyn crate::desktop::PointerAt>>);

impl std::fmt::Debug for Following {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(if self.0.is_some() {
            backcord_iced_kit::i18n::tr("Following")
        } else {
            backcord_iced_kit::i18n::tr("Following(none)")
        })
    }
}

/// How often the pointer is asked where it is while files hover over the
/// window on X11 and Windows.
const FOLLOW: std::time::Duration = std::time::Duration::from_millis(40);

/// What files over the window would do, and why a drop didn't.
/// Files waiting to go and dragged over the window.
#[derive(Default)]
pub struct Uploads {
    /// Previews of the staged pictures, by path (none while being made),
    /// and files dragged over the window.
    pub thumbnails: std::collections::HashMap<PathBuf, Option<Arc<Picture>>>,
    /// The staged lists the previews were last made for, by place and
    /// length: the channel's and the thread's.
    pub staged_seen: [usize; 4],
    pub drop: Drop,
    /// The files of commands' options being made smaller, and how many
    /// were so far, which numbers each.
    shrinking: Vec<Shrinking>,
    shrunk: u64,
}

/// A file being made smaller for a command's file option.
struct Shrinking {
    number: u64,
    /// The command, by its serial, and the option's place among its own.
    command: u64,
    index: usize,
    /// The file the option had: another by then was chosen meanwhile, and
    /// stays.
    had: Option<PathBuf>,
    /// It came with others, which the option doesn't take.
    several: bool,
    limit: u64,
}

#[derive(Default)]
pub struct Drop {
    pub dragging: bool,
    /// The platform's pointer, on X11 and Windows while files hover.
    pointer: Option<Arc<dyn crate::desktop::PointerAt>>,
    asked: bool,
    /// They're over the thread beside the channel, and go to it.
    pub aside: bool,
    /// Shift is held: they're sent as they're let go.
    pub direct: bool,
    pub gathered: Vec<PathBuf>,
    pub refusal: Option<(String, String)>,
}

/// The system's file dialog for files to attach: `to` the files chosen,
/// or `cancelled`.
pub fn pick_files(
    to: impl Fn(Vec<PathBuf>) -> Message + Send + 'static,
    cancelled: Message,
) -> Task<Message> {
    Task::perform(
        async {
            crate::file_dialog::new()
                .set_title(backcord_iced_kit::i18n::tr("Attach files"))
                .pick_files()
                .await
                .map(|files| files.iter().map(|file| file.path().to_owned()).collect())
        },
        move |files| match files {
            Some(files) => to(files),
            None => cancelled,
        },
    )
}

/// The drop's mark follows the pointer: over the thread beside, or
/// the channel; and Shift, which sends it at once.
fn follow_drop(app: &mut App) {
    let shift = app.uploads.drop.pointer.as_ref();
    app.uploads.drop.direct = shift
        .and_then(|pointer| pointer.shift())
        .unwrap_or_else(|| app.modifiers.shift());
    if let Some((x, y)) = app
        .uploads
        .drop
        .pointer
        .as_ref()
        .and_then(|pointer| pointer.at())
    {
        let zoom = f64::from(app.shell.zoom);
        let at = iced::Point::new((x / zoom) as f32, (y / zoom) as f32);
        app.uploads.drop.aside = over_aside(app, at);
    }
}

/// The open room, or the thread beside it with `aside`.
pub(crate) fn room_of(app: &App, aside: bool) -> Option<String> {
    let state = app.client.state();
    if aside {
        state.aside.as_ref().map(|aside| aside.room.clone())
    } else {
        state.selected.clone()
    }
}

/// Split Large Files: the files larger than `room` takes, cut in parts off
/// the window's thread, then chosen as the others are, or sent at once with
/// `direct`; none when nothing needs it.
fn split_first(
    app: &mut App,
    files: &[std::path::PathBuf],
    room: Option<String>,
    direct: bool,
) -> Option<Task<Message>> {
    // Compress Large Files, in Plugins: pictures and videos made smaller
    // first; what still doesn't fit is split, when that's on too.
    let shrink = app.layout.prefs.shrink_files.unwrap_or(true);
    let split = backcord_core::extras::split_files();
    if !shrink && !split {
        return None;
    }
    // They go where they were chosen, though another room shows by then.
    let room = room?;
    let limit = app
        .client
        .state()
        .rooms
        .iter()
        .find(|listed| listed.id == room)
        .map(|listed| listed.upload_limit)?;
    let large = move |path: &std::path::PathBuf| {
        std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file() && metadata.len() > limit)
    };
    if !files.iter().any(large) {
        return None;
    }
    // Those waiting there already, beside which a file's parts must all fit.
    let state = app.client.state();
    let waiting = if state.selected.as_ref() == Some(&room) {
        state.staged().len()
    } else if room_of(app, true).as_ref() == Some(&room) {
        state.aside_staged().len()
    } else {
        0
    };
    app.client.app.state.notice = Some(
        if shrink {
            backcord_iced_kit::i18n::tr("Compressing the large files…")
        } else {
            backcord_iced_kit::i18n::tr("Splitting the large files…")
        }
        .to_owned(),
    );
    let files = files.to_vec();
    let folder = std::env::temp_dir().join("backcord-split");
    let smaller = std::env::temp_dir().join("backcord-compressed");
    Some(Task::batch([
        app.sync(),
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    tidy(&folder);
                    tidy(&smaller);
                    let mut out = Vec::new();
                    let mut parted = false;
                    for path in files {
                        if !large(&path) {
                            out.push(path);
                            continue;
                        }
                        if shrink && let Some(made) = shrunk(&path, limit, &smaller) {
                            out.push(made);
                        } else if split {
                            out.extend(backcord_core::chat::split_file(&path, limit, &folder)?);
                            parted = true;
                        } else {
                            // Too large still: the room refuses it as before.
                            out.push(path);
                        }
                    }
                    if parted && !parts_fit(waiting, out.len()) {
                        return Err(format!(
                            "A message carries up to {} files.",
                            backcord_core::chat::MAX_FILES
                        ));
                    }
                    Ok::<_, String>(out)
                })
                .await
                .unwrap_or_else(|_| Err("BACKCORD couldn't split the file.".into()))
            },
            move |split| Message::Write(Write::Uploads(Event::Split(room, direct, split))),
        ),
    ]))
}

/// Whether `chosen` files, some of them a file's parts, all go beside the
/// `waiting` ones: some of the parts alone make no file again.
fn parts_fit(waiting: usize, chosen: usize) -> bool {
    waiting + chosen <= backcord_core::chat::MAX_FILES
}

/// How long the copies made to upload stay in the temporary folder.
const COPIES_KEPT: std::time::Duration = std::time::Duration::from_secs(2 * 24 * 60 * 60);

/// The folders of the temporary folder the copies made to upload are in.
const COPIES: [&str; 11] = [
    "backcord-split",
    "backcord-compressed",
    "backcord-gif-converter",
    "backcord-voice-messages",
    "backcord-encrypted-zips",
    "backcord-speech",
    "backcord-quote",
    crate::modify_attachment::REWRITTEN,
    crate::composer::TEXT_FILES,
    backcord_core::security::OUTGOING_FOLDER,
    crate::image_markup::FOLDER,
];

/// Takes away the old copies made to upload, whatever made them, as BACKCORD
/// starts, off the window's thread.
pub(crate) fn tidy_all() {
    backcord_core::backcord_discord::threads::on_its_own("backcord-tidy-copies", || {
        for folder in COPIES {
            tidy(&std::env::temp_dir().join(folder));
        }
    });
}

/// Takes away what's in `folder`, one of those of the copies made to
/// upload, since longer than [`COPIES_KEPT`].
pub(crate) fn tidy(folder: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|at| at.elapsed().is_ok_and(|since| since > COPIES_KEPT));
        if old {
            let path = entry.path();
            // Some are files, not folders.
            if std::fs::remove_dir_all(&path).is_err() {
                std::fs::remove_file(&path).ok();
            }
        }
    }
}

/// The largest file Compress Large Files takes: 2 GB.
const MOST_COMPRESSED: u64 = 2 * 1024 * 1024 * 1024;

/// Compress Large Files: a picture or a video made smaller than `limit`,
/// written in a folder of its own under `folder` by the same name (a
/// picture as .jpg, a video as .mp4); none for another file, one over
/// [`MOST_COMPRESSED`], or one that can't be made to fit.
fn shrunk(path: &std::path::Path, limit: u64, folder: &std::path::Path) -> Option<PathBuf> {
    use backcord_core::clips::shrink;
    // A picture is read whole, and a longer recording would take very long
    // to encode.
    if std::fs::metadata(path).ok()?.len() > MOST_COMPRESSED {
        return None;
    }
    let name = path.file_name()?.to_string_lossy().into_owned();
    let (made, extension) = if shrink::is_picture(&name) {
        (shrink::picture(&std::fs::read(path).ok()?, limit), "jpg")
    } else if shrink::is_video(&name) {
        (shrink::video(path, limit), "mp4")
    } else {
        return None;
    };
    let made = made
        .inspect_err(|error| {
            tracing::warn!(error = format!("{error:#}"), "could not compress a file");
        })
        .ok()?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let folder = folder.join(stamp.to_string());
    std::fs::create_dir_all(&folder).ok()?;
    let out = folder.join(std::path::Path::new(&name).with_extension(extension));
    std::fs::write(&out, made).ok()?;
    Some(out)
}

/// The file at `path` as it goes to a host outside Discord
/// ([`backcord_core::security::outgoing_copy`]), off the window's thread.
pub(crate) async fn outgoing(
    path: PathBuf,
) -> Result<backcord_core::security::OutgoingCopy, String> {
    tokio::task::spawn_blocking(move || backcord_core::security::outgoing_copy(&path))
        .await
        .unwrap_or_else(|_| Err("BACKCORD couldn't read the file.".into()))
}

/// Files wait in `room`, which they were chosen in, and its field takes the
/// keys where it's on screen.
fn stage_in(app: &mut App, room: String, files: Vec<PathBuf>) -> Task<Message> {
    let here = room_of(app, false).as_ref() == Some(&room);
    let beside = !here && room_of(app, true).as_ref() == Some(&room);
    app.client.dispatch(Action::StageIn { room, paths: files });
    if beside {
        return Task::batch([
            app.sync(),
            iced::widget::operation::focus(crate::thread::COMPOSER),
        ]);
    }
    if !here {
        return app.sync();
    }
    Task::batch([app.sync(), crate::composer::refocus(app)])
}

/// The clipboard's text in the field of `room`, or of the thread beside with
/// `aside`: nowhere once another shows there.
fn paste_text(app: &App, room: &str, aside: bool) -> Task<Message> {
    if room_of(app, aside).as_deref() != Some(room) {
        return Task::none();
    }
    let which = if aside {
        composer::Writing::Aside
    } else {
        composer::Writing::Draft
    };
    iced::clipboard::read().map(move |text| Message::Write(Write::Pasted(which, text, false)))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Attach => attach(app),
        Event::Split(room, direct, Ok(files)) => {
            app.client.app.state.notice = None;
            // Sent at once only where they were dropped, all of them.
            let here = room_of(app, false).as_ref() == Some(&room);
            let aside = !here && room_of(app, true).as_ref() == Some(&room);
            let at_once = direct && (here || aside) && goes_at_once(app.client.state(), aside);
            let count = files.len();
            let staged = stage_in(app, room, files);
            let state = app.client.state();
            let waiting = if aside {
                state.aside_staged().len()
            } else {
                state.staged().len()
            };
            if !at_once || waiting != count {
                return staged;
            }
            Task::batch([staged, send_staged(app, aside), app.sync()])
        }
        Event::Split(_, _, Err(why)) => {
            app.client.app.state.notice = Some(backcord_iced_kit::i18n::t(why));
            app.sync()
        }
        Event::Shrunk(number, made) => option_shrunk(app, number, made),
        Event::Chosen(room, files) => {
            if let Some(task) = to_option(app, &room, &files) {
                return task;
            }
            if let Some(task) = split_first(app, &files, Some(room.clone()), false) {
                return task;
            }
            stage_in(app, room, files)
        }
        Event::Unstage(index) => {
            app.client.dispatch(Action::Unstage(index));
            app.sync()
        }
        Event::Spoiler(index) => {
            app.client.dispatch(Action::ToggleSpoiler(index));
            app.sync()
        }
        Event::Move(aside, index, later) => {
            app.client.dispatch(Action::MoveStaged {
                aside,
                index,
                later,
            });
            app.sync()
        }
        Event::Place(aside, from, to) => {
            app.client.dispatch(Action::PlaceStaged { aside, from, to });
            app.sync()
        }
        Event::Edge(aside, by) => iced::widget::operation::scroll_by(
            tray_id(aside),
            iced::widget::scrollable::AbsoluteOffset { x: by, y: 0.0 },
        ),
        // They go where they were pasted, as those chosen do.
        Event::Clipboard(room, Some(files)) | Event::ClipboardAside(room, Some(files)) => {
            // One picture alone may ask for its size and format (Paste Size).
            let alone = match files.as_slice() {
                [path] => Some(path.clone()),
                _ => None,
            };
            let staged = update(app, Event::Chosen(room.clone(), files));
            let asked = match alone {
                Some(path) => crate::modify_attachment::pasted(app, &room, &path),
                None => Task::none(),
            };
            Task::batch([staged, asked])
        }
        Event::Previewed(preview, paste) => {
            if let Event::Clipboard(_, Some(files)) | Event::ClipboardAside(_, Some(files)) =
                &*paste
                && let [path] = files.as_slice()
            {
                // Its tile shows it from the start. Should it wait nowhere on
                // screen, it goes with those of files no longer there.
                let thumbnails = &mut app.uploads.thumbnails;
                thumbnails.insert(path.clone(), Some(preview));
            }
            update(app, *paste)
        }
        Event::Clipboard(room, None) => paste_text(app, &room, false),
        Event::ClipboardAside(room, None) => paste_text(app, &room, true),
        Event::UnstageAside(index) => {
            app.client.dispatch(Action::UnstageAside(index));
            app.sync()
        }
        Event::SpoilerAside(index) => {
            app.client.dispatch(Action::ToggleAsideSpoiler(index));
            app.sync()
        }
        Event::Preview(path, picture) => {
            // Unless it was taken out meanwhile.
            if let Some(slot) = app.uploads.thumbnails.get_mut(&path) {
                *slot = picture;
            }
            Task::none()
        }
        Event::Hovered => {
            app.uploads.drop.dragging = true;
            app.uploads.drop.refusal = None;
            follow_pointer(app)
        }
        Event::Moved(at) => {
            app.uploads.drop.aside = over_aside(app, at);
            app.uploads.drop.direct = app.modifiers.shift();
            Task::none()
        }
        Event::Pointer(Following(pointer)) => {
            // Unless the drag ended meanwhile.
            if app.uploads.drop.dragging {
                app.uploads.drop.pointer = pointer;
                follow_drop(app);
            }
            Task::none()
        }
        Event::Follow => {
            follow_drop(app);
            Task::none()
        }
        Event::Dropped(path) => {
            // Where the first was let go, and whether with Shift.
            if app.uploads.drop.gathered.is_empty() {
                follow_drop(app);
            }
            app.uploads.drop.dragging = false;
            app.uploads.drop.pointer = None;
            app.uploads.drop.asked = false;
            app.uploads.drop.gathered.push(path);
            if app.uploads.drop.gathered.len() == 1 {
                return after(DROP_GATHER, Message::Write(Write::Uploads(Event::Drop)));
            }
            Task::none()
        }
        Event::Drop => dropped(app),
        Event::Left => {
            app.uploads.drop.dragging = false;
            app.uploads.drop.pointer = None;
            app.uploads.drop.asked = false;
            Task::none()
        }
        Event::Understood => {
            app.uploads.drop.refusal = None;
            Task::none()
        }
    }
}

/// The composers an app's command may be written in.
const COMMANDED: [composer::Writing; 2] = [composer::Writing::Draft, composer::Writing::Aside];

/// The file option the composer of `room` writes, and which composer that is,
/// by its place among the command's: none without a command there, or on
/// another option.
fn file_option(app: &App, room: &str) -> Option<(composer::Writing, usize)> {
    let state = app.client.state();
    let mut composers = COMMANDED.into_iter();
    let which = composers.find(|which| crate::commands::room(state, *which) == Some(room))?;
    let command = crate::commands::command(state, which)?;
    command
        .options
        .get(command.focused)
        .filter(|option| option.is_attachment())
        .map(|_| (which, command.focused))
}

/// Files pasted, dropped or chosen while a command's file option is written
/// go to it, which takes one: the command carries none of those waiting. One
/// too large is made smaller first with Compress Large Files on, never split.
/// None where no such option is, for them to wait as usual.
fn to_option(app: &mut App, room: &str, files: &[PathBuf]) -> Option<Task<Message>> {
    let (which, index) = file_option(app, room)?;
    let serial = crate::commands::command(app.client.state(), which)?.serial;
    into_option(app, Some(which), (serial, index), files)
}

/// The file chosen for option `index` of `command` (`CommandDraft::id`) in
/// the option's own dialog, which goes to it as any other does; none takes
/// off the one it has. Another command may be written by now: its option at
/// that place doesn't take the file. The command's composer may show no more:
/// it waits with its room, and has the file when that opens.
pub fn option_file(app: &mut App, command: &str, index: usize, file: String) -> Task<Message> {
    let state = app.client.state();
    let Some(draft) = state.command_with_id(command) else {
        return Task::none();
    };
    let option = draft.options.get(index);
    if !option.is_some_and(|option| option.is_attachment()) {
        return Task::none();
    }
    let serial = draft.serial;
    let which = COMMANDED
        .into_iter()
        .find(|which| crate::commands::room(state, *which) == Some(draft.room()));
    if file.is_empty() {
        // Its X, which only a composer on screen has.
        let Some(which) = which else {
            return Task::none();
        };
        supersede(app, serial, index);
        let action = Action::SetCommandOption { index, value: file };
        crate::commands::act(app, which, action);
        return app.sync();
    }
    into_option(app, which, (serial, index), &[PathBuf::from(file)]).unwrap_or_else(Task::none)
}

/// Gives an option, by its command's number and its place, the first of
/// `files`, and the composer `which` the keys: none when the command's shows
/// no more.
fn into_option(
    app: &mut App,
    which: Option<composer::Writing>,
    (serial, index): (u64, usize),
    files: &[PathBuf],
) -> Option<Task<Message>> {
    let state = app.client.state();
    let first = files.first()?;
    let command = state.command_started(serial)?;
    let room = state.room(command.room());
    let limit = room.map_or(0, |room| room.upload_limit);
    let had = command.options.get(index)?.file.clone();
    let several = files.len() > 1;
    if let Some(which) = which {
        app.composer.writing_last = which;
    }
    if let Some(refusal) = chat::Refusal::of(std::slice::from_ref(first), 0, limit) {
        if matches!(refusal, chat::Refusal::TooLarge(_)) && shrinks(app, first) {
            supersede(app, serial, index);
            app.uploads.shrunk += 1;
            let shrinking = Shrinking {
                number: app.uploads.shrunk,
                command: serial,
                index,
                had,
                several,
                limit,
            };
            return Some(shrink_for_option(app, first.clone(), shrinking));
        }
        app.uploads.drop.refusal = Some((refusal.title().to_owned(), refusal.help()));
        return Some(Task::none());
    }
    supersede(app, serial, index);
    fill_option(app, (serial, index), first, several);
    Some(Task::batch([app.sync(), crate::composer::refocus(app)]))
}

/// Puts `file` in an option of a command being written, by the command's
/// number and the option's place, and says so when it came with `several`.
fn fill_option(
    app: &mut App,
    (command, index): (u64, usize),
    file: &std::path::Path,
    several: bool,
) {
    app.client
        .app
        .set_command_file(command, index, file.to_path_buf());
    if several {
        app.client.app.state.notice = Some(
            backcord_iced_kit::i18n::tr("This option takes one file: only the first was added.")
                .to_owned(),
        );
    }
}

/// Whether Compress Large Files, when on, may make `path` smaller: a picture
/// or a video.
fn shrinks(app: &App, path: &std::path::Path) -> bool {
    use backcord_core::clips::shrink;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    app.layout.prefs.shrink_files.unwrap_or(true)
        && (shrink::is_picture(&name) || shrink::is_video(&name))
}

/// Another file goes in that option: one still being made smaller for it
/// doesn't any more.
fn supersede(app: &mut App, command: u64, index: usize) {
    app.uploads
        .shrinking
        .retain(|other| (other.command, other.index) != (command, index));
    shrinking_said(app);
}

/// The notice that files are being made smaller goes once none is.
fn shrinking_said(app: &mut App) {
    let said = backcord_iced_kit::i18n::tr("Compressing the large files…");
    let notice = &mut app.client.app.state.notice;
    if app.uploads.shrinking.is_empty() && notice.as_deref() == Some(said) {
        *notice = None;
    }
}

/// Makes `path` smaller for a command's option, off the window's thread, a
/// notice saying so meanwhile.
fn shrink_for_option(app: &mut App, path: PathBuf, shrinking: Shrinking) -> Task<Message> {
    let (number, limit) = (shrinking.number, shrinking.limit);
    app.uploads.shrinking.push(shrinking);
    app.client.app.state.notice =
        Some(backcord_iced_kit::i18n::tr("Compressing the large files…").to_owned());
    let folder = std::env::temp_dir().join("backcord-compressed");
    Task::batch([
        app.sync(),
        crate::composer::refocus(app),
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    tidy(&folder);
                    shrunk(&path, limit, &folder)
                })
                .await
                .ok()
                .flatten()
            },
            move |made| Message::Write(Write::Uploads(Event::Shrunk(number, made))),
        ),
    ])
}

/// A command option's file was made smaller, or couldn't be, which refuses
/// it. Nothing happens once the command is gone or the option took another.
fn option_shrunk(app: &mut App, number: u64, made: Option<PathBuf>) -> Task<Message> {
    let mut all = app.uploads.shrinking.iter();
    let Some(at) = all.position(|one| one.number == number) else {
        return Task::none();
    };
    let done = app.uploads.shrinking.remove(at);
    shrinking_said(app);
    let waits = app
        .client
        .state()
        .command_started(done.command)
        .and_then(|command| command.options.get(done.index))
        .is_some_and(|option| option.file == done.had);
    if waits {
        if let Some(made) = made {
            fill_option(app, (done.command, done.index), &made, done.several);
        } else {
            let refusal = chat::Refusal::TooLarge(done.limit);
            app.uploads.drop.refusal = Some((refusal.title().to_owned(), refusal.help()));
        }
    }
    app.sync()
}

/// Whether files dropped with Shift are sent at once: with nothing written
/// or waiting there, which would go with them half done, nor a command being
/// filled in, which Enter would run.
fn goes_at_once(state: &backcord_core::application::AppState, aside: bool) -> bool {
    let (draft, staged) = if aside {
        (state.aside_draft(), state.aside_staged())
    } else {
        (state.draft(), state.staged())
    };
    let which = if aside {
        composer::Writing::Aside
    } else {
        composer::Writing::Draft
    };
    let commanding = crate::commands::command(state, which).is_some();
    !commanding && draft.trim().is_empty() && staged.is_empty()
}

/// The files of a drop go with the next message, all of them, or none
/// and why, as in Discord's client; with Shift, that message goes at once.
fn dropped(app: &mut App) -> Task<Message> {
    let paths = std::mem::take(&mut app.uploads.drop.gathered);
    if paths.is_empty() {
        return Task::none();
    }
    let state = app.client.state();
    // Over the thread beside the channel, they go to it.
    let aside = app.uploads.drop.aside && thread_shown(app.ctx());
    let (can_attach, refusal) = if aside {
        (state.aside_can_attach(), state.aside_drop_refusal(&paths))
    } else {
        (state.can_attach(), state.drop_refusal(&paths))
    };
    let stage = if aside {
        Action::StageAside
    } else {
        Action::Stage
    };
    // Over a command's file option, they're its own.
    if let Some(room) = room_of(app, aside)
        && let Some(task) = to_option(app, &room, &paths)
    {
        return task;
    }
    // Staging says why it can't, as in a message being edited.
    if !can_attach {
        app.client.dispatch(stage(paths));
        return app.sync();
    }
    let room = room_of(app, aside);
    let direct = app.uploads.drop.direct;
    if let Some(task) = split_first(app, &paths, room, direct) {
        return task;
    }
    if let Some(refusal) = refusal {
        app.uploads.drop.refusal = Some((refusal.title().to_owned(), refusal.help()));
        return Task::none();
    }
    let at_once = direct && goes_at_once(app.client.state(), aside);
    app.client.dispatch(stage(paths));
    let sent = if at_once {
        send_staged(app, aside)
    } else {
        Task::none()
    };
    let focus = if aside {
        iced::widget::operation::focus(crate::thread::COMPOSER)
    } else {
        crate::composer::refocus(app)
    };
    Task::batch([sent, app.sync(), focus])
}

/// Sends the files waiting, if any does, as Enter would: past the same
/// questions and slowmode.
fn send_staged(app: &mut App, aside: bool) -> Task<Message> {
    if aside && !app.client.state().aside_staged().is_empty() {
        crate::thread::send_aside_gated(app, crate::sendguard::Passed::default())
    } else if !aside && !app.client.state().staged().is_empty() {
        composer::send(app)
    } else {
        Task::none()
    }
}

/// Whether a point of the window is over the thread beside the
/// channel, below the header.
fn over_aside(app: &App, at: iced::Point) -> bool {
    let bar = app.shell.frame.height - app.window.height;
    thread_shown(app.ctx())
        && at.x >= app.shell.frame.width - crate::thread::aside_width(app)
        && at.y >= bar + crate::header::HEIGHT
}

/// Files came over the window: on X11 and Windows, where winit says
/// nothing of where they are, the platform's pointer is asked for once
/// per drag, to be asked where it is while they hover and as they're
/// let go.
fn follow_pointer(app: &mut App) -> Task<Message> {
    let Some(id) = app.shell.window.filter(|_| !app.uploads.drop.asked) else {
        return Task::none();
    };
    app.uploads.drop.asked = true;
    iced::window::scale_factor(id)
        .then(move |scale| {
            iced::window::run(id, move |window| {
                crate::desktop::desktop()
                    .pointer(window, f64::from(scale))
                    .map(Arc::from)
            })
        })
        .map(|pointer| Message::Write(Write::Uploads(Event::Pointer(Following(pointer)))))
}

/// The pointer asked where it is while files hover, where the
/// platform doesn't say (X11, Windows).
pub fn follow_subscription(app: &App) -> Option<iced::Subscription<Message>> {
    (app.uploads.drop.dragging && app.uploads.drop.pointer.is_some())
        .then(|| iced::time::every(FOLLOW).map(|_| Message::Write(Write::Uploads(Event::Follow))))
}

/// The system's file dialog, for files to go with the next message.
pub fn attach(app: &App) -> Task<Message> {
    if !app.client.state().can_attach() {
        return Task::none();
    }
    let Some(room) = room_of(app, false) else {
        return Task::none();
    };
    pick_files(
        move |files| Message::Write(Write::Uploads(Event::Chosen(room.clone(), files))),
        Message::Nothing,
    )
}

/// The staged pictures read and decoded at once: ten photos dropped
/// together would each be held whole, file and pixels.
static PREVIEWING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

/// The largest picture's file read for its preview; one larger shows its
/// icon, as it's held whole while it's decoded.
const PREVIEWED: u64 = 64 * 1024 * 1024;

/// The file at `path`, unless it's larger than `most`, even should it grow
/// as it's read.
fn read_up_to(path: &std::path::Path, most: u64) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > most {
        return None;
    }
    let mut data = Vec::new();
    file.take(most + 1).read_to_end(&mut data).ok()?;
    (data.len() as u64 <= most).then_some(data)
}

/// Makes the previews of staged pictures that have none yet, off the
/// window's thread, a few at a time, and lets go of those of files no longer
/// staged.
pub fn previews(app: &mut App) -> Task<Message> {
    let state = app.client.state();
    let (staged, aside) = (state.staged(), state.aside_staged());
    app.uploads
        .thumbnails
        .retain(|path, _| staged.iter().chain(aside).any(|file| &file.path == path));
    let mut tasks = Vec::new();
    for file in staged.iter().chain(aside).filter(|file| file.image) {
        if app.uploads.thumbnails.contains_key(&file.path) {
            continue;
        }
        app.uploads.thumbnails.insert(file.path.clone(), None);
        let path = file.path.clone();
        tasks.push(Task::perform(
            {
                let path = path.clone();
                async move {
                    let _turn = PREVIEWING.acquire().await;
                    let most = chat::STAGED_PREVIEW;
                    tokio::task::spawn_blocking(move || {
                        read_up_to(&path, PREVIEWED)
                            .and_then(|data| chat::decode_picture(&data, most, most))
                            .map(Arc::new)
                    })
                    .await
                    .ok()
                    .flatten()
                }
            },
            move |picture| Message::Write(Write::Uploads(Event::Preview(path, picture))),
        ));
    }
    Task::batch(tasks)
}

/// The window's drag-and-drop events, where the platform has them (winit
/// takes drops on X11 and Windows, saying nothing of where).
pub fn drops(event: &iced::window::Event) -> Option<Message> {
    let event = match event {
        iced::window::Event::FileHovered(_) => Event::Hovered,
        iced::window::Event::FileDropped(path) => Event::Dropped(path.clone()),
        iced::window::Event::FilesHoveredLeft => Event::Left,
        _ => return None,
    };
    Some(Message::Write(Write::Uploads(event)))
}

/// Whether the thread beside the channel shows, to take files: not
/// the New Thread form, nor while search results take its place.
fn thread_shown(ctx: crate::ctx::Ctx<'_>) -> bool {
    ctx.lanes.aside.is_some() && ctx.open.aside && ctx.state.new_thread().is_none()
}

/// The files waiting, in a row that scrolls sideways; none without.
pub fn tray<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let state = ctx.state;
    tray_of(ctx, state.staged(), state.can_mark_spoilers(), false)
}

/// The files waiting in the thread beside the channel's composer.
pub fn aside_tray<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let state = ctx.state;
    tray_of(
        ctx,
        state.aside_staged(),
        state.aside_can_mark_spoilers(),
        true,
    )
}

/// The tray's name, the thread beside's with `aside`.
fn tray_id(aside: bool) -> &'static str {
    if aside { "aside-tray" } else { "tray" }
}

/// Where the tray's tiles go: in one row, however many.
const SLOTS: Slots = Slots {
    columns: usize::MAX,
    step: Size::new(TILE.width + 8.0, TILE.height),
    tile: TILE,
    top: 0.0,
};

fn tray_of<'a>(
    ctx: crate::ctx::Ctx<'a>,
    staged: &'a [chat::Staged],
    can_spoil: bool,
    aside: bool,
) -> Option<Element<'a, Message>> {
    if staged.is_empty() {
        return None;
    }
    // They go in the order they show: dragged, or by the tiles' arrows.
    let mut tiles = Sorted::new(SLOTS, staged.len());
    if staged.len() > 1 {
        tiles = tiles
            .on_move(staged.len(), move |from, to| {
                Message::Write(Write::Uploads(Event::Place(aside, from, to)))
            })
            .on_edge(move |by| Message::Write(Write::Uploads(Event::Edge(aside, by))));
    }
    for (index, file) in staged.iter().enumerate() {
        tiles.push(
            file.number.get(),
            index,
            staged_tile(ctx, index, staged.len(), file, can_spoil, aside),
        );
    }
    Some(
        scroll_view(container(tiles).padding(Padding {
            top: 10.0,
            right: 10.0,
            bottom: 2.0,
            left: 10.0,
        }))
        .across()
        .id(tray_id(aside))
        .width(Length::Fill)
        .height(TRAY)
        .into(),
    )
}

/// A file waiting.
fn staged_tile<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    count: usize,
    file: &'a chat::Staged,
    can_spoil: bool,
    aside: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let inner = TILE.width - 12.0;
    let picture: Element<'a, Message> = match ctx
        .uploads
        .thumbnails
        .get(&file.path)
        .and_then(Option::as_ref)
    {
        Some(picture) => ctx.shot(
            Shot::new(Some(picture), Size::new(inner, TILE_PICTURE))
                .fit(Fit::Cover)
                .radius(6.0)
                .covered(file.spoiler),
        ),
        None => {
            let ground = theme.sidebar;
            let icon = container(ctx.look.glyph(Icon::File, 32, theme.muted))
                .center_x(inner)
                .center_y(TILE_PICTURE)
                .style(move |_| rounded(ground, 6));
            // A spoiler's cover goes over its file icon as over a picture.
            if file.spoiler {
                iced::widget::stack![icon, ctx.spoiler_cover(6.0)]
                    .width(inner)
                    .height(TILE_PICTURE)
                    .into()
            } else {
                icon.into()
            }
        }
    };
    let words = column![
        crate::elide::elide(file.name.clone())
            .size(14)
            .font(MEDIUM)
            .color(theme.text),
        text(if let Some(job) = file.packing {
            backcord_iced_kit::i18n::tr(if crate::modify_attachment::rewrites(job) {
                "Saving…"
            } else {
                "Encrypting…"
            })
            .to_owned()
        } else {
            chat::file_size(file.size)
        })
        .size(12)
        .color(theme.muted)
        .wrapping(text::Wrapping::None),
    ]
    .spacing(2)
    .width(inner)
    .clip(true);
    let ground = theme.raised;
    let tile = container(column![picture, words].spacing(2))
        .padding(6)
        .width(TILE.width)
        .height(TILE.height)
        .style(move |_| rounded(ground, 8));
    let mut buttons = row![].spacing(4);
    // Earlier and later, at the picture's lower corners: the files go in the
    // order they show. A tile has no room for them beside the others.
    let mut order = row![].width(Length::Fill);
    if count > 1 {
        if index > 0 {
            order = order.push(disc_button(
                ctx,
                Icon::ChevronLeft,
                backcord_iced_kit::i18n::tr("Move Earlier").to_owned(),
                Message::Write(Write::Uploads(Event::Move(aside, index, false))),
            ));
        }
        order = order.push(Space::new().width(Length::Fill));
        if index + 1 < count {
            order = order.push(disc_button(
                ctx,
                Icon::ChevronRight,
                backcord_iced_kit::i18n::tr("Move Later").to_owned(),
                Message::Write(Write::Uploads(Event::Move(aside, index, true))),
            ));
        }
    }
    // Discord's Modify Attachment: its name, description and spoiler.
    buttons = buttons.push(disc_button(
        ctx,
        Icon::Pencil,
        backcord_iced_kit::i18n::tr("Modify Attachment").to_owned(),
        Message::ModifyAttachment(crate::modify_attachment::Event::Open(aside, index)),
    ));
    if can_spoil {
        buttons = buttons.push(disc_button(
            ctx,
            if file.spoiler {
                Icon::EyeOff
            } else {
                Icon::Eye
            },
            if file.spoiler {
                backcord_iced_kit::i18n::t(format!("Stop covering {}", file.name))
            } else {
                backcord_iced_kit::i18n::t(format!("Mark {} as a spoiler", file.name))
            },
            Message::Write(Write::Uploads(if aside {
                Event::SpoilerAside(index)
            } else {
                Event::Spoiler(index)
            })),
        ));
    }
    buttons = buttons.push(disc_button(
        ctx,
        Icon::X,
        backcord_iced_kit::i18n::t(format!("Remove {}", file.name)),
        Message::Write(Write::Uploads(if aside {
            Event::UnstageAside(index)
        } else {
            Event::Unstage(index)
        })),
    ));
    stack![
        tile,
        container(buttons)
            .width(TILE.width)
            .padding(4)
            .align_x(Alignment::End),
        container(order).width(TILE.width).padding(Padding {
            top: 6.0 + TILE_PICTURE - TILE_BUTTON - 4.0,
            right: 8.0,
            bottom: 0.0,
            left: 8.0,
        })
    ]
    .into()
}

/// A tile's round button, white on a dark disc.
fn disc_button<'a>(
    ctx: crate::ctx::Ctx<'a>,
    icon: Icon,
    label: String,
    message: Message,
) -> Element<'a, Message> {
    let face = ctx.look.glyph(icon, 16, Color::WHITE);
    // The file goes with its X.
    let face = if icon == Icon::X { face.exact() } else { face };
    let face = face.boxed(TILE_BUTTON);
    let lit = crate::theme::mix(DISC, Color::WHITE, 0.85);
    let face = button(face)
        .padding(0)
        .width(TILE_BUTTON)
        .height(TILE_BUTTON)
        .on_press(message)
        .style(lit_style(Some(DISC), lit, TILE_BUTTON / 2.0))
        .by_keys(label.as_str(), ctx.look.theme.text);
    iced::widget::tooltip(
        face,
        controls::tip(ctx.look.theme, label),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// Discord's card over the dimmed window while files are dragged over
/// it, or why a drop didn't go.
pub fn drop_view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let state = ctx.state;
    let aside = ctx.uploads.drop.aside && thread_shown(ctx);
    let dragging = ctx.uploads.drop.dragging
        && if aside {
            state.aside_can_attach()
        } else {
            state.can_attach()
        };
    if !dragging && ctx.uploads.drop.refusal.is_none() {
        return None;
    }
    let ground = if dragging { theme.accent } else { theme.danger };
    let ink = crate::theme::ink_on(ground, theme.on_accent);
    let mut lines = column![container(ctx.look.glyph(Icon::File, 40, ink)).center_x(Length::Fill)]
        .spacing(8)
        .padding(Padding {
            top: 24.0,
            right: 20.0,
            bottom: 20.0,
            left: 20.0,
        })
        .align_x(Alignment::Center);
    if dragging {
        lines = lines
            .push(
                row![
                    text(backcord_iced_kit::i18n::tr("Upload to "))
                        .size(20)
                        .color(ink),
                    crate::elide::elide(if aside {
                        state
                            .aside_room()
                            .map(|room| state.destination(room))
                            .unwrap_or_default()
                    } else {
                        state.upload_destination()
                    })
                    .size(20)
                    .font(BOLD)
                    .color(ink),
                ]
                .width(Length::Shrink),
            )
            .push(
                text(backcord_iced_kit::i18n::tr(
                    if !goes_at_once(state, aside) {
                        "You can add comments before uploading."
                    } else if ctx.uploads.drop.direct {
                        "Let go to send right away."
                    } else {
                        "You can add comments before uploading. Hold Shift to send right away."
                    },
                ))
                .size(16)
                .color(ink)
                .align_x(Alignment::Center),
            );
    } else if let Some((title, help)) = &ctx.uploads.drop.refusal {
        lines = lines
            .push(
                text(title.clone())
                    .size(20)
                    .font(BOLD)
                    .color(ink)
                    .align_x(Alignment::Center),
            )
            .push(
                text(help.clone())
                    .size(16)
                    .color(ink)
                    .align_x(Alignment::Center),
            )
            .push(
                container(controls::action(
                    theme,
                    backcord_iced_kit::i18n::tr("Got It"),
                    controls::Kind::Plain,
                    Some(Message::Write(Write::Uploads(Event::Understood))),
                ))
                .padding(Padding::ZERO.top(8)),
            );
    }
    let frame_ink = Color { a: 0.6, ..ink };
    let framed = container(lines)
        .width(Length::Fill)
        .style(move |_| container::Style {
            border: Border {
                color: frame_ink,
                width: 2.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        });
    let card = container(framed)
        .padding(8)
        .width(CARD)
        .style(move |_| container::Style {
            shadow: card_shadow(),
            ..rounded(ground, 10)
        });
    Some(
        iced::widget::mouse_area(
            container(card)
                .center(Length::Fill)
                .style(|_| crate::style::fill(backcord_iced_kit::style::shade(DROP_DIM))),
        )
        .on_press(Message::Write(Write::Uploads(Event::Understood)))
        .into(),
    )
}

#[cfg(test)]
mod tests {
    /// Split Large Files staged the first of a file's parts and left the
    /// others out when they didn't all fit beside what waited.
    #[test]
    fn a_files_parts_go_all_or_none() {
        assert!(super::parts_fit(4, 6));
        assert!(!super::parts_fit(5, 6));
    }

    #[test]
    fn a_preview_reads_no_file_past_its_most() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("large.png");
        std::fs::write(&path, [7u8; 100]).unwrap();
        assert_eq!(super::read_up_to(&path, 100), Some(vec![7; 100]));
        assert_eq!(super::read_up_to(&path, 99), None);
        assert_eq!(super::read_up_to(&folder.path().join("none"), 99), None);
    }

    /// The copies made to upload go after two days, not before.
    #[test]
    fn only_old_copies_are_tidied_away() {
        let folder = tempfile::tempdir().unwrap();
        let days_ago = |name: &str, days: u64| {
            let path = folder.path().join(name);
            let file = std::fs::File::create(&path).unwrap();
            let ago = std::time::Duration::from_secs(days * 24 * 60 * 60);
            file.set_modified(std::time::SystemTime::now() - ago)
                .unwrap();
            path
        };
        let (old, new) = (days_ago("old.png", 3), days_ago("new.png", 1));
        let made = folder.path().join("made");
        std::fs::create_dir(&made).unwrap();
        super::tidy(folder.path());
        assert!(!old.exists() && new.exists() && made.exists());
        super::tidy(&folder.path().join("none"));
    }

    /// A long message's text sent as a file doesn't stay on the disk for
    /// want of another one.
    #[test]
    fn long_messages_files_are_tidied_as_backcord_starts() {
        assert!(super::COPIES.contains(&crate::composer::TEXT_FILES));
    }

    /// Compress Large Files: a picture too large comes back as a JPEG that
    /// fits, by its name; anything else isn't touched.
    #[test]
    fn a_large_picture_is_made_to_fit() {
        let folder = tempfile::tempdir().unwrap();
        let mut noisy = image::RgbImage::new(600, 400);
        for (x, y, pixel) in noisy.enumerate_pixels_mut() {
            *pixel = image::Rgb([
                (x * 7 % 256) as u8,
                (y * 13 % 256) as u8,
                ((x ^ y) % 256) as u8,
            ]);
        }
        let path = folder.path().join("cat.png");
        noisy.save(&path).unwrap();
        let limit = std::fs::metadata(&path).unwrap().len() / 3;
        let made = super::shrunk(&path, limit, folder.path()).expect("made smaller");
        assert!(made.ends_with("cat.jpg"));
        assert!(std::fs::metadata(&made).unwrap().len() <= limit);
        let text = folder.path().join("notes.txt");
        std::fs::write(&text, "x".repeat(1000)).unwrap();
        assert_eq!(super::shrunk(&text, 10, folder.path()), None);
    }
}
