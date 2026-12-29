//! The form kit: what Settings' pages, and the editors and server settings
//! after them, are built of. A page is a column of groups ([`page`]); a
//! group is a [`heading`], a control and a [`note`] under it ([`group`]).
//! The controls: a [`Switch`] (a label, what it does, and the toggle at its
//! end, or a lock with why), a row of choices (`controls::choices`), a
//! [`Dropdown`], a slider (`controls::Slider`), a text field ([`field`]), a
//! key's [`capture`], a [`readout`] of a value set elsewhere, and a
//! colour's row ([`colour_row`]). Every colour is the theme's and every
//! size one of the constants here.

use crate::widgets::scroll_view;
use std::borrow::Cow;

use iced::{
    Alignment, Border, Color, Element, Length, Task,
    widget::{Space, button, column, container, row, text, text_input},
};

use crate::look::Look;
use crate::{
    controls::{self, INPUT_EDGE, INPUT_RADIUS, lights},
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    icons::Icon,
    popover::{Popover, Side, Width},
    style::rounded,
    theme::Theme,
    widgets::press::{Role, press},
};

/// A page's column: at most this wide, centred in the room there is with at
/// least [`PAGE_SIDE`] each side, [`PAGE_TOP`] above its title.
pub const COLUMN: f32 = 696.0;
pub const PAGE_SIDE: f32 = 24.0;
pub const PAGE_TOP: f32 = 64.0;
pub const PAGE_BOTTOM: f32 = 56.0;
/// Between a page's groups, and between the parts of a group.
pub const GAP: f32 = 16.0;
pub const TIGHT: f32 = 8.0;
/// A switch's toggle and the knob in it.
pub const TOGGLE_WIDTH: f32 = 48.0;
pub const TOGGLE_HEIGHT: f32 = 24.0;
pub const KNOB: f32 = 18.0;
/// A box's height: a readout, a key's capture; and a dropdown's.
pub const BOX: f32 = 36.0;
pub const DROPDOWN: f32 = 40.0;
/// An option's row in a dropdown's list, and its mark.
const OPTION: f32 = 40.0;
const MARK: u32 = 20;
/// A dropdown's list at its tallest.
const LIST: f32 = 320.0;

/// A name laid out while [`listing`] runs: a title's, a heading's, a
/// setting's, or a button's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub words: String,
    /// What a switch says of itself under its label, for Settings' Help.
    pub about: Option<Box<str>>,
    pub button: bool,
}

/// A switch laid out while [`listing_switches`] runs: its label, whether
/// it's on, and the message its click sends, whatever its type.
pub struct Flip {
    pub words: String,
    pub on: bool,
    pub message: Box<dyn std::any::Any>,
}

/// What [`listing`] gathers, and whether it asked for everything.
struct Listing {
    all: bool,
    names: Vec<Named>,
    flips: Vec<Flip>,
}

thread_local! {
    /// The names being gathered while [`listing`] runs; none otherwise.
    static NAMES: std::cell::RefCell<Option<Listing>> = const { std::cell::RefCell::new(None) };
}

/// The names of the settings, headings and buttons `lay_out` lays out, in
/// their order: Settings' search is made of what its pages really have, so
/// a setting added to one is found with nothing else to write. `all` asks
/// the pages for their advanced settings too ([`listing_all`]).
pub fn listing(all: bool, lay_out: impl FnOnce()) -> Vec<Named> {
    listing_switches(all, lay_out).0
}

/// [`listing`], with the switches that can be flipped now beside the names.
pub fn listing_switches(all: bool, lay_out: impl FnOnce()) -> (Vec<Named>, Vec<Flip>) {
    NAMES.set(Some(Listing {
        all,
        names: Vec::new(),
        flips: Vec::new(),
    }));
    lay_out();
    NAMES
        .take()
        .map(|listing| (listing.names, listing.flips))
        .unwrap_or_default()
}

/// Whether a page is laid out only for its names, to be dropped unseen: no
/// picture is scaled, drawn or played for it, nor an icon.
pub fn is_listing() -> bool {
    NAMES.with_borrow(Option::is_some)
}

/// Whether a page laid out for its names gives its advanced ones too.
pub fn listing_all() -> bool {
    NAMES.with_borrow(|names| names.as_ref().is_some_and(|listing| listing.all))
}

fn gather(words: &str, about: Option<&str>, button: bool) {
    NAMES.with_borrow_mut(|names| {
        if let Some(listing) = names {
            listing.names.push(Named {
                words: words.to_owned(),
                about: about.map(Into::into),
                button,
            });
        }
    });
}

/// Gathers what a switch's click sends for [`listing_switches`].
fn gather_flip<M: Clone + 'static>(words: &str, on: bool, message: &M) {
    NAMES.with_borrow_mut(|names| {
        if let Some(listing) = names {
            listing.flips.push(Flip {
                words: words.to_owned(),
                on,
                message: Box::new(message.clone()),
            });
        }
    });
}

/// Gathers a setting's or a heading's name for [`listing`]: the kit's own
/// do it themselves, a control drawn by hand says its own.
pub fn note_name(words: &str) {
    gather(words, None, false);
}

/// [`note_name`] for a button's.
pub fn note_button(words: &str) {
    gather(words, None, true);
}

/// A page's title: 24 px bold.
pub fn title<'a, M: Clone + 'a>(
    theme: &Theme,
    label: impl text::IntoFragment<'a>,
) -> Element<'a, M> {
    let label = label.into_fragment();
    note_name(&label);
    text(label).size(24).font(BOLD).color(theme.text).into()
}

/// The title of a server settings page, as Discord's: 20 px semibold.
pub fn headline<'a, M: Clone + 'a>(
    theme: &Theme,
    label: impl text::IntoFragment<'a>,
) -> Element<'a, M> {
    text(label).size(20).font(SEMIBOLD).color(theme.text).into()
}

/// A field's or a group's name on those pages: 16 px medium.
pub fn label<'a, M: Clone + 'a>(
    theme: &Theme,
    label: impl text::IntoFragment<'a>,
) -> Element<'a, M> {
    text(label).size(16).font(MEDIUM).color(theme.text).into()
}

