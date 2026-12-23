//! The frame of a server's and a channel's settings, laid out as
//! Discord's: a layer over the whole window, the pages down its left on
//! the sidebar's ground under their groups' headings, the chosen page
//! beside them with the round close button and "ESC" at its right, and an
//! editor's bar over the page's foot. In a wide window the pages and the
//! page keep their widths and share the room left ([`split`]). Settings'
//! own card has the [`backdrop`] and the [`nav_row`].

use crate::widgets::scroll_view;
use std::borrow::Cow;

use iced::{
    Alignment, Border, Color, Element, Length, Padding,
    widget::{button, column, container, opaque, row, stack, text},
};

use crate::look::Look;
use crate::{
    controls::{self, lights},
    elide::elide,
    fonts::{MEDIUM, SEMIBOLD},
    form,
    icons::Icon,
    style::{rounded, scrollbar},
    widgets::press::{Role, press},
};

/// A card's widest over the dimmed window.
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
/// A page's row in a settings card's column.
pub const ROW: f32 = 32.0;
/// The pages' column, its room above and below, and at its sides.
const NAV: f32 = 264.0;
const NAV_Y: f32 = 60.0;
const NAV_LEFT: f32 = 20.0;
const NAV_RIGHT: f32 = 6.0;
/// A page's row in it, and what's between two.
const NAV_ROW: f32 = 36.0;
const NAV_GAP: f32 = 4.0;
/// The page's part of the window before there's room to share.
const REGION: f32 = 800.0;
/// Up to this wide, where 30% is the pages' own width, the window is split
/// 30 to 70 instead, so a small one's page keeps the more.
const NARROW: f32 = 880.0;
/// The page: at most this wide, so far in from its part's edges.
const COLUMN: f32 = 660.0;
/// A page with a preview beside it, as Server Profile.
const COLUMN_WIDE: f32 = 900.0;
const LEFT: f32 = 40.0;
const RIGHT: f32 = 97.0;
const TOP: f32 = 60.0;
/// Below the page, more while the bar covers its foot.
const BOTTOM: f32 = 80.0;
const BOTTOM_BAR: f32 = 140.0;
/// The bar at its widest, and how far it floats in from the page's edges.
const BAR: f32 = 700.0;
const BAR_INSET: f32 = 20.0;
const BAR_RIGHT: f32 = 91.0;
/// The close button, right after the page's room, and what's kept for it
/// in a narrow window; the column centres "ESC" under it.
const CLOSE: f32 = 36.0;
const CLOSE_AT: f32 = 740.0;
const CLOSE_ROOM: f32 = 57.0;
const CLOSE_COLUMN: f32 = 56.0;

/// How wide a page is in a window `width` wide, [`Sheet::wide`] or not.
pub fn page_width(width: f32, wide: bool) -> f32 {
    let widest = if wide { COLUMN_WIDE } else { COLUMN };
    (split(width).1 - LEFT - RIGHT).clamp(0.0, widest)
}

/// How a window `width` wide is split: the pages' part, their column at
/// its right end, and the page's part, its column at its left.
fn split(width: f32) -> (f32, f32) {
    let nav = if width <= NARROW {
        width * 0.3
    } else {
        NAV + ((width - NAV - REGION) / 2.0).max(0.0)
    };
    (nav, width - nav)
}

/// A row of the pages' column.
pub enum Nav<'a, M> {
    /// A group's heading.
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
    wide: bool,
}

