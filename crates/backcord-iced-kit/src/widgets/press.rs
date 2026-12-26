//! The keyboard's hold on a control: a button, a switch, a row of choices
//! or a dropdown wrapped in [`Press`] is one of the places Tab goes among
//! (an operation's `focusable`), ringed while the keys are on it, and
//! pressed with Space or Enter; in a row of choices the arrows choose. Only
//! the keyboard gives it the keys: a press of the mouse anywhere takes
//! them, so the ring never follows the pointer.
//!
//! What it is, an operation meets just before its `focusable` as a
//! `custom` [`Said`], for the screen reader's words and for the window,
//! which moves the keys (`app/focus.rs`).

use std::cell::Cell;
use std::time::{Duration, Instant};

use iced::{
    Border, Color, Element, Point, Rectangle,
    advanced::{
        Shell, mouse, renderer,
        widget::{Operation, operation},
    },
    keyboard::{self, key::Named},
};

use super::{At, Hooks, Inner, Renderer, Wrap};
use crate::field;

/// How long after an Escape one of these took the window still leaves it
/// alone ([`took_escape`]).
const ESCAPE: Duration = Duration::from_millis(250);

/// How long a press asked for by key waits for the window's next frame.
const ASKED: Duration = Duration::from_secs(1);

/// What a control is, which says its words and its keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    /// On or off.
    Switch(bool),
    /// A row of choices as one: which is chosen, from 1, and of how many.
    Choice {
        at: usize,
        of: usize,
    },
    /// A dropdown's box.
    List {
        open: bool,
    },
    /// A row of an open dropdown.
    Option {
        chosen: bool,
    },
    /// A row of a screen's list of pages.
    Page {
        selected: bool,
    },
    /// A track the arrows move along.
    Slider,
    /// Words in a text that lead somewhere, or what opens a card where it's
    /// pressed: the window presses it where it is ([`ask_press`]).
    Link,
    /// A row of one of the window's own lists, which Tab passes over.
    Row {
        list: Listed,
        selected: bool,
    },
}

/// The window's own lists, which F6 goes among.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listed {
    Servers,
    Channels,
    Members,
}

impl Role {
    /// Whether the up and down arrows go to the next one like it, which the
    /// window does.
    pub fn arrows(self) -> bool {
        matches!(
            self,
            Role::List { open: true } | Role::Option { .. } | Role::Page { .. }
        )
    }
}

/// A control as an operation meets it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// Its label, empty for one that has none of its own.
    pub words: String,
    pub role: Role,
    /// When it was last pressed with a key: the greatest is the last one,
    /// 0 for never or since the mouse was used.
    pub pressed: u64,
}

thread_local! {
    /// The control with the keys: which taking of them it was, and what it
    /// is.
    static HELD: Cell<Option<(u64, Role)>> = const { Cell::new(None) };
    /// The presses made with a key, and whether one was since the window
    /// asked.
    static PRESSES: Cell<u64> = const { Cell::new(0) };
    static PRESSED: Cell<bool> = const { Cell::new(false) };
    /// The last Escape one took.
    static ESCAPED: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Where a key asked for a press, of which button, and when, until the
    /// window's next frame makes it.
    static ASKED_FOR: Cell<Option<(Instant, Point, mouse::Button)>> = const { Cell::new(None) };
    /// Whether the press going through the window is that key's.
    static BY_KEY: Cell<bool> = const { Cell::new(false) };
}

/// What the control with the keys is, none while a field has them or
/// nothing does.
pub fn held() -> Option<Role> {
    HELD.get()
        .filter(|(taken, _)| field::holds_keys(*taken))
        .map(|(_, role)| role)
}

/// Whether a control was pressed with a key since this was last asked.
pub fn take_pressed() -> bool {
    PRESSED.replace(false)
}

/// Something else took an Escape: the window leaves it alone too.
pub fn take_escape() {
    ESCAPED.set(Some(Instant::now()));
}

/// The number of the last press made with a key, which the control pressed
/// keeps ([`Said::pressed`]) until the mouse is used.
pub fn last_pressed() -> u64 {
    PRESSES.get()
}

/// A key asks for the context menu of the control with the keys, which is
/// `at` there in the window's content: its next frame presses the right
/// button there, so what opens a menu under the pointer opens it here too.
pub fn ask_menu(at: Point) {
    ASKED_FOR.set(Some((Instant::now(), at, mouse::Button::Right)));
}

