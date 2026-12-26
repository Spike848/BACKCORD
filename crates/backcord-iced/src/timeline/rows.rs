//! What each row is before it's drawn: its look (grouping, the dividers
//! above it, its time, its body laid out), the history's edge over the
//! first, and the height a row is placed at until it's measured.

use std::sync::Arc;

use backcord_core::{
    application::{AppState, Navigation},
    chat::{self, ChatMessage, Placement},
    network::Network,
};

use crate::{
    markdown::{self, Body},
    media::Gallery,
};

use super::{
    AUTHOR_GAP, AUTHOR_LINE, AVATAR, CHAR, CONTENT_PAD, Clock, DIVIDED_GAP, DIVIDER, EDGE, END_PAD,
    FILE_CARD, GUTTER, INTRO_CHANNEL, INTRO_DIRECT, INTRO_SERVER, LINE_HEIGHT, ROW_GAP, TAIL,
    THREAD_CHIP,
};

/// Whether `message` continues the group of the one `before` it, as
/// Discord groups them: the same person within seven minutes (timestamps
/// are seconds), not replying or answering a command, and no notice. A
/// webhook speaks for several people under one id (a bridge, a proxy), so a
/// bot's or webhook's name must be the same too.
pub fn continues(before: &ChatMessage, message: &ChatMessage) -> bool {
    if before.notice.is_some() || message.notice.is_some() {
        return false;
    }
    fn sender(message: &ChatMessage) -> &str {
        if message.sender.is_empty() {
            &message.author
        } else {
            &message.sender
        }
    }
    let close = before.timestamp == 0
        || message.timestamp == 0
        || message.timestamp.abs_diff(before.timestamp) <= 7 * 60;
    let same =
        sender(before) == sender(message) && (!message.bot || before.author == message.author);
    message.reply.is_none() && message.used.is_none() && same && close
}

/// What a row shows beyond its message: whether it starts a group, a new
/// day's date, the "New" divider, the marigold tint, whether it's the
/// last, and its text laid out.
#[derive(Clone, Debug)]
pub struct RowLook {
    /// Its message's item, shared, so what a click on the row sends names
    /// the message whatever place it holds by the time it's handled.
    pub item: Arc<str>,
    pub first: bool,
    pub day: Option<String>,
    pub unread_start: bool,
    pub highlighted: bool,
    pub last: bool,
    pub body: Arc<Laid>,
    /// Its message's local date, worked out once.
    pub date: Option<chrono::NaiveDate>,
    /// When it was sent, on the clock Messages' settings chose, shared
    /// with the look it was worked out for.
    pub time: Arc<str>,
    /// What shows after its author's name: Show Me Your Name's, Show
    /// Roles in Chat's and Staff Tags' (`name_tags`), shared by their rows.
    pub author: Option<Arc<crate::name_tags::AuthorTags>>,
}

/// A message's text laid out: its body, which it derefs to, and its
/// embeds' Markdown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Laid {
    pub body: Body,
    pub embeds: Vec<EmbedText>,
    /// Each of its apps' cards' text rows.
    pub cards: Vec<Vec<Body>>,
    /// The reply quote's single-line snippet, whitespace collapsed.
    pub reply: String,
    /// The codes of the Discord invites its text links to, whose cards
    /// show under it.
    pub invites: Vec<String>,
    /// The scheduled events its text links to, whose cards show under it.
    pub events: Vec<backcord_core::discord::EventLink>,
    /// The ids of the quests its text links to, whose cards show under it.
    pub quests: Vec<String>,
    /// The codes of the gifts its text links to, whose cards show under it.
    pub gifts: Vec<String>,
    /// The Discord messages its text links to, whose cards show under it.
    pub linked: Vec<backcord_core::discord::MessageLink>,
}

impl std::ops::Deref for Laid {
    type Target = Body;

    fn deref(&self) -> &Body {
        &self.body
    }
}

/// An embed's Markdown: its description and each field's name and value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EmbedText {
    /// The title laid out as Markdown, bold, as Discord's client draws it:
    /// its custom emoji as pictures and its styles.
    pub title: Option<Body>,
    pub description: Body,
    pub fields: Vec<(Body, Body)>,
    /// How wide its text is unwrapped, measured when it first shows
    /// (`message/embed.rs`): a short card is only as wide as it.
    pub width: std::sync::OnceLock<f32>,
}

