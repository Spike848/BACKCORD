//! Themes' live preview: a small BACKCORD (the server list, a channel list,
//! a call's tiles, two messages, the member list, a right-click menu, a
//! profile card and, while it's on, the Dynamic Island) drawn with plain
//! boxes from the theme shown and Themes' settings as they are now. Each
//! drag of a slider redraws it, before it's let go of: the roundness
//! sliders through the renderers' own corners, as the whole window, the
//! rest from the values here. It decodes no picture: the background and
//! the DMs icon are the handles the window already holds. See
//! docs/themes.md.

use backcord_core::theme as palette;
use iced::{
    Alignment, Border, Color, Element, Length, Shadow, Vector,
    widget::{Space, column, container, image, responsive, row, stack, text},
};

use crate::{app::Message, controls::placed, ctx::Ctx, fonts::BOLD, pictures::Icon, themes::color};

/// Its height, and the width from which the member list shows.
pub const HEIGHT: f32 = 214.0;
const MEMBERS_FROM: f32 = 560.0;
/// The server list's width and an icon's side in it.
const RAIL: f32 = 52.0;
const ICON: f32 = 30.0;

/// The preview of `theme`, as wide as there's room.
pub fn view<'a>(ctx: Ctx<'a>, theme: palette::Theme) -> Element<'a, Message> {
    responsive(move |size| drawn(ctx, theme, size.width))
        .height(HEIGHT)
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

