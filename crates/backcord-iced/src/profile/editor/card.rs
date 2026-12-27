//! The editor's card: its preview's top with the banner and avatar, the
//! status's thought, the names, the bio, and this account's own actions
//! and Nitro's offer under it.

use crate::widgets::scroll_view;
use backcord_core::{
    application::{BIO_LIMIT, NAME_LIMIT, PRONOUNS_LIMIT, ProfileEditor, ProfileText},
    chat::ProfilePicture,
};
use iced::{
    Alignment, Color, Element, Length, Padding, Point, Rectangle, Size,
    widget::{Id, Space, button, column, container, row, stack, text},
};

use crate::profile::Mode;
use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls::{Kind, action, lights, placed},
    field::{self, Field},
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    form,
    pictures::Icon,
    popover::{Popover, Side, Width},
    style::{corners, rounded},
    widgets::{
        Hover, Pic,
        press::{Role, press},
    },
};

use super::{
    AVATAR, BIO, CONNECTIONS, Editor, Event, NAME, OUTLINE_PAD, PRONOUNS, Pop, Text, heading,
    hover_edit, item, message,
};

/// The card's middle: the banner and avatar, then each text, then the
/// bar asking to save.
pub(super) fn editor_middle<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a Editor,
    core: &'a ProfileEditor,
    inks: &crate::profile::look::Inks,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let main = core.main();
    let ready = !core.loading() && !core.saving;
    let pad = if main { 32.0 } else { 24.0 };
    let mut body = column![]
        .spacing(if main { 28 } else { 16 })
        .padding(Padding {
            left: pad,
            right: if main { 8.0 } else { pad },
            bottom: pad,
            top: 0.0,
        });
    if editor.colour_open {
        body = body.push(crate::profile::editor::colour::banner_colour(ctx, core));
    }
    body = body.push(editor_names(ctx, editor, core, inks, ready));
    if main {
        body = body.push(own_actions(ctx, editor));
    }
    if !main && !core.nitro() {
        body = body.push(nitro_offer(ctx, core));
    }
    body = body.push(editor_bio(ctx, editor, core, inks, ready));
    // Profile Sets: the presets kept, each loaded into the editor with a
    // click, and Save as preset.
    if ctx.layout.prefs.profile_sets.unwrap_or(false) {
        body = body.push(profile_sets(ctx, main, inks));
    }
    // Server Profiles Toolbox: copy, paste and reset.
    if crate::settings::people_plus::Switch::ServerProfilesToolbox.on(&ctx.layout.prefs) {
        body = body.push(crate::people_plus::toolbox(
            ctx,
            main,
            heading(main, backcord_iced_kit::i18n::tr("Profile Toolbox"), inks),
            |tool| message(Event::Toolbox(tool)),
        ));
    }
    let profile = editor.shown.look.profile();
    if profile.created.is_some() || profile.joined.is_some() {
        body = body.push(
            column![
                heading(main, backcord_iced_kit::i18n::tr("Member Since"), inks),
                crate::profile::body::member_since(ctx, &editor.shown, inks, false)
            ]
            .spacing(6),
        );
    }
    if main {
        body = body.push(
            column![
                heading(main, backcord_iced_kit::i18n::tr("Connections"), inks),
                add_connection(inks.ink2, theme.text),
            ]
            .spacing(6),
        );
        body = body.push(
            column![
                heading(
                    main,
                    backcord_iced_kit::i18n::tr("Note (only visible to you)"),
                    inks
                ),
                hover_edit(
                    (
                        backcord_iced_kit::i18n::tr("Click to add a note").to_owned(),
                        theme.text,
                    ),
                    text(backcord_iced_kit::i18n::tr("Click to add a note"))
                        .size(16)
                        .color(inks.ink3)
                        .font(iced::Font {
                            style: iced::font::Style::Italic,
                            ..iced::Font::default()
                        }),
                    true,
                    message(Event::Note),
                    inks.ink,
                )
            ]
            .spacing(6),
        );
    }
    if let Some(error) = &core.error {
        body = body.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
    }
    let scroll =
        scroll_view(column![editor_top(ctx, editor, core, inks, pad), body]).height(Length::Fill);
    // A click on the card that nothing on it takes ends the editing and
    // closes the banner colour's box.
    let scroll: Element<'a, Message> = if editor.editing.is_some() || editor.colour_open {
        iced::widget::mouse_area(scroll)
            .on_press(message(Event::Edit(None)))
            .into()
    } else {
        scroll.into()
    };
    let mut middle = column![scroll];
    if core.change().is_some() || core.saving {
        let may_save =
            ready && core.reading.is_none() && core.too_long().is_none() && core.accent().is_ok();
        // On the main profile a bar of its own inside the preview's round
        // foot, its corners as round as Appearance makes the card's.
        let bar = form::Unsaved {
            pad: if main { 12.0 } else { pad },
            radius: if main { 8.0 } else { 0.0 },
            saving: core.saving,
            may_reset: ready,
            may_save,
            shake: editor.shake,
            undo: message(Event::Undo),
            save: message(Event::Save),
            hint: editor.refused.then(|| {
                backcord_iced_kit::i18n::tr(
                    "You have unsaved changes. Save them, or try again to leave without them.",
                )
            }),
        }
        .view(theme);
        middle = middle.push(container(bar).padding(if main { 8 } else { 0 }));
    }
    middle.into()
}

