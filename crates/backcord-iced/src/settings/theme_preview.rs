//! Themes' preview: while a colour or a slider of Themes is being changed,
//! and for a moment after ([`LINGER`]), a small picture of only the part of
//! the window it changes opens over its row (a channel list for the
//! channel list's background, messages for their colours, a call's tiles
//! for the neon rings, a menu for Menu opacity), drawn with plain boxes
//! from the theme shown (or as the editor has it) and Themes' settings as
//! they are now. It decodes no picture: the background and the DMs icon
//! are the handles the window already holds. See docs/themes.md.

use std::time::Duration;

use backcord_core::theme as palette;
use iced::{
    Alignment, Border, Color, Element, Font, Length, Shadow, Vector,
    widget::{Space, column, container, image, row, stack, text},
};

use super::theme_parts::{Area, part};
use crate::{
    app::Message,
    controls::placed,
    ctx::Ctx,
    fonts::{BOLD, MEDIUM},
    pictures::Icon,
    theme::Theme,
};

/// How long the preview stays after the last change.
pub const LINGER: Duration = Duration::from_millis(1500);
/// The picture's size.
pub const WIDTH: f32 = 300.0;
const HEIGHT: f32 = 170.0;
/// The server list's width and an icon's side in it.
const RAIL: f32 = 44.0;
const ICON: f32 = 28.0;

/// What's being changed, which picks the part of the window shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glimpse {
    /// A theme's colour, by its index in `Theme::NAMES`.
    Colour(usize),
    Corners,
    Round,
    WindowCorners,
    Neon,
    MenuOpacity,
    MenuBlur,
    ProfileBlur,
    /// The custom background's blur and opacity.
    BackgroundBlur,
    BackgroundOpacity,
    /// One of the Dynamic Island's settings, by its row.
    Island(u8),
}

/// The preview of what `glimpse` changes, in `theme`, on a card of the
/// window's own colours.
pub fn view<'a>(ctx: Ctx<'a>, theme: &palette::Theme, glimpse: Glimpse) -> Element<'a, Message> {
    let t = crate::themes::theme("preview", theme);
    let body = match glimpse {
        Glimpse::Colour(index) => {
            let area = palette::Theme::NAMES
                .get(index)
                .and_then(|name| part(name))
                .map_or(Area::Chat, |part| part.area);
            match area {
                Area::Main => main_colour(ctx, &t),
                Area::Text => text_colours(&t),
                Area::Servers | Area::Channels => lists(ctx, &t, area == Area::Servers),
                Area::Chat => chat(ctx, &t),
                Area::Messages => messages(ctx, &t),
                Area::Code => code(&t),
                Area::Panels => panels(&t),
                Area::Popups => popups(ctx, &t),
                Area::Controls => controls(ctx, &t),
                Area::Calls => calls(&t),
                Area::Danger => danger(&t),
                Area::Window => window(ctx, &t, None),
            }
        }
        Glimpse::Corners => corners(ctx, &t),
        Glimpse::Round => round(ctx, &t),
        Glimpse::WindowCorners => window(ctx, &t, Some(window_corners(ctx))),
        Glimpse::Neon => calls(&t),
        Glimpse::MenuOpacity | Glimpse::MenuBlur => over_chat(ctx, &t, false),
        Glimpse::ProfileBlur => over_chat(ctx, &t, true),
        Glimpse::BackgroundBlur | Glimpse::BackgroundOpacity => window(ctx, &t, None),
        Glimpse::Island(_) => island_strip(ctx, &t),
    };
    // Solid, though Settings may be see-through as Menu opacity says.
    let look = ctx.look.theme;
    let (ground, edge) = (solid(look.raised), look.edge);
    let frame_edge = t.edge;
    let radius = match glimpse {
        Glimpse::WindowCorners => window_corners(ctx),
        _ => 8.0,
    };
    container(
        column![
            text(backcord_iced_kit::i18n::tr("PREVIEW"))
                .size(11)
                .font(BOLD)
                .color(look.muted),
            container(body)
                .width(WIDTH)
                .height(HEIGHT)
                .clip(true)
                .style(move |_| iced::widget::container::Style {
                    border: Border {
                        color: frame_edge,
                        width: 1.0,
                        radius: radius.into(),
                    },
                    ..Default::default()
                }),
        ]
        .spacing(6)
        .height(Length::Shrink),
    )
    .padding(10)
    .height(Length::Shrink)
    .style(move |_| iced::widget::container::Style {
        background: Some(ground.into()),
        border: Border {
            color: edge,
            width: 1.0,
            radius: 10.0.into(),
        },
        shadow: backcord_iced_kit::style::card_shadow(),
        ..Default::default()
    })
    .into()
}

/// `colour` with its alpha times `by`.
fn faded(colour: Color, by: f32) -> Color {
    Color {
        a: colour.a * by,
        ..colour
    }
}

