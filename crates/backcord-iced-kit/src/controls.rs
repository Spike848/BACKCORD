//! The controls every screen shares, styled from the theme: the button of
//! dialogs and forms, the single-line field, the style of a button that
//! lights only under the pointer (icon buttons, menu and list rows), a
//! menu's row and panel, the layer that takes a click outside an overlay,
//! and the tooltip. A screen builds with these instead of styling its own.

use iced::{
    Alignment, Border, Color, Element, Length, Shadow, Vector,
    widget::{Id, Space, button, column, container, mouse_area, opaque, row, text, text_input},
};

use crate::{
    fonts::{BOLD, MEDIUM},
    icons::Icon,
    style::{fill, rounded},
    theme::Theme,
    widgets::{
        level::{Paint, Track, Typed, Typing, stepped},
        press::{Role, key_row, press},
    },
};

/// How dark the window goes under a dialog.
pub const DIM: Color = Color {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.6,
};

/// A menu row's height and its icon's size.
pub const ITEM: f32 = 32.0;
pub const ITEM_ICON: u32 = 16;
/// The chevron at the end of a row that opens a submenu.
pub const SUBMENU_ARROW: u32 = 24;

/// What an [`action`] button is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The accent's, for the screen's main action.
    Primary,
    /// The neutral face.
    Plain,
    /// No face until the pointer is over it, in the secondary text colour.
    Ghost,
    /// Red, for an action that destroys.
    Danger,
    /// Green, as an app's success button.
    Success,
}

/// A dialog's or form's button: 36 px tall, 15 px bold, its face and ink
/// by its [`Kind`], fading to its lit face under the pointer and pressed in
/// while held, words always readable on it; without a message it's
/// disabled. [`Action::wide`] stretches it across its column and
/// [`Action::ring`] rings it in the accent, as a focused one.
pub fn action<'a, M: Clone + 'a>(
    theme: &Theme,
    label: impl Into<std::borrow::Cow<'a, str>>,
    kind: Kind,
    message: Option<M>,
) -> Action<'a, M> {
    let enabled = message.is_some();
    let on_accent = theme.on_accent;
    // At rest, under the pointer and pressed; a strong colour deepened where
    // its words wouldn't read on it (`theme::faces`).
    let (disabled, faces) = match kind {
        Kind::Primary => (
            Color {
                a: 0.3,
                ..theme.accent
            },
            crate::theme::faces(theme.accent, theme.accent_hover, on_accent),
        ),
        Kind::Plain => (
            theme.raised,
            [
                theme.button_default,
                theme.button_default_hover,
                crate::theme::mix(theme.overlay, theme.button_default_hover, 0.06),
            ],
        ),
        Kind::Ghost => (
            Color::TRANSPARENT,
            [Color::TRANSPARENT, theme.wash(0.08), theme.wash(0.14)],
        ),
        Kind::Danger => (
            theme.raised,
            crate::theme::faces(theme.danger, theme.danger_hover, theme.on_danger),
        ),
        Kind::Success => {
            let good = crate::style::good(theme);
            (
                Color { a: 0.3, ..good },
                crate::theme::faces(good, crate::theme::mix(Color::WHITE, good, 0.1), on_accent),
            )
        }
    };
    let ink = match (kind, enabled) {
        (Kind::Primary | Kind::Success, false) => Color {
            a: 0.6,
            ..on_accent
        },
        (_, false) => theme.faint,
        (Kind::Primary | Kind::Success, true) => on_accent,
        (Kind::Danger, true) => theme.on_danger,
        (Kind::Ghost | Kind::Plain, true) => theme.text,
    };
    let label: std::borrow::Cow<'a, str> = label.into();
    crate::form::note_button(&label);
    Action {
        label,
        message,
        width: Length::Shrink,
        height: 36.0,
        faces: Faces {
            ground: if enabled { faces } else { [disabled; 3] },
            ink: if kind == Kind::Ghost && enabled {
                [theme.secondary, ink]
            } else {
                [ink; 2]
            },
            ring: None,
        },
        accent: theme.accent,
        ink: theme.text,
        said: None,
        small: false,
        icon: None,
        lead: None,
        exact: kind == Kind::Danger,
    }
}

/// An [`action`] button being built.
pub struct Action<'a, M> {
    label: std::borrow::Cow<'a, str>,
    message: Option<M>,
    width: Length,
    height: f32,
    faces: Faces,
    accent: Color,
    /// Its ring while the keys are on it.
    ink: Color,
    /// Its name to the keys, for a label that says little by itself.
    said: Option<String>,
    small: bool,
    /// An icon before its label, drawn in its ink.
    icon: Option<iced::advanced::image::Handle>,
    /// Something before its label in its own colours, as an emoji.
    lead: Option<Element<'a, M>>,
    /// It destroys: a press beside it doesn't press it (`widgets::near`).
    exact: bool,
}

/// A button's ground at rest, lit and pressed, its ink at rest and lit, and
/// its ring.
#[derive(Clone, Copy)]
struct Faces {
    ground: [Color; 3],
    ink: [Color; 2],
    ring: Option<Color>,
}

impl<'a, M: Clone> Action<'a, M> {
    /// As wide as its column, `height` tall.
    pub fn wide(mut self, height: f32) -> Self {
        self.width = Length::Fill;
        self.height = height;
        self
    }

    /// Ringed in the accent while `on`, as a focused button.
    pub fn ring(mut self, on: bool) -> Self {
        self.faces.ring = on.then_some(self.accent);
        self
    }

    /// An icon before the label (16 px small, else 18), drawn in its ink.
    pub fn icon(mut self, icon: iced::advanced::image::Handle) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Named `words` to the keys and a screen reader, for a label that's a
    /// sign ("+") or none at all.
    pub fn said(mut self, words: impl Into<String>) -> Self {
        self.said = Some(words.into());
        self
    }

    /// `lead` before the label, in place of an icon: an app's button's
    /// emoji, as it comes.
    pub fn lead(mut self, lead: impl Into<Element<'a, M>>) -> Self {
        self.lead = Some(lead.into());
        self
    }

    /// The small one: 28 px tall, 14 px text, less room each side.
    pub fn small(mut self) -> Self {
        self.height = 28.0;
        self.small = true;
        self
    }

    /// Pressed only right on it, as a destructive one is.
    pub fn exact(mut self) -> Self {
        self.exact = true;
        self
    }

    /// `height` tall, in place of its kind's.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }
}

impl<'a, M: Clone + 'a> From<Action<'a, M>> for Element<'a, M> {
    fn from(action: Action<'a, M>) -> Self {
        let faces = action.faces;
        let enabled = action.message.is_some();
        let keys = press(
            action.said.unwrap_or_else(|| action.label.to_string()),
            Role::Button,
            action.ink,
            action.message.clone(),
        );
        let face = button(
            container({
                let bare = action.label.is_empty();
                let size: f32 = if action.small { 14.0 } else { 15.0 };
                // On its one line, ended in "…" where its row leaves it
                // less room: wrapped, a second line would run out of the
                // button. One tall enough for two lines wraps.
                let label: Element<'a, M> = if action.height < 2.0 * size * 1.3 + 4.0 {
                    crate::elide::elide(action.label)
                        .size(size)
                        .font(BOLD)
                        .inherit()
                        .into()
                } else {
                    text(action.label)
                        .size(size)
                        .font(BOLD)
                        .align_x(Alignment::Center)
                        .into()
                };
                let side = if action.small { 16.0 } else { 18.0 };
                let lead = action.lead.or_else(|| {
                    action
                        .icon
                        .map(|icon| crate::widgets::Pic::square(icon, side).into())
                });
                match lead {
                    Some(lead) if bare => lead,
                    // As wide as the two, so they stay in the middle.
                    Some(lead) => row![lead, label]
                        .width(Length::Shrink)
                        .spacing(8)
                        .align_y(Alignment::Center)
                        .into(),
                    None => label,
                }
            })
            .height(Length::Fill)
            .align_y(Alignment::Center)
            .center_x(action.width),
        )
        .padding([0, if action.small { 10 } else { 16 }])
        .width(action.width)
        .height(action.height)
        .on_press_maybe(action.message)
        .style(move |_, status| {
            let lit = usize::from(lights(status));
            button::Style {
                // Its ground is drawn under it, fading (`motion::lit`).
                text_color: faces.ink[lit],
                border: {
                    let border = Border {
                        color: faces.ring.unwrap_or(Color::TRANSPARENT),
                        width: if faces.ring.is_some() { 2.0 } else { 0.0 },
                        radius: 6.0.into(),
                    };
                    if faces.ring.is_some() {
                        crate::high_contrast_focus::focused(border)
                    } else {
                        border
                    }
                },
                ..Default::default()
            }
        });
        let shown = keys.wrap(crate::widgets::motion::lit(
            face,
            faces.ground,
            6.0,
            enabled,
        ));
        if action.exact {
            crate::widgets::near::exact(shown)
        } else {
            shown
        }
    }
}

