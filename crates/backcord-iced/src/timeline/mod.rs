//! The conversation and its timeline: messages as virtualized rows grouped
//! as Discord groups them, a new day's date and the "New" divider above the
//! first unread message, the history's edge (earlier messages loading, or
//! the conversation's start and Discord's welcome), a mention's marigold
//! tint, and the bars that jump to the first unread message and back to
//! the present. One message's content is `message/`'s. Here: where a row is
//! and what it holds; `rows.rs` the rows' looks and estimated heights,
//! `view.rs` the timeline drawn, `scroll.rs` where it's scrolled to,
//! `clocks.rs` the times it shows.
//!
//! Rows are placed at heights worked out ahead ([`row_height`]) until
//! they're built: then `widgets::Rows` measures them and the app keeps the
//! real heights. The scrollable is anchored to the bottom: it keeps the
//! distance from the end, so it follows new messages at the end and rows
//! stay put as history loads or rows grow above; rows that grow or come
//! below while someone reads earlier ones are made up for here.

use std::{sync::Arc, time::Duration};

use backcord_core::{application::Action, chat::ChatMessage};
use iced::{Point, Task, widget::scrollable::Viewport};

use crate::{
    app::{App, Message},
    theme::rgb,
};

pub(crate) use rows::top_space;

pub mod clocks;
mod flash;
pub mod fresh;
pub mod keys;
pub mod picks;
mod rows;
pub mod scroll;
pub mod selection;
pub mod view;
pub mod vim;

pub use clocks::{Clock, Clocks};
pub use rows::{
    Edge, EmbedText, Intro, Laid, Marks, RowLook, body_of, changed_height, row_height, row_looks,
    same_text,
};

/// The timeline's scrollable, for the app's scroll tasks.
pub const TIMELINE: &str = "timeline";
/// How long the pictures rows want wait to be asked for together.
pub const ASK_EVERY: Duration = Duration::from_millis(50);
/// How long a message jumped to stays tinted.
pub(crate) const JUMP_LIT: Duration = Duration::from_secs(2);
/// How long a code block's Copy says it copied.
const COPIED: Duration = Duration::from_millis(1500);
/// How long the date over the timeline stays after it last scrolled.
const DATE_PILL: Duration = Duration::from_millis(1500);

/// The timeline's Discord look: 15 px text on lines 1.3 times that, the
/// author's line 20 px and 2 more under it, 40 px avatars in a 72 px
/// gutter (16 px either side), 48 px kept right of the text for the row's
/// actions.
pub const AVATAR: f32 = 40.0;
pub const LINE_HEIGHT: f32 = 19.5;
pub const AUTHOR_LINE: f32 = 20.0;
pub const AUTHOR_GAP: f32 = 2.0;
pub const GUTTER: f32 = 72.0;
pub const END_PAD: f32 = 48.0;
/// The space above a group's first message, a date or "New" divider's
/// row, and other messages.
pub const GROUP_GAP: f32 = 18.0;
const DIVIDED_GAP: f32 = 12.0;
const ROW_GAP: f32 = 1.0;
/// The divider's line and what's on it, and the space under the last row.
const DIVIDER: f32 = 26.0;
const TAIL: f32 = 20.0;
/// A message's content is padded 2 px above and below.
pub const CONTENT_PAD: f32 = 2.0;
/// The history's edge: its button's line, Discord's welcome blocks.
pub const EDGE: f32 = 42.0;
const INTRO_SERVER: f32 = 167.0;
const INTRO_CHANNEL: f32 = 203.0;
/// A one-to-one DM's: the other person's avatar, name and handle, and what
/// to do about a stranger.
const INTRO_DIRECT: f32 = 276.0;
/// The banner over the messages while some are unread (it jumps to the
/// first, and marks them read), and the pill over a window's end that goes
/// back to the present.
pub(crate) const UNREAD_BAR: f32 = 34.0;
const PRESENT_BAR: f32 = 50.0;
/// The conversation's width from which that pill has room for its words
/// beside both its buttons, back to the present and to a reply.
const BOTH_WAYS: f32 = 580.0;
/// The same width with one button.
const ONE_WAY: f32 = 440.0;
/// The least distance from the newest message, in pixels, from which that
/// pill shows over messages all loaded.
const FAR_UP: f32 = 2000.0;
/// A message that calls on this account or replies to it: the theme's
/// `mention_highlight` (Discord's gold, #ea9800 at 8.6%, as measured on
/// its dark theme), a little stronger under the pointer (11%), with a 2 px
/// edge of its colour, solid. The message a reply being written answers
/// is the same in `reply_highlight` (blurple at 17%, 21% under the
/// pointer).
const MENTION_EDGE: f32 = 2.0;
const MENTIONED_HOVER: f32 = 0x1c as f32 / 0x16 as f32;
const REPLY_TARGET_HOVER: f32 = 0x35 as f32 / 0x2b as f32;
/// The marigold edge down the message the keys are stepping on.
const KEYED_EDGE: f32 = 3.0;
/// A file's card's height, for estimates.
const FILE_CARD: f32 = 58.0;
/// A message's thread's chip, for estimates.
const THREAD_CHIP: f32 = 44.0;
/// The body font's average advance at 15 px, for wrapping estimates.
pub const CHAR: f32 = 7.1;

