//! What changed in a message, word by word: Show Changes in the menu of one
//! Message Logger kept the earlier versions of; Compare, for two messages
//! picked together, and Message Compare's Pick to Compare, for two of any
//! conversations; and Changed Words, which marks them in the chat and in the
//! Message Log. What came is underlined on the accent, what went struck
//! through. All of it is worked out here (`word_diff.rs`), from messages
//! already loaded, once asked for: nothing is asked of Discord, and what's
//! picked goes as BACKCORD closes.

use std::{
    cell::RefCell,
    cmp::Ordering,
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

use backcord_core::{
    application::Action,
    chat::ChatMessage,
    mention::{self, Mentioned},
};
use backcord_iced_kit::i18n::{tf, tr};
use iced::{
    Color, Element, Length, Task,
    widget::{column, container, rich_text, row, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    form,
    layout::Prefs,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::inspect_tools_page::InspectTools,
    theme::Theme,
    word_diff::{Change, changes},
};

/// The dialogs' widths: one text under another, and two side by side.
const NARROW: f32 = 560.0;
const WIDE: f32 = 820.0;
/// How many texts' changes are kept worked out for the rows on screen.
const KEPT: usize = 512;

/// A row of a message's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Show Changes.
    Changes,
    /// Pick to Compare, and Compare with Picked Message.
    Pick,
    With,
}

/// A button of the dialogs.
#[derive(Clone, Debug)]
pub enum Event {
    /// Copy, by its place among the edits shown.
    Copy(usize),
    Swap,
    Close,
}

/// Two texts' words, and what became of each.
pub type Pieces = Rc<[(Change, String)]>;

/// A message as it was when it was picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    pub item: String,
    pub who: String,
    /// When it was sent, in seconds since the Unix epoch.
    pub at: u64,
    pub text: String,
    /// It has files, embeds or a poll, which aren't compared.
    pub more: bool,
}

/// One edit: what the message said before it, and what it changed.
#[derive(Debug)]
pub struct Step {
    pub before: String,
    pub pieces: Pieces,
}

/// The dialog open.
#[derive(Debug)]
pub enum Shown {
    /// Show Changes: whose message, when it was last edited, in seconds,
    /// zero when nobody says, and its edits, the newest first.
    Changes {
        who: String,
        edited: u64,
        steps: Vec<Step>,
    },
    Compared {
        first: Taken,
        second: Taken,
        pieces: Pieces,
    },
}

/// What's picked and shown.
#[derive(Debug, Default)]
pub struct State {
    pub picked: Option<Taken>,
    pub shown: Option<Shown>,
}

fn message(event: Event) -> Message {
    Message::InspectTools(crate::inspect_tools::Event::Words(event))
}

/// What changed from `before` to `after`.
pub fn pieces(before: &str, after: &str) -> Pieces {
    changes(before, after)
        .into_iter()
        .map(|(change, words)| (change, words.to_owned()))
        .collect()
}

/// Changes worked out, by their texts, each with when it was last used.
#[derive(Default)]
struct Made {
    known: HashMap<u64, (u64, Pieces)>,
    uses: u64,
}

impl Made {
    fn get(&mut self, key: u64, make: impl FnOnce() -> Pieces) -> Pieces {
        self.uses += 1;
        let now = self.uses;
        if let Some((used, known)) = self.known.get_mut(&key) {
            *used = now;
            return known.clone();
        }
        // The half used longest ago goes: never what the rows on screen,
        // far fewer, were just built with.
        if self.known.len() >= KEPT {
            let mut uses: Vec<u64> = self.known.values().map(|(used, _)| *used).collect();
            uses.sort_unstable();
            let middle = uses[uses.len() / 2];
            self.known.retain(|_, (used, _)| *used >= middle);
        }
        let new = make();
        self.known.insert(key, (now, new.clone()));
        new
    }
}

/// [`pieces`] for a row, which is built again and again: worked out once.
fn kept_pieces(before: &str, after: &str) -> Pieces {
    thread_local! {
        static MADE: RefCell<Made> = RefCell::default();
    }
    let mut hasher = DefaultHasher::new();
    (before, after).hash(&mut hasher);
    let key = hasher.finish();
    MADE.with_borrow_mut(|made| made.get(key, || pieces(before, after)))
}