/// Part `by` of the way from `from` to `to`.
fn toward(from: Color, to: Color, by: f32) -> Color {
    let at = |a: f32, b: f32| a + (b - a) * by;
    Color {
        r: at(from.r, to.r),
        g: at(from.g, to.g),
        b: at(from.b, to.b),
        a: at(from.a, to.a),
    }
}

/// `colour` made opaque.
fn solid(colour: Color) -> Color {
    Color { a: 1.0, ..colour }
}

/// A box of `colour`, its corners `radius`.
fn blob<'a>(width: f32, height: f32, colour: Color, radius: f32) -> Element<'a, Message> {
    container(Space::new())
        .width(width)
        .height(height)
        .style(move |_| crate::style::rounded(colour, radius))
        .into()
}

/// `body` on a ground of `colour`, filling the picture.
fn ground<'a>(body: impl Into<Element<'a, Message>>, colour: Color) -> Element<'a, Message> {
    container(body)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| crate::style::fill(colour))
        .into()
}

/// A round face `side` across: an avatar or a server's icon, which
/// Roundness of avatars and icons squares off as the window's.
fn face<'a>(side: f32, colour: Color, ring: Option<(Color, bool)>) -> Element<'a, Message> {
    container(Space::new())
        .width(side)
        .height(side)
        .style(move |_| iced::widget::container::Style {
            background: Some(colour.into()),
            border: Border {
                color: ring.map_or(Color::TRANSPARENT, |(ring, _)| ring),
                width: if ring.is_some() { 2.0 } else { 0.0 },
                radius: (side / 2.0).into(),
            },
            // The neon ring's glow, as the speaking have it.
            shadow: match ring {
                Some((ring, true)) => backcord_iced_kit::style::glow_shadow(ring, side),
                _ => Shadow::default(),
            },
            ..Default::default()
        })
        .into()
}

fn words<'a>(words: &'a str, size: f32, ink: Color) -> iced::widget::Text<'a> {
    text(words)
        .size(size)
        .color(ink)
        .wrapping(text::Wrapping::None)
}

/// People's faces stand for their pictures, in colours of their own.
const SAM: Color = Color::from_rgb(
    0xc2 as f32 / 255.0,
    0x7c as f32 / 255.0,
    0x2a as f32 / 255.0,
);
const ROBIN: Color = Color::from_rgb(
    0x3e as f32 / 255.0,
    0x8e as f32 / 255.0,
    0x5e as f32 / 255.0,
);
const ALEX: Color = Color::from_rgb(
    0x7a as f32 / 255.0,
    0x5c as f32 / 255.0,
    0xc8 as f32 / 255.0,
);

/// A message: its author's face, name and time, and its body.
fn message<'a>(
    t: &Theme,
    who: &'a str,
    hue: Color,
    body: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    row![
        face(24.0, hue, None),
        column![
            row![
                words(who, 12.0, t.text).font(BOLD),
                words("21:04", 10.0, t.muted)
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            body.into(),
        ]
        .spacing(1),
    ]
    .spacing(8)
    .into()
}

/// A message's row on `tint`, with an edge of it, solid, at its left.
fn tinted<'a>(body: Element<'a, Message>, tint: Option<Color>, edge: bool) -> Element<'a, Message> {
    let tint = tint.unwrap_or(Color::TRANSPARENT);
    let row = container(body)
        .padding([4, 10])
        .width(Length::Fill)
        .style(move |_| crate::style::fill(tint));
    if edge {
        stack![row, blob(2.0, 40.0, solid(tint), 0.0)].into()
    } else {
        row.into()
    }
}

/// A mention's pill: its words in its colour, on a wash of it.
fn mention<'a>(t: &Theme, name: &'a str) -> Element<'a, Message> {
    let ink = t.mention;
    container(words(name, 12.0, ink).font(MEDIUM))
        .padding([0, 2])
        .style(move |_| crate::style::rounded(Color { a: 0.16, ..ink }, 3.0))
        .into()
}

/// A button of `ground` with `label` in `ink`.
fn button<'a>(label: &'a str, ground: Color, ink: Color) -> Element<'a, Message> {
    container(words(label, 12.0, ink).font(MEDIUM))
        .padding([0, 12])
        .height(28)
        .align_y(Alignment::Center)
        .style(move |_| crate::style::rounded(ground, 6.0))
        .into()
}

/// A switch, on in `track` or off.
fn switch<'a>(track: Color, on: bool) -> Element<'a, Message> {
    stack![
        blob(32.0, 18.0, track, 9.0),
        placed(
            face(14.0, Color::WHITE, None),
            if on { 16.0 } else { 2.0 },
            2.0
        ),
    ]
    .into()
}

/// A presence dot of `colour` on a face, ringed in `ring`.
fn with_dot<'a>(side: f32, hue: Color, dot: Color, ring: Color) -> Element<'a, Message> {
    let small = side * 0.4;
    stack![
        face(side, hue, None),
        placed(
            face(small, dot, Some((ring, false))),
            side - small + 1.0,
            side - small + 1.0
        ),
    ]
    .into()
}

