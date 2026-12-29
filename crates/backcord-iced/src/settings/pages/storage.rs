//! Advanced's Storage: what BACKCORD takes on this disk, part by part, and
//! Clean for each part that comes back by itself. Nothing is looked at until
//! it's asked for, and then on a thread of its own. What can't come back, or
//! not all of it, is asked about first; what only its owner should delete
//! (clips, fonts, other accounts) is counted and never cleaned here.

use std::path::{Path, PathBuf};

use backcord_core::{
    media_cache::{self, Clearing, Kind as PictureKind, Kinds},
    slow_frames,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Task,
    widget::{column, row, text},
};

use super::advanced::size_text;
use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::Cx,
    form,
    settings::{Event as SettingsEvent, Page, Section, Settings},
};

/// A part of what's kept, in the order they show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Pictures,
    Played,
    Chats,
    Gifs,
    Web,
    Logs,
    Clips,
    Fonts,
    Accounts,
    Rest,
}

/// Whether a file of this name says why BACKCORD closed, or when its window
/// stopped answering.
fn is_report(name: &str) -> bool {
    name.starts_with("crash-") || name.starts_with(backcord_core::hang_watch::PREFIX)
}

/// Between a folder's name and the number it's moved aside with.
const ASIDE: &str = ".wiped-";

impl Part {
    pub const ALL: [Part; 10] = [
        Part::Pictures,
        Part::Played,
        Part::Chats,
        Part::Gifs,
        Part::Web,
        Part::Logs,
        Part::Clips,
        Part::Fonts,
        Part::Accounts,
        Part::Rest,
    ];

    /// The part a file or folder of the data folder is of, by its name.
    fn of(name: &str) -> Part {
        match name {
            "discord-media" | "discord-pictures" | "discord-previews" => Part::Pictures,
            "discord-videos" => Part::Played,
            "discord-messages" | "discord-profiles" => Part::Chats,
            "discord-gifs" | "discord-gif-home" | "discord-gif-home.json" => Part::Gifs,
            "cache" => Part::Web,
            "backcord.log" | slow_frames::FILE => Part::Logs,
            "fonts" | "emojiplus" | "emojiplus-packs" => Part::Fonts,
            "windows" => Part::Accounts,
            _ if is_report(name) => Part::Logs,
            _ => Part::Rest,
        }
    }

    /// What Clean moves aside and deletes; the pictures are the cache's own
    /// to clear, and of the logs only the reports and the slow frames noted go.
    fn cleaned(self) -> &'static [&'static str] {
        match self {
            Part::Played => &["discord-videos"],
            Part::Chats => &["discord-messages", "discord-profiles"],
            Part::Gifs => &["discord-gifs", "discord-gif-home", "discord-gif-home.json"],
            Part::Web => &["cache"],
            Part::Pictures
            | Part::Logs
            | Part::Clips
            | Part::Fonts
            | Part::Accounts
            | Part::Rest => &[],
        }
    }

    /// Whether Clean is offered.
    fn cleans(self) -> bool {
        matches!(self, Part::Pictures | Part::Logs) || !self.cleaned().is_empty()
    }

    fn name(self) -> &'static str {
        match self {
            Part::Pictures => tr("Pictures"),
            Part::Played => tr("Videos and sounds played"),
            Part::Chats => tr("Recent chats and profiles"),
            Part::Gifs => tr("GIF previews"),
            Part::Web => tr("Web pages and Activities"),
            Part::Logs => tr("Log, crash and hang reports"),
            Part::Clips => tr("Clips"),
            Part::Fonts => tr("Fonts and emoji packs"),
            Part::Accounts => tr("Windows of other accounts"),
            Part::Rest => tr("Everything else"),
        }
    }

    fn about(self) -> &'static str {
        match self {
            Part::Pictures => {
                tr("Avatars, emoji, stickers and previews. They download again as they show.")
            }
            Part::Played => tr("Kept until BACKCORD closes, so playing them again is instant."),
            Part::Chats => tr("The messages and profiles shown lately, so they open at once."),
            Part::Gifs => tr("The GIF picker's thumbnails. They download again as they show."),
            Part::Web => tr("What the built-in browser keeps for videos, Activities and checks."),
            Part::Logs => tr(
                "The log keeps to its own size and stays; Clean deletes the crash and hang reports and the slow frames noted.",
            ),
            Part::Clips => tr("Your clips and screenshots. Delete them one by one in Clips."),
            Part::Fonts => tr("Those you downloaded. Their plug-ins remove them."),
            Part::Accounts => tr("Each account opened in its own window keeps its own data."),
            Part::Rest => tr("Your settings, logins, drafts, plug-ins and what they save."),
        }
    }

    /// What's asked before cleaning what may not all come back.
    fn question(self) -> Option<&'static str> {
        match self {
            Part::Chats => Some(tr(
                "Delete the recent chats kept on this PC? Discord still has them, but searching on this PC finds nothing until you open them again, and messages deleted since are gone.",
            )),
            Part::Web => Some(tr(
                "Delete what web pages and Activities keep on this PC? You may have to sign in to them again, and an Activity can forget what it saved here.",
            )),
            Part::Logs => Some(tr(
                "Delete the crash and hang reports and the slow frames noted? They don't come back, and they help find out why BACKCORD closed or stopped answering.",
            )),
            _ => None,
        }
    }
}

