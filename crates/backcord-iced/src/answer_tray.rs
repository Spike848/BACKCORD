//! Answer Tray, in Plugins: Add to Answer Tray in a message's menu gathers
//! it over its conversation's composer, where each message gathered has a
//! line for its answer. They drag into another order, and Send sends them as
//! one message: each message's short quote, its answer under it, then what
//! the composer holds. It goes the way what's typed goes, so whatever asks
//! before a message is sent asks here too. The trays are kept only while
//! BACKCORD runs.

use std::collections::HashMap;

use backcord_core::chat::{ChatMessage, Delivery, notification_text};
use backcord_iced_kit::{
    i18n::tr,
    widgets::sorted::{Slots, Sorted, moved},
};
use iced::{
    Alignment, Element, Length, Padding, Size, Task,
    widget::{Id, Space, column, container, mouse_area, operation, responsive, row, scrollable},
};

use crate::{
    app::{App, Message},
    commands::room,
    composer::Writing,
    controls::{Kind, action},
    ctx::Ctx,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::compose_extras_page::{ComposeExtras, is_on},
    style::rounded,
    widgets::scroll_view,
};

/// The row's key in a message's menu, as `MenuAct::ComposeExtras` has it.
pub const ROW: &str = "answer";
/// The most messages gathered in a conversation, the letters of each its
/// quote keeps, and those of an answer: a message's most.
const MOST: usize = 20;
const QUOTED: usize = 80;
const ANSWER: usize = 4000;
/// A message's tile, from one to the next, the part it drags by, and how
/// many show before the list scrolls.
const TILE: f32 = 60.0;
const STEP: f32 = 66.0;
const GRIP: f32 = 24.0;
const SHOWN: f32 = 3.0;
/// The window's height the tray leaves to the rest.
const LEFT: f32 = 360.0;

/// A message gathered.
pub struct Gathered {
    item: String,
    author: String,
    /// Its text, short and on one line, without styles or what a spoiler
    /// hides.
    said: String,
    answer: String,
}

/// The messages gathered, by conversation, and the one being dragged.
#[derive(Default)]
pub struct Trays {
    rooms: HashMap<String, Vec<Gathered>>,
    lifted: bool,
}

impl Trays {
    /// The account was left: they're its conversations'.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn holds(&self, room: &str, item: &str) -> bool {
        self.rooms
            .get(room)
            .is_some_and(|tray| tray.iter().any(|gathered| gathered.item == item))
    }
}

/// What happens in a conversation's tray: its room, then the message.
#[derive(Clone, Debug)]
pub enum Event {
    Typed(String, String, String),
    /// Enter in an answer: on to the next, or to the composer.
    Next(String, String),
    Moved(String, usize, usize),
    Lifted(bool),
    Remove(String, String),
    RemoveAll(String),
    Send(Writing),
}

fn message(event: Event) -> Message {
    Message::ComposeExtras(crate::compose_extras::Event::Answers(event))
}

fn list_id(room: &str) -> Id {
    Id::from(format!("answer-tray/{room}"))
}

fn field_id(room: &str, item: &str) -> Id {
    Id::from(format!("answer/{room}/{item}"))
}

// ---------------------------------------------------------------------------
// The words

/// `text` on one line, cut at the end of a word past [`QUOTED`] letters.
fn shortened(text: &str) -> String {
    let mut out = String::new();
    let mut length = 0;
    for word in text.split_whitespace() {
        let letters = word.chars().count();
        if length > 0 && length + 1 + letters > QUOTED {
            out.push('…');
            return out;
        }
        if length > 0 {
            out.push(' ');
            length += 1;
        }
        if letters > QUOTED {
            out.extend(word.chars().take(QUOTED));
            out.push('…');
            return out;
        }
        out.push_str(word);
        length += letters;
    }
    out
}

/// What the quote of `said` shows: its words, or its first file's name.
/// None for one with neither.
fn short(said: &ChatMessage) -> Option<String> {
    let body = said.as_text();
    let body = if said.spoilers {
        backcord_core::spoiler::hide(&body)
    } else {
        body
    };
    let words = shortened(&notification_text(&body));
    if !words.is_empty() {
        return Some(words);
    }
    let file = said.attachments.first()?;
    let name = if file.spoiler {
        backcord_core::spoiler::HIDDEN.to_owned()
    } else {
        shortened(&file.name)
    };
    (!name.is_empty()).then_some(name)
}

