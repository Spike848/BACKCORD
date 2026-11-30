//! The frame of a server's and a channel's settings: a card over the
//! dimmed window, the pages down its left on the sidebar's ground under
//! their groups' headings, the chosen page on the right with the round
//! close button and "ESC" beside it, and an editor's bar over the page's
//! foot. Settings' own card shares the [`backdrop`] and the [`nav_row`].

use crate::widgets::scroll_view;
use std::borrow::Cow;

use iced::{
    Alignment, Border, Color, Element, Length, Padding,
    widget::{button, column, container, opaque, row, stack, text},
};

use crate::look::Look;
use crate::{
    controls::{self, lights},
    fonts::{BOLD, MEDIUM},
    form,
    icons::Icon,
    style::{corners, rounded, scrollbar},
};

/// How far the card sits in from the window's edges each side (96 px in
/// all), and its widest.
pub const MARGIN: f32 = 48.0;
pub const WIDEST: f32 = 1400.0;
/// The card's corners, and the editor's bar's.
pub const RADIUS: f32 = 12.0;
pub const BAR_RADIUS: f32 = 8.0;
/// How dark the window goes under a card.
pub const DIM: Color = Color {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.7,
};
/// The pages' column and a page's row in it, as a channel's row.
const NAV: f32 = 232.0;
const NAV_TOP: f32 = 56.0;
pub const ROW: f32 = 32.0;
/// The page: at most this wide, so far in from the card's edges.
const COLUMN: f32 = 660.0;
const LEFT: f32 = 40.0;
const RIGHT: f32 = 96.0;
const TOP: f32 = 56.0;
/// Below the page, more while the bar covers its foot.
const BOTTOM: f32 = 56.0;
const BOTTOM_BAR: f32 = 140.0;
/// The bar at its widest, and how far it floats in from the page's edges.
const BAR: f32 = 700.0;
const BAR_INSET: f32 = 24.0;
/// The close button, and the column it sits in at the card's right.
const CLOSE: f32 = 36.0;
const CLOSE_COLUMN: f32 = 56.0;

/// A row of the pages' column.
pub enum Nav<'a, M> {
    /// A group's heading, in capitals.
    Heading(Cow<'a, str>),
    /// A line between groups.
    Line,
    Page {
        label: Cow<'a, str>,
        icon: Icon,
        selected: bool,
        /// Red, as Delete Server and Delete Channel.
        danger: bool,
        press: M,
    },
}

/// A settings frame being built: [`sheet`], then what goes over its page.
pub struct Sheet<'a, M> {
    nav: Vec<Nav<'a, M>>,
    page: Element<'a, M>,
    close: M,
    label: &'a str,
    bar: Option<Element<'a, M>>,
    fill: bool,
}

/// A frame of `nav` and `page`; `close` closes it (the button, Escape's
/// owner, a click outside), `label` names what it is (crate::i18n::tr("Server settings")).
pub fn sheet<'a, M: Clone + 'a>(
    nav: Vec<Nav<'a, M>>,
    page: impl Into<Element<'a, M>>,
    close: M,
    label: &'a str,
) -> Sheet<'a, M> {
    Sheet {
        nav,
        page: page.into(),
        close,
        label,
        bar: None,
        fill: false,
    }
}