/// How many bytes each part takes, by its place in [`Part::ALL`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Taken([u64; Part::ALL.len()]);

impl Taken {
    pub fn of(&self, part: Part) -> u64 {
        self.0[part as usize]
    }
}

/// Storage as it shows: what was counted, if it was; whether it's counting
/// or cleaning; the part asked about; and whether some of what was cleaned
/// was in use.
#[derive(Debug, Default)]
pub struct State {
    pub taken: Option<Taken>,
    pub busy: bool,
    pub asking: Option<Part>,
    pub in_use: bool,
    /// What kinds of pictures are kept, once read; which read of them is the
    /// last, as one begun before the pictures were cleaned says nothing now;
    /// and whether it's still going.
    pub kinds: Option<Kinds>,
    read: u32,
    reading: bool,
}

impl State {
    /// The read of the pictures' kinds that goes with cleaning `part`, or
    /// with a count alone. It opens every picture, so cleaning another part
    /// keeps what's known, and a count during a read waits for that one.
    fn reads(&mut self, part: Option<Part>) -> Option<u32> {
        match part {
            Some(Part::Pictures) => self.kinds = None,
            None if !self.reading => {}
            _ => return None,
        }
        self.read += 1;
        self.reading = true;
        Some(self.read)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Event {
    /// Show what takes space, or count it again.
    Count,
    /// Clean, or its question.
    Ask(Part),
    Cancel,
    Clean(Part),
    /// What there is now, and whether all that was to go went.
    Counted(Taken, bool),
    /// What kinds the pictures are of, by the number of its read.
    Kinds(u32, Kinds),
}

fn message(event: Event) -> Message {
    Message::Settings(SettingsEvent::Storage(event))
}

/// The bytes of the file at `path`, or of all that's under the folder there.
/// Links aren't followed: what they lead to is elsewhere's.
fn size(path: &Path) -> u64 {
    let mut bytes = 0;
    let mut left = vec![path.to_owned()];
    while let Some(path) = left.pop() {
        let Ok(found) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if found.is_file() {
            bytes += found.len();
        } else if found.is_dir()
            && let Ok(entries) = std::fs::read_dir(&path)
        {
            left.extend(entries.flatten().map(|entry| entry.path()));
        }
    }
    bytes
}

/// What each part takes in the data folder `root` and the clips' folder.
pub fn count(root: &Path, clips: Option<&Path>) -> Taken {
    let mut taken = Taken::default();
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            // On its way out already.
            if !name.contains(ASIDE) {
                taken.0[Part::of(&name) as usize] += size(&entry.path());
            }
        }
    }
    // Moved to another disk, they still count.
    if let media_cache::Place::Moved(folder) = media_cache::place() {
        taken.0[Part::Pictures as usize] += size(&folder);
    }
    if let Some(clips) = clips {
        let saved = backcord_core::clips::list(clips);
        taken.0[Part::Clips as usize] += saved.iter().map(|clip| clip.bytes).sum::<u64>();
    }
    taken
}

/// Deletes what `part` cleans in `root`; false when some of it is in use and
/// stays. A folder is moved aside whole first, so BACKCORD never finds one
/// half gone, and Windows moves none that a file is open in.
pub fn clean(root: &Path, part: Part) -> bool {
    let mut whole = true;
    let entries = || std::fs::read_dir(root).into_iter().flatten().flatten();
    if part == Part::Logs {
        // With what's noted since it was written, or it would be back.
        whole &= slow_frames::clear(root);
        for entry in entries() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if is_report(&name) && name.ends_with(".txt") {
                whole &= std::fs::remove_file(entry.path()).is_ok();
            }
        }
    }
    for name in part.cleaned() {
        let kept = root.join(name);
        if std::fs::symlink_metadata(&kept).is_ok() {
            let aside = (0_u32..)
                .map(|number| root.join(format!("{name}{ASIDE}{number}")))
                .find(|aside| std::fs::symlink_metadata(aside).is_err());
            whole &= aside.is_some_and(|aside| std::fs::rename(&kept, aside).is_ok());
        }
        // This one, and any a clean before didn't get to delete.
        let prefix = format!("{name}{ASIDE}");
        for entry in entries() {
            if !entry.file_name().to_string_lossy().starts_with(&prefix) {
                continue;
            }
            let path = entry.path();
            let folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
            let gone = if folder {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            if let Err(error) = gone {
                tracing::warn!(%error, "could not delete all that was cleaned");
            }
        }
    }
    whole
}

