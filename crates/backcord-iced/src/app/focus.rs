//! Tab and Shift+Tab among fields and controls (`widgets::press`): only those
//! of the topmost dialog, screen of settings or popup over them, never one
//! of what's behind, which a person couldn't see the caret in. iced's own
//! `focus_next` goes over the whole window. The one reached is scrolled into
//! view. In an open dropdown and in a screen's list of pages the up and
//! down arrows step too, and Tab comes to the list of pages once, at the
//! chosen one.
//!
//! A control pressed with a key keeps the keys, unless what it opened is
//! over it, which then has them; once that closes they come back to it.
//!
//! In a screen with a list of pages F6 and Shift+F6 go between the list, at
//! the page open, and the first control of that page in view.
//!
//! In the window itself F6 and Shift+F6 go among its parts ([`next_place`]):
//! its lists' rows, which the up and down arrows step through, the messages
//! (`timeline/keys.rs`), the composer, and its buttons (the header's, the
//! account's, a call's, the title bar's), which Tab and the arrows go round.
//!
//! What's topmost is read off the widgets as they're drawn, one over the
//! last: each dialog begins with its dimmed layer ([`DIMMED`]), a popup with
//! its own container ([`POPUP`]), the sign-in screen with [`START`]; what
//! the window draws past [`END`] (its title bar, notices, panels) is no
//! dialog's.

use backcord_iced_kit::{
    controls::{DIMMED, MENU},
    popover::POPUP,
    widgets::press::{self, Listed, Role, Said},
};
use iced::{
    Point, Rectangle, Task, Vector,
    advanced::widget::{
        Id, Operation,
        operation::{self, Outcome, scrollable::AbsoluteOffset},
    },
    keyboard,
};

use super::{App, Message};

/// The container that holds a screen with fields and no dimmed layer.
pub const START: &str = backcord_iced_kit::widgets::near::SCREEN;
/// The container after the window's content.
pub const END: &str = "focus-end";
/// The container round a panel in a window of its own that hasn't the keys
/// (`panel_windows`): the widgets of every window are met together, and what's
/// in it isn't gone among from another.
pub const APART: &str = "focus-apart";
/// The container round each message of the open conversation, and round the
/// one stepped on: what's in them Tab goes among only from that one.
pub const MESSAGE: &str = "focus-message";
pub const KEYED: &str = "focus-message-keyed";

/// The next field or control of what's topmost takes the keys, or the one
/// before; round to the first or last, which takes them when none had them.
pub fn step(forward: bool) -> Task<Message> {
    go(if forward { Way::Next } else { Way::Before })
}

/// The next row of the open dropdown or the list of pages with the keys, or
/// the one before.
pub fn step_rows(forward: bool) -> Task<Message> {
    go(if forward { Way::Down } else { Way::Up })
}

/// A control was pressed with a key, or something opened over the window:
/// one left under what's now topmost lets the keys go, so Space and Enter
/// don't press it unseen; one still there says how it is now. Where the one
/// pressed is gone, with the popup or the list it was a row of, the keys go
/// back to the one pressed before it, as [`back`] gives them.
pub fn settled(pressed: bool) -> Task<Message> {
    let left = iced::advanced::widget::operate(Find::new(Way::Leave)).discard();
    if !pressed {
        return left;
    }
    let left = left.chain(back());
    if crate::desktop::desktop().reader_listens() {
        let name = Name {
            changed: true,
            ..Name::default()
        };
        left.chain(iced::advanced::widget::operate(name).discard())
    } else {
        left
    }
}

/// What was over a dialog or a screen closed: the control there last
/// pressed with a key has the keys again, unless something has them.
pub fn back() -> Task<Message> {
    iced::advanced::widget::operate(Find::new(Way::Back)).discard()
}

/// What a control pressed with a key opened closed with Escape: the one
/// whose press was the `pressed`th has the keys again, wherever it is, unless
/// the mouse was used since.
pub fn home(pressed: u64) -> Task<Message> {
    go(Way::Home(pressed))
}

/// The Menu key: a right press on the control with the keys, whose place in
/// the window it finds first.
pub fn menu() -> Task<Message> {
    iced::advanced::widget::operate(Where::default()).map(Message::MenuKey)
}

/// Space or Enter on the link with the keys, or on a row whose card opens
/// where it's pressed: a press of the mouse on it, whose place in the window
/// it finds first.
pub fn follow() -> Task<Message> {
    let start = Where {
        start: true,
        ..Where::default()
    };
    iced::advanced::widget::operate(start).map(Message::LinkKey)
}

/// Tells a screen reader what opened over the window: `name`, or the
/// dialog's title and the line after it, then what Enter does there when
/// that's its last button (`enter`).
pub fn opened(name: Option<&'static str>, enter: bool) -> Task<Message> {
    iced::advanced::widget::operate(Opened {
        name,
        enter,
        ..Opened::default()
    })
    .discard()
}

/// F6's places, in its order.
const PLACES: [Place; 6] = [
    Place::List(Listed::Servers),
    Place::List(Listed::Channels),
    Place::Messages,
    Place::Composer,
    Place::List(Listed::Members),
    Place::Buttons,
];

/// A part of the window F6 gives the keys to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    List(Listed),
    Messages,
    Composer,
    /// The window's own buttons, in the order they're drawn.
    Buttons,
}

/// The place after `now` among those `shown`, or the one before, round to
/// the first or last.
fn after_place(now: Place, forward: bool, shown: impl Fn(Place) -> bool) -> Place {
    let count = PLACES.len();
    let at = PLACES.iter().position(|place| *place == now).unwrap_or(0);
    (1..count)
        .map(|step| PLACES[(at + if forward { step } else { count - step }) % count])
        .find(|place| shown(*place))
        .unwrap_or(now)
}

/// The messages of an open conversation show, rather than a screen, a call
/// or a lock in their place.
pub(crate) fn messages_shown(app: &App) -> bool {
    !app.timeline.messages.is_empty()
        && crate::friends::dm_screen(app).is_none()
        && !crate::call::stage::voice_selected(app)
        && app.client.state().browse.is_none()
        && app.client.state().boosts_page.is_none()
        && crate::look_more::lock_view(app).is_none()
        && !crate::age_gate::up(app.ctx())
        && app.client.state().forum().is_none()
}