/// Whether Changed Words marks them in the chat and the Message Log.
pub fn marks(prefs: &Prefs) -> bool {
    crate::inspect_tools::on(prefs, InspectTools::ChangedWords)
}

/// Which of the two texts a line shows: one, or both in one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Before,
    After,
    Both,
}

/// How a line is written.
#[derive(Clone, Copy)]
pub struct Hand {
    pub size: f32,
    /// None for the window's own.
    pub font: Option<iced::Font>,
    pub ink: Color,
}

/// The words of `side`, those that changed marked.
pub fn line<'a>(
    theme: &Theme,
    pieces: &[(Change, String)],
    side: Side,
    hand: Hand,
) -> Element<'a, Message> {
    let ground = Color {
        a: 0.25,
        ..theme.accent
    };
    let spans: Vec<iced::advanced::text::Span<'a, (), iced::Font>> = pieces
        .iter()
        .filter(|(change, _)| match change {
            Change::Same => true,
            Change::Gone => side != Side::After,
            Change::Come => side != Side::Before,
        })
        .map(|(change, words)| {
            let mut span = iced::widget::span(words.clone());
            if let Some(font) = hand.font {
                span = span.font(font);
            }
            match change {
                Change::Same => span.color(hand.ink),
                Change::Gone => span.color(theme.muted).strikethrough(true),
                Change::Come => span.color(theme.text).background(ground).underline(true),
            }
        })
        .collect();
    rich_text(spans)
        .size(hand.size)
        .wrapping(text::Wrapping::WordOrGlyph)
        .into()
}

/// A version Message Logger kept, in the chat, with what the edit after it
/// changed: Changed Words is on.
pub fn version<'a>(theme: &Theme, before: &str, after: &str, hand: Hand) -> Element<'a, Message> {
    line(theme, &kept_pieces(before, after), Side::Both, hand)
}

/// An edited message's texts in the Message Log.
pub fn logged<'a>(theme: &Theme, before: &str, after: &str) -> Element<'a, Message> {
    let pieces = kept_pieces(before, after);
    let hand = Hand {
        size: 14.0,
        font: None,
        ink: theme.text,
    };
    let label = |label: &'static str| text(tr(label)).size(12).color(theme.muted);
    column![
        label("Before"),
        line(theme, &pieces, Side::Before, hand),
        label("After"),
        line(theme, &pieces, Side::After, hand),
    ]
    .spacing(4)
    .into()
}

/// `raw`, a message's text with `mentions` at their places in it, as a place
/// without Markdown shows it: its spoilers stay covered while the chat
/// covers them.
fn written(app: &App, raw: &str, mentions: &[Mentioned]) -> String {
    if app.ctx().spoilers_shown() {
        mention::plain(raw, mentions).into_owned()
    } else {
        let (covered, mentions) = backcord_core::spoiler::hide_with(raw, mentions);
        mention::plain(&covered, &mentions).into_owned()
    }
}

/// Whether `said` has a text to compare, in view.
fn has_text(app: &App, said: &ChatMessage) -> bool {
    said.notice.is_none()
        && !said.body.trim().is_empty()
        && !crate::timeline::selection::unseen(app, said)
}

/// The rows a message's menu gets.
pub fn message_rows(app: &App, said: &ChatMessage) -> Vec<MenuRow> {
    let mut rows = Vec::new();
    if !said.history.is_empty() && !crate::timeline::selection::unseen(app, said) {
        rows.push(MenuRow::new(
            MenuAct::MessageWords(Act::Changes),
            tr("Show Changes"),
            Icon::History,
        ));
    }
    if crate::inspect_tools::on(&app.layout.prefs, InspectTools::MessageCompare)
        && has_text(app, said)
    {
        let picked = app.inspect_tools.words.picked.as_ref();
        if picked.is_some_and(|picked| picked.item != said.item) {
            rows.push(MenuRow::new(
                MenuAct::MessageWords(Act::With),
                tr("Compare with Picked Message"),
                Icon::TextSelect,
            ));
        }
        rows.push(MenuRow::new(
            MenuAct::MessageWords(Act::Pick),
            tr("Pick to Compare"),
            Icon::TextSelect,
        ));
    }
    rows
}

fn taken(app: &App, said: &ChatMessage) -> Taken {
    Taken {
        item: said.item.clone(),
        who: said.author.clone(),
        at: said.timestamp,
        text: written(app, &said.body, &said.mentions),
        more: !said.attachments.is_empty() || !said.embeds.is_empty() || said.poll.is_some(),
    }
}

