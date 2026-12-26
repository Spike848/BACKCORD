//! Search on This PC, off until its switch in Settings › Chat: what a
//! search asks looked for among the messages kept on disk
//! (`backcord_discord::cache::search_kept`), on a thread of its own, asking
//! Discord nothing. The window names the rooms that may show, so one that's
//! locked isn't read. A message Discord deleted isn't found, unless Message
//! Logger keeps it: while the switch is on, what's deleted or edited in a
//! channel that isn't loaded is noted, and its file changed before the next
//! look, or as BACKCORD closes. What was deleted while BACKCORD was closed,
//! or the switch off, is known only once its channel opens.
//!
//! Search Inside Files, a switch of its own, adds the text of files that's
//! here already: the previews open now, and the text files Message Logger
//! saved of deleted messages. No file is downloaded for it.

use std::sync::{
    Mutex, PoisonError,
    atomic::{AtomicU64, Ordering},
};

use backcord_discord::cache::{FileLine, Held, HeldFile};

use super::{
    channels::Channels,
    open_channel,
    render::{hits_in, sent_id},
    *,
};
use crate::chat::{FileHit, FilesFound, SearchSort};

/// How many deletions and edits wait before the files are changed without a
/// search asking for it.
const MOST_WAITING: usize = 256;
/// The most kept for later as their files couldn't be changed; the oldest go.
const MOST_KEPT: usize = 4 * MOST_WAITING;

/// The looks through the messages kept, and what their files don't say yet.
#[derive(Default)]
pub(super) struct Kept {
    /// Counts the looks, so one typed over before it ended stops.
    latest: AtomicU64,
    /// Deletions and edits in channels that aren't loaded, by server and
    /// channel, the oldest first.
    waiting: Mutex<Vec<(String, String, Live)>>,
    /// Held while the files change, which one thread does at a time.
    settling: Mutex<()>,
}

impl Kept {
    /// Changes the files as what waits says; what a file held by another
    /// program didn't take waits again. It writes to disk.
    pub(super) fn settle(&self) {
        self.settle_with(|guild, channel, events| {
            backcord_discord::cache::change_messages(channel, |messages| {
                let mut changed = false;
                for event in events {
                    if !behind(messages, event) {
                        changed |= open_channel::change(messages, guild, channel, event).is_some();
                    }
                }
                changed
            })
        });
    }

    /// [`Kept::settle`], `change` making a channel's changes: whether it could.
    fn settle_with(&self, mut change: impl FnMut(&str, &str, &[Live]) -> bool) {
        let _one = self.settling.lock().unwrap_or_else(PoisonError::into_inner);
        let waiting = std::mem::take(&mut *self.waiting());
        let mut by_channel: BTreeMap<(String, String), Vec<Live>> = BTreeMap::new();
        for (guild, channel, event) in waiting {
            by_channel.entry((guild, channel)).or_default().push(event);
        }
        let mut failed = Vec::new();
        for ((guild, channel), events) in by_channel {
            if !change(&guild, &channel, &events) {
                let again = |event| (guild.clone(), channel.clone(), event);
                failed.extend(events.into_iter().map(again));
            }
        }
        if failed.is_empty() {
            return;
        }
        // Before those that came meanwhile, which are newer.
        let mut waiting = self.waiting();
        failed.append(&mut waiting);
        let over = failed.len().saturating_sub(MOST_KEPT);
        failed.drain(..over);
        *waiting = failed;
    }

    /// The messages deleted whose files still have them, by channel and id.
    fn still_deleted(&self) -> HashSet<(String, String)> {
        let waiting = self.waiting();
        let deleted = waiting.iter().filter_map(|(.., event)| match event {
            Live::Deleted { channel, id } => Some((channel.clone(), id.clone())),
            _ => None,
        });
        deleted.collect()
    }