/// Where the spoilers of a message's embeds and cards count from, past any
/// its own text can hold, and how many each of their texts may.
const CARD_SPOILERS: usize = 10_000;
const TEXT_SPOILERS: usize = 1_000;

impl RowLook {
    /// Whether it's laid out as `other` is, so a height measured for one
    /// fits the other.
    pub fn same_place(&self, other: &RowLook) -> bool {
        self.same_spot(other) && Arc::ptr_eq(&self.body, &other.body)
    }

    /// Whether it has what `other` has around its message: the same place
    /// in a group and the same dividers over it.
    pub fn same_spot(&self, other: &RowLook) -> bool {
        self.first == other.first
            && self.day == other.day
            && self.unread_start == other.unread_start
            && self.last == other.last
    }

    pub(super) fn divided(&self) -> bool {
        self.day.is_some() || self.unread_start
    }
}

/// What a timeline's rows are marked by: the last message read (those
/// after it that call on this account are tinted), and the first unread,
/// over which the "New" divider shows.
#[derive(Clone, Copy, Debug, Default)]
pub struct Marks<'a> {
    pub seen: Option<&'a str>,
    pub first_unread: Option<&'a str>,
}

/// The rows' looks: a message's text laid out and its date are those of
/// its `old` look, or made (`body`); a group's first row has its author's
/// tags (`author`, asked once for each sender).
pub fn row_looks<'a>(
    messages: &[Arc<ChatMessage>],
    marks: Marks<'_>,
    clock: Clock,
    old: impl Fn(usize) -> Option<&'a RowLook>,
    mut body: impl FnMut(usize) -> Arc<Laid>,
    mut author: impl FnMut(&ChatMessage) -> Option<Arc<crate::name_tags::AuthorTags>>,
) -> Vec<RowLook> {
    let mut authors: std::collections::HashMap<&str, Option<Arc<crate::name_tags::AuthorTags>>> =
        std::collections::HashMap::new();
    let first_new = chat::first_new(messages, marks.seen);
    let now = backcord_core::clock::now_ms() / 1000;
    let mut before_date = None;
    messages
        .iter()
        .enumerate()
        .map(|(index, message)| {
            let before = index.checked_sub(1).map(|before| &*messages[before]);
            let (item, laid, date, time) = match old(index) {
                Some(look) => (
                    look.item.clone(),
                    look.body.clone(),
                    look.date,
                    look.time.clone(),
                ),
                None => (
                    Arc::from(message.item.as_str()),
                    body(index),
                    backcord_core::clock::date(message.timestamp),
                    clock.sent(message, now).into(),
                ),
            };
            let new_day = date.is_some() && (before.is_none() || before_date != date);
            before_date = date;
            // The author shows again below the "New" divider.
            let unread_start = marks.first_unread == Some(message.item.as_str());
            let first =
                new_day || unread_start || before.is_none_or(|before| !continues(before, message));
            // A notice has no tags (`author_tags`): asked for its sender, it
            // would leave none for their messages after it.
            let author = if first && message.notice.is_none() {
                authors
                    .entry(message.sender.as_str())
                    .or_insert_with(|| author(message))
                    .clone()
            } else {
                None
            };
            RowLook {
                item,
                first,
                author,
                day: new_day.then(|| {
                    backcord_iced_kit::i18n::t(backcord_core::clock::day(message.timestamp))
                }),
                unread_start,
                highlighted: message.highlighted(index >= first_new),
                last: index + 1 == messages.len(),
                body: laid,
                date,
                time,
            }
        })
        .collect()
}

/// Whether [`body_of`] lays two forms of a message out the same: its text,
/// mentions, emoji, embeds' and cards' text. A notice's words name people,
/// so a notice is the same only when it's equal.
pub fn same_text(a: &ChatMessage, b: &ChatMessage) -> bool {
    if a.notice.is_some() || b.notice.is_some() {
        return a == b;
    }
    a.item == b.item
        && a.formatted == b.formatted
        && a.body == b.body
        && a.mentions == b.mentions
        && a.emoji == b.emoji
        && a.reply.as_ref().map(|reply| reply.body.as_str())
            == b.reply.as_ref().map(|reply| reply.body.as_str())
        && a.cards == b.cards
        && a.embeds.len() == b.embeds.len()
        && a.embeds.iter().zip(&b.embeds).all(|(a, b)| {
            a.title == b.title
                && a.title_mentions == b.title_mentions
                && a.description == b.description
                && a.description_mentions == b.description_mentions
                && a.fields == b.fields
                // The card's width is measured from these too.
                && a.provider == b.provider
                && a.author == b.author
                && a.author_icon.is_some() == b.author_icon.is_some()
        })
}

