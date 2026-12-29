//! Modify Attachment: a file waiting to go with the next message, from its
//! tile's pencil, as Discord's attachment modal has it: its Filename, its
//! Description (Alt Text) for a picture, and Mark as spoiler where the room
//! has spoilers, then Cancel and Save. Save hands them to the core
//! (`Action::ModifyStagedIn`), which sends the name and the description with
//! the file. A still picture can go smaller or as another format, chosen
//! here: it's written again as Save is pressed, in its place. What's being
//! written is the window's, from Open to Save or Close; Escape or a click
//! outside closes it.

use std::sync::atomic::{AtomicU64, Ordering};

use backcord_core::{
    application::{Action, AppState},
    clips::shrink::{self, Format},
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Element, Task,
    widget::{operation, text},
};

use crate::{
    app::{App, Message},
    controls::{self, Kind, action},
    ctx::Ctx,
    dialog::buttons,
    form,
};

const WIDTH: f32 = 440.0;
const NAME_FIELD: &str = "attachment-name";
const DESCRIPTION_FIELD: &str = "attachment-description";
const ZIP_FIELD: &str = "attachment-zip-password";
/// Encrypted Archives' shortest password.
pub const ZIP_SHORTEST: usize = 8;
/// Numbers Encrypted Archives' packings, made off the window's thread.
static JOBS: AtomicU64 = AtomicU64::new(0);
/// Set in the number of a picture being written again, not packed.
const REWRITES: u64 = 1 << 63;
/// Where those are written, in the temporary folder.
pub(crate) const REWRITTEN: &str = "backcord-rewritten";
/// The sizes a picture can go at, in percent of its sides.
const SIZES: [u32; 4] = [100, 75, 50, 25];
/// The longest description Discord takes.
pub const DESCRIPTION_MOST: usize = 1024;

/// The dialog while it's open: which file (the thread beside's with
/// `aside`), and what's written. It keeps to its file though another room
/// shows by then, or the files before it went.
#[derive(Debug, PartialEq)]
pub struct Shown {
    pub aside: bool,
    pub index: usize,
    /// The room it waits in, and where the file is.
    room: String,
    path: std::path::PathBuf,
    pub name: String,
    pub description: String,
    pub spoiler: bool,
    /// A picture, which takes a description.
    image: bool,
    /// A GIF, which may move.
    moves: bool,
    /// Encrypted Archives' password, as it's typed.
    pub zip_password: String,
    /// How large a still picture is, once read; none for any other file.
    pub measured: Option<(u32, u32)>,
    /// The size chosen, among [`SIZES`], and the format; none for its own.
    pub size: usize,
    pub format: Option<Format>,
}

impl Shown {
    /// Where its file is now among those waiting in its room; none once it
    /// went.
    fn place(&self, state: &AppState) -> Option<usize> {
        let files = state.staged_in(&self.room);
        if files
            .get(self.index)
            .is_some_and(|file| file.path == self.path)
        {
            return Some(self.index);
        }
        files.iter().position(|file| file.path == self.path)
    }

    /// The percent and the format its picture is to be written again at; none
    /// when it goes as it is.
    fn rewrite(&self) -> Option<(u32, Format)> {
        self.measured?;
        let own = Format::of(&self.path.to_string_lossy());
        let format = self.format.or(own)?;
        let percent = SIZES.get(self.size).copied().unwrap_or(100);
        (percent != 100 || Some(format) != own).then_some((percent, format))
    }
}

/// Whether the packing `job` is of a picture being written again.
pub fn rewrites(job: u64) -> bool {
    job & REWRITES != 0
}

/// `name` with the extension of `format`.
fn named(name: &str, format: Format) -> String {
    let stem = match name.rsplit_once('.') {
        Some((stem, _)) if Format::of(name).is_some() && !stem.is_empty() => stem,
        _ => name,
    };
    if Format::of(name) == Some(format) {
        return name.to_owned();
    }
    format!("{stem}.{}", format.extension())
}

/// The picture at `path` written again, called `name`, in a folder of its own.
fn rewritten(
    path: &std::path::Path,
    name: &str,
    (percent, format): (u32, Format),
    job: u64,
) -> Result<std::path::PathBuf, String> {
    let failed = || "BACKCORD couldn't save the picture.".to_owned();
    let data = std::fs::read(path).map_err(|_| failed())?;
    let made = shrink::rewritten(&data, percent, format).map_err(|error| {
        tracing::warn!(
            error = format!("{error:#}"),
            "could not write a picture again"
        );
        failed()
    })?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let folder = std::env::temp_dir()
        .join(REWRITTEN)
        .join(format!("{stamp:x}-{}", job & !REWRITES));
    // What no file's name may have here.
    let name = name.replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "_");
    let to = folder.join(named(&name, format));
    std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(&to, made))
        .map_err(|_| failed())?;
    Ok(to)
}