/// A frame of `nav` and `page`; `close` closes it, `label` names what it is
/// ("Server settings"), already in the app's language.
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
        wide: false,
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

    /// The page has a preview beside it, so it takes more of a wide window.
    pub fn wide(mut self, wide: bool) -> Self {
        self.wide = wide;
        self
    }

    pub fn view(self, look: Look<'a>) -> Element<'a, M> {
        let theme = look.theme;
        let (side, region) = split(look.window.width);
        let padding = Padding {
            top: TOP,
            right: RIGHT,
            bottom: if self.bar.is_some() {
                BOTTOM_BAR
            } else {
                BOTTOM
            },
            left: LEFT,
        };
        // Another page of the same frame comes in its own way.
        let shown = self.nav.iter().find_map(|row| match row {
            Nav::Page {
                label,
                selected: true,
                ..
            } => Some(label),
            _ => None,
        });
        let shown = crate::widgets::motion::key(&shown);
        let page: Element<'a, M> = crate::widgets::motion::enter(self.page, shown);
        let page = container(page)
            .max_width(if self.wide { COLUMN_WIDE } else { COLUMN })
            .width(Length::Fill)
            .height(if self.fill {
                Length::Fill
            } else {
                Length::Shrink
            });
        let page = container(page).padding(padding).width(Length::Fill);
        let body: Element<'a, M> = if self.fill {
            page.height(Length::Fill).into()
        } else {
            scroll_view(page)
                .id(iced::widget::Id::new(PAGE))
                .style(scrollbar(theme))
                .height(Length::Fill)
                .into()
        };
        let close = column![
            controls_close(look, self.label, self.close),
            text("ESC").size(12).font(SEMIBOLD).color(theme.muted),
        ]
        .spacing(6)
        .width(CLOSE_COLUMN)
        .align_x(Alignment::Center);
        let close_at = if self.wide {
            region - CLOSE_ROOM
        } else {
            CLOSE_AT.min(region - CLOSE_ROOM)
        };
        let mut content = stack![
            body,
            container(close).padding(Padding {
                top: TOP,
                left: close_at - (CLOSE_COLUMN - CLOSE) / 2.0,
                ..Padding::ZERO
            })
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
                        right: BAR_RIGHT,
                        bottom: BAR_INSET,
                        ..Padding::ZERO
                    })
                    .height(Length::Fill)
                    .align_bottom(Length::Fill),
            );
        }
        let nav = scroll_view(
            column(self.nav.into_iter().map(|row| nav_entry(look, row))).padding(Padding {
                top: NAV_Y,
                right: NAV_RIGHT,
                bottom: NAV_Y,
                left: NAV_LEFT,
            }),
        )
        .style(scrollbar(theme))
        .width(NAV.min(side))
        .height(Length::Fill);
        let (sidebar, ground) = (theme.sidebar, theme.chat);
        let frame = container(row![
            container(nav)
                .width(side)
                .align_x(Alignment::End)
                .height(Length::Fill)
                .style(move |_| rounded(sidebar, 0)),
            container(content).width(Length::Fill).height(Length::Fill)
        ])
        .width(Length::Fill)
        .height(Length::Fill)
        // It covers what's under it, as a dim over the window does.
        .id(iced::widget::Id::new(controls::DIMMED))
        .style(move |_| rounded(ground, 0));
        // Nothing under it takes a click, or shows but through the glass of
        // a see-through theme.
        opaque(crate::widgets::motion::grow(
            crate::widgets::frost::Frost::new([0.0; 4], frame),
        ))
    }
}

/// The page's scrollable, which a new page snaps to its top.
pub const PAGE: &str = "sheet-page";

/// The round close button: an outline, filled under the pointer.
fn controls_close<'a, M: Clone + 'a>(look: Look<'a>, label: &'a str, close: M) -> Element<'a, M> {
    let theme = look.theme;
    let (line, lit) = (theme.faint, theme.hover);
    let tip = crate::i18n::t(format!("Close {label}"));
    let keys =
        press(tip.clone(), Role::Button, theme.accent, Some(close.clone())).round(CLOSE / 2.0, 1.0);
    let face = button(look.glyph(Icon::X, 18, theme.secondary).boxed(CLOSE))
        .padding(0)
        .on_press(close)
        .style(move |_, status| button::Style {
            background: lights(status).then(|| lit.into()),
            border: Border {
                color: line,
                width: 2.0,
                radius: (CLOSE / 2.0).into(),
            },
            ..Default::default()
        });
    iced::widget::tooltip(
        keys.wrap(face),
        controls::tip(theme, tip),
        iced::widget::tooltip::Position::Bottom,
    )
    .into()
}