/// The main colour: a main button, one under the pointer, a switch on, a
/// ticked box, your own reaction and selected words.
fn main_colour<'a>(ctx: Ctx<'a>, t: &Theme) -> Element<'a, Message> {
    let tick = container(ctx.look.glyph(Icon::Check, 12, t.on_accent))
        .center(18)
        .style({
            let accent = t.accent;
            move |_| crate::style::rounded(accent, 4.0)
        });
    let reaction = container(
        row![
            words("👍", 12.0, t.text),
            words("3", 12.0, t.accent).font(BOLD)
        ]
        .spacing(4),
    )
    .padding([2, 8])
    .style({
        let (soft, accent) = (t.accent_soft, t.accent);
        move |_| crate::style::outlined(soft, accent, 8.0)
    });
    let selected = container(words(
        backcord_iced_kit::i18n::tr("The new theme looks great!"),
        12.0,
        t.text,
    ))
    .style({
        let selection = t.selection;
        move |_| crate::style::fill(selection)
    });
    ground(
        column![
            row![
                button(backcord_iced_kit::i18n::tr("Save"), t.accent, t.on_accent),
                button(
                    backcord_iced_kit::i18n::tr("Save"),
                    t.accent_hover,
                    t.on_accent
                ),
            ]
            .spacing(8),
            row![switch(t.accent, true), tick, reaction]
                .spacing(12)
                .align_y(Alignment::Center),
            selected,
        ]
        .spacing(12)
        .padding(12),
        t.chat,
    )
}

/// Text: a message with a link and a mention, a channel's topic and a
/// read channel, and what's faintest.
fn text_colours<'a>(t: &Theme) -> Element<'a, Message> {
    ground(
        column![
            message(
                t,
                "Sam",
                SAM,
                row![
                    words(backcord_iced_kit::i18n::tr("Mine is on"), 12.0, t.text),
                    words("backcord.app", 12.0, t.link),
                    mention(t, "@Robin"),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            ),
            row![
                words("# general", 12.0, t.text).font(BOLD),
                words(backcord_iced_kit::i18n::tr("Lounge"), 12.0, t.secondary),
            ]
            .spacing(10),
            row![
                words("# welcome", 12.0, t.muted),
                words("Alex", 12.0, t.faint),
            ]
            .spacing(10),
        ]
        .spacing(12)
        .padding(12),
        t.chat,
    )
}

/// The server list and the channel list beside it, the title bar over
/// them: the servers' side wider when it's what changes.
fn lists<'a>(ctx: Ctx<'a>, t: &Theme, servers: bool) -> Element<'a, Message> {
    let prefs = &ctx.layout.prefs;
    let home: Element<'a, Message> =
        match crate::rail::home_face(prefs, ctx.themes.chosen_id(), crate::rail::TILE as u32) {
            Some(handle) => image(handle).width(ICON).height(ICON).into(),
            None => container(ctx.look.glyph(Icon::Logo, 16, t.on_accent))
                .center(ICON)
                .style({
                    let accent = t.accent;
                    move |_| crate::style::rounded(accent, ICON / 2.0)
                })
                .into(),
        };
    let server = |letter: &'a str, lit: bool| -> Element<'a, Message> {
        let colour = if lit { t.accent } else { t.raised };
        let letter_ink = if lit { t.on_accent } else { t.text };
        let pill = if lit {
            blob(3.0, 18.0, t.text, 2.0)
        } else {
            Space::new().width(3).into()
        };
        row![
            pill,
            stack![
                face(ICON, colour, None),
                container(text(letter).size(11).font(BOLD).color(letter_ink)).center(ICON),
            ]
        ]
        .spacing(5)
        .align_y(Alignment::Center)
        .width(RAIL)
        .into()
    };
    let rail = container(
        column![
            container(home).center_x(RAIL),
            container(blob(20.0, 2.0, t.outline, 1.0)).center_x(RAIL),
            server("B", true),
            server("G", false),
            server("M", false),
        ]
        .spacing(7)
        .padding(iced::Padding::ZERO.top(8)),
    )
    .width(RAIL)
    .height(Length::Fill)
    .style({
        let rail = t.rail;
        move |_| crate::style::fill(rail)
    });
    let channel = |name: &'a str, lit: Option<Color>, ink: Color| -> Element<'a, Message> {
        container(
            row![ctx.look.glyph(Icon::Hash, 12, ink), words(name, 12.0, ink)]
                .spacing(4)
                .align_y(Alignment::Center),
        )
        .padding([0, 6])
        .height(22)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .style(move |_| crate::style::rounded(lit.unwrap_or(Color::TRANSPARENT), 4.0))
        .into()
    };
    let speaking = row![
        face(16.0, SAM, Some((t.live, true))),
        words("Sam", 11.0, t.text),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .padding(iced::Padding::ZERO.left(22));
    let channels = container(column![
        container(words("BACKCORD Lab", 12.0, t.text).font(BOLD))
            .padding([0, 10])
            .height(28)
            .align_y(Alignment::Center),
        blob(200.0, 1.0, t.outline, 0.0),
        column![
            channel("welcome", None, t.channel_read),
            channel("general", Some(t.active), t.channel_white),
            channel("memes", Some(t.hover), t.secondary),
            row![
                ctx.look.glyph(Icon::Volume, 12, t.live),
                words(backcord_iced_kit::i18n::tr("Lounge"), 12.0, t.secondary)
            ]
            .spacing(4)
            .padding([0, 6]),
            speaking,
        ]
        .spacing(2)
        .padding(6),
    ])
    .width(if servers {
        Length::Fixed(150.0)
    } else {
        Length::Fill
    })
    .height(Length::Fill)
    .style({
        let sidebar = t.sidebar;
        move |_| crate::style::fill(sidebar)
    });
    let title = container(words("BACKCORD", 10.0, t.secondary).font(BOLD))
        .padding([0, 8])
        .height(20)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .style({
            let rail = t.rail;
            move |_| crate::style::fill(rail)
        });
    let mut body = row![rail, channels].height(HEIGHT - 20.0);
    if servers {
        body = body.push(ground(Space::new(), t.chat));
    }
    column![title, body].into()
}

