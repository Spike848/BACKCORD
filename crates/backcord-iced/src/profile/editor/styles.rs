//! What the editor customizes beside the card: the avatar, decoration,
//! effect, nameplate and banner tiles, the theme, and the name's styles.

use crate::widgets::scroll_view;
use backcord_core::{
    application::{ProfileEditor, ProfileText},
    chat::ProfilePicture,
};
use iced::{
    Alignment, Color, Element, Length, Padding, Size,
    widget::{Space, button, column, container, row, stack, text},
};

use crate::profile::Mode;
use crate::{
    app::Message,
    controls::{self, lights},
    elide::elide,
    fonts::{BOLD, SEMIBOLD},
    pictures::Icon,
    style::{corners, hex, rounded},
    widgets::{Pic, PlateRow},
};

use super::{Editor, Event, Pop, SIDE, TILE, message};
use backcord_core::chat::CollectibleKind;

/// What the main profile wears, down the card's left, in the order
/// Discord's editor has it; what only Discord's shop sets opens it.
pub(super) fn customize<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a Editor,
    core: &'a ProfileEditor,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let shown = &editor.shown;
    let profile = shown.look.profile();
    let ready = !core.loading() && !core.saving && core.reading.is_none();
    let avatar_enabled = ready && core.may_picture(ProfilePicture::Avatar);
    let banner_enabled = ready && core.may_picture(ProfilePicture::Banner);
    let look_enabled = core.may_write(ProfileText::ThemeTop);
    let choose = |kind: CollectibleKind| Some(message(Event::Wardrobe(Some(kind))));
    let plus = || Element::from(ctx.look.glyph(Icon::Plus, 26, theme.text));
    let group = |title: &'a str, body: Element<'a, Message>| {
        column![elide(title).size(14).font(SEMIBOLD).color(theme.text), body].spacing(8)
    };
    // What BACKCORD alone shows, which saving doesn't send, says so.
    let local_note = |note: &'static str| {
        text(backcord_iced_kit::i18n::tr(note))
            .size(12)
            .color(theme.muted)
    };
    // The avatar, one just picked too, `side` across.
    let face = |side: f32| ctx.face(shown.face(side));
    // The account's nameplate fills its tile, playing and as strong as
    // under the pointer, with the avatar and name over it, as the
    // account card composes it; without one, the empty row and add.
    let nameplate_face: Element<'a, Message> =
        match crate::members::account_plate(ctx, 42.0, true, true) {
            Some((plate, palette)) => PlateRow::new(
                row![
                    face(35.0),
                    elide(profile.name.as_str())
                        .size(16)
                        .font(BOLD)
                        .color(theme.text),
                ]
                .spacing(7)
                .padding([0, 6])
                .height(42)
                .align_y(Alignment::Center),
                Some(plate),
                palette,
                theme.raised,
                0.0,
                1.0,
            )
            .account()
            .into(),
            None => row![
                face(26.0),
                container(Space::new())
                    .width(Length::Fill)
                    .height(12)
                    .style({
                        let hover = theme.hover;
                        move |_| rounded(hover, 6)
                    }),
                ctx.look.glyph(Icon::Plus, 22, theme.text),
            ]
            .spacing(8)
            .padding([0, 8])
            .align_y(Alignment::Center)
            .into(),
        };
    let nameplate = cell(
        ctx,
        backcord_iced_kit::i18n::tr("Nameplate"),
        nameplate_face,
        42.0,
        None,
        choose(CollectibleKind::Nameplate),
    );
    let avatar = cell(
        ctx,
        backcord_iced_kit::i18n::tr("Change Avatar"),
        face(72.0),
        100.0,
        None,
        avatar_enabled.then(|| message(Event::Pick(ProfilePicture::Avatar))),
    );
    let decoration = cell(
        ctx,
        backcord_iced_kit::i18n::tr("Avatar Decoration"),
        if profile.decoration.is_some() {
            crate::profile::body::profile_avatar(
                ctx,
                shown,
                64.0,
                true,
                Color::TRANSPARENT,
                Mode::Card,
            )
        } else {
            plus()
        },
        100.0,
        None,
        choose(CollectibleKind::Decoration),
    );
    // The name as large as fits its tile on one line: a long one smaller,
    // and one still too long cut short with an ellipsis.
    // A name of blanks alone would leave the tile empty: the username
    // shows the style instead.
    let name = if backcord_core::backcord_discord::ready::blank_name(&profile.name) {
        profile.handle.as_str()
    } else {
        profile.name.as_str()
    };
    let name_size = (180.0 / (name.chars().count().max(1) as f32 * 0.62)).clamp(11.0, 24.0);
    let style = cell(
        ctx,
        backcord_iced_kit::i18n::tr("Display Name Style"),
        crate::profile::body::profile_name_cut(
            ctx,
            shown,
            name,
            name_size,
            theme.text,
            SIDE - 32.0 - 16.0,
        ),
        42.0,
        None,
        look_enabled.then(|| message(Event::Style(crate::profile::name_style::Event::Open))),
    );
    // The accent, or with no banner or theme the avatar's colour, as
    // the card's banner has it.
    let accent = crate::profile::banner_ground(ctx, shown).map(hex);
    let theme_fill = profile.theme.map(|[top, bottom]| (hex(top), hex(bottom)));
    let mut theme_cell = stack![cell(
        ctx,
        backcord_iced_kit::i18n::tr("Theme"),
        Space::new().into(),
        100.0,
        theme_fill,
        None
    )];
    if look_enabled {
        // Without a theme, empty handles.
        let [top, bottom] = profile
            .theme
            .map_or([Color::TRANSPARENT; 2], |colours| colours.map(hex));
        theme_cell = theme_cell.push(
            container(
                column![
                    crate::profile::editor::colour::theme_handle(ctx, editor, core, Pop::Top, top),
                    Space::new().height(Length::Fill),
                    crate::profile::editor::colour::theme_handle(
                        ctx,
                        editor,
                        core,
                        Pop::Bottom,
                        bottom
                    ),
                ]
                .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .height(100)
            .align_x(Alignment::Center)
            .padding(4),
        );
    }
    let banner_still = profile
        .banner
        .as_deref()
        .and_then(|url| crate::profile::profile_picture(ctx, shown, url, 100, 100, true));
    let size = Size::new(100.0, 100.0);
    let banner_moving = crate::profile::profile_moving(
        ctx,
        shown,
        profile.banner.as_deref(),
        size,
        iced::Rectangle::with_size(size),
    );
    let banner_face: Element<'a, Message> = match (banner_moving, banner_still) {
        (Some(moving), still) => moving.forever().still(still).radius(6.0).into(),
        (None, Some(still)) => Pic::new(still, size).radius(6.0).into(),
        (None, None) if accent.is_none() && profile.banner.is_none() => {
            text(backcord_iced_kit::i18n::tr("No banner"))
                .size(14)
                .color(theme.muted)
                .into()
        }
        (None, None) => Space::new().into(),
    };
    // Under a picture that's see-through lies the theme, as on the card.
    let banner_fill = theme_fill
        .filter(|_| profile.banner.is_some())
        .or(accent.map(|accent| (accent, accent)));
    let banner = cell(
        ctx,
        backcord_iced_kit::i18n::tr("Change Banner"),
        banner_face,
        100.0,
        banner_fill,
        banner_enabled.then(|| message(Event::Pick(ProfilePicture::Banner))),
    );
    let effect = cell(
        ctx,
        backcord_iced_kit::i18n::tr("Profile Effect"),
        crate::profile::cosmetic::effect_tile(ctx, shown, Size::new(TILE, 100.0))
            .unwrap_or_else(plus),
        100.0,
        None,
        choose(CollectibleKind::Effect),
    );
    let frame = cell(
        ctx,
        backcord_iced_kit::i18n::tr("Profile Frame"),
        crate::profile::cosmetic::frame_tile(ctx, shown, Size::new(TILE, 100.0))
            .unwrap_or_else(plus),
        100.0,
        None,
        choose(CollectibleKind::Frame),
    );
    // The badges the profile shows, as many as the tile has room for,
    // which open their window.
    let mut badge_row = row![].spacing(6).align_y(Alignment::Center);
    for badge in profile.badges.iter().take(7) {
        if let Some(picture) =
            crate::profile::profile_picture(ctx, shown, &badge.icon, 20, 20, false)
        {
            badge_row = badge_row.push(Pic::square(picture, 20.0));
        }
    }
    let badges = cell(
        ctx,
        backcord_iced_kit::i18n::tr("Badges"),
        if profile.badges.is_empty() {
            plus()
        } else {
            container(badge_row).padding([0, 10]).into()
        },
        42.0,
        None,
        Some(message(Event::Badges(true))),
    );
    let head = row![
        container(super::menus::side_switch(ctx, editor, core))
            .width(Length::Fill)
            .clip(true),
        ctx.look
            .icon_button(
                Icon::ChevronsRight,
                backcord_iced_kit::i18n::tr("Hide Styles"),
                message(Event::Side(false))
            )
            .size(30.0, 16)
            .below(),
    ]
    .spacing(4)
    .padding(Padding {
        left: 10.0,
        right: 8.0,
        ..Padding::ZERO
    })
    .height(50)
    .align_y(Alignment::Center);
    // Without Nitro, the banner's colour, a well as wide as the column, as
    // Discord's; with it, the theme's colours and the banner's picture.
    let banner_group = if core.may_write(ProfileText::Colour) {
        let well = cell(
            ctx,
            backcord_iced_kit::i18n::tr("Banner Color"),
            Space::new().into(),
            42.0,
            accent.map(|accent| (accent, accent)),
            ready.then(|| message(Event::Picture(ProfilePicture::Banner))),
        );
        group(backcord_iced_kit::i18n::tr("Banner Color"), well)
    } else {
        group(
            backcord_iced_kit::i18n::tr("Theme & Banner"),
            row![theme_cell, banner].spacing(8).into(),
        )
    };
    // Discord's NEW beside the name's styles.
    let new = container(
        text(backcord_iced_kit::i18n::tr("NEW"))
            .size(10)
            .font(BOLD)
            .color(theme.accent_ink())
            .wrapping(text::Wrapping::None),
    )
    .padding([1, 6])
    .style({
        let accent = theme.accent;
        move |_| rounded(accent, 8)
    });
    let style_title = row![
        elide(backcord_iced_kit::i18n::tr("Display Name Style"))
            .size(14)
            .font(SEMIBOLD)
            .color(theme.text),
        new,
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    // Custom Typing Indicator: the line as the chat shows it, which opens
    // its window. Discord offers it with Nitro alone; without (or with
    // Basic) the tile does nothing and says so.
    let mut typing = column![cell(
        ctx,
        backcord_iced_kit::i18n::tr("Typing Indicator"),
        crate::profile::typing_style::tile_face(
            ctx,
            core.typing_style.as_ref(),
            profile.name.as_str()
        ),
        42.0,
        None,
        (ready && core.may_style_typing())
            .then(|| message(Event::Typing(crate::profile::typing_style::Event::Open))),
    )]
    .spacing(6);
    if !core.may_style_typing() {
        typing = typing.push(
            text(backcord_iced_kit::i18n::tr(
                "Custom typing indicators take Nitro.",
            ))
            .size(12)
            .color(theme.muted),
        );
    }
    let mut decorations = column![row![avatar, decoration].spacing(8)].spacing(6);
    if local_decoration(ctx) {
        decorations = decorations.push(local_note(
            "Local Decoration: only visible to you, Discord isn't told.",
        ));
    }
    let mut badges = column![badges].spacing(6);
    if spoofs_badges(&shown.look.spoofer) {
        badges = badges.push(local_note(
            "Badge Spoofer's badges: only visible to you, Discord isn't told.",
        ));
    }
    let list = column![
        group(backcord_iced_kit::i18n::tr("Nameplate"), nameplate),
        group(
            backcord_iced_kit::i18n::tr("Avatar & Decorations"),
            decorations.into()
        ),
        banner_group,
        group(
            backcord_iced_kit::i18n::tr("Profile Effects & Frames"),
            row![effect, frame].spacing(8).into()
        ),
        column![style_title, style].spacing(8),
        group(
            backcord_iced_kit::i18n::tr("Typing Indicator"),
            typing.into()
        ),
        group(backcord_iced_kit::i18n::tr("Badges"), badges.into()),
    ]
    .spacing(16)
    .padding(16);
    let mut side = column![
        head,
        container(Space::new())
            .width(Length::Fill)
            .height(1)
            .style({
                let line = theme.line;
                move |_| rounded(line, 0)
            }),
        scroll_view(list).height(Length::Fill),
    ];
    if !core.nitro() && super::editor_card_height(ctx, editor, true) >= super::OFFER_LEAST {
        side = side.push(nitro_offer(ctx, core));
    }
    // Its left corners round as the card's, whatever Appearance's corner
    // roundness makes of them, its edge the card's line on its right.
    let (sunken, edge) = (theme.sunken, theme.edge);
    container(side)
        .width(SIDE + 1.0)
        .height(Length::Fill)
        .style(move |_| iced::widget::container::Style {
            background: Some(sunken.into()),
            border: iced::Border {
                color: edge,
                width: 1.0,
                radius: corners([super::RADIUS, 0.0, 0.0, super::RADIUS]),
            },
            ..Default::default()
        })
        .into()
}