/// The rows of the thread beside the channel are numbered from here, so a
/// row's number says which timeline holds it: the channel's below, the
/// thread's from here up.
pub const ASIDE: usize = 1 << 24;

/// Where a timeline is in the window: its left edge, its width, and where
/// its rows' first would start in the window's height.
#[derive(Clone, Copy, Debug)]
pub struct LanePlace {
    pub left: f32,
    pub width: f32,
    pub top: f32,
}

/// The channel's timeline: its rows and what each shows, where it's
/// scrolled, and the selection across its messages and the thread's.
pub struct Timeline {
    pub messages: crate::app::Messages,
    /// What just came into them.
    pub fresh: fresh::Fresh,
    /// Each row's height and, one longer, where each row starts; what each
    /// row shows beyond its message; the history's edge above the first.
    pub heights: Vec<f32>,
    pub tops: Vec<f32>,
    pub looks: Vec<RowLook>,
    pub edge: Edge,
    /// Heights the timeline's last layout found, not yet taken in.
    pub found: crate::widgets::Found,
    /// The message a block of which was just folded, here or in the thread
    /// beside, and when ([`Timeline::holds_foot`]).
    pub folded: Option<(Arc<str>, std::time::Instant)>,
    /// Spoilers clicked, as `item/index`, while BACKCORD runs.
    pub revealed: std::collections::HashSet<String>,
    /// The core's last jump and jump to the first unread message that the
    /// timeline went to, and the message tinted for it.
    pub jumped: Option<(String, u64)>,
    pub unread_jumped: u64,
    pub jump_lit: Option<String>,
    /// The code last copied from a block, whose Copy says so a moment, and
    /// how many were, to tell its timer from an earlier one's.
    pub copied_code: Option<String>,
    pub copies: u64,
    /// The replies whose quotes were clicked, by item, each with the
    /// message it quotes, the last clicked last: Back to reply goes back
    /// through them. And whether the last quoted message has shown for
    /// its tint's while, after which scrolling back lets its reply go.
    pub came_from: Vec<(Arc<str>, String)>,
    pub back_ready: bool,
    /// When the view last scrolled away from the end, while the date
    /// over it shows, and whether a timer to take it away is on its way.
    pub scrolled_at: Option<std::time::Instant>,
    pub pill_due: bool,
    /// The link a right press was on, and where the press was: the menu
    /// that press opens offers it.
    pub pressed_link: Option<(String, Point)>,
    /// The "New" divider's message and the last read, as the looks were
    /// worked out for.
    pub marks_for: (Option<String>, Option<String>),
    /// The history's edge changed since the rows' heights were worked out.
    pub edge_changed: bool,
    /// The edge's height as those heights hold it over the first message
    /// (`scroll.rs` finds the message under it by this).
    pub edge_laid: f32,
    /// The viewport: its distance from the end, which the scrollable
    /// (anchored to the bottom) keeps as rows come, its height and width,
    /// and whether it's at the end.
    pub from_end: f32,
    pub height: f32,
    pub width: f32,
    pub at_end: bool,
    /// Where the list is in the window, as it last said and as a press
    /// on it notes: under the header, and under what else is over it (a
    /// banner, a forum post's bar, a DM's call). Empty until either.
    pub place: std::cell::Cell<iced::Rectangle>,
    /// The list's height as it was last laid out, held down
    /// (`ScrollView::held_down`): known even while its rows fit in it and
    /// it reports nothing.
    pub floor: crate::widgets::Floor,
    /// The window's last press as the keys came onto the messages: a later
    /// one off the list takes them away.
    pub keyed_press: iced::Point,
    /// Backspace or Delete is held, so Message Click Actions' click deletes
    /// one's own message (`composing.rs`).
    pub delete_held: bool,
    /// Sent from a window of older messages, or Jump to present: the view
    /// goes to the newest once they've replaced the window.
    pub latest_due: bool,
    /// The rows are of a window of older messages, as the last sync had it:
    /// its last page and word that it reached the present may come together.
    pub windowed: bool,
    /// What comes is new, as the last sync had it (`follows_newest`): the
    /// newest page and word that it came may come together.
    pub follows: bool,
    /// Where the timeline was read as the window closed to the tray: the
    /// row at the view's top and how far into it. The next window's list
    /// goes back there as it first says where it is.
    pub left_at: Option<(String, f32)>,
    /// Where the conversations left were read, and the one opened being
    /// gone back to.
    pub places: scroll::Places,
    /// The selection, where it started and where it goes to, and whether
    /// the button is still down.
    pub selection: Option<(
        crate::timeline::selection::Sel,
        crate::timeline::selection::Sel,
    )>,
    pub selecting: bool,
    /// The messages picked with Ctrl and a click, by item, which one menu
    /// acts on together (`picks.rs`).
    pub picked: Vec<Arc<str>>,
    /// While a box is dragged over the rows, the messages picked before it
    /// (those picked with Ctrl held as it started, else none).
    pub boxing: Option<Vec<Arc<str>>>,
    /// While a box is dragged over the rows, the message it started on,
    /// by item, and how far into it: earlier history coming above moves
    /// the start with its row.
    pub box_from: Option<(Arc<str>, f32)>,
    /// The height that was over that message in its row as the box started
    /// (`scroll::over_message`).
    pub box_over: f32,
    /// The times the rows show, and their timers.
    pub clocks: Clocks,
    /// The Discord messages the rows link to, laid out for their cards.
    pub linked: crate::message::linked::Linked,
    /// The messages translated, here and in the thread beside.
    pub translations: crate::translate::Translations,
}

