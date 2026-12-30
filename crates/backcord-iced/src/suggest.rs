//! Suggestions over the field being written in: the people, roles or
//! channels an `@` or `#` word may mention (the core's
//! `mention_suggestions`), or the emoji a `:name` word may be
//! (`backcord_core::emoji::suggestions`) and, in the composer where Chat's
//! "Show stickers in autocomplete results" is on, the stickers named for it
//! (`Application::sticker_suggestions`), one of which is sent at once as
//! the word leaves the draft. Up and Down light one, Tab, Enter
//! or a click takes it, Escape closes them until the word is left. They
//! follow the field typed in last: the composer or a message's edit.

use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{Space, button, column, container, row, text},
};
use std::sync::Arc;

use backcord_core::emoji::table as emojis;
use backcord_core::{
    application::{Action, AppState},
    chat::{ChatMember, ChatMessage},
    emoji::{self, Found, Suggested},
    mention,
};

use crate::{
    app::{App, Message},
    client::Client,
    composer::{Event, Writing},
    controls::lit_style,
    fonts::{BOLD, SEMIBOLD},
    pictures::Icon,
    style::{faded, hex},
    widgets::Pic,
};

/// Favorite Emoji First, in Plugins: `found`, the account's favourite
/// emoji first and in their order, the rest after as they were, as many as
/// a `:name` suggests.
fn favorites_lead<'a>(mut found: Vec<Suggested<'a>>, favorites: &[String]) -> Vec<Suggested<'a>> {
    use std::collections::HashMap;
    // Discord keeps a custom emoji by its id, a Unicode one by its name. Of
    // the custom ones only those found matter.
    let by_id: HashMap<&str, &str> = found
        .iter()
        .filter_map(|one| Some((one.custom?.id, one.found.key.as_str())))
        .collect();
    let none = HashMap::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    for (at, name) in favorites.iter().enumerate() {
        let key = match by_id.get(name.as_str()) {
            Some(key) => Some((*key).to_owned()),
            None => emoji::discord_key(name, &none).map(|(key, _)| key),
        };
        if let Some(key) = key {
            places.entry(key).or_insert(at);
        }
    }
    // Stable, so each side keeps its order.
    found.sort_by_key(|one| places.get(&one.found.key).copied().unwrap_or(usize::MAX));
    found.truncate(EMOJI_SUGGESTIONS);
    found
}

/// The most emoji a `:name` suggests, and stickers under them.
const EMOJI_SUGGESTIONS: usize = 10;
const STICKER_SUGGESTIONS: usize = 4;
/// A suggested sticker's picture, in its row.
const STICKER: u32 = 28;
/// A suggestion's row, and its heading's.
const ROW: f32 = 36.0;
const HEADING: f32 = 24.0;
/// A suggested emoji's picture, in its slot.
const EMOJI: u32 = 20;

/// What the suggestions are for, and which is lit.
#[derive(Default)]
pub struct Suggest {
    /// The field typed in last.
    pub field: Writing,
    /// Where the `@` or `#` word starts, and the one whose suggestions
    /// Escape closed.
    mention_at: Option<usize>,
    mention_dismissed: Option<usize>,
    /// The `:name` word: where its colon is, and the name; the one Escape
    /// closed; the emoji it suggests.
    emoji_word: Option<(usize, String)>,
    emoji_dismissed: Option<usize>,
    pub emoji: Vec<Found>,
    /// Each one's picture's address, for a custom emoji.
    emoji_pictures: Vec<Option<String>>,
    /// Each one's server, for a custom emoji, and which of those of its
    /// name it is, from 1, where there are several, as Discord's `~1`.
    emoji_from: Vec<(Option<String>, Option<usize>)>,
    /// The stickers the `:name` suggests under the emoji, in the composer,
    /// where Chat's "Show stickers in autocomplete results" is on.
    pub stickers: Vec<backcord_core::chat::Sticker>,
    /// The core's mention suggestions for the `@` or `#` word, and what
    /// they were worked out from: every member and author, so once per
    /// change, not per view.
    mentions: Vec<mention::Candidate>,
    mentions_for: Option<MentionsFrom>,
    /// The `<t:` word: where it starts and the seconds typed after it; the
    /// one Escape closed.
    time_word: Option<(usize, String)>,
    time_dismissed: Option<usize>,
    /// The suggestion lit, and whether the keys moved the light since the
    /// list changed.
    index: usize,
    pub moved: bool,
    /// Where the pointer last was over the commands' list.
    pub pointer: Option<iced::Point>,
    /// How far the app commands' list is scrolled, for the rows to build.
    pub command_offset: f32,
    /// Where it goes on its own.
    pub going: Option<crate::commands::Going>,
    /// The commands of the channel's composer, and of the one beside: each
    /// may write its own.
    commands: crate::commands::Kept,
    commands_beside: crate::commands::Kept,
}

/// What the core's mention suggestions come from: the word, the room,
/// its members and those found by name, its authors, its roles and
/// groups. The lists are held, so one let go can't be mistaken for a new
/// one made where it was.
struct MentionsFrom {
    query: Option<(char, String)>,
    selected: Option<String>,
    members: Option<Arc<Vec<ChatMember>>>,
    messages: Arc<Vec<Arc<ChatMessage>>>,
    /// The messages beside, while it's written in the composer there.
    beside: Option<Arc<Vec<Arc<ChatMessage>>>>,
    found: u64,
}

