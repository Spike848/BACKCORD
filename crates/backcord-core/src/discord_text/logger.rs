//! Message Logger beyond the loaded channels, and ghost pings. The
//! messages that come live are remembered, the newest [`SEEN`], so one
//! deleted or edited anywhere is logged (`crate::message_log`) with what it
//! said, as are those of the channels loaded; a deleted message's files are
//! downloaded and kept, while Discord's CDN still has them. One deleted
//! after it mentioned this account is a ghost ping: it notifies, as
//! Settings say, and is marked so in the log.

use std::{
    collections::VecDeque,
    sync::{Mutex, PoisonError},
};

use backcord_discord::{
    message::Message,
    service::{Discord, Live, Snapshot},
};
use tokio::sync::mpsc::UnboundedSender;

use super::channels::Channels;
use crate::{
    chat::{Event, Notification},
    message_log::{self, Entry, Kind, LoggedFile},
};

/// How many messages that came live are remembered.
const SEEN: usize = 1000;
/// Anti Antilog: an edit this soon before its message is deleted is taken
/// as one made to hide what it said from loggers.
const ANTILOG_MS: u64 = 30_000;
/// How many such edits are remembered.
const EDITS_KEPT: usize = 200;

/// A message as the log keeps it.
#[derive(Clone, Debug)]
struct Seen {
    id: String,
    channel: String,
    author_id: String,
    author: String,
    bot: bool,
    content: String,
    files: Vec<LoggedFile>,
    /// It mentions @everyone or @here.
    everyone: bool,
    /// Those it mentions, by user id.
    mentions: Vec<String>,
}

/// The messages that came live, the newest last.
static SEEN_MESSAGES: Mutex<VecDeque<Seen>> = Mutex::new(VecDeque::new());
/// Anti Antilog: the messages edited lately, each with what it said
/// before its first edit of a run and when it was last edited, the newest
/// last.
static EDITS: Mutex<VecDeque<(String, String, u64)>> = Mutex::new(VecDeque::new());

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Seen {
    fn of(message: &Message) -> Self {
        Self {
            id: message.id.clone(),
            channel: message.channel_id.clone(),
            author_id: message.author_id.clone(),
            author: message.author.clone(),
            bot: message.bot,
            content: message.content.clone(),
            // Its own files, which come before its embeds' pictures.
            files: message
                .attachments
                .iter()
                .take(message.attachment_ids.len())
                .map(|file| LoggedFile {
                    name: file.name.clone(),
                    size: file.size,
                    image: file.image,
                    url: file.url.to_string(),
                    saved: None,
                })
                .collect(),
            everyone: message.mention_everyone,
            mentions: message.mentions.clone(),
        }
    }

    /// Whether it mentions `me`, or everyone, and isn't theirs. Asked as it's
    /// deleted: it may have come while another account was linked.
    fn pinged(&self, me: Option<&str>) -> bool {
        let mine = me.is_some_and(|me| me == self.author_id);
        !mine && (self.everyone || me.is_some_and(|me| self.mentions.iter().any(|id| id == me)))
    }
}

/// Logs what a gateway event did to a message, before the channels take
/// it in, and tells of a ghost ping.
pub(super) fn observe(
    event: &Live,
    discord: &Discord,
    channels: &Channels,
    events: &UnboundedSender<Event>,
) {
    if !matches!(
        event,
        Live::Created(_) | Live::Updated(_) | Live::Deleted { .. }
    ) || !(crate::extras::message_logger() || message_log::ghost_pings())
    {
        return;
    }
    let snapshot = discord.snapshots().borrow().clone();
    let me = snapshot.user_id.as_deref();
    if let Some(me) = me {
        message_log::start_reading(me);
    }
    match event {
        Live::Created(message) if !message.ephemeral => {
            let mut seen = lock(&SEEN_MESSAGES);
            seen.push_back(Seen::of(message));
            if seen.len() > SEEN {
                seen.pop_front();
            }
        }
        Live::Updated(message) => edited(message, discord, &snapshot, channels),
        Live::Deleted { channel, id } => {
            deleted(channel, id, discord, &snapshot, channels, events);
        }
        _ => {}
    }
}

/// The message `id` of `channel` as a loaded channel has it, else as it
/// came live; `take` forgets the one that came live. An app's answer only
/// this account sees isn't one to log.
fn find(channels: &Channels, channel: &str, id: &str, take: bool) -> Option<Seen> {
    let mut seen = lock(&SEEN_MESSAGES);
    let at = seen
        .iter()
        .rposition(|seen| seen.id == id && seen.channel == channel);
    let came = match at {
        Some(at) if take => seen.remove(at),
        Some(at) => seen.get(at).cloned(),
        None => None,
    };
    let order = id.parse().ok()?;
    channels
        .open
        .iter()
        .chain(&channels.aside)
        .chain(&channels.recent)
        .filter(|open| open.channel == channel)
        .find_map(|open| open.message(order))
        .filter(|message| !message.ephemeral)
        .map(Seen::of)
        .or(came)
}