/// One of the window's lists shows, with rows for the keys to be on: a
/// chat window and Reading mode hide the servers and the channels, and
/// Messenger Skin's buddies may be none.
pub(crate) fn list_shown(app: &App, list: Listed) -> bool {
    match list {
        Listed::Servers => crate::rail::shown(&app.layout) > 0.0,
        Listed::Channels => {
            let state = app.client.state();
            !crate::conversation::hides_channels(&app.layout)
                && !(crate::messenger_skin::shows(&app.layout.prefs, state)
                    && crate::messenger_skin::sections(state, &app.layout.friends_list.groups)
                        .is_empty())
        }
        Listed::Members => crate::header::members_shown(app),
    }
}

/// F6 and Shift+F6: the keys go to the next of the window's parts, or the
/// one before: the servers, the channels, the messages, the composer, the
/// members, the buttons.
pub fn next_place(app: &mut App, forward: bool) -> Task<Message> {
    // The call full screen covers them all.
    if crate::call::stage::theatre_shown(app) {
        return Task::none();
    }
    let now = if app.keyed.is_some() {
        Place::Messages
    } else {
        match press::held() {
            Some(Role::Row { list, .. }) => Place::List(list),
            Some(_) => Place::Buttons,
            None => Place::Composer,
        }
    };
    let to = after_place(now, forward, |place| match place {
        Place::Composer | Place::Buttons => true,
        Place::List(list) => list_shown(app, list),
        Place::Messages => messages_shown(app),
    });
    if to == Place::Messages {
        return crate::timeline::keys::step_into_messages(app);
    }
    crate::timeline::keys::leave_messages(app);
    match to {
        Place::List(list) => go(Way::Row(list, None)),
        Place::Buttons => go(Way::Button(None)),
        Place::Messages | Place::Composer => crate::composer::refocus(app),
    }
}

/// F6 in a screen with a list of pages: from the list to the page's first
/// control in view, and from anywhere else to the page open in the list. A
/// dialog with no pages has one part, so nothing moves.
pub fn other_part() -> Task<Message> {
    go(Way::Part)
}

/// The row after the one with the keys in one of the window's lists, or the
/// one before.
pub fn step_list(list: Listed, forward: bool) -> Task<Message> {
    go(Way::Row(list, Some(forward)))
}

/// The first row of one of the window's lists, or its last.
pub fn list_end(list: Listed, last: bool) -> Task<Message> {
    go(Way::RowEnd(list, last))
}

/// The next of the window's own buttons, or the one before, round to the
/// first or last.
pub fn step_button(forward: bool) -> Task<Message> {
    go(Way::Button(Some(forward)))
}

/// The next of what can be pressed in the message stepped on, or the one
/// before, round to the first or last: its links, reactions, files, cards
/// and its hover bar.
pub fn step_message(forward: bool) -> Task<Message> {
    go(Way::Message(forward))
}

fn go(way: Way) -> Task<Message> {
    let stepped = iced::advanced::widget::operate(Find::new(way)).discard();
    if crate::desktop::desktop().reader_listens() {
        stepped.chain(iced::advanced::widget::operate(Name::default()).discard())
    } else {
        stepped
    }
}

/// The keys a multi-line field in a dialog leaves to the window: Tab, and
/// Shift+Tab, which in the composer goes up into the messages.
pub fn passes_tab(key: &keyboard::Key, _: keyboard::Modifiers, _: bool) -> bool {
    *key == keyboard::Key::Named(keyboard::key::Named::Tab)
}

/// Where [`Find`] goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// Tab's and Shift+Tab's.
    Next,
    Before,
    /// The arrows', among rows of a kind.
    Down,
    Up,
    /// Nowhere, from a control under what's topmost.
    Leave,
    /// To the control last pressed with a key.
    Back,
    /// To one of the window's lists, or down or up it.
    Row(Listed, Option<bool>),
    /// To a list's first row, or its last.
    RowEnd(Listed, bool),
    /// To the window's own buttons, or the next or the one before.
    Button(Option<bool>),
    /// To the next of what's in the message stepped on, or the one before.
    Message(bool),
    /// To the control whose last press with a key was this one.
    Home(u64),
    /// Between a screen's list of pages and the page.
    Part,
}

/// A field or a control met: its place among all the window's, and the
/// scrollable to move, by its place among them, with how far down to go,
/// for one out of its view; the scrollable it's in; what it is and when it was last pressed with a
/// key, for a control.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Field {
    index: usize,
    scroll: Option<(usize, f32)>,
    within: Option<usize>,
    role: Option<Role>,
    pressed: u64,
}

impl Field {
    fn page(&self) -> bool {
        matches!(self.role, Some(Role::Page { .. }))
    }

    fn chosen(&self) -> bool {
        matches!(
            self.role,
            Some(
                Role::Page { selected: true }
                    | Role::Option { chosen: true }
                    | Role::Row { selected: true, .. }
            )
        )
    }

    /// Whether the arrows go from this one to `other`.
    fn alike(&self, other: &Field) -> bool {
        match self.role {
            Some(Role::Page { .. }) => other.page(),
            Some(Role::Option { .. }) => matches!(other.role, Some(Role::Option { .. })),
            _ => false,
        }
    }
}

/// A dialog's, a screen's or a popup's fields.
#[derive(Default)]
struct Scope {
    popup: bool,
    fields: Vec<Field>,
    focused: Option<usize>,
}

/// A scrollable met, as the fields in it are placed.
struct View {
    index: usize,
    bounds: Rectangle,
    content: Rectangle,
    offset: f32,
}

/// Looks for the field to go to, which [`Go`] then goes to.
struct Find {
    way: Way,
    scopes: Vec<Scope>,
    /// What's met now is in the last scope.
    open: bool,
    fields: usize,
    scrollables: usize,
    views: Vec<View>,
    /// The control about to be met.
    said: Option<(Role, u64)>,
    /// The control with the keys, by how many scopes had begun with it: in
    /// the last of them, or in none.
    held: Option<(usize, bool)>,
    /// The rows of the list gone to, or the window's buttons, and which has
    /// the keys.
    rows: Vec<Field>,
    row: Option<usize>,
    /// The message met now, whether it's the one stepped on; and the one
    /// whose container was just met.
    message: Option<bool>,
    begun: Option<bool>,
    /// What's met now is in a window without the keys ([`APART`]), and one's
    /// container was just met.
    apart: bool,
    leaves: bool,
}

