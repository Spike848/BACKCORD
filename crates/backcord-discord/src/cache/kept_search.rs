//! Search on this PC: the messages kept in `discord-messages/` looked
//! through for what a search box asks, with no index and nothing more on
//! disk. The files are read one at a time and let go of at once: with the
//! most there can be, [`CHANNELS`] of [`CHANNEL_MESSAGES`] each, 30,000
//! messages, that is one thread's work for about half a second (worked out
//! from what they take, not timed). Reading doesn't make a channel count as
//! used lately.

use super::*;
use crate::{components::Card, message::Shown, search::Sort};

/// The most messages a search gives back: Discord's page.
pub const KEPT_HITS: usize = 25;

/// What a search found among the messages kept.
#[derive(Debug, Default)]
pub struct KeptFound {
    /// How many match in all.
    pub total: u32,
    /// The first [`KEPT_HITS`] of them, in the order asked for.
    pub messages: Vec<Message>,
}

/// What a message must have, read once for all of them.
#[derive(Debug, Default)]
pub struct KeptQuery {
    terms: Vec<Term>,
    /// The filters, as [`crate::search::Query::params`] names them.
    filters: Vec<(&'static str, String)>,
}

/// A word or a quoted phrase, in small letters.
#[derive(Debug, PartialEq, Eq)]
struct Term {
    text: String,
    /// Found inside a word too: writing without spaces between its words
    /// (Chinese, Japanese), and what starts with a symbol.
    anywhere: bool,
}

impl KeptQuery {
    /// What [`crate::search::Query::params`] asks of the messages.
    pub fn new(params: Vec<(&'static str, String)>) -> Self {
        let mut query = Self::default();
        for (name, value) in params {
            if name == "content" {
                query.terms.extend(terms(&value));
            } else {
                query.filters.push((name, value));
            }
        }
        query
    }

    /// The values of the filter `name`.
    fn values(&self, name: &str) -> impl Iterator<Item = &str> {
        self.filters
            .iter()
            .filter(move |(known, _)| *known == name)
            .map(|(_, value)| value.as_str())
    }

    /// Whether `message` is one it asks for.
    fn finds(&self, message: &Message) -> bool {
        // Notices say nothing of their own; an app's answer that only this
        // account sees is never kept; and what Encrypted Messages sealed
        // stays so.
        if message.system.is_some()
            || message.loading
            || message.ephemeral
            || crate::secret::is_sealed(&message.content)
        {
            return false;
        }
        self.passes(message) && {
            let text = if self.terms.is_empty() {
                String::new()
            } else {
                said(message)
            };
            self.terms.iter().all(|term| term.is_in(&text))
        }
    }

    /// Whether `message` passes every filter: each `has:`, and one of the
    /// values of any other, as Discord's search takes them.
    fn passes(&self, message: &Message) -> bool {
        let order = message.order();
        let own = own_files(message);
        self.values("has").all(|kind| has(message, kind))
            && self.any("author_id", |id| message.author_id == id)
            && self.any("mentions", |id| {
                message.mentions.iter().any(|user| user == id)
            })
            && self.any("channel_id", |id| message.channel_id == id)
            && self.any("pinned", |pinned| message.pinned == (pinned == "true"))
            && self.any("author_type", |kind| match kind.strip_prefix('-') {
                Some(kind) => message.bot != (kind != "user"),
                // Apps and webhooks are kept alike.
                None => message.bot == (kind != "user"),
            })
            && self.any("min_id", |id| id.parse::<u64>().is_ok_and(|id| order >= id))
            && self.any("max_id", |id| id.parse::<u64>().is_ok_and(|id| order < id))
            && self.any("link_hostname", |host| links_to(message, host))
            && self.any("attachment_extension", |wanted| {
                own.iter().any(|file| {
                    file.name.rsplit_once('.').is_some_and(|(_, extension)| {
                        extension.eq_ignore_ascii_case(wanted.trim_start_matches('.'))
                    })
                })
            })
            && self.any("attachment_filename", |wanted| {
                let wanted = wanted.to_lowercase();
                own.iter()
                    .any(|file| file.name.to_lowercase().contains(&wanted))
            })
    }

    /// Whether `fits` one of the values of the filter `name`, or it isn't
    /// asked for.
    fn any(&self, name: &str, fits: impl Fn(&str) -> bool) -> bool {
        let mut values = self.values(name).peekable();
        values.peek().is_none() || values.any(fits)
    }
}

impl Term {
    fn of(text: &str) -> Option<Self> {
        let text = folded(text);
        let whole = text.trim();
        // "hello," looks for hello; ":)" for itself.
        let bare = whole.trim_matches(|character: char| !character.is_alphanumeric());
        let text = if bare.is_empty() { whole } else { bare };
        let first = text.chars().next()?;
        Some(Self {
            anywhere: !first.is_alphanumeric() || (first.is_alphabetic() && !first.is_lowercase()),
            text: text.to_owned(),
        })
    }