impl<'a, M: Clone + 'a> Sheet<'a, M> {
    /// An editor's bar over the page's foot, once something changed.
    pub fn bar(mut self, bar: Option<Element<'a, M>>) -> Self {
        self.bar = bar;
        self
    }

    /// The page takes the frame's height and scrolls its own list, rather
    /// than the frame scrolling it.
    pub fn fill(mut self, fill: bool) -> Self {
        self.fill = fill;
        self
    }

    pub fn view(self, look: Look<'a>) -> Element<'a, M> {
        let theme = look.theme;
        let bottom = if self.bar.is_some() {
            BOTTOM_BAR
        } else {
            BOTTOM
        };
        let padding = Padding {
            top: TOP,
            right: RIGHT,
            bottom,
            left: LEFT,
        };
        let column_ = container(self.page)
            .max_width(COLUMN)
            .width(Length::Fill)
            .height(if self.fill {
                Length::Fill
            } else {
                Length::Shrink
            });
        let body: Element<'a, M> = if self.fill {
            container(column_)
                .padding(padding)
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        } else {
            scroll_view(container(column_).padding(padding).width(Length::Fill))
                .id(iced::widget::Id::new(PAGE))
                .style(scrollbar(theme))
                .height(Length::Fill)
                .into()
        };
        let close = column![
            controls_close(look, self.label, self.close.clone()),
            text("ESC")
                .size(12)
                .font(BOLD)
                .color(theme.muted)
                .width(Length::Fill)
                .align_x(Alignment::Center),
        ]
        .spacing(6)
        .width(CLOSE_COLUMN)
        .align_x(Alignment::Center);
        let mut content = stack![
            body,
            container(close)
                .padding(Padding {
                    top: 48.0,
                    right: 24.0,
                    ..Padding::ZERO
                })
                .align_right(Length::Fill)
        ];
        if let Some(bar) = self.bar {
            let bar = container(bar)
                .max_width(BAR)
                .width(Length::Fill)
                .style(|_| container::Style {
                    border: Border::default().rounded(BAR_RADIUS),
                    shadow: crate::style::card_shadow(),
                    ..Default::default()
                });
            content = content.push(
                container(opaque(bar))
                    .padding(Padding {
                        left: BAR_INSET,
                        right: BAR_INSET,
                        bottom: BAR_INSET,
                        ..Padding::ZERO
                    })
                    .height(Length::Fill)
                    .align_bottom(Length::Fill),
            );
        }
        let sidebar = theme.sidebar;
        let nav = container(
            scroll_view(
                column(
                    self.nav
                        .into_iter()
                        .enumerate()
                        .map(|(index, row)| nav_entry(look, row, index == 0)),
                )
                .spacing(2)
                .padding(Padding {
                    top: NAV_TOP,
                    right: 16.0,
                    bottom: 16.0,
                    left: 16.0,
                }),
            )
            .style(scrollbar(theme))
            .height(Length::Fill),
        )
        .width(NAV)
        .height(Length::Fill)
        .style(move |_| rounded(sidebar, corners([RADIUS, 0.0, 0.0, RADIUS])));
        let chat = theme.chat;
        let card = container(row![
            nav,
            container(content).width(Length::Fill).height(Length::Fill)
        ])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| rounded(chat, RADIUS));
        backdrop(theme, card, MARGIN, self.close)
    }
}

/// The page's scrollable, which a new page snaps to its top.
pub const PAGE: &str = "sheet-page";

/// The round close button at the card's top right.
fn controls_close<'a, M: Clone + 'a>(look: Look<'a>, label: &'a str, close: M) -> Element<'a, M> {
    let theme = look.theme;
    let (raised, lit) = (theme.raised, theme.hover);
    let tip = crate::i18n::t(format!("Close {label}"));
    iced::widget::tooltip(
        button(look.glyph(Icon::X, 18, theme.secondary).boxed(CLOSE))
            .padding(0)
            .on_press(close)
            .style(move |_, status| button::Style {
                background: Some(if lights(status) { lit } else { raised }.into()),
                border: Border::default().rounded(CLOSE / 2.0),
                ..Default::default()
            }),
        controls::tip(theme, tip),
        iced::widget::tooltip::Position::Bottom,
    )
    .into()
}

/// A row of the pages' column.
fn nav_entry<'a, M: Clone + 'a>(look: Look<'a>, row: Nav<'a, M>, first: bool) -> Element<'a, M> {
    let theme = look.theme;
    match row {
        Nav::Heading(words) => container(form::heading(theme, words))
            .padding(Padding {
                top: if first { 0.0 } else { 16.0 },
                bottom: 6.0,
                left: 8.0,
                right: 0.0,
            })
            .into(),
        Nav::Line => container(form::rule(theme)).padding([12, 8]).into(),
        Nav::Page {
            label,
            icon,
            selected,
            danger,
            press,
        } => nav_row(
            look,
            icon,
            label,
            NavState {
                selected,
                danger,
                fresh: false,
            },
            ROW,
            press,
        ),
    }
}

/// A [`nav_row`]'s state: chosen, dangerous (red), and with a NEW tag.
#[derive(Clone, Copy, Default)]
pub struct NavState {
    pub selected: bool,
    pub danger: bool,
    pub fresh: bool,
}

/// A section's or page's row in a settings column: its icon and name, on
/// the active ground while chosen and the hover ground under the pointer;
/// a dangerous one red.
pub fn nav_row<'a, M: Clone + 'a>(
    look: Look<'_>,
    icon: Icon,
    label: impl text::IntoFragment<'a>,
    state: NavState,
    height: f32,
    press: M,
) -> Element<'a, M> {
    let NavState {
        selected,
        danger,
        fresh,
    } = state;
    let theme = look.theme;
    let icon_ink = if danger {
        theme.danger
    } else if selected {
        theme.text
    } else {
        theme.faint
    };
    button(
        container(
            row![
                look.glyph(icon, 20, icon_ink),
                text(label)
                    .size(16)
                    .font(MEDIUM)
                    .wrapping(text::Wrapping::None)
            ]
            .push(fresh.then(|| crate::form::new_tag(theme)))
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .height(Length::Fill)
        .align_y(Alignment::Center)
        .clip(true),
    )
    .padding([0, 8])
    .width(Length::Fill)
    .height(height)
    .on_press(press)
    .style(nav_style(theme, selected, danger, selected))
    .into()
}