/// `words` as a message says them and nothing more: no mention, so a quote
/// tells nobody, no style, and no card for an address.
fn quiet(words: &str) -> String {
    let quieted: Vec<String> = words
        .split(' ')
        .map(|word| {
            if word.starts_with("https://") || word.starts_with("http://") {
                let address = word.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '…']);
                let rest = &word[address.len()..];
                // One cut short leads nowhere.
                if rest.contains('…') {
                    return rest.to_owned();
                }
                return format!("<{address}>{rest}");
            }
            // An emoji's name.
            if word.len() > 2 && word.starts_with(':') && word.ends_with(':') {
                return word.to_owned();
            }
            let mut out = String::with_capacity(word.len());
            for letter in word.chars() {
                match letter {
                    '@' => continue,
                    '\\' | '*' | '_' | '~' | '`' | '|' | '<' | '[' => out.push('\\'),
                    _ => {}
                }
                out.push(letter);
            }
            out
        })
        .collect();
    quieted.join(" ")
}

/// The one message `tray` makes, with what the composer holds, `rest`,
/// after it.
fn whole(tray: &[Gathered], rest: &str) -> String {
    let mut out = String::new();
    for gathered in tray {
        out.push_str("> **");
        out.push_str(&quiet(&gathered.author));
        out.push_str(":** ");
        out.push_str(&quiet(&gathered.said));
        out.push('\n');
        let answer = gathered.answer.trim();
        if !answer.is_empty() {
            out.push_str(answer);
            out.push('\n');
        }
    }
    out.push_str(rest.trim());
    out.truncate(out.trim_end().len());
    out
}

// ---------------------------------------------------------------------------
// Gathering

/// `said` as it's gathered, in its conversation: none for one this account
/// can't answer, one still on its way, and one the chat covers.
fn gathered(app: &App, said: &ChatMessage) -> Option<(String, Gathered)> {
    let state = app.client.state();
    let room = state.room_of(&said.item)?;
    let blocked = said.blocked
        && !app
            .timeline
            .revealed
            .contains(&crate::message::blocked_key(&said.item));
    if said.notice.is_some()
        || said.deleted
        || said.delivery != Delivery::Sent
        || blocked
        || app.stream_hidden()
        || !state.can_write_in(room)
        || crate::message::covered_on_card(app.ctx(), said).is_some()
    {
        return None;
    }
    let gathered = Gathered {
        item: said.item.clone(),
        author: shortened(&said.author),
        said: short(said)?,
        answer: String::new(),
    };
    Some((room.clone(), gathered))
}

/// The row in `said`'s menu.
pub fn message_row(app: &App, said: &ChatMessage) -> Option<MenuRow> {
    if !is_on(&app.layout.prefs, ComposeExtras::AnswerTray) {
        return None;
    }
    let (room, _) = gathered(app, said)?;
    let trays = &app.composer.answers;
    let there = trays.holds(&room, &said.item);
    let full = trays
        .rooms
        .get(&room)
        .is_some_and(|tray| tray.len() >= MOST);
    let label = if there {
        tr("Remove from Answer Tray")
    } else {
        tr("Add to Answer Tray")
    };
    Some(MenuRow {
        disabled: full && !there,
        ..MenuRow::new(MenuAct::ComposeExtras, label, Icon::ListPlus).key(ROW)
    })
}

/// That row chosen: the message `item` goes in its conversation's tray, its
/// answer's field with the keys, or out of it.
pub fn toggle(app: &mut App, item: &str, focus: Task<Message>) -> Task<Message> {
    let found = app.client.state().message(item);
    let Some((room, new)) = found.and_then(|said| gathered(app, said)) else {
        return focus;
    };
    if app.composer.answers.holds(&room, item) {
        remove(app, &room, item);
        return focus;
    }
    let tray = app.composer.answers.rooms.entry(room.clone()).or_default();
    if tray.len() >= MOST {
        return focus;
    }
    tray.push(new);
    let last = tray.len() - 1;
    to_answer(&room, item, last)
}

/// The keys go to the answer at `place`, which scrolls into view.
fn to_answer(room: &str, item: &str, place: usize) -> Task<Message> {
    let top = place.saturating_sub(1) as f32 * STEP;
    Task::batch([
        operation::scroll_to(
            list_id(room),
            scrollable::AbsoluteOffset {
                x: None,
                y: Some(top),
            },
        ),
        operation::focus(field_id(room, item)),
    ])
}

fn remove(app: &mut App, room: &str, item: &str) {
    let rooms = &mut app.composer.answers.rooms;
    if let Some(tray) = rooms.get_mut(room) {
        tray.retain(|gathered| gathered.item != item);
        if tray.is_empty() {
            rooms.remove(room);
        }
    }
}