/// A key follows the link with the keys, which is `at` there in the
/// window's content: its next frame presses it as the mouse would, so a card
/// it opens is placed as the pointer's is.
pub fn ask_press(at: Point) {
    ASKED_FOR.set(Some((Instant::now(), at, mouse::Button::Left)));
}

/// Where a press was asked for and of which button, once, unless it was too
/// long ago to be meant.
pub(super) fn press_asked() -> Option<(Point, mouse::Button)> {
    ASKED_FOR
        .take()
        .filter(|(when, ..)| when.elapsed() < ASKED)
        .map(|(_, at, button)| (at, button))
}

/// Sends a press of the mouse a key stands for: it takes the keys from
/// nothing, and counts as the key's own on the control that has them.
pub(super) fn by_key(send: impl FnOnce()) {
    BY_KEY.set(true);
    send();
    BY_KEY.set(false);
}

/// Whether the Escape just pressed closed a dropdown, and so closes nothing
/// else.
pub fn took_escape() -> bool {
    ESCAPED.take().is_some_and(|at| at.elapsed() < ESCAPE)
}

/// What the keys do to a control, and how it's ringed; [`Press::wrap`] puts
/// it round one.
#[must_use]
pub struct Press<M> {
    said: Said,
    /// What Space and Enter say.
    press: Option<M>,
    /// What the arrows say in a row of choices: the one before, the next.
    before: Option<M>,
    after: Option<M>,
    /// What Home and End say on a slider: its first value, its last.
    first: Option<M>,
    last: Option<M>,
    /// What Page Down and Page Up say on a slider: a longer step each way.
    down: Option<M>,
    up: Option<M>,
    /// What's said once the arrows let go of a slider.
    release: Option<M>,
    /// What Escape says while a list is open.
    close: Option<M>,
    ring: Color,
    radius: f32,
    gap: f32,
}

/// A control labelled `words`, ringed in `ring`, which Space and Enter
/// press; without a `message` the keys pass it over.
pub fn press<M: Clone>(
    words: impl Into<String>,
    role: Role,
    ring: Color,
    message: Option<M>,
) -> Press<M> {
    Press {
        said: Said {
            words: words.into(),
            role,
            pressed: 0,
        },
        press: message,
        before: None,
        after: None,
        first: None,
        last: None,
        down: None,
        up: None,
        release: None,
        close: None,
        ring,
        radius: 6.0,
        gap: 2.0,
    }
}

/// A plain button of iced's as one of the places Tab goes, which keys press
/// as its click does: named `words`, ringed in `ring` just inside its edge
/// with corners of `radius`.
pub fn key_button<'a, M: Clone + 'a>(
    words: impl Into<String>,
    ring: Color,
    radius: f32,
    message: Option<M>,
    button: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    press(words, Role::Button, ring, message)
        .round(radius, -1.0)
        .wrap(button)
}

/// A plain button that's a row of its own to tick or choose, as
/// [`key_button`]: its `role` says which, and whether it is.
pub fn key_row<'a, M: Clone + 'a>(
    words: impl Into<String>,
    role: Role,
    ring: Color,
    message: Option<M>,
    button: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    press(words, role, ring, message)
        .round(6.0, -1.0)
        .wrap(button)
}

/// How tall what a [`Click`] is round is at most for a line of words, which
/// is ringed from outside: inside, the ring would cross them.
const LINE: f32 = 24.0;

/// Anything pressed with the mouse (a plain button, a `mouse_area`) as one
/// of the places Tab goes: Space and Enter click it at its left edge, so the
/// keys do what the mouse does, whatever that is, and what the mouse does
/// stays as it was. A [`Role::Link`] is for what opens a card or a menu at
/// the pointer: the window presses it ([`ask_press`]), as it knows the place.
/// [`click`] puts it round one.
#[must_use]
pub struct Click {
    said: Said,
    ring: Color,
    radius: f32,
    on: bool,
}