/// A box of `colour`, its corners `radius`.
fn blob<'a>(width: f32, height: f32, colour: Color, radius: f32) -> Element<'a, Message> {
    container(Space::new())
        .width(width)
        .height(height)
        .style(move |_| crate::style::rounded(colour, radius))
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

fn drawn<'a>(ctx: Ctx<'a>, p: palette::Theme, width: f32) -> Element<'a, Message> {
    let prefs = &ctx.layout.prefs;
    let c = color;
    let (mut rail, mut sidebar, mut chat, mut panel, mut stage) =
        (c(p.rail), c(p.sidebar), c(p.chat), c(p.panel), c(p.stage));
    let (raised, field, hover, active, line) =
        (c(p.raised), c(p.field), c(p.hover), c(p.active), c(p.line));
    let (ink, secondary, muted, accent, on_accent) = (
        c(p.text),
        c(p.secondary),
        c(p.muted),
        c(p.accent),
        c(p.on_accent),
    );
    let (link, live, danger) = (c(p.link), c(p.live), c(p.danger));
    // People's faces stand for their pictures, in colours of their own.
    let (sam, robin, alex) = (
        Color::from_rgb8(0xc2, 0x7c, 0x2a),
        Color::from_rgb8(0x3e, 0x8e, 0x5e),
        Color::from_rgb8(0x7a, 0x5c, 0xc8),
    );
    // The custom background under it, letting the grounds through as the
    // window does.
    let ground = crate::backdrop::preview_ground(ctx, c(p.chat));
    if let Some((_, solid)) = &ground {
        chat.a = 0.0;
        for wall in [&mut rail, &mut sidebar, &mut panel, &mut stage] {
            wall.a *= solid * 0.5;
        }
    }
    let percent =
        |value: Option<u8>, default: u8| f32::from(value.unwrap_or(default).min(100)) / 100.0;
    let opacity = percent(prefs.menu_opacity, 100);
    let menu_blur = percent(prefs.menu_blur, 0);
    let profile_blur = percent(prefs.profile_blur, 0);
    let members = width >= MEMBERS_FROM;
    let list = if width < 480.0 { 108.0 } else { 128.0 };

    // The server list: the DMs' face, then three servers and Add a Server.
    let home: Element<'a, Message> =
        match crate::rail::home_face(prefs, ctx.themes.chosen_id(), crate::rail::TILE as u32) {
            Some(handle) => image(handle).width(ICON).height(ICON).into(),
            None => container(ctx.look.glyph(Icon::Logo, 18, on_accent))
                .center(ICON)
                .style(move |_| crate::style::rounded(accent, ICON / 2.0))
                .into(),
        };
    let server = |letter: &'a str, lit: bool| -> Element<'a, Message> {
        let colour = if lit { accent } else { raised };
        let letter_ink = if lit { on_accent } else { ink };
        let icon = stack![
            face(ICON, colour, None),
            container(text(letter).size(12).font(BOLD).color(letter_ink)).center(ICON),
        ];
        // The chosen one's pill at the rail's edge.
        let pill = if lit {
            blob(4.0, 20.0, ink, 2.0)
        } else {
            Space::new().width(4).into()
        };
        row![pill, icon]
            .spacing(7)
            .align_y(Alignment::Center)
            .width(RAIL)
            .into()
    };
    let servers = column![
        container(home).center_x(RAIL),
        container(blob(22.0, 2.0, line, 1.0)).center_x(RAIL),
        server("B", true),
        server("G", false),
        server("M", false),
        container(stack![
            face(ICON, raised, None),
            container(ctx.look.glyph(Icon::Plus, 14, live)).center(ICON),
        ])
        .center_x(RAIL),
    ]
    .spacing(7)
    .padding(iced::Padding {
        top: 10.0,
        ..iced::Padding::ZERO
    });
    let servers = container(servers)
        .width(RAIL)
        .height(Length::Fill)
        .style(move |_| crate::style::fill(rail));

    // The channel list: a read channel, the open one, one pointed at, and
    // a voice channel with two in it, one speaking.
    let channel = |name: &'a str, ground: Option<Color>, inked: Color| -> Element<'a, Message> {
        container(
            row![
                ctx.look.glyph(Icon::Hash, 12, inked),
                words(name, 12.0, inked)
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .padding([0, 6])
        .height(22)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .style(move |_| crate::style::rounded(ground.unwrap_or(Color::TRANSPARENT), 4.0))
        .into()
    };
    let in_call = |name: &'a str, speaking: bool| -> Element<'a, Message> {
        row![
            face(
                16.0,
                if speaking { sam } else { robin },
                speaking.then_some((live, true))
            ),
            words(name, 11.0, if speaking { ink } else { secondary }),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .padding(iced::Padding {
            left: 22.0,
            ..iced::Padding::ZERO
        })
        .into()
    };
    let channels = column![
        container(words("BACKCORD Lab", 12.0, ink).font(BOLD))
            .padding([0, 10])
            .height(30)
            .align_y(Alignment::Center),
        blob(list, 1.0, line, 0.0),
        column![
            channel("welcome", None, muted),
            channel("general", Some(active), ink),
            channel("memes", Some(hover), secondary),
            container(
                row![
                    ctx.look.glyph(Icon::Volume, 12, live),
                    words(backcord_iced_kit::i18n::tr("Lounge"), 12.0, secondary)
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .padding([0, 6])
            .height(22)
            .align_y(Alignment::Center),
            in_call("Sam", true),
            in_call("Robin", false),
        ]
        .spacing(2)
        .padding([6, 6]),
    ];
    let channels = container(channels)
        .width(list)
        .height(Length::Fill)
        .style(move |_| crate::style::fill(sidebar));

    // The chat: its header, the call's tiles, two messages, the composer.
    let tile = |speaking: bool| -> Element<'a, Message> {
        container(face(28.0, if speaking { sam } else { robin }, None))
            .center_x(96)
            .center_y(56)
            .style(move |_| iced::widget::container::Style {
                background: Some(raised.into()),
                border: Border {
                    color: if speaking { live } else { Color::TRANSPARENT },
                    width: if speaking { 2.0 } else { 0.0 },
                    radius: 8.0.into(),
                },
                shadow: if speaking {
                    backcord_iced_kit::style::glow_shadow(live, 96.0)
                } else {
                    Shadow::default()
                },
                ..Default::default()
            })
            .into()
    };
    let call = container(row![tile(true), tile(false)].spacing(10))
        .padding([8, 12])
        .width(Length::Fill)
        .style(move |_| crate::style::fill(stage));
    let message = |who: &'a str,
                   hue: Color,
                   when: &'a str,
                   body: Element<'a, Message>|
     -> Element<'a, Message> {
        row![
            face(28.0, hue, None),
            column![
                row![words(who, 12.0, ink).font(BOLD), words(when, 10.0, muted)]
                    .spacing(6)
                    .align_y(Alignment::Center),
                body,
            ]
            .spacing(1),
        ]
        .spacing(8)
        .into()
    };
    let messages = column![
        message(
            "Sam",
            sam,
            "21:04",
            words(
                backcord_iced_kit::i18n::tr("The new theme looks great!"),
                12.0,
                ink
            )
            .into()
        ),
        message(
            "Robin",
            robin,
            "21:05",
            row![
                words(backcord_iced_kit::i18n::tr("Mine is on"), 12.0, ink),
                words("backcord.app", 12.0, link)
            ]
            .spacing(4)
            .into()
        ),
    ]
    .spacing(8)
    .padding([8, 12]);
    let composer = container(
        container(words(
            backcord_iced_kit::i18n::tr("Message #general"),
            12.0,
            muted,
        ))
        .padding([0, 10])
        .height(28)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .style(move |_| crate::style::rounded(field, 8.0)),
    )
    .padding([0, 12]);
    let conversation = column![
        container(
            row![
                ctx.look.glyph(Icon::Hash, 14, muted),
                words("general", 12.0, ink).font(BOLD)
            ]
            .spacing(4)
            .align_y(Alignment::Center)
        )
        .padding([0, 12])
        .height(30)
        .align_y(Alignment::Center),
        container(Space::new())
            .width(Length::Fill)
            .height(1)
            .style(move |_| crate::style::fill(line)),
        call,
        messages,
        Space::new().height(Length::Fill),
        composer,
        Space::new().height(8),
    ]
    .width(Length::Fill)
    .height(Length::Fill);
    let conversation = container(conversation)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| crate::style::fill(chat));
    let mut window = row![servers, channels, conversation];
    let member_width = 100.0;
    if members {
        let member = |name: &'a str, hue: Color, online: bool| -> Element<'a, Message> {
            row![
                stack![
                    face(20.0, hue, None),
                    placed(
                        face(8.0, if online { live } else { muted }, None),
                        13.0,
                        13.0
                    ),
                ],
                words(name, 11.0, if online { ink } else { muted }),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .into()
        };
        let list = column![
            words(backcord_iced_kit::i18n::tr("ONLINE — 2"), 10.0, muted).font(BOLD),
            member("Sam", sam, true),
            member("Robin", robin, true),
            member("Alex", alex, false),
        ]
        .spacing(8)
        .padding([10, 10]);
        window = window.push(
            container(list)
                .width(member_width)
                .height(Length::Fill)
                .style(move |_| crate::style::fill(panel)),
        );
    }

    // A right-click menu over the messages, and the profile card of
    // someone in the member list beside it.
    let menu_ground = ctx.look.theme.menu;
    let menu_line = ctx.look.theme.menu_line;
    let item = |label: &'a str, inked: Color, lit: bool| -> Element<'a, Message> {
        container(words(label, 11.0, inked))
            .padding([0, 8])
            .height(22)
            .width(Length::Fill)
            .align_y(Alignment::Center)
            .style(move |_| {
                crate::style::rounded(if lit { accent } else { Color::TRANSPARENT }, 4.0)
            })
            .into()
    };
    let menu = glass(
        column![
            item(backcord_iced_kit::i18n::tr("Reply"), ink, false),
            item(backcord_iced_kit::i18n::tr("Copy Text"), on_accent, true),
            item(backcord_iced_kit::i18n::tr("Delete Message"), danger, false),
        ]
        .spacing(1)
        .padding(4),
        120.0,
        Color {
            a: 1.0,
            ..menu_ground
        },
        menu_line,
        opacity,
        menu_blur,
    );
    let card_ground = Color {
        a: 1.0,
        ..c(p.panel)
    };
    let card = glass(
        column![
            stack![
                blob(150.0, 38.0, accent, 8.0),
                placed(face(40.0, sam, Some((card_ground, false))), 10.0, 16.0),
            ]
            .height(58),
            column![
                words("Sam", 13.0, ink).font(BOLD),
                words("sam.codes", 11.0, secondary),
                container(words(
                    backcord_iced_kit::i18n::tr("Message @Sam"),
                    10.0,
                    muted
                ))
                .padding([0, 6])
                .height(22)
                .width(Length::Fill)
                .align_y(Alignment::Center)
                .style(move |_| crate::style::rounded(field, 4.0)),
            ]
            .spacing(3)
            .padding(iced::Padding {
                top: 0.0,
                right: 10.0,
                bottom: 10.0,
                left: 10.0,
            }),
        ],
        150.0,
        card_ground,
        Color { a: 0.0, ..line },
        opacity,
        profile_blur,
    );
    // The card at the chat's right, beside the call's tiles; the menu
    // lower, over the last message and the composer.
    let card_x = if members {
        width - member_width - 150.0 - 10.0
    } else {
        width - 150.0 - 10.0
    };
    let menu_x = RAIL + list + 64.0;
    let mut layers = stack![];
    if let Some((under, _)) = ground {
        layers = layers.push(under);
    }
    layers = layers
        .push(window)
        .push(placed(
            menu,
            menu_x.min(card_x - 132.0).max(RAIL + 8.0),
            142.0,
        ))
        .push(placed(card, card_x.max(RAIL + 8.0), 36.0));
    if let Some(island) = island(ctx, accent) {
        layers = layers.push(container(island).center_x(width).padding(iced::Padding {
            top: 4.0,
            ..iced::Padding::ZERO
        }));
    }
    // The window's own corners, where Windows draws them as Themes says.
    let corners = if cfg!(windows) {
        let drawn = if ctx.own_title_bar { 0 } else { 8 };
        f32::from(prefs.window_corners.unwrap_or(drawn))
    } else {
        8.0
    };
    let edge = ctx.look.theme.edge;
    container(layers.width(width).height(HEIGHT))
        .clip(true)
        .style(move |_| iced::widget::container::Style {
            border: Border {
                color: edge,
                width: 1.0,
                radius: corners.into(),
            },
            ..Default::default()
        })
        .into()
}

/// The Dynamic Island, small, while it's on: its ground, edge, glow,
/// corners and inks as Themes sets them.
fn island<'a>(ctx: Ctx<'a>, accent: Color) -> Option<Element<'a, Message>> {
    let prefs = &ctx.layout.prefs;
    if prefs.island != Some(true) {
        return None;
    }
    let look = crate::island::Look::of(prefs, accent);
    // Drawn at 26 px of its 44.
    let scale = 26.0 / crate::island::HEIGHT;
    let (ground, edge) = (look.ground(), look.edge());
    let halo = Color {
        a: 0.45 * look.intensity,
        ..look.glow
    };
    let ink = look.ink;
    Some(
        container(
            row![
                ctx.look.glyph(Icon::Volume, 12, look.glow),
                words(backcord_iced_kit::i18n::tr("Lounge"), 11.0, ink).font(BOLD),
                Space::new().width(Length::Fill),
                words("0:42", 11.0, faded(ink, 0.7)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .width(150)
        .height(26)
        .padding([0, 10])
        .align_y(Alignment::Center)
        .style(move |_| iced::widget::container::Style {
            background: Some(ground.into()),
            border: Border {
                color: edge,
                width: look.border,
                radius: (look.radius * scale).into(),
            },
            shadow: Shadow {
                color: halo,
                offset: Vector::new(0.0, 2.0),
                blur_radius: 4.0 + 10.0 * look.intensity,
            },
            ..Default::default()
        })
        .into(),
    )
}