/// The banner with the avatar hanging over its lower edge, the status's
/// thought beside it, and on a server's what it edits and its close.
pub(super) fn editor_top<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a Editor,
    core: &'a ProfileEditor,
    inks: &crate::profile::look::Inks,
    pad: f32,
) -> Element<'a, Message> {
    let main = core.main();
    let ready = !core.loading() && !core.saving;
    let shown = &editor.shown;
    let profile = shown.look.profile();
    let banner_height = if main { 193.0 } else { 210.0 };
    let reading = core.reading.as_ref().map(|(kind, _)| *kind);
    let banner_editable = ready
        && (core.may_picture(ProfilePicture::Banner) || core.may_write(ProfileText::Colour))
        && reading.is_none();
    let banner_locked = (!main || core.nitro()) && !core.may_picture(ProfilePicture::Banner);
    // The banner: the picture (moving ones play), else its colour, else
    // with no theme the avatar's, as the card's, else the card's own.
    let ground = crate::profile::banner_backing(
        ctx,
        shown,
        inks.themed,
        if main {
            Color::TRANSPARENT
        } else {
            ctx.look.theme.raised
        },
    );
    let top_corners = [12.0, 12.0, 0.0, 0.0];
    let mut banner = stack![
        container(Space::new())
            .width(Length::Fill)
            .height(banner_height)
            .style(move |_| rounded(ground, corners(top_corners)))
    ];
    // As wide as the middle, cover-fitted.
    let width = crate::profile::editor::editor_middle_width(ctx, editor, main).round();
    let banner_size = Size::new(width, banner_height);
    let still = profile.banner.as_deref().and_then(|url| {
        crate::profile::profile_picture(ctx, shown, url, width as u32, banner_height as u32, true)
    });
    let moving = crate::profile::profile_moving(
        ctx,
        shown,
        profile.banner.as_deref(),
        banner_size,
        Rectangle::with_size(banner_size),
    );
    if let Some(moving) = moving {
        banner = banner.push(moving.forever().still(still));
    } else if let Some(still) = still {
        banner = banner.push(Pic::new(still, banner_size));
    }
    if reading == Some(ProfilePicture::Banner) {
        banner = banner.push(
            container(
                text(backcord_iced_kit::i18n::tr("Reading..."))
                    .size(14)
                    .font(BOLD)
                    .color(Color::WHITE),
            )
            .center(Length::Fill)
            .height(banner_height),
        );
    }
    let banner: Element<'a, Message> = if banner_editable || banner_locked {
        let over = stack![
            container(Space::new())
                .width(Length::Fill)
                .height(banner_height)
                .style(|_| rounded(
                    Color {
                        a: 0.35,
                        ..Color::BLACK
                    },
                    0
                )),
            container(crate::profile::editor::menus::edit_badge(
                ctx,
                banner_locked
            ))
            .width(Length::Fill)
            .align_x(Alignment::End)
            .padding(Padding {
                top: 18.0,
                right: 60.0,
                ..Padding::ZERO
            }),
        ];
        let face = crate::widgets::press::press(
            backcord_iced_kit::i18n::tr("Change Banner"),
            crate::widgets::press::Role::List {
                open: editor.pop == Some(Pop::Banner),
            },
            ctx.look.theme.text,
            banner_editable.then(|| message(Event::Picture(ProfilePicture::Banner))),
        )
        .round(0.0, -1.0)
        .closes((editor.pop == Some(Pop::Banner)).then(|| message(Event::Pop(None))))
        .wrap(
            button(Hover::new(banner, over))
                .padding(0)
                .on_press_maybe(
                    banner_editable.then(|| message(Event::Picture(ProfilePicture::Banner))),
                )
                .style(|_, _| button::Style::default()),
        );
        crate::profile::editor::menus::picture_menu(ctx, editor, core, ProfilePicture::Banner, face)
    } else {
        banner.into()
    };
    let avatar = editor_avatar(ctx, editor, core, inks, ready);
    let mut top = stack![
        Space::new()
            .width(Length::Fill)
            .height(banner_height + AVATAR / 2.0 + 8.0),
        banner,
        placed(avatar, pad - 6.0, banner_height - AVATAR / 2.0 - 6.0),
    ];
    if main {
        top = top.push(status_thought(
            ctx,
            inks,
            pad - 6.0 + AVATAR + 12.0,
            banner_height - AVATAR / 2.0 - 6.0,
        ));
    } else {
        let detail = backcord_iced_kit::i18n::t(format!("Your profile in {}", core.server_name));
        top = top.push(placed(
            // Short of the close on its right.
            container(
                crate::elide::elide(detail)
                    .size(14)
                    .font(SEMIBOLD)
                    .color(Color::WHITE),
            )
            .width(Length::Shrink)
            .max_width((width - 16.0 - 8.0 - 36.0 - 16.0).max(0.0))
            .padding([0, 10])
            .height(28)
            .align_y(Alignment::Center)
            .style(|_| {
                rounded(
                    Color {
                        a: 0.7,
                        ..Color::BLACK
                    },
                    14,
                )
            }),
            16.0,
            16.0,
        ));
        let close = crate::widgets::press::key_button(
            backcord_iced_kit::i18n::tr("Close"),
            ctx.look.theme.text,
            18.0,
            Some(message(Event::Close)),
            button(ctx.look.glyph(Icon::X, 18, Color::WHITE).boxed(36))
                .padding(0)
                .width(36)
                .height(36)
                .on_press(message(Event::Close))
                .style(|_, status| button::Style {
                    background: Some(
                        Color {
                            a: if lights(status) { 0.85 } else { 0.7 },
                            ..Color::BLACK
                        }
                        .into(),
                    ),
                    border: crate::style::round(18),
                    ..Default::default()
                }),
        );
        let close = iced::widget::tooltip(
            close,
            crate::controls::tip(ctx.look.theme, backcord_iced_kit::i18n::tr("Close")),
            iced::widget::tooltip::Position::Bottom,
        )
        .gap(6);
        top = top.push(
            container(close)
                .width(Length::Fill)
                .align_x(Alignment::End)
                .padding(16),
        );
    }
    top.into()
}