/// `child` as one of the places Tab goes, named `words`, a `role` ringed in
/// `ring` with corners of `radius`; the keys pass it over unless `on`. For
/// one whose message is at hand, [`key_button`] is less.
pub fn click<'a, M: 'a>(
    words: impl Into<String>,
    role: Role,
    ring: Color,
    radius: f32,
    on: bool,
    child: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    let hooks = Click {
        said: Said {
            words: words.into(),
            role,
            pressed: 0,
        },
        ring,
        radius,
        on,
    };
    Wrap::new(child, hooks).into()
}

/// [`click`], said after what it's round, where a view would say `into`.
pub trait ByKeys<'a, M: 'a>: Into<Element<'a, M>> + Sized {
    /// A button named `words` to the keys too, ringed in `ring`.
    fn by_keys(self, words: impl Into<String>, ring: Color) -> Element<'a, M> {
        click(words, Role::Button, ring, 6.0, true, self)
    }

    /// A `role` named `words` to the keys too, unless not `on`: a tick's
    /// row, a tab.
    fn by_keys_as(
        self,
        words: impl Into<String>,
        role: Role,
        ring: Color,
        on: bool,
    ) -> Element<'a, M> {
        click(words, role, ring, 6.0, on, self)
    }
}

impl<'a, M: 'a, T: Into<Element<'a, M>>> ByKeys<'a, M> for T {}

impl<M> Hooks<M> for Click {
    type State = Keyed;

    fn reach(&mut self, state: &mut Keyed, bounds: Rectangle, operation: &mut dyn Operation) {
        if self.on {
            state.role = Some(self.said.role);
            self.said.pressed = state.pressed;
            operation.custom(None, bounds, &mut self.said);
            operation.focusable(None, bounds, state);
        }
    }

    fn update(
        &mut self,
        state: &mut Keyed,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        let focused = state.holds(self.said.role);
        if let iced::Event::Mouse(mouse::Event::ButtonPressed(_)) = event {
            state.mouse(shell);
        }
        if focused
            && self.on
            && !shell.is_event_captured()
            && let Some(repeat) = pressing(event)
            // What opens a card where it's pressed the window presses, once.
            && (repeat || self.said.role != Role::Link)
        {
            if !repeat {
                state.count();
                let edge = Point::new(at.bounds.x + 1.0, at.bounds.center_y());
                by_key(|| click_at(edge, shell, child));
            }
            shell.capture_event();
            return;
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &Keyed,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        use operation::Focusable as _;
        child(renderer);
        if self.on && state.is_focused() {
            let gap = if at.bounds.height < LINE { 1.0 } else { -1.0 };
            ring(renderer, at.bounds, self.ring, self.radius, gap);
        }
    }
}

/// Clicks `child` at the place `at`, as the mouse would. Each half goes in
/// a shell of its own: a button takes no release of a press taken already.
pub(super) fn click_at<M>(at: Point, shell: &mut Shell<'_, M>, child: &mut Inner<'_, '_, M>) {
    for half in [
        mouse::Event::ButtonPressed(mouse::Button::Left),
        mouse::Event::ButtonReleased(mouse::Button::Left),
    ] {
        let mut said = Vec::new();
        let mut inner = Shell::new(&mut said);
        let half = iced::Event::Mouse(half);
        child.send(&half, mouse::Cursor::Available(at), &mut inner);
        shell.merge(inner, |message| message);
    }
}

/// Whether `event` is Space or Enter pressed alone, and if so whether it's
/// the key held down going on.
fn pressing(event: &iced::Event) -> Option<bool> {
    match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(Named::Space | Named::Enter),
            modifiers,
            repeat,
            ..
        }) if modifiers.is_empty() => Some(*repeat),
        _ => None,
    }
}

/// The ring round what has the keys, `gap` out of its `bounds`, whose
/// corners are of `radius`.
pub(crate) fn ring(
    renderer: &mut Renderer,
    bounds: Rectangle,
    color: Color,
    radius: f32,
    gap: f32,
) {
    use iced::advanced::Renderer as _;
    let border = crate::high_contrast_focus::focused(Border {
        color,
        width: 2.0,
        radius: (radius + gap).max(0.0).into(),
    });
    // Its line begins past the gap, on the ground round the control, where
    // it tells apart from a button of its own colour.
    let out = if gap > 0.0 { gap + border.width } else { gap };
    renderer.fill_quad(
        renderer::Quad {
            bounds: bounds.expand(out),
            border,
            ..Default::default()
        },
        Color::TRANSPARENT,
    );
}