impl Timeline {
    /// The rows in view, and `margin` beyond.
    pub fn in_view(&self, margin: f32) -> (usize, usize) {
        let top = self.view_top();
        let bottom = top + self.height;
        let count = self.heights.len();
        // The first row ending below the top, the last starting above the bottom.
        let first = self.tops[1..].partition_point(|end| *end <= top - margin);
        let last = self.tops[..count].partition_point(|start| *start < bottom + margin);
        (first.min(count), last.max(first).min(count))
    }

    /// Where the "New" divider is, when its message is loaded.
    pub fn unread_index(&self, state: &backcord_core::application::AppState) -> Option<usize> {
        let item = state.first_unread.as_deref()?;
        self.messages
            .iter()
            .position(|message| message.item == item)
    }

    /// The reply whose quote was followed here, by item: once the message
    /// it quotes shows, and while the reply itself is out of view.
    pub fn origin(&self) -> Option<&Arc<str>> {
        let (from, to) = self.came_from.last()?;
        let arrived = self.back_ready || self.jump_lit.as_ref() == Some(to);
        (arrived && !self.shows(from)).then_some(from)
    }

    /// Whether the newest messages are far below the view, so a way back to
    /// them shows though they're loaded: three views, and no less than a
    /// long message or two.
    pub fn far_up(&self) -> bool {
        !self.at_end && self.from_end > (self.height * 3.0).max(FAR_UP)
    }

    /// Whether any of the message `item` is in view.
    fn shows(&self, item: &str) -> bool {
        let (first, last) = self.in_view(0.0);
        self.messages
            .iter()
            .take(last)
            .skip(first)
            .any(|message| message.item == item)
    }

    /// The list scrolled: a reply back in view needs no way back to it,
    /// nor does any once the newest messages are reached.
    fn let_origins_go(&mut self, detached: bool) {
        if !self.back_ready {
            return;
        }
        if self.at_end && !detached {
            self.forget_origins();
        } else if self
            .came_from
            .last()
            .is_some_and(|(from, _)| self.shows(from))
        {
            self.came_from.pop();
            self.back_ready = false;
        }
    }

    /// No way back to a reply shows any more.
    pub fn forget_origins(&mut self) {
        self.came_from.clear();
        self.back_ready = false;
    }

    /// The timeline's whole height.
    pub fn total_height(&self) -> f32 {
        self.tops.last().copied().unwrap_or(0.0)
    }

    /// Where the view's top is among the rows.
    pub fn view_top(&self) -> f32 {
        (self.total_height() - self.height - self.from_end).max(0.0)
    }

    /// The row at the view's top, by index, and its top: there must be
    /// messages.
    pub fn top_row(&self) -> (usize, f32) {
        let top = self.view_top();
        let index = self.tops[1..]
            .partition_point(|end| *end <= top)
            .min(self.messages.len() - 1);
        (index, top)
    }

    /// The row that stays put as rows measure taller or shorter than they
    /// were estimated, by index, and the view's top: the message just
    /// jumped to while any of it is in view, so what's built over it
    /// doesn't push it away; else the row at the view's top. There must be
    /// messages.
    pub fn anchor_row(&self) -> (usize, f32) {
        let (index, top) = self.top_row();
        let lit = self.jump_lit.as_deref().and_then(|item| {
            let (first, last) = self.in_view(0.0);
            (first..last).find(|&index| {
                self.messages
                    .get(index)
                    .is_some_and(|message| message.item == item)
            })
        });
        (lit.unwrap_or(index), top)
    }

    /// Whether message `item` keeps its foot where it is as its height
    /// changes: while one of its blocks folds, the button pressed stays
    /// under the pointer and the block's start comes down to it.
    pub fn holds_foot(&self, item: &str) -> bool {
        self.folded
            .as_ref()
            .is_some_and(|(folded, since)| **folded == *item && since.elapsed() < FOLDING)
    }

    /// The room above a short history held down to the list's foot, as
    /// the list was last laid out.
    pub fn lead(&self) -> f32 {
        lead(&self.floor, self.height, self.total_height())
    }