/// The avatar on its ring, the pencil (or a lock) over it while pointed
/// at, and its menu.
pub(super) fn editor_avatar<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a Editor,
    core: &'a ProfileEditor,
    inks: &crate::profile::look::Inks,
    ready: bool,
) -> Element<'a, Message> {
    let reading = core.reading.as_ref().map(|(kind, _)| *kind) == Some(ProfilePicture::Avatar);
    let enabled = core.may_picture(ProfilePicture::Avatar);
    let editable = ready && enabled && core.reading.is_none();
    let face = crate::profile::body::profile_avatar(
        ctx,
        &editor.shown,
        AVATAR,
        true,
        inks.ground,
        Mode::Side,
    );
    let ring = AVATAR + 12.0;
    let disc = move |alpha: f32| {
        container(Space::new())
            .width(AVATAR)
            .height(AVATAR)
            .style(move |_| {
                rounded(
                    Color {
                        a: alpha,
                        ..Color::BLACK
                    },
                    AVATAR / 2.0,
                )
            })
    };
    let face: Element<'a, Message> = if reading {
        stack![
            face,
            container(stack![
                disc(0.6),
                container(
                    text(backcord_iced_kit::i18n::tr("Reading..."))
                        .size(14)
                        .font(BOLD)
                        .color(Color::WHITE)
                )
                .center(AVATAR)
            ])
            .padding(6)
        ]
        .into()
    } else if ready {
        let over = container(stack![
            disc(0.45),
            container(crate::profile::editor::menus::edit_badge(ctx, !enabled)).center(AVATAR)
        ])
        .padding(6);
        Hover::new(face, over).into()
    } else {
        face
    };
    let face = crate::widgets::press::press(
        backcord_iced_kit::i18n::tr("Change Avatar"),
        crate::widgets::press::Role::List {
            open: editor.pop == Some(Pop::Avatar),
        },
        ctx.look.theme.text,
        editable.then(|| message(Event::Picture(ProfilePicture::Avatar))),
    )
    .round(ring / 2.0, -1.0)
    .closes((editor.pop == Some(Pop::Avatar)).then(|| message(Event::Pop(None))))
    .wrap(
        button(face)
            .padding(0)
            .width(ring)
            .height(ring)
            .on_press_maybe(editable.then(|| message(Event::Picture(ProfilePicture::Avatar))))
            .style(|_, _| button::Style::default()),
    );
    crate::profile::editor::menus::picture_menu(ctx, editor, core, ProfilePicture::Avatar, face)
}