/// A row of the pages' column.
fn nav_entry<'a, M: Clone + 'a>(look: Look<'a>, row: Nav<'a, M>) -> Element<'a, M> {
    let theme = look.theme;
    match row {
        Nav::Heading(words) => container(elide(words).size(12).font(MEDIUM).color(theme.muted))
            .padding(8)
            .into(),
        Nav::Line => container(form::rule(theme)).padding(8).into(),
        Nav::Page {
            label,
            icon,
            selected,
            danger,
            press,
        } => container(nav_row(
            look,
            icon,
            label,
            NavState {
                selected,
                danger,
                fresh: false,
            },
            NAV_ROW,
            press,
        ))
        .padding(Padding {
            bottom: NAV_GAP,
            ..Padding::ZERO
        })
        .into(),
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
/// a dangerous one red. A name too long for its row ends in "…".
pub fn nav_row<'a, M: Clone + 'a>(
    look: Look<'_>,
    icon: Icon,
    label: impl text::IntoFragment<'a>,
    state: NavState,
    height: f32,
    message: M,
) -> Element<'a, M> {
    let NavState {
        selected,
        danger,
        fresh,
    } = state;
    let theme = look.theme;
    let label = label.into_fragment();
    let keys = page_keys(theme, &label, selected, &message);
    let icon_ink = if danger {
        theme.danger
    } else if selected {
        theme.text
    } else {
        theme.faint
    };
    let face = button(
        container(
            row![
                look.glyph(icon, 20, icon_ink),
                elide(label).size(16).font(MEDIUM).inherit()
            ]
            .push(fresh.then(|| crate::form::new_tag(theme)))
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .height(Length::Fill)
        .align_y(Alignment::Center),
    )
    .padding([0, 8])
    .width(Length::Fill)
    .height(height)
    .on_press(message)
    .style(nav_style(theme, selected, danger, selected));
    keys.wrap(face)
}

/// The keys on a row of the pages' column: Tab comes to the chosen one, the
/// arrows go through the rest.
fn page_keys<M: Clone>(
    theme: &crate::theme::Theme,
    label: &str,
    selected: bool,
    message: &M,
) -> crate::widgets::press::Press<M> {
    press(
        label,
        Role::Page { selected },
        theme.accent,
        Some(message.clone()),
    )
    .round(8.0, 0.0)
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
    message: M,
) -> Element<'a, M> {
    let theme = look.theme;
    let label = label.into_fragment();
    let keys = page_keys(theme, &label, holds_chosen && !open, &message);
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
    let face = button(
        container(
            row![
                look.glyph(icon, 20, ink),
                container(elide(label).size(16).font(MEDIUM).inherit()).width(Length::Fill),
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
    .on_press(message)
    .style(nav_style(theme, false, false, holds_chosen));
    keys.wrap(face)
}

/// A page's row under a [`nav_branch`]: its name alone, on the chosen
/// ground while chosen.
pub fn nav_leaf<'a, M: Clone + 'a>(
    look: Look<'_>,
    label: impl text::IntoFragment<'a>,
    selected: bool,
    height: f32,
    message: M,
) -> Element<'a, M> {
    let label = label.into_fragment();
    let keys = page_keys(look.theme, &label, selected, &message);
    let face = button(
        container(elide(label).size(14).font(MEDIUM).inherit())
            .height(Length::Fill)
            .align_y(Alignment::Center),
    )
    .padding([0, 10])
    .width(Length::Fill)
    .height(height)
    .on_press(message)
    .style(nav_style(look.theme, selected, false, selected));
    keys.wrap(face)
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
        theme.danger_text,
    );
    move |_, status| {
        let lit = lights(status);
        button::Style {
            background: if selected {
                Some(active.into())
            } else if danger {
                lit.then(|| red.scale_alpha(0.12).into())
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
            border: Border::default().rounded(8),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_windows_spare_room_is_shared_and_a_narrow_one_is_split_in_part() {
        assert_eq!(split(1064.0), (264.0, 800.0));
        assert_eq!(split(1920.0), (692.0, 1228.0));
        assert_eq!(split(940.0), (264.0, 676.0));
        assert_eq!(split(880.0).0.round(), 264.0, "the two meet");
        let (nav, page) = split(700.0);
        assert!((nav - 210.0).abs() < 0.01 && (page - 490.0).abs() < 0.01);
    }
}