impl MentionsFrom {
    fn of(state: &AppState) -> Self {
        use std::hash::{Hash, Hasher};
        let mut found = std::hash::DefaultHasher::new();
        for member in &state.found_members {
            (&member.id, &member.name, &member.avatar).hash(&mut found);
        }
        for group in &state.mention_groups {
            (&group.name, &group.mention).hash(&mut found);
        }
        Self {
            query: state.mention_query.clone(),
            selected: state.selected.clone(),
            members: state
                .members
                .as_ref()
                .and_then(|members| members.as_ref().ok())
                .cloned(),
            messages: state.messages.clone(),
            beside: state
                .aside
                .as_ref()
                .filter(|_| state.mention_beside)
                .map(|aside| aside.messages.clone()),
            found: found.finish(),
        }
    }

    fn same(&self, other: &Self) -> bool {
        self.query == other.query
            && self.selected == other.selected
            && self.found == other.found
            && Arc::ptr_eq(&self.messages, &other.messages)
            && match (&self.beside, &other.beside) {
                (Some(this), Some(that)) => Arc::ptr_eq(this, that),
                (None, None) => true,
                _ => false,
            }
            && match (&self.members, &other.members) {
                (Some(this), Some(that)) => Arc::ptr_eq(this, that),
                (None, None) => true,
                _ => false,
            }
    }
}

impl Suggest {
    /// What's kept of the command of the composer `which`.
    pub fn kept(&self, which: Writing) -> &crate::commands::Kept {
        match which {
            Writing::Aside => &self.commands_beside,
            _ => &self.commands,
        }
    }

    /// Another commands' list shows, or none: it opens at its top, its first
    /// row lit.
    pub fn list_anew(&mut self) {
        self.set_index(0);
        self.pointer = None;
        self.command_offset = 0.0;
        self.going = None;
    }

    /// The light moves `step` rows among `count`, going round both ways; a
    /// page's worth stops at the ends.
    pub fn step(&mut self, step: i32, count: usize) {
        if count == 0 {
            return;
        }
        self.moved = true;
        let to = self.lit(count) as i64 + i64::from(step);
        let count = count as i64;
        let to = if step.abs() > 1 {
            to.clamp(0, count - 1)
        } else {
            to.rem_euclid(count)
        };
        self.index = to as usize;
    }

    /// The keys' first move in a list with nothing lit: to its first row, or
    /// up from it to its last.
    pub fn begin(&mut self, step: i32, count: usize) {
        self.moved = true;
        self.index = if step < 0 { count.saturating_sub(1) } else { 0 };
    }

    pub fn set_index(&mut self, index: usize) {
        self.index = index;
        self.moved = false;
    }

    /// The pointer lit row `index`.
    pub fn point_to(&mut self, index: usize) {
        self.index = index;
    }

    /// Sending or switching rooms closes them all, and what Escape closed
    /// is of the text that went: a word there in the next one suggests.
    pub fn clear(&mut self, client: &mut Client) {
        self.mention_at = None;
        self.mention_dismissed = None;
        self.emoji_dismissed = None;
        self.time_dismissed = None;
        self.mentions.clear();
        self.mentions_for = None;
        self.emoji_word = None;
        self.emoji.clear();
        self.emoji_pictures.clear();
        self.emoji_from.clear();
        self.stickers.clear();
        self.time_word = None;
        self.command_offset = 0.0;
        if client.state().mention_query.is_some() {
            client.dispatch(Action::MentionQuery(None));
        }
    }

    /// The lit one of `count`, the arrows going round.
    pub fn lit(&self, count: usize) -> usize {
        if count == 0 { 0 } else { self.index % count }
    }
}

/// One list's rows: an app's commands or an option's values, mentions, or
/// emoji.
enum Shown<'a> {
    Commands(std::rc::Rc<crate::commands::CommandList>),
    Mentions(&'a [mention::Candidate]),
    Emoji,
    /// Discord's timestamp formats for a `<t:` word.
    Times,
}

/// Discord's timestamp styles, as its suggestions list them, with their
/// names.
pub const TIME_STYLES: [(char, &str); 7] = [
    ('t', "Short Time"),
    ('T', "Long Time"),
    ('d', "Short Date"),
    ('D', "Long Date"),
    ('f', "Short Date/Time"),
    ('F', "Long Date/Time"),
    ('R', "Relative Time"),
];

/// The `<t:` word the caret is at the end of: where it starts, and the
/// seconds typed after it so far (none yet: now).
pub fn time_query(text: &str, caret: usize) -> Option<(usize, &str)> {
    let before = text.get(..caret)?;
    let at = before.rfind("<t:")?;
    let typed = &before[at + 3..];
    (typed.len() <= 12 && typed.chars().all(|c| c.is_ascii_digit())).then_some((at, typed))
}

/// The Unix time a `<t:` word's suggestions are for: the seconds typed, or
/// now.
fn time_of(typed: &str) -> u64 {
    typed
        .parse()
        .unwrap_or_else(|_| backcord_core::clock::now_ms() / 1000)
}