/// `parts` down a page, `gap` from the lines between them.
pub fn divided<'a, M: Clone + 'a>(
    theme: &Theme,
    gap: f32,
    parts: impl IntoIterator<Item = Element<'a, M>>,
) -> Element<'a, M> {
    let mut page = column![].spacing(gap).width(Length::Fill);
    for (index, part) in parts.into_iter().enumerate() {
        page = page.push((index > 0).then(|| rule(theme))).push(part);
    }
    page.into()
}

/// A group's heading: 12 px bold capitals in the muted ink.
pub fn heading<'a, M: Clone + 'a>(
    theme: &Theme,
    label: impl text::IntoFragment<'a>,
) -> Element<'a, M> {
    let label = label.into_fragment();
    note_name(&label);
    text(label)
        .size(12)
        .font(BOLD)
        .color(theme.muted)
        .wrapping(text::Wrapping::WordOrGlyph)
        .into()
}

/// What a control does, under it: 13 px in the muted ink, wrapped.
pub fn note<'a, M: Clone + 'a>(
    theme: &Theme,
    words: impl text::IntoFragment<'a>,
) -> Element<'a, M> {
    note_in(words, theme.muted)
}

/// A [`note`] in another ink: an error's, the accent's.
pub fn note_in<'a, M: Clone + 'a>(
    words: impl text::IntoFragment<'a>,
    ink: Color,
) -> Element<'a, M> {
    text(words).size(14).color(ink).width(Length::Fill).into()
}

/// What a list or a card shows while it loads: `words` that say so, over
/// the shapes of a few rows to come (`widgets::skeleton`).
pub fn coming<'a, M: Clone + 'a>(
    theme: &Theme,
    words: impl text::IntoFragment<'a>,
) -> Element<'a, M> {
    let mut rows = column![note(theme, words)].spacing(12).width(Length::Fill);
    for line in [180.0, 130.0, 210.0, 150.0] {
        rows = rows.push(
            crate::widgets::skeleton::face_row(
                theme,
                36.0,
                8.0,
                &[(line, 12.0), (line * 0.6, 10.0)],
            )
            .spacing(12)
            .align_y(Alignment::Center),
        );
    }
    rows.into()
}

/// What went wrong, on a form or a dialog: 14 px in the danger's ink.
pub fn error<'a>(theme: &Theme, words: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(words).size(14).color(theme.danger_text)
}

/// The line between a page's parts.
pub fn rule<'a, M: Clone + 'a>(theme: &Theme) -> Element<'a, M> {
    controls::bar(theme.line, Length::Fill, 1).into()
}

/// A group: its parts [`TIGHT`] apart.
pub fn group<'a, M: Clone + 'a>(parts: impl IntoIterator<Item = Element<'a, M>>) -> Element<'a, M> {
    column(parts).spacing(TIGHT).width(Length::Fill).into()
}

/// A page: its title and groups [`GAP`] apart.
pub fn page<'a, M: Clone + 'a>(parts: impl IntoIterator<Item = Element<'a, M>>) -> Element<'a, M> {
    column(parts).spacing(GAP).width(Length::Fill).into()
}

/// A row of buttons and the like, `TIGHT` apart, from the start; those
/// that don't fit go on under it.
pub fn buttons<'a, M: Clone + 'a>(
    parts: impl IntoIterator<Item = Element<'a, M>>,
) -> Element<'a, M> {
    row(parts)
        .spacing(TIGHT)
        .align_y(Alignment::Center)
        .wrap()
        .into()
}

/// Something beside a thing that stretches: a label and its button, the
/// button under the label where the label would have no room beside it.
pub fn beside<'a, M: Clone + 'a>(
    stretched: impl Into<Element<'a, M>>,
    end: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    crate::widgets::beside::beside(container(stretched).width(Length::Fill), end).into()
}

/// Two columns that take half the width each, whatever is in them, as
/// Voice's devices sit.
pub fn halves<'a, M: Clone + 'a>(
    left: impl Into<Element<'a, M>>,
    right: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    row![
        container(left).width(Length::FillPortion(1)),
        container(right).width(Length::FillPortion(1))
    ]
    .spacing(GAP)
    .into()
}

/// A switch: its label (15 px) with what it does under it, and the toggle
/// at the row's end. A click anywhere on the row flips it. Without a
/// message it can't change, greyed, with a lock after its label saying why
/// (`locked`).
pub struct Switch<'a, M> {
    label: Cow<'a, str>,
    description: Option<Cow<'a, str>>,
    on: bool,
    message: Option<M>,
    locked: Option<&'a str>,
    fresh: bool,
}

/// The small NEW that follows a new setting's name: the accent's pill, 16
/// px tall.
pub fn new_tag<'a, M: Clone + 'a>(theme: &crate::theme::Theme) -> Element<'a, M> {
    let accent = theme.accent;
    container(
        text(crate::i18n::tr("NEW"))
            .size(10)
            .font(crate::fonts::BOLD)
            .color(theme.accent_ink()),
    )
    .padding([0, 5])
    .height(16)
    .align_y(Alignment::Center)
    .style(move |_| crate::style::rounded(accent, 4))
    .into()
}

/// A [`Switch`] showing `on`, sending `message` when flipped.
pub fn switch<'a, M: Clone + 'a>(
    label: impl Into<Cow<'a, str>>,
    on: bool,
    message: Option<M>,
) -> Switch<'a, M> {
    Switch {
        label: label.into(),
        description: None,
        on,
        message,
        locked: None,
        fresh: false,
    }
}