/// The custom status as a thought beside the avatar, or the offer to set
/// one; a click opens its dialog.
pub(super) fn status_thought<'a>(
    ctx: crate::ctx::Ctx<'a>,
    inks: &crate::profile::look::Inks,
    x: f32,
    y: f32,
) -> Element<'a, Message> {
    let (bubble, edge) = (inks.bubble, inks.bubble_edge);
    let thought = &ctx
        .profiles
        .editor
        .get()
        .map(|editor| &editor.shown.look.thought);
    let set = thought.is_some_and(|thought| !thought.is_empty());
    let mut words = row![].spacing(4).align_y(Alignment::Center);
    if let Some(thought) = thought.filter(|_| set) {
        // An animated custom emoji plays, as on the profile.
        if let Some(emoji) = &thought.emoji {
            if let Some(playing) = ctx.playing_emoji(emoji, 17, &ctx.pictures.players) {
                words = words.push(playing.forever());
            } else if let Some(picture) = ctx.sharp_picture(emoji, 17, false) {
                words = words.push(Pic::square(picture, 17.0));
            }
        }
        words = words.push(text(thought.words.as_str()).size(14).color(inks.ink));
    } else {
        words = words.push(
            text(backcord_iced_kit::i18n::tr("Set a custom status"))
                .size(14)
                .color(inks.ink2),
        );
    }
    // Two lines at most: a long status would go on over the name.
    let face = crate::widgets::press::key_button(
        match thought.filter(|_| set) {
            Some(thought) => format!(
                "{}: {}",
                backcord_iced_kit::i18n::tr("Set a custom status"),
                thought.words
            ),
            None => backcord_iced_kit::i18n::tr("Set a custom status").to_owned(),
        },
        ctx.look.theme.text,
        16.0,
        Some(message(Event::Status)),
        button(container(words).max_height(37.0).clip(true))
            .padding([9, 13])
            .on_press(message(Event::Status))
            .style(move |_, _| button::Style {
                background: Some(bubble.into()),
                border: crate::style::edge(edge, 16.0),
                ..Default::default()
            }),
    );
    crate::profile::body::thought(
        inks,
        [(x + 2.0, y + 38.0, 10.0), (x + 16.0, y + 45.0, 20.0)],
        Point::new(x + 6.0, y + 53.0),
        container(face).max_width(180.0).into(),
    )
}