/// The style of a button with no face of its own, or `rest`, that shows
/// `lit` under the pointer: icon buttons, menu and list rows.
pub fn lit_style(
    rest: Option<Color>,
    lit: Color,
    radius: f32,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style + Copy {
    move |_, status| button::Style {
        background: if lights(status) {
            Some(lit.into())
        } else {
            rest.map(Into::into)
        },
        border: Border::default().rounded(radius),
        ..Default::default()
    }
}

/// The style of a card that's a button: `rest` in a 1 px `edge`, `lit`
/// in `edge_lit` under the pointer.
pub fn outlined_lit_style(
    rest: Color,
    lit: Color,
    edge: Color,
    edge_lit: Color,
    radius: f32,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style + Copy {
    move |_, status| {
        let lit_now = lights(status);
        button::Style {
            background: Some(if lit_now { lit } else { rest }.into()),
            border: crate::style::edge(if lit_now { edge_lit } else { edge }, radius),
            ..Default::default()
        }
    }
}

/// The style of a button that is only its text, in `rest`, brightening to
/// `lit` under the pointer: a link-like name, as a thread's channel in the
/// header.
pub fn ink_style(
    rest: Color,
    lit: Color,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style + Copy {
    move |_, status| button::Style {
        text_color: if lights(status) { lit } else { rest },
        ..Default::default()
    }
}

/// [`lit_style`] with a face of its own while it's held down.
pub fn pressed_style(
    rest: Option<Color>,
    lit: Color,
    pressed: Color,
    radius: f32,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style + Copy {
    move |theme, status| {
        let lit = if status == button::Status::Pressed {
            pressed
        } else {
            lit
        };
        lit_style(rest, lit, radius)(theme, status)
    }
}

/// Whether a button shows lit: under the pointer, or pressed.
pub fn lights(status: button::Status) -> bool {
    matches!(status, button::Status::Hovered | button::Status::Pressed)
}

/// A single-line field: the sunken ground, ringed in the accent while it
/// has the keys ([`field_style`]). It takes no input until given
/// `on_input`, as a disabled field, and greys its text while not `enabled`.
pub fn field<'a, M: Clone + 'a>(
    theme: &Theme,
    id: impl Into<Id>,
    placeholder: &str,
    value: &str,
    secure: bool,
    enabled: bool,
) -> text_input::TextInput<'a, M> {
    text_input(placeholder, value)
        .id(id)
        .secure(secure)
        .size(16)
        .padding([9, 12])
        .style(field_style(theme, theme.sunken, enabled))
}

/// How strong the edge of a field or a dropdown is over the page, and how
/// round its corners are, as Discord's.
pub const INPUT_EDGE: f32 = 0.14;
pub const INPUT_RADIUS: f32 = 8.0;

/// A single-line field's look on `ground`: ringed in the accent while it
/// has the keys, its text greyed while not `enabled`.
pub fn field_style(
    theme: &Theme,
    ground: Color,
    enabled: bool,
) -> impl Fn(&iced::Theme, text_input::Status) -> text_input::Style + use<> {
    let (ink, hint, faint, accent, selection) = (
        theme.text,
        theme.muted,
        theme.faint,
        theme.accent,
        theme.selection,
    );
    // An edge at rest, as Discord's fields have, so one shows where its
    // ground is the page's own, as on a black theme. One with no ground of
    // its own is inside something that has the edge.
    let line = if ground.a > 0.0 {
        theme.wash(INPUT_EDGE)
    } else {
        Color::TRANSPARENT
    };
    move |_, status| text_input::Style {
        background: ground.into(),
        border: {
            let focused = matches!(status, text_input::Status::Focused { .. });
            let border = Border {
                color: if focused {
                    Color { a: 0.8, ..accent }
                } else {
                    line
                },
                width: 1.0,
                radius: INPUT_RADIUS.into(),
            };
            if focused {
                crate::high_contrast_focus::focused(border)
            } else {
                border
            }
        },
        icon: ink,
        placeholder: if enabled { hint } else { faint },
        value: if enabled { ink } else { faint },
        selection,
    }
}

/// The window's tooltip: 32 px tall for a line, 14 px bold on the theme's
/// tooltip ground. A longer label (Italian's often is, and a name can be
/// one long word) wraps at [`TIP_WIDTH`], breaking a word where it must,
/// and the tooltip grows to hold it rather than letting it run out.
/// It pops as it opens ([`crate::widgets::ghost::tip`]).
pub fn tip<'a, M: Clone + 'a>(theme: &Theme, label: impl text::IntoFragment<'a>) -> Element<'a, M> {
    let shown = container(
        text(label)
            .size(14)
            .font(BOLD)
            .color(theme.text)
            .wrapping(text::Wrapping::WordOrGlyph),
    )
    .padding([7, 10])
    .max_width(TIP_WIDTH)
    .align_y(Alignment::Center)
    .style(tip_style(theme));
    crate::widgets::ghost::tip(shown)
}

/// The widest a tooltip grows before its label wraps.
pub const TIP_WIDTH: f32 = 320.0;

/// A tooltip's ground, round corners and shadow, for one with more in it
/// than a label (a reaction's).
pub fn tip_style(theme: &Theme) -> impl Fn(&iced::Theme) -> container::Style + use<> {
    let ground = theme.tooltip;
    move |_| container::Style {
        shadow: Shadow {
            color: Color {
                a: 0.5,
                ..Color::BLACK
            },
            offset: Vector::new(0.0, 3.0),
            blur_radius: 12.0,
        },
        ..rounded(ground, 6)
    }
}

/// A full-window layer under an overlay that takes a click outside it, so
/// nothing under it gets one: clear under a menu, the picker or the card,
/// dimmed by [`DIM`] under a dialog.
pub fn outside<'a, M: Clone + 'a>(message: M, dim: bool) -> Element<'a, M> {
    if dim {
        return dimmed(message, DIM);
    }
    // Tab goes among what's over it (`popover::POPUP`).
    let layer = container(Space::new())
        .id(Id::new(crate::popover::POPUP))
        .width(Length::Fill)
        .height(Length::Fill);
    opaque(mouse_area(layer).on_press(message))
}

/// The id an operation meets under a context menu, which has the keys to
/// itself: a control under it lets them go.
pub const MENU: &str = "menu";

/// A full-window layer under a context menu: a left press outside the menu
/// sends `message` and goes no further, as [`outside`]; a right press
/// sends it too and goes on to what's under it, so a right press on
/// someone else opens their menu at once in place of this one.
pub fn menu_outside<'a, M: Clone + 'a>(message: M) -> Element<'a, M> {
    Element::new(menu_outside::MenuOutside { message })
}

mod menu_outside {
    use iced::{
        Length, Rectangle, Size, Theme,
        advanced::{
            Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
            widget::{Id, Operation, Tree, tree},
        },
    };

    use crate::widgets::Renderer;

    pub(super) struct MenuOutside<M> {
        pub(super) message: M,
    }

    /// Whether the event just handled was a right press, which leaves
    /// the pointer to what's under this layer.
    struct Passing(bool);

    impl<M: Clone> Widget<M, Theme, Renderer> for MenuOutside<M> {
        fn tag(&self) -> tree::Tag {
            tree::Tag::of::<Passing>()
        }

        fn state(&self) -> tree::State {
            tree::State::new(Passing(false))
        }

        fn size(&self) -> Size<Length> {
            Size::new(Length::Fill, Length::Fill)
        }

        fn layout(
            &mut self,
            _tree: &mut Tree,
            _renderer: &Renderer,
            limits: &layout::Limits,
        ) -> layout::Node {
            layout::Node::new(limits.max())
        }

        fn operate(
            &mut self,
            _tree: &mut Tree,
            layout: Layout<'_>,
            _renderer: &Renderer,
            operation: &mut dyn Operation,
        ) {
            operation.container(Some(&Id::new(super::MENU)), layout.bounds());
        }

        fn draw(
            &self,
            _tree: &Tree,
            _renderer: &mut Renderer,
            _theme: &Theme,
            _style: &renderer::Style,
            _layout: Layout<'_>,
            _cursor: mouse::Cursor,
            _viewport: &Rectangle,
        ) {
        }

        fn update(
            &mut self,
            tree: &mut Tree,
            event: &iced::Event,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            _renderer: &Renderer,
            _clipboard: &mut dyn Clipboard,
            shell: &mut Shell<'_, M>,
            _viewport: &Rectangle,
        ) {
            let passing = tree.state.downcast_mut::<Passing>();
            passing.0 = false;
            let iced::Event::Mouse(mouse_event) = event else {
                return;
            };
            if !cursor.is_over(layout.bounds()) {
                return;
            }
            match mouse_event {
                mouse::Event::ButtonPressed(mouse::Button::Right) => {
                    shell.publish(self.message.clone());
                    passing.0 = true;
                }
                mouse::Event::ButtonPressed(_) => {
                    shell.publish(self.message.clone());
                    shell.capture_event();
                }
                _ => shell.capture_event(),
            }
        }

        fn mouse_interaction(
            &self,
            tree: &Tree,
            layout: Layout<'_>,
            cursor: mouse::Cursor,
            _viewport: &Rectangle,
            _renderer: &Renderer,
        ) -> mouse::Interaction {
            if tree.state.downcast_ref::<Passing>().0 || !cursor.is_over(layout.bounds()) {
                mouse::Interaction::None
            } else {
                mouse::Interaction::Idle
            }
        }
    }
}

/// The id of every dimmed layer, by which the tests tell what's under one.
pub const DIMMED: &str = "dimmed";

/// The window dimmed under a dialog or a settings card, in the theme's
/// shade as dark as `dim`'s alpha says ([`crate::style::shade`]), which a
/// click on sends `message`; nothing under it takes one.
pub fn dimmed<'a, M: Clone + 'a>(message: M, dim: Color) -> Element<'a, M> {
    // In the theme's shade, as dark as `dim` says.
    let dim = crate::style::shade(dim.a);
    // The dim fades in as the popup over it opens (`widgets::motion`).
    let layer = container(Space::new())
        .id(Id::new(DIMMED))
        .width(Length::Fill)
        .height(Length::Fill);
    opaque(mouse_area(crate::widgets::motion::dim(layer, dim)).on_press(message))
}

/// `content` with an edge round it `radius` round, drawn over it last: a
/// card whose parts paint their own grounds out to its edge keeps its
/// outline (iced's `clip` cuts to a square, not to the corners).
pub fn edged<'a, M: Clone + 'a>(
    content: impl Into<Element<'a, M>>,
    edge: Color,
    radius: f32,
) -> Element<'a, M> {
    iced::widget::stack![content.into(), Outline { edge, radius }].into()
}

