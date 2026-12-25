//! The editor's menus: a picture's (change, remove), the server tag's
//! picker and its list, and the pencil that opens them.

use crate::widgets::scroll_view;
use backcord_core::{
    application::ProfileEditor,
    chat::{ProfilePicture, RecentAvatars},
};
use iced::{
    Alignment, Color, Element, Length, Padding,
    widget::{button, column, container, opaque, row, stack, text},
};

use crate::{
    app::Message,
    controls::{self, Check, Item},
    elide::elide,
    form,
    pictures::Icon,
    popover::{Popover, Side, Width},
    style::{faded, rounded},
    widgets::press::Role,
};

use super::{Editor, Event, Pop, TAG_SEARCH, message, server_id};

/// A menu row.
pub(super) fn item<'a>(
    label: std::borrow::Cow<'a, str>,
    icon: Option<Icon>,
    danger: bool,
) -> Item<'a> {
    Item {
        picture: None,
        label,
        icon,
        danger,
        slot: false,
        disabled: false,
        subtitle: None,
        check: Check::None,
    }
}

/// A picture's menu, Change and Remove (Reset in a server), under it, and
/// under the main profile's avatar the last ones, to wear again.
pub(super) fn picture_menu<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a Editor,
    core: &'a ProfileEditor,
    kind: ProfilePicture,
    base: Element<'a, Message>,
) -> Element<'a, Message> {
    let pop = match kind {
        ProfilePicture::Avatar => Pop::Avatar,
        ProfilePicture::Banner => Pop::Banner,
    };
    let word = if core.main() {
        backcord_iced_kit::i18n::tr("Remove")
    } else {
        backcord_iced_kit::i18n::tr("Reset")
    };
    let (change, reset) = match kind {
        ProfilePicture::Avatar => (
            backcord_iced_kit::i18n::tr("Change Avatar"),
            backcord_iced_kit::i18n::t(format!("{word} Avatar")),
        ),
        ProfilePicture::Banner => (
            backcord_iced_kit::i18n::tr("Change Banner"),
            backcord_iced_kit::i18n::t(format!("{word} Banner")),
        ),
    };
    let recent = kind == ProfilePicture::Avatar && core.main();
    let list = (editor.pop == Some(pop)).then(|| {
        let mut rows = vec![(
            item(change.into(), Some(Icon::Image), false),
            message(Event::Pick(kind)),
        )];
        if core.resettable(kind) {
            rows.push((
                item(reset.into(), Some(Icon::X), true),
                message(Event::Reset(kind)),
            ));
        }
        menu_panel(ctx, rows, recent.then(|| recent_avatars(ctx, core)))
    });
    let popover = Popover::new(base, list, Side::Below)
        .width(Width::Own(if recent { 216.0 } else { 180.0 }))
        .gap(4.0)
        .outside(message(Event::Pop(None)));
    if kind == ProfilePicture::Banner {
        popover.right().into()
    } else {
        popover.into()
    }
}