/// The name, then the username with the pronouns and the server tag,
/// the badges, and what's too long.
pub(super) fn editor_names<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a Editor,
    core: &'a ProfileEditor,
    inks: &crate::profile::look::Inks,
    ready: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let main = core.main();
    let shown = &editor.shown;
    let profile = shown.look.profile();
    let mut names = column![].spacing(2);
    if editor.editing == Some(Text::Name) {
        let placeholder = profile.handle.as_str();
        names = names.push(
            form::field(theme, NAME, placeholder, &core.name)
                .size(20)
                .padding(8)
                .on_input(|text| message(Event::Write(ProfileText::Name, text)))
                .on_submit(message(Event::Edit(None))),
        );
    } else {
        let name: Element<'a, Message> = if core.loading() {
            text(backcord_iced_kit::i18n::tr("Loading..."))
                .size(if main { 24 } else { 26 })
                .font(BOLD)
                .color(inks.ink)
                .into()
        } else {
            // Cut short with an ellipsis, with room for its pencil and
            // outline, as Discord's preview has a long name.
            let room = crate::profile::editor::editor_middle_width(ctx, editor, main)
                - if main { 32.0 + 8.0 } else { 48.0 }
                - 27.0
                - 14.0;
            crate::profile::body::profile_name_cut(
                ctx,
                shown,
                &profile.name,
                if main { 24.0 } else { 26.0 },
                inks.ink,
                room,
            )
        };
        let pencil = ctx.look.glyph(Icon::Pen, 15, inks.ink3);
        let enabled = ready && core.may_write(ProfileText::Name);
        names = names.push(hover_edit(
            (
                format!(
                    "{}: {}",
                    backcord_iced_kit::i18n::tr("Display Name"),
                    profile.name
                ),
                theme.text,
            ),
            row![name, Hover::new(Space::new().width(15), pencil)]
                .spacing(12)
                .align_y(Alignment::Center),
            enabled,
            message(Event::Edit(Some(Text::Name))),
            inks.ink,
        ));
    }
    // The username, a dot and the pronouns, as Discord's; what doesn't
    // fit goes to the next line rather than past the card.
    let mut line = row![
        text(profile.handle.as_str())
            .size(14)
            .font(MEDIUM)
            .color(inks.ink2),
        text("\u{2022}").size(10).color(inks.ink3),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    let fallback = core
        .profile
        .as_ref()
        .map_or("", |profile| profile.fallback.pronouns.as_str());
    if editor.editing == Some(Text::Pronouns) {
        let placeholder = if fallback.is_empty() {
            backcord_iced_kit::i18n::tr("Add your pronouns")
        } else {
            fallback
        };
        line = line.push(
            form::field(theme, PRONOUNS, placeholder, &core.pronouns)
                .size(14)
                .padding(6)
                .width(220)
                .on_input(|text| message(Event::Write(ProfileText::Pronouns, text)))
                .on_submit(message(Event::Edit(None))),
        );
    } else {
        let words_set = !core.pronouns.is_empty() || !fallback.is_empty();
        let (words, ink) = if !core.pronouns.is_empty() {
            (core.pronouns.as_str(), inks.ink2)
        } else if !fallback.is_empty() {
            (fallback, inks.ink2)
        } else {
            (backcord_iced_kit::i18n::tr("Add pronouns"), inks.ink3)
        };
        // The placeholder in italics, as Discord's.
        let font = if words_set {
            MEDIUM
        } else {
            iced::Font {
                style: iced::font::Style::Italic,
                ..MEDIUM
            }
        };
        line = line.push(hover_edit(
            (
                format!("{}: {words}", backcord_iced_kit::i18n::tr("Pronouns")),
                theme.text,
            ),
            text(words)
                .size(14)
                .font(font)
                .color(ink)
                .wrapping(text::Wrapping::WordOrGlyph),
            ready,
            message(Event::Edit(Some(Text::Pronouns))),
            inks.ink,
        ));
    }
    names = names.push(line.wrap().vertical_spacing(4));
    // The server tag worn, then the badges, on their own line.
    if main {
        let mut marks = row![crate::profile::editor::menus::tag_picker(ctx, editor, inks)]
            .spacing(8)
            .align_y(Alignment::Center);
        if !profile.badges.is_empty() {
            marks = marks.push(crate::profile::body::badge_rows(ctx, shown));
        }
        names = names.push(
            container(marks.wrap().vertical_spacing(6)).padding(Padding {
                top: 8.0,
                ..Padding::ZERO
            }),
        );
    }
    // The core counts the limits; the bio's says so under the bio.
    let too_long = match core.too_long() {
        Some(ProfileText::Name) if main => Some(backcord_iced_kit::i18n::t(format!(
            "A display name can be up to {NAME_LIMIT} characters."
        ))),
        Some(ProfileText::Name) => Some(backcord_iced_kit::i18n::t(format!(
            "A nickname can be up to {NAME_LIMIT} characters."
        ))),
        Some(ProfileText::Pronouns) => Some(backcord_iced_kit::i18n::t(format!(
            "Pronouns can be up to {PRONOUNS_LIMIT} characters."
        ))),
        _ => None,
    };
    if let Some(words) = too_long {
        names = names.push(text(words).size(14).color(theme.danger_text));
    }
    names.into()
}