/// An edge alone, over what it's stacked on: it takes no event and shows
/// to an operation as nothing, as it hides nothing.
struct Outline {
    edge: Color,
    radius: f32,
}

impl<M> iced::advanced::Widget<M, iced::Theme, iced::Renderer> for Outline {
    fn size(&self) -> iced::Size<Length> {
        iced::Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _tree: &mut iced::advanced::widget::Tree,
        _renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) -> iced::advanced::layout::Node {
        iced::advanced::layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        _tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout<'_>,
        _cursor: iced::advanced::mouse::Cursor,
        _viewport: &iced::Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        renderer.fill_quad(
            iced::advanced::renderer::Quad {
                bounds: layout.bounds(),
                border: crate::style::edge(self.edge, self.radius),
                ..Default::default()
            },
            Color::TRANSPARENT,
        );
    }
}

impl<'a, M: Clone + 'a> From<Outline> for Element<'a, M> {
    fn from(outline: Outline) -> Self {
        Element::new(outline)
    }
}

/// A menu's panel: the menu's ground in its outline, round corners, the
/// raised shadow.
pub fn menu_panel(theme: &Theme) -> impl Fn(&iced::Theme) -> container::Style + use<> {
    let ground = theme.menu;
    let edge = theme.menu_line;
    move |_| crate::style::panel(ground, edge, 8.0)
}

/// A box of one colour: a line between parts of the window, a bar, a dot.
pub fn bar<'a, M: Clone + 'a>(
    color: Color,
    width: impl Into<Length>,
    height: impl Into<Length>,
) -> container::Container<'a, M> {
    container(Space::new())
        .width(width)
        .height(height)
        .style(move |_| fill(color))
}

/// The line between a menu's groups of rows.
pub fn separator<'a, M: Clone + 'a>(theme: &Theme) -> Element<'a, M> {
    container(bar(theme.line, Length::Fill, 1))
        .padding([4, 0])
        .into()
}

/// The line between a context menu's groups of rows as Discord draws it:
/// 17 px, its line 8 px down.
pub fn menu_separator<'a, M: Clone + 'a>(theme: &Theme) -> Element<'a, M> {
    let line = theme.line;
    container(bar(line, Length::Fill, 1))
        .padding(iced::Padding::ZERO.top(8).bottom(8))
        .into()
}

/// A row of a menu or of a list of choices, as [`App::menu_item`] draws it.
#[derive(Clone)]
pub struct Item<'a> {
    pub label: std::borrow::Cow<'a, str>,
    pub icon: Option<Icon>,
    /// A destructive choice, drawn in the danger colours.
    pub danger: bool,
    /// Room kept for an icon when it has none, so rows line up; a place's
    /// menu keeps none.
    pub slot: bool,
    /// Shown greyed, not to be chosen.
    pub disabled: bool,
    /// A second line under it, in the muted ink: what a device row has
    /// chosen, what a choice does.
    pub subtitle: Option<std::borrow::Cow<'a, str>>,
    pub check: Check,
    /// A picture in its icon's place, as a role's.
    pub picture: Option<iced::widget::image::Handle>,
}

/// What marks a row as chosen: nothing, a tick in the accent in its icon's
/// place with its label bold (the device in use), or a checkbox at its end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Check {
    #[default]
    None,
    Current,
    Box(bool),
    /// It opens a submenu: a chevron at its end.
    Submenu,
    /// A folded section's header: a chevron at its end, pointing right
    /// while it's folded and down while it's open.
    Fold(bool),
}

/// Which light a menu row shows: under the pointer, or only while the menu
/// says (a context menu, whose light the arrow keys move too).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Light {
    Pointer,
    Lit(bool),
}