/// The keys' hold on the parts of one widget that draws them all itself: a
/// text's links, a colour pad's square and strip. Each is a place Tab goes,
/// as a control of its own is.
#[derive(Default)]
pub struct Parts {
    keys: Keyed,
    at: usize,
}

impl Parts {
    /// The part `at` as an operation meets it, named `words`. A focus
    /// operation follows most messages and walks each text in view, so the
    /// words are written in one buffer kept for them.
    pub fn reach(
        &mut self,
        at: usize,
        role: Role,
        words: &str,
        bounds: Rectangle,
        operation: &mut dyn Operation,
    ) {
        thread_local! {
            static WORDS: Cell<String> = const { Cell::new(String::new()) };
        }
        let mut kept = WORDS.take();
        kept.clear();
        kept.push_str(words);
        let mut said = Said {
            words: kept,
            role,
            pressed: if self.at == at { self.keys.pressed } else { 0 },
        };
        operation.custom(None, bounds, &mut said);
        WORDS.set(said.words);
        let mut part = OnePart {
            parts: self,
            at,
            role,
        };
        operation.focusable(None, bounds, &mut part);
    }

    /// The part with the keys, if one has them.
    pub fn held(&self) -> Option<usize> {
        use operation::Focusable as _;
        self.keys.is_focused().then_some(self.at)
    }

    /// The part with the keys as Space or Enter is pressed on it, and whether
    /// that's the key held down going on.
    pub fn pressing(&self, event: &iced::Event) -> Option<(usize, bool)> {
        let repeat = pressing(event)?;
        Some((self.held()?, repeat))
    }

    /// A press on the widget's window: the mouse's takes the keys, and one a
    /// key stands for counts as the part's with them.
    pub fn mouse<M>(&mut self, shell: &mut Shell<'_, M>) {
        self.keys.mouse(shell);
    }

    /// A key did something on the part with the keys.
    pub fn count(&mut self) {
        self.keys.count();
    }
}

/// One of [`Parts`], as an operation gives it the keys.
struct OnePart<'p> {
    parts: &'p mut Parts,
    at: usize,
    role: Role,
}

impl operation::Focusable for OnePart<'_> {
    fn is_focused(&self) -> bool {
        self.parts.held() == Some(self.at)
    }

    fn focus(&mut self) {
        if !self.is_focused() {
            self.parts.keys.pressed = 0;
        }
        self.parts.at = self.at;
        self.parts.keys.role = Some(self.role);
        self.parts.keys.focus();
    }

    fn unfocus(&mut self) {
        if self.parts.at == self.at {
            self.parts.keys.unfocus();
        }
    }
}

impl<M: Clone> Press<M> {
    /// What's said once the arrow that moved a slider is let go of, as when
    /// the mouse lets go: by the view made with where it is then, as the
    /// message may say it.
    pub fn releases(mut self, release: Option<M>) -> Self {
        self.release = release;
        self
    }

    /// The choices either side of the chosen one, which the arrows choose.
    pub fn choices(mut self, before: Option<M>, after: Option<M>) -> Self {
        self.before = before;
        self.after = after;
        self
    }

    /// A slider's first and last values, which Home and End go to.
    pub fn ends(mut self, first: Option<M>, last: Option<M>) -> Self {
        self.first = first;
        self.last = last;
        self
    }

    /// A slider's longer steps, which Page Down and Page Up take.
    pub fn leaps(mut self, down: Option<M>, up: Option<M>) -> Self {
        self.down = down;
        self.up = up;
        self
    }

    /// What Escape says while its list is open.
    pub fn closes(mut self, close: Option<M>) -> Self {
        self.close = close;
        self
    }

    /// Its ring's corners, those of what it's round, and how far out of it
    /// the ring is: less than nothing for inside, where a list cuts off
    /// what's outside its rows.
    pub fn round(mut self, radius: f32, gap: f32) -> Self {
        self.radius = radius;
        self.gap = gap;
        self
    }