impl<'a, M: Clone + 'static> Switch<'a, M> {
    pub fn description(mut self, words: impl Into<Cow<'a, str>>) -> Self {
        let words = words.into();
        self.description = (!words.is_empty()).then_some(words);
        self
    }

    /// A NEW tag after its label, while the setting is new to this person
    /// (`backcord_core::new_tags`).
    pub fn fresh(mut self, fresh: bool) -> Self {
        self.fresh = fresh;
        self
    }

    /// Why it can't change, in a tooltip on the lock after its label.
    pub fn locked(mut self, why: &'a str) -> Self {
        self.locked = Some(why);
        self
    }

    pub fn view(self, look: Look<'_>) -> Element<'a, M> {
        gather(&self.label, self.description.as_deref(), false);
        if let Some(message) = &self.message {
            gather_flip(&self.label, self.on, message);
        }
        let theme = look.theme;
        let enabled = self.message.is_some();
        let key = {
            use std::hash::{Hash as _, Hasher as _};
            let mut hasher = std::hash::DefaultHasher::new();
            self.label.hash(&mut hasher);
            hasher.finish()
        };
        let keys = press(
            self.label.to_string(),
            Role::Switch(self.on),
            theme.text,
            self.message.clone(),
        )
        .round(4.0, 3.0);
        let mut label =
            row![
                text(self.label)
                    .size(16)
                    .color(if enabled { theme.text } else { theme.muted })
            ]
            .push(self.fresh.then(|| new_tag(theme)))
            .spacing(6)
            .align_y(Alignment::Center);
        if let (false, Some(why)) = (enabled, self.locked) {
            label = label.push(iced::widget::tooltip(
                look.glyph(Icon::Lock, 14, theme.muted),
                controls::tip(theme, why),
                iced::widget::tooltip::Position::Top,
            ));
        }
        // What follows a label that takes the whole row goes under it.
        let line = row![
            container(label.wrap()).width(Length::Fill),
            toggle_of(theme, self.on, self.message.clone(), key)
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let face = button(line)
            .padding(0)
            .width(Length::Fill)
            .on_press_maybe(self.message)
            .style(|_, _| button::Style::default());
        let face = keys.wrap(face);
        match self.description {
            Some(words) => column![face, note(theme, words)]
                .spacing(4)
                .width(Length::Fill)
                .into(),
            None => face,
        }
    }
}

/// A permission's three choices in a channel, as Discord's: deny it, leave
/// it to the roles, or allow it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tri {
    Deny,
    Pass,
    Allow,
}

/// The tri-state's size.
pub const TRI_WIDTH: f32 = 108.0;
pub const TRI_HEIGHT: f32 = 28.0;
const TRI_GLYPH: u32 = 16;

/// Discord's three buttons for a permission: X, a slash and a tick in a
/// box outlined in the line's colour, the chosen one filled (red, faint,
/// green) with a white mark. Without `on` it can't change, its marks faint.
pub fn tri_state<'a, M: Clone + 'a>(
    look: Look<'_>,
    state: Tri,
    on: Option<&(dyn Fn(Tri) -> M + 'a)>,
) -> Element<'a, M> {
    let theme = look.theme;
    let enabled = on.is_some();
    let mut choices = row![];
    for (choice, icon, fill) in [
        (Tri::Deny, Icon::X, theme.danger),
        (Tri::Pass, Icon::Slash, theme.faint),
        (Tri::Allow, Icon::Check, crate::style::good(theme)),
    ] {
        let chosen = choice == state;
        let ink = if chosen {
            Color::WHITE
        } else if enabled {
            theme.secondary
        } else {
            theme.faint
        };
        let hover = theme.hover;
        choices = choices.push(
            button(look.glyph(icon, TRI_GLYPH, ink).boxed(Length::Fill))
                .padding(0)
                .width(Length::Fill)
                .height(Length::Fill)
                .on_press_maybe(on.map(|on| on(choice)))
                .style(move |_, status| button::Style {
                    background: if chosen {
                        Some(fill.into())
                    } else if enabled && lights(status) {
                        Some(hover.into())
                    } else {
                        None
                    },
                    border: Border::default().rounded(5),
                    ..Default::default()
                }),
        );
    }
    let line = theme.line;
    let face = container(choices)
        .padding(1)
        .width(TRI_WIDTH)
        .height(TRI_HEIGHT)
        .style(move |_| container::Style {
            border: crate::style::edge(line, 6.0),
            ..Default::default()
        });
    let (words, at, before, after) = match state {
        Tri::Deny => (crate::i18n::tr("Deny"), 1, None, Some(Tri::Pass)),
        Tri::Pass => (
            crate::i18n::tr("Neutral"),
            2,
            Some(Tri::Deny),
            Some(Tri::Allow),
        ),
        Tri::Allow => (crate::i18n::tr("Allow"), 3, Some(Tri::Pass), None),
    };
    let choose = |to: Option<Tri>| on.and_then(|on| to.map(on));
    press(words, Role::Choice { at, of: 3 }, theme.text, None)
        .choices(choose(before), choose(after))
        .round(6.0, 1.0)
        .wrap(face)
}

/// A permission's line: its title (with a lock saying why while `locked`
/// says so) and its [`tri_state`] on one line, what it does under them,
/// and a rule.
pub fn tri_line<'a, M: Clone + 'a>(
    look: Look<'_>,
    title: &'a str,
    description: &'a str,
    state: Tri,
    locked: Option<&'a str>,
    on: Option<&(dyn Fn(Tri) -> M + 'a)>,
) -> Element<'a, M> {
    let theme = look.theme;
    let usable = on.is_some() && locked.is_none();
    let mut label = row![
        text(title)
            .size(16)
            .color(if usable { theme.text } else { theme.muted })
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if let Some(why) = locked {
        label = label.push(iced::widget::tooltip(
            look.glyph(Icon::Lock, 14, theme.muted),
            controls::tip(theme, why),
            iced::widget::tooltip::Position::Top,
        ));
    }
    column![
        row![
            container(label.wrap()).width(Length::Fill),
            tri_state(look, state, on.filter(|_| usable))
        ]
        .spacing(12)
        .align_y(Alignment::Center),
        text(description).size(14).color(theme.secondary),
        rule(theme),
    ]
    .spacing(4)
    .padding(iced::Padding {
        bottom: 12.0,
        right: 12.0,
        ..iced::Padding::ZERO
    })
    .into()
}

/// A switch's toggle, as Discord's: a 48 by 24 pill, the accent's while on
/// (lighter under the pointer), the field's while off, its knob at the end
/// it's on, which it slides to when turned and stretches while held down
/// (`widgets::motion::toggle`).
pub fn toggle<'a, M: Clone + 'a>(theme: &Theme, on: bool, message: Option<M>) -> Element<'a, M> {
    // Without words of its own, the ones before it say what it is.
    press("", Role::Switch(on), theme.text, message.clone())
        .round(TOGGLE_HEIGHT / 2.0, 1.0)
        .wrap(toggle_of(theme, on, message, 0))
}

