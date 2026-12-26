//! Search on this PC: the messages kept in `discord-messages/` looked
//! through for what a search box asks, with no index and nothing more on
//! disk. The files are read one at a time and let go of at once: with the
//! most there can be, [`CHANNELS`] of [`CHANNEL_MESSAGES`] each, 30,000
//! messages, that is one thread's work for about half a second (worked out
//! from what they take, not timed). Reading doesn't make a channel count as
//! used lately. Search Inside Files gives the texts of files BACKCORD has
//! already ([`Held`]): a message whose own words aren't enough is found by
//! theirs too, apart from the others.

use std::{borrow::Cow, collections::HashMap};

use super::*;
use crate::{components::Card, message::Shown, search::Sort};

/// The most messages a search gives back: Discord's page.
pub const KEPT_HITS: usize = 25;
/// The most it gives back that only their files' text has.
pub const FILE_HITS: usize = 10;
/// How much of a file saved is looked through, from its start, and of all of
/// them in one search: what's past it isn't found.
const FILE_LOOKED: usize = 512 * 1024;
const FILES_LOOKED: usize = 32 * 1024 * 1024;
/// How much of the line a file has the words in is shown, in characters, and
/// how much of that comes before them.
const LINE_SHOWN: usize = 160;
const LINE_BEFORE: usize = 40;

/// What a search found among the messages kept.
#[derive(Debug, Default)]
pub struct KeptFound {
    /// How many match in all.
    pub total: u32,
    /// The first [`KEPT_HITS`] of them, in the order asked for.
    pub messages: Vec<Message>,
    /// How many more only their files' text has, and the first
    /// [`FILE_HITS`] of them, each with where.
    pub in_files: u32,
    pub files: Vec<(Message, FileLine)>,
}

/// A file that has what's looked for: its name, and the line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileLine {
    pub name: String,
    pub line: String,
}

/// A text BACKCORD has of a message's file.
#[derive(Clone, Debug)]
pub enum HeldFile {
    /// Its preview, in memory.
    Shown(Arc<str>),
    /// Message Logger's copy on disk, by the name [`keep_logged_file`] gave.
    Saved(String),
}

/// The files' texts to look through. Nothing is downloaded for it.
#[derive(Debug, Default)]
pub struct Held {
    /// By message id, each with its place among the message's files.
    pub files: HashMap<String, Vec<(usize, HeldFile)>>,
    /// The messages of those shown, which may be older than those kept on
    /// disk: found by their files alone.
    pub messages: Vec<Message>,
}