/// A message whose text leaves out its sounds' tags, what it mentions
/// moved up to where it is without them.
fn without_sounds(message: &ChatMessage) -> ChatMessage {
    use backcord_core::backcord_discord::message::sound_tags;
    let mut bare = message.clone();
    for (range, _) in sound_tags(&message.body).into_iter().rev() {
        for at in bare.mentions.iter_mut().flat_map(|mention| &mut mention.at) {
            if *at >= range.end {
                *at -= range.len();
            }
        }
        bare.body.replace_range(range, "");
    }
    if bare.body.trim().is_empty() {
        bare.body.clear();
    }
    bare
}

/// A message's text laid out: a notice's words, plain text as typed, or
/// its Markdown with mentions in `mention` (`0xrrggbb`) and its spoilers
/// covered but those `revealed`; and its embeds' Markdown.
pub fn body_of(
    message: &ChatMessage,
    mention: u32,
    text: u32,
    muted: u32,
    revealed: impl Fn(usize) -> bool,
) -> Laid {
    // Its sounds show as buttons under it, not as the tags in its text.
    let bare;
    let message = if message.sounds.is_empty() {
        message
    } else {
        bare = without_sounds(message);
        &bare
    };
    let body = if let Some(notice) = &message.notice {
        markdown::notice(message, notice, text, muted)
    } else if !message.formatted {
        let text_extras = crate::text_extras::config();
        let local = crate::text_extras::local_text(&text_extras, message);
        let mut body = markdown::plain(local.unwrap_or(&message.body));
        crate::text_extras::dress(&mut body, &text_extras, local.is_some());
        crate::game_mentions::dress(&mut body, mention);
        body
    } else {
        // Edit Messages Locally: its own text, whose mentions are as typed.
        let text_extras = crate::text_extras::config();
        let local = crate::text_extras::local_text(&text_extras, message);
        let mut body = markdown::parse_among(
            local.unwrap_or(&message.body),
            if local.is_some() {
                &[]
            } else {
                &message.mentions
            },
            &message.emoji,
            mention,
            &message.item,
            &revealed,
        );
        markdown::with_emoji(&mut body, &message.emoji);
        markdown::link_emoji(&mut body, &message.emoji, crate::picker::drawn);
        crate::emojiplus::with_emotes(&mut body);
        if backcord_core::extras::reveal_links() {
            markdown::reveal_links(&mut body);
        }
        if backcord_core::extras::limits_emoji() {
            markdown::limit_emoji(&mut body);
        }
        if backcord_core::extras::message_colors() {
            markdown::swatch_colors(&mut body);
        }
        if backcord_core::extras::highlights_urls() {
            markdown::highlight_urls(&mut body);
        }
        crate::text_extras::dress(&mut body, &text_extras, local.is_some());
        crate::game_mentions::dress(&mut body, mention);
        body
    };
    // Zalgo Filter and Hide Embed Links, in Plugins.
    let mut body = body;
    if message.notice.is_none() {
        crate::chat_extras::lay(&mut body, message);
    }
    // An embed's and a card's Markdown shows its mentions as links, its
    // spoilers covered and its custom emoji (animated ones too) as
    // pictures, as a message's body does.
    let counted = std::cell::Cell::new(CARD_SPOILERS);
    let laid_as = |markdown: &str, mentions: &[backcord_core::mention::Mentioned], name: bool| {
        let from = counted.replace(counted.get() + TEXT_SPOILERS);
        let shown = |index| revealed(from + index);
        let (emoji, item) = (&message.emoji, &message.item);
        let mut body = if name {
            markdown::parse_name(markdown, mentions, emoji, mention, item, shown)
        } else {
            markdown::parse_among(markdown, mentions, emoji, mention, item, shown)
        };
        count_spoilers_from(&mut body, from);
        markdown::with_emoji(&mut body, &message.emoji);
        markdown::link_emoji(&mut body, &message.emoji, crate::picker::drawn);
        // Discord enlarges a message's own emoji alone.
        body.jumbo = false;
        body
    };
    let laid = |markdown: &str, mentions: &[backcord_core::mention::Mentioned]| {
        laid_as(markdown, mentions, false)
    };
    // A title and a field's name: bold throughout, and of one kind, a
    // heading's, a list's or a quote's mark shown as typed.
    let bold = |markdown: &str, mentions: &[backcord_core::mention::Mentioned]| {
        let marked = ["> ", ">>> "].iter().any(|mark| markdown.starts_with(mark));
        let mut body = if marked {
            let mentions: Vec<_> = mentions
                .iter()
                .cloned()
                .map(|mut mention| {
                    mention.at.iter_mut().for_each(|at| *at += 1);
                    mention
                })
                .collect();
            laid_as(&format!("\\{markdown}"), &mentions, true)
        } else {
            laid_as(markdown, mentions, true)
        };
        for run in body.parts.iter_mut().flat_map(|part| &mut part.runs) {
            run.bold = true;
        }
        body
    };
    let embeds = message
        .embeds
        .iter()
        .map(|embed| EmbedText {
            title: (!embed.title.is_empty()).then(|| bold(&embed.title, &embed.title_mentions)),
            description: laid(&embed.description, &embed.description_mentions),
            fields: embed
                .fields
                .iter()
                .map(|field| {
                    (
                        bold(&field.name, &field.name_mentions),
                        laid(&field.value, &field.value_mentions),
                    )
                })
                .collect(),
            width: std::sync::OnceLock::new(),
        })
        .collect();
    let cards = message
        .cards
        .iter()
        .map(|card| crate::components::laid(card, laid))
        .collect();
    let reply = message
        .reply
        .as_ref()
        .map(|reply| reply.body.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_default();
    let (invites, events, quests, gifts, linked) = if message.notice.is_none() {
        (
            backcord_core::discord::invite_codes(&message.body),
            backcord_core::discord::event_links(&message.body),
            backcord_core::discord::quest_links(&message.body),
            backcord_core::discord::gift_codes(&message.body),
            backcord_core::discord::message_links(&message.body),
        )
    } else {
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new())
    };
    Laid {
        body,
        embeds,
        cards,
        reply,
        invites,
        events,
        quests,
        gifts,
        linked,
    }
}