    fn waiting(&self) -> std::sync::MutexGuard<'_, Vec<(String, String, Live)>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether `event` is an edit older than the one `messages` has, as its
/// channel was opened and kept again since.
fn behind(messages: &BTreeMap<u64, Message>, event: &Live) -> bool {
    let Live::Updated(message) = event else {
        return false;
    };
    messages
        .get(&message.order())
        .is_some_and(|known| known.edited_at > message.edited_at)
}

/// Notes a message deleted or edited in a channel that isn't loaded, whose
/// file nothing else changes. Nothing while Search on This PC is off.
pub(super) fn observe(event: &Live, discord: &Discord, channels: &mut Channels) {
    if !crate::extras::search_here() {
        return;
    }
    let channel = match event {
        Live::Deleted { channel, .. } => channel,
        Live::Updated(message) if message.edited && !message.ephemeral => &message.channel_id,
        _ => return,
    };
    if channels.every_mut().any(|open| open.channel == *channel) {
        return;
    }
    let snapshot = discord.snapshots().borrow().clone();
    let (guild, ..) = super::logger::whereabouts(&snapshot, channel);
    let guild = guild.unwrap_or_else(|| backcord_discord::ready::PRIVATE.to_owned());
    let many = {
        let mut waiting = channels.kept.waiting();
        waiting.push((guild, channel.clone(), event.clone()));
        // Not at each one more while a file stays held.
        waiting.len().is_multiple_of(MOST_WAITING)
    };
    if many {
        let kept = channels.kept.clone();
        tokio::task::spawn_blocking(move || kept.settle());
    }
}

/// The previews' texts, and their messages: one scrolled back to may be older
/// than those on disk.
fn held_previews(channels: &mut Channels, previews: Vec<(String, usize, Arc<str>)>) -> Held {
    let mut held = Held::default();
    for (item, index, text) in previews {
        let Some(id) = sent_id(&item) else {
            continue;
        };
        let message = channels
            .every_mut()
            .find_map(|open| open.sent_message(&item).cloned());
        if let Some(message) = message {
            let files = held.files.entry(id.to_owned()).or_default();
            if files.is_empty() {
                held.messages.push(message);
            }
            files.push((index, HeldFile::Shown(text)));
        }
    }
    held
}

/// `messages` as results.
fn results(discord: &Discord, guild: &str, messages: &[Message]) -> Vec<SearchHit> {
    let mut hits = hits_in(discord, guild, messages, &[]);
    for (hit, message) in hits.iter_mut().zip(messages) {
        hit.message.deleted = message.deleted;
        // Their files by name: a picture would have to download.
        for file in &mut hit.message.attachments {
            file.image = false;
            file.video = false;
        }
    }
    hits
}

/// Looks for `query` in `place`, in `sort`'s order, among the messages kept
/// of `rooms` and, with Search Inside Files, in the text of `previews` and of
/// the files saved; [`Event::FoundKept`] tells what it found.
pub(super) fn search(
    discord: &Discord,
    channels: &mut Channels,
    (place, query, sort): (String, String, SearchSort),
    rooms: &[String],
    previews: Vec<(String, usize, Arc<str>)>,
    events: &UnboundedSender<Event>,
) {
    let guild = discord::parse_room(&place)
        .map(|(guild, _)| guild.to_owned())
        .or_else(|| discord::parse_server(&place).map(str::to_owned));
    let Some(guild) = guild else {
        return;
    };
    // Only the place's own, whatever was asked.
    let wanted: Vec<String> = rooms
        .iter()
        .filter_map(|room| discord::parse_room(room))
        .filter(|(of, _)| *of == guild)
        .map(|(_, channel)| channel.to_owned())
        .collect();
    let kept = channels.kept.clone();
    let ticket = kept.latest.fetch_add(1, Ordering::Relaxed) + 1;
    // What the loaded channels have that their files don't.
    let changes = channels.take_changes();
    let gone: HashMap<String, HashSet<u64>> = channels
        .every_mut()
        .map(|open| (open.channel.clone(), open.gone()))
        .filter(|(_, gone)| !gone.is_empty())
        .collect();
    let logger = crate::extras::message_logger();
    let in_files = crate::extras::search_files_here();
    let mut held = if in_files {
        held_previews(channels, previews)
    } else {
        Held::default()
    };
    let (discord, events) = (discord.clone(), events.clone());
    tokio::task::spawn_blocking(move || {
        for (channel, messages) in changes {
            backcord_discord::cache::save_messages(&channel, messages);
        }
        kept.settle();
        let still = kept.still_deleted();
        // A deleted message shows only with Message Logger on.
        if in_files && logger {
            for (id, index, saved) in crate::message_log::saved_texts() {
                let files = held.files.entry(id).or_default();
                files.push((index, HeldFile::Saved(saved)));
            }
        }
        let by = match sort {
            SearchSort::Oldest => backcord_discord::search::Sort::Oldest,
            // How well each fits is Discord's to say.
            SearchSort::Newest | SearchSort::Relevant => backcord_discord::search::Sort::Newest,
        };
        let shows = |message: &Message| {
            (logger
                || !message.deleted
                    && !still.contains(&(message.channel_id.clone(), message.id.clone())))
                && !gone
                    .get(&message.channel_id)
                    .is_some_and(|gone| gone.contains(&message.order()))
        };
        let stop = || kept.latest.load(Ordering::Relaxed) != ticket;
        let asked = (query.as_str(), held);
        let Some((found, words)) = discord.search_kept(&guild, &wanted, asked, by, shows, stop)
        else {
            return;
        };
        let hits = results(&discord, &guild, &found.messages);
        let (messages, lines): (Vec<Message>, Vec<FileLine>) = found.files.into_iter().unzip();
        let in_files = results(&discord, &guild, &messages).into_iter().zip(lines);
        let files = FilesFound {
            total: found.in_files,
            hits: in_files
                .map(|(hit, FileLine { name, line })| FileHit { hit, name, line })
                .collect(),
        };
        let _ = events.send(Event::FoundKept {
            place,
            query,
            sort,
            total: found.total,
            hits,
            words,
            files,
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(id: u64, content: &str, edited_at: Option<u64>) -> Message {
        Message {
            id: id.to_string(),
            channel_id: "40".into(),
            content: content.into(),
            edited: edited_at.is_some(),
            edited_at,
            ..Message::default()
        }
    }

    /// A file another program holds: what waits for it does so again, in its
    /// order, until the file takes it, and no more than so much of it.
    #[test]
    fn what_a_held_file_did_not_take_waits_again() {
        let kept = Kept::default();
        let deleted = |channel: &str, id: usize| {
            let event = Live::Deleted {
                channel: channel.into(),
                id: id.to_string(),
            };
            ("10".to_owned(), channel.to_owned(), event)
        };
        let ids = |events: &[Live]| -> Vec<String> {
            let id = |event: &Live| match event {
                Live::Deleted { id, .. } => id.clone(),
                _ => String::new(),
            };
            events.iter().map(id).collect()
        };
        kept.waiting()
            .extend([deleted("40", 1), deleted("41", 2), deleted("40", 3)]);
        kept.settle_with(|_, channel, _| {
            if channel == "40" {
                // One more comes while the files change.
                kept.waiting().push(deleted("40", 4));
            }
            channel != "40"
        });
        assert_eq!(kept.still_deleted().len(), 3, "41's went");
        let first = ("40".to_owned(), "1".to_owned());
        assert!(kept.still_deleted().contains(&first));
        let mut taken = Vec::new();
        kept.settle_with(|_, _, events| {
            taken.extend(ids(events));
            true
        });
        assert_eq!(taken, ["1", "3", "4"]);
        assert!(kept.waiting().is_empty());

        kept.waiting()
            .extend((0..MOST_KEPT + 5).map(|id| deleted("40", id)));
        kept.settle_with(|_, _, _| false);
        assert_eq!(kept.waiting().len(), MOST_KEPT);
        let oldest = ("40".to_owned(), "4".to_owned());
        assert!(!kept.still_deleted().contains(&oldest));
    }

    #[test]
    fn an_edit_older_than_the_one_kept_changes_nothing() {
        let messages =
            BTreeMap::from([(1, said(1, "third", Some(30))), (2, said(2, "first", None))]);
        let edit = |id, at| Live::Updated(Arc::new(said(id, "second", Some(at))));
        assert!(behind(&messages, &edit(1, 20)));
        assert!(!behind(&messages, &edit(1, 40)));
        assert!(!behind(&messages, &edit(2, 20)));
        let deleted = Live::Deleted {
            channel: "40".into(),
            id: "1".into(),
        };
        assert!(!behind(&messages, &deleted));
    }
}