impl crate::look::Look<'_> {
    /// An empty screen's words, under its icon on a disc, and maybe a
    /// button.
    pub fn empty_screen<'a, M: Clone + 'a>(
        self,
        icon: Icon,
        heading: &'a str,
        words: &'a str,
        offer: Option<(&'a str, M)>,
    ) -> Element<'a, M> {
        let theme = self.theme;
        let raised = theme.raised;
        let mut page = column![
            container(self.glyph(icon, 36, theme.secondary))
                .center(80)
                .style(move |_| rounded(raised, 40)),
            text(heading)
                .size(20)
                .font(BOLD)
                .color(theme.text)
                .align_x(Alignment::Center),
            text(words)
                .size(14)
                .color(theme.secondary)
                .align_x(Alignment::Center),
        ]
        .spacing(10)
        .align_x(Alignment::Center);
        if let Some((label, message)) = offer {
            page = page.push(action(theme, label, Kind::Primary, Some(message)));
        }
        container(page).padding(32).center(Length::Fill).into()
    }

    /// A menu row: 32 px, its icon in a 16 px slot (kept empty without
    /// one, so rows line up), 14 px medium text; the overlay's wash when
    /// lit, or the danger colour with white ink for a destructive row.
    pub fn menu_item<'a, M: Clone + 'a>(
        self,
        item: Item<'a>,
        light: Light,
        press: M,
    ) -> Element<'a, M> {
        self.menu_item_sized(item, light, press, ITEM)
    }

    /// A menu row as a dialog lists its choices, lit by the pointer: one of
    /// the places Tab goes, `role` saying whether it's chosen.
    pub fn choice_item<'a, M: Clone + 'a>(
        self,
        item: Item<'a>,
        role: Role,
        press: M,
    ) -> Element<'a, M> {
        let words = item.label.clone().into_owned();
        let keys = (!item.disabled).then(|| press.clone());
        let danger = item.danger;
        let row = self.menu_item(item, Light::Pointer, press);
        let row = key_row(words, role, self.theme.text, keys, row);
        if danger {
            crate::widgets::near::exact(row)
        } else {
            row
        }
    }

    /// A context menu's row as Discord draws them: 32 px, 34 with an arrow,
    /// 36 with an icon or a tick, 51 with a second line, the plain ones
    /// with 2 px of room under them, so rows with no icon stand 34 apart.
    pub fn context_item<'a, M: Clone + 'a>(
        self,
        item: Item<'a>,
        light: Light,
        press: M,
    ) -> Element<'a, M> {
        let iconic = item.icon.is_some()
            || item.picture.is_some()
            || matches!(item.check, Check::Current | Check::Box(_));
        let height = if item.subtitle.is_some() {
            51.0
        } else if iconic {
            36.0
        } else if matches!(item.check, Check::Submenu | Check::Fold(_)) {
            34.0
        } else {
            ITEM
        };
        let row = self.menu_item_sized(item, light, press, height);
        if iconic {
            row
        } else {
            container(row).padding(iced::Padding::ZERO.bottom(2)).into()
        }
    }

    /// A menu row `height` tall (44 px with a subtitle, or `height` if that
    /// is taller), as the account's popover's 40 px rows.
    pub fn menu_item_sized<'a, M: Clone + 'a>(
        self,
        item: Item<'a>,
        light: Light,
        press: M,
        height: f32,
    ) -> Element<'a, M> {
        let theme = self.theme;
        let lit = light == Light::Lit(true);
        // Discord tints a destructive row under the pointer reddish and
        // leaves its text red.
        let ink = if item.danger {
            theme.danger_text
        } else {
            theme.text
        };
        // A disabled row: the whole of it at .45.
        let fade = if item.disabled { 0.45 } else { 1.0 };
        let ink = crate::style::faded(ink, fade);
        let icon_ink = if item.danger || lit {
            ink
        } else {
            crate::style::faded(theme.secondary, fade)
        };
        let slot = ITEM_ICON as f32;
        let current = item.check == Check::Current;
        let tall = item.subtitle.is_some();
        let mut face = row![].spacing(8).align_y(Alignment::Center);
        match item.icon {
            _ if current => face = face.push(self.glyph(Icon::Check, ITEM_ICON, theme.accent)),
            _ if item.picture.is_some() => {
                if let Some(picture) = item.picture {
                    face = face.push(iced::widget::image(picture).width(slot).height(slot));
                }
            }
            Some(icon) => face = face.push(self.glyph(icon, ITEM_ICON, icon_ink)),
            None if item.slot => face = face.push(Space::new().width(slot).height(slot)),
            None => {}
        }
        // One too long for the menu ends in "…" rather than mid-letter.
        let label = crate::elide::elide(item.label)
            .size(14)
            .font(if current { BOLD } else { MEDIUM })
            .inherit();
        let words: Element<'a, M> = match item.subtitle {
            Some(subtitle) => column![
                label,
                crate::elide::elide(subtitle)
                    .size(12)
                    .color(crate::style::faded(theme.muted, fade))
            ]
            .spacing(3)
            .into(),
            None => label.into(),
        };
        let mut face = face.push(container(words).width(Length::Fill).clip(true));
        if let Check::Box(ticked) = item.check {
            face = face.push(self.checkbox(ticked, lit));
        }
        if item.check == Check::Submenu {
            face = face.push(self.glyph(Icon::ChevronRight, SUBMENU_ARROW, theme.text));
        }
        if let Check::Fold(open) = item.check {
            let chevron = if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            face = face.push(self.glyph(chevron, SUBMENU_ARROW, theme.text));
        }
        let height = if tall { height.max(44.0) } else { height };
        let face = container(face)
            .height(Length::Fill)
            .align_y(Alignment::Center);
        let light_fill = if item.danger {
            crate::style::faded(theme.danger, 0.1)
        } else {
            theme.wash(0.06)
        };
        button(face)
            .padding([0, 8])
            .width(Length::Fill)
            .height(height)
            .on_press_maybe((!item.disabled).then_some(press))
            .style(move |_, status| {
                let on = match light {
                    Light::Pointer => lights(status),
                    Light::Lit(lit) => lit,
                } && !matches!(status, button::Status::Disabled);
                button::Style {
                    background: on.then(|| light_fill.into()),
                    text_color: ink,
                    border: Border::default().rounded(4),
                    ..Default::default()
                }
            })
            .into()
    }

    /// A menu row's checkbox: 18 px, the accent's with a tick in it while
    /// ticked, else an outline in the muted ink, or the text's while its
    /// row is lit.
    pub fn checkbox<'a, M: Clone + 'a>(self, ticked: bool, lit: bool) -> Element<'a, M> {
        let theme = self.theme;
        let (accent, edge) = (theme.accent, if lit { theme.text } else { theme.muted });
        let tick: Element<'a, M> = if ticked {
            self.glyph(Icon::Tick, 12, theme.on_accent).into()
        } else {
            Space::new().into()
        };
        crate::widgets::motion::tick(container(tick).center(18), ticked, accent, edge)
    }
}

/// An icon button: a square face lit under the pointer, its label in the
/// window's tooltip (none for an empty label), greyed and faint without a
/// message. Made by
/// [`Look::icon_button`](crate::look::Look::icon_button), 28 px across with
/// an 18 px glyph in the secondary ink until told otherwise.
#[must_use]
pub struct IconButton<'a, M> {
    look: crate::look::Look<'a>,
    face: Face,
    ink: Option<Color>,
    label: std::borrow::Cow<'a, str>,
    message: Option<M>,
    side: f32,
    glyph: u32,
    ground: Ground,
    radius: f32,
    below: bool,
    tipped: bool,
}

enum Face {
    Icon(Icon),
    /// A face of its own, which shows once.
    Own(Option<crate::widgets::Pic>),
}