/// The last avatars, three to a row: a click wears one again, once saved,
/// and its X takes it off the list.
fn recent_avatars<'a>(ctx: crate::ctx::Ctx<'a>, core: &'a ProfileEditor) -> Element<'a, Message> {
    /// An avatar's size, and the room round it its X reaches into.
    const FACE: f32 = 56.0;
    const SLOT: f32 = 64.0;
    let theme = ctx.look.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let note = |words: std::borrow::Cow<'a, str>, ink: Color| text(words).size(12).color(ink);
    let mut part = column![
        text(tr("Recent avatars"))
            .size(12)
            .font(crate::fonts::SEMIBOLD)
            .color(theme.secondary)
    ]
    .spacing(6)
    .padding([6, 4]);
    let avatars = match &core.recent_avatars {
        RecentAvatars::Unasked | RecentAvatars::Loading => {
            return part.push(note(tr("Loading...").into(), theme.muted)).into();
        }
        RecentAvatars::Failed(error) => {
            return part
                .push(note(
                    backcord_iced_kit::i18n::t(error).into(),
                    theme.danger_text,
                ))
                .into();
        }
        RecentAvatars::Loaded(avatars) if avatars.is_empty() => {
            return part
                .push(note(
                    tr("Avatars you upload show here, to wear again.").into(),
                    theme.muted,
                ))
                .into();
        }
        RecentAvatars::Loaded(avatars) => avatars,
    };
    for three in avatars.chunks(3) {
        let mut line = row![];
        for avatar in three {
            let face = crate::widgets::press::key_button(
                if avatar.description.is_empty() {
                    tr("Avatar")
                } else {
                    avatar.description.as_str()
                },
                theme.accent,
                FACE / 2.0,
                Some(message(Event::RecentAvatar(avatar.id.clone()))),
                button(ctx.avatar(Some(&avatar.picture), "", FACE, FACE / 2.0, 1.0))
                    .padding(0)
                    .width(FACE)
                    .height(FACE)
                    .on_press(message(Event::RecentAvatar(avatar.id.clone())))
                    .style(controls::lit_style(None, theme.hover, FACE / 2.0)),
            );
            // Its file and when it was added, where Discord's client said.
            let face: Element<'a, Message> = if avatar.description.is_empty() {
                face
            } else {
                iced::widget::tooltip(
                    face,
                    controls::tip(theme, avatar.description.as_str()),
                    iced::widget::tooltip::Position::Bottom,
                )
                .into()
            };
            let remove = iced::widget::tooltip(
                crate::widgets::press::key_button(
                    tr("Remove from recent avatars"),
                    theme.accent,
                    10.0,
                    core.deleting_avatar
                        .is_none()
                        .then(|| message(Event::ForgetAvatar(avatar.id.clone()))),
                    button(ctx.look.glyph(Icon::X, 12, theme.text).boxed(20))
                        .padding(0)
                        .width(20)
                        .height(20)
                        .on_press_maybe(
                            core.deleting_avatar
                                .is_none()
                                .then(|| message(Event::ForgetAvatar(avatar.id.clone()))),
                        )
                        .style(controls::lit_style(Some(theme.raised), theme.danger, 10.0)),
                ),
                controls::tip(theme, tr("Remove from recent avatars")),
                iced::widget::tooltip::Position::Top,
            );
            line = line.push(
                stack![
                    controls::placed(face, 2.0, 6.0),
                    controls::placed(remove, SLOT - 22.0, 0.0)
                ]
                .width(SLOT)
                .height(SLOT),
            );
        }
        part = part.push(line);
    }
    part.into()
}

/// A menu's rows in its panel.
pub(super) fn menu_list<'a>(
    ctx: crate::ctx::Ctx<'a>,
    rows: Vec<(Item<'a>, Message)>,
) -> Element<'a, Message> {
    menu_panel(ctx, rows, None)
}

/// A menu's rows in its panel, over `foot`.
fn menu_panel<'a>(
    ctx: crate::ctx::Ctx<'a>,
    rows: Vec<(Item<'a>, Message)>,
    foot: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut list = column![].spacing(2);
    for (entry, pressed) in rows {
        list = list.push(
            ctx.look
                .choice_item(entry, Role::Option { chosen: false }, pressed),
        );
    }
    if let Some(foot) = foot {
        list = list.push(foot);
    }
    // The frosted window under its see-through ground, as the menus'.
    opaque(backcord_iced_kit::widgets::frost::Frost::new(
        [8.0; 4],
        container(list)
            .padding(6)
            .width(Length::Fill)
            .style(controls::menu_panel(ctx.look.theme)),
    ))
}

/// The pencil, or the lock where Nitro is wanted, on a dark disc.
pub(super) fn edit_badge<'a>(ctx: crate::ctx::Ctx<'a>, locked: bool) -> Element<'a, Message> {
    let icon = if locked { Icon::Lock } else { Icon::Pencil };
    container(ctx.look.glyph(icon, 16, Color::WHITE))
        .center(32)
        .style(|_| {
            rounded(
                Color {
                    a: 0.7,
                    ..Color::BLACK
                },
                16,
            )
        })
        .into()
}