/// The chat: its header and line, two messages, the message box, and the
/// member list's edge.
fn chat<'a>(ctx: Ctx<'a>, t: &Theme) -> Element<'a, Message> {
    let header = container(
        row![
            ctx.look.glyph(Icon::Hash, 14, t.muted),
            words("general", 12.0, t.text).font(BOLD)
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .padding([0, 12])
    .height(30)
    .align_y(Alignment::Center);
    let composer = container(
        container(words(
            backcord_iced_kit::i18n::tr("Message #general"),
            12.0,
            t.placeholder,
        ))
        .padding([0, 10])
        .height(30)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .style({
            let (field, edge) = (t.composer, t.outline_field);
            move |_| crate::style::outlined(field, edge, 8.0)
        }),
    )
    .padding([0, 10]);
    let conversation = column![
        header,
        blob(400.0, 1.0, t.outline_chat, 0.0),
        column![
            message(
                t,
                "Sam",
                SAM,
                words(
                    backcord_iced_kit::i18n::tr("The new theme looks great!"),
                    12.0,
                    t.text
                ),
            ),
            message(
                t,
                "Robin",
                ROBIN,
                words(backcord_iced_kit::i18n::tr("Mine is on"), 12.0, t.text),
            ),
        ]
        .spacing(8)
        .padding([8, 12]),
        Space::new().height(Length::Fill),
        composer,
        Space::new().height(8),
    ]
    .width(Length::Fill);
    let members = container(
        column![
            words(backcord_iced_kit::i18n::tr("ONLINE — 2"), 9.0, t.muted).font(BOLD),
            row![face(16.0, SAM, None), words("Sam", 11.0, t.text)]
                .spacing(5)
                .align_y(Alignment::Center),
        ]
        .spacing(8)
        .padding(8),
    )
    .width(80)
    .height(Length::Fill);
    ground(
        row![
            conversation,
            blob(1.0, HEIGHT, t.outline_chat, 0.0),
            members
        ]
        .height(HEIGHT),
        t.chat,
    )
}

/// Messages: one under the pointer with a word a search found, one that
/// mentions you replying to it, one being replied to, and a quote.
fn messages<'a>(ctx: Ctx<'a>, t: &Theme) -> Element<'a, Message> {
    let found = container(words(backcord_iced_kit::i18n::tr("theme"), 12.0, t.text)).style({
        let marker = t.search_highlight;
        move |_| crate::style::rounded(marker, 2.0)
    });
    let spine = row![
        Space::new().width(10),
        ctx.look.glyph(Icon::Reply, 12, t.reply_spine),
        words("Sam", 10.0, t.secondary),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    let quote = row![
        blob(3.0, 16.0, t.reply_spine, 1.5),
        words("backcord.app", 12.0, t.secondary)
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    ground(
        column![
            tinted(
                message(
                    t,
                    "Sam",
                    SAM,
                    row![
                        words(backcord_iced_kit::i18n::tr("The new"), 12.0, t.text),
                        found,
                        words("!", 12.0, t.text)
                    ]
                    .spacing(3),
                ),
                Some(t.row_hover),
                false,
            ),
            tinted(
                column![
                    spine,
                    message(
                        t,
                        "Robin",
                        ROBIN,
                        row![mention(t, "@You"), words("👀", 12.0, t.text)].spacing(4),
                    ),
                ]
                .into(),
                Some(t.mention_highlight),
                true,
            ),
            tinted(
                message(t, "Alex", ALEX, quote),
                Some(t.reply_highlight),
                true,
            ),
        ]
        .spacing(2)
        .padding([6, 0]),
        t.chat,
    )
}

/// A code block of each of the code's colours, on its ground.
fn code<'a>(t: &Theme) -> Element<'a, Message> {
    let line = |parts: Vec<(&'a str, Color)>| -> Element<'a, Message> {
        let mut line = row![];
        for (piece, ink) in parts {
            line = line.push(words(piece, 11.0, ink).font(Font::MONOSPACE));
        }
        line.into()
    };
    let block = container(
        column![
            line(vec![("// a comment", t.code_comment)]),
            line(vec![("#[inline]", t.code_meta)]),
            line(vec![
                ("fn", t.code_keyword),
                (" ready() -> ", t.text),
                ("bool", t.code_keyword),
                (" {", t.text),
            ]),
            line(vec![
                ("    let", t.code_keyword),
                (" name = ", t.text),
                ("\"BACKCORD\"", t.code_string),
                (";", t.text),
            ]),
            line(vec![
                ("    return", t.code_keyword),
                (" ", t.text),
                ("true", t.code_literal),
                (" && ", t.text),
                ("42", t.code_literal),
                (" > 0;", t.text),
            ]),
            line(vec![("}", t.text)]),
            line(vec![("+ added", t.code_added)]),
            line(vec![("- removed", t.code_removed)]),
        ]
        .spacing(1),
    )
    .padding([6, 10])
    .width(Length::Fill)
    .style({
        let (panel, line) = (t.panel, t.line);
        move |_| crate::style::outlined(panel, line, 4.0)
    });
    ground(container(block).padding(8), t.chat)
}

/// A side panel: the pinned messages beside the chat, as Settings' pages
/// and the profile beside a DM are drawn too.
fn panels<'a>(t: &Theme) -> Element<'a, Message> {
    let pin = |who: &'a str, hue: Color, said: &'a str| -> Element<'a, Message> {
        container(message(t, who, hue, words(said, 11.0, t.text)))
            .padding(6)
            .width(Length::Fill)
            .style({
                let raised = t.raised;
                move |_| crate::style::rounded(raised, 6.0)
            })
            .into()
    };
    let panel = container(
        column![
            words(backcord_iced_kit::i18n::tr("Pinned Messages"), 12.0, t.text).font(BOLD),
            pin(
                "Sam",
                SAM,
                backcord_iced_kit::i18n::tr("The new theme looks great!")
            ),
            pin("Robin", ROBIN, backcord_iced_kit::i18n::tr("Mine is on")),
        ]
        .spacing(8)
        .padding(10),
    )
    .width(200)
    .height(Length::Fill)
    .style({
        let (panel, edge) = (t.panel, t.edge);
        move |_| crate::style::outlined(panel, edge, 0.0)
    });
    ground(row![Space::new().width(Length::Fill), panel], t.chat)
}

/// What opens over the window: the shade behind a dialog, a right-click
/// menu with a destructive row, a tooltip and a card still loading.
fn popups<'a>(ctx: Ctx<'a>, t: &Theme) -> Element<'a, Message> {
    let item = |label: &'a str, ink: Color, lit: bool| -> Element<'a, Message> {
        let wash = if lit {
            t.wash(0.06)
        } else {
            Color::TRANSPARENT
        };
        container(words(label, 11.0, ink))
            .padding([0, 8])
            .height(22)
            .width(Length::Fill)
            .align_y(Alignment::Center)
            .style(move |_| crate::style::rounded(wash, 4.0))
            .into()
    };
    let menu = container(
        column![
            item(backcord_iced_kit::i18n::tr("Reply"), t.text, false),
            item(backcord_iced_kit::i18n::tr("Copy Text"), t.text, true),
            blob(104.0, 1.0, t.menu_line, 0.0),
            item(
                backcord_iced_kit::i18n::tr("Delete Message"),
                t.danger_text,
                false
            ),
        ]
        .spacing(2)
        .padding(4),
    )
    .width(120)
    .style({
        let (menu, edge) = (t.menu, t.menu_line);
        move |_| {
            crate::style::outlined(menu, edge, 6.0).shadow(backcord_iced_kit::style::card_shadow())
        }
    });
    let card = container(
        column![
            row![
                face(24.0, ROBIN, None),
                words("Robin", 12.0, t.text).font(BOLD)
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            blob(80.0, 8.0, t.shimmer, 4.0),
            blob(56.0, 8.0, t.shimmer, 4.0),
        ]
        .spacing(6)
        .padding(8),
    )
    .width(120)
    .style({
        let (raised, edge) = (t.raised, t.edge);
        move |_| crate::style::outlined(raised, edge, 8.0)
    });
    let tip = container(words(backcord_iced_kit::i18n::tr("Settings"), 11.0, t.text))
        .padding([3, 8])
        .style({
            let tooltip = t.tooltip;
            move |_| crate::style::rounded(tooltip, 4.0)
        });
    let shaded = ground(Space::new(), backcord_iced_kit::style::shade_of(t.dim, 0.7));
    stack![
        ground(
            container(message(
                t,
                "Sam",
                SAM,
                words(
                    backcord_iced_kit::i18n::tr("The new theme looks great!"),
                    12.0,
                    t.text
                ),
            ))
            .padding(10),
            t.chat
        ),
        placed(container(shaded).width(150).height(HEIGHT), 150.0, 0.0),
        placed(menu, 14.0, 44.0),
        placed(card, 166.0, 52.0),
        placed(
            column![
                tip,
                container(ctx.look.glyph(Icon::Settings, 14, t.secondary)).center_x(60)
            ]
            .spacing(4)
            .align_x(Alignment::Center),
            150.0,
            110.0,
        ),
    ]
    .width(WIDTH)
    .height(HEIGHT)
    .into()
}