/// The composer that writes in `room`.
fn composer_of(app: &App, of: &str) -> Writing {
    if room(app.client.state(), Writing::Draft) == Some(of) {
        Writing::Draft
    } else {
        Writing::Aside
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let rooms = &mut app.composer.answers.rooms;
    match event {
        Event::Typed(room, item, typed) => {
            let tray = rooms.get_mut(&room);
            if let Some(gathered) =
                tray.and_then(|tray| tray.iter_mut().find(|gathered| gathered.item == item))
            {
                gathered.answer = typed.chars().take(ANSWER).collect();
            }
            Task::none()
        }
        Event::Next(room, item) => {
            let next = rooms.get(&room).and_then(|tray| {
                let at = tray.iter().position(|gathered| gathered.item == item)? + 1;
                Some((at, tray.get(at)?.item.clone()))
            });
            match next {
                Some((at, item)) => to_answer(&room, &item, at),
                None => operation::focus(crate::thread::field_id(composer_of(app, &room))),
            }
        }
        Event::Moved(room, from, to) => {
            if let Some(tray) = rooms.get_mut(&room) {
                moved(tray, from, to);
            }
            Task::none()
        }
        Event::Lifted(lifted) => {
            app.composer.answers.lifted = lifted;
            Task::none()
        }
        Event::Remove(room, item) => {
            remove(app, &room, &item);
            Task::none()
        }
        Event::RemoveAll(room) => {
            rooms.remove(&room);
            operation::focus(crate::thread::field_id(composer_of(app, &room)))
        }
        Event::Send(which) => send(app, which),
    }
}

// ---------------------------------------------------------------------------
// Sending

/// What the composer `which` would send with `tray`, and whether it may go:
/// something is answered, no command is being written, no slowmode holds
/// this account back, and it's within the limit, as it's one message
/// whatever Split Long Messages says.
struct Ready {
    text: String,
    length: usize,
    limit: Option<usize>,
    goes: bool,
}

fn ready(ctx: Ctx<'_>, which: Writing, room: &str, tray: &[Gathered]) -> Ready {
    let rest = crate::composer::writing(ctx, which).text();
    let answered = !rest.trim().is_empty()
        || tray
            .iter()
            .any(|gathered| !gathered.answer.trim().is_empty());
    let text = whole(tray, &rest);
    let length = text.chars().count();
    let limit = ctx.app.message_limit(room);
    let held = ctx.composer.cooling(room).is_some() && !backcord_core::extras::send_queue();
    let goes = answered
        && !held
        && limit.is_none_or(|limit| length <= limit)
        && ctx.state.can_write_in(room)
        && crate::commands::command(ctx.state, which).is_none();
    Ready {
        text,
        length,
        limit,
        goes,
    }
}

/// The tray becomes the composer's text, which is sent as Enter there sends
/// it: what isn't sent after all, as when Secret Guard's question is
/// answered no, stays in the composer.
fn send(app: &mut App, which: Writing) -> Task<Message> {
    let Some(room) = room(app.client.state(), which).map(str::to_owned) else {
        return Task::none();
    };
    let Some(tray) = app.composer.answers.rooms.get(&room) else {
        return Task::none();
    };
    let ready = ready(app.ctx(), which, &room, tray);
    if !ready.goes {
        return Task::none();
    }
    app.composer.answers.rooms.remove(&room);
    let caret = ready.text.len();
    crate::composer::replace_text(app, which, ready.text, caret);
    crate::composer::update(
        app,
        crate::composer::Event::Field(which, crate::field::Event::Send),
    )
}

// ---------------------------------------------------------------------------
// The view

/// The tray over the composer `which`, while messages are gathered for the
/// conversation it writes in.
pub fn bar<'a>(ctx: Ctx<'a>, which: Writing) -> Option<Element<'a, Message>> {
    if !is_on(&ctx.layout.prefs, ComposeExtras::AnswerTray) {
        return None;
    }
    let room = room(ctx.state, which)?;
    let trays = &ctx.composer.answers;
    let tray = trays.rooms.get(room)?;
    let theme = ctx.look.theme;
    let fits = ((ctx.look.window.height - LEFT) / STEP).floor();
    let rows = (tray.len() as f32).min(fits.clamp(1.0, SHOWN));
    let list = responsive(move |size| {
        let slots = Slots {
            columns: 1,
            step: Size::new(size.width, STEP),
            tile: Size::new(size.width, TILE),
            top: 0.0,
        };
        let mut tiles = Sorted::new(slots, tray.len()).grip(GRIP);
        if tray.len() > 1 {
            tiles = tiles
                .on_move(tray.len(), move |from, to| {
                    message(Event::Moved(room.to_owned(), from, to))
                })
                .on_lift(|place| message(Event::Lifted(place.is_some())));
        }
        for (place, gathered) in tray.iter().enumerate() {
            tiles.push(
                crate::app::key(&gathered.item),
                place,
                tile(ctx, room, gathered, tray.len() > 1),
            );
        }
        backcord_iced_kit::widgets::marquee::edge_scroll(
            scroll_view(tiles).id(list_id(room)).height(Length::Fill),
            trays.lifted,
        )
    });
    let ready = ready(ctx, which, room, tray);
    let (count, ink) = match ready.limit {
        Some(limit) if ready.length > limit => (
            format!("{} · -{}", tr("Message is too long"), ready.length - limit),
            theme.danger_text,
        ),
        Some(limit) => (format!("{}/{limit}", ready.length), theme.muted),
        None => (String::new(), theme.muted),
    };
    let foot = row![
        container(crate::elide::elide(count).size(12).color(ink)).width(Length::Fill),
        action(
            theme,
            tr("Remove All"),
            Kind::Ghost,
            Some(message(Event::RemoveAll(room.to_owned()))),
        )
        .small(),
        action(
            theme,
            tr("Send"),
            Kind::Primary,
            ready.goes.then(|| message(Event::Send(which))),
        )
        .small(),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let ground = theme.sidebar;
    let list = container(list).height(rows * STEP - (STEP - TILE));
    let card = container(column![list, foot].spacing(8))
        .padding([8, 10])
        .width(Length::Fill)
        .style(move |_| rounded(ground, 10));
    Some(crate::widgets::come::appear(
        column![card, Space::new().height(6)],
        crate::widgets::come::How::Rise(6.0),
    ))
}