    /// Whether `text`, in small letters, has it where a word starts.
    fn is_in(&self, text: &str) -> bool {
        text.match_indices(self.text.as_str()).any(|(at, _)| {
            self.anywhere
                || !text[..at]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric)
        })
    }
}

/// The words of `content`, each to find, and what's in quotes as one.
fn terms(content: &str) -> Vec<Term> {
    let parts: Vec<&str> = content.split('"').collect();
    let mut found = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        // Between two quotes; a last one left open quotes nothing.
        if index % 2 == 1 && index + 1 < parts.len() {
            found.extend(Term::of(part));
        } else {
            found.extend(part.split_whitespace().filter_map(Term::of));
        }
    }
    found
}

/// `text` as it's compared: in small letters, each run of spaces one, and
/// without the ids its mentions are written with.
fn folded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(next) = rest.chars().next() {
        if next == '<'
            && let Some((name, after)) = markup(rest)
        {
            out.push_str(&name.to_lowercase());
            rest = after;
            continue;
        }
        if next.is_whitespace() {
            if !out.ends_with(' ') {
                out.push(' ');
            }
        } else {
            out.extend(next.to_lowercase());
        }
        rest = &rest[next.len_utf8()..];
    }
    out
}

/// Discord's markup at the start of `text`: what it reads as, the name of a
/// custom emoji and nothing for a mention, and what follows it.
fn markup(text: &str) -> Option<(&str, &str)> {
    let (inside, after) = text.strip_prefix('<')?.split_once('>')?;
    if inside.len() > 80 || inside.contains(char::is_whitespace) {
        return None;
    }
    let emoji = inside.strip_prefix('a').unwrap_or(inside);
    if let Some(emoji) = emoji.strip_prefix(':') {
        return Some((emoji.split_once(':')?.0, after));
    }
    let mention = inside.starts_with(['@', '#']) || inside.starts_with("t:");
    mention.then_some(("", after))
}

/// All a message says: its text, its embeds', its cards', its poll's and
/// its files' names, each on a line of its own.
fn said(message: &Message) -> String {
    let mut all = String::new();
    let mut add = |text: &str| {
        if !text.is_empty() {
            all.push_str(&folded(text));
            all.push('\n');
        }
    };
    add(&message.content);
    for embed in &message.embeds {
        for text in [&embed.author, &embed.title, &embed.description]
            .into_iter()
            .flatten()
        {
            add(text);
        }
        for field in &embed.fields {
            add(&field.name);
            add(&field.value);
        }
    }
    message
        .components
        .iter()
        .flat_map(Card::texts)
        .for_each(&mut add);
    if let Some(poll) = &message.poll {
        add(&poll.question);
        for answer in &poll.answers {
            add(&answer.text);
        }
    }
    for file in own_files(message) {
        add(&file.name);
    }
    all
}