impl Find {
    fn new(way: Way) -> Self {
        Self {
            way,
            scopes: Vec::new(),
            open: false,
            fields: 0,
            scrollables: 0,
            views: Vec::new(),
            said: None,
            held: None,
            rows: Vec::new(),
            row: None,
            message: None,
            begun: None,
            apart: false,
            leaves: false,
        }
    }

    /// The row to go to in a list: in it, the one that's open (the last of
    /// them, as one inside an open one is the nearer: a channel under the
    /// Terminal theme's open server), else the first in view; from one of its
    /// rows, the next or the one before, none past its ends.
    fn list_target(&self, to: Option<bool>) -> Option<Field> {
        let next = match (to, self.row) {
            (Some(true), Some(at)) => self.rows.get(at + 1),
            (Some(false), Some(at)) => at.checked_sub(1).and_then(|at| self.rows.get(at)),
            _ => self
                .rows
                .iter()
                .rev()
                .find(|row| row.chosen())
                .or_else(|| self.rows.iter().find(|row| row.scroll.is_none()))
                .or(self.rows.first()),
        };
        next.copied()
    }

    /// The window's button to go to: the first in view, or the next one round.
    fn button_target(&self, to: Option<bool>) -> Option<Field> {
        let count = self.rows.len();
        let next = match (to, self.row) {
            (Some(forward), Some(at)) => self
                .rows
                .get((at + if forward { 1 } else { count - 1 }) % count),
            (Some(false), None) => self.rows.last(),
            _ => self
                .rows
                .iter()
                .find(|field| field.scroll.is_none())
                .or(self.rows.first()),
        };
        next.copied()
    }

    /// The first control in view of the page beside a screen's list of pages,
    /// from the list; else the page open in the list. The page is what
    /// scrolls apart from the list: its header's buttons aren't in it.
    fn part_target(&self) -> Option<Field> {
        let scope = self.scopes.last()?;
        let fields = &scope.fields;
        let last = fields.iter().rposition(Field::page)?;
        let next = if scope.focused.is_some_and(|at| fields[at].page()) {
            let list = fields[last].within;
            let after = &fields[last + 1..];
            let page = |field: &&Field| field.within.is_some() && field.within != list;
            after
                .iter()
                .filter(page)
                .find(|field| field.scroll.is_none())
                .or_else(|| after.iter().find(page))
                .or(after.first())
        } else {
            fields
                .iter()
                .find(|field| field.page() && field.chosen())
                .or_else(|| fields.iter().find(|field| field.page()))
        };
        next.copied()
    }

    /// The field to go to: of the last scope, or under a popup with none
    /// (a list of suggestions), of the one it opened from.
    fn target(&self) -> Option<Field> {
        match self.way {
            Way::Row(_, to) => return self.list_target(to),
            Way::RowEnd(_, false) | Way::Home(_) => return self.rows.first().copied(),
            Way::RowEnd(_, true) => return self.rows.last().copied(),
            Way::Button(to) => return self.button_target(to),
            Way::Message(forward) => return self.button_target(Some(forward)),
            Way::Part => return self.part_target(),
            Way::Next | Way::Before | Way::Down | Way::Up | Way::Leave | Way::Back => {}
        }
        let scope = self
            .scopes
            .iter()
            .rev()
            .find(|scope| !(scope.popup && scope.fields.is_empty()))?;
        let fields = &scope.fields;
        let count = fields.len();
        if count == 0 {
            return None;
        }
        let (forward, arrows) = match self.way {
            Way::Next => (true, false),
            Way::Before => (false, false),
            Way::Down => (true, true),
            Way::Up => (false, true),
            Way::Leave
            | Way::Row(..)
            | Way::RowEnd(..)
            | Way::Button(_)
            | Way::Message(_)
            | Way::Home(_)
            | Way::Part => return None,
            // One of the window's own has them: the title bar's, a panel's.
            Way::Back if self.held.is_some() => return None,
            Way::Back => {
                return fields
                    .iter()
                    .filter(|field| scope.focused.is_none() && field.pressed > 0)
                    .max_by_key(|field| field.pressed)
                    .copied();
            }
        };
        let from = scope.focused.map(|at| &fields[at]);
        // An open list begins at what's chosen in it.
        if from.is_none()
            && scope.popup
            && let Some(chosen) = fields.iter().find(|field| field.chosen())
        {
            return Some(*chosen);
        }
        let page_chosen = fields.iter().any(|field| field.page() && field.chosen());
        let takes = |field: &&Field| match from {
            Some(from) if arrows => from.alike(field),
            // The pages are one stop, at the chosen one.
            Some(from) if from.page() && field.page() => false,
            _ => !field.page() || field.chosen() || !page_chosen,
        };
        let start = scope.focused.unwrap_or(if forward { count - 1 } else { 0 });
        (1..=count)
            .map(|step| {
                let step = if forward { step } else { count - step };
                &fields[(start + step) % count]
            })
            .find(takes)
            .copied()
    }

    /// Whether the control with the keys is under what's topmost: a popup
    /// opens from what has them, a dialog comes over it.
    fn left_under(&self) -> bool {
        self.held.is_some_and(|(scopes, open)| {
            let since = if open { scopes } else { 0 };
            self.scopes.iter().skip(since).any(|scope| !scope.popup)
        })
    }
}