/// Paste Size, in Plugins: the picture `path`, just pasted in `room`, opens
/// here at once, for its size and format to be chosen.
pub fn pasted(app: &mut App, room: &str, path: &std::path::Path) -> Task<Message> {
    use crate::settings::compose_extras_page::{ComposeExtras, is_on};
    if !is_on(&app.layout.prefs, ComposeExtras::PasteSize)
        || Format::of(&path.to_string_lossy()).is_none()
    {
        return Task::none();
    }
    let state = app.client.state();
    let aside = state.composer_room(false).as_deref() != Some(room);
    if aside && state.composer_room(true).as_deref() != Some(room) {
        return Task::none();
    }
    let files = state.staged_in(room);
    match files.iter().rposition(|file| file.path == path) {
        Some(index) => update(app, Event::Open(aside, index)),
        None => Task::none(),
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A tile's pencil: the file at this place of the next message, the
    /// thread beside's with `true`.
    Open(bool, usize),
    Close,
    Name(String),
    Description(String),
    Spoiler(bool),
    Save,
    /// Encrypted Archives: the password typed, and Encrypt as ZIP.
    ZipPassword(String),
    Zip,
    /// How large the picture at this path is.
    Measured(std::path::PathBuf, Option<(u32, u32)>),
    /// The size chosen, by its place, and the format, by its own after the
    /// picture's.
    Size(usize),
    Format(usize),
    /// The ZIP of this packing, or why there's none.
    Zipped(u64, Result<std::path::PathBuf, String>),
}

fn message(event: Event) -> Message {
    Message::ModifyAttachment(event)
}

/// Closes the dialog as Edit Image takes its place: what's written there of
/// the file at `path`, if any of it isn't saved yet.
pub fn set_aside(app: &mut App, path: &std::path::Path) -> Option<Shown> {
    let shown = app.modify_attachment.take()?;
    let state = app.client.state();
    let file = shown
        .place(state)
        .and_then(|index| state.staged_in(&shown.room).get(index))
        .filter(|file| file.path == path)?;
    let unsaved = shown.name != file.name
        || shown.description != file.description
        || shown.spoiler != file.spoiler
        || shown.size != 0
        || shown.format.is_some()
        || !shown.zip_password.is_empty();
    unsaved.then_some(shown)
}

/// Edit Image is done with the file `shown`, set aside by [`set_aside`], is
/// of, now the picture at `made` if that took its place. A password typed and
/// not used yet opens the dialog again with it: the picture would go
/// unencrypted. None when there's no password, or no file.
pub fn reopen(app: &mut App, mut shown: Shown, made: &std::path::Path) -> Option<Task<Message>> {
    if shown.zip_password.is_empty() {
        return None;
    }
    let files = app.client.state().staged_in(&shown.room);
    // It has what was written already.
    if let Some(file) = files.iter().find(|file| file.path == made) {
        shown.path.clone_from(&file.path);
        shown.name.clone_from(&file.name);
        shown.description.clone_from(&file.description);
        shown.spoiler = file.spoiler;
        shown.image = file.image;
        // It's written as a still.
        shown.moves = false;
        // Another picture, of another size.
        (shown.measured, shown.size, shown.format) = (None, 0, None);
    }
    shown.index = shown.place(app.client.state())?;
    app.modify_attachment = Some(shown);
    Some(operation::focus(ZIP_FIELD))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Open(aside, index) => {
            let state = app.client.state();
            let staged = if aside {
                state.aside_staged()
            } else {
                state.staged()
            };
            let Some((file, room)) = staged.get(index).zip(state.composer_room(aside)) else {
                return Task::none();
            };
            let path = file.path.clone();
            app.modify_attachment = Some(Shown {
                aside,
                index,
                room,
                path: path.clone(),
                name: file.name.clone(),
                description: file.description.clone(),
                spoiler: file.spoiler,
                image: file.image,
                moves: file
                    .path
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("gif")),
                zip_password: String::new(),
                measured: None,
                size: 0,
                format: None,
            });
            let focus = operation::focus(NAME_FIELD);
            if Format::of(&path.to_string_lossy()).is_none() {
                return focus;
            }
            let read = path.clone();
            let measure = Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || shrink::measured(&read))
                        .await
                        .ok()
                        .flatten()
                },
                move |size| message(Event::Measured(path, size)),
            );
            Task::batch([focus, measure])
        }
        Event::Close => {
            app.modify_attachment = None;
            crate::composer::refocus(app)
        }
        Event::Save => {
            let Some(shown) = app.modify_attachment.take() else {
                return Task::none();
            };
            let mut writing = Task::none();
            if let Some(index) = shown.place(app.client.state()) {
                let (rewrite, room) = (shown.rewrite(), shown.room);
                app.client.dispatch(Action::ModifyStagedIn {
                    room: room.clone(),
                    index,
                    name: shown.name,
                    description: shown.description,
                    spoiler: shown.spoiler,
                });
                if let Some(how) = rewrite {
                    writing = write_again(app, room, index, how);
                }
            }
            Task::batch([writing, app.sync(), crate::composer::refocus(app)])
        }
        Event::Name(name) => {
            if let Some(shown) = &mut app.modify_attachment {
                shown.name = name;
            }
            Task::none()
        }
        Event::Description(description) => {
            if let Some(shown) = &mut app.modify_attachment {
                shown.description = description.chars().take(DESCRIPTION_MOST).collect();
            }
            Task::none()
        }
        Event::ZipPassword(password) => {
            if let Some(shown) = &mut app.modify_attachment {
                shown.zip_password = password;
            }
            Task::none()
        }
        Event::Zip => {
            let Some(shown) = app
                .modify_attachment
                .take_if(|shown| shown.zip_password.chars().count() >= ZIP_SHORTEST)
            else {
                return Task::none();
            };
            let state = app.client.state();
            // One being packed already keeps its password.
            let Some((index, file)) = shown
                .place(state)
                .and_then(|index| Some((index, state.staged_in(&shown.room).get(index)?)))
                .filter(|(_, file)| file.packing.is_none())
            else {
                return crate::composer::refocus(app);
            };
            let (path, name) = (file.path.clone(), file.name.clone());
            let job = JOBS.fetch_add(1, Ordering::Relaxed);
            app.client.dispatch(Action::ZipStaged {
                room: shown.room,
                index,
                job,
            });
            let pack = Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let folder = std::env::temp_dir().join("backcord-encrypted-zips");
                        backcord_core::security::encrypted_zip(
                            &path,
                            &name,
                            &shown.zip_password,
                            &folder,
                        )
                    })
                    .await
                    .unwrap_or_else(|_| Err("BACKCORD couldn't read the file.".into()))
                },
                move |made| message(Event::Zipped(job, made)),
            );
            Task::batch([pack, app.sync(), crate::composer::refocus(app)])
        }
        Event::Measured(path, size) => {
            if let Some(shown) = &mut app.modify_attachment
                && shown.path == path
            {
                shown.measured = size;
            }
            Task::none()
        }
        Event::Size(size) => {
            if let Some(shown) = &mut app.modify_attachment {
                shown.size = size;
            }
            Task::none()
        }
        Event::Format(format) => {
            if let Some(shown) = &mut app.modify_attachment {
                let before = format.checked_sub(1);
                shown.format = before.and_then(|at| Format::ALL.get(at).copied());
            }
            Task::none()
        }
        Event::Zipped(job, made) => {
            app.client.dispatch(Action::StagedZipped { job, made });
            app.sync()
        }
        Event::Spoiler(on) => {
            if let Some(shown) = &mut app.modify_attachment {
                shown.spoiler = on;
            }
            Task::none()
        }
    }
}