/// Cleans `part`, if one is given, and counts once the pictures being
/// `cleared` are gone, away from the window.
fn work(
    root: PathBuf,
    clips: Option<PathBuf>,
    part: Option<Part>,
    cleared: Clearing,
) -> Task<Message> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                cleared.wait();
                let whole = part.is_none_or(|part| clean(&root, part));
                (count(&root, clips.as_deref()), whole)
            })
            .await
            .unwrap_or_default()
        },
        |(taken, whole)| message(Event::Counted(taken, whole)),
    )
}

/// Reads what kinds the pictures are of, away from the window.
fn read_kinds(read: u32) -> Task<Message> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(media_cache::kinds)
                .await
                .unwrap_or_default()
        },
        move |kinds| message(Event::Kinds(read, kinds)),
    )
}

/// A line for each kind of picture there is, with what it takes.
fn kind_lines(kinds: &Kinds) -> impl Iterator<Item = String> {
    let counted = PictureKind::ALL.map(|kind| (kind, kinds.of(kind)));
    let some = counted.into_iter().filter(|(_, (_, files))| *files > 0);
    some.map(|(kind, (bytes, files))| {
        let name = match kind {
            PictureKind::WebP => "WebP",
            PictureKind::Lossless => tr("WebP without loss"),
            PictureKind::MovingWebP => tr("Moving WebP"),
            PictureKind::Gif => "GIF",
            PictureKind::MovingPng => tr("Moving PNG"),
            PictureKind::Other => tr("Other pictures"),
        };
        let taken = t(format!("{} in {files} files", size_text(bytes)));
        format!("{name}: {taken}")
    })
}

impl Settings {
    pub(in crate::settings) fn storage_event(
        &mut self,
        event: Event,
        cx: &Cx<'_>,
    ) -> Task<Message> {
        let storage = &mut self.storage;
        let part = match event {
            Event::Counted(taken, whole) => {
                storage.taken = Some(taken);
                storage.busy = false;
                storage.in_use = !whole;
                return Task::none();
            }
            Event::Kinds(read, kinds) => {
                if read == storage.read {
                    storage.kinds = Some(kinds);
                    storage.reading = false;
                }
                return Task::none();
            }
            Event::Cancel => {
                storage.asking = None;
                return Task::none();
            }
            Event::Ask(part) if part.question().is_some() => {
                storage.asking = Some(part);
                return Task::none();
            }
            _ if storage.busy => return Task::none(),
            Event::Count => None,
            Event::Ask(part) | Event::Clean(part) => Some(part),
        };
        storage.asking = None;
        storage.in_use = false;
        storage.busy = true;
        let cleared = if part == Some(Part::Pictures) {
            media_cache::clear()
        } else {
            Clearing::default()
        };
        let read = storage.reads(part);
        let root = cx.client.root().to_owned();
        let sizes = work(root, cx.layout.clips.folder(), part, cleared);
        // The sizes show first: the kinds take longer.
        match read {
            Some(read) => sizes.chain(read_kinds(read)),
            None => sizes,
        }
    }
}

impl<'a> Page<'a> {
    /// Storage: a button to count, then a row for each part.
    pub(super) fn storage(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let storage = &self.s.storage;
        let button =
            |label: &'static str, kind: Kind, event: Option<Event>| -> Element<'a, Message> {
                action(theme, label, kind, event.map(message))
                    .small()
                    .into()
            };
        let mut parts = vec![
            form::heading(theme, tr("STORAGE")),
            form::note(
                theme,
                tr(
                    "What BACKCORD takes on this disk, part by part. Clean deletes what comes back by itself, and asks first where not all of it does.",
                ),
            ),
        ];
        if let Some(taken) = &storage.taken {
            parts.extend(Part::ALL.map(|part| self.storage_part(part, taken.of(part))));
        }
        if storage.in_use {
            parts.push(form::note(
                theme,
                tr("Some of it is in use and stays. Stop what's playing or close its window, then clean it again."),
            ));
        }
        let label = if storage.busy {
            tr("Counting…")
        } else if storage.taken.is_some() {
            tr("Count again")
        } else {
            tr("Show what takes space")
        };
        let count = (!storage.busy).then_some(Event::Count);
        parts.push(form::buttons([button(label, Kind::Plain, count)]));
        form::group(parts)
    }