/// How many suggestions show, for the arrows to go round.
pub fn suggestion_count(app: &App) -> usize {
    match shown_suggestions(app.ctx()) {
        Some(Shown::Commands(list)) => list.rows.len(),
        Some(Shown::Mentions(found)) => found.len(),
        Some(Shown::Emoji) => {
            app.composer.suggest.emoji.len() + app.composer.suggest.stickers.len()
        }
        Some(Shown::Times) => TIME_STYLES.len(),
        None => 0,
    }
}

/// The lit suggestion as a screen reader says it.
pub fn lit_words(app: &App) -> String {
    let suggest = &app.composer.suggest;
    let two = |name: &str, more: &str| {
        if more.is_empty() {
            name.to_owned()
        } else {
            format!("{name}, {more}")
        }
    };
    let words = match shown_suggestions(app.ctx()) {
        Some(Shown::Commands(list)) => list
            .rows
            .get(suggest.lit(list.rows.len()))
            .map(|row| two(&row.name, &row.description)),
        Some(Shown::Mentions(found)) => found
            .get(suggest.lit(found.len()))
            .map(|one| two(&one.name, one.username.as_deref().unwrap_or_default())),
        Some(Shown::Emoji) => {
            let lit = suggest.lit(suggest.emoji.len() + suggest.stickers.len());
            match suggest.emoji.get(lit) {
                Some(emoji) => Some(emoji.name.clone()),
                None => suggest
                    .stickers
                    .get(lit.wrapping_sub(suggest.emoji.len()))
                    .map(|sticker| sticker.name.clone()),
            }
        }
        Some(Shown::Times) => {
            let (_, name) = TIME_STYLES[suggest.lit(TIME_STYLES.len())];
            Some(backcord_iced_kit::i18n::tr(name).to_owned())
        }
        None => None,
    };
    words.unwrap_or_default()
}

/// The caret moved in `which`: the `@`, `#` or `:name` word at it is
/// found, unless Escape closed its suggestions.
pub fn caret_moved(app: &mut App, which: Writing, text: &str, caret: usize) {
    let suggest = &mut app.composer.suggest;
    if suggest.field != which {
        suggest.field = which;
        suggest.mention_dismissed = None;
        suggest.emoji_dismissed = None;
        suggest.list_anew();
    }
    let time = time_query(text, caret);
    if time.is_none() {
        suggest.time_dismissed = None;
    }
    let time = time
        .filter(|(at, _)| suggest.time_dismissed != Some(*at))
        .map(|(at, typed)| (at, typed.to_owned()));
    if suggest.time_word.as_ref().map(|(at, _)| *at) != time.as_ref().map(|(at, _)| *at) {
        suggest.index = 0;
    }
    suggest.time_word = time;
    let word = emoji::query(text, caret);
    if word.is_none() {
        suggest.emoji_dismissed = None;
    }
    let word = word
        .filter(|(at, _)| suggest.emoji_dismissed != Some(*at))
        .map(|(at, name)| (at, name.to_owned()));
    if suggest.emoji_word != word {
        suggest.index = 0;
        suggest.emoji.clear();
        suggest.emoji_pictures.clear();
        suggest.stickers = match &word {
            Some((_, name)) if which == Writing::Draft => app
                .client
                .app
                .sticker_suggestions(name, STICKER_SUGGESTIONS),
            _ => Vec::new(),
        };
        if let Some((_, name)) = &word {
            let favorites_first = app.layout.prefs.favorite_emoji_first.unwrap_or(true);
            let unicode_only = app.layout.prefs.no_server_emoji.unwrap_or(false);
            // No Server Emojis, in Plugins: Unicode's alone.
            let custom = (!unicode_only)
                .then(|| app.client.app.usable_emoji())
                .into_iter()
                .flatten();
            let found = if favorites_first {
                favorites_lead(
                    emoji::suggestions(name, custom, crate::picker::drawn, EMOJI_SUGGESTIONS * 8),
                    &app.client.state().discord_emojis.favorites,
                )
            } else {
                emoji::suggestions(name, custom, crate::picker::drawn, EMOJI_SUGGESTIONS)
            };
            suggest.emoji_pictures = found
                .iter()
                .map(|one| {
                    let custom = one.custom?;
                    backcord_core::discord::custom_emoji_picture(custom.id, custom.animated)
                })
                .collect();
            suggest.emoji_from = found
                .iter()
                .enumerate()
                .map(|(at, one)| {
                    let Some(custom) = one.custom else {
                        return (None, None);
                    };
                    let alike = |other: &&Suggested<'_>| other.found.name == one.found.name;
                    let same = found.iter().filter(alike).count();
                    let nth = found[..=at].iter().filter(alike).count();
                    (Some(custom.server.to_owned()), (same > 1).then_some(nth))
                })
                .collect();
            suggest.emoji = found.into_iter().map(|one| one.found).collect();
            // Twitch Emotes: the emotes of this name, after the emoji, each
            // with its picture and, where a server's name goes, its source.
            for (found, picture, source) in crate::emojiplus::suggestions(name, 5) {
                suggest.emoji.push(found);
                suggest.emoji_pictures.push(Some(picture));
                suggest.emoji_from.push((Some(source), None));
            }
        }
        suggest.emoji_word = word;
    }
    // An app command's option offers its own people, roles and
    // channels.
    let commanding = crate::commands::command(app.client.state(), which).is_some();
    let found = mention::query(text, caret).filter(|_| !commanding);
    if found.is_none() {
        suggest.mention_dismissed = None;
    }
    let found = found.filter(|(at, ..)| suggest.mention_dismissed != Some(*at));
    suggest.mention_at = found.map(|(at, ..)| at);
    let query = found.map(|(_, sigil, query)| (sigil, query.to_owned()));
    let beside = which == Writing::Aside;
    if query.is_some() && app.client.state().mention_beside != beside {
        app.client.dispatch(Action::MentionBeside(beside));
    }
    let mut worked_out = None;
    if app.client.state().mention_query != query {
        app.composer.suggest.index = 0;
        app.client.dispatch(Action::MentionQuery(query));
        // The core looked through everyone to know whether to search.
        worked_out = app.client.app.take_mentions_found();
    }
    mentions_from(app, worked_out);
    // With neither a `/` word nor a command, the commands' list is gone,
    // and opens again at its top.
    if !crate::commands::open_in(app.client.state(), which) {
        app.composer.suggest.pointer = None;
        app.composer.suggest.command_offset = 0.0;
    }
}