/// A message gathered: what it drags by, who said what, and its answer.
fn tile<'a>(ctx: Ctx<'a>, room: &str, gathered: &'a Gathered, drags: bool) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let ink = if drags { theme.muted } else { theme.faint };
    let grip = container(ctx.look.glyph(Icon::EllipsisVertical, 16, ink))
        .center_x(GRIP)
        .center_y(TILE);
    let grip: Element<'a, Message> = if drags {
        mouse_area(grip)
            .interaction(iced::mouse::Interaction::Grab)
            .into()
    } else {
        grip.into()
    };
    let said = crate::elide::elide(format!("{}: {}", gathered.author, gathered.said))
        .size(13)
        .color(theme.secondary);
    let (of, item) = (room.to_owned(), gathered.item.clone());
    let field = crate::form::field(
        theme,
        field_id(room, &gathered.item),
        tr("Your answer"),
        &gathered.answer,
    )
    .size(14)
    .padding([6, 10])
    .width(Length::Fill)
    .on_input(move |typed| message(Event::Typed(of.clone(), item.clone(), typed)))
    .on_submit(message(Event::Next(room.to_owned(), gathered.item.clone())));
    let away = ctx
        .look
        .icon_button(
            Icon::X,
            tr("Remove"),
            message(Event::Remove(room.to_owned(), gathered.item.clone())),
        )
        .size(28.0, 16);
    let ground = theme.sidebar;
    container(
        row![
            grip,
            column![container(said).width(Length::Fill), field]
                .spacing(4)
                .width(Length::Fill),
            away,
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .padding(Padding::ZERO.right(2))
    .width(Length::Fill)
    .height(TILE)
    .style(move |_| rounded(ground, 8))
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(author: &str, said: &str, answer: &str) -> Gathered {
        Gathered {
            item: said.to_owned(),
            author: author.to_owned(),
            said: said.to_owned(),
            answer: answer.to_owned(),
        }
    }

    #[test]
    fn the_quotes_and_answers_make_one_message() {
        let tray = [
            one("Riley", "Tonight?", " Yes, at eight "),
            one("Sam", "And the cards?", ""),
        ];
        assert_eq!(
            whole(&tray, "See you there\n"),
            "> **Riley:** Tonight?\nYes, at eight\n> **Sam:** And the cards?\nSee you there"
        );
        assert_eq!(
            whole(&tray[..1], ""),
            "> **Riley:** Tonight?\nYes, at eight"
        );
    }

    #[test]
    fn a_quote_mentions_nobody_and_styles_nothing() {
        assert_eq!(quiet("@everyone ask @Sam"), "everyone ask Sam");
        assert_eq!(quiet("<@20> a*b* ||c||"), "\\<20> a\\*b\\* \\|\\|c\\|\\|");
        assert_eq!(
            quiet("see https://a.example/b_c, :my_cat:"),
            "see <https://a.example/b_c>, :my_cat:"
        );
    }

    #[test]
    fn a_long_message_is_quoted_short_and_its_spoilers_hidden() {
        let long = shortened(&"word ".repeat(40));
        assert!(long.ends_with("word…") && long.chars().count() <= QUOTED + 1);
        assert_eq!(shortened(&"x".repeat(200)).chars().count(), QUOTED + 1);
        let said = ChatMessage {
            body: "it was **really**\n||the cook||".into(),
            spoilers: true,
            ..Default::default()
        };
        assert_eq!(short(&said).as_deref(), Some("it was really (spoiler)"));
        assert_eq!(short(&ChatMessage::default()), None);
    }
}