/// Counts `body`'s covered spoilers from `from` rather than 0, so a click
/// on one shows it and none of the message's others.
fn count_spoilers_from(body: &mut Body, from: usize) {
    use backcord_core::spoiler;
    for run in body
        .parts
        .iter_mut()
        .flat_map(markdown::each_runs)
        .flatten()
        .filter(|run| run.hidden)
    {
        let link = run.link.as_deref().and_then(spoiler::target);
        if let Some(link) = link.map(|(item, index)| spoiler::link(item, from + index)) {
            run.link = Some(link);
        }
    }
}

/// "Forwarded" over what a forward carries, and its original's place under.
const FORWARD_LINES: f32 = 40.0;

/// Show more's height under a folded text, at the messages' own size.
const SHOW_MORE: f32 = 17.0;

/// What the history's edge shows, at the timeline's first row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edge {
    pub ready: bool,
    pub loading: bool,
    pub failed: bool,
    pub start: bool,
    /// The timeline is a window of older messages: newer ones follow its
    /// last row, loading or failed to.
    pub detached: bool,
    pub loading_later: bool,
    pub later_failed: bool,
    pub direct: bool,
    pub thread: bool,
    pub name: String,
    pub intro: Intro,
}

/// Discord's welcome at the start of a server channel's history.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Intro {
    #[default]
    None,
    /// The server's first text channel: welcome to the server.
    Server(String),
    Channel,
    /// A one-to-one DM's: the other person, with what is shared.
    Direct,
}