/// Whether Local Decoration (Extra Features) puts a decoration on this
/// account that only this window shows.
fn local_decoration(ctx: crate::ctx::Ctx<'_>) -> bool {
    let prefs = &ctx.layout.prefs;
    prefs.local_decoration_on.unwrap_or(false)
        && prefs
            .local_decoration
            .as_deref()
            .is_some_and(|sku| sku.parse::<u64>().is_ok())
}

/// Whether Badge Spoofer changes the badges the profile shows here.
pub(super) fn spoofs_badges(spoofer: &backcord_core::badge_spoofer::BadgeSpoofer) -> bool {
    spoofer.on
        && (spoofer.badges != 0
            || spoofer.house != 0
            || spoofer.nitro != 0
            || spoofer.boost != 0
            || !spoofer.keep_real)
}

/// Nitro's offer pinned at the column's foot, as Discord's: a lock, what
/// it does and its button, on a purple glow.
fn nitro_offer<'a>(ctx: crate::ctx::Ctx<'a>, core: &'a ProfileEditor) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let purple = Color::from_rgb8(0x8b, 0x5c, 0xf6);
    let glow = iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
        .add_stop(0.0, Color { a: 0.12, ..purple })
        .add_stop(1.0, Color { a: 0.4, ..purple });
    let lock = container(ctx.look.glyph(Icon::Lock, 14, Color::WHITE))
        .center(26)
        .style(|_| {
            rounded(
                Color {
                    a: 0.6,
                    ..Color::BLACK
                },
                13,
            )
        });
    let label = if core.upgrade() {
        backcord_iced_kit::i18n::tr("Upgrade Nitro")
    } else {
        backcord_iced_kit::i18n::tr("Unlock with Nitro")
    };
    let button = crate::widgets::press::key_button(
        label,
        theme.text,
        8.0,
        Some(message(Event::Nitro)),
        button(
            container(
                elide(label)
                    .size(14)
                    .font(SEMIBOLD)
                    .color(theme.accent_ink())
                    .centred(),
            )
            .center_y(34),
        )
        .padding([0, 8])
        .width(Length::Fill)
        .on_press(message(Event::Nitro))
        .style(controls::lit_style(
            Some(theme.accent),
            crate::style::faded(theme.accent, 0.85),
            8.0,
        )),
    );
    container(
        column![
            container(lock)
                .width(Length::Fill)
                .align_x(Alignment::Center),
            text(backcord_iced_kit::i18n::tr(
                "Level up your look, only with Nitro"
            ))
            .size(16)
            .color(theme.text)
            .width(Length::Fill),
            button,
        ]
        .spacing(10),
    )
    .padding(Padding {
        top: 10.0,
        right: 16.0,
        bottom: 16.0,
        left: 16.0,
    })
    .width(Length::Fill)
    .style(move |_| iced::widget::container::Style {
        background: Some(glow.into()),
        border: crate::style::round(corners([0.0, 0.0, 0.0, super::RADIUS])),
        ..Default::default()
    })
    .into()
}