/// [`toggle`] of the setting `key` names, so one that takes another's
/// place, as a page changes, shows as it is rather than sliding there.
fn toggle_of<'a, M: Clone + 'a>(
    theme: &Theme,
    on: bool,
    message: Option<M>,
    key: u64,
) -> Element<'a, M> {
    use crate::widgets::motion::Track;
    let enabled = message.is_some();
    let knob = |ink| if enabled { ink } else { theme.faint };
    let ground = |rest, lit| {
        if enabled {
            [rest, lit]
        } else {
            [theme.field; 2]
        }
    };
    let off = Track {
        ground: ground(theme.field, theme.active),
        edge: theme.line,
        ink: knob(theme.secondary),
        knob: KNOB,
    };
    let over = Track {
        ground: ground(theme.accent, theme.accent_hover),
        edge: if enabled {
            Color::TRANSPARENT
        } else {
            theme.line
        },
        ink: knob(theme.on_accent),
        knob: KNOB,
    };
    let room = button(Space::new())
        .padding(0)
        .width(TOGGLE_WIDTH)
        .height(TOGGLE_HEIGHT)
        .on_press_maybe(message)
        .style(|_, _| button::Style::default());
    let pill = crate::widgets::motion::toggle(room, on, enabled, [off, over], key);
    if !crate::access::switch_marks() {
        return pill;
    }
    // Accessibility's marks, at the end the knob isn't on: a line while on,
    // a ring while off.
    let ink = if on { over.ink } else { off.ink };
    let side = if on { 2.0 } else { 8.0 };
    let mark = container(Space::new())
        .width(side)
        .height(8)
        .style(move |_| container::Style {
            background: on.then(|| ink.into()),
            border: Border {
                color: ink,
                width: if on { 0.0 } else { 2.0 },
                radius: (side / 2.0).into(),
            },
            ..Default::default()
        });
    let mark = container(mark)
        .width(TOGGLE_WIDTH)
        .height(TOGGLE_HEIGHT)
        .padding([0.0, if on { 11.0 } else { 8.0 }])
        .align_x(if on { Alignment::Start } else { Alignment::End })
        .align_y(Alignment::Center);
    iced::widget::stack![pill, mark].into()
}

/// What shows before an option of a [`Dropdown`], and before it in the box
/// once chosen.
#[derive(Clone)]
pub enum Mark {
    /// An icon in the secondary ink: a channel's kind, what a choice does.
    Icon(Icon),
    /// An icon in a colour of its own: an Audit Log action's.
    Tinted(Icon, Color),
    /// A dot of a role's colour.
    Dot(Color),
    /// A picture: a role's icon, an emoji.
    Picture(iced::widget::image::Handle),
    /// A picture cut round: a person's avatar.
    Round(iced::widget::image::Handle),
}

impl Mark {
    fn view<'a, M: Clone + 'a>(&self, look: Look<'_>, enabled: bool) -> Element<'a, M> {
        let side = MARK as f32;
        let fade = if enabled { 1.0 } else { 0.45 };
        let picture = |handle: &iced::widget::image::Handle, radius: f32| {
            iced::widget::image(handle.clone())
                .width(side)
                .height(side)
                .border_radius(radius)
                .opacity(fade)
        };
        match self {
            Self::Icon(icon) => look
                .glyph(*icon, MARK, crate::style::faded(look.theme.secondary, fade))
                .into(),
            Self::Tinted(icon, ink) => look
                .glyph(*icon, MARK, crate::style::faded(*ink, fade))
                .into(),
            Self::Dot(colour) => {
                let colour = crate::style::faded(*colour, fade);
                container(
                    container(Space::new().width(12).height(12)).style(move |_| rounded(colour, 6)),
                )
                .center(side)
                .into()
            }
            Self::Picture(handle) => picture(handle, 0.0).into(),
            Self::Round(handle) => picture(handle, side / 2.0).into(),
        }
    }
}

/// A dropdown: the chosen option in a box with a chevron, and while `open`
/// the options in a list under it (over it without room), the chosen one
/// on the active ground with a tick at its end, each with its [`Mark`]. Its owner keeps which is open: `toggle` opens and closes it, a
/// press outside closes it, and `pick` says the option chosen. With no
/// options it's greyed.
pub struct Dropdown<'a, M> {
    options: Vec<String>,
    current: Option<usize>,
    open: bool,
    toggle: M,
    pick: Box<dyn Fn(usize) -> M + 'a>,
    width: Length,
    height: f32,
    enabled: bool,
    /// Several ticked at once, each by its box.
    ticks: Option<Vec<bool>>,
    /// What the box reads, in place of the option chosen.
    face: Option<String>,
    /// Each option's mark, by its place; none for those without.
    marks: Vec<Option<Mark>>,
}

pub fn dropdown<'a, M: Clone + 'a>(
    options: Vec<String>,
    current: Option<usize>,
    open: bool,
    toggle: M,
    pick: impl Fn(usize) -> M + 'a,
) -> Dropdown<'a, M> {
    Dropdown {
        options,
        current,
        open,
        toggle,
        pick: Box::new(pick),
        width: Length::Fill,
        height: DROPDOWN,
        enabled: true,
        ticks: None,
        face: None,
        marks: Vec::new(),
    }
}