/// The keys went to the field `which`, or one of its pills was clicked: a
/// commands' list open over another composer leaves it (Escape, Enter and
/// the arrows are this field's), and one it left open shows again, over it.
pub fn turn_to(app: &mut App, which: Writing) {
    let from = app.composer.suggest.field;
    let state = app.client.state();
    let open = |which| crate::commands::open_in(state, which);
    if from != which && (open(from) || open(which)) {
        let draft = crate::composer::writing(app.ctx(), which);
        let (text, caret) = (draft.text(), draft.caret());
        caret_moved(app, which, &text, caret);
    }
}

/// Works the mention suggestions out again when what they come from
/// changed; on each sync and as the caret moves. The commands' list is worked
/// out anew when it's next shown, and a new pill comes in.
pub fn mentions_sync(app: &mut App) {
    mentions_from(app, None);
}

/// [`mentions_sync`], with the suggestions the core just worked out for this
/// word, if it did.
fn mentions_from(app: &mut App, worked_out: Option<Vec<mention::Candidate>>) {
    let state = app.client.state();
    let suggest = &mut app.composer.suggest;
    for (which, kept) in [
        (Writing::Draft, &mut suggest.commands),
        (Writing::Aside, &mut suggest.commands_beside),
    ] {
        kept.listed.forget();
        kept.pills.follow(crate::commands::command(state, which));
    }
    if app.composer.suggest.mention_at.is_none() || state.mention_query.is_none() {
        app.composer.suggest.mentions.clear();
        app.composer.suggest.mentions_for = None;
        return;
    }
    let from = MentionsFrom::of(state);
    if app
        .composer
        .suggest
        .mentions_for
        .as_ref()
        .is_some_and(|known| known.same(&from))
    {
        return;
    }
    app.composer.suggest.mentions = worked_out.unwrap_or_else(|| state.mention_suggestions());
    app.composer.suggest.mentions_for = Some(from);
}

/// Escape with suggestions open closes them until their word is left;
/// whether it did.
pub fn dismiss_suggestions(app: &mut App) -> bool {
    match shown_suggestions(app.ctx()) {
        Some(Shown::Commands(..)) => {
            app.composer.suggest.command_offset = 0.0;
            let which = app.composer.suggest.field;
            crate::commands::close_command(app, which, false)
        }
        Some(Shown::Mentions(_)) => {
            app.composer.suggest.mention_dismissed = app.composer.suggest.mention_at.take();
            app.client.dispatch(Action::MentionQuery(None));
            mentions_sync(app);
            true
        }
        Some(Shown::Times) => {
            app.composer.suggest.time_dismissed =
                app.composer.suggest.time_word.take().map(|(at, _)| at);
            true
        }
        Some(Shown::Emoji) => {
            app.composer.suggest.emoji_dismissed =
                app.composer.suggest.emoji_word.take().map(|(at, _)| at);
            app.composer.suggest.emoji.clear();
            app.composer.suggest.emoji_pictures.clear();
            app.composer.suggest.stickers.clear();
            true
        }
        None => false,
    }
}