/// What others would press on one's own profile: Message can't be sent
/// to oneself; the shop; More with Copy User ID.
pub(super) fn own_actions<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a Editor,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let square = |icon: Icon, label: &'static str, role: Role, pressed: Message| {
        let (ground, lit) = (theme.raised, theme.hover);
        let face = press(label, role, theme.text, Some(pressed.clone()))
            .round(8.0, -1.0)
            .closes((role == Role::List { open: true }).then(|| message(Event::Pop(None))))
            .wrap(
                button(ctx.look.glyph(icon, 18, theme.text).boxed(34))
                    .padding(0)
                    .width(34)
                    .height(34)
                    .on_press(pressed)
                    .style(crate::controls::lit_style(Some(ground), lit, 8.0)),
            );
        iced::widget::tooltip(
            face,
            crate::controls::tip(theme, label),
            iced::widget::tooltip::Position::Top,
        )
        .gap(6)
    };
    let more = (editor.pop == Some(Pop::More)).then(|| {
        crate::profile::editor::menus::menu_list(
            ctx,
            vec![(
                item(
                    backcord_iced_kit::i18n::tr("Copy User ID").into(),
                    Some(Icon::Copy),
                    false,
                ),
                message(Event::CopyId),
            )],
        )
    });
    let more = Popover::new(
        square(
            Icon::Ellipsis,
            backcord_iced_kit::i18n::tr("More"),
            Role::List {
                open: editor.pop == Some(Pop::More),
            },
            message(Event::Pop(Some(Pop::More))),
        ),
        more,
        Side::Below,
    )
    .width(Width::Own(170.0))
    .gap(4.0)
    .outside(message(Event::Pop(None)));
    row![
        action(
            theme,
            backcord_iced_kit::i18n::tr("Message"),
            Kind::Plain,
            None
        ),
        square(
            Icon::Shop,
            backcord_iced_kit::i18n::tr("Shop"),
            Role::Button,
            message(Event::Shop(None))
        ),
        more,
    ]
    .spacing(8)
    .into()
}