/// A tile of the styles column: raised, lit under the pointer while it
/// does something, filled with a colour or a gradient's two; `words` say
/// to a screen reader what it changes.
pub(super) fn cell<'a>(
    ctx: crate::ctx::Ctx<'a>,
    words: &str,
    content: Element<'a, Message>,
    height: f32,
    fill: Option<(Color, Color)>,
    pressed: Option<Message>,
) -> Element<'a, Message> {
    let (raised, hover) = (ctx.look.theme.raised, ctx.look.theme.hover);
    let enabled = pressed.is_some();
    crate::widgets::press::key_button(
        words,
        ctx.look.theme.text,
        6.0,
        pressed.clone(),
        button(container(content).center(Length::Fill).clip(true))
            .padding(0)
            .width(Length::Fill)
            .height(height)
            .on_press_maybe(pressed)
            .style(move |_, status| button::Style {
                background: Some(match fill {
                    Some((top, bottom)) => {
                        iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
                            .add_stop(0.0, top)
                            .add_stop(1.0, bottom)
                            .into()
                    }
                    None => if enabled && lights(status) {
                        hover
                    } else {
                        raised
                    }
                    .into(),
                }),
                border: crate::style::round(6),
                ..Default::default()
            }),
    )
}

/// Show Styles: a tab on the card's left edge once the column has gone.
pub(super) fn show_styles<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let edge = ctx.look.theme.edge;
    let face = crate::widgets::press::key_button(
        backcord_iced_kit::i18n::tr("Show Styles"),
        ctx.look.theme.text,
        10.0,
        Some(message(Event::Side(true))),
        button(ctx.look.glyph(Icon::Brush, 18, Color::WHITE).boxed(36))
            .padding(Padding {
                left: 7.0,
                ..Padding::ZERO
            })
            .width(42)
            .height(36)
            .on_press(message(Event::Side(true)))
            .style(move |_, _| button::Style {
                background: Some(Color::BLACK.into()),
                border: crate::style::edge(edge, 10.0),
                ..Default::default()
            }),
    );
    iced::widget::tooltip(
        face,
        controls::tip(ctx.look.theme, backcord_iced_kit::i18n::tr("Show Styles")),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6)
    .into()
}