/// What a message must have, read once for all of them.
#[derive(Debug, Default)]
pub struct KeptQuery {
    terms: Vec<Term>,
    /// The filters, as [`crate::search::Query::params`] names them.
    filters: Vec<(&'static str, String)>,
    held: Held,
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

    /// Looks through the texts of `held` too.
    pub fn with_files(mut self, held: Held) -> Self {
        self.held = held;
        self
    }

    /// The values of the filter `name`.
    fn values(&self, name: &str) -> impl Iterator<Item = &str> {
        self.filters
            .iter()
            .filter(move |(known, _)| *known == name)
            .map(|(_, value)| value.as_str())
    }

    /// Whether `message` is one it asks for.
    #[cfg(test)]
    fn finds(&self, message: &Message) -> bool {
        self.may_find(message) && self.says(&self.said(message))
    }

    /// Whether `message` may be found, whatever it says.
    fn may_find(&self, message: &Message) -> bool {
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
        self.passes(message)
    }

    /// What `message` says, if any word is looked for.
    fn said(&self, message: &Message) -> String {
        if self.terms.is_empty() {
            String::new()
        } else {
            said(message)
        }
    }

    /// Whether `text` has every word.
    fn says(&self, text: &str) -> bool {
        self.terms.iter().all(|term| term.is_in(text))
    }

    /// The first file held of `message` that has the words it doesn't say
    /// itself (`said`), and where. Those marked as spoilers are left out, as
    /// the line would show what they hide. What's read of saved ones is
    /// taken from `left`.
    fn in_files(&self, message: &Message, said: &str, left: &mut usize) -> Option<FileLine> {
        let held = self.held.files.get(&message.id)?;
        held.iter().find_map(|(index, held)| {
            let file = own_files(message)
                .get(*index)
                .filter(|file| !file.spoiler)?;
            let text = match held {
                HeldFile::Shown(text) => Cow::Borrowed(&**text),
                HeldFile::Saved(name) => {
                    let most = FILE_LOOKED.min(*left);
                    if most == 0 {
                        return None;
                    }
                    let data = super::tool_logs::logged_file_start(name, most)?;
                    *left -= data.len();
                    Cow::Owned(readable(data)?)
                }
            };
            Some(FileLine {
                name: file.name.clone(),
                line: self.line_in(&text, said)?,
            })
        })
    }

    /// The line of `text` with the most of the words, cut round the first of
    /// them, when `text` and `said` have them all between them.
    fn line_in(&self, text: &str, said: &str) -> Option<String> {
        let mut found: Vec<bool> = self.terms.iter().map(|term| term.is_in(said)).collect();
        let mut best: Option<(usize, &str)> = None;
        let mut low = String::new();
        for line in text.lines() {
            lowered(line, &mut low);
            let mut has = 0;
            for (term, found) in self.terms.iter().zip(&mut found) {
                if term.is_in(&low) {
                    has += 1;
                    *found = true;
                }
            }
            if has > best.map_or(0, |(most, _)| most) {
                best = Some((has, line));
            }
            if has == self.terms.len() {
                break;
            }
        }
        let (_, line) = best.filter(|_| found.iter().all(|found| *found))?;
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        lowered(&line, &mut low);
        let at = self.terms.iter().filter_map(|term| term.find(&low)).min();
        // As many characters in as in small letters, but for a few scripts'
        // letters, which only shifts the cut.
        let before = low[..at.unwrap_or(0)].chars().count();
        Some(cut_round(&line, before))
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
        self.find(text).is_some()
    }

    /// Where `text`, in small letters, first has it so.
    fn find(&self, text: &str) -> Option<usize> {
        let mut places = text.match_indices(self.text.as_str()).map(|(at, _)| at);
        places.find(|at| {
            self.anywhere
                || !text[..*at]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric)
        })
    }
}

/// A saved file's start as text; none when it isn't text.
fn readable(data: Vec<u8>) -> Option<String> {
    if data.contains(&0) {
        return None;
    }
    // In an older encoding, or cut in the middle of a character, what does
    // read is looked through.
    Some(match String::from_utf8(data) {
        Ok(text) => text,
        Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
    })
}