    pub fn wrap<'a>(self, control: impl Into<Element<'a, M>>) -> Element<'a, M>
    where
        M: 'a,
    {
        Wrap::new(control, self).into()
    }

    fn usable(&self) -> bool {
        self.press.is_some() || self.before.is_some() || self.after.is_some()
    }

    /// What `named` does here: nothing it knows, or a key it takes, with
    /// what it says.
    fn key(&self, named: Named) -> Option<Option<&M>> {
        match (named, self.said.role) {
            (Named::ArrowLeft | Named::ArrowUp, Role::Choice { .. }) => Some(self.before.as_ref()),
            (Named::ArrowRight | Named::ArrowDown, Role::Choice { .. }) => {
                Some(self.after.as_ref())
            }
            (Named::ArrowLeft | Named::ArrowDown, Role::Slider) => Some(self.before.as_ref()),
            (Named::ArrowRight | Named::ArrowUp, Role::Slider) => Some(self.after.as_ref()),
            (Named::Home, Role::Slider) => Some(self.first.as_ref()),
            (Named::End, Role::Slider) => Some(self.last.as_ref()),
            (Named::PageDown, Role::Slider) => Some(self.down.as_ref()),
            (Named::PageUp, Role::Slider) => Some(self.up.as_ref()),
            (Named::ArrowUp | Named::ArrowDown, Role::List { open: false })
            | (Named::Space | Named::Enter, _) => self.press.as_ref().map(Some),
            (Named::Escape, _) => self.close.as_ref().map(Some),
            _ => None,
        }
    }
}

/// Whether the keys are on it, and what it was then.
#[derive(Default)]
pub struct Keyed {
    taken: Option<u64>,
    role: Option<Role>,
    pressed: u64,
    /// Whether its list was open as the last event came.
    open: bool,
    /// An arrow moved the slider, which its release isn't told of yet, and
    /// whether it was let go of since.
    moved: bool,
    let_go: bool,
}

impl Keyed {
    /// Whether it has the keys, as a `role` it may have become since.
    fn holds(&mut self, role: Role) -> bool {
        use operation::Focusable as _;
        self.role = Some(role);
        let focused = self.is_focused();
        if focused && let Some(taken) = self.taken {
            HELD.set(Some((taken, role)));
        }
        focused
    }

    /// A key pressed it.
    fn count(&mut self) {
        PRESSES.set(PRESSES.get() + 1);
        self.pressed = PRESSES.get();
        PRESSED.set(true);
    }

    /// A press of the mouse anywhere, or one a key stands for.
    fn mouse<M>(&mut self, shell: &mut Shell<'_, M>) {
        use operation::Focusable as _;
        // Asked for by key: the control it's for keeps the keys, and has
        // them again once what it opens closes.
        if BY_KEY.get() {
            if self.is_focused() {
                self.count();
            }
            return;
        }
        self.pressed = 0;
        // Whichever has them lets them go, also one the press never reaches,
        // as the box under an open list.
        if held().is_some() {
            HELD.set(None);
            field::take_keys();
            shell.request_redraw();
        }
    }
}

impl operation::Focusable for Keyed {
    fn is_focused(&self) -> bool {
        self.taken.is_some_and(field::holds_keys)
    }

    fn focus(&mut self) {
        let taken = field::take_keys();
        self.taken = Some(taken);
        HELD.set(self.role.map(|role| (taken, role)));
    }

    fn unfocus(&mut self) {
        self.taken = None;
    }
}

impl<M: Clone> Hooks<M> for Press<M> {
    type State = Keyed;

    fn reach(&mut self, state: &mut Keyed, bounds: Rectangle, operation: &mut dyn Operation) {
        if self.usable() {
            state.role = Some(self.said.role);
            self.said.pressed = state.pressed;
            operation.custom(None, bounds, &mut self.said);
            operation.focusable(None, bounds, state);
        }
    }