#[derive(Clone, Copy)]
enum Ground {
    /// None at rest, the overlay's wash under the pointer.
    Clear,
    /// Its own ground, a tenth of the overlay lighter under the pointer.
    Filled(Color),
    /// Destructive: red on a red wash under the pointer, on a ground at
    /// rest or none.
    Danger(Option<Color>),
}

impl<'a> crate::look::Look<'a> {
    /// An icon button showing `icon`; see [`IconButton`].
    pub fn icon_button<M: Clone>(
        self,
        icon: Icon,
        label: impl Into<std::borrow::Cow<'a, str>>,
        message: impl Into<Option<M>>,
    ) -> IconButton<'a, M> {
        IconButton {
            look: self,
            face: Face::Icon(icon),
            ink: None,
            label: label.into(),
            message: message.into(),
            side: 28.0,
            glyph: 18,
            ground: Ground::Clear,
            radius: 6.0,
            below: false,
            tipped: true,
        }
    }

    /// An icon button showing `face` of its own, `side` across.
    pub fn face_button<M: Clone>(
        self,
        face: crate::widgets::Pic,
        side: f32,
        label: impl Into<std::borrow::Cow<'a, str>>,
        message: impl Into<Option<M>>,
    ) -> IconButton<'a, M> {
        IconButton {
            face: Face::Own(Some(face)),
            side,
            ..self.icon_button(Icon::X, label, message)
        }
    }
}

impl<'a, M: Clone + 'a> IconButton<'a, M> {
    /// `side` across, its glyph `glyph` square.
    pub fn size(mut self, side: f32, glyph: u32) -> Self {
        self.side = side;
        self.glyph = glyph;
        self
    }

    /// The glyph in `ink` rather than the secondary ink.
    pub fn ink(mut self, ink: Color) -> Self {
        self.ink = Some(ink);
        self
    }

    /// On a ground of its own, as `IconButton` with a `fill`.
    pub fn fill(mut self, fill: Color) -> Self {
        self.ground = Ground::Filled(fill);
        self
    }

    /// Destructive, as `IconButton` with `danger`, on `fill` or no ground.
    pub fn danger(mut self, fill: Option<Color>) -> Self {
        self.ground = Ground::Danger(fill);
        self
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// Its tip below it, as the header's (`tip-side: 2`), not above.
    pub fn below(mut self) -> Self {
        self.below = true;
        self
    }

    /// Without its tip unless `tipped`, as while it would cover the menu the
    /// button opened: its label still names it to the keys and a screen
    /// reader, which an empty one wouldn't.
    pub fn tipped(mut self, tipped: bool) -> Self {
        self.tipped = tipped;
        self
    }
}

impl<'a, M: Clone + 'a> From<IconButton<'a, M>> for Element<'a, M> {
    fn from(icon_button: IconButton<'a, M>) -> Self {
        let IconButton {
            look,
            mut face,
            ink,
            label,
            message,
            side,
            glyph,
            ground,
            radius,
            below,
            tipped,
        } = icon_button;
        let theme = look.theme;
        let enabled = message.is_some();
        let rest_ink = ink.unwrap_or(if enabled || matches!(ground, Ground::Clear) {
            theme.secondary
        } else {
            theme.faint
        });
        // A face of its own shows once: a destructive button, whose lit
        // face is its glyph again in red, has none.
        let mut face_in = |ink: Color| match &mut face {
            Face::Icon(icon) => look.glyph(*icon, glyph, ink).boxed(side),
            Face::Own(own) => own
                .take()
                .expect("a face of its own shows once")
                .boxed(side),
        };
        let pressed = |face, style| {
            button(face)
                .padding(0)
                .width(side)
                .height(side)
                .on_press_maybe(message.clone())
                .style(style)
        };
        let shown: Element<'a, M> = match ground {
            Ground::Clear => pressed(
                face_in(rest_ink),
                pressed_style(None, theme.wash(0.1), theme.wash(0.16), radius),
            )
            .into(),
            Ground::Filled(fill) => {
                let lighter = |by: f32| {
                    if enabled {
                        crate::theme::mix(fill, theme.overlay, 1.0 - by)
                    } else {
                        fill
                    }
                };
                pressed(
                    face_in(rest_ink),
                    pressed_style(Some(fill), lighter(0.1), lighter(0.16), radius),
                )
                .into()
            }
            Ground::Danger(fill) => {
                let ground = fill.unwrap_or_default();
                let rest = pressed(
                    face_in(rest_ink),
                    pressed_style(fill, ground, ground, radius),
                );
                if enabled {
                    let red = |alpha: f32| Color {
                        a: alpha,
                        ..theme.danger
                    };
                    let lit = pressed(
                        face_in(theme.danger),
                        pressed_style(Some(red(0.16)), red(0.16), red(0.26), radius),
                    );
                    crate::widgets::Hover::new(rest, lit).into()
                } else {
                    rest.into()
                }
            }
        };
        let shown = press(label.to_string(), Role::Button, theme.text, message.clone())
            .round(radius, 1.0)
            .wrap(shown);
        // An X takes something away, unless it's said to close or dismiss.
        let takes = matches!(face, Face::Icon(Icon::X))
            && !label.starts_with(crate::i18n::tr("Close"))
            && label != crate::i18n::tr("Dismiss");
        let shown = if takes || matches!(ground, Ground::Danger(_)) {
            crate::widgets::near::exact(shown)
        } else {
            shown
        };
        if label.is_empty() || !tipped {
            return shown;
        }
        let side = if below {
            iced::widget::tooltip::Position::Bottom
        } else {
            iced::widget::tooltip::Position::Top
        };
        iced::widget::tooltip(shown, tip(theme, label), side)
            .gap(6)
            .into()
    }
}

/// `child` at `x`, `y` from its layer's corner, for the layers of a stack.
pub fn placed<'a, M: Clone + 'a>(
    child: impl Into<Element<'a, M>>,
    x: f32,
    y: f32,
) -> Element<'a, M> {
    container(child)
        .padding(iced::Padding {
            top: y,
            left: x,
            ..iced::Padding::ZERO
        })
        .into()
}

/// A count pill's metrics: its height, its text's size, and the room each
/// side of the text.
#[derive(Clone, Copy)]
pub struct Count {
    pub height: f32,
    pub size: f32,
    pub pad: f32,
}

/// The mention count on a tile: 14 px, 10 px bold, on a 3 px ring.
pub const RAIL_COUNT: Count = Count {
    height: 14.0,
    size: 10.0,
    pad: 3.5,
};
/// A channel's count of mentions: 15 px, 10 px bold.
pub const ROW_COUNT: Count = Count {
    height: 15.0,
    size: 10.0,
    pad: 4.0,
};
/// An inbox row's count of mentions: 14 px, 10 px bold.
pub const INBOX_COUNT: Count = Count {
    height: 14.0,
    size: 10.0,
    pad: 4.0,
};

/// A count as a badge shows it: nothing for none, and at most "99+".
pub fn count_badge(count: u64) -> String {
    match count {
        0 => String::new(),
        count if count > 99 => "99+".into(),
        count => count.to_string(),
    }
}

/// A count in a red pill, as the rail's mentions (on a ring of the rail's
/// colour) and a channel's show; at least as wide as it's tall.
pub fn count_pill<'a, M: Clone + 'a>(
    theme: &Theme,
    count: &str,
    look: Count,
    ring: Option<Color>,
) -> Element<'a, M> {
    let [danger, ..] = crate::theme::faces(theme.danger, theme.danger_hover, theme.on_danger);
    let number = text(count.to_owned())
        .size(look.size)
        .font(BOLD)
        .color(theme.on_danger)
        .wrapping(text::Wrapping::None);
    let pill = container(number)
        .padding([0.0, look.pad])
        .height(look.height)
        .align_y(Alignment::Center)
        .align_x(Alignment::Center);
    let pill = if count.chars().count() < 2 {
        pill.width(look.height)
    } else {
        pill
    };
    let pill = pill.style(move |_| rounded(danger, look.height / 2.0));
    match ring {
        Some(ring) => container(pill)
            .padding(3)
            .style(move |_| rounded(ring, look.height / 2.0 + 3.0))
            .into(),
        None => pill.into(),
    }
}