/// Where a channel is: its server's id and name, and its name.
pub(super) fn whereabouts(
    snapshot: &Snapshot,
    channel: &str,
) -> (Option<String>, Option<String>, String) {
    for marked in &snapshot.servers {
        let server = &marked.server;
        let found = server
            .text_channels
            .iter()
            .chain(&server.voice_channels)
            .chain(&server.threads)
            .find(|known| known.id == channel);
        if let Some(found) = found {
            return (
                Some(server.id.clone()),
                Some(server.name.clone()),
                format!("#{}", found.name),
            );
        }
    }
    let dm = snapshot
        .conversations
        .iter()
        .find(|dm| dm.id == channel)
        .map(|dm| dm.name.clone());
    (None, None, dm.unwrap_or_default())
}

/// An entry for `gone`, as it was where it was.
fn entry(kind: Kind, gone: Seen, snapshot: &Snapshot, discord: &Discord) -> Entry {
    let (guild, server, place) = whereabouts(snapshot, &gone.channel);
    let author = discord
        .name(
            guild.as_deref().unwrap_or(backcord_discord::ready::PRIVATE),
            &gone.author_id,
        )
        .unwrap_or(gone.author);
    Entry {
        kind,
        at: crate::clock::now_ms(),
        id: gone.id,
        channel: gone.channel,
        guild,
        place,
        server,
        author_id: gone.author_id,
        author,
        bot: gone.bot,
        content: gone.content,
        edited: None,
        files: gone.files,
        ghost_ping: false,
        antilog: None,
    }
}

fn ignored(entry: &Entry) -> bool {
    message_log::with_settings(|settings| {
        settings.ignores(
            entry.guild.as_deref(),
            &entry.channel,
            &entry.author_id,
            entry.bot,
        )
    })
}

fn edited(message: &Message, discord: &Discord, snapshot: &Snapshot, channels: &Channels) {
    let before = find(channels, &message.channel_id, &message.id, false);
    if crate::extras::anti_antilog()
        && let Some(before) = &before
        && before.content != message.content
    {
        note_edit(&message.id, &before.content, crate::clock::now_ms());
    }
    if let Some(seen) = lock(&SEEN_MESSAGES)
        .iter_mut()
        .rfind(|seen| seen.id == message.id)
    {
        message.content.clone_into(&mut seen.content);
    }
    let Some(before) = before.filter(|before| {
        !before.content.is_empty()
            && before.content != message.content
            && crate::extras::logs(&before.author_id)
    }) else {
        return;
    };
    let mut entry = entry(Kind::Edited, before, snapshot, discord);
    if ignored(&entry) {
        return;
    }
    entry.edited = Some(message.content.clone());
    entry.files.clear();
    message_log::record(entry);
}

fn deleted(
    channel: &str,
    id: &str,
    discord: &Discord,
    snapshot: &Snapshot,
    channels: &Channels,
    events: &UnboundedSender<Event>,
) {
    let Some(gone) = find(channels, channel, id, true) else {
        return;
    };
    let pinged = gone.pinged(snapshot.user_id.as_deref());
    let logged = crate::extras::logs(&gone.author_id);
    let mut entry = entry(Kind::Deleted, gone, snapshot, discord);
    if ignored(&entry) {
        return;
    }
    if crate::extras::anti_antilog()
        && let Some(said) = unscrubbed(&entry.id, &entry.content, crate::clock::now_ms())
    {
        entry.antilog = Some(std::mem::replace(&mut entry.content, said));
    }
    entry.ghost_ping = pinged;
    if pinged && message_log::ghost_pings() {
        ghost_ping(&entry, discord, snapshot, events);
    }
    if !logged {
        return;
    }
    let saving = message_log::with_settings(|settings| settings.files) && !entry.files.is_empty();
    let files = saving.then(|| (entry.id.clone(), entry.at, entry.files.clone()));
    message_log::record(entry);
    if let Some((id, at, files)) = files {
        save_files(discord, id, at, files);
    }
}

/// Anti Antilog: notes that message `id` said `before` until an edit
/// at `now`; a run of edits keeps what it said before the first.
fn note_edit(id: &str, before: &str, now: u64) {
    let mut edits = lock(&EDITS);
    if let Some(known) = edits.iter_mut().find(|(known, ..)| known == id) {
        if now.saturating_sub(known.2) > ANTILOG_MS {
            before.clone_into(&mut known.1);
        }
        known.2 = now;
        return;
    }
    edits.push_back((id.to_owned(), before.to_owned(), now));
    if edits.len() > EDITS_KEPT {
        edits.pop_front();
    }
}