/// Discord's offer, over what Nitro unlocks in a server.
pub(super) fn nitro_offer<'a>(
    ctx: crate::ctx::Ctx<'a>,
    core: &'a ProfileEditor,
) -> Element<'a, Message> {
    // No Nitro Upsell: the offer goes.
    if backcord_core::tweaks::Tweak::NoNitroUpsell.on() {
        return iced::widget::Space::new().into();
    }
    let theme = ctx.look.theme;
    let sunken = theme.sunken;
    container(
        row![
            ctx.look.glyph(Icon::Lock, 20, theme.accent),
            column![
                text(backcord_iced_kit::i18n::tr("Make unique profiles for each server"))
                    .size(14)
                    .font(BOLD)
                    .color(theme.text),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr("Customize your profile for every server, from avatar decorations to bios. Only with Nitro.")
                ),
            ]
            .spacing(2)
            .width(Length::Fill),
            action(
                theme,
                if core.upgrade() {
                    backcord_iced_kit::i18n::tr("Upgrade Nitro")
                } else {
                    backcord_iced_kit::i18n::tr("Unlock with Nitro")
                },
                Kind::Primary,
                Some(message(Event::Nitro)),
            )
            .small(),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(12)
    .style(move |_| rounded(sunken, 8))
    .into()
}

/// Profile Sets' section: a button for each preset kept, its cross, and
/// Save as preset.
fn profile_sets<'a>(
    ctx: crate::ctx::Ctx<'a>,
    main: bool,
    inks: &crate::profile::look::Inks,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let mut list = column![heading(
        main,
        backcord_iced_kit::i18n::tr("Profile Presets"),
        inks
    )]
    .spacing(6);
    for (at, set) in ctx.layout.prefs.profile_set_list.iter().enumerate() {
        let load = iced::widget::button(text(set.label.as_str()).size(14).color(theme.text))
            .padding([6, 10])
            .width(Length::Fill)
            .style(crate::controls::lit_style(None, theme.active, 4.0))
            .on_press(message(Event::LoadSet(at)))
            .by_keys(set.label.as_str(), theme.text);
        let forget = iced::widget::button(ctx.look.glyph(Icon::X, 14, theme.muted).exact())
            .padding(6)
            .style(crate::controls::lit_style(None, theme.active, 4.0))
            .on_press(message(Event::ForgetSet(at)))
            .by_keys(backcord_iced_kit::i18n::tr("Delete preset"), theme.text);
        let forget = iced::widget::tooltip(
            forget,
            crate::controls::tip(theme, backcord_iced_kit::i18n::tr("Delete preset")),
            iced::widget::tooltip::Position::Top,
        )
        .gap(6);
        list = list.push(row![load, forget].align_y(Alignment::Center));
    }
    list.push(crate::controls::action(
        theme,
        backcord_iced_kit::i18n::tr("Save as preset"),
        crate::controls::Kind::Ghost,
        Some(message(Event::KeepSet)),
    ))
    .into()
}