/// Fields and buttons: a text field, plain buttons, one under the pointer,
/// and an icon with the pointer's glow.
fn controls<'a>(ctx: Ctx<'a>, t: &Theme) -> Element<'a, Message> {
    let field = container(words(backcord_iced_kit::i18n::tr("Search"), 12.0, t.muted))
        .padding([0, 10])
        .height(30)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .style({
            let sunken = t.sunken;
            move |_| crate::style::rounded(sunken, 6.0)
        });
    let glow = container(ctx.look.glyph(Icon::Settings, 16, t.text))
        .center(28)
        .style({
            let wash = t.wash(0.1);
            move |_| crate::style::rounded(wash, 14.0)
        });
    let spoiler = container(words(
        backcord_iced_kit::i18n::tr("spoiler"),
        12.0,
        t.sunken,
    ))
    .style({
        let sunken = t.sunken;
        move |_| crate::style::rounded(sunken, 3.0)
    });
    ground(
        column![
            field,
            row![
                button(
                    backcord_iced_kit::i18n::tr("Cancel"),
                    t.button_default,
                    t.text
                ),
                button(
                    backcord_iced_kit::i18n::tr("Cancel"),
                    t.button_default_hover,
                    t.text
                ),
                glow,
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                words(backcord_iced_kit::i18n::tr("Psst:"), 12.0, t.text),
                spoiler
            ]
            .spacing(4),
        ]
        .spacing(12)
        .padding(12),
        t.chat,
    )
}