impl<'a, M: Clone + 'a> Dropdown<'a, M> {
    /// Taller than [`DROPDOWN`], as one a row's field stretches.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    /// Options ticked each by its box, several at once, as a filter's
    /// are: a pick ticks or unticks one.
    pub fn ticks(mut self, ticked: Vec<bool>) -> Self {
        self.ticks = Some(ticked);
        self
    }

    /// What the box reads, in place of the option chosen.
    pub fn face(mut self, face: String) -> Self {
        self.face = Some(face);
        self
    }

    /// What shows before each option, in the options' order.
    pub fn marks(mut self, marks: impl IntoIterator<Item = Option<Mark>>) -> Self {
        self.marks = marks.into_iter().collect();
        self
    }

    /// Greyed, its list closed, while not `enabled`.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn view(self, look: Look<'a>) -> Element<'a, M> {
        let theme = look.theme;
        let enabled = self.enabled && !self.options.is_empty();
        let shown = match &self.face {
            Some(face) => face.clone(),
            None => self
                .current
                .and_then(|index| self.options.get(index))
                .cloned()
                .unwrap_or_default(),
        };
        // The keys on it open its list, or close it again.
        let keys = press(
            shown.clone(),
            Role::List {
                open: self.open && enabled,
            },
            theme.text,
            enabled.then(|| self.toggle.clone()),
        )
        .closes((self.open && enabled).then(|| self.toggle.clone()))
        .round(INPUT_RADIUS, 1.0);
        let ink = if enabled { theme.text } else { theme.faint };
        // The option's mark stays with it in the box, but not beside a face
        // that says something else.
        let mark = (self.face.is_none())
            .then(|| self.current.and_then(|index| self.marks.get(index)))
            .flatten()
            .and_then(Option::as_ref)
            .map(|mark| mark.view(look, enabled));
        // The chevron keeps its place however long the choice's name.
        let face = row![]
            .push(mark)
            .push(
                container(crate::elide::elide(shown).size(16).color(ink))
                    .width(Length::Fill)
                    .clip(true),
            )
            .push(look.glyph(
                if self.open {
                    Icon::ChevronUp
                } else {
                    Icon::ChevronDown
                },
                18,
                if enabled {
                    theme.secondary
                } else {
                    theme.faint
                },
            ))
            .spacing(8)
            .align_y(Alignment::Center);
        let (ground, edge, edge_lit, accent) = (
            theme.sunken,
            theme.wash(INPUT_EDGE),
            theme.wash(2.0 * INPUT_EDGE),
            theme.accent,
        );
        let open = self.open;
        let base = button(
            container(face)
                .height(Length::Fill)
                .align_y(Alignment::Center)
                .clip(true),
        )
        .padding([0, 12])
        .width(self.width)
        .height(self.height)
        .on_press_maybe(enabled.then(|| self.toggle.clone()))
        .style(move |_, status| button::Style {
            background: Some(ground.into()),
            border: crate::style::edge(
                if open {
                    accent
                } else if lights(status) {
                    edge_lit
                } else {
                    edge
                },
                INPUT_RADIUS,
            ),
            ..Default::default()
        });
        let list = (self.open && enabled).then(|| {
            let mut rows = column![].spacing(2);
            for (index, option) in self.options.iter().enumerate() {
                let ticked = self
                    .ticks
                    .as_ref()
                    .map(|ticked| ticked.get(index).copied().unwrap_or_default());
                let chosen = ticked.is_none() && Some(index) == self.current;
                let end: Option<Element<'a, M>> = match ticked {
                    Some(ticked) => Some(look.checkbox(ticked, false)),
                    None => chosen.then(|| look.glyph(Icon::Check, 18, theme.accent).into()),
                };
                let mark = self
                    .marks
                    .get(index)
                    .and_then(Option::as_ref)
                    .map(|mark| mark.view(look, true));
                let words = crate::elide::elide(option.clone())
                    .size(16)
                    .color(theme.text);
                let line = row![]
                    .push(mark)
                    .push(container(words).width(Length::Fill).clip(true))
                    .push(end)
                    .spacing(8)
                    .align_y(Alignment::Center);
                let (picked, lit) = (theme.wash(0.08), theme.wash(0.06));
                let pick = (self.pick)(index);
                let role = Role::Option {
                    chosen: chosen || ticked == Some(true),
                };
                let keys = press(option.clone(), role, theme.text, Some(pick.clone()))
                    .closes(Some(self.toggle.clone()))
                    .round(4.0, 0.0);
                rows = rows.push(
                    keys.wrap(
                        button(
                            container(line)
                                .height(Length::Fill)
                                .align_y(Alignment::Center),
                        )
                        .padding([0, 8])
                        .width(Length::Fill)
                        .height(OPTION)
                        .on_press(pick)
                        .style(move |_, status| button::Style {
                            background: if chosen {
                                Some(picked.into())
                            } else {
                                lights(status).then(|| lit.into())
                            },
                            border: Border::default().rounded(4),
                            ..Default::default()
                        }),
                    ),
                );
            }
            iced::widget::opaque(
                container(scroll_view(rows).height(Length::Shrink))
                    .padding(8)
                    .max_height(LIST)
                    .width(Length::Fill)
                    .style(controls::menu_panel(theme)),
            )
        });
        Popover::new(keys.wrap(base), list, Side::Below)
            .width(Width::Same)
            .gap(4.0)
            .outside(self.toggle)
            .into()
    }
}

/// A choice of [`options`]: its title (in a colour of its own, as
/// Discord's verification levels), what it means under it, and whether it
/// may be chosen.
pub struct Choice<'a> {
    pub title: Cow<'a, str>,
    pub description: Cow<'a, str>,
    pub colour: Option<Color>,
    pub offered: bool,
}

/// The radio button's ring and its dot.
const RADIO: f32 = 20.0;
const RADIO_DOT: f32 = 10.0;

/// A radio button's face: a ring, with its dot in it once chosen.
pub fn radio<'a, M: 'a>(on: bool, accent: Color, ring: Color) -> Element<'a, M> {
    let dot: Element<'a, M> = if on {
        container(Space::new())
            .width(RADIO_DOT)
            .height(RADIO_DOT)
            .style(move |_| rounded(accent, RADIO_DOT / 2.0))
            .into()
    } else {
        Space::new().into()
    };
    container(dot)
        .center(RADIO)
        .style(move |_| container::Style {
            border: Border {
                color: if on { accent } else { ring },
                width: 2.0,
                radius: (RADIO / 2.0).into(),
            },
            ..Default::default()
        })
        .into()
}