/// Discord's red LIVE tag, 16 px tall: beside someone in a voice channel,
/// on a tile's name, in the dock. With `press` it's a button that watches
/// the stream, lit under the pointer.
pub fn live_pill<'a, M: Clone + 'a>(theme: &Theme, press: Option<M>) -> Element<'a, M> {
    let [rest, lit, _] = crate::theme::faces(theme.danger, theme.danger_hover, theme.on_danger);
    let face = container(
        text(crate::i18n::tr("LIVE"))
            .size(10)
            .font(BOLD)
            .color(theme.on_danger),
    )
    .padding([0, 5])
    .height(16)
    .align_y(Alignment::Center);
    match press {
        Some(press) => {
            let pill = button(face)
                .padding(0)
                .on_press(press.clone())
                .style(move |_, status| button::Style {
                    background: Some(if lights(status) { lit } else { rest }.into()),
                    border: Border::default().rounded(8),
                    ..Default::default()
                });
            let watch = crate::i18n::tr("Watch Stream");
            crate::widgets::press::press(
                watch,
                crate::widgets::press::Role::Button,
                theme.text,
                Some(press),
            )
            .round(8.0, 1.0)
            .wrap(pill)
        }
        None => face.style(move |_| rounded(rest, 8)).into(),
    }
}

/// A heading over a group of a menu's choices, as the share menu's
/// "SCREENS": 12 px bold in the muted ink.
pub fn heading<'a, M: Clone + 'a>(theme: &Theme, label: &'a str, top: f32) -> Element<'a, M> {
    container(text(label).size(12).font(BOLD).color(theme.muted))
        .padding(iced::Padding {
            top,
            right: 0.0,
            bottom: 4.0,
            left: 8.0,
        })
        .into()
}

/// How many of a slider's steps Page Up and Page Down go at once.
const LEAP: i32 = 4;

/// A volume slider: its label and the value as a percentage over a 4 px
/// track, the accent filling it up to a round handle in the text's colour.
/// Past 100% (a `maximum` over it) it marks 100%, where the handle's middle
/// is then, and snaps to it within four points or three px. The track, and
/// how it's moved, are `widgets::level`'s.
pub struct Slider<'a, M> {
    label: std::borrow::Cow<'a, str>,
    value: u32,
    maximum: u32,
    on_change: Box<dyn Fn(u32) -> M + 'a>,
    on_release: Option<M>,
    step: u32,
    shown: Option<String>,
    mark: bool,
    /// The value can be typed, sending this with it.
    typed: Option<Box<dyn Fn(u32) -> M + 'a>>,
    /// What follows the value: `%` unless set.
    unit: &'a str,
    /// What a double click or a right click puts back.
    reset: Option<u32>,
    /// The wheel turns it, without Ctrl too.
    wheels: bool,
}

/// A [`Slider`] for `value` out of `maximum`.
pub fn slider<'a, M: Clone + 'a>(
    label: impl Into<std::borrow::Cow<'a, str>>,
    value: u32,
    maximum: u32,
    on_change: impl Fn(u32) -> M + 'a,
) -> Slider<'a, M> {
    let label: std::borrow::Cow<'a, str> = label.into();
    crate::form::note_name(&label);
    Slider {
        label,
        value: value.min(maximum),
        maximum,
        on_change: Box::new(on_change),
        on_release: None,
        step: 5,
        shown: None,
        mark: maximum > 100,
        typed: None,
        unit: "%",
        reset: None,
        wheels: false,
    }
}

impl<'a, M: Clone + 'a> Slider<'a, M> {
    /// What's sent when the drag or the keys let go of it, when it's kept.
    pub fn on_release(mut self, message: M) -> Self {
        self.on_release = Some(message);
        self
    }

    /// How far a step goes; 5 unless set.
    pub fn step(mut self, step: u32) -> Self {
        self.step = step;
        self
    }

    /// The value as shown, in place of its percentage.
    pub fn shown(mut self, shown: String) -> Self {
        self.shown = Some(shown);
        self
    }

    /// Its percentage can be typed in a field in place of the label's: each
    /// value typed is a change, within the slider's, and `on_typed` is sent
    /// once with the last, when it's kept.
    pub fn typed(mut self, on_typed: impl Fn(u32) -> M + 'a) -> Self {
        self.typed = Some(Box::new(on_typed));
        self
    }

    /// What follows the value, such as `px`, in place of `%`.
    pub fn unit(mut self, unit: &'a str) -> Self {
        self.unit = unit;
        self
    }

    /// What a double click, a right click or a click with Ctrl on its track
    /// puts back; nothing unless set.
    pub fn resets(mut self, reset: u32) -> Self {
        self.reset = Some(reset.min(self.maximum));
        self
    }

    /// The wheel over its track turns it without Ctrl, where it's in no
    /// page the wheel should scroll.
    pub fn wheels(mut self) -> Self {
        self.wheels = true;
        self
    }

    /// Whether 100% is marked and snapped to; past 100% unless set.
    pub fn mark(mut self, mark: bool) -> Self {
        self.mark = mark;
        self
    }

    pub fn view(self, theme: &Theme) -> Element<'a, M> {
        let Slider {
            label,
            value,
            maximum,
            on_change,
            on_release,
            step,
            shown,
            mark,
            typed,
            unit,
            reset,
            wheels,
        } = self;
        let on_change: std::rc::Rc<dyn Fn(u32) -> M + 'a> = on_change.into();
        let said = match &shown {
            Some(shown) => format!("{label}, {shown}"),
            None => format!("{label}, {value}{unit}"),
        };
        let by = |by| on_change(stepped(value, by, step, maximum, mark));
        let keys = press(said, Role::Slider, theme.text, None)
            .choices(
                (value > 0).then(|| by(-1)),
                (value < maximum).then(|| by(1)),
            )
            .ends(
                (value > 0).then(|| on_change(0)),
                (value < maximum).then(|| on_change(maximum)),
            )
            .leaps(
                (value > 0).then(|| by(-LEAP)),
                (value < maximum).then(|| by(LEAP)),
            )
            .releases(on_release.clone())
            .round(4.0, 2.0);
        let label = text(label)
            .size(14)
            .font(MEDIUM)
            .color(theme.secondary)
            .width(Length::Fill);
        let head: Element<'a, M> = match typed {
            Some(typed) => {
                let (field, line, ink, accent) =
                    (theme.field, theme.line, theme.text, theme.accent);
                let build = move |typed: &str| -> Element<'a, Typing> {
                    iced::widget::text_input("", typed)
                        .on_input(Typing::Text)
                        .on_submit(Typing::Enter)
                        .size(14)
                        .font(MEDIUM)
                        .padding([2, 6])
                        .width(48)
                        .align_x(iced::alignment::Horizontal::Right)
                        .style(move |_, status| iced::widget::text_input::Style {
                            background: field.into(),
                            border: if matches!(
                                status,
                                iced::widget::text_input::Status::Focused { .. }
                            ) {
                                crate::high_contrast_focus::focused(
                                    Border::default().rounded(4).width(1).color(accent),
                                )
                            } else {
                                Border::default().rounded(4).width(1).color(line)
                            },
                            icon: ink,
                            placeholder: ink,
                            value: ink,
                            selection: Color { a: 0.35, ..accent },
                        })
                        .into()
                };
                let input = Element::from(Typed::new(
                    value,
                    (maximum, step),
                    on_change.clone(),
                    typed,
                    build,
                ));
                row![
                    label,
                    input,
                    text(unit).size(14).font(MEDIUM).color(theme.text)
                ]
                .spacing(4)
                .align_y(iced::Alignment::Center)
                .into()
            }
            None => row![
                label,
                text(shown.unwrap_or_else(|| format!("{value}{unit}")))
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.text),
            ]
            .into(),
        };
        let track = Track {
            value,
            maximum,
            step,
            mark,
            reset,
            wheels,
            on_change,
            on_release,
            paint: Paint {
                fill: theme.accent,
                rest: theme.field,
                handle: theme.text,
                mark: theme.secondary,
            },
            moved: false,
        };
        column![head, keys.wrap(track)].spacing(6).into()
    }
}