/// The server tag worn, which opens the servers whose tags can be.
pub(super) fn tag_picker<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a Editor,
    inks: &crate::profile::look::Inks,
) -> Element<'a, Message> {
    let state = ctx.state;
    let profile = editor.shown.look.profile();
    let tag = state.cosmetics.tag(profile.tag.as_ref());
    let ink2 = inks.ink2;
    let mut face = row![].spacing(5).align_y(Alignment::Center);
    face = match tag {
        Some(tag) => face.push(ctx.tag_chip(
            &tag.text,
            tag.badge.as_deref(),
            crate::looks::Chip {
                size: 12.0,
                font: crate::fonts::REGULAR,
                height: 20.0,
                pad: 0.0,
                radius: 0.0,
                fill: Color::TRANSPARENT,
                ink: inks.ink,
            },
            1.0,
        )),
        None => face.push(
            text(backcord_iced_kit::i18n::tr("Server Tag"))
                .size(12)
                .color(ink2)
                .font(iced::Font {
                    style: iced::font::Style::Italic,
                    ..iced::Font::default()
                }),
        ),
    };
    face = face.push(ctx.look.glyph(Icon::ChevronDown, 14, ink2));
    let ink = inks.ink;
    // A button lays its content at its top: the row as tall as the chip
    // centres it.
    let chip = crate::widgets::press::press(
        match tag {
            Some(tag) => format!(
                "{}: {}",
                backcord_iced_kit::i18n::tr("Server Tag"),
                tag.text
            ),
            None => backcord_iced_kit::i18n::tr("Server Tag").to_owned(),
        },
        crate::widgets::press::Role::List {
            open: editor.pop == Some(Pop::Tag),
        },
        ctx.look.theme.accent,
        Some(message(Event::Pop(Some(Pop::Tag)))),
    )
    .round(7.0, -1.0)
    .closes((editor.pop == Some(Pop::Tag)).then(|| message(Event::Pop(None))))
    .wrap(
        button(face.height(Length::Fill))
            .padding(Padding {
                left: 7.0,
                right: 10.0,
                top: 0.0,
                bottom: 0.0,
            })
            .height(24)
            .on_press(message(Event::Pop(Some(Pop::Tag))))
            .style(controls::lit_style(
                Some(faded(ink, 0.07)),
                faded(ink, 0.12),
                7.0,
            )),
    );
    let list = (editor.pop == Some(Pop::Tag)).then(|| tag_list(ctx, editor));
    Popover::new(chip, list, Side::Below)
        .width(Width::Own(270.0))
        .gap(4.0)
        .outside(message(Event::Pop(None)))
        .into()
}

/// The servers whose tags can be worn, found by name or tag, under No
/// Server Tag.
pub(super) fn tag_list<'a>(ctx: crate::ctx::Ctx<'a>, editor: &'a Editor) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let state = ctx.state;
    let chosen = state
        .profile_editor
        .as_ref()
        .and_then(|core| core.chosen_tag.clone())
        .flatten();
    let query = editor.tag_query.trim().to_lowercase();
    let mut rows = column![ctx.look.choice_item(
        item(
            backcord_iced_kit::i18n::tr("No Server Tag").into(),
            None,
            false
        ),
        Role::Option { chosen: false },
        message(Event::Tag(String::new())),
    )]
    .spacing(2);
    for server in &state.servers {
        let Some(tag) = &server.tag else {
            continue;
        };
        if !query.is_empty()
            && !server.name.to_lowercase().contains(&query)
            && !tag.text.to_lowercase().contains(&query)
        {
            continue;
        }
        let id = server_id(&server.id);
        // Its badge, then its tag, then the server's name.
        let mut entry = item(format!("{}  {}", tag.text, server.name).into(), None, false);
        let side = 2 * crate::controls::ITEM_ICON;
        entry.picture = tag
            .badge
            .as_deref()
            .and_then(|badge| ctx.picture(badge, side, side, false));
        // Its room kept while the badge is on its way.
        entry.slot = entry.picture.is_none();
        if chosen.as_deref() == Some(id) {
            entry.check = Check::Current;
        }
        let chosen = entry.check == Check::Current;
        rows = rows.push(ctx.look.choice_item(
            entry,
            Role::Option { chosen },
            message(Event::Tag(id.to_owned())),
        ));
    }
    opaque(backcord_iced_kit::widgets::frost::Frost::new(
        [8.0; 4],
        container(
            column![
                form::field(
                    theme,
                    TAG_SEARCH,
                    backcord_iced_kit::i18n::tr("Search"),
                    &editor.tag_query
                )
                .size(14)
                .padding(7)
                .on_input(|query| message(Event::TagQuery(query))),
                scroll_view(rows).height(Length::Shrink),
            ]
            .spacing(6),
        )
        .padding(8)
        .max_height(290)
        .width(Length::Fill)
        .style(controls::menu_panel(theme)),
    ))
}