/// Exclusive choices as Discord's Safety Setup lists them: each a row with
/// its radio button, title and what it means, the chosen one on a light
/// wash, lit under the pointer; a choice not offered (or all while not
/// `enabled`) can't be chosen, and one not offered is faded.
pub fn options<'a, M: Clone + 'a>(
    theme: &Theme,
    choices: Vec<Choice<'a>>,
    chosen: Option<usize>,
    enabled: bool,
    on_choose: impl Fn(usize) -> M,
) -> Element<'a, M> {
    let mut list = column![].spacing(4).width(Length::Fill);
    for (index, choice) in choices.into_iter().enumerate() {
        let on = chosen == Some(index);
        let usable = enabled && choice.offered;
        let fade = if choice.offered { 1.0 } else { 0.5 };
        let faded = |colour: Color| crate::style::faded(colour, fade);
        let message = usable.then(|| on_choose(index));
        let keys = press(
            choice.title.to_string(),
            Role::Option { chosen: on },
            theme.text,
            message.clone(),
        )
        .round(6.0, 0.0);
        let radio = radio(on, faded(theme.accent), faded(theme.secondary));
        let words = column![
            text(choice.title)
                .size(16)
                .font(SEMIBOLD)
                .color(faded(choice.colour.unwrap_or(theme.text))),
        ]
        .push((!choice.description.is_empty()).then(|| {
            text(choice.description)
                .size(14)
                .color(faded(theme.secondary))
                .width(Length::Fill)
        }))
        .width(Length::Fill)
        .spacing(2);
        let (chosen_ground, lit) = (theme.wash(0.08), theme.wash(0.05));
        let face = button(row![radio, words].spacing(12).align_y(Alignment::Center))
            .padding(10)
            .width(Length::Fill)
            .on_press_maybe(message)
            .style(move |_, status| button::Style {
                background: if on {
                    Some(chosen_ground.into())
                } else if lights(status) {
                    Some(lit.into())
                } else {
                    None
                },
                border: Border::default().rounded(6),
                ..Default::default()
            });
        list = list.push(keys.wrap(face));
    }
    list.into()
}

/// A value set elsewhere, in a sunken box: the entrance sound chosen, a
/// key. `empty` shows in the muted ink while there's none.
pub fn readout<'a, M: Clone + 'a>(
    theme: &Theme,
    value: impl Into<Cow<'a, str>>,
    empty: impl Into<Cow<'a, str>>,
    ring: bool,
) -> container::Container<'a, M> {
    let value = value.into();
    let (shown, ink, font) = if value.is_empty() {
        (empty.into(), theme.muted, iced::Font::default())
    } else {
        (value, theme.text, SEMIBOLD)
    };
    let (sunken, accent) = (theme.sunken, theme.accent);
    container(crate::elide::elide(shown).size(14).font(font).color(ink))
        .width(Length::Shrink)
        .padding([0, 12])
        .height(BOX)
        .align_y(Alignment::Center)
        .clip(true)
        .style(move |_| container::Style {
            background: Some(sunken.into()),
            border: Border {
                color: accent,
                width: if ring { 2.0 } else { 0.0 },
                radius: 8.0.into(),
            },
            ..Default::default()
        })
}

/// A keybind's keys in their box, `width` wide: while recording
/// (`recorded`), the keys pressed so far, or "Press a key..." till one is,
/// in the muted ink, ringed in the accent.
pub fn capture<'a, M: Clone + 'a>(
    theme: &Theme,
    keys: impl Into<Cow<'a, str>>,
    recorded: Option<String>,
    width: f32,
) -> Element<'a, M> {
    let box_ = match recorded {
        Some(recorded) if recorded.is_empty() => {
            readout(theme, "", crate::i18n::tr("Press a key..."), true)
        }
        Some(recorded) => readout(theme, "", recorded, true),
        None => readout(theme, keys, crate::i18n::tr("No keybind set"), false),
    };
    box_.width(width).into()
}

/// A single-line field in a form: `controls::field`, 15 px.
pub fn field<'a, M: Clone + 'a>(
    theme: &Theme,
    id: impl Into<iced::widget::Id>,
    placeholder: &'a str,
    value: &'a str,
) -> text_input::TextInput<'a, M> {
    controls::field(theme, id, placeholder, value, false, true).size(16)
}

/// A single-line field as a server's settings have them: 16 px text, 40 px
/// tall.
pub fn entry<'a, M: Clone + 'a>(
    theme: &Theme,
    id: impl Into<iced::widget::Id>,
    placeholder: &'a str,
    value: &'a str,
) -> text_input::TextInput<'a, M> {
    controls::field(theme, id, placeholder, value, false, true).padding([9.6, 12.0])
}

/// A colour's pad over its code's field, on a raised card 240 px wide, as
/// a theme colour's handle and the Display Name Style window open it.
pub const COLOUR_CARD: f32 = 240.0;

pub fn colour_card<'a, M: Clone + 'a>(
    theme: &Theme,
    pad: crate::widgets::ColourPad<'a, M>,
    code: text_input::TextInput<'a, M>,
) -> Element<'a, M> {
    let (raised, edge) = (theme.raised, theme.edge);
    let pad = pad.ring(theme.accent);
    iced::widget::opaque(
        container(column![pad, code.size(14).padding([12, 12])].spacing(14))
            .padding(10)
            .width(Length::Fill)
            .style(move |_| container::Style {
                border: crate::style::edge(edge, 12.0),
                shadow: crate::style::card_shadow(),
                ..rounded(raised, 12)
            }),
    )
}