    /// An empty timeline in a viewport `height` tall and `width` wide.
    pub fn new(height: f32, width: f32) -> Self {
        Self {
            messages: Default::default(),
            fresh: Default::default(),
            heights: Vec::new(),
            tops: vec![0.0],
            looks: Vec::new(),
            edge: Edge::default(),
            found: Default::default(),
            folded: None,
            revealed: Default::default(),
            jumped: None,
            unread_jumped: 0,
            jump_lit: None,
            copied_code: None,
            copies: 0,
            came_from: Vec::new(),
            back_ready: false,
            scrolled_at: None,
            pill_due: false,
            pressed_link: None,
            marks_for: (None, None),
            edge_changed: false,
            edge_laid: 0.0,
            from_end: 0.0,
            height,
            width,
            at_end: true,
            place: Default::default(),
            floor: Default::default(),
            keyed_press: iced::Point::ORIGIN,
            delete_held: false,
            latest_due: false,
            windowed: false,
            follows: false,
            left_at: None,
            places: Default::default(),
            selection: None,
            selecting: false,
            picked: Vec::new(),
            boxing: None,
            box_from: None,
            box_over: 0.0,
            clocks: Clocks::default(),
            linked: Default::default(),
            translations: Default::default(),
        }
    }
}

/// The channel's timeline and the thread's beside it, as views and the
/// selection read them: row `row` is the channel's below [`ASIDE`] and the
/// thread's from it up.
#[derive(Clone, Copy)]
pub struct Lanes<'a> {
    pub timeline: &'a Timeline,
    pub aside: Option<&'a crate::thread::Aside>,
    /// The message the keys are stepping on, by its item (`keys.rs`).
    pub keyed: Option<&'a str>,
}

impl<'a> Lanes<'a> {
    /// Row `row`'s message, in the channel's timeline or the thread's
    /// beside it ([`ASIDE`]).
    pub fn row_message(self, row: usize) -> Option<&'a Arc<ChatMessage>> {
        match row.checked_sub(ASIDE) {
            Some(index) => self.aside?.messages.get(index),
            None => self.timeline.messages.get(row),
        }
    }

    /// The row holding the message `item` now: in the channel's timeline,
    /// or the thread's beside it, numbered from [`ASIDE`]. What a click on
    /// a row sends names its message, and is placed here when it's handled,
    /// as a batch handled first may have moved every row.
    pub fn row_of(self, item: &str) -> Option<usize> {
        self.timeline
            .messages
            .iter()
            .rposition(|message| message.item == item)
            .or_else(|| {
                let index = self
                    .aside?
                    .messages
                    .iter()
                    .rposition(|message| message.item == item)?;
                Some(ASIDE + index)
            })
    }

    /// Row `row`'s message's item, shared, for what its parts send.
    pub fn row_item(self, row: usize) -> Arc<str> {
        self.row_look(row)
            .map_or_else(|| Arc::from(""), |look| look.item.clone())
    }

    /// Row `row`'s look, as [`Lanes::row_message`] finds its message.
    pub fn row_look(self, row: usize) -> Option<&'a RowLook> {
        match row.checked_sub(ASIDE) {
            Some(index) => self.aside?.looks.get(index),
            None => self.timeline.looks.get(row),
        }
    }
}

/// The channel's timeline and the thread's, for what reads rows.
pub fn lanes(app: &App) -> Lanes<'_> {
    Lanes {
        timeline: &app.timeline,
        aside: app.aside.as_deref(),
        keyed: app.keyed.as_deref(),
    }
}

pub fn row_message(app: &App, row: usize) -> Option<&Arc<ChatMessage>> {
    lanes(app).row_message(row)
}

pub fn row_of(app: &App, item: &str) -> Option<usize> {
    lanes(app).row_of(item)
}

pub fn row_item(app: &App, row: usize) -> Arc<str> {
    lanes(app).row_item(row)
}