impl Operation for Find {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        // What a message's container holds is met here, right after it.
        let around = self.message;
        self.message = self.begun.take().or(around);
        let apart = self.apart;
        self.apart |= std::mem::take(&mut self.leaves);
        operate(self);
        self.apart = apart;
        self.message = around;
    }

    fn container(&mut self, id: Option<&Id>, _: Rectangle) {
        let Some(id) = id else {
            return;
        };
        if self.apart {
            return;
        }
        if *id == Id::new(APART) {
            self.leaves = true;
            return;
        }
        let popup = *id == Id::new(POPUP);
        // A context menu has the keys to itself: its rows are lit by them,
        // and only its quick reactions and sliders are gone among.
        if popup
            || [DIMMED, START, MENU]
                .iter()
                .any(|begin| *id == Id::new(begin))
        {
            self.scopes.push(Scope {
                popup,
                ..Scope::default()
            });
            self.views.clear();
            self.open = true;
        } else if *id == Id::new(END) {
            self.open = false;
        } else if *id == Id::new(MESSAGE) {
            self.begun = Some(false);
        } else if *id == Id::new(KEYED) {
            self.begun = Some(true);
        }
    }

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        _: &mut dyn operation::Scrollable,
    ) {
        self.views.push(View {
            index: self.scrollables,
            bounds,
            content,
            offset: translation.y,
        });
        self.scrollables += 1;
    }

    fn focusable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        state: &mut dyn operation::Focusable,
    ) {
        let index = self.fields;
        self.fields += 1;
        let said = self.said.take();
        if self.apart {
            return;
        }
        if said.is_some() && state.is_focused() {
            self.held = Some((self.scopes.len(), self.open));
        }
        // A row of the window's lists is no dialog's: only F6 and the arrows
        // go to one.
        let list = match said {
            Some((Role::Row { list, .. }, _)) => Some(list),
            _ => None,
        };
        let row = match self.way {
            Way::Row(wanted, _) | Way::RowEnd(wanted, _) => list == Some(wanted),
            Way::Button(_) => {
                said.is_some() && list.is_none() && self.scopes.is_empty() && self.message.is_none()
            }
            Way::Message(_) => said.is_some() && self.message == Some(true),
            Way::Home(pressed) => said.is_some_and(|(_, last)| last > 0 && last == pressed),
            _ => false,
        };
        if !row && (list.is_some() || !self.open) {
            return;
        }
        // The innermost scrollable it's in: the last met that holds it.
        let view = self
            .views
            .iter()
            .rev()
            .find(|view| view.content.contains(bounds.center()));
        let scroll = view.and_then(|view| {
            let top = bounds.y - view.bounds.y;
            let seen =
                top >= view.offset && top + bounds.height <= view.offset + view.bounds.height;
            let middle = top + (bounds.height - view.bounds.height) / 2.0;
            (!seen).then_some((view.index, middle.max(0.0)))
        });
        let field = Field {
            index,
            scroll,
            within: view.map(|view| view.index),
            role: said.map(|(role, _)| role),
            pressed: said.map_or(0, |(_, pressed)| pressed),
        };
        if row {
            if state.is_focused() {
                self.row = Some(self.rows.len());
            }
            self.rows.push(field);
        } else if let Some(scope) = self.scopes.last_mut() {
            if state.is_focused() {
                scope.focused = Some(scope.fields.len());
            }
            scope.fields.push(field);
        }
    }

    fn custom(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn std::any::Any) {
        if let Some(said) = state.downcast_ref::<Said>() {
            self.said = Some((said.role, said.pressed));
        }
    }

    fn finish(&self) -> Outcome<()> {
        // Past every field: none has the keys then.
        let nowhere = Field {
            index: usize::MAX,
            scroll: None,
            within: None,
            role: None,
            pressed: 0,
        };
        let to = if self.way == Way::Leave {
            self.left_under().then_some(nowhere)
        } else {
            self.target()
        };
        match to {
            Some(to) => Outcome::Chain(Box::new(Go {
                to,
                fields: 0,
                scrollables: 0,
            })),
            None => Outcome::None,
        }
    }
}

/// Gives a field the keys, taking them from any other.
struct Go {
    to: Field,
    fields: usize,
    scrollables: usize,
}

impl Operation for Go {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        _: Rectangle,
        _: Rectangle,
        _: Vector,
        state: &mut dyn operation::Scrollable,
    ) {
        if let Some((index, y)) = self.to.scroll
            && index == self.scrollables
        {
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(y),
            });
        }
        self.scrollables += 1;
    }

    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn operation::Focusable) {
        if self.fields == self.to.index {
            state.focus();
        } else if state.is_focused() {
            state.unfocus();
        }
        self.fields += 1;
    }
}

/// How far down a tall row its menu opens at most.
const MENU_DOWN: f32 = 20.0;

/// How far in a link is pressed at most.
const LINK_IN: f32 = 12.0;

/// Finds where in the window's content the control with the keys is, where
/// it's in view.
#[derive(Default)]
struct Where {
    /// The scrollables met: what shows of each, what's in it, how far it's
    /// scrolled.
    views: Vec<(Rectangle, Rectangle, Vector)>,
    /// By its start, as a link's: what's at a row's end has its own press.
    start: bool,
    /// Past the window's content: the title bar's, which open no menu.
    past: bool,
    /// The control about to be met.
    said: Option<Role>,
    at: Option<Point>,
}

impl Where {
    /// Where `bounds` shows, out of each scrollable it's in; none where one
    /// hides it. A link's is by its start: what floats over a message's end
    /// isn't on it there.
    fn seen(&self, bounds: Rectangle, role: Role) -> Option<Point> {
        let half = bounds.width / 2.0;
        let along = if self.start || role == Role::Link {
            half.min(LINK_IN)
        } else {
            half
        };
        let mut at = Point::new(
            bounds.x + along,
            bounds.y + (bounds.height / 2.0).min(MENU_DOWN),
        );
        let mut inner = bounds;
        for (view, content, scrolled) in self.views.iter().rev() {
            let holds = content.x <= inner.x + 0.5
                && content.y <= inner.y + 0.5
                && content.x + content.width >= inner.x + inner.width - 0.5
                && content.y + content.height >= inner.y + inner.height - 0.5;
            if holds {
                at -= *scrolled;
                if !view.contains(at) {
                    return None;
                }
                inner = *view;
            }
        }
        Some(at)
    }
}