    /// A part: its name and what it is, what it takes, and its button; or
    /// its question, once asked.
    fn storage_part(self, part: Part, bytes: u64) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let storage = &self.s.storage;
        let button =
            |label: &'static str, kind: Kind, message: Option<Message>| -> Element<'a, Message> {
                action(theme, label, kind, message).small().into()
            };
        let mut words = column![
            text(part.name()).size(15).color(theme.text),
            form::note(theme, part.about()),
        ]
        .spacing(2);
        if part == Part::Pictures
            && let Some(kinds) = &storage.kinds
        {
            words = words.extend(kind_lines(kinds).map(|line| form::note(theme, line)));
        }
        let mut end = row![text(size_text(bytes)).size(14).color(theme.secondary)]
            .spacing(12)
            .align_y(Alignment::Center);
        if part == Part::Clips {
            end = end.push(button(
                tr("Open Clips"),
                Kind::Plain,
                Some(Message::Settings(SettingsEvent::Open(Section::Clips))),
            ));
        } else if part.cleans() {
            let clean = (bytes > 0 && !storage.busy).then(|| message(Event::Ask(part)));
            end = end.push(button(tr("Clean"), Kind::Plain, clean));
        }
        let line = form::beside(words, end);
        match part.question().filter(|_| storage.asking == Some(part)) {
            None => line,
            Some(question) => {
                let delete = (!storage.busy).then(|| message(Event::Clean(part)));
                form::group([
                    line,
                    form::note(theme, question),
                    form::buttons([
                        button(tr("Delete"), Kind::Danger, delete),
                        button(tr("Cancel"), Kind::Ghost, Some(message(Event::Cancel))),
                    ]),
                ])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, file: &str, bytes: usize) {
        let file = root.join(file);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("made");
        std::fs::write(file, vec![0_u8; bytes]).expect("written");
    }

    #[test]
    fn each_part_is_counted_apart_and_only_the_one_cleaned_goes() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        put(root, "discord-media/small/a/b", 10);
        put(root, "discord-messages/1", 20);
        put(root, "discord-profiles/2", 5);
        put(root, "discord-gif-home.json", 7);
        put(root, "discord-gifs/x", 3);
        put(root, "crash-1.txt", 30);
        put(root, "hang-1.txt", 10);
        put(root, "slow-frames.json", 5);
        put(root, "crash-told", 1);
        put(root, "backcord.log", 100);
        put(root, "windows/7/layout.json", 9);
        put(root, "layout.json", 50);
        put(root, "discord-gifs.wiped-0/old", 1000);
        put(root, "saved/one.mp4", 60);
        put(root, "saved/notes.txt", 60);
        let clips = root.join("saved");
        let before = count(root, None);
        assert_eq!(before.of(Part::Pictures), 10);
        assert_eq!(before.of(Part::Chats), 25);
        assert_eq!(before.of(Part::Gifs), 10, "not what's on its way out");
        assert_eq!(before.of(Part::Logs), 146);
        assert_eq!(before.of(Part::Accounts), 9);
        assert_eq!(before.of(Part::Rest), 170);
        assert_eq!(before.of(Part::Clips), 0);
        assert_eq!(count(root, Some(&clips)).of(Part::Clips), 60);

        assert!(clean(root, Part::Gifs));
        assert!(clean(root, Part::Logs));
        let after = count(root, None);
        assert_eq!(after.of(Part::Gifs), 0);
        assert_eq!(after.of(Part::Logs), 101, "the log and what was told stay");
        assert!(!root.join("discord-gifs.wiped-0").exists());
        assert!(!root.join("discord-gifs.wiped-1").exists());
        for part in [Part::Pictures, Part::Chats, Part::Accounts, Part::Rest] {
            assert_eq!(after.of(part), before.of(part), "{part:?}");
        }
        // What isn't offered cleans nothing.
        for part in Part::ALL.into_iter().filter(|part| !part.cleans()) {
            assert!(clean(root, part));
        }
        assert_eq!(count(root, None), after);
    }

    #[test]
    fn the_pictures_are_read_again_only_when_they_may_have_changed() {
        let mut state = State::default();
        assert_eq!(state.reads(None), Some(1));
        assert_eq!(state.reads(None), None, "one is going");
        (state.kinds, state.reading) = (Some(Kinds::default()), false);
        assert_eq!(state.reads(Some(Part::Gifs)), None);
        assert!(state.kinds.is_some(), "what's known stays");
        assert_eq!(state.reads(Some(Part::Pictures)), Some(2));
        assert!(state.kinds.is_none());
        assert_eq!(state.reads(Some(Part::Pictures)), Some(3), "a newer one");
    }

    #[test]
    fn what_may_not_come_back_is_asked_about() {
        for part in [Part::Chats, Part::Web, Part::Logs] {
            assert!(part.question().is_some(), "{part:?}");
        }
        for (place, part) in Part::ALL.into_iter().enumerate() {
            assert_eq!(part as usize, place);
        }
    }
}