/// What the timeline's scrollable, rows and timers send.
#[derive(Clone, Debug)]
pub enum Event {
    /// The timeline's viewport, as its scrollable reports it.
    Scrolled(Viewport),
    /// The timeline's rows built took other heights than they were given.
    Measured(Vec<(u64, f32)>),
    /// The history's Earlier messages button; the jump bars; a jump's
    /// tint fading, by its message and the jump's count.
    Earlier,
    /// Newer messages after a window of older ones.
    Later,
    JumpUnread,
    /// The banner's Mark as read.
    MarkRead,
    JumpPresent,
    JumpFaded(String, u64),
    /// A reply's quote was clicked: the reply, by its item, and the
    /// message it quotes. Back to reply then goes back to the reply.
    JumpQuoted(Arc<str>, String),
    JumpBack,
    /// The date over the timeline may go: it does once it's still long
    /// enough.
    PillFaded,
    /// A spoiler's cover over a message's attachment was clicked: the
    /// message by its item, the attachment's index.
    Reveal(Arc<str>, usize),
    /// A long message's Show more or Show less, by its item.
    Unfold(Arc<str>),
    /// A long code block's or quote's, by its message's item and its first
    /// part.
    UnfoldBlock(Arc<str>, usize),
    /// A blocked person's message, shown when asked for, by its item.
    ShowBlocked(Arc<str>),
    /// A message Stream Proof, Content Warning or Mass Mention Shield
    /// hides, shown when asked for, by the key `revealed` keeps for it.
    Uncover(String),
    /// The pointer came onto or left a message, by its item.
    PointRow(Arc<str>, bool),
    /// A message's avatar or author was clicked, by the message's item.
    OpenAuthor(Arc<str>),
    /// A right click on a message, by its item, where the pointer is.
    RowMenu(Arc<str>, Point),
    /// The right press that asks for a row's menu next was on this link.
    RowLink(String),
    /// A code block's Copy: its code to the clipboard.
    CopyCode(String),
    /// The code copied, by its count, no longer says so.
    CopyShown(u64),
    /// The X over a message's embeds, by its item: asked first, unless
    /// Shift is held.
    RemoveEmbeds(String),
    /// Hide Media's line under a message whose media it hides, by its
    /// item: they show again.
    ToggleMedia(String),
    /// A text file's card's Expand or Collapse, by its message's item and
    /// its place among the attachments.
    PreviewFile(String, usize),
    /// The pointer came onto a reaction chip or left it, and its tooltip
    /// fell due.
    PointReaction(String, String, bool),
    ReactionDue(String, String),
    /// An app's button that asks the app, on a message by item, by the
    /// button's id.
    UseButton(String, String),
    /// Someone a row names other than its author (who used an app's
    /// command), by their id: their card opens beside the press.
    OpenPerson(String),
    /// An app's slash command a row names, by its name: written in the
    /// composer for its list to find, once the composer's text may go.
    UseCommand(String),
    /// The command a message answers, clicked: the message's item, the
    /// command as its line names it, and by the name the composer takes.
    UsedCommand {
        item: String,
        name: String,
        slash: String,
    },
    /// Publish under an announcement just written, by its item; or, with
    /// none, Don't show again.
    PublishBump(Option<String>),
    /// The button on a message's card for the invite with this code.
    JoinInvite(String),
    /// Interested on a message's card for the scheduled event with this
    /// id, or no longer.
    Interested(String),
    /// A soundboard sound a message carries was clicked, by its id and how
    /// loud it plays, from 0 to 100; and it couldn't be played.
    PlaySound(String, u8),
    SoundFailed,
    /// Join on a Rich Presence invite's card.
    JoinGame(Arc<backcord_core::chat::GameInvite>),
    /// Ctrl and a click on a message, by its item: picked with the others,
    /// or let go of.
    PickRow(Arc<str>),
    /// A click on a message without Ctrl, while some are picked.
    ClearPicks,
    /// A box dragged over the list, in its viewport's terms, and whether
    /// it was let go of: the messages it touches picked.
    Boxed(iced::Rectangle, bool),
    /// Where a box dragged over the list starts, among what it holds,
    /// down from its top.
    BoxFrom(f32),
}