impl Operation<Point> for Where {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Point>)) {
        operate(self);
    }

    fn container(&mut self, id: Option<&Id>, _: Rectangle) {
        // A panel's own window with the keys is met after the main one.
        if id.is_some_and(|id| *id == Id::new(START)) {
            self.past = false;
        }
        self.past |= id.is_some_and(|id| *id == Id::new(END));
    }

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        _: &mut dyn operation::Scrollable,
    ) {
        // One moved down is the content under the title bar (`Below`), whose
        // own places a press is told in (`App::pressed`).
        if translation.x >= 0.0 && translation.y >= 0.0 {
            self.views.push((bounds, content, translation));
        }
    }

    fn focusable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        state: &mut dyn operation::Focusable,
    ) {
        if let Some(role) = self.said.take()
            && !self.past
            && self.at.is_none()
            && state.is_focused()
        {
            self.at = self.seen(bounds, role);
        }
    }

    fn custom(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn std::any::Any) {
        self.said = state.downcast_ref::<Said>().map(|said| said.role);
    }

    fn finish(&self) -> Outcome<Point> {
        self.at.map_or(Outcome::None, Outcome::Some)
    }
}

/// How far over a field its label ends at most.
const LABEL_OVER: f32 = 40.0;

/// Tells a screen reader which field or control has the keys, by its label:
/// a field's is the last words met before it, right over it or on its row;
/// a control has its own, after those for one that shows only its value.
#[derive(Default)]
struct Name {
    words: String,
    bounds: Rectangle,
    /// The control about to be met.
    said: Option<Said>,
    /// The field's label, empty for one without, once it's met.
    label: Option<String>,
    /// What it is, unless it's a field.
    role: Option<Role>,
    /// Said again as it was pressed: only one that shows a value.
    changed: bool,
}

/// Tells a screen reader the row or tile the arrows lit in what draws its own
/// light (a menu, the picker, the switcher, suggestions), in place of the
/// last one. The words are made only while one listens.
pub(crate) fn tell_lit(words: impl FnOnce() -> String) {
    let desktop = crate::desktop::desktop();
    if !desktop.reader_listens() {
        return;
    }
    let words = words();
    if !words.is_empty() {
        desktop.tell_reader(&words, true);
    }
}

/// What a control's called to the screen reader.
pub(crate) fn spoken(label: &str, role: Role) -> String {
    use backcord_iced_kit::i18n::{t, tr};
    match role {
        Role::Button if label.is_empty() => tr("Button").to_owned(),
        Role::Button => t(format!("{label}, button")),
        Role::Switch(true) => t(format!("{label}, switch, on")),
        Role::Switch(false) => t(format!("{label}, switch, off")),
        Role::Choice { at, of } => t(format!("{label}, choice {at} of {of}")),
        Role::List { open: true } => t(format!("{label}, list, open")),
        Role::List { open: false } => t(format!("{label}, list")),
        Role::Option { chosen: true } => t(format!("{label}, option, chosen")),
        Role::Option { chosen: false } => t(format!("{label}, option")),
        Role::Page { selected: true } => t(format!("{label}, page, open")),
        Role::Page { selected: false } => t(format!("{label}, page")),
        Role::Slider => t(format!("{label}, slider")),
        Role::Link => t(format!("{label}, link")),
        Role::Row { selected: true, .. } => t(format!("{label}, open")),
        Role::Row { .. } => label.to_owned(),
    }
}

impl Operation for Name {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
        if self.label.is_none() && !text.trim().is_empty() {
            text.trim().clone_into(&mut self.words);
            self.bounds = bounds;
        }
    }

    fn focusable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        state: &mut dyn operation::Focusable,
    ) {
        let said = self.said.take();
        if self.label.is_none() && state.is_focused() {
            let over = bounds.y - (self.bounds.y + self.bounds.height);
            let before = if (-bounds.height..=LABEL_OVER).contains(&over) {
                std::mem::take(&mut self.words)
            } else {
                String::new()
            };
            self.role = said.as_ref().map(|said| said.role);
            self.label = Some(match said {
                None => before,
                Some(said) if said.words.is_empty() => before,
                Some(said)
                    if matches!(said.role, Role::Choice { .. } | Role::List { .. })
                        && !before.is_empty() =>
                {
                    format!("{before}, {}", said.words)
                }
                Some(said) => said.words,
            });
        }
    }

    fn custom(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn std::any::Any) {
        if self.label.is_none() {
            self.said = state.downcast_ref::<Said>().cloned();
        }
    }

    fn finish(&self) -> Outcome<()> {
        use backcord_iced_kit::i18n::{t, tr};
        let silent = self.changed
            && !matches!(
                self.role,
                Some(Role::Switch(_) | Role::Choice { .. } | Role::List { .. } | Role::Slider)
            );
        if let Some(label) = &self.label
            && !silent
        {
            let words = if let Some(role) = self.role {
                spoken(label, role)
            } else if label.is_empty() {
                tr("Text field").to_owned()
            } else {
                t(format!("{label}, text field"))
            };
            crate::desktop::desktop().tell_reader(&words, true);
        }
        Outcome::None
    }
}

/// `more` as another sentence of `words`.
pub(crate) fn after(words: &mut String, more: &str) {
    words.push_str(if words.ends_with(['.', '?', '!', ':']) {
        " "
    } else {
        ". "
    });
    words.push_str(more);
}

/// The longest line after a dialog's title that's said with it.
const LINE: usize = 300;

/// Reads what [`opened`] says off the topmost dialog.
#[derive(Default)]
struct Opened {
    name: Option<&'static str>,
    enter: bool,
    /// In a dialog, not past the window's content nor in a popup.
    open: bool,
    texts: Vec<String>,
    button: String,
}

impl Opened {
    fn words(&self) -> String {
        use backcord_iced_kit::i18n::t;
        let mut words = match (self.name, self.texts.first()) {
            (Some(name), _) => name.to_owned(),
            (None, Some(title)) => t(format!("{title}, dialog")),
            (None, None) => return String::new(),
        };
        if self.name.is_none()
            && let Some(line) = self.texts.get(1)
            && line.len() <= LINE
        {
            after(&mut words, line);
        }
        if self.enter && !self.button.is_empty() {
            let button = &self.button;
            after(&mut words, &t(format!("Enter: {button}")));
        }
        words
    }
}

impl Operation for Opened {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn container(&mut self, id: Option<&Id>, _: Rectangle) {
        let Some(id) = id else {
            return;
        };
        if *id == Id::new(DIMMED) {
            self.texts.clear();
            self.button.clear();
            self.open = true;
        } else if *id == Id::new(END) || *id == Id::new(POPUP) {
            self.open = false;
        }
    }