/// A round control of the call's: 52 px across on `fill`, its glyph 22 px
/// in `ink`, lifted under the pointer; its label in a tooltip over it.
pub fn round_button<'a, M: Clone + 'a>(
    face: impl Into<Element<'a, M>>,
    label: impl text::IntoFragment<'a>,
    fill: Color,
    theme: &Theme,
    message: Option<M>,
) -> Element<'a, M> {
    round_button_of(face, label, fill, theme, message, ROUND)
}

/// A [`round_button`] `side` across, where a row has less room or the
/// button sits on a face.
pub fn round_button_of<'a, M: Clone + 'a>(
    face: impl Into<Element<'a, M>>,
    label: impl text::IntoFragment<'a>,
    fill: Color,
    theme: &Theme,
    message: Option<M>,
    side: f32,
) -> Element<'a, M> {
    let lit = crate::theme::mix(fill, theme.overlay, 0.9);
    let enabled = message.is_some();
    let label = label.into_fragment();
    let keys =
        press(label.to_string(), Role::Button, theme.text, message.clone()).round(side / 2.0, 2.0);
    let face = button(iced::widget::container(face).center(side))
        .padding(0)
        .width(side)
        .height(side)
        .on_press_maybe(message)
        .style(move |_, status| button::Style {
            background: Some(if enabled && lights(status) { lit } else { fill }.into()),
            border: Border::default().rounded(side / 2.0),
            ..Default::default()
        });
    iced::widget::tooltip(
        keys.wrap(face),
        tip(theme, label),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// A call control's side and its glyph's.
pub const ROUND: f32 = 52.0;
pub const ROUND_GLYPH: u32 = 22;

/// A button with its label under it, as the one that answers a call: a 64
/// by 48 pill of `fill`, darker under the pointer, its icon in white.
pub fn call_button<'a, M: Clone + 'a>(
    face: crate::widgets::Pic,
    label: &'a str,
    fill: Color,
    theme: &Theme,
    message: Option<M>,
) -> Element<'a, M> {
    let lit = crate::theme::mix(fill, Color::BLACK, 0.85);
    let opacity = if message.is_some() { 1.0 } else { 0.5 };
    let keys = press(label, Role::Button, theme.text, message.clone()).round(24.0, 2.0);
    let pill = button(face.boxed(Length::Fill))
        .padding(0)
        .width(64)
        .height(48)
        .on_press_maybe(message)
        .style(move |_, status| button::Style {
            background: Some(
                crate::style::faded(if lights(status) { lit } else { fill }, opacity).into(),
            ),
            border: Border::default().rounded(24),
            ..Default::default()
        });
    column![
        keys.wrap(pill),
        text(label)
            .size(14)
            .color(crate::style::faded(theme.secondary, opacity))
    ]
    .spacing(6)
    .align_x(Alignment::Center)
    .into()
}

/// One of the dock's wide buttons, as Discord Phoenix's: 32 px tall, its
/// icon in the middle, a step lighter than the raised ground, lighter
/// again while what it starts is on; its label in a tooltip. With a
/// `flame` (Themes' Flaming buttons) it's dark in its fire instead
/// ([`crate::widgets::flames`]), golden while on.
pub fn dock_button<'a, M: Clone + 'a>(
    face: impl Into<Element<'a, M>>,
    label: impl text::IntoFragment<'a>,
    on: bool,
    theme: &Theme,
    message: Option<M>,
    flame: Option<crate::widgets::flames::Flame>,
) -> Element<'a, M> {
    // A step lighter than the card under it in every theme, as Phoenix's
    // default button is on its card, and lighter again while on.
    let lighter = |by: f32| crate::theme::mix(theme.raised, theme.overlay, 1.0 - by);
    let grounds = if on {
        (lighter(0.1), lighter(0.14))
    } else {
        (lighter(0.04), lighter(0.08))
    };
    wide_button(face, label, grounds, theme, message, flame)
}

/// [`dock_button`] for stopping what's on, as Discord's share button is
/// while this account streams: a red ground, redder under the pointer,
/// under its icon drawn red by the caller; crimson fire with a `flame`.
pub fn dock_stop_button<'a, M: Clone + 'a>(
    face: impl Into<Element<'a, M>>,
    label: impl text::IntoFragment<'a>,
    theme: &Theme,
    message: Option<M>,
    flame: Option<crate::widgets::flames::Flame>,
) -> Element<'a, M> {
    let red = |alpha: f32| Color {
        a: alpha,
        ..theme.danger
    };
    let grounds = (red(0.16), red(0.26));
    crate::widgets::near::exact(wide_button(face, label, grounds, theme, message, flame))
}

/// The dock's wide button on its `(rest, lit)` grounds, or in its fire.
fn wide_button<'a, M: Clone + 'a>(
    face: impl Into<Element<'a, M>>,
    label: impl text::IntoFragment<'a>,
    (rest, lit): (Color, Color),
    theme: &Theme,
    message: Option<M>,
    flame: Option<crate::widgets::flames::Flame>,
) -> Element<'a, M> {
    let enabled = message.is_some();
    let label = label.into_fragment();
    let keys = press(label.to_string(), Role::Button, theme.text, message.clone()).round(8.0, 2.0);
    let face = button(iced::widget::container(face).center(Length::Fill))
        .padding(0)
        .width(Length::Fill)
        .height(32)
        .on_press_maybe(message)
        .style(move |_, status| button::Style {
            // The fire draws its own ground.
            background: flame
                .is_none()
                .then(|| if enabled && lights(status) { lit } else { rest }.into()),
            border: Border::default().rounded(8),
            ..Default::default()
        });
    let face: Element<'a, M> = match flame {
        Some(flame) => crate::widgets::flames::flames(face, flame.radius(8.0).enabled(enabled)),
        None => face.into(),
    };
    iced::widget::tooltip(
        keys.wrap(face),
        tip(theme, label),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// A row of choices, one chosen: on the sunken ground, the chosen one
/// raised in the active colour, which slides to another as it's chosen
/// (`widgets::motion::thumb`), and bold. In a column narrower than the row
/// it goes on more lines, as its words need.
pub fn choices<'a, M: Clone + 'a>(
    theme: &Theme,
    options: &[&'a str],
    current: usize,
    on_choose: impl Fn(usize) -> M,
) -> Element<'a, M> {
    choice_row(theme, options, current, 360.0, on_choose)
}

/// [`choices`] that can't be changed now, greyed.
pub fn choices_off<'a, M: Clone + 'a>(
    theme: &Theme,
    options: &[&'a str],
    current: usize,
) -> Element<'a, M> {
    let inks = ChoiceInks {
        text: theme.muted,
        secondary: theme.faint,
        hover: theme.hover,
        sunken: theme.sunken,
        active: theme.active,
    };
    choice_row_of(inks, options.to_vec(), current, 360.0, Vec::new())
}

/// [`choices`] at most `widest` across, for a row of many.
pub fn choices_within<'a, M: Clone + 'a>(
    theme: &Theme,
    options: &[&'a str],
    current: usize,
    widest: f32,
    on_choose: impl Fn(usize) -> M,
) -> Element<'a, M> {
    choice_row(theme, options, current, widest, on_choose)
}

fn choice_row<'a, M: Clone + 'a>(
    theme: &Theme,
    options: &[&'a str],
    current: usize,
    widest: f32,
    on_choose: impl Fn(usize) -> M,
) -> Element<'a, M> {
    let inks = ChoiceInks {
        text: theme.text,
        secondary: theme.secondary,
        hover: theme.hover,
        sunken: theme.sunken,
        active: theme.active,
    };
    let picks = (0..options.len()).map(on_choose).collect();
    choice_row_of(inks, options.to_vec(), current, widest, picks)
}

/// The row itself, each of `options` sending its own of `picks`: none, it
/// can't be pressed.
fn choice_row_of<'a, M: Clone + 'a>(
    inks: ChoiceInks,
    options: Vec<&'a str>,
    current: usize,
    widest: f32,
    picks: Vec<M>,
) -> Element<'a, M> {
    // Laid out in the room its column has, which a small or a zoomed window
    // makes narrower than `widest`.
    iced::widget::responsive(move |room| {
        choice_lines(inks, &options, current, widest.min(room.width), &picks)
    })
    .height(Length::Shrink)
    .into()
}