/// A group's row in a settings column that folds its pages away under it:
/// its icon, its name and a chevron, down while open. While one of its
/// pages is chosen its name is lit, without the chosen ground, which the
/// page's own row has.
pub fn nav_branch<'a, M: Clone + 'a>(
    look: Look<'_>,
    icon: Icon,
    label: impl text::IntoFragment<'a>,
    open: bool,
    holds_chosen: bool,
    height: f32,
    press: M,
) -> Element<'a, M> {
    let theme = look.theme;
    let ink = if holds_chosen {
        theme.text
    } else {
        theme.faint
    };
    let chevron = if open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    button(
        container(
            row![
                look.glyph(icon, 20, ink),
                container(
                    text(label)
                        .size(16)
                        .font(MEDIUM)
                        .wrapping(text::Wrapping::None)
                )
                .width(Length::Fill)
                .clip(true),
                look.glyph(chevron, 16, theme.faint),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .height(Length::Fill)
        .align_y(Alignment::Center),
    )
    .padding([0, 8])
    .width(Length::Fill)
    .height(height)
    .on_press(press)
    .style(nav_style(theme, false, false, holds_chosen))
    .into()
}

/// A page's row under a [`nav_branch`]: its name alone, on the chosen
/// ground while chosen.
pub fn nav_leaf<'a, M: Clone + 'a>(
    look: Look<'_>,
    label: impl text::IntoFragment<'a>,
    selected: bool,
    height: f32,
    press: M,
) -> Element<'a, M> {
    button(
        container(
            text(label)
                .size(14)
                .font(MEDIUM)
                .wrapping(text::Wrapping::None),
        )
        .height(Length::Fill)
        .align_y(Alignment::Center)
        .clip(true),
    )
    .padding([0, 10])
    .width(Length::Fill)
    .height(height)
    .on_press(press)
    .style(nav_style(look.theme, selected, false, selected))
    .into()
}

/// The pages under an open [`nav_branch`], indented past a guide line
/// down their left, under the branch's icon.
pub fn nav_leaves<'a, M: Clone + 'a>(
    theme: &crate::theme::Theme,
    leaves: Vec<Element<'a, M>>,
) -> Element<'a, M> {
    row![
        controls::bar(theme.line, 2, Length::Fill),
        iced::widget::Column::with_children(leaves)
            .spacing(2)
            .width(Length::Fill)
    ]
    .spacing(8)
    .height(Length::Shrink)
    .padding(Padding {
        left: 17.0,
        top: 2.0,
        bottom: 2.0,
        right: 0.0,
    })
    .into()
}

/// A settings column row's look: the chosen ground while chosen, the hover
/// ground under the pointer, red when dangerous, its text lit when `lit`.
fn nav_style(
    theme: &crate::theme::Theme,
    selected: bool,
    danger: bool,
    lit_text: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style + use<> {
    let (active, hover, text_ink, rest_ink, lit_ink, red) = (
        theme.active,
        theme.hover,
        theme.text,
        theme.muted,
        theme.secondary,
        theme.danger,
    );
    move |_, status| {
        let lit = lights(status);
        button::Style {
            background: if selected {
                Some(active.into())
            } else {
                lit.then(|| hover.into())
            },
            text_color: if danger {
                red
            } else if lit_text {
                text_ink
            } else if lit {
                lit_ink
            } else {
                rest_ink
            },
            border: Border::default().rounded(6),
            ..Default::default()
        }
    }
}

/// A card over the window dimmed by [`DIM`], `margin` in from its edges
/// and at most [`WIDEST`] across, centred, with the theme's edge round it;
/// a click on the dimmed window sends `close`. Nothing under it takes a
/// click.
pub fn backdrop<'a, M: Clone + 'a>(
    theme: &crate::theme::Theme,
    card: impl Into<Element<'a, M>>,
    margin: f32,
    close: M,
) -> Element<'a, M> {
    let (edge, ground) = (theme.edge, theme.chat);
    // Its parts round their own grounds to its corners; its edge goes over
    // them. The ground under them is opaque, so its shadow is drawn only
    // round it.
    // The frosted background under it, when Appearance blurs menus.
    // The ground inside the frost, so the glass shows under it.
    let card = container(crate::widgets::frost::Frost::new(
        [RADIUS; 4],
        container(controls::edged(card, edge, RADIUS))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| crate::style::rounded(ground, RADIUS)),
    ))
    .width(Length::Fill)
    .max_width(WIDEST)
    .height(Length::Fill)
    .clip(true)
    .style(move |_| {
        crate::style::rounded(iced::Color::TRANSPARENT, RADIUS)
            .shadow(crate::style::raised_shadow())
    });
    opaque(stack![
        controls::dimmed(close, DIM),
        container(crate::widgets::motion::grow(opaque(card)))
            .padding(margin)
            .center_x(Length::Fill)
            .height(Length::Fill)
    ])
}