/// A file's `line` as it's compared, in `out`: in small letters, each run of
/// spaces one. Discord's markup means nothing there.
fn lowered(line: &str, out: &mut String) {
    out.clear();
    for next in line.chars() {
        if !next.is_whitespace() {
            out.extend(next.to_lowercase());
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
}

/// [`LINE_SHOWN`] characters of `line` round the `at`th.
fn cut_round(line: &str, at: usize) -> String {
    let start = if line.chars().count() <= LINE_SHOWN {
        0
    } else {
        at.saturating_sub(LINE_BEFORE)
    };
    let mut rest = line.chars().skip(start);
    let mut cut = String::new();
    if start > 0 {
        cut.push('…');
    }
    cut.extend(rest.by_ref().take(LINE_SHOWN));
    if rest.next().is_some() {
        cut.push('…');
    }
    cut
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
/// so, asked before each channel and each message with files to look through.
/// It reads the disk, so it's called off the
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
    let mut in_files = 0;
    let mut files: BTreeMap<u64, (Message, FileLine)> = BTreeMap::new();
    let mut left = FILES_LOOKED;
    for channel in channels {
        if stop() {
            return None;
        }
        if !query.any("channel_id", |id| id == channel) {
            continue;
        }
        let messages = channel_file(channel)
            .filter(|file| file.is_file())
            .and_then(|file| read_sealed::<Vec<Message>>(&file, "a saved Discord channel"))
            .unwrap_or_default();
        let mut looked_at: Vec<(Message, bool)> = messages
            .into_iter()
            .map(|message| (message, true))
            .collect();
        for held in &query.held.messages {
            if held.channel_id == *channel && !looked_at.iter().any(|(kept, _)| kept.id == held.id)
            {
                looked_at.push((held.clone(), false));
            }
        }
        for (message, kept) in looked_at {
            if !shows(&message) || !query.may_find(&message) {
                continue;
            }
            let said = query.said(&message);
            if query.says(&said) {
                if kept {
                    total += 1;
                    keep_first(&mut first, message.order(), message, sort, KEPT_HITS);
                }
                continue;
            }
            if !query.held.files.contains_key(&message.id) {
                continue;
            }
            if stop() {
                return None;
            }
            if let Some(line) = query.in_files(&message, &said, &mut left) {
                in_files += 1;
                let order = message.order();
                keep_first(&mut files, order, (message, line), sort, FILE_HITS);
            }
        }
    }
    Some(KeptFound {
        total,
        messages: in_order(first, sort),
        in_files,
        files: in_order(files, sort),
    })
}

/// Puts `found` among the first `most` in `sort`'s order.
fn keep_first<T>(first: &mut BTreeMap<u64, T>, order: u64, found: T, sort: Sort, most: usize) {
    first.insert(order, found);
    if first.len() > most {
        match sort {
            Sort::Oldest => first.pop_last(),
            Sort::Newest | Sort::Relevant => first.pop_first(),
        };
    }
}

fn in_order<T>(first: BTreeMap<u64, T>, sort: Sort) -> Vec<T> {
    let mut all: Vec<T> = first.into_values().collect();
    if sort != Sort::Oldest {
        all.reverse();
    }
    all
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

    /// A message with one text file, `text` in its preview.
    fn with_file(content: &str, spoiler: bool) -> Message {
        Message {
            attachment_ids: vec!["1".into()],
            attachments: vec![crate::message::Attachment {
                name: "notes.txt".into(),
                spoiler,
                ..Default::default()
            }],
            ..message(content)
        }
    }

    #[test]
    fn a_files_text_is_found_with_the_line_that_has_it() {
        let text = "First line\n\tThe  Invoice of <@99> is 42 euros\nlast invoice";
        let line = |words: &str, message: &Message| {
            let shown = HeldFile::Shown(text.into());
            let query = KeptQuery::new(vec![("content", words.to_owned())]).with_files(Held {
                files: HashMap::from([("1000".to_owned(), vec![(0, shown)])]),
                messages: vec![],
            });
            query.in_files(message, &query.said(message), &mut 0)
        };
        let sent = with_file("here it is", false);
        let found = line("invoice euros", &sent).expect("found");
        assert_eq!(found.name, "notes.txt");
        assert_eq!(found.line, "The Invoice of <@99> is 42 euros");
        // Some words in the message, the others in its file.
        assert!(line("here euros", &sent).is_some());
        assert!(line("\"last invoice\"", &sent).is_some());
        assert!(line("voice", &sent).is_none(), "inside a word");
        assert!(line("invoice missing", &sent).is_none());
        assert!(line("invoice", &with_file("", true)).is_none(), "a spoiler");
    }

    #[test]
    fn a_long_line_is_cut_round_the_words_and_what_is_no_text_is_not_read() {
        let query = KeptQuery::new(vec![("content", "needle".to_owned())]);
        let long = format!("{} needle {}", "è ".repeat(500), "x".repeat(100_000));
        let line = query.line_in(&long, "").expect("found");
        assert!(line.contains(" needle x"), "{line}");
        assert!(line.starts_with('…') && line.ends_with('…'));
        assert_eq!(line.chars().count(), LINE_SHOWN + 2);
        assert_eq!(readable(b"a\0b".to_vec()), None);
        assert!(readable(b"caff\xe8 needle".to_vec()).is_some_and(|text| text.contains("needle")));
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