/// A call: its tiles, one speaking with its ring's glow, the people's
/// status dots and the microphone's meter.
fn calls<'a>(t: &Theme) -> Element<'a, Message> {
    let tile = |hue: Color, speaking: bool| -> Element<'a, Message> {
        let (raised, live) = (t.raised, t.live);
        container(face(30.0, hue, None))
            .center_x(110)
            .center_y(64)
            .style(move |_| iced::widget::container::Style {
                background: Some(raised.into()),
                border: Border {
                    color: if speaking { live } else { Color::TRANSPARENT },
                    width: if speaking { 2.0 } else { 0.0 },
                    radius: 8.0.into(),
                },
                shadow: if speaking {
                    backcord_iced_kit::style::glow_shadow(live, 110.0)
                } else {
                    Shadow::default()
                },
                ..Default::default()
            })
            .into()
    };
    let ring = t.stage;
    let meter = row![
        blob(90.0, 6.0, t.live, 3.0),
        blob(40.0, 6.0, t.loud, 3.0),
        blob(70.0, 6.0, t.field, 3.0),
    ]
    .spacing(2);
    ground(
        column![
            row![tile(SAM, true), tile(ROBIN, false)].spacing(12),
            row![
                with_dot(22.0, SAM, crate::style::good(t), ring),
                with_dot(22.0, ROBIN, t.idle, ring),
                with_dot(22.0, ALEX, t.dnd, ring),
                meter,
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(14)
        .padding(14)
        .align_x(Alignment::Center),
        t.stage,
    )
}

/// Danger: the red button, one under the pointer, a count, the NEW line
/// and a destructive row of a menu.
fn danger<'a>(t: &Theme) -> Element<'a, Message> {
    let count = container(words("3", 11.0, t.on_danger).font(BOLD))
        .center_x(18)
        .center_y(16)
        .style({
            let danger = t.danger;
            move |_| crate::style::rounded(danger, 8.0)
        });
    let new = row![
        blob(180.0, 1.0, t.danger, 0.0),
        container(words(backcord_iced_kit::i18n::tr("NEW"), 9.0, t.on_danger).font(BOLD))
            .padding([1, 4])
            .style({
                let danger = t.danger;
                move |_| crate::style::rounded(danger, 3.0)
            }),
    ]
    .align_y(Alignment::Center);
    let menu_row = container(words(
        backcord_iced_kit::i18n::tr("Delete Message"),
        12.0,
        t.danger_text,
    ))
    .padding([4, 10])
    .style({
        let (menu, edge) = (t.menu, t.menu_line);
        move |_| crate::style::outlined(menu, edge, 6.0)
    });
    ground(
        column![
            row![
                button(backcord_iced_kit::i18n::tr("Delete"), t.danger, t.on_danger),
                button(
                    backcord_iced_kit::i18n::tr("Delete"),
                    t.danger_hover,
                    t.on_danger
                ),
                count,
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            new,
            menu_row,
        ]
        .spacing(14)
        .padding(12),
        t.chat,
    )
}

/// The window small: the server list, the channel list and the chat with
/// the lines between them and the scroll bars, at rest and pointed at;
/// over the custom background as the window draws it, and with its own
/// corners when they're what changes.
fn window<'a>(ctx: Ctx<'a>, t: &Theme, corners: Option<f32>) -> Element<'a, Message> {
    let (mut rail, mut sidebar, mut chat) = (t.rail, t.sidebar, t.chat);
    let under = crate::backdrop::preview_ground(ctx, t.chat);
    if let Some((_, solid)) = &under {
        chat.a = 0.0;
        for wall in [&mut rail, &mut sidebar] {
            wall.a *= solid * 0.5;
        }
    }
    let lines = |count: usize, width: f32, ink: Color| -> Element<'a, Message> {
        let mut list = column![].spacing(9).padding(8);
        for at in 0..count {
            list = list.push(blob(width - (at % 3) as f32 * 12.0, 5.0, ink, 2.5));
        }
        list.into()
    };
    let thumb = |colour: Color| blob(4.0, 40.0, colour, 2.0);
    let window = row![
        container(column![face(24.0, t.accent, None), face(24.0, t.raised, None)].spacing(8))
            .padding(8)
            .width(RAIL)
            .height(Length::Fill)
            .style(move |_| crate::style::fill(rail)),
        blob(1.0, HEIGHT, t.line, 0.0),
        container(row![
            lines(7, 70.0, t.muted),
            column![Space::new().height(12), thumb(t.scrollbar)]
        ])
        .width(96)
        .height(Length::Fill)
        .style(move |_| crate::style::fill(sidebar)),
        blob(1.0, HEIGHT, t.line, 0.0),
        container(row![
            lines(7, 130.0, t.text),
            Space::new().width(Length::Fill),
            column![Space::new().height(50), thumb(t.scrollbar_hover)]
        ])
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(iced::Padding::ZERO.right(3))
        .style(move |_| crate::style::fill(chat)),
    ]
    .height(HEIGHT);
    let mut layers = stack![];
    if let Some((picture, _)) = under {
        layers = layers.push(picture);
    }
    let layers = layers.push(window).width(WIDTH).height(HEIGHT);
    match corners {
        Some(radius) => container(layers)
            .clip(true)
            .style(move |_| iced::widget::container::Style {
                border: Border {
                    radius: radius.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .into(),
        None => layers.into(),
    }
}

/// The window's own corners, where Windows draws them as Themes says.
fn window_corners(ctx: Ctx<'_>) -> f32 {
    if cfg!(windows) {
        let drawn = if ctx.own_title_bar { 0 } else { 8 };
        f32::from(ctx.layout.prefs.window_corners.unwrap_or(drawn))
    } else {
        8.0
    }
}

/// What Corner roundness rounds: a card, buttons, a field and a menu.
fn corners<'a>(ctx: Ctx<'a>, t: &Theme) -> Element<'a, Message> {
    stack![
        controls(ctx, t),
        placed(
            container(
                column![
                    words(backcord_iced_kit::i18n::tr("Reply"), 11.0, t.text),
                    words(backcord_iced_kit::i18n::tr("Copy Text"), 11.0, t.text),
                ]
                .spacing(6)
            )
            .padding(8)
            .width(110)
            .style({
                let (menu, edge) = (t.menu, t.menu_line);
                move |_| crate::style::outlined(menu, edge, 6.0)
            }),
            176.0,
            96.0,
        )
    ]
    .into()
}

