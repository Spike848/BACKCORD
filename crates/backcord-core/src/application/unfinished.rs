//! What each Discord room's composer holds beside its draft (the message it
//! replies to, the edit under way, the files waiting) told to the backend as
//! it changes, which keeps it on disk (`discord_text/unfinished.rs`), and put
//! back as the room opens after a start. Nothing here sends anything.

use std::hash::{DefaultHasher, Hash, Hasher};

use super::*;
use crate::chat::{Unfinished, UnfinishedEdit, UnfinishedReply};

/// The most files kept of one room: Undo Send may put as many as a message
/// carries back beside as many added since.
const FILES: usize = 2 * chat::MAX_FILES;

const GONE: &str =
    "Files you had attached here were moved, changed or deleted, so they're no longer attached.";
const LARGER: &str = "Files you had attached here are larger than this conversation takes now, so they weren't attached again.";
const GONE_AND_LARGER: &str = "Some files you had attached here were moved, changed or deleted, and others are larger than this conversation takes now, so they weren't attached again.";

#[derive(Default)]
pub(super) struct Kept {
    /// What the backend was last told each room holds, as a hash.
    noted: HashMap<String, u64>,
    /// Edits an earlier run left, by room, until their message shows.
    edits: HashMap<String, UnfinishedEdit>,
    /// Files an earlier run left that are larger than their room takes now,
    /// by room.
    larger: HashMap<String, Larger>,
    /// What to say of a room's files once it's on screen.
    say: HashMap<String, &'static str>,
}

/// Files too large to go back in a composer: they stay kept on disk until
/// the person changes something there.
struct Larger {
    files: Vec<chat::Staged>,
    /// The mark of the reply and the files the room holds beside them.
    mark: Option<u64>,
}

/// An edit under way, open or still to come back.
#[derive(Hash)]
struct EditRef<'a> {
    item: &'a str,
    text: &'a str,
    own_files: usize,
    removed: &'a [usize],
    added: &'a [chat::Staged],
    silent: bool,
}

/// Whether anything was changed in an edit: one just opened isn't kept.
fn under_way(edit: &Editing) -> bool {
    edit.text.trim() != edit.original.trim() || !edit.removed.is_empty() || !edit.added.is_empty()
}

impl AppState {
    /// The edit an earlier run left, once it's open again with its message,
    /// for the window to open its field.
    pub fn edit_come_back(&self) -> Option<&Editing> {
        self.edit
            .as_ref()
            .filter(|edit| self.edit_back.as_ref() == Some(&edit.item))
    }
}

impl Application {
    /// The reply of a room's composer, or of what Undo Send holds for it.
    fn unfinished_reply(&self, room: &str) -> Option<&Compose> {
        self.state
            .compose
            .get(room)
            .or_else(|| self.sendguard_beside(room).find_map(|(compose, _)| compose))
    }

    /// The files of a room's composer, after those Undo Send holds for it.
    /// A new forum post's go with its form, which isn't kept. `larger` adds
    /// those too large to be there.
    fn unfinished_files(&self, room: &str, larger: bool) -> impl Iterator<Item = &chat::Staged> {
        let posting = self.state.new_posts.iter().any(|post| post.room == room);
        self.sendguard_beside(room)
            .flat_map(|(_, staged)| staged)
            .chain(self.state.staged.get(room).into_iter().flatten())
            .filter(move |file| !posting && file.packing.is_none())
            .chain(
                self.unfinished
                    .larger
                    .get(room)
                    .filter(|_| larger)
                    .into_iter()
                    .flat_map(|larger| &larger.files),
            )
            .take(FILES)
    }