impl Edge {
    /// The open room's, with its welcome: a server's for its first
    /// channel, else the channel's own.
    pub fn of(state: &AppState) -> Self {
        let room = state.selected_room();
        let intro = match (room, &state.navigation) {
            (Some(room), Navigation::Server(id))
                if room.network == Network::Discord
                    && !room.direct
                    && !room.voice
                    && room.parent.is_none() =>
            {
                let server = state.servers.iter().find(|server| &server.id == id);
                let first = server.is_some_and(|server| {
                    server
                        .channels
                        .iter()
                        .filter_map(|channel| state.rooms.iter().find(|room| &room.id == channel))
                        .find(|room| !room.voice && room.parent.is_none() && !room.forum)
                        .is_some_and(|first| first.id == room.id)
                });
                match server {
                    Some(server) if first => Intro::Server(server.name.clone()),
                    _ => Intro::Channel,
                }
            }
            // A one-to-one DM opens with the other person.
            (Some(room), _)
                if room.network == Network::Discord
                    && room.direct
                    && room.person.is_some()
                    && room.capabilities.dm_calls =>
            {
                Intro::Direct
            }
            _ => Intro::None,
        };
        Edge {
            ready: state.room_ready,
            loading: state.loading_history,
            failed: state.history_failed,
            start: state.history_start,
            detached: state.detached,
            loading_later: state.loading_later,
            later_failed: state.later_failed,
            direct: room.is_some_and(|room| room.direct),
            thread: room.is_some_and(|room| room.parent.is_some()),
            name: room.map(|room| room.name.clone()).unwrap_or_default(),
            intro,
        }
    }

    pub(super) fn welcome(&self) -> bool {
        self.start && self.intro != Intro::None
    }

    /// The height under the last row's message: Newer messages, while the
    /// timeline is a window of older ones.
    pub fn foot(&self) -> f32 {
        if self.ready && self.detached {
            EDGE
        } else {
            0.0
        }
    }

    /// Its height above the first row's message.
    pub fn height(&self) -> f32 {
        match &self.intro {
            _ if !self.ready => 0.0,
            Intro::Server(_) if self.start => INTRO_SERVER,
            Intro::Channel if self.start => INTRO_CHANNEL,
            Intro::Direct if self.start => INTRO_DIRECT,
            _ => EDGE,
        }
    }
}

/// A row's height before it's measured: the lines its text wraps to,
/// estimated by character count at the timeline's width, its pictures and
/// reactions, and the space and dividers above it. While it `folds`, a long
/// text is as tall as it's cut to, with Show more under it.
pub fn row_height(
    message: &ChatMessage,
    look: &RowLook,
    width: f32,
    edge: f32,
    folds: bool,
) -> f32 {
    // A forward's content is set in beside its bar, under "Forwarded".
    let inset = if message.forwarded {
        crate::message::FORWARD_INSET
    } else {
        0.0
    };
    let text_width = (width - GUTTER - END_PAD - inset).max(100.0);
    let per_line = (text_width / CHAR).floor().max(1.0) as usize;
    let wrapped = |line: &str| line.chars().count().div_ceil(per_line).max(1);
    let (mut lines, mut rows) = (0, 0);
    if !look.body.is_blank() {
        for part in &look.body.parts {
            let text = part.plain();
            if let Some(table) = &part.table {
                // The dashes under its head aren't drawn, and each row has
                // room around its text.
                let typed = text.split('\n').enumerate();
                lines += typed
                    .filter(|(at, _)| *at != 1)
                    .map(|(_, line)| wrapped(line))
                    .sum::<usize>();
                rows += table.rows.len();
            } else {
                lines += text.split('\n').map(wrapped).sum::<usize>();
            }
        }
    }
    let mut content = lines as f32 * LINE_HEIGHT + rows as f32 * markdown::TABLE_PAD.0 * 2.0;
    if look.body.jumbo {
        content *= 2.2;
    }
    let (long, cut, gap) = crate::message::FOLD;
    if folds && content > long {
        content = cut + gap + SHOW_MORE;
    }
    if message.forwarded {
        content += FORWARD_LINES;
    }
    let header = message.reply.is_some() || message.used.is_some();
    if header {
        content += LINE_HEIGHT;
    }
    if look.first && message.notice.is_none() {
        content += AUTHOR_LINE + AUTHOR_GAP;
    }
    let gallery = Gallery::of(&message.attachments, Placement::Message, text_width);
    if !gallery.is_empty() {
        content += gallery.size.height + 4.0;
    }
    if message
        .attachments
        .iter()
        .any(|attachment| attachment.placement == Placement::Sticker)
    {
        content += crate::message::STICKER + 4.0;
    }
    let files = crate::message::files(message, Placement::Message).count();
    content += files as f32 * (FILE_CARD + 4.0);
    if files > 0 && message.voice.is_some() {
        content += crate::playback::VOICE_CARD - FILE_CARD - 4.0;
    }
    if let Some(poll) = &message.poll {
        content += crate::polls::estimate(poll, text_width);
    }
    if message
        .notice
        .as_ref()
        .is_some_and(|notice| matches!(notice.kind, chat::NoticeKind::PollClosed(_)))
    {
        content += crate::polls::CLOSED;
    }
    if message.activity.is_some() {
        content += crate::message::ACTIVITY_CARD + 7.0;
    }
    if message.game_invite.is_some() {
        content += crate::message::GAME_INVITE_CARD + 7.0;
    }
    if !message.sounds.is_empty() {
        content += crate::message::SOUND_CHIP + 4.0;
    }
    content += message
        .cards
        .iter()
        .map(|card| crate::components::estimate(card, text_width))
        .sum::<f32>();
    for (place, laid) in look.body.embeds.iter().enumerate() {
        content += crate::message::embed_estimate(message, place, laid, text_width);
    }
    if !message.reactions.is_empty() {
        // The chips, and the 4 above them.
        content += 34.0;
    }
    content += look.body.invites.len() as f32 * (crate::message::INVITE_CARD + 7.0);
    content += look.body.events.len() as f32 * (crate::message::EVENT_CARD + 7.0);
    content += look.body.quests.len() as f32 * (crate::message::QUEST_CARD + 7.0);
    content += look.body.gifts.len() as f32 * (crate::message::GIFT_CARD + 7.0);
    content += look.body.linked.len() as f32 * (crate::message::LINKED_CARD + 7.0);
    if message.thread.is_some() {
        content += THREAD_CHIP;
    }
    if look.first && message.notice.is_none() {
        content = content.max(if header { 64.0 } else { AVATAR });
    }
    // Whole pixels, as rows are measured, so rows sit on whole pixels.
    (top_space(look) + edge + content + CONTENT_PAD * 2.0 + bottom_space(look)).round()
}