    fn text(&mut self, _: Option<&Id>, _: Rectangle, text: &str) {
        if self.open && self.texts.len() < 2 && !text.trim().is_empty() {
            self.texts.push(text.trim().to_owned());
        }
    }

    fn custom(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn std::any::Any) {
        if self.open
            && let Some(said) = state.downcast_ref::<Said>()
            && said.role == Role::Button
        {
            said.words.clone_into(&mut self.button);
        }
    }

    fn finish(&self) -> Outcome<()> {
        let words = self.words();
        if !words.is_empty() {
            crate::desktop::desktop().tell_reader(&words, true);
        }
        Outcome::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::{Point, Size};

    /// A field that has the keys or not.
    struct Typed(bool);

    impl operation::Focusable for Typed {
        fn is_focused(&self) -> bool {
            self.0
        }

        fn focus(&mut self) {
            self.0 = true;
        }

        fn unfocus(&mut self) {
            self.0 = false;
        }
    }

    fn at(y: f32) -> Rectangle {
        Rectangle::new(Point::new(0.0, y), Size::new(100.0, 20.0))
    }

    /// Meets the containers and fields of `window` in order.
    fn find(forward: bool, window: &[Result<bool, &'static str>]) -> Option<usize> {
        let mut find = Find::new(if forward { Way::Next } else { Way::Before });
        for met in window {
            match met {
                Ok(focused) => find.focusable(None, at(0.0), &mut Typed(*focused)),
                Err(id) => find.container(Some(&Id::new(id)), at(0.0)),
            }
        }
        find.target().map(|field| field.index)
    }

    /// Meets rows of the window's lists: each one's list, whether it's the
    /// open one, and whether it has the keys.
    fn row_target(way: Way, rows: &[(Listed, bool, bool)]) -> Option<usize> {
        let mut find = Find::new(way);
        for (list, selected, focused) in rows {
            let role = Role::Row {
                list: *list,
                selected: *selected,
            };
            let mut said = Said {
                words: String::new(),
                role,
                pressed: 0,
            };
            find.custom(None, at(0.0), &mut said);
            find.focusable(None, at(0.0), &mut Typed(*focused));
        }
        find.target().map(|field| field.index)
    }

    /// The Terminal theme's open server and the channel open in it are both
    /// open rows of one list.
    #[test]
    fn f6_enters_a_list_at_the_innermost_open_row() {
        let rows = [
            (Listed::Channels, true, false),
            (Listed::Channels, false, false),
            (Listed::Channels, true, false),
            (Listed::Channels, false, false),
        ];
        assert_eq!(row_target(Way::Row(Listed::Channels, None), &rows), Some(2));
    }

    #[test]
    fn f6_enters_a_list_at_the_open_row_and_arrows_stop_at_its_ends() {
        let rows = |focused: usize| {
            [
                (Listed::Servers, true, focused == 0),
                (Listed::Channels, false, focused == 1),
                (Listed::Channels, true, focused == 2),
                (Listed::Members, false, focused == 3),
            ]
        };
        let none = rows(9);
        let to = |list, step, rows: &[(Listed, bool, bool)]| row_target(Way::Row(list, step), rows);
        assert_eq!(to(Listed::Channels, None, &none), Some(2), "the open one");
        assert_eq!(to(Listed::Members, None, &none), Some(3), "the first");
        assert_eq!(to(Listed::Channels, Some(true), &rows(1)), Some(2));
        assert_eq!(to(Listed::Channels, Some(true), &rows(2)), None, "its end");
        assert_eq!(to(Listed::Channels, Some(false), &rows(2)), Some(1));
        assert_eq!(row_target(Way::Next, &none), None, "Tab passes them over");
    }

    #[test]
    fn f6_goes_round_the_parts_that_show() {
        let shown = |place| place != Place::List(Listed::Members);
        let after = |now, forward| after_place(now, forward, shown);
        let servers = Place::List(Listed::Servers);
        assert_eq!(after(Place::Composer, true), Place::Buttons);
        assert_eq!(after(Place::Buttons, true), servers);
        assert_eq!(after(servers, false), Place::Buttons);
        assert_eq!(after(Place::Buttons, false), Place::Composer);
        assert_eq!(after(Place::Composer, false), Place::Messages);
        assert_eq!(after_place(servers, true, |_| false), servers);
    }

    #[test]
    fn tab_stays_in_the_topmost_dialog() {
        // The composer, Settings with two fields, a dialog over it with
        // two, the title bar's.
        let window = |second: bool| {
            [
                Ok(false),
                Err(DIMMED),
                Ok(true),
                Ok(false),
                Err(DIMMED),
                Ok(!second),
                Ok(second),
                Err(END),
                Ok(false),
            ]
        };
        assert_eq!(find(true, &window(false)), Some(4));
        assert_eq!(find(true, &window(true)), Some(3), "round to the first");
        assert_eq!(find(false, &window(false)), Some(4), "round to the last");
    }

    #[test]
    fn a_field_is_named_by_the_label_over_it() {
        let named = |label: f32, field: f32| {
            let mut name = Name::default();
            name.text(None, at(label), "Email");
            name.focusable(None, at(field), &mut Typed(true));
            name.text(None, at(field + 30.0), "Password");
            name.label
        };
        assert_eq!(named(0.0, 28.0).as_deref(), Some("Email"));
        assert_eq!(named(28.0, 28.0).as_deref(), Some("Email"), "beside it");
        assert_eq!(named(0.0, 300.0).as_deref(), Some(""), "far from it");
    }

    /// Meets a control as `press` shows itself, with the keys on it or not.
    /// A panel's own window is met after the main one: gone among with the
    /// keys, passed over without them.
    #[test]
    fn a_window_without_the_keys_is_passed_over() {
        let met = |scope: &str| {
            let mut find = Find::new(Way::Next);
            find.container(Some(&Id::new(DIMMED)), at(0.0));
            find.focusable(None, at(0.0), &mut Typed(false));
            find.container(Some(&Id::new(END)), at(0.0));
            find.container(Some(&Id::from(scope.to_owned())), at(0.0));
            find.traverse(&mut |inside| {
                inside.focusable(None, at(0.0), &mut Typed(false));
                inside.container(Some(&Id::new(POPUP)), at(0.0));
                inside.focusable(None, at(0.0), &mut Typed(false));
            });
            (find.fields, find.target().map(|field| field.index))
        };
        assert_eq!(met(APART), (3, Some(0)), "counted, never gone to");
        assert_eq!(met(START), (3, Some(2)));
    }

    fn control(find: &mut Find, role: Role, focused: bool, pressed: u64) {
        let mut said = Said {
            words: "Go".into(),
            role,
            pressed,
        };
        find.custom(None, at(0.0), &mut said);
        find.focusable(None, at(0.0), &mut Typed(focused));
    }

    #[test]
    fn tab_comes_to_the_pages_once_and_the_arrows_go_through_them() {
        // A field, three pages with the second chosen, a switch.
        let goes = |way: Way, on: usize| {
            let mut find = Find::new(way);
            find.container(Some(&Id::new(DIMMED)), at(0.0));
            find.focusable(None, at(0.0), &mut Typed(on == 0));
            for page in 1..4 {
                let selected = page == 2;
                control(&mut find, Role::Page { selected }, on == page, 0);
            }
            control(&mut find, Role::Switch(true), on == 4, 0);
            find.target().map(|field| field.index)
        };
        assert_eq!(goes(Way::Next, 0), Some(2), "the chosen page");
        assert_eq!(goes(Way::Next, 1), Some(4), "past the pages");
        assert_eq!(goes(Way::Before, 4), Some(2));
        assert_eq!(goes(Way::Before, 2), Some(0));
        assert_eq!(goes(Way::Down, 2), Some(3));
        assert_eq!(goes(Way::Down, 3), Some(1), "round to the first");
        assert_eq!(goes(Way::Up, 1), Some(3), "round to the last");
        assert_eq!(goes(Way::Down, 4), None, "a switch isn't one of them");
    }

    /// In Settings F6 did nothing, so no ring showed; Tab alone went round.
    #[test]
    fn f6_goes_between_a_screens_pages_and_the_page() {
        // A search, three pages with the second chosen in a list that
        // scrolls, the header's Close, and the page's two switches.
        let goes = |on: usize| {
            let mut find = Find::new(Way::Part);
            let view = |index, y| View {
                index,
                bounds: Rectangle::new(Point::new(0.0, y), Size::new(100.0, 20.0)),
                content: Rectangle::new(Point::new(0.0, y), Size::new(100.0, 20.0)),
                offset: 0.0,
            };
            let met = |find: &mut Find, y, role, focused| {
                let mut said = Said {
                    words: "Go".into(),
                    role,
                    pressed: 0,
                };
                find.custom(None, at(y), &mut said);
                find.focusable(None, at(y), &mut Typed(focused));
            };
            find.container(Some(&Id::new(DIMMED)), at(0.0));
            find.focusable(None, at(0.0), &mut Typed(on == 0));
            find.views.push(view(0, 100.0));
            for page in 1..4 {
                let selected = page == 2;
                met(&mut find, 100.0, Role::Page { selected }, on == page);
            }
            met(&mut find, 200.0, Role::Button, on == 4);
            find.views.push(view(1, 300.0));
            met(&mut find, 300.0, Role::Switch(true), on == 5);
            met(&mut find, 300.0, Role::Switch(true), on == 6);
            find.target().map(|field| field.index)
        };
        assert_eq!(goes(9), Some(2), "none had the keys: the page open");
        assert_eq!(goes(0), Some(2));
        assert_eq!(goes(2), Some(5), "past the header");
        assert_eq!(goes(3), Some(5), "from any page of the list");
        assert_eq!(goes(6), Some(2), "and back");
        let mut plain = Find::new(Way::Part);
        plain.container(Some(&Id::new(DIMMED)), at(0.0));
        control(&mut plain, Role::Button, true, 0);
        assert_eq!(plain.target(), None, "a dialog with no pages");
    }

    #[test]
    fn the_windows_buttons_go_round_and_leave_a_dialogs_alone() {
        // A row, a button, the composer, two buttons, and a dialog's.
        let goes = |to: Option<bool>, on: usize| {
            let mut find = Find::new(Way::Button(to));
            let row = Role::Row {
                list: Listed::Servers,
                selected: true,
            };
            control(&mut find, row, on == 0, 0);
            control(&mut find, Role::Button, on == 1, 0);
            find.focusable(None, at(0.0), &mut Typed(false));
            control(&mut find, Role::Switch(true), on == 3, 0);
            control(&mut find, Role::Button, on == 4, 0);
            find.container(Some(&Id::new(DIMMED)), at(0.0));
            control(&mut find, Role::Button, false, 0);
            find.target().map(|field| field.index)
        };
        assert_eq!(goes(None, 9), Some(1), "the first");
        assert_eq!(goes(Some(true), 1), Some(3), "past the composer");
        assert_eq!(goes(Some(true), 4), Some(1), "round to the first");
        assert_eq!(goes(Some(false), 1), Some(4), "round to the last");
        let none = Find::new(Way::Button(Some(true)));
        assert_eq!(none.target(), None);
    }

    /// Meets a message with `controls` in it, whose container is `id`.
    fn message(find: &mut Find, id: &'static str, controls: &[bool]) {
        find.container(Some(&Id::new(id)), at(0.0));
        find.traverse(&mut |met| {
            // What it holds has containers of its own.
            met.container(None, at(0.0));
            met.traverse(&mut |met| {
                for focused in controls {
                    let mut said = Said {
                        words: "Go".into(),
                        role: Role::Link,
                        pressed: 0,
                    };
                    met.custom(None, at(0.0), &mut said);
                    met.focusable(None, at(0.0), &mut Typed(*focused));
                }
            });
        });
    }

    #[test]
    fn tab_goes_round_the_message_stepped_on_alone() {
        // A button, a message with two links, the one stepped on with two,
        // another button.
        let goes = |way: Way, on: usize| {
            let mut find = Find::new(way);
            control(&mut find, Role::Button, on == 0, 0);
            message(&mut find, MESSAGE, &[on == 1, on == 2]);
            message(&mut find, KEYED, &[on == 3, on == 4]);
            control(&mut find, Role::Button, on == 5, 0);
            find.target().map(|field| field.index)
        };
        assert_eq!(goes(Way::Message(true), 9), Some(3), "its first");
        assert_eq!(goes(Way::Message(false), 9), Some(4), "its last");
        assert_eq!(goes(Way::Message(true), 3), Some(4));
        assert_eq!(goes(Way::Message(true), 4), Some(3), "round to the first");
        assert_eq!(goes(Way::Button(Some(true)), 0), Some(5), "past them all");
        assert_eq!(goes(Way::Button(Some(true)), 5), Some(0));
    }

    #[test]
    fn home_and_end_go_to_a_lists_ends() {
        let rows = [
            (Listed::Servers, false, false),
            (Listed::Channels, false, false),
            (Listed::Channels, true, true),
            (Listed::Channels, false, false),
            (Listed::Members, false, false),
        ];
        let end = |last| row_target(Way::RowEnd(Listed::Channels, last), &rows);
        assert_eq!(end(false), Some(1));
        assert_eq!(end(true), Some(3));
    }

    #[test]
    fn escape_goes_back_to_the_very_control_that_was_pressed() {
        let home = |pressed: u64| {
            let mut find = Find::new(Way::Home(pressed));
            let row = Role::Row {
                list: Listed::Channels,
                selected: false,
            };
            control(&mut find, row, false, 3);
            control(&mut find, Role::Button, false, 5);
            find.container(Some(&Id::new(DIMMED)), at(0.0));
            control(&mut find, Role::Button, false, 0);
            find.target().map(|field| field.index)
        };
        assert_eq!(home(3), Some(0), "a row");
        assert_eq!(home(5), Some(1), "under a dialog too");
        assert_eq!(home(4), None, "gone, or the mouse was used");
        assert_eq!(home(0), None);
    }

    #[test]
    fn a_context_menu_takes_the_keys_from_the_button_under_it() {
        let mut find = Find::new(Way::Leave);
        find.container(Some(&Id::new(DIMMED)), at(0.0));
        control(&mut find, Role::Button, true, 1);
        find.container(Some(&Id::new(MENU)), at(0.0));
        assert!(find.left_under());
        assert_eq!(find.target(), None);
    }

    #[test]
    fn a_menu_opens_where_the_row_shows() {
        let list = |scrolled: f32| Where {
            views: vec![(
                Rectangle::new(Point::new(10.0, 50.0), Size::new(100.0, 200.0)),
                Rectangle::new(Point::new(10.0, 50.0), Size::new(100.0, 900.0)),
                Vector::new(0.0, scrolled),
            )],
            ..Where::default()
        };
        let row = Rectangle::new(Point::new(10.0, 350.0), Size::new(100.0, 30.0));
        let seen = |list: Where| list.seen(row, Role::Button);
        assert_eq!(seen(list(200.0)), Some(Point::new(60.0, 165.0)));
        assert_eq!(seen(list(0.0)), None, "scrolled away");
        assert_eq!(
            seen(Where::default()),
            Some(Point::new(60.0, 365.0)),
            "in no list"
        );
        assert_eq!(
            Where::default().seen(row, Role::Link),
            Some(Point::new(22.0, 365.0)),
            "a link is pressed by its start"
        );
    }

    #[test]
    fn an_open_list_begins_at_what_is_chosen() {
        let mut find = Find::new(Way::Down);
        find.container(Some(&Id::new(DIMMED)), at(0.0));
        control(&mut find, Role::List { open: true }, true, 0);
        find.container(Some(&Id::new(POPUP)), at(0.0));
        for row in 0..3 {
            control(&mut find, Role::Option { chosen: row == 1 }, false, 0);
        }
        assert_eq!(find.target().map(|field| field.index), Some(2));
        assert!(!find.left_under(), "its list opens from it");
    }

    #[test]
    fn a_control_under_a_new_dialog_lets_the_keys_go_and_has_them_after() {
        let mut find = Find::new(Way::Leave);
        find.container(Some(&Id::new(DIMMED)), at(0.0));
        control(&mut find, Role::Button, true, 1);
        assert!(!find.left_under(), "nothing is over it");
        find.container(Some(&Id::new(DIMMED)), at(0.0));
        control(&mut find, Role::Button, false, 0);
        assert!(find.left_under());

        let mut back = Find::new(Way::Back);
        back.container(Some(&Id::new(DIMMED)), at(0.0));
        control(&mut back, Role::Button, false, 1);
        control(&mut back, Role::Button, false, 4);
        control(&mut back, Role::Button, false, 0);
        assert_eq!(back.target().map(|field| field.index), Some(1));

        // Not while a control of the window's own has them.
        let mut held = Find::new(Way::Back);
        control(&mut held, Role::Button, true, 5);
        held.container(Some(&Id::new(DIMMED)), at(0.0));
        control(&mut held, Role::Button, false, 4);
        assert_eq!(held.target().map(|field| field.index), None);
    }

    #[test]
    fn a_dialog_that_opens_is_told_with_what_enter_does() {
        let mut opened = Opened {
            enter: true,
            ..Opened::default()
        };
        opened.text(None, at(0.0), "general");
        opened.container(Some(&Id::new(DIMMED)), at(0.0));
        for text in ["Leave server", "Sure?", "Cancel", "Leave"] {
            opened.text(None, at(0.0), text);
        }
        for words in ["Cancel", "Leave"] {
            let mut said = Said {
                words: words.into(),
                role: Role::Button,
                pressed: 0,
            };
            opened.custom(None, at(0.0), &mut said);
        }
        opened.container(Some(&Id::new(END)), at(0.0));
        opened.text(None, at(0.0), "BACKCORD");
        assert_eq!(opened.words(), "Leave server, dialog. Sure? Enter: Leave");
    }

    #[test]
    fn a_dialog_with_no_field_leaves_those_behind_it_alone() {
        assert_eq!(find(true, &[Err(DIMMED), Ok(true), Err(DIMMED)]), None);
        assert_eq!(find(true, &[Ok(true)]), None, "no dialog is open");
    }

    #[test]
    fn a_popups_fields_come_first_and_one_with_none_is_passed_over() {
        let dialog = [Err(DIMMED), Ok(true), Ok(false), Err(END), Err(POPUP)];
        assert_eq!(find(true, &dialog), Some(1));
        let palette = [Err(DIMMED), Ok(true), Err(END), Err(POPUP), Ok(false)];
        assert_eq!(find(true, &palette), Some(1));
    }
}