/// The lit suggestion goes in place of the word typed, with a space
/// after it.
pub fn choose_suggestion(app: &mut App, which: Writing) -> Task<Message> {
    let text = crate::composer::writing(app.ctx(), which).text();
    let (at, end, inserted) = match shown_suggestions(app.ctx()) {
        Some(Shown::Commands(list)) => {
            if list.rows.is_empty() {
                return Task::none();
            }
            let lit = app.composer.suggest.lit(list.rows.len());
            app.composer.suggest.set_index(0);
            let top = crate::commands::list_to_top(app);
            let field = app.composer.suggest.field;
            crate::commands::act(app, field, Action::PickCommand(lit));
            let goes = Task::batch([app.sync(), top]);
            if list.rows[lit].saved {
                crate::saved_replies::picked(app, field, &list.rows[lit].name);
            }
            return goes;
        }
        Some(Shown::Mentions(found)) => {
            let state = app.client.state();
            let (Some(at), Some((sigil, query))) =
                (app.composer.suggest.mention_at, state.mention_query.clone())
            else {
                return Task::none();
            };
            let chosen = found[app.composer.suggest.lit(found.len())].clone();
            let end = at + 1 + query.len();
            if text.get(at..end) != Some(format!("{sigil}{query}").as_str()) {
                return Task::none();
            }
            // Of two written alike the name means the first listed: the other
            // goes in by Discord's tag, as in an edit.
            let named = format!("{}{}", chosen.sigil(), chosen.name);
            let inserted = if chosen.mention.starts_with('<')
                && mention::wire(&named, &state.mention_candidates()) != chosen.mention
            {
                chosen.mention
            } else {
                named
            };
            app.composer.suggest.mention_at = None;
            app.client.dispatch(Action::MentionQuery(None));
            mentions_sync(app);
            (at, end, format!("{inserted} "))
        }
        Some(Shown::Times) => {
            let Some((at, typed)) = app.composer.suggest.time_word.take() else {
                return Task::none();
            };
            let end = at + 3 + typed.len();
            if text.get(at..end) != Some(format!("<t:{typed}").as_str()) {
                return Task::none();
            }
            let (style, _) = TIME_STYLES[app.composer.suggest.lit(TIME_STYLES.len())];
            (at, end, format!("<t:{}:{style}> ", time_of(&typed)))
        }
        Some(Shown::Emoji) => {
            let Some((at, name)) = app.composer.suggest.emoji_word.take() else {
                return Task::none();
            };
            let suggest = &mut app.composer.suggest;
            let lit = suggest.lit(suggest.emoji.len() + suggest.stickers.len());
            let chosen = suggest.emoji.get(lit).cloned();
            // A sticker past the emoji goes at once, as Discord's
            // autocomplete sends it, and its word leaves the draft.
            let sticker = suggest
                .stickers
                .get(lit.wrapping_sub(suggest.emoji.len()))
                .map(|sticker| sticker.id.clone());
            suggest.emoji.clear();
            suggest.emoji_pictures.clear();
            suggest.stickers.clear();
            let end = at + 1 + name.len();
            if text.get(at..end) != Some(format!(":{name}").as_str()) {
                return Task::none();
            }
            match (chosen, sticker) {
                (Some(chosen), _) => (
                    at,
                    end,
                    format!("{} ", crate::picker::emoji_text(app, &chosen.key)),
                ),
                (None, Some(id)) => {
                    let text = format!("{}{}", &text[..at], &text[end..]);
                    crate::composer::replace_text(app, which, text, at);
                    app.client.dispatch(Action::SendSuggestedSticker(id));
                    return app.sync();
                }
                (None, None) => return Task::none(),
            }
        }
        None => return Task::none(),
    };
    let text = format!("{}{inserted}{}", &text[..at], &text[end..]);
    crate::composer::replace_text(app, which, text, at + inserted.len());
    Task::none()
}

/// The pictures the suggestions show, to ask for.
pub fn suggestion_pictures(app: &App) -> Vec<String> {
    let mut urls: Vec<String> = crate::commands::command_icons(app).collect();
    match shown_suggestions(app.ctx()) {
        Some(Shown::Commands(..)) => urls.extend(crate::commands::command_pictures(app)),
        Some(Shown::Mentions(found)) => {
            urls.extend(
                found
                    .iter()
                    .filter_map(|candidate| candidate.avatar.clone()),
            );
        }
        Some(Shown::Times) => {}
        Some(Shown::Emoji) => {
            let suggest = &app.composer.suggest;
            urls.extend(suggest.emoji_pictures.iter().flatten().cloned());
            urls.extend(
                suggest
                    .stickers
                    .iter()
                    .map(|sticker| sticker.picture.clone()),
            );
        }
        None => {}
    }
    urls
}

/// A list's heading.
fn heading<'a>(theme: &crate::theme::Theme, label: String) -> Element<'a, Message> {
    container(text(label).size(12).font(BOLD).color(theme.muted))
        .padding([0, 6])
        .height(HEADING)
        .align_y(Alignment::Center)
        .into()
}

/// An emoji as a button `side` across, its picture `glyph` across (its
/// text where there's no picture), on `rest` and `lit` under the
/// pointer: the menu's quick reactions, the hover bar's.
pub fn emoji_button<'a>(
    ctx: crate::ctx::Ctx<'a>,
    key: &str,
    glyph: u32,
    side: f32,
    (rest, lit): (Option<iced::Color>, iced::Color),
    press: Message,
) -> Element<'a, Message> {
    button(container(face(ctx, key, glyph, true)).center(side))
        .padding(0)
        .width(side)
        .height(side)
        .style(lit_style(rest, lit, 6.0))
        .on_press(press)
        .into()
}

/// An emoji's picture by its key: Twemoji's, or a custom emoji's once
/// it has come (a quiet square until then).
pub fn emoji_face<'a>(ctx: crate::ctx::Ctx<'a>, key: &str, size: u32) -> Element<'a, Message> {
    face(ctx, key, size, false)
}