/// Its own files, which come before its embeds' pictures.
fn own_files(message: &Message) -> &[crate::message::Attachment] {
    let own = message.attachment_ids.len().min(message.attachments.len());
    &message.attachments[..own]
}

/// Whether `message` has what `has:` names, or with a `-` first, hasn't.
fn has(message: &Message, kind: &str) -> bool {
    if let Some(kind) = kind.strip_prefix('-') {
        return !has(message, kind);
    }
    let own = own_files(message);
    match kind {
        "image" => message
            .attachments
            .iter()
            .any(|file| file.image && !matches!(file.shown, Shown::Sticker | Shown::Poster(_))),
        "video" => {
            own.iter().any(|file| file.video_url.is_some())
                || message.embeds.iter().any(|embed| embed.video)
        }
        "link" => message.content.contains("https://") || message.content.contains("http://"),
        "file" => !own.is_empty(),
        "embed" => !message.embeds.is_empty(),
        "sound" => {
            message.voice.is_some()
                || own.iter().any(|file| {
                    let name = file.name.to_lowercase();
                    ["mp3", "ogg", "wav", "flac", "m4a", "opus", "aac"]
                        .iter()
                        .any(|kind| name.ends_with(&format!(".{kind}")))
                })
        }
        "poll" => message.poll.is_some(),
        "sticker" => message
            .attachments
            .iter()
            .any(|file| matches!(file.shown, Shown::Sticker)),
        "snapshot" => message.forwarded,
        _ => false,
    }
}

/// Whether `message` links to `host` or a site under it.
fn links_to(message: &Message, host: &str) -> bool {
    let host = host.to_lowercase();
    let text = message.content.to_lowercase();
    text.split("://").skip(1).any(|link| {
        let site = link
            .split(|character: char| {
                character.is_whitespace() || matches!(character, '/' | '?' | '#' | ':' | ')' | '>')
            })
            .next()
            .unwrap_or_default();
        site == host
            || site
                .strip_suffix(host.as_str())
                .is_some_and(|sub| sub.ends_with('.'))
    })
}

/// Looks through the messages kept of `channels`, by id, for this login:
/// those `query` asks for and `shows` lets through. None once `stop` says
/// so, asked before each channel. It reads the disk, so it's called off the
/// window's thread and the async ones.
pub fn search_kept(
    channels: &[String],
    query: &KeptQuery,
    sort: Sort,
    shows: impl Fn(&Message) -> bool,
    stop: impl Fn() -> bool,
) -> Option<KeptFound> {
    let mut total = 0;
    let mut first: BTreeMap<u64, Message> = BTreeMap::new();
    for channel in channels {
        if stop() {
            return None;
        }
        if !query.any("channel_id", |id| id == channel) {
            continue;
        }
        let Some(file) = channel_file(channel).filter(|file| file.is_file()) else {
            continue;
        };
        let Some(messages) = read_sealed::<Vec<Message>>(&file, "a saved Discord channel") else {
            continue;
        };
        for message in messages {
            if !shows(&message) || !query.finds(&message) {
                continue;
            }
            total += 1;
            first.insert(message.order(), message);
            if first.len() > KEPT_HITS {
                match sort {
                    Sort::Oldest => first.pop_last(),
                    Sort::Newest | Sort::Relevant => first.pop_first(),
                };
            }
        }
    }
    let mut messages: Vec<Message> = first.into_values().collect();
    if sort != Sort::Oldest {
        messages.reverse();
    }
    Some(KeptFound { total, messages })
}