    fn update(
        &mut self,
        state: &mut Keyed,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        use operation::Focusable as _;
        let role = self.said.role;
        // Its list closed as something in it had the keys, a row chosen with
        // one or a colour's pad: they come back to its box.
        let open = role == Role::List { open: true };
        if state.open && !open && held().is_some() {
            state.role = Some(role);
            state.focus();
            shell.request_redraw();
        }
        state.open = open;
        let focused = state.holds(role);
        if state.moved {
            match event {
                iced::Event::Keyboard(keyboard::Event::KeyReleased { .. })
                | iced::Event::Mouse(mouse::Event::ButtonPressed(_))
                | iced::Event::Window(iced::window::Event::Unfocused) => {
                    state.let_go = true;
                    shell.request_redraw();
                }
                // The next frame's view has where the slider is now.
                iced::Event::Window(iced::window::Event::RedrawRequested(_)) if state.let_go => {
                    state.moved = false;
                    state.let_go = false;
                    if let Some(release) = &self.release {
                        shell.publish(release.clone());
                    }
                }
                _ => {}
            }
        }
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(_)) => state.mouse(shell),
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(named),
                modifiers,
                repeat,
                ..
            }) if (focused
                // A list's own rows close it themselves; what else is in it
                // leaves its Escape to the box.
                || (open && *named == Named::Escape && held().is_some()))
                && self.usable()
                && modifiers.is_empty()
                && !shell.is_event_captured() =>
            {
                if let Some(message) = self.key(*named) {
                    let arrow = matches!(role, Role::Choice { .. } | Role::Slider)
                        && !matches!(named, Named::Space | Named::Enter);
                    // Held down, only the arrows go on.
                    if let Some(message) = message
                        && (arrow || !repeat)
                    {
                        if *named == Named::Escape {
                            ESCAPED.set(Some(Instant::now()));
                        } else {
                            state.count();
                        }
                        shell.publish(message.clone());
                        state.moved = arrow && self.release.is_some();
                        state.let_go = false;
                    }
                    shell.capture_event();
                    return;
                }
            }
            _ => {}
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &Keyed,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        use operation::Focusable as _;
        child(renderer);
        if self.usable() && state.is_focused() {
            ring(renderer, at.bounds, self.ring, self.radius, self.gap);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    enum Message {
        Clicked,
        Chosen(usize),
        Closed,
    }

    fn one() -> Press<Message> {
        press("Go", Role::Button, Color::WHITE, Some(Message::Clicked))
    }

    #[test]
    fn each_kind_knows_its_own_keys() {
        let button = one();
        assert_eq!(button.key(Named::Space), Some(Some(&Message::Clicked)));
        assert_eq!(button.key(Named::Enter), Some(Some(&Message::Clicked)));
        assert_eq!(button.key(Named::Tab), None, "the window's");
        assert_eq!(button.key(Named::Escape), None, "the window's");
        assert_eq!(button.key(Named::ArrowDown), None);
        let choice = press("Dark", Role::Choice { at: 1, of: 2 }, Color::WHITE, None)
            .choices(None, Some(Message::Chosen(1)));
        assert_eq!(
            choice.key(Named::ArrowRight),
            Some(Some(&Message::Chosen(1)))
        );
        assert_eq!(choice.key(Named::ArrowLeft), Some(None), "taken, for none");
        assert_eq!(choice.key(Named::Enter), None, "the dialog's");
        let open = press(
            "Dark",
            Role::List { open: true },
            Color::WHITE,
            Some(Message::Closed),
        )
        .closes(Some(Message::Closed));
        assert_eq!(open.key(Named::Escape), Some(Some(&Message::Closed)));
        assert_eq!(open.key(Named::ArrowDown), None, "the window goes in it");
        let slider = press("Volume, 5%", Role::Slider, Color::WHITE, None)
            .choices(Some(Message::Chosen(0)), None)
            .ends(Some(Message::Chosen(0)), None);
        assert_eq!(slider.key(Named::Home), Some(Some(&Message::Chosen(0))));
        assert_eq!(slider.key(Named::End), Some(None), "there already");
        for down in [Named::ArrowLeft, Named::ArrowDown] {
            assert_eq!(slider.key(down), Some(Some(&Message::Chosen(0))));
        }
        assert_eq!(slider.key(Named::ArrowUp), Some(None), "at its end");
        let slider = slider.leaps(Some(Message::Chosen(2)), None);
        assert_eq!(slider.key(Named::PageDown), Some(Some(&Message::Chosen(2))));
        assert_eq!(slider.key(Named::PageUp), Some(None), "at its end");
        assert_eq!(slider.key(Named::Enter), None, "the dialog's");
        let row = press(
            "general",
            Role::Row {
                list: Listed::Channels,
                selected: true,
            },
            Color::WHITE,
            Some(Message::Clicked),
        );
        assert_eq!(row.key(Named::Enter), Some(Some(&Message::Clicked)));
        assert_eq!(row.key(Named::ArrowDown), None, "the window's");
    }

    #[test]
    fn a_field_that_takes_the_keys_leaves_it_without() {
        use operation::Focusable as _;
        let mut state = Keyed {
            role: Some(Role::Button),
            ..Keyed::default()
        };
        state.focus();
        assert!(state.is_focused());
        assert_eq!(held(), Some(Role::Button));
        field::take_keys();
        assert!(!state.is_focused());
        assert_eq!(held(), None);
    }

    #[test]
    fn a_menu_asked_for_by_key_opens_once() {
        ask_menu(Point::new(3.0, 4.0));
        let place = Point::new(3.0, 4.0);
        assert_eq!(press_asked(), Some((place, mouse::Button::Right)));
        assert_eq!(press_asked(), None);
        ask_press(place);
        assert_eq!(press_asked(), Some((place, mouse::Button::Left)));
        assert!(!BY_KEY.get());
        by_key(|| assert!(BY_KEY.get()));
        assert!(!BY_KEY.get());
    }

    /// What `events` say to a [`click`] round a button, once the keys are
    /// on it; and whether Tab met it.
    fn told(on: bool, events: &[iced::Event], cursor: mouse::Cursor) -> (Vec<Message>, bool) {
        use iced::widget::{Space, button};
        use iced_runtime::user_interface::{Cache, UserInterface};

        /// Gives what it meets the keys.
        struct Take(bool);

        impl Operation for Take {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }

            fn focusable(
                &mut self,
                _: Option<&iced::advanced::widget::Id>,
                _: Rectangle,
                state: &mut dyn operation::Focusable,
            ) {
                self.0 = true;
                state.focus();
            }
        }

        let face = button(Space::new().width(40).height(20))
            .padding(0)
            .on_press(Message::Clicked);
        let face: Element<'_, Message> = click("Go", Role::Button, Color::WHITE, 6.0, on, face);
        let mut renderer = iced::futures::executor::block_on(
            <iced::Renderer as iced::advanced::renderer::Headless>::new(
                iced::Font::DEFAULT,
                iced::Pixels(16.0),
                None,
            ),
        )
        .expect("a renderer");
        let mut ui = UserInterface::build(
            face,
            iced::Size::new(100.0, 60.0),
            Cache::default(),
            &mut renderer,
        );
        let mut take = Take(false);
        ui.operate(&renderer, &mut take);
        let mut messages = Vec::new();
        let _ = ui.update(
            events,
            cursor,
            &mut renderer,
            &mut iced::advanced::clipboard::Null,
            &mut messages,
        );
        (messages, take.0)
    }

    fn key_pressed(named: Named, repeat: bool) -> iced::Event {
        let key = keyboard::Key::Named(named);
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::default(),
            repeat,
            text: None,
        })
    }

    /// A plain button wrapped for the keys says its own message, once for
    /// each press of Enter or Space, and answers the mouse as it did.
    #[test]
    fn a_plain_button_is_pressed_by_the_keys_and_the_mouse_alike() {
        for named in [Named::Enter, Named::Space] {
            let held_down = [key_pressed(named, false), key_pressed(named, true)];
            let (said, met) = told(true, &held_down, mouse::Cursor::Unavailable);
            assert!(met, "Tab goes to it");
            assert_eq!(said, [Message::Clicked], "{named:?}");
        }
        let other = [key_pressed(Named::ArrowDown, false)];
        let (said, _) = told(true, &other, mouse::Cursor::Unavailable);
        assert!(said.is_empty(), "the window's");
        let button = |event| iced::Event::Mouse(event);
        let clicked = [
            button(mouse::Event::ButtonPressed(mouse::Button::Left)),
            button(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ];
        let over = mouse::Cursor::Available(Point::new(10.0, 10.0));
        assert_eq!(told(true, &clicked, over).0, [Message::Clicked]);
        let (said, met) = told(false, &clicked, over);
        assert!(!met, "turned off, Tab passes it over");
        assert_eq!(said, [Message::Clicked], "the mouse as ever");
    }

    #[test]
    fn an_escape_taken_counts_once() {
        ESCAPED.set(Some(Instant::now()));
        assert!(took_escape());
        assert!(!took_escape());
    }
}