/// [`emoji_face`]; with `plays`, an animated custom emoji this account may
/// use here plays.
fn face<'a>(ctx: crate::ctx::Ctx<'a>, key: &str, size: u32, plays: bool) -> Element<'a, Message> {
    let side = size as f32;
    let handle = match key.split_once(':') {
        Some((_, id)) => {
            let emoji = custom(ctx, id);
            let playing = emoji
                .as_ref()
                .filter(|emoji| plays && emoji.usable)
                .and_then(|emoji| ctx.playing_emoji(&emoji.picture, size, &ctx.pictures.players));
            if let Some(playing) = playing {
                return playing.into();
            }
            emoji.and_then(|emoji| ctx.sharp_picture(&emoji.picture, size, false))
        }
        None => emojis::get(key).and_then(|emoji| ctx.emoji_picture(emoji.as_str(), size)),
    };
    match handle {
        Some(handle) => Pic::square(handle, side).into(),
        None => Space::new().width(side).height(side).into(),
    }
}

/// A custom emoji's picture's address, by its id, among those this
/// account has.
pub fn custom_emoji(ctx: crate::ctx::Ctx<'_>, id: &str) -> Option<String> {
    custom(ctx, id).map(|emoji| emoji.picture)
}

/// A custom emoji by its id, among those this account has.
fn custom(ctx: crate::ctx::Ctx<'_>, id: &str) -> Option<backcord_core::chat::CustomEmoji> {
    ctx.app.known_emoji(id)
}

/// Whether suggestions over `which` take its arrow keys.
pub fn suggesting(ctx: crate::ctx::Ctx<'_>, which: Writing) -> bool {
    ctx.composer.suggest.field == which
        && match shown_suggestions(ctx) {
            Some(Shown::Commands(list)) => !list.rows.is_empty(),
            shown => shown.is_some(),
        }
}

/// How many rows of suggestions fit over `which`, under up to two
/// headings, in this window.
fn rows_fit(ctx: crate::ctx::Ctx<'_>, which: Writing) -> usize {
    // What's under and over the field too: its foot, a reply's bar, margins.
    let mut taken = crate::composer::writing(ctx, which).height() + 110.0;
    if which == Writing::Draft && !ctx.state.staged().is_empty() {
        taken += crate::uploads::TRAY;
    }
    let room = ctx.look.window.height - taken - 12.0 - 2.0 * HEADING;
    (room / ROW).max(0.0) as usize
}

/// The rows shown of `count` where `fit` fit, three at least: all, or those
/// round the one `lit`, so the keys never light one out of view.
fn rows_shown(count: usize, lit: usize, fit: usize) -> std::ops::Range<usize> {
    let fit = fit.max(3).min(count);
    let from = lit.saturating_sub(fit / 2).min(count - fit);
    from..from + fit
}