/// Whether `one` was sent before `other`: of the same second, the lower id.
fn older(one: &Taken, other: &Taken) -> bool {
    let id = |taken: &Taken| taken.item.rsplit(':').next()?.parse::<u64>().ok();
    match one.at.cmp(&other.at) {
        Ordering::Equal => id(one)
            .zip(id(other))
            .is_some_and(|(one, other)| one < other),
        order => order.is_lt(),
    }
}

/// The dialog on two messages, the older first.
fn compared(one: Taken, other: Taken) -> Shown {
    let (first, second) = if older(&other, &one) {
        (other, one)
    } else {
        (one, other)
    };
    Shown::Compared {
        pieces: pieces(&first.text, &second.text),
        first,
        second,
    }
}

/// Whether Compare is among what the menu of `picked` messages does: for
/// two, each with a text in view.
pub fn comparable(app: &App, picked: &[std::sync::Arc<ChatMessage>]) -> bool {
    matches!(picked, [one, other] if has_text(app, one) && has_text(app, other))
}

/// Compare, in the menu of two messages picked together.
pub fn compare(app: &mut App, picked: &[std::sync::Arc<ChatMessage>]) {
    if comparable(app, picked)
        && let [one, other] = picked
    {
        let shown = compared(taken(app, one), taken(app, other));
        app.inspect_tools.words.shown = Some(shown);
    }
}

/// A row of the menu of the message `item` chosen.
pub fn act(app: &mut App, act: Act, item: &str) -> Task<Message> {
    let Some(said) = app.client.state().message(item).cloned() else {
        return Task::none();
    };
    // What covers it may have come since the menu opened.
    if crate::timeline::selection::unseen(app, &said) {
        return Task::none();
    }
    match act {
        Act::Changes => {
            let versions: Vec<String> = said
                .history
                .iter()
                .map(|raw| written(app, raw, &mention::found_in(raw, &said.mentions)))
                .chain([written(app, &said.body, &said.mentions)])
                .collect();
            let steps: Vec<Step> = versions
                .windows(2)
                .rev()
                .map(|pair| Step {
                    before: pair[0].clone(),
                    pieces: pieces(&pair[0], &pair[1]),
                })
                .collect();
            if !steps.is_empty() {
                app.inspect_tools.words.shown = Some(Shown::Changes {
                    who: said.author,
                    edited: said.edited_at,
                    steps,
                });
            }
        }
        Act::Pick => {
            let picked = taken(app, &said);
            app.client.dispatch(Action::Notice(tf(
                "{}'s message picked: choose Compare with Picked Message on another.",
                std::slice::from_ref(&picked.who),
            )));
            app.inspect_tools.words.picked = Some(picked);
            return app.sync();
        }
        Act::With => {
            if let Some(first) = app.inspect_tools.words.picked.clone() {
                let shown = compared(first, taken(app, &said));
                app.inspect_tools.words.shown = Some(shown);
            }
        }
    }
    Task::none()
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let words = &mut app.inspect_tools.words;
    match event {
        Event::Copy(at) => {
            let copied = match &words.shown {
                Some(Shown::Changes { steps, .. }) => steps.get(at).map(|step| step.before.clone()),
                Some(Shown::Compared { first, second, .. }) => Some(format!(
                    "{}: {}\n{}: {}",
                    first.who, first.text, second.who, second.text
                )),
                None => None,
            };
            return copied.map_or_else(Task::none, iced::clipboard::write);
        }
        Event::Swap => {
            if let Some(Shown::Compared {
                first,
                second,
                pieces: made,
            }) = &mut words.shown
            {
                std::mem::swap(first, second);
                *made = pieces(&first.text, &second.text);
            }
        }
        Event::Close => words.shown = None,
    }
    Task::none()
}

/// Message Compare turned off lets the message picked go.
pub fn sync(app: &mut App) {
    if app.inspect_tools.words.picked.is_some()
        && !crate::inspect_tools::on(&app.layout.prefs, InspectTools::MessageCompare)
    {
        app.inspect_tools.words.picked = None;
    }
}

/// Whether nothing in `pieces` changed.
fn unchanged(pieces: &[(Change, String)]) -> bool {
    pieces.iter().all(|(change, _)| *change == Change::Same)
}