/// Anti Antilog: what message `id`, deleted at `now` saying `now_says`,
/// said before it was edited to hide it: when the edit came just before,
/// or left almost nothing (a dot, a blank); none otherwise. It's forgotten.
fn unscrubbed(id: &str, now_says: &str, now: u64) -> Option<String> {
    let mut edits = lock(&EDITS);
    let at = edits.iter().position(|(known, ..)| known == id)?;
    let (_, before, edited) = edits.remove(at)?;
    let scrub = now_says.chars().filter(|c| c.is_alphanumeric()).count() <= 1;
    let soon = now.saturating_sub(edited) <= ANTILOG_MS;
    (!before.trim().is_empty() && before != now_says && (soon || scrub)).then_some(before)
}

/// Tells of a ghost ping, as a message mentioning this account does.
fn ghost_ping(
    entry: &Entry,
    discord: &Discord,
    snapshot: &Snapshot,
    events: &UnboundedSender<Event>,
) {
    let server = entry.guild.as_deref().and_then(|guild| {
        snapshot
            .servers
            .iter()
            .find(|server| server.server.id == guild)
    });
    let text = crate::chat::notification_text(&crate::spoiler::hide(
        &discord.render(server.map(|server| &*server.server), &entry.content),
    ));
    let text = if text.is_empty() {
        "Sent a message".to_owned()
    } else {
        text
    };
    let _ = events.send(Event::Notify(Notification {
        room: entry.room(),
        author: entry.author.clone(),
        body: format!("Ghost ping: {text}"),
        avatar: Some(discord.avatar(entry.guild.as_deref(), &entry.author_id)),
        mention: true,
        english_body: true,
        told: Default::default(),
    }));
}

/// Downloads a deleted message's files and keeps them, encrypted, as far
/// as Settings give them space.
fn save_files(discord: &Discord, id: String, at: u64, files: Vec<LoggedFile>) {
    let discord = discord.clone();
    let limit =
        message_log::with_settings(|settings| settings.file_budget).min(message_log::LARGEST_FILE);
    tokio::spawn(async move {
        for (index, file) in files.into_iter().enumerate() {
            if file.size.is_some_and(|size| size > limit) {
                continue;
            }
            let data = match discord.download_now(&file.url, limit as usize).await {
                Ok(data) => data,
                Err(error) => {
                    tracing::debug!(%error, "could not save a deleted message's file");
                    continue;
                }
            };
            let name = format!("{id}-{index}");
            let id = id.clone();
            let _ = tokio::task::spawn_blocking(move || {
                message_log::keep_file(&id, at, index, &name, &data);
            })
            .await;
        }
        let _ = tokio::task::spawn_blocking(message_log::tidy_files).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A message that mentioned the account switched away from was told of as
    /// the next one's ghost ping.
    #[test]
    fn a_ghost_ping_is_the_mentioned_accounts_alone() {
        let mut seen = Seen::of(&Message {
            author_id: "20".into(),
            mentions: vec!["1".into()],
            ..Default::default()
        });
        assert!(seen.pinged(Some("1")));
        assert!(!seen.pinged(Some("2")) && !seen.pinged(None));
        seen.everyone = true;
        assert!(seen.pinged(Some("2")));
        assert!(!seen.pinged(Some("20")), "their own");
    }

    /// An app's answer only this account sees was logged from the open
    /// channel, though never as it came live.
    #[test]
    fn an_ephemeral_answer_is_not_found_to_log() {
        use crate::discord_text::open_channel::{Load, OpenChannel};
        use backcord_discord::message::Page;
        let message = |id: &str, ephemeral| Message {
            id: id.into(),
            channel_id: "8811".into(),
            content: "said".into(),
            ephemeral,
            ..Default::default()
        };
        let mut open = OpenChannel::new("discord:10:8811").unwrap();
        let messages = vec![message("5", false), message("6", true)];
        open.loaded(
            Load::Latest,
            Page {
                oldest: Some(5),
                full: false,
                newest: false,
                messages,
            },
        );
        let channels = Channels {
            open: Some(open),
            ..Default::default()
        };
        assert!(find(&channels, "8811", "5", false).is_some());
        assert!(find(&channels, "8811", "6", false).is_none());
    }

    #[test]
    fn an_edit_just_before_a_delete_gives_back_what_it_said() {
        note_edit("a1", "the secret", 1_000);
        note_edit("a1", "something else", 2_000);
        assert_eq!(
            unscrubbed("a1", ".", 3_000).as_deref(),
            Some("the secret"),
            "a run of edits keeps what it said first"
        );
        assert!(unscrubbed("a1", ".", 3_000).is_none(), "it's forgotten");
        // Long after a real edit, the edit stands.
        note_edit("a2", "typo", 0);
        assert!(unscrubbed("a2", "fixed the typo", ANTILOG_MS + 10).is_none());
        // Emptied, it's taken as hiding whenever it came.
        note_edit("a3", "hidden", 0);
        assert_eq!(
            unscrubbed("a3", " . ", ANTILOG_MS * 10).as_deref(),
            Some("hidden")
        );
        assert!(unscrubbed("never-edited", ".", 0).is_none());
    }
}