/// The theme's colours a row of choices draws with.
#[derive(Clone, Copy)]
struct ChoiceInks {
    text: Color,
    secondary: Color,
    hover: Color,
    sunken: Color,
    active: Color,
}

/// [`choice_row`]'s lines in `widest`, each of `options` sending its own
/// of `picks`.
fn choice_lines<'a, M: Clone + 'a>(
    inks: ChoiceInks,
    options: &[&'a str],
    current: usize,
    widest: f32,
    picks: &[M],
) -> Element<'a, M> {
    // Words that wouldn't fit `widest` at 14 px (a language with longer
    // ones) come a little smaller, down to 12 px; past that the choices
    // go on more lines, at 14 px, rather than shrink further or spill out
    // of their buttons.
    let wide = |option: &&str| option.chars().count() as f32 * 8.2 + 14.0;
    let need: f32 =
        options.iter().map(wide).sum::<f32>() + 3.0 * options.len().saturating_sub(1) as f32 + 6.0;
    let fits = need * 12.0 / 14.0 <= widest;
    let size = if fits {
        (14.0 * (widest / need.max(1.0)).min(1.0)).max(12.0).floor()
    } else {
        14.0
    };
    let mut lines: Vec<Vec<usize>> = vec![Vec::new()];
    let mut used = 6.0;
    for (index, option) in options.iter().enumerate() {
        let take = wide(option) + 3.0;
        let line = lines.last_mut().expect("there's always a line");
        if !fits && !line.is_empty() && used + take > widest {
            lines.push(vec![index]);
            used = 6.0 + take;
        } else {
            line.push(index);
            used += take;
        }
    }
    let count = lines.len();
    // Where each choice's button is: its line, how far along it starts and
    // how wide it is, in the parts its line is shared in, and that line's
    // parts and how many are before it and in all.
    let part = |index: usize| options[index].chars().count() as u16 + 3;
    let place = lines.iter().enumerate().find_map(|(at, line)| {
        let before = line.iter().position(|index| *index == current)?;
        let parts = |line: &[usize]| {
            line.iter()
                .map(|index| f32::from(part(*index)))
                .sum::<f32>()
        };
        Some((
            at as f32,
            before as f32,
            line.len() as f32 - 1.0,
            parts(&line[..before]),
            f32::from(part(current)),
            parts(line),
        ))
    });
    let key = {
        use std::hash::{Hash as _, Hasher as _};
        let mut hasher = std::hash::DefaultHasher::new();
        options.hash(&mut hasher);
        hasher.finish()
    };
    let mut rows = column![].spacing(3).padding(3);
    for line in lines {
        let mut row = row![].spacing(3).height(30);
        for index in line {
            let option = &options[index];
            let chosen = index == current;
            let hover = inks.hover;
            let (ink, lit_ink) = if chosen {
                (inks.text, inks.text)
            } else {
                (inks.secondary, inks.text)
            };
            let font = if chosen { BOLD } else { MEDIUM };
            // Alone on its line and longer than it: its start and "…".
            let words: Element<'a, M> = if wide(option) > widest {
                crate::elide::elide(*option)
                    .size(size)
                    .font(font)
                    .inherit()
                    .into()
            } else {
                text(*option)
                    .size(size)
                    .font(font)
                    .wrapping(text::Wrapping::None)
                    .into()
            };
            row = row.push(
                button(
                    container(words)
                        .center_x(Length::Fill)
                        .height(Length::Fill)
                        .align_y(Alignment::Center),
                )
                .padding([0, 4])
                .width(Length::FillPortion(part(index)))
                .height(Length::Fill)
                .on_press_maybe(picks.get(index).cloned())
                .style(move |_, status| {
                    let lit = lights(status);
                    button::Style {
                        // The chosen one's ground slides under them.
                        background: (lit && !chosen).then(|| hover.into()),
                        text_color: if lit { lit_ink } else { ink },
                        border: Border::default().rounded(6),
                        ..Default::default()
                    }
                }),
            );
        }
        rows = rows.push(row);
    }
    let sunken = inks.sunken;
    let rows: Element<'a, M> = match place {
        Some((line, before, gaps, skipped, own, all)) => crate::widgets::motion::thumb(
            rows,
            move |size| {
                let room = (size.width - 6.0 - 3.0 * gaps).max(0.0);
                iced::Rectangle {
                    x: 3.0 + 3.0 * before + room * skipped / all,
                    y: 3.0 + 33.0 * line,
                    width: room * own / all,
                    height: 30.0,
                }
            },
            current,
            inks.active,
            6.0,
            key,
        ),
        None => rows.into(),
    };
    let face = container(rows)
        .height(33.0 * count as f32 + 3.0)
        .max_width(widest)
        .style(move |_| rounded(sunken, 8));
    // One place for the keys, in which the arrows choose.
    let chosen = options.get(current).copied().unwrap_or_default();
    let role = Role::Choice {
        at: current.saturating_add(1),
        of: options.len(),
    };
    let before = current
        .checked_sub(1)
        .and_then(|before| picks.get(before))
        .cloned();
    let after = picks.get(current.saturating_add(1)).cloned();
    press(chosen, role, inks.text, None)
        .choices(before, after)
        .round(8.0, 1.0)
        .wrap(face)
}

/// A tab with a bar under it while chosen (the full profile's, the voice
/// details'): its words `height` tall over a 2 px bar, `ink` while chosen
/// or under the pointer, `rest` otherwise, bold while chosen and in
/// `rest_font` otherwise.
pub struct Tab<'a> {
    pub label: &'a str,
    pub chosen: bool,
    pub ink: Color,
    pub rest: Color,
    pub bar: Color,
    pub height: f32,
    pub rest_font: iced::Font,
}

pub fn tab<'a, M: Clone + 'a>(tab: Tab<'a>, message: M) -> Element<'a, M> {
    let Tab {
        label,
        chosen,
        ink,
        rest,
        bar,
        height,
        rest_font,
    } = tab;
    let words = text(label)
        .size(14)
        .font(if chosen { BOLD } else { rest_font })
        .wrapping(text::Wrapping::None);
    let keys = press(label, Role::Button, ink, Some(message.clone())).round(4.0, 1.0);
    let face = button(
        column![
            container(words).height(height).align_y(Alignment::Center),
            crate::widgets::motion::underline::<M>(
                Space::new().width(Length::Fill).height(2),
                chosen,
                bar,
            ),
        ]
        .width(Length::Shrink),
    )
    .padding(0)
    .on_press(message)
    .style(move |_, status| button::Style {
        text_color: if chosen || lights(status) { ink } else { rest },
        ..Default::default()
    });
    keys.wrap(face)
}