/// Changes the messages kept of `channel`, by snowflake, if any are:
/// `change` says whether it did. The channel counts as used no later than
/// before. False when the file couldn't be read or written now, as another
/// program holds it: the change is still to make. It reads and writes the
/// disk, as [`search_kept`].
pub fn change_messages(
    channel: &str,
    change: impl FnOnce(&mut BTreeMap<u64, Message>) -> bool,
) -> bool {
    let _changing = lock(&CHANGING_MESSAGES);
    let Some(file) = channel_file(channel).filter(|file| file.is_file()) else {
        return true;
    };
    let used = std::fs::metadata(&file).and_then(|metadata| metadata.modified());
    let Some(messages) = read_sealed::<Vec<Message>>(&file, "a saved Discord channel") else {
        // Another login's, or one that will never read, isn't tried again.
        return !unread(&mine(&file));
    };
    let mut messages: BTreeMap<u64, Message> = messages
        .into_iter()
        .map(|message| (message.order(), message))
        .collect();
    if !change(&mut messages) {
        return true;
    }
    let left: Vec<&Message> = messages.values().collect();
    if let Err(error) = write_sealed(&file, &left) {
        tracing::warn!(%error, "could not change a saved Discord channel");
        return false;
    }
    if let (Ok(used), Ok(kept)) = (used, std::fs::File::options().write(true).open(&file)) {
        let _ = kept.set_modified(used);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(content: &str) -> Message {
        Message {
            id: "1000".into(),
            channel_id: "40".into(),
            author_id: "7".into(),
            content: content.into(),
            ..Message::default()
        }
    }

    fn finds(content: &str, message: &Message) -> bool {
        KeptQuery::new(vec![("content", content.to_owned())]).finds(message)
    }

    #[test]
    fn words_are_found_where_a_word_starts_whatever_their_case() {
        let said = message("Il Concerto è venerdì, porta i biglietti <:festa:123456>");
        for words in [
            "concerto",
            "CONC bigl",
            "\"è venerdì\"",
            "venerdì,",
            "festa",
        ] {
            assert!(finds(words, &said), "{words}");
        }
        for words in ["certo", "concerto sabato", "\"venerdì è\"", "123456"] {
            assert!(!finds(words, &said), "{words}");
        }
        // Writing without spaces has its words anywhere.
        assert!(finds("東京", &message("明日東京へ")));
        // Whom it mentions is an id, not a word.
        assert!(!finds("99", &message("ask <@99> about it")));
        assert!(finds("ask \"about it", &message("ask <@99> about it")));
    }

    #[test]
    fn what_was_sealed_and_notices_are_never_found() {
        let notice = Message {
            system: Some("joined".into()),
            ..message("plan")
        };
        let own_answer = Message {
            ephemeral: true,
            ..message("plan")
        };
        assert!(finds("plan", &message("plan")));
        assert!(!finds("plan", &notice));
        assert!(!finds("plan", &own_answer));
        let sealed = format!("{}plan", crate::secret::PREFIX);
        assert!(!finds("plan", &message(&sealed)));
    }

    #[test]
    fn filters_ask_what_discords_do() {
        let with = |filters: &[(&'static str, &str)], message: &Message| {
            let params = filters
                .iter()
                .map(|(name, value)| (*name, (*value).to_owned()))
                .collect();
            KeptQuery::new(params).finds(message)
        };
        let link = message("see https://docs.example.com/page");
        assert!(with(&[("has", "link")], &link));
        assert!(!with(&[("has", "-link")], &link));
        assert!(!with(&[("has", "link"), ("has", "file")], &link));
        assert!(with(&[("link_hostname", "example.com")], &link));
        assert!(!with(&[("link_hostname", "ample.com")], &link));
        assert!(with(&[("author_id", "8"), ("author_id", "7")], &link));
        assert!(!with(&[("author_id", "0")], &link));
        assert!(with(&[("min_id", "1000"), ("max_id", "1001")], &link));
        assert!(!with(&[("max_id", "1000")], &link));
        assert!(with(&[("pinned", "false")], &link));
        assert!(with(&[("author_type", "user")], &link));
        assert!(!with(&[("author_type", "bot")], &link));
        assert!(!with(&[("channel_id", "41")], &link));
    }
}