/// A colour in an editor: a swatch, its name and `about`, a line on what
/// it colours (none when empty; "Not a colour" in its place while its text
/// isn't one), and its hex in a field tinted red while it's wrong. A left click on the swatch sends `pick`'s first message; its
/// card ([`colour_card`]), while it's `Some`, opens under the swatch, and
/// a click outside it sends the second.
#[allow(
    clippy::too_many_arguments,
    reason = "a row's parts, each its own; a struct would only rename them"
)]
pub fn colour_row<'a, M: Clone + 'a>(
    theme: &Theme,
    name: &'a str,
    about: &'a str,
    colour: Color,
    hex: &'a str,
    wrong: bool,
    on_input: impl Fn(String) -> M + 'a,
    pick: M,
    card: Option<Element<'a, M>>,
    close: M,
) -> Element<'a, M> {
    note_name(name);
    let (edge, edge_lit) = (theme.line, theme.text);
    let open = card.is_some();
    let swatch = iced::widget::button(Space::new())
        .width(28)
        .height(28)
        .padding(0)
        .on_press(pick.clone())
        .style(move |_, status| iced::widget::button::Style {
            background: Some(colour.into()),
            border: crate::style::edge(
                if open || matches!(status, iced::widget::button::Status::Hovered) {
                    edge_lit
                } else {
                    edge
                },
                6.0,
            ),
            ..Default::default()
        });
    // Its card is a list of its own to the keys: Escape in it closes it, and
    // they come back here.
    let swatch = press(name, Role::List { open }, theme.text, Some(pick))
        .closes(open.then(|| close.clone()))
        .round(6.0, 1.0)
        .wrap(swatch);
    let swatch: Element<'a, M> =
        crate::popover::Popover::new(swatch, card, crate::popover::Side::Below)
            .width(crate::popover::Width::Own(COLOUR_CARD))
            .gap(6.0)
            .outside(close)
            .into();
    let mut words = column![crate::elide::elide(name).size(14).color(theme.text)];
    if wrong {
        words = words.push(
            text(crate::i18n::tr("Not a colour"))
                .size(12)
                .color(theme.danger_text),
        );
    } else if !about.is_empty() {
        words = words.push(text(about).size(12).color(theme.muted));
    }
    let ground = if wrong {
        Color {
            a: 0.16,
            ..theme.danger
        }
    } else {
        theme.sunken
    };
    let field = text_input("", hex)
        .on_input(on_input)
        .size(14)
        .padding(8)
        .width(116)
        .style(controls::field_style(theme, ground, true));
    row![
        swatch,
        container(words.spacing(2)).width(Length::Fill).clip(true),
        field
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .padding([5, 0])
    .into()
}

/// A card on the sidebar's ground, as My account's and About's: 16 px in,
/// round corners.
pub fn card<'a, M: Clone + 'a>(theme: &Theme, body: impl Into<Element<'a, M>>) -> Element<'a, M> {
    let ground = theme.sidebar;
    container(body)
        .padding(16)
        .width(Length::Fill)
        .style(move |_| rounded(ground, 8))
        .into()
}

/// The bar an editor shows once something changed: what it says, Reset and
/// Save Changes ("Saving..." while it saves), `pad` in from its left. While
/// `shake` says, it shakes red, as after leaving was refused for the
/// changes. Its corners are `radius` round, as it floats over a settings
/// page.
pub struct Unsaved<M> {
    pub pad: f32,
    pub radius: f32,
    pub saving: bool,
    pub may_reset: bool,
    pub may_save: bool,
    pub shake: Shake,
    pub undo: M,
    pub save: M,
    /// What the bar says instead of its warning, such as how to leave
    /// without the changes.
    pub hint: Option<&'static str>,
}

impl<M: Clone> Unsaved<M> {
    pub fn view<'a>(self, theme: &Theme) -> Element<'a, M>
    where
        M: 'a,
    {
        let Self {
            pad,
            radius,
            saving,
            may_reset,
            may_save,
            shake,
            undo,
            save,
            hint,
        } = self;
        let red = shake.red;
        let (raised, edge, danger) = (theme.raised, theme.edge, theme.danger);
        let offset = shake.offset();
        // At least 60 px tall, and taller where its words take more lines
        // than two, as in a narrow editor.
        let bar = row![
            iced::widget::Space::new().height(36),
            text(hint.unwrap_or(crate::i18n::tr("Careful — you have unsaved changes!")))
                .size(14)
                .font(SEMIBOLD)
                .color(if red { theme.danger_ink() } else { theme.text })
                .width(Length::Fill),
            controls::action(
                theme,
                crate::i18n::tr("Reset"),
                controls::Kind::Ghost,
                (may_reset && !saving).then_some(undo),
            ),
            controls::action(
                theme,
                if saving {
                    crate::i18n::tr("Saving...")
                } else {
                    crate::i18n::tr("Save Changes")
                },
                controls::Kind::Primary,
                (may_save && !saving).then_some(save),
            ),
        ]
        .spacing(TIGHT)
        .align_y(Alignment::Center)
        .padding(iced::Padding {
            top: 12.0,
            right: 12.0 - offset,
            bottom: 12.0,
            // The strut's gap comes out of the left's.
            left: (pad - TIGHT).max(0.0) + offset,
        });
        container(bar)
            .width(Length::Fill)
            .align_y(Alignment::Center)
            .style(move |_| container::Style {
                background: Some(if red { danger } else { raised }.into()),
                border: iced::Border::default().rounded(radius),
                shadow: iced::Shadow {
                    color: edge,
                    offset: iced::Vector::new(0.0, -1.0),
                    blur_radius: 0.0,
                },
                ..Default::default()
            })
            .into()
    }
}

/// How the unsaved bar shakes: each time leaving is refused for the
/// changes (the core's nudge goes up) it goes red for a little over a
/// second and jumps side to side six times. Its owner keeps it, hands
/// [`Shake::start`] each nudge and [`Shake::step`] each step the tasks send
/// back, through one event of its own that carries a [`ShakeStep`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Shake {
    seen: u32,
    left: u8,
    /// Calm steps still to come: the red ends with the last nudge's.
    calms: u8,
    pub red: bool,
}

/// What a shake's timer says: move again, or the red is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShakeStep {
    Move,
    Calm,
}