    fn unfinished_edit(&self, room: &str) -> Option<EditRef<'_>> {
        let open = self
            .state
            .edit
            .as_ref()
            .filter(|edit| edit.room == room && under_way(edit));
        if let Some(edit) = open {
            return Some(EditRef {
                item: &edit.item,
                text: &edit.text,
                own_files: edit.own_files,
                removed: &edit.removed,
                added: &edit.added,
                silent: edit.silent,
            });
        }
        self.unfinished.edits.get(room).map(|edit| EditRef {
            item: &edit.item,
            text: &edit.text,
            own_files: edit.own_files,
            removed: &edit.removed,
            added: &edit.added,
            silent: edit.silent,
        })
    }

    /// What a room holds, hashed: the `whole`, or the reply and the files its
    /// composer has alone. None for nothing.
    fn unfinished_mark(&self, room: &str, whole: bool) -> Option<u64> {
        let mut hasher = DefaultHasher::new();
        let mut any = false;
        if let Some(Compose::Reply {
            item,
            author,
            body,
            emoji,
            ping,
        }) = self.unfinished_reply(room)
        {
            any = true;
            (item, author, body, emoji, ping).hash(&mut hasher);
        }
        // What's before the files, and before the edit.
        1_u8.hash(&mut hasher);
        for file in self.unfinished_files(room, whole) {
            any = true;
            file.hash(&mut hasher);
        }
        2_u8.hash(&mut hasher);
        if whole && let Some(edit) = self.unfinished_edit(room) {
            any = true;
            edit.hash(&mut hasher);
        }
        any.then(|| hasher.finish())
    }

    fn unfinished_in(&self, room: &str) -> Unfinished {
        Unfinished {
            reply: self.unfinished_reply(room).map(
                |Compose::Reply {
                     item,
                     author,
                     body,
                     emoji,
                     ping,
                 }| UnfinishedReply {
                    item: item.clone(),
                    author: author.clone(),
                    body: body.clone(),
                    emoji: emoji.clone(),
                    ping: *ping,
                },
            ),
            files: self.unfinished_files(room, true).cloned().collect(),
            edit: self.unfinished_edit(room).map(|edit| UnfinishedEdit {
                item: edit.item.to_owned(),
                text: edit.text.to_owned(),
                own_files: edit.own_files,
                removed: edit.removed.to_vec(),
                added: edit.added.to_vec(),
                silent: edit.silent,
            }),
        }
    }

    /// Lets go of the files too large for a room once the reply or the files
    /// in its composer changed, or a message went.
    fn drop_larger(&mut self, effects: &[Effect]) {
        if self.unfinished.larger.is_empty() {
            return;
        }
        let sent = |room: &str| {
            effects.iter().any(
                |effect| matches!(effect, Effect::Backend(Command::Send { room: to, .. }) if to == room),
            )
        };
        let changed: Vec<String> = self
            .unfinished
            .larger
            .iter()
            .filter(|(room, larger)| self.unfinished_mark(room, false) != larger.mark || sent(room))
            .map(|(room, _)| room.clone())
            .collect();
        for room in changed {
            self.unfinished.larger.remove(&room);
        }
    }

    /// Has the backend keep what changed in the rooms' composers, beside
    /// their drafts, after `effects`. Costs nothing while none holds
    /// anything.
    pub(super) fn note_unfinished(&mut self, effects: &[Effect]) -> Vec<Effect> {
        if self.state.preview {
            return vec![];
        }
        self.drop_larger(effects);
        let state = &self.state;
        let mut rooms: Vec<&str> = state
            .compose
            .keys()
            .chain(
                state
                    .staged
                    .iter()
                    .filter(|(_, staged)| !staged.is_empty())
                    .map(|(room, _)| room),
            )
            .chain(state.edit.iter().map(|edit| &edit.room))
            .chain(self.unfinished.edits.keys())
            .chain(self.unfinished.noted.keys())
            .chain(self.sendguard_held().iter().map(|held| &held.room))
            .map(String::as_str)
            .filter(|room| Network::of(room) == Network::Discord)
            .collect();
        rooms.sort_unstable();
        rooms.dedup();
        let changed: Vec<(String, Option<u64>)> = rooms
            .into_iter()
            .filter_map(|room| {
                let mark = self.unfinished_mark(room, true);
                (self.unfinished.noted.get(room).copied() != mark).then(|| (room.to_owned(), mark))
            })
            .collect();
        let mut effects = Vec::with_capacity(changed.len());
        for (room, mark) in changed {
            match mark {
                Some(mark) => self.unfinished.noted.insert(room.clone(), mark),
                None => self.unfinished.noted.remove(&room),
            };
            let what = Box::new(self.unfinished_in(&room));
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::KeepUnfinished { room, what },
            )));
        }
        effects
    }

    /// The backend stopped before it kept what `room` holds: it's told again
    /// with the next change of anything.
    pub(super) fn unfinished_unkept(&mut self, room: &str) {
        self.unfinished.noted.insert(room.to_owned(), 0);
    }

    /// What an earlier run left in `room`'s composer goes back there, beside
    /// its draft and what was chosen since the room opened: a reply chosen
    /// since stays, and files added since come after. The edit waits for its
    /// message ([`Self::settle_unfinished_edit`]).
    pub(super) fn unfinished_back(&mut self, room: String, what: Unfinished, gone: bool) {
        // No room's hash: what stays of it here is told anew, so what's on
        // disk lets go of the rest.
        self.unfinished.noted.insert(room.clone(), 0);
        if let Some(reply) = what.reply
            && self.unfinished_reply(&room).is_none()
        {
            self.state.compose.insert(
                room.clone(),
                Compose::Reply {
                    item: reply.item,
                    author: reply.author,
                    body: reply.body,
                    emoji: reply.emoji,
                    ping: reply.ping,
                },
            );
        }
        let limit = self
            .state
            .rooms
            .iter()
            .find(|listed| listed.id == room)
            .map_or(u64::MAX, |listed| listed.upload_limit);
        // One attached again since, being packed or not, stays as it is.
        let there: HashSet<PathBuf> = self
            .sendguard_beside(&room)
            .flat_map(|(_, staged)| staged)
            .chain(self.state.staged.get(&room).into_iter().flatten())
            .map(|file| file.path.clone())
            .collect();
        let (files, larger): (Vec<chat::Staged>, Vec<chat::Staged>) = what
            .files
            .into_iter()
            .filter(|file| !there.contains(&file.path))
            .partition(|file| file.size <= limit);
        if !files.is_empty() {
            let staged = self.state.staged.entry(room.clone()).or_default();
            let since = std::mem::replace(staged, files);
            staged.extend(since);
        }
        if let Some(edit) = what.edit
            && self
                .state
                .edit
                .as_ref()
                .is_none_or(|open| open.item != edit.item)
        {
            self.unfinished.edits.insert(room.clone(), edit);
        }
        let say = match (gone, larger.is_empty()) {
            (true, false) => Some(GONE_AND_LARGER),
            (true, true) => Some(GONE),
            (false, false) => Some(LARGER),
            (false, true) => None,
        };
        if let Some(say) = say {
            self.unfinished.say.insert(room.clone(), say);
        }
        if larger.is_empty() {
            self.unfinished.larger.remove(&room);
        } else {
            let mark = self.unfinished_mark(&room, false);
            let files = larger;
            self.unfinished.larger.insert(room, Larger { files, mark });
        }
    }

    /// Opens the edit an earlier run left in a room on screen, once its
    /// message shows and no other edit is open. One whose text the message
    /// has by now was saved. Says there too what became of the files.
    pub(super) fn settle_unfinished_edit(&mut self) {
        if self.unfinished.edits.is_empty() && self.unfinished.say.is_empty() {
            return;
        }
        let shown = [
            self.state.selected.clone(),
            self.state.aside.as_ref().map(|aside| aside.room.clone()),
        ];
        for room in shown.into_iter().flatten() {
            if let Some(say) = self.unfinished.say.remove(&room) {
                self.state.notice = Some(say.into());
            }
            self.open_unfinished_edit(&room);
        }
    }

    fn open_unfinished_edit(&mut self, room: &str) {
        let Some(item) = self.unfinished.edits.get(room).map(|edit| &edit.item) else {
            return;
        };
        let Some(message) = self
            .state
            .message(item)
            .filter(|_| self.state.room_of(item).is_some_and(|of| of == room))
        else {
            return;
        };
        let open = self.state.edit.as_ref().map(|edit| edit.item == *item);
        // Gone, or being edited anew.
        if message.deleted || !message.own || open == Some(true) {
            self.unfinished.edits.remove(room);
            return;
        }
        if open.is_some() || !message.can_edit || !self.state.can_write_in(room) {
            return;
        }
        let plain = message.attachments.is_empty();
        let Some(kept) = self.unfinished.edits.remove(room) else {
            return;
        };
        // Silent Edit resends the message, which would lose its files.
        if kept.silent && plain {
            self.begin_silent_edit(kept.item.clone());
        } else {
            self.begin_edit(kept.item.clone());
        }
        let Some(edit) = &mut self.state.edit else {
            return;
        };
        edit.text = kept.text;
        edit.added = kept.added;
        // Their places are among the files it had.
        if edit.own_files == kept.own_files {
            edit.removed = kept.removed;
            edit.removed.retain(|at| *at < edit.own_files);
        }
        if under_way(edit) {
            self.state.edit_back = Some(kept.item);
        } else {
            self.state.edit = None;
        }
    }

    /// The Discord account left: what its composers held stays on disk for
    /// it, and the next one's start empty.
    pub(super) fn forget_unfinished(&mut self) {
        self.unfinished = Kept::default();
    }
}