/// What each of the timeline's events does.
pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Scrolled(viewport) => {
            let top = app.timeline.view_top();
            // Another width wraps every row anew, and works out all their
            // heights again: what's read stays put through it. A window
            // opened again goes back to its own place instead.
            let wrapped = (viewport.bounds().width - app.timeline.width).abs() > 1.0
                && app.timeline.left_at.is_none();
            let reading = if wrapped { scroll::reading(app) } else { None };
            let scrolled = app.timeline_scrolled(viewport);
            let kept = if reading.is_some() {
                let kept = scroll::keep_reading(app, reading);
                app.timeline.at_end = app.timeline.from_end <= 2.0;
                Task::batch([kept, app.report()])
            } else {
                Task::none()
            };
            let detached = app.client.state().detached;
            app.timeline.let_origins_go(detached);
            Task::batch([scrolled, kept, scroll::date_pill(app, top)])
        }
        Event::Measured(heights) => scroll::measured(app, heights),
        Event::Earlier => {
            app.client.dispatch(Action::Earlier);
            app.sync()
        }
        Event::Later => {
            app.client.dispatch(Action::Later);
            app.sync()
        }
        Event::JumpUnread => {
            app.client.dispatch(Action::JumpToUnread);
            app.sync()
        }
        Event::MarkRead => {
            if let Some(room) = app.client.state().selected.clone() {
                app.client.dispatch(Action::MarkRead(room));
            }
            app.sync()
        }
        Event::JumpPresent => scroll::to_present(app),
        Event::JumpQuoted(from, to) => {
            // A reply in the thread beside isn't the channel's to go back to,
            // and quotes a message of the thread.
            if app
                .timeline
                .messages
                .iter()
                .any(|message| message.item.as_str() == &*from)
            {
                app.timeline.came_from.push((from, to.clone()));
                app.timeline.back_ready = false;
            } else if let Some(task) = crate::thread::jump_quoted(app, &from, &to) {
                return task;
            }
            app.client.dispatch(Action::Jump(to));
            app.sync()
        }
        Event::JumpBack => {
            let Some((from, _)) = app.timeline.came_from.pop() else {
                return Task::none();
            };
            app.timeline.back_ready = false;
            app.client.dispatch(Action::Jump(from.to_string()));
            app.sync()
        }
        Event::JumpFaded(item, count) => {
            // Jumped to again meanwhile, it's tinted anew, for as long.
            let again = app
                .timeline
                .jumped
                .as_ref()
                .is_some_and(|(to, last)| *to == item && *last != count);
            if !again && app.timeline.jump_lit.as_ref() == Some(&item) {
                app.timeline.jump_lit = None;
                if app
                    .timeline
                    .came_from
                    .last()
                    .is_some_and(|(_, to)| *to == item)
                {
                    app.timeline.back_ready = true;
                }
            }
            Task::none()
        }
        Event::PillFaded => scroll::pill_faded(app),
        Event::Reveal(item, attachment) => reveal(app, &item, attachment),
        Event::Unfold(item) => unfold(app, &item),
        Event::UnfoldBlock(item, part) => unfold_block(app, item, part),
        Event::ShowBlocked(item) => {
            app.timeline
                .revealed
                .insert(crate::message::blocked_key(&item));
            app.ask()
        }
        Event::Uncover(key) => {
            app.timeline.revealed.insert(key);
            app.ask()
        }
        Event::PointRow(item, entered) => {
            crate::app::point(&mut app.pointed.message, item, entered);
            app.ask()
        }
        Event::OpenAuthor(item) => match row_of(app, &item) {
            Some(row) => crate::message::open_author(app, row),
            None => Task::none(),
        },
        Event::CopyCode(code) => {
            app.timeline.copied_code = Some(code.clone());
            app.timeline.copies += 1;
            Task::batch([
                iced::clipboard::write(code),
                crate::after(
                    COPIED,
                    Message::Timeline(Event::CopyShown(app.timeline.copies)),
                ),
            ])
        }
        Event::CopyShown(count) => {
            if app.timeline.copies == count {
                app.timeline.copied_code = None;
            }
            Task::none()
        }
        Event::ToggleMedia(item) => {
            crate::menus::toggle_hidden_media(app, &item);
            Task::none()
        }
        Event::PreviewFile(item, index) => {
            app.client.dispatch(Action::PreviewFile { item, index });
            app.sync()
        }
        Event::RemoveEmbeds(item) => {
            let ask = backcord_core::application::MessageAsk::RemoveEmbeds;
            app.client.dispatch(if app.modifiers.shift() {
                Action::ActOnMessage { item, ask }
            } else {
                Action::AskAboutMessage { item, ask }
            });
            Task::batch([
                app.sync(),
                iced::widget::operation::focus(crate::app::NOBODY),
            ])
        }
        Event::RowLink(link) => {
            app.timeline.pressed_link = Some((link, app.pressed.get()));
            Task::none()
        }
        Event::PickRow(item) => {
            picks::toggle(app, item);
            Task::none()
        }
        Event::ClearPicks => {
            app.timeline.picked.clear();
            Task::none()
        }
        Event::Boxed(area, done) => {
            picks::boxed(app, area, done);
            Task::none()
        }
        Event::BoxFrom(y) => {
            picks::box_from(app, y);
            Task::none()
        }
        Event::RowMenu(item, at) => {
            if let Some(task) = picks::open_if_picked(app, &item, at) {
                return task;
            }
            // The link this very press was on, if any.
            let pressed = app.pressed.get();
            let link = app
                .timeline
                .pressed_link
                .take()
                .filter(|(_, at)| *at == pressed)
                .map(|(link, _)| link);
            // A person's mention: their menu, as a right click on their
            // name, with Time out or Remove timeout where this account may.
            if let Some(user) = link
                .as_deref()
                .and_then(|link| link.strip_prefix("backcord:user/"))
            {
                return crate::person_menu::open_person_menu(
                    app,
                    user,
                    at,
                    crate::person_menu::CONTEXT_MENU,
                );
            }
            match row_of(app, &item) {
                Some(row) => {
                    let task = crate::menus::open_menu(app, row, at);
                    if let Some(link) = link {
                        crate::menus::add_link_rows(app, &link);
                    }
                    task
                }
                None => Task::none(),
            }
        }
        Event::PointReaction(item, key, entered) => app.point_reaction(item, key, entered),
        Event::ReactionDue(item, key) => {
            if app
                .pointed
                .reaction
                .as_ref()
                .is_some_and(|(i, k)| *i == item && *k == key)
            {
                app.client
                    .dispatch(Action::HoverReaction(Some((item, key))));
                return app.sync();
            }
            Task::none()
        }
        Event::UseButton(item, custom_id) => {
            app.client.dispatch(Action::UseButton { item, custom_id });
            app.sync()
        }
        Event::JoinInvite(code) => {
            app.client.dispatch(Action::JoinFromInviteCard(code));
            app.sync()
        }
        Event::Interested(event) => {
            app.client.dispatch(Action::ToggleEventCard(event));
            app.sync()
        }
        Event::PlaySound(id, volume) => crate::message::play_sound(app, &id, volume),
        Event::SoundFailed => crate::message::sound_failed(app),
        Event::JoinGame(invite) => {
            app.client.dispatch(if invite.listen {
                Action::ListenAlong {
                    user: invite.user.clone(),
                    message: Some(invite.message.clone()),
                }
            } else {
                Action::JoinGame(invite)
            });
            app.sync()
        }
        Event::OpenPerson(user) => {
            let at = app.pressed.get();
            app.open_card(user, Point::new(at.x + 8.0, at.y))
        }
        Event::PublishBump(Some(item)) => {
            app.client.dispatch(Action::Publish(
                backcord_core::application::PublishAction::Ask(item),
            ));
            app.sync()
        }
        Event::PublishBump(None) => {
            app.layout.publish_bump_hidden = true;
            crate::layout::store(app.client.root(), "publish_bump_hidden", true);
            Task::none()
        }
        Event::UsedCommand { item, name, slash } => {
            crate::menus::open_used(app, &item, &name, &slash)
        }
        Event::UseCommand(name) => {
            // With something written, Discord's client asks first; a
            // command half written is, its option empty or not.
            if !app.composer.draft.text().trim().is_empty()
                || app.client.state().command_draft().is_some()
            {
                app.client.dispatch(Action::AskAboutMessage {
                    item: String::new(),
                    ask: backcord_core::application::MessageAsk::UseCommand(name),
                });
                return app.sync();
            }
            app.client.dispatch(Action::SlashQuery(name));
            command_written(app)
        }
    }
}