/// What Roundness of avatars and icons rounds: avatars with their status
/// dots, server icons and a switch.
fn round<'a>(ctx: Ctx<'a>, t: &Theme) -> Element<'a, Message> {
    let server = |letter: &'a str, colour: Color, ink: Color| -> Element<'a, Message> {
        stack![
            face(36.0, colour, None),
            container(text(letter).size(13).font(BOLD).color(ink)).center(36),
        ]
        .into()
    };
    let _ = ctx;
    ground(
        column![
            row![
                with_dot(36.0, SAM, crate::style::good(t), t.chat),
                with_dot(36.0, ROBIN, t.idle, t.chat),
                with_dot(36.0, ALEX, t.dnd, t.chat),
            ]
            .spacing(14),
            row![
                server("B", t.accent, t.on_accent),
                server("G", t.raised, t.text),
                switch(t.accent, true),
                switch(t.field, false),
            ]
            .spacing(14)
            .align_y(Alignment::Center),
        ]
        .spacing(16)
        .padding(16),
        t.chat,
    )
}

/// What opens over the window, on its glass: `ground` as see-through as
/// Menu opacity says, over a milky haze that hides what's behind as much
/// as `blur` (0 to 1) says, as the frosted copy does in the window.
fn glass<'a>(
    body: impl Into<Element<'a, Message>>,
    width: f32,
    ground: Color,
    line: Color,
    opacity: f32,
    blur: f32,
) -> Element<'a, Message> {
    let haze = Color {
        a: blur * (1.0 - opacity),
        ..toward(ground, Color::WHITE, 0.18)
    };
    let ground = Color {
        a: opacity,
        ..ground
    };
    let shell = move |colour: Color, edge: Color| {
        move |_: &iced::Theme| iced::widget::container::Style {
            background: Some(colour.into()),
            border: Border {
                color: edge,
                width: 1.0,
                radius: 8.0.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.3),
                offset: Vector::new(0.0, 4.0),
                blur_radius: 12.0,
            },
            ..Default::default()
        }
    };
    container(container(body).width(width).style(shell(ground, line)))
        .style(shell(haze, Color::TRANSPARENT))
        .into()
}