/// The picture at `index` of `room`'s next message is written again off the
/// window's thread; the message waits for it, as for a ZIP being packed.
fn write_again(app: &mut App, room: String, index: usize, how: (u32, Format)) -> Task<Message> {
    let Some((path, name)) = app
        .client
        .state()
        .staged_in(&room)
        .get(index)
        .filter(|file| file.packing.is_none())
        .map(|file| (file.path.clone(), file.name.clone()))
    else {
        return Task::none();
    };
    let job = JOBS.fetch_add(1, Ordering::Relaxed) | REWRITES;
    app.client.dispatch(Action::ZipStaged { room, index, job });
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || rewritten(&path, &name, how, job))
                .await
                .unwrap_or_else(|_| Err("BACKCORD couldn't save the picture.".into()))
        },
        move |made| message(Event::Zipped(job, made)),
    )
}

/// The dialog, while it's open.
pub fn view<'a>(shown: Option<&'a Shown>, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = shown?;
    let theme = ctx.look.theme;
    let spoilers = ctx
        .state
        .rooms
        .iter()
        .any(|room| room.id == shown.room && room.capabilities.spoilers);
    let mut body = vec![
        ctx.look
            .dialog_head(tr("Modify Attachment"), message(Event::Close)),
        form::heading(theme, tr("Filename")),
        form::field(theme, NAME_FIELD, "", &shown.name)
            .padding([8.0, 10.0])
            .on_input(|name| message(Event::Name(name)))
            .on_submit(message(Event::Save))
            .into(),
    ];
    if shown.image {
        body.push(form::heading(theme, tr("Description (Alt Text)")));
        body.push(
            form::field(
                theme,
                DESCRIPTION_FIELD,
                tr("Add a description"),
                &shown.description,
            )
            .padding([8.0, 10.0])
            .on_input(|description| message(Event::Description(description)))
            .on_submit(message(Event::Save))
            .into(),
        );
        body.push(
            text(tr(
                "Image descriptions are used to describe images for screen readers.",
            ))
            .size(12)
            .color(theme.muted)
            .into(),
        );
    }
    // How large and as what it goes, for a still picture.
    if let Some(size) = shown.measured {
        let percent = SIZES.get(shown.size).copied().unwrap_or(100);
        let (width, height) = shrink::scaled(size, percent);
        body.push(form::beside(
            form::heading(theme, tr("SIZE")),
            text(format!("{width} × {height}"))
                .size(12)
                .color(theme.muted),
        ));
        body.push(controls::choices(
            theme,
            &["100%", "75%", "50%", "25%"],
            shown.size,
            |size| message(Event::Size(size)),
        ));
        body.push(form::heading(theme, tr("FORMAT")));
        let chosen = Format::ALL
            .iter()
            .position(|format| Some(*format) == shown.format)
            .map_or(0, |at| at + 1);
        let [png, jpeg, webp] = Format::ALL.map(Format::name);
        body.push(controls::choices(
            theme,
            &[tr("As it is"), png, jpeg, webp],
            chosen,
            |format| message(Event::Format(format)),
        ));
    }
    // Edit Image: the picture cut and turned, and with Image Markup, in
    // Plugins, drawn on. It's written as a still, so a GIF isn't offered it.
    let draws = crate::image_extras::markup(&ctx.layout.prefs);
    if shown.image && (draws || !shown.moves) {
        // Its editor takes the file from the composer on screen.
        let place = shown.place(ctx.state).filter(|_| {
            ctx.state.composer_room(shown.aside).as_deref() == Some(shown.room.as_str())
        });
        body.push(
            action(
                theme,
                if draws {
                    tr("Crop and Draw…")
                } else {
                    tr("Crop and Rotate…")
                },
                Kind::Plain,
                place.map(|index| {
                    Message::ImageExtras(crate::image_extras::Event::Markup(
                        crate::image_markup::Event::Open(shown.aside, index),
                    ))
                }),
            )
            .into(),
        );
    }
    if spoilers {
        body.push(
            form::switch(
                tr("Mark as spoiler"),
                shown.spoiler,
                Some(message(Event::Spoiler(!shown.spoiler))),
            )
            .view(ctx.look),
        );
    }
    // Encrypted Archives, in Settings › Security.
    if backcord_core::security::encrypted_archives() {
        let short = shown.zip_password.chars().count() < ZIP_SHORTEST;
        body.push(form::heading(theme, tr("ENCRYPTED ZIP")));
        body.push(form::beside(
            form::field(
                theme,
                ZIP_FIELD,
                tr("Password, at least 8 characters"),
                &shown.zip_password,
            )
            .secure(true)
            .padding([8.0, 10.0])
            .on_input(|password| message(Event::ZipPassword(password)))
            .on_submit(message(Event::Zip)),
            action(
                theme,
                tr("Encrypt as ZIP"),
                Kind::Plain,
                (!short).then(|| message(Event::Zip)),
            ),
        ));
        body.push(
            text(tr("The file goes as a ZIP encrypted with AES-256, which 7-Zip and WinRAR open with the password. Give the password another way, not in the same chat."))
                .size(12)
                .color(theme.muted)
                .into(),
        );
    }
    body.push(buttons([
        action(
            theme,
            tr("Cancel"),
            Kind::Plain,
            Some(message(Event::Close)),
        )
        .into(),
        action(theme, tr("Save"), Kind::Primary, Some(message(Event::Save))).into(),
    ]));
    Some(ctx.look.framed(body, WIDTH, message(Event::Close)))
}