/// A command a message named was written in the composer: its field
/// follows the core's draft and takes the keys.
pub fn command_written(app: &mut App) -> Task<Message> {
    let draft = app.client.state().draft().to_owned();
    app.composer.draft.reset(&draft);
    app.composer.draft_known = draft;
    Task::batch([
        app.sync(),
        iced::widget::operation::focus(crate::composer::COMPOSER),
    ])
}

/// A theme switch: the text laid out in the old theme's inks (its
/// mentions', a notice's) is laid out again in the new one's, in the
/// channel's timeline and the thread beside, the rows keeping their
/// heights. A switch that keeps those inks costs nothing.
pub fn recolour(app: &mut App, old: &crate::theme::Theme) {
    let theme = &app.theme;
    if (theme.mention, theme.text, theme.muted) == (old.mention, old.text, old.muted) {
        return;
    }
    let (mention, ink, muted) = (rgb(theme.mention), rgb(theme.text), rgb(theme.muted));
    let revealed = &app.timeline.revealed;
    let spoilers = app.spoilers_shown();
    let lay = |message: &ChatMessage| {
        Arc::new(body_of(message, mention, ink, muted, |spoiler| {
            spoilers || revealed.contains(&spoiler_key(&message.item, spoiler))
        }))
    };
    for (look, message) in app
        .timeline
        .looks
        .iter_mut()
        .zip(app.timeline.messages.iter())
    {
        look.body = lay(message);
    }
    if let Some(aside) = &mut app.aside {
        for (look, message) in aside.looks.iter_mut().zip(aside.messages.iter()) {
            look.body = lay(message);
        }
    }
    // The linked messages' cards' text too.
    app.timeline.linked.clear();
    crate::message::linked::linked_sync(app);
}

impl App {
    /// [`crate::message::spoilers_shown`] in the open room.
    pub fn spoilers_shown(&self) -> bool {
        crate::message::spoilers_shown(
            &self.layout.prefs,
            &self.client.app,
            self.client.state().selected.as_deref(),
        )
    }
}

/// A spoiler over a message's attachment was clicked: it shows.
pub fn reveal(app: &mut App, item: &str, attachment: usize) -> Task<Message> {
    app.timeline
        .revealed
        .insert(crate::message::reveal_key(item, attachment));
    Task::none()
}

/// A long message shows whole, or folds again.
pub fn unfold(app: &mut App, item: &str) -> Task<Message> {
    let key = crate::message::fold_key(item);
    if app.timeline.revealed.remove(&key) {
        return folded(app, item);
    }
    app.timeline.revealed.insert(key);
    Task::none()
}

/// How long a block takes to fold at the slowest speed, with some to spare.
const FOLDING: std::time::Duration = std::time::Duration::from_millis(1000);

/// A long code block or quote shows whole, or folds again.
fn unfold_block(app: &mut App, item: Arc<str>, part: usize) -> Task<Message> {
    let key = crate::message::block_key(&item, part);
    if app.timeline.revealed.remove(&key) {
        app.timeline.folded = Some((item, std::time::Instant::now()));
        return Task::none();
    }
    app.timeline.folded = None;
    app.timeline.revealed.insert(key);
    // A long message that folds too would only cut the block off again.
    if app.layout.collapse_long {
        app.timeline
            .revealed
            .insert(crate::message::fold_key(&item));
    }
    Task::none()
}