/// A time in seconds since the Unix epoch, as the Message Log writes them.
fn when(ctx: Ctx<'_>, seconds: u64) -> String {
    crate::message_log::when(
        seconds.saturating_mul(1000),
        ctx.layout.prefs.twelve_hour_clock,
    )
}

/// The dialog, over everything.
pub fn view<'a>(state: &'a State, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = state.shown.as_ref()?;
    let theme = ctx.look.theme;
    let hand = Hand {
        size: 14.0,
        font: None,
        ink: theme.text,
    };
    let sunken = theme.sunken;
    let boxed = |words: Element<'a, Message>| {
        container(words)
            .padding(10)
            .width(Length::Fill)
            .style(move |_| crate::style::rounded(sunken, 6))
    };
    let title = match shown {
        Shown::Changes { .. } => tr("Changes"),
        Shown::Compared { .. } => tr("Message Compare"),
    };
    let mut body: Vec<Element<'a, Message>> =
        vec![ctx.look.dialog_head(title, message(Event::Close))];
    let mut width = NARROW;
    match shown {
        // Stream Proof came on with the dialog open.
        _ if ctx.stream_hidden => {
            body.push(form::note(theme, tr("Hidden by Stream Proof.")));
        }
        Shown::Changes { who, edited, steps } => {
            body.push(text(who.as_str()).size(14).color(theme.secondary).into());
            for (at, step) in steps.iter().enumerate() {
                let number = steps.len() - at;
                let mut label = tf(
                    "Edit {0} of {1}",
                    &[number.to_string(), steps.len().to_string()],
                );
                // Discord says when the last one was alone.
                if at == 0 && *edited != 0 {
                    label = format!("{label} · {}", when(ctx, *edited));
                }
                let copy = action(
                    theme,
                    tr("Copy the Text Before"),
                    Kind::Ghost,
                    Some(message(Event::Copy(at))),
                )
                .small();
                body.push(
                    row![
                        text(label).size(12).color(theme.muted).width(Length::Fill),
                        copy,
                    ]
                    .spacing(8)
                    .align_y(iced::Alignment::Center)
                    .into(),
                );
                body.push(boxed(line(theme, &step.pieces, Side::Both, hand)).into());
                if unchanged(&step.pieces) {
                    body.push(form::note(theme, tr("The words shown are the same.")));
                }
            }
            body.push(form::note(
                theme,
                tr("Struck through: taken out. Underlined: put in. Only the edits Message Logger saw show here."),
            ));
        }
        Shown::Compared {
            first,
            second,
            pieces,
        } => {
            let pane = |one: &'a Taken, side: Side| {
                column![
                    text(format!("{} · {}", one.who, when(ctx, one.at)))
                        .size(12)
                        .color(theme.muted)
                        .wrapping(text::Wrapping::WordOrGlyph),
                    boxed(line(theme, pieces, side, hand)),
                ]
                .spacing(4)
                .width(Length::Fill)
            };
            let (left, right) = (pane(first, Side::Before), pane(second, Side::After));
            if ctx.look.window.width >= WIDE {
                width = WIDE - 40.0;
                body.push(form::halves(left, right));
            } else {
                body.push(left.into());
                body.push(right.into());
            }
            if unchanged(pieces) {
                body.push(form::note(theme, tr("The words shown are the same.")));
            }
            if first.more || second.more {
                body.push(form::note(
                    theme,
                    tr("Only the text is compared, not files, embeds and polls."),
                ));
            }
            body.push(form::buttons([
                action(theme, tr("Swap"), Kind::Plain, Some(message(Event::Swap))).into(),
                action(
                    theme,
                    tr("Copy"),
                    Kind::Plain,
                    Some(message(Event::Copy(0))),
                )
                .into(),
                action(
                    theme,
                    tr("Close"),
                    Kind::Primary,
                    Some(message(Event::Close)),
                )
                .into(),
            ]));
        }
    }
    Some(ctx.look.framed(body, width, message(Event::Close)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What's on screen stays worked out as others come.
    #[test]
    fn what_was_just_used_is_kept() {
        let mut made = Made::default();
        let new = || pieces("one", "two");
        let shown = made.get(0, new);
        for key in 1..2000 {
            made.get(key, new);
            let again = made.get(0, || panic!("worked out again"));
            assert!(Rc::ptr_eq(&shown, &again));
            assert!(made.known.len() <= KEPT);
        }
    }
}