/// The suggestions over `which`, as wide as it, in their frame; none
/// while they're for the other field.
pub fn suggestions_view<'a>(
    ctx: crate::ctx::Ctx<'a>,
    which: Writing,
) -> Option<Element<'a, Message>> {
    if ctx.composer.suggest.field != which {
        return None;
    }
    let theme = ctx.look.theme;
    let mut list = column![].padding(6);
    let fit = rows_fit(ctx, which);
    match shown_suggestions(ctx)? {
        Shown::Commands(commands) => {
            let lit = if crate::commands::waits(ctx, which) {
                usize::MAX
            } else {
                ctx.composer.suggest.lit(commands.rows.len())
            };
            list = crate::commands::command_list_view(ctx, which, &commands, lit);
        }
        Shown::Mentions(found) => {
            let lit = ctx.composer.suggest.lit(found.len());
            let shown = rows_shown(found.len(), lit, fit);
            for (index, candidate) in found.iter().enumerate() {
                if !shown.contains(&index) {
                    continue;
                }
                if index == shown.start || found[index - 1].group != candidate.group {
                    list = list.push(heading(
                        theme,
                        match (candidate.group, candidate.channel) {
                            (false, _) => backcord_iced_kit::i18n::tr("MEMBERS").to_owned(),
                            (true, false) => backcord_iced_kit::i18n::tr("ROLES").to_owned(),
                            (true, true) => backcord_iced_kit::i18n::tr("CHANNELS").to_owned(),
                        },
                    ));
                }
                list = list.push(mention_row(ctx, index, candidate, index == lit));
            }
        }
        Shown::Times => {
            let typed = ctx
                .composer
                .suggest
                .time_word
                .as_ref()
                .map(|(_, typed)| typed.as_str())
                .unwrap_or_default();
            list = list.push(heading(
                theme,
                if typed.is_empty() {
                    backcord_iced_kit::i18n::tr("TIME FORMATS").to_owned()
                } else {
                    backcord_iced_kit::i18n::t(format!("TIME FORMATS FOR <t:{typed}"))
                },
            ));
            let seconds = time_of(typed);
            let lit = ctx.composer.suggest.lit(TIME_STYLES.len());
            let rows = rows_shown(TIME_STYLES.len(), lit, fit);
            for (index, (style, name)) in TIME_STYLES.iter().enumerate() {
                if !rows.contains(&index) {
                    continue;
                }
                let shown =
                    backcord_core::clock::render_timestamps(&format!("<t:{seconds}:{style}>"));
                list = list.push(suggestion_row(
                    ctx,
                    index,
                    row![
                        text(shown)
                            .size(14)
                            .font(SEMIBOLD)
                            .color(theme.text)
                            .wrapping(text::Wrapping::None),
                        Space::new().width(Length::Fill),
                        text(format!(
                            "{} · <t:{seconds}:{style}>",
                            backcord_iced_kit::i18n::tr(name)
                        ))
                        .size(12)
                        .color(theme.muted)
                        .wrapping(text::Wrapping::None),
                    ],
                    index == lit,
                ));
            }
        }
        Shown::Emoji => {
            let query = ctx
                .composer
                .suggest
                .emoji_word
                .as_ref()
                .map(|(_, name)| name.as_str())
                .unwrap_or_default();
            let emoji_count = ctx.composer.suggest.emoji.len();
            let count = emoji_count + ctx.composer.suggest.stickers.len();
            let lit = ctx.composer.suggest.lit(count);
            let shown = rows_shown(count, lit, fit);
            if shown.start < emoji_count {
                list = list.push(heading(
                    theme,
                    backcord_iced_kit::i18n::t(format!("EMOJI MATCHING :{query}")),
                ));
            }
            let pictures = &ctx.composer.suggest.emoji_pictures;
            for (index, found) in ctx.composer.suggest.emoji.iter().enumerate() {
                if !shown.contains(&index) {
                    continue;
                }
                // An animated one plays, as in Discord's suggestions.
                let face = match pictures.get(index).and_then(Option::as_deref) {
                    Some(url) => picture_face(ctx, url, EMOJI),
                    None => face(ctx, &found.key, EMOJI, true),
                };
                let face = container(face).width(24).center_x(24);
                let (server, nth) = ctx
                    .composer
                    .suggest
                    .emoji_from
                    .get(index)
                    .cloned()
                    .unwrap_or_default();
                let name = match nth {
                    Some(nth) => format!("{}~{nth}:", found.name.trim_end_matches(':')),
                    None => found.name.clone(),
                };
                list = list.push(suggestion_row(
                    ctx,
                    index,
                    row![
                        face,
                        text(name)
                            .size(14)
                            .font(SEMIBOLD)
                            .color(theme.text)
                            .wrapping(text::Wrapping::None),
                        Space::new().width(Length::Fill),
                        text(server.unwrap_or_default())
                            .size(12)
                            .color(theme.muted)
                            .wrapping(text::Wrapping::None),
                    ],
                    index == lit,
                ));
            }
            let stickers = &ctx.composer.suggest.stickers;
            if shown.end > emoji_count {
                list = list.push(heading(
                    theme,
                    backcord_iced_kit::i18n::t(format!("STICKERS MATCHING {query}")),
                ));
            }
            for (at, sticker) in stickers.iter().enumerate() {
                let index = emoji_count + at;
                if !shown.contains(&index) {
                    continue;
                }
                let face = match ctx.sharp_picture(&sticker.picture, STICKER, false) {
                    Some(handle) => Pic::square(handle, STICKER as f32).into(),
                    None => {
                        Element::from(Space::new().width(STICKER as f32).height(STICKER as f32))
                    }
                };
                list = list.push(suggestion_row(
                    ctx,
                    index,
                    row![
                        face,
                        text(sticker.name.clone())
                            .size(14)
                            .font(SEMIBOLD)
                            .color(theme.text)
                            .wrapping(text::Wrapping::None),
                    ],
                    index == lit,
                ));
            }
        }
    }
    Some(crate::commands::over_field(list, theme.raised, theme.edge))
}

/// Whether a list of suggestions shows over a field now.
pub fn any_shown(ctx: crate::ctx::Ctx<'_>) -> bool {
    shown_suggestions(ctx).is_some()
}

fn shown_suggestions<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Shown<'a>> {
    let suggest = &ctx.composer.suggest;
    // The `/` list over the composer comes first, and with a command
    // being written, it's the only one.
    if let Some(list) = crate::commands::command_list(ctx, suggest.field) {
        return Some(Shown::Commands(list));
    }
    if crate::commands::command(ctx.state, suggest.field).is_some() {
        return None;
    }
    if suggest.mention_at.is_some() && !suggest.mentions.is_empty() {
        return Some(Shown::Mentions(&suggest.mentions));
    }
    if suggest.time_word.is_some() {
        return Some(Shown::Times);
    }
    (suggest.emoji_word.is_some() && !(suggest.emoji.is_empty() && suggest.stickers.is_empty()))
        .then_some(Shown::Emoji)
}