const SHAKE_STEP: std::time::Duration = std::time::Duration::from_millis(60);
const SHAKE_RED: std::time::Duration = std::time::Duration::from_millis(1200);

impl Shake {
    /// Takes the core's nudge; when it went up the shake starts, its
    /// steps coming back as `send` makes them.
    pub fn start<M: Clone + Send + 'static>(
        &mut self,
        nudge: u32,
        send: impl Fn(ShakeStep) -> M,
    ) -> Task<M> {
        if nudge == self.seen {
            return Task::none();
        }
        self.seen = nudge;
        // A shake under way goes on from the start on its own steps; a
        // second line of steps would hurry it.
        let moving = self.left > 0;
        self.left = 6;
        self.red = true;
        self.calms = self.calms.saturating_add(1);
        let calm = crate::timer::after(SHAKE_RED, send(ShakeStep::Calm));
        if moving {
            return calm;
        }
        Task::batch([crate::timer::after(SHAKE_STEP, send(ShakeStep::Move)), calm])
    }

    /// One of its steps: the next move, if another is due.
    pub fn step<M: Clone + Send + 'static>(
        &mut self,
        step: ShakeStep,
        send: impl Fn(ShakeStep) -> M,
    ) -> Task<M> {
        match step {
            ShakeStep::Move => {
                self.left = self.left.saturating_sub(1);
                if self.left > 0 {
                    return crate::timer::after(SHAKE_STEP, send(ShakeStep::Move));
                }
            }
            ShakeStep::Calm => {
                self.calms = self.calms.saturating_sub(1);
                if self.calms == 0 {
                    self.red = false;
                }
            }
        }
        Task::none()
    }

    /// How far the bar's contents stand from their place.
    /// Reduce motion leaves them be: the red alone says it.
    fn offset(self) -> f32 {
        if crate::widgets::motion::reduce_motion() {
            return 0.0;
        }
        match self.left {
            0 => 0.0,
            left if left % 2 == 0 => -6.0,
            _ => 6.0,
        }
    }
}

/// An area's lines: four, 20 px each, in its 96 px with 8 px over and under.
const AREA_LINE: f32 = 20.0;
const AREA_LINES: f32 = 4.0;
const AREA_HEIGHT: f32 = 96.0;
const AREA_RADIUS: f32 = INPUT_RADIUS;

/// A text of a form several lines high: 96 px of the sunken ground, ringed
/// while it has the keys, with how many characters are `left` under it
/// ("Too long by" in red once below none). Its owner keeps the `draft`.
pub fn area<'a, M: Clone + 'a>(
    theme: &Theme,
    draft: &'a crate::field::Draft,
    id: &'static str,
    placeholder: &str,
    left: i64,
    enabled: bool,
    on: fn(crate::field::Event) -> M,
) -> Element<'a, M> {
    let colors = crate::field::Colors {
        ground: theme.sunken,
        text: if enabled { theme.text } else { theme.muted },
        placeholder: theme.muted,
        selection: theme.selection,
    };
    let field = crate::field::Field::new(
        draft,
        iced::widget::Id::new(id),
        placeholder.to_owned(),
        on,
        colors,
    )
    .enabled(enabled)
    // Enter has nothing to send here: it breaks the line.
    .breaks()
    // Tab and Shift+Tab go among the form's fields.
    .passes(|key, _, _| *key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Tab))
    .size(14.0)
    .line_height(AREA_LINE)
    .lines(AREA_LINES)
    .padding(iced::Padding::from([8.0, 10.0]))
    .radius(AREA_RADIUS)
    .ring(crate::style::faded(theme.accent, 0.8));
    let (sunken, edge) = (theme.sunken, theme.wash(INPUT_EDGE));
    let count = if left < 0 {
        text(crate::i18n::t(format!("Too long by {}", -left)))
            .size(12)
            .color(theme.danger_text)
    } else {
        text(crate::i18n::t(format!("{left} left")))
            .size(12)
            .color(theme.muted)
    };
    column![
        container(field)
            .height(AREA_HEIGHT)
            .width(Length::Fill)
            // The field's own ground stays inside the edge.
            .padding(1)
            .clip(true)
            .style(move |_| container::Style {
                border: crate::style::edge(edge, AREA_RADIUS),
                ..rounded(sunken, AREA_RADIUS)
            }),
        container(count).align_right(Length::Fill)
    ]
    .spacing(4)
    .into()
}

#[cfg(test)]
mod tests {
    use super::{Shake, ShakeStep};
    use crate::testing::Message;

    #[test]
    fn a_shake_starts_on_a_new_nudge_moves_six_times_and_calms() {
        let send = |_| Message::Nothing;
        let mut shake = Shake::default();
        assert_eq!(shake.start(0, send).units(), 0, "no nudge yet");
        assert!(shake.start(1, send).units() > 0);
        assert!(shake.red);
        assert_eq!(shake.start(1, send).units(), 0, "the same nudge again");
        let moves = (0..10)
            .take_while(|_| shake.step(ShakeStep::Move, send).units() > 0)
            .count();
        assert_eq!(moves, 5, "six places, the last at rest");
        assert_eq!(shake.offset(), 0.0);
        let _ = shake.step(ShakeStep::Calm, send);
        assert!(!shake.red);
    }

    #[test]
    fn a_second_nudge_during_a_shake_starts_it_over_without_hurrying_it() {
        let send = |_| Message::Nothing;
        let mut shake = Shake::default();
        let _ = shake.start(1, send);
        let _ = shake.step(ShakeStep::Move, send);
        let _ = shake.step(ShakeStep::Move, send);
        // The steps under way go on: only the red's end is added.
        assert_eq!(shake.start(2, send).units(), 1);
        let moves = (0..10)
            .take_while(|_| shake.step(ShakeStep::Move, send).units() > 0)
            .count();
        assert_eq!(moves, 5, "six places again from the second nudge");
        // The first nudge's calm doesn't end the second's red.
        let _ = shake.step(ShakeStep::Calm, send);
        assert!(shake.red);
        let _ = shake.step(ShakeStep::Calm, send);
        assert!(!shake.red);
    }
}