/// How tall a row is taken to be once its message changed, by the height it
/// had and its estimates before and now: as much taller, or shorter by as
/// large a part, as what was drawn may have been off its estimate.
pub fn changed_height(had: f32, before: f32, now: f32) -> f32 {
    if now >= before {
        had + now - before
    } else {
        (had * now / before.max(1.0)).round()
    }
}

/// The space above a row's message, its dividers' included.
pub(crate) fn top_space(look: &RowLook) -> f32 {
    if look.divided() {
        DIVIDED_GAP + DIVIDER
    } else if look.first {
        crate::access::group_gap()
    } else {
        ROW_GAP
    }
}

pub(super) fn bottom_space(look: &RowLook) -> f32 {
    if look.last { TAIL } else { ROW_GAP }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(sender: &str, timestamp: u64) -> ChatMessage {
        ChatMessage {
            sender: sender.into(),
            author: sender.into(),
            timestamp,
            ..ChatMessage::default()
        }
    }

    #[test]
    fn a_group_holds_one_persons_messages_for_seven_minutes() {
        let first = message("ann", 1_000_000);
        assert!(continues(&first, &message("ann", 1_000_000 + 6 * 60)));
        assert!(!continues(&first, &message("ann", 1_000_000 + 8 * 60)));
        assert!(!continues(&first, &message("bob", 1_000_010)));
    }

    /// Placed at its whole height, a long message folded to twelve lines
    /// put the scrollbar and every jump past it wrong until it was built.
    #[test]
    fn a_long_message_that_folds_is_estimated_at_its_folded_height() {
        let height = |lines: usize, folds: bool| {
            let messages = [Arc::new(ChatMessage {
                body: vec!["line"; lines].join("\n"),
                ..message("ann", 1_000_000)
            })];
            let looks = row_looks(
                &messages,
                Marks {
                    seen: None,
                    first_unread: None,
                },
                Clock::default(),
                |_| None,
                |index| Arc::new(body_of(&messages[index], 0, 0, 0, |_| false)),
                |_| None,
            );
            row_height(&messages[0], &looks[0], 800.0, 0.0, folds)
        };
        assert_eq!(height(10, true), height(10, false), "a short one is whole");
        assert_eq!(height(40, true), height(400, true));
        assert!(height(40, true) < height(15, false));
    }

    /// It counted a table's typed lines, its dashes too and not the room
    /// each row has.
    #[test]
    fn a_table_is_estimated_by_its_rows() {
        let height = |body: String| {
            let messages = [Arc::new(ChatMessage {
                body,
                formatted: true,
                ..message("ann", 1_000_000)
            })];
            let looks = row_looks(
                &messages,
                Marks::default(),
                Clock::default(),
                |_| None,
                |index| Arc::new(body_of(&messages[index], 0, 0, 0, |_| false)),
                |_| None,
            );
            let tables = looks[0].body.tables().len();
            (
                tables,
                row_height(&messages[0], &looks[0], 800.0, 0.0, false),
            )
        };
        markdown::set_tables(true);
        let (tables, table) = height(format!("| a | b |\n|---|---|{}", "\n| c | d |".repeat(9)));
        let (_, text) = height(["line"; 10].join("\n"));
        markdown::set_tables(false);
        assert_eq!(tables, 1);
        let room = 10.0 * markdown::TABLE_PAD.0 * 2.0;
        assert!((table - text - room).abs() < 0.01, "{table} and {text}");
    }

    #[test]
    fn a_changed_row_keeps_what_was_drawn_past_its_estimate() {
        assert_eq!(changed_height(50.0, 40.0, 62.0), 72.0, "a line more");
        assert_eq!(changed_height(100.0, 80.0, 40.0), 50.0, "half as tall");
        assert_eq!(changed_height(50.0, 40.0, 40.0), 50.0);
    }

    #[test]
    fn an_embed_is_estimated_by_how_much_it_says() {
        let height = |description: &str| {
            let messages = [Arc::new(ChatMessage {
                embeds: vec![chat::Embed {
                    description: description.into(),
                    ..chat::Embed::default()
                }],
                ..message("bot", 1_000_000)
            })];
            let looks = row_looks(
                &messages,
                Marks::default(),
                Clock::default(),
                |_| None,
                |index| Arc::new(body_of(&messages[index], 0, 0, 0, |_| false)),
                |_| None,
            );
            row_height(&messages[0], &looks[0], 800.0, 0.0, false)
        };
        let line = height("One line");
        assert_eq!(height("One line\nand another") - line, 18.0);
        assert!(height(&"many words ".repeat(100)) > line + 150.0);
    }

    /// A bot's card of twenty lines was placed as one of two, so the
    /// scrollbar and every jump past it were off until it was drawn.
    #[test]
    fn an_apps_card_is_estimated_by_how_much_it_says() {
        let height = |lines: usize, across: f32| {
            let card = chat::Card {
                framed: true,
                rows: vec![chat::CardRow::Text {
                    text: vec!["line"; lines].join("\n"),
                    mentions: Vec::new(),
                    beside: None,
                }],
                ..chat::Card::default()
            };
            crate::components::estimate(&card, across)
        };
        assert_eq!(height(20, 600.0) - height(1, 600.0), 19.0 * LINE_HEIGHT);
        assert_eq!(height(1, 40.0), 4.0 * LINE_HEIGHT + 36.0, "a letter a line");
    }

    /// A bot's card, pinned or linked, showed as an empty one.
    #[test]
    fn a_found_message_without_text_says_its_cards() {
        let text = |text: &str| chat::CardRow::Text {
            text: text.into(),
            mentions: Vec::new(),
            beside: None,
        };
        let card = |words: &str, spoiler| chat::Card {
            rows: vec![text(words)],
            spoiler,
            ..chat::Card::default()
        };
        let mut found = ChatMessage {
            formatted: true,
            embeds: vec![chat::Embed {
                title: "Build passed".into(),
                description: "In two minutes".into(),
                ..chat::Embed::default()
            }],
            cards: vec![card("Open", false), card("Secret", true)],
            ..message("bot", 1_000_000)
        };
        let said = |message: &ChatMessage| -> Vec<String> {
            let laid = body_of(message, 0, 0, 0, |_| false);
            crate::found::said(message, &laid)
                .into_iter()
                .map(Body::plain)
                .collect()
        };
        assert_eq!(said(&found), ["Build passed", "In two minutes", "Open"]);
        found.body = "Its own".into();
        assert_eq!(said(&found), ["Its own"]);
    }

    #[test]
    fn a_webhooks_names_each_start_a_group() {
        let hook = |name: &str| ChatMessage {
            author: name.into(),
            bot: true,
            ..message("hook", 1_000_000)
        };
        assert!(continues(&hook("Ann"), &hook("Ann")));
        assert!(!continues(&hook("Ann"), &hook("Bob")));
    }

    #[test]
    fn an_embeds_new_title_lays_the_message_out_again() {
        let titled = |title: &str| ChatMessage {
            embeds: vec![chat::Embed {
                title: title.into(),
                ..chat::Embed::default()
            }],
            ..message("bot", 1_000_000)
        };
        assert!(same_text(&titled("Open"), &titled("Open")));
        assert!(!same_text(&titled("Open"), &titled("Closed")));
    }

    #[test]
    fn an_embeds_names_are_bold_and_its_spoilers_covered_on_their_own() {
        let card = ChatMessage {
            formatted: true,
            item: "7".into(),
            body: "||mine||".into(),
            embeds: vec![chat::Embed {
                title: "# 1 **of** 2".into(),
                description: "||theirs||".into(),
                fields: vec![chat::EmbedField {
                    name: "Score".into(),
                    name_mentions: Vec::new(),
                    value: "3".into(),
                    value_mentions: Vec::new(),
                    inline: true,
                }],
                ..chat::Embed::default()
            }],
            ..message("bot", 1_000_000)
        };
        let all_bold = |body: &Body| {
            let mut runs = body.parts.iter().flat_map(|part| &part.runs);
            runs.all(|run| run.bold)
        };
        let laid = body_of(&card, 0, 0, 0, |index| index == 0);
        let embed = &laid.embeds[0];
        let title = embed.title.as_ref().expect("a title");
        assert_eq!(title.plain(), "# 1 of 2");
        assert!(all_bold(title) && all_bold(&embed.fields[0].0));
        assert!(!all_bold(&embed.fields[0].1));
        // The message's own is shown; the embed's waits for its own click.
        assert!(!laid.body.parts[0].runs[0].hidden);
        let covered = &embed.description.parts[0].runs[0];
        assert!(covered.hidden);
        let link = covered.link.as_deref().expect("a link");
        let (item, index) = backcord_core::spoiler::target(link).expect("a spoiler's");
        assert_eq!(item, "7");
        let laid = body_of(&card, 0, 0, 0, |clicked| clicked == index);
        assert!(laid.body.parts[0].runs[0].hidden);
        assert!(!laid.embeds[0].description.parts[0].runs[0].hidden);
    }

    /// "0. Rules" was a list, which starts at 1.
    #[test]
    fn an_embeds_names_are_no_lists() {
        for typed in ["0. Rules", "007. Bond", "- a", "* a", "> a", "# a", "-# a"] {
            let card = ChatMessage {
                formatted: true,
                embeds: vec![chat::Embed {
                    title: typed.into(),
                    ..chat::Embed::default()
                }],
                ..message("bot", 1_000_000)
            };
            let laid = body_of(&card, 0, 0, 0, |_| false);
            let title = laid.embeds[0].title.as_ref().expect("a title");
            assert_eq!(title.plain(), typed);
        }
    }

    #[test]
    fn a_notice_leaves_its_senders_tags_to_their_messages() {
        let notice = ChatMessage {
            notice: Some(chat::Notice {
                kind: chat::NoticeKind::Joined,
                text: "joined the server.".into(),
            }),
            ..message("ann", 1_000_000)
        };
        let messages = [Arc::new(notice), Arc::new(message("ann", 1_000_010))];
        let looks = row_looks(
            &messages,
            Marks {
                seen: None,
                first_unread: None,
            },
            Clock::default(),
            |_| None,
            |_| Arc::default(),
            |message| {
                message
                    .notice
                    .is_none()
                    .then(|| Arc::new(crate::name_tags::AuthorTags::default()))
            },
        );
        assert!(looks[0].author.is_none());
        assert!(looks[1].first);
        assert!(looks[1].author.is_some());
    }
}