/// Messages with, over them, a right-click menu or a profile card as see-
/// through and blurred as Themes says.
fn over_chat<'a>(ctx: Ctx<'a>, t: &Theme, profile: bool) -> Element<'a, Message> {
    let prefs = &ctx.layout.prefs;
    let percent =
        |value: Option<u8>, default: u8| f32::from(value.unwrap_or(default).min(100)) / 100.0;
    let opacity = percent(prefs.menu_opacity, 100);
    let said = |who: &'a str, hue: Color, words_said: &'a str| {
        message(t, who, hue, words(words_said, 12.0, t.text))
    };
    let behind = ground(
        column![
            said(
                "Sam",
                SAM,
                backcord_iced_kit::i18n::tr("The new theme looks great!")
            ),
            said("Robin", ROBIN, backcord_iced_kit::i18n::tr("Mine is on")),
            said("Alex", ALEX, "backcord.app"),
            said(
                "Sam",
                SAM,
                backcord_iced_kit::i18n::tr("The new theme looks great!")
            ),
        ]
        .spacing(10)
        .padding(10),
        t.chat,
    );
    let over = if profile {
        let card_ground = solid(t.panel);
        glass(
            column![
                stack![
                    blob(140.0, 34.0, t.accent, 8.0),
                    placed(face(36.0, SAM, Some((card_ground, false))), 10.0, 14.0),
                ]
                .height(52),
                column![
                    words("Sam", 13.0, t.text).font(BOLD),
                    words("sam.codes", 11.0, t.secondary),
                    container(words(
                        backcord_iced_kit::i18n::tr("Message @Sam"),
                        10.0,
                        t.muted
                    ))
                    .padding([0, 6])
                    .height(20)
                    .width(Length::Fill)
                    .align_y(Alignment::Center)
                    .style({
                        let field = t.field;
                        move |_| crate::style::rounded(field, 4.0)
                    }),
                ]
                .spacing(3)
                .padding(iced::Padding {
                    top: 0.0,
                    right: 10.0,
                    bottom: 10.0,
                    left: 10.0,
                }),
            ],
            140.0,
            card_ground,
            Color::TRANSPARENT,
            opacity,
            percent(prefs.profile_blur, 0),
        )
    } else {
        let item = |label: &'a str, ink: Color, lit: bool| -> Element<'a, Message> {
            let wash = if lit { t.accent } else { Color::TRANSPARENT };
            container(words(label, 11.0, ink))
                .padding([0, 8])
                .height(22)
                .width(Length::Fill)
                .align_y(Alignment::Center)
                .style(move |_| crate::style::rounded(wash, 4.0))
                .into()
        };
        glass(
            column![
                item(backcord_iced_kit::i18n::tr("Reply"), t.text, false),
                item(backcord_iced_kit::i18n::tr("Copy Text"), t.on_accent, true),
                item(
                    backcord_iced_kit::i18n::tr("Delete Message"),
                    t.danger_text,
                    false
                ),
            ]
            .spacing(1)
            .padding(4),
            130.0,
            solid(t.menu),
            t.menu_line,
            opacity,
            percent(prefs.menu_blur, 0),
        )
    };
    stack![behind, placed(over, 140.0, 18.0)]
        .width(WIDTH)
        .height(HEIGHT)
        .into()
}

/// The Dynamic Island over the top of the window, as Themes sets it.
fn island_strip<'a>(ctx: Ctx<'a>, t: &Theme) -> Element<'a, Message> {
    let prefs = &ctx.layout.prefs;
    let look = crate::island::Look::of(prefs, t.accent);
    let (ground_colour, edge) = (look.ground(), look.edge());
    let halo = Color {
        a: 0.45 * look.intensity,
        ..look.glow
    };
    let ink = look.ink;
    let pill = container(
        row![
            ctx.look.glyph(Icon::Volume, 14, look.glow),
            words(backcord_iced_kit::i18n::tr("Lounge"), 12.0, ink).font(BOLD),
            Space::new().width(Length::Fill),
            words("0:42", 12.0, faded(ink, 0.7)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .width(220)
    .height(crate::island::HEIGHT * 0.8)
    .padding([0, 14])
    .align_y(Alignment::Center)
    .style(move |_| iced::widget::container::Style {
        background: Some(ground_colour.into()),
        border: Border {
            color: edge,
            width: look.border,
            radius: (look.radius * 0.8).into(),
        },
        shadow: Shadow {
            color: halo,
            offset: Vector::new(0.0, 2.0),
            blur_radius: 4.0 + 10.0 * look.intensity,
        },
        ..Default::default()
    });
    ground(
        container(pill)
            .center_x(Length::Fill)
            .padding(iced::Padding::ZERO.top(24)),
        t.chat,
    )
}