/// The bio, as it shows or in its field, with what's left of Discord's
/// limit.
pub(super) fn editor_bio<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a Editor,
    core: &'a ProfileEditor,
    inks: &crate::profile::look::Inks,
    ready: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let main = core.main();
    let enabled = core.may_write(ProfileText::Bio);
    let placeholder = if main {
        backcord_iced_kit::i18n::tr("Tell everyone a bit about yourself")
    } else {
        backcord_iced_kit::i18n::tr("Tell this server a bit about yourself")
    };
    let mut head = row![heading(
        main,
        if main {
            backcord_iced_kit::i18n::tr("Bio")
        } else {
            backcord_iced_kit::i18n::tr("ABOUT ME")
        },
        inks
    )]
    .spacing(6)
    .align_y(Alignment::Center);
    if !enabled && !core.loading() {
        head = head.push(ctx.look.glyph(Icon::Lock, 13, inks.ink3));
    }
    let left = BIO_LIMIT as i64 - core.bio.chars().count() as i64;
    let count = if left < 0 {
        text(backcord_iced_kit::i18n::t(format!("Too long by {}", -left)))
            .size(12)
            .color(theme.danger_text)
    } else {
        text(backcord_iced_kit::i18n::t(format!("{left} left")))
            .size(12)
            .color(inks.ink3)
    };
    let writing = editor.editing == Some(Text::Bio);
    let width = if main {
        Length::Fixed(281.0)
    } else {
        Length::Fill
    };
    // 6 px under its heading, the outline's own room counted.
    let mut bio = column![head].spacing(if writing { 6.0 } else { 6.0 - OUTLINE_PAD[0] });
    if writing {
        // As Discord's: a box the card's width, as far from its right as
        // its left, so nothing reaches under the card's edge or frame; the
        // Markdown shown as it's written, and the emoji's and formatting's
        // buttons inside it at its top right.
        let colors = field::Colors {
            ground: iced::Color::TRANSPARENT,
            text: theme.text,
            placeholder: theme.muted,
            selection: theme.selection,
        };
        let field = Field::new(
            &editor.bio,
            Id::new(BIO),
            placeholder.to_owned(),
            |event| message(Event::Bio(event)),
            colors,
        )
        .size(14.0)
        .lines(5.0)
        // A plain text box: Enter breaks the line, and a click elsewhere
        // or Escape ends the editing.
        .breaks()
        .passes(crate::app::focus::passes_tab)
        .markdown()
        .emoji(crate::composer::field_emoji(ctx, &editor.bio))
        .padding(Padding::from([8.0, 10.0]));
        let buttons = column![
            crate::composer::composer_button(
                ctx,
                Icon::Smile,
                backcord_iced_kit::i18n::tr("Add an emoji"),
                20,
                inks.ink2,
                Some(Message::Format(crate::format::Event::BioEmoji)),
            ),
            crate::format::button(ctx, crate::format::Target::Bio),
        ]
        .spacing(2);
        let (ground, edge) = (theme.sunken, theme.outline_field);
        bio = bio.push(
            container(
                row![
                    field,
                    container(buttons).padding(Padding::ZERO.top(4).right(4))
                ]
                .spacing(2),
            )
            .height(110)
            .width(Length::Fill)
            .style(move |_| crate::style::outlined(ground, edge, 8.0)),
        );
        // Discord counts down only near its limit.
        if left <= 20 {
            bio = bio.push(container(count).width(Length::Fill).align_x(Alignment::End));
        }
        if main {
            // The body's right padding is 8 px; the box
            // keeps its left's 32.
            bio = bio.padding(Padding::ZERO.right(24));
        }
    } else {
        let shown: Element<'a, Message> = match &editor.shown.look.bio {
            Some(body) => crate::profile::body::bio_view(ctx, body, inks, Mode::Side, None, ""),
            None => text(placeholder).size(14).color(inks.ink3).into(),
        };
        let shown = hover_edit(
            (backcord_iced_kit::i18n::tr("Bio").to_owned(), theme.text),
            container(shown).width(width),
            ready && enabled,
            message(Event::Edit(Some(Text::Bio))),
            inks.ink,
        );
        // The text starts where its heading does, and the outline reaches
        // out to the left of both.
        bio = bio.push(container(shown).padding(Padding::ZERO.left(-OUTLINE_PAD[1])));
        if left < 0 {
            bio = bio.push(count);
        }
    }
    bio.into()
}

/// Add Connection, which opens Discord's connections, a plus before it.
fn add_connection<'a>(ink: Color, ring: Color) -> Element<'a, Message> {
    crate::widgets::press::key_button(
        backcord_iced_kit::i18n::tr("Add Connection"),
        ring,
        4.0,
        Some(Message::Link(CONNECTIONS.into(), Point::ORIGIN)),
        button(
            row![
                text("+").size(16).color(ink),
                text(backcord_iced_kit::i18n::tr("Add Connection"))
                    .size(14)
                    .font(MEDIUM)
                    .color(ink),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(0)
        .on_press(Message::Link(CONNECTIONS.into(), Point::ORIGIN))
        .style(|_, _| button::Style::default()),
    )
}