/// Above the editor's top left corner, where the styles column isn't: an
/// arrow and the profile edited, which opens the others.
pub(super) fn profile_switch<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a Editor,
    core: &'a ProfileEditor,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let face = row![
        ctx.look.glyph(Icon::ArrowLeft, 16, theme.text),
        container(
            elide(profile_label(core))
                .size(14)
                .font(crate::fonts::SEMIBOLD)
                .color(theme.text)
        )
        .width(Length::Shrink)
        .max_width(240),
        ctx.look.glyph(Icon::ChevronDown, 14, theme.secondary),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let chip = crate::widgets::press::press(
        profile_label(core),
        crate::widgets::press::Role::List {
            open: editor.pop == Some(Pop::Profiles),
        },
        theme.accent,
        Some(message(Event::Pop(Some(Pop::Profiles)))),
    )
    .round(8.0, -1.0)
    .closes((editor.pop == Some(Pop::Profiles)).then(|| message(Event::Pop(None))))
    .wrap(
        button(face.height(Length::Fill))
            .padding([0, 12])
            .height(32)
            .on_press(message(Event::Pop(Some(Pop::Profiles))))
            .style(controls::lit_style(
                Some(theme.raised),
                faded(theme.text, 0.12),
                8.0,
            )),
    );
    container(profiles_popover(ctx, editor, core, chip))
        .width(Length::Fill)
        .align_x(Alignment::Start)
        .into()
}

/// The styles column's head, as Discord's: the profile edited and its
/// chevron, which opens the others; cut short with an ellipsis rather
/// than reaching under the column's collapse.
pub(super) fn side_switch<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a Editor,
    core: &'a ProfileEditor,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let face = row![
        container(
            elide(profile_label(core))
                .size(16)
                .font(crate::fonts::SEMIBOLD)
                .color(theme.text)
        )
        .width(Length::Shrink)
        .max_width(170),
        ctx.look.glyph(Icon::ChevronDown, 16, theme.text),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    let chip = crate::widgets::press::press(
        profile_label(core),
        crate::widgets::press::Role::List {
            open: editor.pop == Some(Pop::Profiles),
        },
        theme.accent,
        Some(message(Event::Pop(Some(Pop::Profiles)))),
    )
    .round(6.0, -1.0)
    .closes((editor.pop == Some(Pop::Profiles)).then(|| message(Event::Pop(None))))
    .wrap(
        button(face)
            .padding([4, 6])
            .on_press(message(Event::Pop(Some(Pop::Profiles))))
            .style(controls::lit_style(None, faded(theme.text, 0.08), 6.0)),
    );
    profiles_popover(ctx, editor, core, chip)
}

/// The profile edited, by name.
fn profile_label(core: &ProfileEditor) -> String {
    match &core.server {
        Some(_) => core.server_name.clone(),
        None => backcord_iced_kit::i18n::tr("Main Profile").to_owned(),
    }
}

/// `face` opening the profiles to edit under it: the main one and each
/// server's, the one edited checked.
fn profiles_popover<'a>(
    ctx: crate::ctx::Ctx<'a>,
    editor: &'a Editor,
    core: &'a ProfileEditor,
    face: Element<'a, Message>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let list = (editor.pop == Some(Pop::Profiles)).then(|| {
        let shown = core.server.as_deref();
        let mut entry = item(
            backcord_iced_kit::i18n::tr("Main Profile").into(),
            Some(Icon::User),
            false,
        );
        if shown.is_none() {
            entry.check = Check::Current;
        }
        let mut rows = column![ctx.look.choice_item(
            entry,
            Role::Option {
                chosen: shown.is_none()
            },
            message(Event::Profile(None))
        )]
        .spacing(2);
        for server in &ctx.state.servers {
            let mut entry = item(server.name.as_str().into(), None, false);
            let side = 2 * crate::controls::ITEM_ICON;
            entry.picture = server
                .icon
                .as_deref()
                .and_then(|icon| ctx.picture(icon, side, side, false));
            entry.slot = entry.picture.is_none();
            // Both by the window's id, `discord:` and all.
            let chosen = shown == Some(server.id.as_str());
            if chosen {
                entry.check = Check::Current;
            }
            rows = rows.push(ctx.look.choice_item(
                entry,
                Role::Option { chosen },
                message(Event::Profile(Some(server.id.clone()))),
            ));
        }
        opaque(backcord_iced_kit::widgets::frost::Frost::new(
            [8.0; 4],
            container(scroll_view(rows).height(Length::Shrink))
                .padding(6)
                .max_height(360)
                .width(Length::Fill)
                .style(controls::menu_panel(theme)),
        ))
    });
    Popover::new(face, list, Side::Below)
        .width(Width::Own(280.0))
        .gap(4.0)
        .outside(message(Event::Pop(None)))
        .into()
}