fn mention_row<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    candidate: &mention::Candidate,
    lit: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let color = candidate.color.map(hex);
    let mark: Element<'a, Message> = if candidate.group {
        let ink = color.unwrap_or(theme.secondary);
        let ground = faded(color.unwrap_or(theme.muted), 0.2);
        let face: Element<'a, Message> = if candidate.voice {
            ctx.look.glyph(Icon::Volume, 14, theme.secondary).into()
        } else {
            text(candidate.sigil().to_string())
                .size(14)
                .font(BOLD)
                .color(ink)
                .into()
        };
        container(face)
            .center(24)
            .style(move |_| crate::style::rounded(ground, 12))
            .into()
    } else {
        ctx.avatar(
            candidate.avatar.as_deref(),
            &candidate.name,
            24.0,
            12.0,
            1.0,
        )
    };
    let detail = match candidate.mention.as_str() {
        "@everyone" => backcord_iced_kit::i18n::tr("Everyone in this channel").to_owned(),
        "@here" => backcord_iced_kit::i18n::tr("Everyone online here").to_owned(),
        _ => candidate.username.clone().unwrap_or_default(),
    };
    suggestion_row(
        ctx,
        index,
        row![
            mark,
            text(candidate.name.clone())
                .size(14)
                .font(SEMIBOLD)
                .color(color.unwrap_or(theme.text))
                .wrapping(text::Wrapping::None),
            text(detail)
                .size(14)
                .color(theme.muted)
                .wrapping(text::Wrapping::None),
        ],
        lit,
    )
}

/// A row of the list: lit by the keys, or lighter under the pointer.
fn suggestion_row<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    face: iced::widget::Row<'a, Message>,
    lit: bool,
) -> Element<'a, Message> {
    let (active, hover) = (ctx.look.theme.active, ctx.look.theme.hover);
    button(
        face.spacing(10)
            .align_y(Alignment::Center)
            .height(Length::Fill),
    )
    .padding(Padding::ZERO.left(8).right(10))
    .width(Length::Fill)
    .height(ROW)
    .clip(true)
    .on_press(Message::Write(Event::Suggestion(index)))
    .style(lit_style(
        lit.then_some(active),
        if lit { active } else { hover },
        6.0,
    ))
    .into()
}

/// A picture by its address, `size` square once it has come (a quiet
/// square until then).
fn picture_face<'a>(ctx: crate::ctx::Ctx<'a>, url: &str, size: u32) -> Element<'a, Message> {
    let side = size as f32;
    if let Some(playing) = ctx.playing_emoji(url, size, &ctx.pictures.players) {
        return playing.into();
    }
    match ctx.sharp_picture(url, size, false) {
        Some(handle) => Pic::square(handle, side).into(),
        None => Space::new().width(side).height(side).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::{EMOJI_SUGGESTIONS, favorites_lead, rows_shown};
    use backcord_core::{
        chat::CustomEmoji,
        emoji::{self, Usable},
    };

    /// The favourites lead in their own order, custom and Unicode ones, as
    /// when every usable emoji was looked through to know them.
    #[test]
    fn favourites_lead_in_their_order() {
        let ids: Vec<String> = (0..30)
            .map(|at| format!("{}", 1_400_000_000_000_000_000_u64 + at))
            .collect();
        let names: Vec<String> = (0..30).map(|at| format!("smile{at}")).collect();
        let usable: Vec<Usable<'_>> = ids
            .iter()
            .zip(&names)
            .map(|(id, name)| Usable {
                name,
                id,
                animated: false,
                server: "Games",
            })
            .collect();
        let whole: Vec<CustomEmoji> = usable
            .iter()
            .map(|emoji| CustomEmoji {
                text: format!(":{}:", emoji.name),
                id: emoji.id.to_owned(),
                animated: emoji.animated,
                usable: true,
                picture: String::new(),
            })
            .collect();
        let by_id = whole
            .iter()
            .map(|emoji| (emoji.id.as_str(), emoji))
            .collect();
        let favorites = [
            "heart".to_owned(),
            ids[21].clone(),
            "1400000000000000999".to_owned(),
            "smiley".to_owned(),
            ids[3].clone(),
            "no_such_emoji".to_owned(),
            ids[21].clone(),
        ];
        for query in ["smi", "smile", "smile2", "hea"] {
            let found = || emoji::suggestions(query, usable.iter().copied(), |_| true, 80);
            let keys: Vec<String> = emoji::discord_keys(&favorites, &by_id)
                .into_iter()
                .map(|(key, _)| key)
                .collect();
            let mut was = found();
            was.sort_by_key(|one| {
                keys.iter()
                    .position(|key| *key == one.found.key)
                    .unwrap_or(usize::MAX)
            });
            was.truncate(EMOJI_SUGGESTIONS);
            assert_eq!(favorites_lead(found(), &favorites), was, "{query}");
        }
        let led = favorites_lead(
            emoji::suggestions("smile", usable.iter().copied(), |_| true, 80),
            &favorites,
        );
        assert_eq!(led[0].found.name, ":smile21:");
    }

    /// In a short window the list shows the rows round the lit one, never
    /// fewer than three, and all where they fit.
    #[test]
    fn a_short_window_shows_the_rows_round_the_lit_one() {
        assert_eq!(rows_shown(10, 4, 15), 0..10);
        assert_eq!(rows_shown(10, 0, 4), 0..4);
        assert_eq!(rows_shown(10, 5, 4), 3..7);
        assert_eq!(rows_shown(10, 9, 4), 6..10);
        assert_eq!(rows_shown(10, 9, 0), 7..10);
        assert_eq!(rows_shown(2, 1, 0), 0..2);
        assert_eq!(rows_shown(0, 0, 5), 0..0);
    }
}