/// A long message folded, by the button at its foot: its row takes about
/// the height it will have, and its start shows if it was above the view,
/// which would be past the message otherwise.
fn folded(app: &mut App, item: &str) -> Task<Message> {
    let Some(index) = app
        .timeline
        .messages
        .iter()
        .position(|message| message.item == item)
    else {
        return crate::thread::folded(app, item);
    };
    let reading = scroll::reading(app);
    let timeline = &mut app.timeline;
    let above = timeline.tops[index] < timeline.view_top();
    let edge = if index == 0 {
        timeline.edge.height()
    } else {
        0.0
    };
    let foot = if index + 1 == timeline.messages.len() {
        timeline.edge.foot()
    } else {
        0.0
    };
    let (message, look) = (&timeline.messages[index], &timeline.looks[index]);
    let height = row_height(message, look, timeline.width, edge, true) + foot;
    if height < timeline.heights[index] {
        timeline.heights[index] = height;
        app.place_rows();
    }
    // At the end the list is held by its foot, and so is the message.
    let kept = if app.timeline.at_end {
        Task::none()
    } else if above {
        scroll::scroll_to_row(app, index, false)
    } else {
        scroll::keep_reading(app, reading)
    };
    Task::batch([kept, app.report()])
}

/// The key a message's spoiler shown goes by in `revealed`: its item and
/// the spoiler's number.
pub fn spoiler_key(item: &str, spoiler: impl std::fmt::Display) -> String {
    format!("{item}/{spoiler}")
}

/// Row `index`'s text laid out, as it shows now.
pub fn body_for(app: &App, index: usize) -> Option<Laid> {
    let message = row_message(app, index)?;
    let revealed = &app.timeline.revealed;
    let spoilers = app.spoilers_shown();
    Some(body_of(
        message,
        rgb(app.theme.mention),
        rgb(app.theme.text),
        rgb(app.theme.muted),
        |spoiler| spoilers || revealed.contains(&spoiler_key(&message.item, spoiler)),
    ))
}

impl<'a> crate::ctx::Ctx<'a> {
    /// [`Lanes::row_message`].
    pub fn row_message(self, row: usize) -> Option<&'a Arc<ChatMessage>> {
        self.lanes.row_message(row)
    }

    /// [`Lanes::row_item`].
    pub fn row_item(self, row: usize) -> Arc<str> {
        self.lanes.row_item(row)
    }

    /// [`Lanes::row_look`].
    pub fn row_look(self, row: usize) -> Option<&'a RowLook> {
        self.lanes.row_look(row)
    }

    /// [`Lanes::selected`].
    pub fn selected(self, row: usize, part: crate::piece::PartNo) -> crate::piece::Part {
        self.lanes.selected(row, part)
    }

    /// Where row `row`'s timeline is in the window, and the row's top in
    /// it: among the rows, under the space a short history is held down
    /// by, less the view's.
    pub fn lane_place(self, row: usize) -> (LanePlace, f32) {
        match (row.checked_sub(ASIDE), self.lanes.aside) {
            (Some(index), Some(aside)) => (
                LanePlace {
                    left: self.look.window.width
                        - crate::free_layout::right_width(self.layout)
                        - aside.width,
                    width: aside.width,
                    top: crate::header::HEIGHT + 1.0 + crate::thread::HEAD + 1.0,
                },
                aside.tops.get(index).copied().unwrap_or(0.0) + aside.lead() - aside.view_top(),
            ),
            // Where the timeline was last laid out, which is at the window's
            // right beside a voice channel's call; else where it usually is.
            _ => {
                let place =
                    Some(self.lanes.timeline.place.get()).filter(|place| place.height > 0.0);
                (
                    LanePlace {
                        left: place
                            .map_or(crate::free_layout::left_width(self.layout), |place| place.x),
                        width: self.lanes.timeline.width,
                        top: place.map_or(crate::header::HEIGHT + 1.0, |place| place.y),
                    },
                    self.lanes.timeline.tops.get(row).copied().unwrap_or(0.0)
                        + self.lanes.timeline.lead()
                        - self.lanes.timeline.view_top(),
                )
            }
        }
    }

    /// Where row `row`'s message starts in the window, under its head (the
    /// history's edge over the first, a divider) and the space above it:
    /// the top of its hover bar's row and its avatar's padding.
    pub fn row_body_top(self, row: usize) -> f32 {
        let (lane, top) = self.lane_place(row);
        let edge = match row.checked_sub(ASIDE) {
            Some(0) if self.lanes.aside.is_some_and(|aside| aside.ready) => EDGE,
            Some(_) => 0.0,
            None if row == 0 => self.lanes.timeline.edge.height(),
            None => 0.0,
        };
        lane.top + top + edge + self.row_look(row).map_or(0.0, top_space)
    }
}

/// The room above rows `total` tall held down to a list's foot: its height
/// as it was last laid out (`floor`), else as it last reported it.
pub fn lead(floor: &crate::widgets::Floor, reported: f32, total: f32) -> f32 {
    let height = match floor.get() {
        laid_out if laid_out > 0.0 => laid_out,
        _ => reported,
    };
    (height - total).max(0.0)
}
