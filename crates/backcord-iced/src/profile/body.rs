//! A profile's card, drawn in each of its places: the banner with the
//! avatar over its edge and the status in a bubble beside it, the name in
//! its style, the username, pronouns and server tag; the full profile's
//! actions; the badges, activities, the mutual line, the bio, the dates,
//! the roles, connections and note; and the card's own message box and
//! buttons over the banner.

use std::sync::Arc;

use backcord_core::{application::NoteLoad, chat};
use iced::{
    Alignment, Border, Color, Element, Length, Padding, Point, Rectangle, Size,
    advanced::graphics::text::font_system,
    widget::{Space, button, column, container, mouse_area, row, stack, text, text_input, tooltip},
};

use super::{
    Event, MESSAGE_FIELD, Mode, NOTE_FIELD, Shown, StyledName, WIDTH,
    look::{Inks, Offer, Tab},
};
use crate::settings::profile_plugins::{self, Plugin};
use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls::{self, Kind, action, lit_style, placed},
    fonts::{BOLD, MEDIUM, REGULAR, SEMIBOLD},
    looks::{self, Chip},
    markdown, paint,
    pictures::Icon,
    style::{corners, faded, hex, rounded},
    theme::rgb,
    widgets::{
        Above, Fold, Pic,
        come::{self, How},
        press::key_button,
    },
};

/// The selection row the bio's pieces say they're in: none of the
/// timeline's. Its animated emoji play, as in a message.
pub(crate) const BIO_ROW: usize = usize::MAX - 2;

/// The rows a bio selects in ([`bio_row`]), one for each profile that
/// may show at once: the card or full profile, the panel beside a DM, and
/// one's own card from the account panel. A preview's bio (`BIO_ROW`)
/// selects nothing.
const SHOWN_BIO_ROW: usize = usize::MAX - 3;
const PANEL_BIO_ROW: usize = usize::MAX - 4;
const ACCOUNT_BIO_ROW: usize = usize::MAX - 5;

/// Whether the timeline's selection row `row` is a profile's bio.
pub(crate) fn is_bio_row(row: usize) -> bool {
    (ACCOUNT_BIO_ROW..=SHOWN_BIO_ROW).contains(&row)
}

/// The row `shown`'s bio selects in, by which of the profiles it is.
pub(crate) fn bio_row(profiles: &super::Profiles, shown: &Shown) -> Option<usize> {
    let is = |other: Option<&Shown>| other.is_some_and(|other| std::ptr::eq(other, shown));
    if is(profiles.shown.as_ref()) {
        Some(SHOWN_BIO_ROW)
    } else if is(profiles.panel.as_ref()) {
        Some(PANEL_BIO_ROW)
    } else if is(profiles.account.as_ref().map(|(_, shown)| shown)) {
        Some(ACCOUNT_BIO_ROW)
    } else {
        None
    }
}

/// The profile whose bio selects in row `row`.
pub(crate) fn shown_at(profiles: &super::Profiles, row: usize) -> Option<&Shown> {
    match row {
        SHOWN_BIO_ROW => profiles.shown.as_ref(),
        PANEL_BIO_ROW => profiles.panel.as_ref(),
        ACCOUNT_BIO_ROW => profiles.account.as_ref().map(|(_, shown)| shown),
        _ => None,
    }
}

/// The bio in selection row `row`, while it's `user`'s.
pub(crate) fn bio_at<'a>(
    profiles: &'a super::Profiles,
    row: usize,
    user: &str,
) -> Option<&'a markdown::Body> {
    let shown = shown_at(profiles, row)?;
    (shown.look.profile().id == user)
        .then_some(shown.look.bio.as_deref())
        .flatten()
}

/// A badge's tooltip waits for the pointer to rest on it, as Discord's;
/// a levelled one's card is this wide, its picture this high, its edge
/// Discord's.
const BADGE_TIP_DELAY: std::time::Duration = std::time::Duration::from_millis(500);
const BADGE_TIP_WIDTH: f32 = 200.0;
const BADGE_TIP_PICTURE: f32 = 64.0;
const BADGE_TIP_EDGE: Color = Color {
    r: 0x97 as f32 / 255.0,
    g: 0x97 as f32 / 255.0,
    b: 0x9f as f32 / 255.0,
    a: 0x1f as f32 / 255.0,
};

/// A mode's banner, avatar and padding.
struct Metrics {
    banner: f32,
    avatar: f32,
    pad: f32,
    name: f32,
}

impl Mode {
    fn metrics(self) -> Metrics {
        match self {
            Mode::Card | Mode::Docked => Metrics {
                banner: 105.0,
                avatar: 80.0,
                pad: 16.0,
                name: 20.0,
            },
            Mode::Side => Metrics {
                banner: 140.0,
                avatar: 96.0,
                pad: 20.0,
                name: 26.0,
            },
        }
    }
}

/// A section's title on a card, as Discord writes it: 12 px, semibold, in
/// the card's ink.
pub(super) fn title<'a>(words: &'a str, ink: Color) -> Element<'a, Message> {
    text(words).size(12).font(SEMIBOLD).color(ink).into()
}

/// A thought's bubble over a profile's top: two dots, each `(x, y,
/// side)`, rising from the avatar to `content` at `at`, in the bubble's
/// inks. A stack is the size of its first child, which lays out the rest:
/// the whole top, so the second dot and the bubble have room.
pub(crate) fn thought<'a>(
    inks: &Inks,
    dots: [(f32, f32, f32); 2],
    at: Point,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    let (bubble, edge) = (inks.bubble, inks.bubble_edge);
    let dot = move |(x, y, side): (f32, f32, f32)| {
        placed(
            container(Space::new())
                .width(side)
                .height(side)
                .style(move |_| crate::style::outlined(bubble, edge, side / 2.0)),
            x,
            y,
        )
    };
    stack![
        Space::new().width(Length::Fill).height(Length::Fill),
        dot(dots[0]),
        dot(dots[1]),
        placed(content, at.x, at.y),
    ]
    .into()
}

/// What's under a card's top, each part coming in after the one before.
///
/// Each is kept by its id: a game started, a call joined or Discord's answer
/// puts parts in between, and by its place alone the message box or the note
/// under them would lose what's selected in it and stop taking the keys.
struct Parts<'a> {
    column: iced::widget::keyed::Column<'a, u32, Message>,
    shown: &'a Shown,
    order: u32,
}

impl<'a> Parts<'a> {
    /// Adds `what`, the part `id`: the same one whatever else shows. The
    /// top's have those under 4.
    fn push(mut self, id: u32, what: impl Into<Element<'a, Message>>) -> Self {
        let part = self.apart(id, what);
        self.column = self.column.push(id, part);
        self.order += 1;
        self
    }

    /// `what`, the part `id`, coming in after the others but not in their
    /// column.
    fn apart(&self, id: u32, what: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        match self.shown.came {
            Some(_) => self.shown.part(what, id, self.order, How::Rise(8.0)),
            // As it is, in a wrapper like the other parts': the column takes
            // its parts to be of one kind.
            None => come::enters(what, None, How::Rise(0.0)),
        }
    }
}

/// A profile's card in `mode`, its decoration playing.
/// `width` is the profile's across: the card's, the docked panel's
/// inside its inset, or the full profile's side column's, which grows
/// with the window.
pub(super) fn profile_body<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    mode: Mode,
    width: f32,
) -> Element<'a, Message> {
    let look = &shown.look;
    let profile = look.profile();
    let inks = crate::profile::inks(ctx, look, mode);
    let metrics = mode.metrics();
    let theme = ctx.look.theme;
    // Its parts come in one after the other, the top's first.
    let mut body = Parts {
        column: iced::widget::keyed::Column::new()
            .spacing(12)
            .padding([0.0, metrics.pad]),
        shown,
        order: 2,
    };
    // Discord's panel beside a DM names a private profile in a bar above
    // the banner, and says why the rest is bare.
    let private = mode == Mode::Docked && profile.private && !look.own;
    // A plain name selects, to copy, as in Discord; a styled one is a
    // picture, which opens the full profile as the avatar does.
    let room = width - 2.0 * metrics.pad;
    let name = match styled_name(ctx, shown, &profile.name, metrics.name, room) {
        Some(name) if !mode.large() => mouse_area(name)
            .on_press(Message::Profile(Event::Enlarge(None, mode == Mode::Docked)))
            .interaction(iced::mouse::Interaction::Pointer)
            .into(),
        Some(name) => name,
        None => selectable(ctx, profile.name.as_str(), metrics.name, BOLD, inks.ink),
    };
    // Discord's card has the badges beside the username, up to six of
    // them (any number in the DM's panel); more go under the name, 2 px
    // below it, and the panel's own keep to their row below.
    let beside = !mode.large()
        && !profile.handle.is_empty()
        && !look.badges.is_empty()
        && look.badges.len() <= 6
        // A longer line (pronouns, a tag) leaves the badges a row of their own.
        && profile.pronouns.is_empty()
        && profile.tag.is_none();
    let under = mode == Mode::Card && !ctx.state.preview && !beside && !look.badges.is_empty();
    // What Discord's profile will say holds its place until it comes.
    let waiting = look.view.loading && !look.view.kept;
    // A link names someone only by their id.
    let name = if waiting && profile.name == profile.id {
        let bone = crate::widgets::skeleton::bone(theme, 140.0, 16.0, 8.0);
        shown.bone(container(bone).padding([4, 0]), 4)
    } else {
        name
    };
    let mut names = column![name].spacing(2);
    if let Some(line) = handle_line(ctx, shown, &inks, mode, beside) {
        names = names.push(line);
    } else if waiting {
        let bone = crate::widgets::skeleton::bone(theme, 100.0, 10.0, 5.0);
        names = names.push(shown.bone(container(bone).padding([4, 0]), 5));
    }
    if under {
        names = names.push(badge_rows(ctx, shown));
    }
    body = body.push(4, names);
    // The badges, then what to do: the friend button, Message and More, or
    // one's own Edit Profile.
    if !look.badges.is_empty() && !beside && !under {
        body = body.push(5, badge_rows(ctx, shown));
    }
    if mode.large()
        && let Some(actions) = profile_actions(ctx, shown, &inks)
    {
        body = body.push(6, actions);
    }
    let live = (!mode.large())
        .then(|| stream_card(ctx, shown, &inks, room))
        .flatten();
    let live_game = live.as_ref().and_then(|(_, game)| game.clone());
    if let Some((card, _)) = live {
        body = body.push(7, card);
    } else if let Some(card) = voice_card(ctx, shown, &inks, room) {
        body = body.push(8, card);
    }
    if !mode.large() && !look.activities.is_empty() {
        let mut activities = column![].spacing(12);
        // The game streamed is the stream's title, not a card of its own.
        let shown_activities = look.activities.iter().filter(|activity| {
            !(activity.game && live_game.as_deref() == Some(activity.name.as_str()))
        });
        for activity in shown_activities {
            let menu = (mode == Mode::Card && !look.bot && !ctx.state.preview).then_some(look.own);
            activities = activities.push(crate::profile::activity::activity_card_view(
                ctx, activity, &inks, menu,
            ));
        }
        body = body.push(9, activities);
    }
    if !mode.large() && !look.own && (!profile.friends.is_empty() || !profile.servers.is_empty()) {
        body = body.push(10, mutual_line(ctx, shown, &inks, mode));
    }
    if private {
        body = body.push(11, private_note(profile, &inks));
    }
    if let Some(bio) = &look.bio {
        let row = bio_row(ctx.profiles, shown);
        let mut bio = bio_view(ctx, bio, &inks, mode, row, &profile.id);
        // Headed on the full profile alone, as Discord's.
        if mode.large() {
            let heading = title(backcord_iced_kit::i18n::tr("Bio"), inks.ink);
            bio = column![heading, bio].spacing(6).into();
        }
        body = body.push(12, bio);
    } else if waiting {
        body = body.push(
            13,
            shown.bone(
                column![
                    crate::widgets::skeleton::bone(theme, room * 0.8, 10.0, 5.0),
                    crate::widgets::skeleton::bone(theme, room * 0.55, 10.0, 5.0),
                ]
                .spacing(8),
                13,
            ),
        );
    }
    if mode.full() && (profile.created.is_some() || profile.joined.is_some()) {
        // The DM's panel writes the account's date as plain text in the
        // card's ink, 7 px under its title.
        let panel = mode == Mode::Docked;
        body = body.push(
            14,
            column![
                title(backcord_iced_kit::i18n::tr("Member Since"), inks.ink),
                member_since(ctx, shown, &inks, panel)
            ]
            .spacing(if panel { 7 } else { 6 }),
        );
    }
    if mode.full() && backcord_core::extras::hidden_flags() {
        let names = backcord_core::extras::account_flags(profile.flags);
        let shown_flags = if names.is_empty() {
            backcord_iced_kit::i18n::tr("None").to_owned()
        } else {
            names
                .iter()
                .map(|name| backcord_iced_kit::i18n::tr(name))
                .collect::<Vec<_>>()
                .join(", ")
        };
        body = body.push(
            15,
            column![
                title(backcord_iced_kit::i18n::tr("Account Flags"), inks.ink),
                text(format!("{shown_flags} ({})", profile.flags))
                    .size(14)
                    .color(inks.ink2),
            ]
            .spacing(6),
        );
    }
    if mode.large() && !look.friends_since.is_empty() {
        let mut since = row![
            text(backcord_iced_kit::i18n::t(&look.friends_since))
                .size(14)
                .color(inks.ink2)
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        // Friendship Ranks: how long the friendship is, as a badge.
        if plugin_on(ctx, Plugin::FriendshipRanks)
            && let Some(days) = friend_days(ctx, &profile.id)
        {
            since = since.push(friendship_badge(ctx, days, &inks));
        }
        body = body.push(
            16,
            column![
                title(backcord_iced_kit::i18n::tr("Friends Since"), inks.ink),
                since
            ]
            .spacing(6),
        );
    }
    let managing = role_place(ctx, shown);
    let local_roles = !crate::channel_extras::profile_roles(ctx, look.own).is_empty();
    if !profile.roles.is_empty() || managing.is_some() || local_roles {
        let mut roles = column![].spacing(6);
        if mode.full() {
            roles = roles.push(title(backcord_iced_kit::i18n::tr("Roles"), inks.ink));
        }
        body = body.push(17, roles.push(role_chips(ctx, shown, &inks, managing)));
    }
    // Show Connections: on the small card too.
    // Fake Connections: one's own profile always has those made up.
    let fakes = look.own
        && !crate::settings::call_rules_page::fake_connections(&ctx.layout.prefs).is_empty();
    if (mode.large() || plugin_on(ctx, Plugin::ShowConnections))
        && (!profile.connections.is_empty() || fakes)
    {
        body = body.push(18, connections(ctx, shown, &inks));
    }
    // Mutual Group DMs: the group DMs shared with them, a click opening one.
    if mode.full() && !look.own && plugin_on(ctx, Plugin::MutualGroupDms) {
        let groups = ctx.app.mutual_groups(&profile.id);
        if !groups.is_empty() {
            body = body.push(19, mutual_groups(groups, &inks));
        }
    }
    // User Notes: the note kept on this PC.
    if !look.own
        && plugin_on(ctx, Plugin::UserNotes)
        && let Some(note) = backcord_core::backcord_discord::local_notes::NOTES.of(&profile.id)
    {
        body = body.push(
            20,
            column![
                title(backcord_iced_kit::i18n::tr("Local Note"), inks.ink),
                text(note).size(14).color(inks.ink2),
            ]
            .spacing(6),
        );
    }
    // Birthdays: the one written here.
    if !look.own
        && let Some(birthday) = crate::birthdays::on_profile(ctx, &profile.id)
    {
        body = body.push(
            21,
            column![
                title(backcord_iced_kit::i18n::tr("Birthday"), inks.ink),
                text(birthday).size(14).color(inks.ink2),
            ]
            .spacing(6),
        );
    }
    if !waiting && !look.note.is_empty() {
        body = body.push(
            22,
            column![
                text(backcord_iced_kit::i18n::t(&look.note))
                    .size(14)
                    .color(inks.ink3),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Try Again"),
                    Kind::Plain,
                    Some(Message::Profile(Event::Retry(mode == Mode::Docked))),
                )
                .small(),
            ]
            .spacing(8),
        );
    }
    if mode == Mode::Card && look.own && !shown.popover {
        let pencil = ctx.look.icon(Icon::Pencil, 18, rgb(theme.on_accent));
        body = body.push(
            23,
            action(
                theme,
                backcord_iced_kit::i18n::tr("Edit Profile"),
                Kind::Primary,
                Some(Message::Profile(Event::EditProfile)),
            )
            .icon(pencil)
            .wide(36.0),
        );
    }
    // Under the column, not in it: iced's keyed column starts the parts after
    // one that comes late over, and a note or a message being written lost the
    // keys.
    let note = (mode.large() && look.note_editable).then(|| {
        let editor = note_editor(ctx, &inks, look.view.note_load);
        body.apart(21, editor)
    });
    let message = (mode != Mode::Side && !look.message_hint.is_empty())
        .then(|| body.apart(24, message_box(ctx, shown, &inks)));
    let mut content = column![].padding(Padding {
        bottom: match mode {
            // [`super::FOOT`] is under what scrolls already.
            Mode::Card | Mode::Side => metrics.pad - super::FOOT,
            Mode::Docked => metrics.pad,
        },
        ..Padding::ZERO
    });
    if private {
        content = content.push(private_bar(ctx, &inks));
    }
    let mut content = content
        .push(profile_top(ctx, shown, mode, width, &inks))
        .push(body.column);
    for part in [note, message].into_iter().flatten() {
        content = content.push(container(part).padding(Padding {
            top: 12.0,
            right: metrics.pad,
            bottom: 0.0,
            left: metrics.pad,
        }));
    }
    let content = shown.melts(content);
    // A press on its blank space clears a selection, as the timeline's
    // does, and letting go ends a drag through its bio.
    let timeline = ctx.lanes.timeline;
    let content = crate::widgets::Watch::new(
        content,
        timeline.selection.is_some().then_some(Message::SelectClear),
        timeline.selecting.then_some(Message::SelectEnd),
    );
    match mode {
        // Its frame is its caller's, round what scrolls: a card taller than
        // the window keeps its round foot at every place it's scrolled to.
        Mode::Card => container(content).width(WIDTH).into(),
        Mode::Side | Mode::Docked => content.into(),
    }
}

/// Discord's card of someone live in a call: "Streaming" and the game,
/// the LIVE mark, the stream's preview, the server and channel with who's
/// there, and a button to join the call, or to watch from inside it. With
/// the game it names, which then shows no card of its own.
fn stream_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    inks: &Inks,
    room_width: f32,
) -> Option<(Element<'a, Message>, Option<String>)> {
    let profile = shown.look.profile();
    let state = ctx.state;
    let room = super::look::streaming(state, &profile.id)?;
    let theme = ctx.look.theme;
    const PAD: f32 = 12.0;
    let inner = (room_width - 2.0 * PAD).max(80.0);
    let game = shown
        .look
        .activities
        .iter()
        .find(|activity| activity.game)
        .map(|activity| activity.name.clone());
    let streaming = backcord_iced_kit::i18n::tr("Streaming");
    let heading = match &game {
        Some(name) => format!("{streaming} {name}"),
        None => streaming.to_owned(),
    };
    let red = Color::from_rgb8(0xda, 0x37, 0x3c);
    let live = container(
        text(backcord_iced_kit::i18n::tr("LIVE"))
            .size(11)
            .font(BOLD)
            .color(Color::WHITE)
            .wrapping(text::Wrapping::None),
    )
    .padding([1, 6])
    .style(move |_| rounded(red, 4));
    let head = row![
        container(
            crate::elide::elide(heading)
                .size(14)
                .font(BOLD)
                .color(inks.ink),
        )
        .width(Length::Shrink)
        .max_width(inner - 48.0),
        live,
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    // The preview, 16:9 across the card, or a dark tile until it comes.
    let (width, height) = (inner, (inner * 9.0 / 16.0).round());
    let picture = state
        .stream_previews
        .get(&profile.id)
        .and_then(|url| ctx.picture(url, width as u32, height as u32, true));
    let preview: Element<'a, Message> = match picture {
        Some(picture) => Pic::new(picture, Size::new(width, height))
            .radius(8.0)
            .into(),
        None => container(
            text(backcord_iced_kit::i18n::tr("LIVE"))
                .size(12)
                .font(BOLD)
                .color(Color {
                    a: 0.6,
                    ..Color::WHITE
                }),
        )
        .width(width)
        .height(height)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(|_| rounded(Color::from_rgb8(0x11, 0x12, 0x14), 8))
        .into(),
    };

    let place = call_place(ctx, room, inks, inner, Icon::Speaker);

    // Join the call; inside it, watch the stream.
    let inside = state.voice.room.as_deref() == Some(room.id.as_str());
    let (label, press) = if inside {
        (
            backcord_iced_kit::i18n::tr("Watch Stream"),
            Message::Call(crate::call::Event::Watch(profile.id.clone())),
        )
    } else {
        (
            backcord_iced_kit::i18n::tr("Join Voice"),
            Message::Call(crate::call::Event::Join(room.id.clone())),
        )
    };
    let join = action(theme, label, Kind::Plain, Some(press)).wide(32.0);

    let card = call_box(
        column![head, preview, place, join].spacing(8),
        inks,
        theme.raised,
    );
    Some((card, game))
}

/// A call's card's box: 12 px in, a faint ground and edge in the
/// profile's ink.
fn call_box<'a>(
    content: iced::widget::Column<'a, Message>,
    inks: &Inks,
    raised: Color,
) -> Element<'a, Message> {
    let edge = Color {
        a: 0.12,
        ..inks.ink
    };
    let ground = if inks.themed {
        Color {
            a: 0.06,
            ..inks.ink
        }
    } else {
        raised
    };
    container(content)
        .padding(12)
        .width(Length::Fill)
        .style(move |_| iced::widget::container::Style {
            background: Some(ground.into()),
            border: Border {
                color: edge,
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        })
        .into()
}

/// Where a call is: the server's icon and an arrow, `icon` and the
/// channel's name, and the faces of the first three there.
fn call_place<'a>(
    ctx: crate::ctx::Ctx<'a>,
    room: &'a chat::ChatRoom,
    inks: &Inks,
    inner: f32,
    icon: Icon,
) -> Element<'a, Message> {
    let ink2 = inks.ink2;
    let mut place = row![].spacing(4).align_y(Alignment::Center);
    if let Some(server) = super::look::room_server(ctx.state, &room.id) {
        place = place.push(ctx.avatar(server.icon.as_deref(), &server.name, 18.0, 5.0, 1.0));
        place = place.push(ctx.look.glyph(Icon::ChevronRight, 12, ink2));
    }
    place = place.push(ctx.look.glyph(icon, 14, ink2));
    let faces_shown = room.people.len().min(3);
    let faces_width = if faces_shown == 0 {
        0.0
    } else {
        faces_shown as f32 * 14.0 + 6.0
    };
    place = place.push(
        container(
            crate::elide::elide(room.name.as_str())
                .size(14)
                .font(MEDIUM)
                .color(ink2),
        )
        .width(Length::Fill)
        .clip(true),
    );
    if faces_shown > 0 {
        let ground = inks.ground;
        let mut faces = stack![Space::new().width(faces_width).height(22)];
        for (index, person) in room.people.iter().take(3).enumerate() {
            faces = faces.push(placed(
                container(ctx.avatar(person.avatar.as_deref(), &person.name, 18.0, 9.0, 1.0))
                    .padding(2)
                    .style(move |_| rounded(ground, 11)),
                index as f32 * 14.0,
                0.0,
            ));
        }
        place = place.push(faces);
    }
    container(place).width(inner).clip(true).into()
}

/// Phoenix's card of someone in voice who isn't live: "In voice", "In a
/// call" (a DM's) or "In a stage", where it is, and Join Voice, Join Call
/// or Join Stage; inside it already, Open Voice, Open Call or Open Stage,
/// which shows it. Only calls this account can see are known.
fn voice_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    inks: &Inks,
    room_width: f32,
) -> Option<Element<'a, Message>> {
    use backcord_iced_kit::i18n::tr;
    let user = shown.look.profile().id.as_str();
    if user.is_empty() {
        return None;
    }
    let state = ctx.state;
    let room = state
        .rooms
        .iter()
        .find(|room| room.people.iter().any(|person| person.id == user))?;
    let (heading, join, open, icon) = if room.direct {
        (
            tr("In a call"),
            tr("Join Call"),
            tr("Open Call"),
            Icon::Phone,
        )
    } else if room.mark.kind == chat::MarkKind::Stage {
        (
            tr("In a stage"),
            tr("Join Stage"),
            tr("Open Stage"),
            Icon::Stage,
        )
    } else {
        (
            tr("In voice"),
            tr("Join Voice"),
            tr("Open Voice"),
            Icon::Speaker,
        )
    };
    let inner = (room_width - 24.0).max(80.0);
    let head = text(heading)
        .size(14)
        .font(BOLD)
        .color(inks.ink)
        .wrapping(text::Wrapping::None);
    let place = call_place(ctx, room, inks, inner, icon);
    let inside = state.voice.room.as_deref() == Some(room.id.as_str());
    let (label, press) = if inside {
        (
            open,
            Some(Message::Side(crate::sidebar::Event::Open(room.id.clone()))),
        )
    } else {
        (
            join,
            (!room.join_locked).then(|| Message::Call(crate::call::Event::Join(room.id.clone()))),
        )
    };
    let theme = ctx.look.theme;
    let button = action(theme, label, Kind::Plain, press).wide(32.0);
    let mut card = column![head, place, button].spacing(8);
    // Discord's link under Join: the channel and its chat shown without
    // joining, for a channel whose chat this account may read.
    if !inside && !room.direct && room.voice_chat() {
        card = card.push(
            action(
                theme,
                tr("Preview voice channel without joining"),
                Kind::Ghost,
                Some(Message::Side(crate::sidebar::Event::OpenChat(
                    room.id.clone(),
                ))),
            )
            // Tall enough for its words' two lines.
            .wide(48.0),
        );
    }
    Some(call_box(card, inks, theme.raised))
}

/// The bar above a private profile's banner, in the profile's colour
/// mostly dark: a lock and "Private Profile", in white.
fn private_bar<'a>(ctx: crate::ctx::Ctx<'a>, inks: &Inks) -> Element<'a, Message> {
    let ground = crate::theme::mix(inks.primary, Color::from_rgb8(0x1a, 0x1a, 0x1e), 0.15);
    container(
        row![
            ctx.look.glyph(Icon::Lock, 14, Color::WHITE),
            text(backcord_iced_kit::i18n::tr("Private Profile"))
                .size(14)
                .font(BOLD)
                .color(Color::WHITE)
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .center_x(Length::Fill)
    .center_y(32)
    .style(move |_| container::Style {
        background: Some(ground.into()),
        ..Default::default()
    })
    .into()
}

/// A private profile's note, in a tile: why it shows so little.
fn private_note<'a>(profile: &chat::Profile, inks: &Inks) -> Element<'a, Message> {
    let who = if profile.handle.is_empty() {
        profile.name.as_str()
    } else {
        profile.handle.as_str()
    };
    let words = format!(
        "{who}'s profile is private, so some information is hidden. Add them as a friend to see more."
    );
    let ground = faded(inks.ink, 0.08);
    container(
        text(backcord_iced_kit::i18n::t(words))
            .size(14)
            .color(inks.ink),
    )
    .padding(12)
    .width(Length::Fill)
    .style(move |_| rounded(ground, 8))
    .into()
}

/// The banner, with the avatar over its lower edge on a ring of the
/// card's ground, the status's bubble beside it, and on the card the
/// friend and More buttons over its top right corner.
fn profile_top<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    mode: Mode,
    width: f32,
    inks: &Inks,
) -> Element<'a, Message> {
    let look = &shown.look;
    let profile = look.profile();
    let metrics = mode.metrics();
    let (banner_height, avatar, pad) = (metrics.banner, metrics.avatar, metrics.pad);
    // The banner: its picture, playing while shown, over the card's theme
    // where it's see-through; else the accent colour (the theme's first
    // colour on a themed card), else the raised grey.
    let banner_size = Size::new(width, banner_height);
    let top_corners = [12.0, 12.0, 0.0, 0.0];
    let moving = crate::profile::profile_moving(
        ctx,
        shown,
        profile.banner.as_deref(),
        banner_size,
        Rectangle::with_size(banner_size),
    );
    let still = profile.banner.as_deref().and_then(|url| {
        crate::profile::profile_picture(ctx, shown, url, width as u32, banner_height as u32, true)
    });
    let banner_ground = crate::profile::banner_backing(
        ctx,
        shown,
        inks.themed,
        if inks.themed {
            inks.primary
        } else {
            ctx.look.theme.raised
        },
    );
    let mut banner = stack![
        container(Space::new())
            .width(Length::Fill)
            .height(banner_height)
            .style(move |_| rounded(banner_ground, corners(top_corners)))
    ];
    if let Some(moving) = moving {
        banner = banner.push(moving.forever().radius_each(top_corners).still(still));
    } else if let Some(still) = still {
        let still = Pic::new(still, banner_size).radius_each(top_corners);
        // One picked in the editor takes the last one's place at once.
        let still: Element<'a, Message> = if shown.picks(profile.banner.as_deref()) {
            still.into()
        } else {
            come::reveal(
                still,
                crate::widgets::motion::key(&("profile-banner", &profile.banner)),
                std::time::Duration::ZERO,
                come::Under::default(),
            )
        };
        banner = banner.push(still);
    }
    // View Icons: the banner opens large.
    let view_icons = ctx.layout.prefs.view_icons.unwrap_or(true);
    let banner: Element<'a, Message> = match profile.banner.clone().filter(|_| view_icons) {
        Some(url) => mouse_area(banner)
            .interaction(iced::mouse::Interaction::Pointer)
            .on_press(Message::Icon(crate::icon_viewer::Event::Open {
                url,
                title: backcord_iced_kit::i18n::tr("Banner").to_owned(),
            }))
            .by_keys(backcord_iced_kit::i18n::tr("Banner"), ctx.look.theme.text),
        None => banner.into(),
    };
    let banner = shown.part(banner, 0, 0, How::Rise(0.0));
    let face = mouse_area(profile_avatar(ctx, shown, avatar, true, inks.ground, mode)).interaction(
        if mode.large() && !view_icons {
            iced::mouse::Interaction::default()
        } else {
            iced::mouse::Interaction::Pointer
        },
    );
    // The picture opens the full profile; there, with View Icons, the
    // picture itself large.
    let (label, opens) = if !mode.large() {
        (
            backcord_iced_kit::i18n::tr("View Full Profile"),
            Some(Message::Profile(Event::Enlarge(None, mode == Mode::Docked))),
        )
    } else {
        let label = backcord_iced_kit::i18n::tr("Avatar");
        let url = profile.avatar.clone().filter(|_| view_icons);
        let opens = url.map(|url| {
            Message::Icon(crate::icon_viewer::Event::Open {
                url,
                title: label.to_owned(),
            })
        });
        (label, opens)
    };
    let face = match &opens {
        Some(opens) => face.on_press(opens.clone()),
        None => face,
    };
    let face = key_button(label, ctx.look.theme.text, avatar / 2.0 + 6.0, opens, face);
    // It pops in, its decoration with it.
    let face = shown.part(face, 1, 1, How::Pop(0.8));
    let mut top = stack![
        Space::new()
            .width(Length::Fill)
            .height(banner_height + avatar / 2.0 + 8.0),
        banner,
        container(Above::new(face, 10.0)).padding(Padding {
            top: banner_height - avatar / 2.0 - 6.0,
            left: pad - 6.0,
            ..Padding::ZERO
        }),
    ];
    if !look.thought.is_empty() {
        let thought = thought_bubble(ctx, shown, mode, width, inks);
        top = top.push(shown.part(thought, 2, 4, How::Rise(6.0)));
    }
    if mode != Mode::Side && (look.offer != Offer::None || !profile.id.is_empty()) {
        let buttons = container(banner_buttons(ctx, shown))
            .width(Length::Fill)
            .align_x(Alignment::End)
            .padding(10);
        top = top.push(shown.part(buttons, 3, 3, How::Rise(0.0)));
    }
    top.into()
}

/// The avatar on its ring, with its decoration and presence.
pub(super) fn profile_avatar<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    size: f32,
    pointed: bool,
    ground: Color,
    mode: Mode,
) -> Element<'a, Message> {
    let profile = shown.look.profile();
    let ring = size + 12.0;
    let ring_size = Size::new(ring, ring);
    let decoration = ctx
        .state
        .cosmetics
        .decoration(profile.decoration.as_deref());
    // Under a decoration, drawn for a round avatar, it stays round whatever
    // the roundness of avatars says.
    let (ring_radius, face_radius) = if decoration.is_some() {
        (
            backcord_iced_kit::renderer::ALWAYS_ROUND,
            backcord_iced_kit::renderer::ALWAYS_ROUND,
        )
    } else {
        (ring / 2.0, size / 2.0)
    };
    let mut avatar = stack![
        container(Space::new())
            .width(ring)
            .height(ring)
            .style(move |_| rounded(ground, ring_radius))
    ];
    let still = profile.avatar.as_deref().and_then(|url| {
        crate::profile::profile_picture(ctx, shown, url, size as u32, size as u32, true)
    });
    // A moving avatar plays, as Discord's profiles play it.
    let face_at = Rectangle::new(Point::new(6.0, 6.0), Size::new(size, size));
    let moving =
        crate::profile::profile_moving(ctx, shown, profile.avatar.as_deref(), ring_size, face_at);
    let face: Element<'a, Message> = match (moving, still) {
        (Some(moving), still) => moving.forever().radius(face_radius).still(still).into(),
        // One picked in the editor takes the last one's place at once.
        (None, Some(picture)) if shown.picks(profile.avatar.as_deref()) => {
            Pic::new(picture, ring_size)
                .at(face_at)
                .radius(face_radius)
                .into()
        }
        (None, Some(picture)) => come::reveal(
            Pic::new(picture, ring_size).at(face_at).radius(face_radius),
            crate::widgets::motion::key(&("profile-avatar", &profile.avatar)),
            std::time::Duration::ZERO,
            come::Under::default(),
        ),
        (None, None) => container(ctx.avatar(None, &profile.name, size, face_radius, 1.0))
            .padding(6)
            .into(),
    };
    avatar = avatar.push(face);
    if let Some(decoration) = decoration {
        let side = (size * 1.2).round();
        let inset = 6.0 - (side - size) / 2.0;
        let at = Rectangle::new(Point::new(inset, inset), Size::new(side, side));
        // With Animate decorations and nameplates; its still shows until
        // its first frame.
        let moving = (pointed && ctx.state.cosmetics.moving)
            .then(|| ctx.moving(&looks::animated_url(decoration), ring_size, at, false))
            .flatten();
        let still = crate::profile::profile_picture(
            ctx,
            shown,
            decoration,
            side as u32,
            side as u32,
            false,
        );
        if let Some(moving) = moving {
            avatar = avatar.push(moving.forever().still(still));
        } else if let Some(still) = still {
            avatar = avatar.push(Pic::new(still, ring_size).at(at));
        }
    }
    let inset = if mode.large() { 14.0 } else { 10.0 } + 16.0;
    let dot = shown.look.presence.map(|presence| {
        (
            presence,
            rgb(ground),
            Point::new(ring - inset, ring - inset),
        )
    });
    let who = crate::widgets::motion::key(&profile.id);
    avatar = avatar.push(ctx.presence_dot(who, dot, ring_size));
    avatar.width(ring).height(ring).into()
}

/// What they're up to, a thought beside the picture: two lines at most,
/// all of it while pointed at, as Discord's.
fn thought_bubble<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    mode: Mode,
    width: f32,
    inks: &Inks,
) -> Element<'a, Message> {
    let metrics = mode.metrics();
    let (banner, avatar, pad) = (metrics.banner, metrics.avatar, metrics.pad);
    let (bubble, edge) = (inks.bubble, inks.bubble_edge);
    let large = mode.large();
    let (dots, at, size, lines, radius, inset) = if large {
        let y = banner - avatar / 2.0;
        (
            [
                (pad + avatar + 14.0, y + 30.0, 10.0),
                (pad + avatar + 26.0, y + 37.0, 18.0),
            ],
            Point::new(pad + avatar + 18.0, y + 45.0),
            14.0,
            42.0,
            16.0,
            (13.0, 8.0),
        )
    } else {
        (
            [
                (pad + avatar + 2.0, banner - 16.0, 7.0),
                (pad + avatar + 11.0, banner - 9.0, 11.0),
            ],
            Point::new(pad + avatar + 12.0, banner + 4.0),
            13.0,
            38.0,
            14.0,
            (12.0, 7.0),
        )
    };
    let room = width - at.x - 12.0;
    let room = if large { room.min(180.0) } else { room };
    let status = &shown.look.thought;
    let mut words = row![].spacing(4).align_y(Alignment::Center);
    if let Some(emoji) = &status.emoji {
        let side = (size + 3.0_f32).round();
        // An animated custom emoji plays on a profile, as in Discord.
        if let Some(playing) = ctx.playing_emoji(emoji, side as u32, &ctx.pictures.players) {
            words = words.push(playing.forever());
        } else if let Some(picture) = ctx.sharp_picture(emoji, side as u32, false) {
            words = words.push(Pic::square(picture, side));
        }
    }
    words = words.push(text(status.words.as_str()).size(size).color(inks.ink));
    let whole = ctx.profiles.bubble;
    let mut bubble_box = container(words)
        .padding([inset.1, inset.0])
        .max_width(room)
        .clip(true)
        .style(move |_| crate::style::outlined(bubble, edge, radius));
    if !whole {
        bubble_box = bubble_box.max_height(lines + 2.0 * inset.1);
    }
    let bubble_box = mouse_area(bubble_box)
        .on_enter(Message::Profile(Event::Bubble(true)))
        .on_exit(Message::Profile(Event::Bubble(false)));
    // Someone else's, with the box to message them: a click replies to it.
    // The full profile has no such box, so its bubble only reads.
    let look = &shown.look;
    let bubble_box = if !large && !look.own && look.can_message && !status.words.trim().is_empty() {
        bubble_box
            .on_press(Message::Profile(Event::ReplyToStatus))
            .interaction(iced::mouse::Interaction::Pointer)
            .by_keys(status.words.as_str(), ctx.look.theme.text)
    } else {
        bubble_box.into()
    };
    thought(inks, dots, at, bubble_box)
}

/// The friend request and the person's menu, over the banner's top
/// right corner, as in Discord.
fn banner_buttons<'a>(ctx: crate::ctx::Ctx<'a>, shown: &'a Shown) -> Element<'a, Message> {
    let look = &shown.look;
    let id = look.profile().id.clone();
    let round = |icon: Icon, label: &'static str, message: Option<Message>| {
        let enabled = message.is_some();
        let rest = Color {
            a: 0.5,
            ..Color::BLACK
        };
        let lit = Color {
            a: 0.7,
            ..Color::BLACK
        };
        let glyph = ctx
            .look
            .glyph(icon, 18, Color::WHITE)
            .opacity(if enabled { 1.0 } else { 0.5 });
        let face = button(glyph.boxed(32))
            .padding(0)
            .width(32)
            .height(32)
            .on_press_maybe(message.clone())
            .style(move |_, status| iced::widget::button::Style {
                background: Some(
                    if enabled && controls::lights(status) {
                        lit
                    } else {
                        rest
                    }
                    .into(),
                ),
                border: crate::style::round(16),
                ..Default::default()
            });
        let face = key_button(label, ctx.look.theme.text, 16.0, message, face);
        Element::from(
            tooltip(
                face,
                controls::tip(ctx.look.theme, label),
                tooltip::Position::Top,
            )
            .gap(6),
        )
    };
    let mut buttons = row![].spacing(8);
    if let Some((icon, label, message)) = look.offer.button(&id) {
        buttons = buttons.push(round(icon, label, message));
    }
    if !id.is_empty() {
        buttons = buttons.push(round(
            Icon::Ellipsis,
            backcord_iced_kit::i18n::tr("More actions"),
            Some(Message::Profile(Event::More(id))),
        ));
    }
    buttons.into()
}

/// The name, with its whole style drawn once while the profile shows,
/// or in plain bold.
pub(crate) fn profile_name<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &Shown,
    size: f32,
    ink: Color,
) -> Element<'a, Message> {
    styled_name(ctx, shown, &shown.look.profile().name, size, f32::INFINITY).unwrap_or_else(|| {
        text(shown.look.profile().name.clone())
            .size(size)
            .font(BOLD)
            .color(ink)
            .into()
    })
}

/// The name on one line of at most `room`: in its style where that fits,
/// else plainly, cut short with an ellipsis.
pub(crate) fn profile_name_cut<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &Shown,
    name: &str,
    size: f32,
    ink: Color,
    room: f32,
) -> Element<'a, Message> {
    styled_name(ctx, shown, name, size, room).unwrap_or_else(|| {
        container(
            crate::elide::elide(name.to_owned())
                .size(size)
                .font(BOLD)
                .color(ink),
        )
        .width(Length::Shrink)
        .max_width(room.max(0.0))
        .into()
    })
}

/// The name in its style, if it has one and it fits in `room`; a longer
/// one is written plainly, to wrap.
fn styled_name<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &Shown,
    name: &str,
    size: f32,
    room: f32,
) -> Option<Element<'a, Message>> {
    let state = ctx.state;
    let profile = shown.look.profile();
    let style = state.cosmetics.style(profile.style.as_deref());
    let dark = ctx.look.theme.dark;
    let style = looks::name_look(style, name, false, dark)?;
    let key = (
        profile.style.as_deref().copied(),
        size as u32,
        font_system().read().expect("font system").version(),
        dark,
    );
    let mut drawn = shown.name.borrow_mut();
    let known = drawn
        .iter()
        .position(|made| made.name == name && made.key == key);
    let at = known.unwrap_or_else(|| {
        // The oldest goes: no profile shows its name at more sizes.
        if drawn.len() >= 3 {
            drawn.remove(0);
        }
        drawn.push(StyledName {
            name: name.to_owned(),
            key,
            picture: paint::NamePicture::new(&style, name, size, 700),
        });
        drawn.len() - 1
    });
    let picture = &drawn[at].picture;
    // A tall font's name keeps the room its letters take past its line, so
    // the username under it doesn't lie over them.
    (picture.width <= room).then(|| {
        container(picture.view())
            .padding(Padding {
                top: picture.above,
                bottom: picture.below,
                ..Padding::ZERO
            })
            .into()
    })
}

/// Text on a profile that selects, to copy, as its plain name and its
/// username do in Discord. A press on it clears the timeline's
/// selection, so one thing is selected at a time; a right click on what's
/// selected offers Copy.
fn selectable<'a>(
    ctx: crate::ctx::Ctx<'a>,
    words: impl Into<std::borrow::Cow<'a, str>>,
    size: f32,
    font: iced::Font,
    ink: Color,
) -> Element<'a, Message> {
    crate::widgets::Selectable::new(words, |copied| Message::Profile(Event::Copy(copied)))
        .on_menu(|copied| Message::Profile(Event::CopyMenu(copied)))
        .size(size)
        .font(font)
        .color(ink)
        .highlight(ctx.look.theme.selection)
        .on_press(
            ctx.lanes
                .timeline
                .selection
                .is_some()
                .then_some(Message::SelectClear),
        )
        .into()
}

/// The username and pronouns, the badges beside them when they fit, and the
/// server tag's chip.
fn handle_line<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    inks: &Inks,
    mode: Mode,
    badges: bool,
) -> Option<Element<'a, Message>> {
    let profile = shown.look.profile();
    let tag = ctx.state.cosmetics.tag(profile.tag.as_ref());
    if profile.handle.is_empty() && tag.is_none() {
        return None;
    }
    let mut line = row![].spacing(6).align_y(Alignment::Center);
    if !profile.handle.is_empty() {
        // The username with its dot, then the pronouns, each whole on the
        // line or the next, as Discord wraps them.
        if profile.pronouns.is_empty() {
            line = line.push(selectable(
                ctx,
                profile.handle.as_str(),
                14.0,
                REGULAR,
                inks.ink,
            ));
        } else {
            let handle = format!("{} \u{2022}", profile.handle);
            line = line.push(selectable(ctx, handle, 14.0, REGULAR, inks.ink));
            line = line.push(selectable(
                ctx,
                profile.pronouns.as_str(),
                14.0,
                REGULAR,
                inks.ink,
            ));
        }
    }
    if badges {
        line = line.push(badge_rows(ctx, shown));
    }
    if let Some(platforms) = ctx.platforms(&profile.id, 16, 1.0) {
        line = line.push(platforms);
    }
    // Staff Tags' mark in the server open, asked only while it marks someone.
    let tags = crate::name_tags::Shown::of(&ctx.layout.prefs);
    if tags.staff.contains(&true)
        && let Some(place) = ctx.state.selected.as_deref()
        && let Some(staff) = ctx
            .app
            .staff(place, &profile.id)
            .filter(|staff| tags.marks(*staff))
    {
        line = line.push(crate::name_tags::staff_mark(ctx.look, staff, 16.0, 1.0));
    }
    if let Some(tag) = tag {
        let fill = if inks.light {
            Color {
                a: 0.24,
                ..Color::WHITE
            }
        } else {
            crate::style::MEMBER_HOVER
        };
        let chip = ctx.tag_chip(
            &tag.text,
            tag.badge.as_deref(),
            Chip {
                size: 12.0,
                font: REGULAR,
                height: 24.0,
                pad: 8.0,
                radius: 8.0,
                fill,
                ink: if inks.themed {
                    inks.ink
                } else {
                    ctx.look.theme.text
                },
            },
            1.0,
        );
        line = line.push(crate::tag_card::opens(chip, tag, ctx.look.theme.text));
    }
    // Whatever the lengths, it wraps rather than overflows.
    let _ = mode;
    Some(line.wrap().vertical_spacing(4).into())
}

/// The full profile's actions under the name: the friend button, the
/// message button and the menu, as Discord sets them; one's own has
/// Edit Profile in their place.
fn profile_actions<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    inks: &Inks,
) -> Option<Element<'a, Message>> {
    let look = &shown.look;
    let theme = ctx.look.theme;
    if look.own {
        let pencil = ctx.look.icon(Icon::Pencil, 16, rgb(theme.on_accent));
        return Some(
            action(
                theme,
                backcord_iced_kit::i18n::tr("Edit Profile"),
                Kind::Primary,
                Some(Message::Profile(Event::EditProfile)),
            )
            .icon(pencil)
            .small()
            .into(),
        );
    }
    let id = look.profile().id.clone();
    if look.offer == Offer::None && !look.can_message && id.is_empty() {
        return None;
    }
    let ink = inks.ink;
    let (rest, lit) = (Color { a: 0.12, ..ink }, Color { a: 0.2, ..ink });
    let square = |icon: Icon, label: &'static str, message: Message| {
        let face = button(ctx.look.glyph(icon, 18, ink).boxed(32))
            .padding(0)
            .width(32)
            .height(32)
            .on_press(message.clone())
            .style(lit_style(Some(rest), lit, 8.0));
        iced::widget::tooltip(
            key_button(label, theme.text, 8.0, Some(message), face),
            crate::controls::tip(ctx.look.theme, label),
            iced::widget::tooltip::Position::Top,
        )
        .gap(6)
    };
    let mut row = row![].spacing(8).align_y(Alignment::Center);
    // A friend's leads with Message, their friendship a square beside it;
    // for anyone else what to do about it comes first, in words.
    let friends = look.offer == Offer::Friends && look.can_message;
    if friends {
        let bubble = ctx.look.icon(Icon::MessageCircle, 16, rgb(theme.on_accent));
        row = row.push(
            action(
                theme,
                backcord_iced_kit::i18n::tr("Message"),
                Kind::Primary,
                Some(Message::Profile(Event::Message(id.clone()))),
            )
            .icon(bubble)
            .small()
            .height(32.0),
        );
        if let Some((icon, label, Some(message))) = look.offer.button(&id) {
            row = row.push(square(icon, label, message));
        }
    } else if let Some((icon, label, message)) = look.offer.button(&id) {
        let accept = look.offer == Offer::Accept;
        let accent = theme.accent;
        let face_ink = if accept { theme.accent_ink() } else { ink };
        let enabled = message.is_some();
        row = row.push(key_button(
            label,
            face_ink,
            4.0,
            message.clone(),
            button(
                container(
                    row![
                        ctx.look.glyph(icon, 16, face_ink),
                        text(label).size(14).font(MEDIUM).color(face_ink),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([0, 12])
                .height(32)
                .align_y(Alignment::Center),
            )
            .padding(0)
            .on_press_maybe(message)
            .style(move |_, status| iced::widget::button::Style {
                background: Some(
                    if accept {
                        accent
                    } else if enabled && controls::lights(status) {
                        lit
                    } else if enabled {
                        rest
                    } else {
                        faded(rest, 0.5)
                    }
                    .into(),
                ),
                border: crate::style::round(4),
                ..Default::default()
            }),
        ));
    }
    if look.can_message && !friends {
        row = row.push(square(
            Icon::MessageCircle,
            backcord_iced_kit::i18n::tr("Message"),
            Message::Profile(Event::Message(id.clone())),
        ));
    }
    if !id.is_empty() {
        row = row.push(square(
            Icon::Ellipsis,
            backcord_iced_kit::i18n::tr("More"),
            Message::Profile(Event::More(id)),
        ));
    }
    Some(row.into())
}

/// Someone's badges as Discord's profile sets them: twelve to a row,
/// 20 px icons 2 px apart, each row a pill of its own; a badge's name
/// shows over it, and a click opens Discord's badge directory at it.
pub(crate) fn badge_rows<'a>(ctx: crate::ctx::Ctx<'a>, shown: &'a Shown) -> Element<'a, Message> {
    let mut rows = column![].spacing(4);
    // Ten fit the side panel's width; the full profile has room for twelve.
    let per_row = if shown.look.view.large { 12 } else { 10 };
    let user = shown.look.view.profile.id.as_str();
    for (row_at, chunk) in shown.look.badges.chunks(per_row).enumerate() {
        let mut pill = row![].spacing(2);
        for (column_at, badge) in chunk.iter().enumerate() {
            let picture: Element<'a, Message> = match crate::larpcord::text_badge(badge) {
                // LarpCord's badges BACKCORD has no picture of: their words.
                Some(words) => container(
                    text(words)
                        .size(11)
                        .font(crate::fonts::BOLD)
                        .color(ctx.look.theme.text)
                        .wrapping(iced::widget::text::Wrapping::None),
                )
                .padding([0, 3])
                .height(20)
                .align_y(Alignment::Center)
                .into(),
                None => {
                    match crate::profile::profile_picture(ctx, shown, &badge.icon, 20, 20, false) {
                        Some(picture) => Pic::square(picture, 20.0).into(),
                        None => Space::new().width(20).height(20).into(),
                    }
                }
            };
            let face = crate::badge_directory::opens(
                picture,
                user,
                row_at * per_row + column_at,
                (badge.description.as_str(), ctx.look.theme.text),
            );
            // A badge that levels up has Discord's card for a tooltip,
            // after the pointer rests on it, as Discord's waits.
            let tip = match &badge.level {
                Some(level) => badge_level_tip(ctx, shown, level),
                None => controls::tip(ctx.look.theme, badge.description.as_str()),
            };
            pill = pill.push(
                tooltip(face, tip, tooltip::Position::Top)
                    .gap(6)
                    .delay(BADGE_TIP_DELAY),
            );
        }
        let (ground, edge) = (
            crate::style::MEMBER_HOVER,
            crate::style::faded(crate::style::MEMBER_HOVER, 0.33),
        );
        rows = rows.push(
            container(pill)
                .padding([1, 3])
                .height(24)
                .align_y(Alignment::Center)
                .style(move |_| crate::style::outlined(ground, edge, 8.0)),
        );
    }
    rows.into()
}

/// The tooltip of a badge that levels up, set by Discord's own values:
/// 200 px wide on the tooltip's ground, the level's picture 64 px high,
/// then the kind, the level in capitals and the progress.
fn badge_level_tip<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    level: &'a chat::ProfileBadgeLevel,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let mut card = column![].spacing(16).padding(Padding {
        left: 12.0,
        right: 12.0,
        top: 16.0,
        bottom: if level.progress.is_empty() {
            24.0
        } else {
            16.0
        },
    });
    // As wide as the picture's shape makes it at its height.
    let picture = ctx
        .state
        .pictures
        .get(&level.picture)
        .filter(|picture| picture.height > 0)
        .and_then(|picture| {
            let width = (BADGE_TIP_PICTURE * picture.width as f32 / picture.height as f32)
                .round()
                .max(1.0);
            let height = BADGE_TIP_PICTURE as u32;
            crate::profile::profile_picture(ctx, shown, &level.picture, width as u32, height, false)
                .map(|handle| Pic::new(handle, Size::new(width, BADGE_TIP_PICTURE)))
        });
    card = card.push(match picture {
        Some(picture) => container(picture)
            .center_x(Length::Fill)
            .height(BADGE_TIP_PICTURE),
        None => container(Space::new()).height(BADGE_TIP_PICTURE),
    });
    let line = |words: String, size: u32, font, ink| {
        text(words)
            .size(size)
            .font(font)
            .color(ink)
            .width(Length::Fill)
            .align_x(Alignment::Center)
    };
    let mut words = column![].spacing(4);
    if let Some(kind) = &level.kind {
        words = words.push(line(kind.clone(), 14, MEDIUM, theme.secondary));
    }
    words = words.push(line(level.title.to_uppercase(), 16, BOLD, theme.text));
    if !level.progress.is_empty() {
        words = words.push(line(level.progress.clone(), 14, MEDIUM, theme.secondary));
    }
    let ground = theme.tooltip;
    container(card.push(words))
        .width(BADGE_TIP_WIDTH)
        .style(move |_| crate::style::panel(ground, BADGE_TIP_EDGE, 8.0))
        .into()
}

/// What is shared, with a few of the faces: "5 Mutual Friends", a
/// bullet, "2 Mutual Servers", each opening the full profile on its tab.
fn mutual_line<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    inks: &Inks,
    mode: Mode,
) -> Element<'a, Message> {
    let look = &shown.look;
    let profile = look.profile();
    let panel = mode == Mode::Docked;
    // Discord's counts are plain and muted, a step fainter in the DM's panel.
    let ink2 = if panel {
        faded(inks.ink3, 0.8)
    } else {
        inks.ink3
    };
    let mut line = row![].spacing(4).align_y(Alignment::Center);
    let link = |words: &str, label: Element<'a, Message>, tab: Tab| {
        let opens = Message::Profile(Event::Enlarge(Some(tab), panel));
        let face = button(label)
            .padding(0)
            .on_press(opens.clone())
            .style(|_, _| iced::widget::button::Style::default());
        key_button(words, ctx.look.theme.text, 4.0, Some(opens), face)
    };
    if !profile.friends.is_empty() {
        let shown_faces = profile.friends.len().min(3);
        let ground = inks.ground;
        let mut faces = stack![
            Space::new()
                .width(shown_faces as f32 * 12.0 + 6.0)
                .height(18)
        ];
        for (index, friend) in profile.friends.iter().take(3).enumerate() {
            faces = faces.push(placed(
                container(ctx.avatar(friend.avatar.as_deref(), &friend.name, 16.0, 8.0, 1.0))
                    .padding(1)
                    .style(move |_| rounded(ground, 9)),
                index as f32 * 12.0,
                0.0,
            ));
        }
        line = line.push(link(
            &look.mutual_friends,
            row![
                faces,
                text(look.mutual_friends.as_str())
                    .size(12)
                    .font(REGULAR)
                    .color(ink2),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
            .into(),
            Tab::Friends,
        ));
    }
    if !profile.friends.is_empty() && !profile.servers.is_empty() {
        line = line.push(text("\u{2022}").size(12).color(ink2));
    }
    if !profile.servers.is_empty() {
        let mut servers = row![].spacing(4).align_y(Alignment::Center);
        // The DM's panel shows the servers' icons first, when no friends
        // show theirs.
        if panel && profile.friends.is_empty() {
            let shown_icons = profile.servers.len().min(3);
            let mut icons = stack![
                Space::new()
                    .width(shown_icons as f32 * 12.0 + 6.0)
                    .height(16)
            ];
            for (index, server) in profile.servers.iter().take(3).enumerate() {
                icons = icons.push(placed(
                    ctx.avatar(server.icon.as_deref(), &server.name, 16.0, 4.0, 1.0),
                    index as f32 * 12.0,
                    0.0,
                ));
            }
            servers = servers.push(icons);
        }
        servers = servers.push(
            text(look.mutual_servers.as_str())
                .size(12)
                .font(REGULAR)
                .color(ink2),
        );
        line = line.push(link(&look.mutual_servers, servers.into(), Tab::Servers));
    }
    line.wrap().vertical_spacing(4).into()
}

/// The Terminal theme's profile's bio, whole, as the full profile's: its
/// markdown and animated emoji as anywhere, in the text's ink.
pub(crate) fn terminal_bio<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
) -> Option<Element<'a, Message>> {
    let bio = shown.look.bio.as_deref()?;
    let inks = Inks::new(ctx.look.theme, None, ctx.look.theme.panel);
    let row = bio_row(ctx.profiles, shown);
    Some(bio_view(
        ctx,
        bio,
        &inks,
        Mode::Side,
        row,
        &shown.look.profile().id,
    ))
}

/// A status's emoji `side` px across, playing when it's animated.
pub(crate) fn status_emoji<'a>(
    ctx: crate::ctx::Ctx<'a>,
    emoji: &str,
    side: f32,
) -> Option<Element<'a, Message>> {
    if let Some(playing) = ctx.playing_emoji(emoji, side as u32, &ctx.pictures.players) {
        return Some(playing.forever().into());
    }
    ctx.sharp_picture(emoji, side as u32, false)
        .map(|picture| Pic::square(picture, side).into())
}

/// The bio: three lines and "View full bio" on the card and beside a DM,
/// whole on the full profile. In selection row `row` it selects, as a message's text
/// does, and a right click on it offers Copy and Copy Text, with Copy Link
/// and Open Link on a link.
pub(super) fn bio_view<'a>(
    ctx: crate::ctx::Ctx<'a>,
    bio: &'a markdown::Body,
    inks: &Inks,
    mode: Mode,
    row: Option<usize>,
    user: &str,
) -> Element<'a, Message> {
    // Discord's 14 px on 18 px lines wherever it shows, so a line breaks
    // and an indent falls alike on the card, the panel and in the editor.
    let line_height = 18.0;
    let look = markdown::Look {
        size: 14.0,
        line_height,
        ink: inks.ink,
    };
    let shown = match row {
        Some(row) => mouse_area(ctx.body_view_of(
            bio,
            row,
            markdown::FIRST_PART,
            look,
            Some(Arc::from(user)),
        ))
        .on_right_press(Message::Profile(Event::BioMenu(row)))
        .into(),
        None => ctx.body_view(bio, BIO_ROW, 0, look),
    };
    if mode.large() {
        return shown;
    }
    let opens = Message::Profile(Event::Enlarge(None, mode == Mode::Docked));
    // Cut to three lines as laid out, with the link under them only
    // when the whole bio is taller than the three lines.
    let three = line_height * 3.0;
    let fold = Fold::new(
        shown,
        key_button(
            backcord_iced_kit::i18n::tr("View full bio"),
            ctx.look.theme.text,
            4.0,
            Some(opens.clone()),
            button(
                text(backcord_iced_kit::i18n::tr("View full bio"))
                    .size(12)
                    .font(BOLD)
                    .color(inks.ink),
            )
            .padding(0)
            .on_press(opens)
            .style(|_, _| iced::widget::button::Style::default()),
        ),
        true,
        (three + 2.0, three, 6.0),
    );
    // A code block's lines aren't as tall as the text's, and parts have
    // space between them.
    if let [
        markdown::Part {
            shape: markdown::Shape::Text,
            quoted: false,
            ..
        },
    ] = bio.parts.as_slice()
    {
        return fold.into();
    }
    let heights = bio
        .parts
        .iter()
        .map(|part| look.line_of(part.shape, bio.jumbo));
    fold.lines(3, heights.collect()).into()
}

/// How old the Discord account with the id `id` is, from the time in its
/// snowflake: years, else months, else days.
/// Whether one of the profile plug-ins is on.
fn plugin_on(ctx: crate::ctx::Ctx<'_>, plugin: Plugin) -> bool {
    plugin.on(&ctx.layout.prefs)
}

/// When a Discord id's snowflake was made, in Unix milliseconds.
fn snowflake_ms(id: &str) -> Option<u64> {
    let snowflake: u64 = id.parse().ok()?;
    Some((snowflake >> 22) + 1_420_070_400_000)
}

/// Whole days from `ms` (Unix milliseconds) to now.
fn days_since(ms: u64) -> Option<u64> {
    Some(backcord_core::clock::now_ms().checked_sub(ms)? / 86_400_000)
}

/// Better Joined Date's words: "· 1234 days ago".
pub(crate) fn days_ago(days: u64) -> String {
    match days {
        0 => format!("\u{b7} {}", backcord_iced_kit::i18n::tr("today")),
        1 => format!("\u{b7} {}", backcord_iced_kit::i18n::tr("1 day ago")),
        days => format!(
            "\u{b7} {}",
            backcord_iced_kit::i18n::t(format!("{days} days ago"))
        ),
    }
}

/// Better Role Dot's text for a role's colour.
pub(crate) fn role_colour(color: u32) -> String {
    format!("#{:06x}", color & 0xff_ffff)
}

/// How many days this account and `user` have been friends, when Discord
/// said when it began.
fn friend_days(ctx: crate::ctx::Ctx<'_>, user: &str) -> Option<u64> {
    ctx.state
        .friends
        .iter()
        .find(|friend| friend.id == user)
        .and_then(|friend| friend.since)
        .and_then(days_since)
}

/// Friendship Ranks' badge: the rank's name on a soft ground, with the
/// days under the pointer.
fn friendship_badge<'a>(ctx: crate::ctx::Ctx<'a>, days: u64, inks: &Inks) -> Element<'a, Message> {
    let rank = backcord_iced_kit::i18n::tr(profile_plugins::friendship_rank(days));
    let ink = inks.ink;
    let ground = faded(ink, 0.12);
    tooltip(
        container(text(rank).size(12).font(SEMIBOLD).color(ink))
            .padding([2, 8])
            .style(move |_| rounded(ground, 8)),
        controls::tip(
            ctx.look.theme,
            backcord_iced_kit::i18n::t(format!("Friends for {days} days")),
        ),
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// Mutual Group DMs' list: each shared group's name, a click opening it.
fn mutual_groups<'a>(groups: Vec<(String, String)>, inks: &Inks) -> Element<'a, Message> {
    let ink = inks.ink2;
    let hover = inks.hover;
    let heading = backcord_iced_kit::i18n::t(format!("Mutual Group DMs \u{2014} {}", groups.len()));
    let mut list = column![text(heading).size(12).font(BOLD).color(inks.ink)].spacing(4);
    for (room, name) in groups {
        let name = if name.trim().is_empty() {
            backcord_iced_kit::i18n::tr("Unnamed group").to_owned()
        } else {
            name
        };
        let opens = Message::Profile(Event::OpenGroup(room));
        list = list.push(key_button(
            name.clone(),
            inks.ink,
            4.0,
            Some(opens.clone()),
            button(text(name).size(14).color(ink))
                .padding([4, 6])
                .width(Length::Fill)
                .on_press(opens)
                .style(move |_, status| iced::widget::button::Style {
                    background: matches!(status, iced::widget::button::Status::Hovered)
                        .then_some(iced::Background::Color(hover)),
                    border: Border::default().rounded(4),
                    ..Default::default()
                }),
        ));
    }
    list.into()
}

fn account_age(id: &str) -> Option<String> {
    snowflake_ms(id).and_then(days_since).map(age_text)
}

/// `days` as an age: "3 years", "5 months", "12 days".
fn age_text(days: u64) -> String {
    use backcord_iced_kit::i18n::tr;
    let (count, one, many) = if days >= 365 {
        (days / 365, "year", "years")
    } else if days >= 30 {
        (days / 30, "month", "months")
    } else {
        (days, "day", "days")
    };
    format!("{count} {}", tr(if count == 1 { one } else { many }))
}

/// Member Since's dates in one row, as Discord's: the Discord logo and
/// the account's date, then a bullet, the server's icon and the date of
/// joining it. Each date is a piece that wraps whole: where the card is too
/// narrow for both, the server's goes under the account's, and where it's
/// too narrow for one, its words go on under each other, so nothing passes
/// the card's edge.
pub(super) fn member_since<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    inks: &Inks,
    plain: bool,
) -> Element<'a, Message> {
    let profile = shown.look.profile();
    let ink = if plain { inks.ink } else { inks.ink2 };
    let better_dates = plugin_on(ctx, Plugin::BetterJoinedDate);
    let piece = || row![].spacing(8).align_y(Alignment::Center);
    let mut line = piece();
    if let Some(created) = &profile.created {
        let mut account = piece();
        if !plain {
            account = account.push(ctx.look.glyph(Icon::Discord, 16, ink));
        }
        account = account.push(
            text(backcord_iced_kit::i18n::t(created))
                .size(14)
                .color(ink),
        );
        // The account's age, from when its id was made.
        if let Some(age) = account_age(&profile.id) {
            account = account.push(text(format!("({age})")).size(14).color(ink));
        }
        // Better Joined Date: how many days ago, exactly.
        if better_dates && let Some(days) = snowflake_ms(&profile.id).and_then(days_since) {
            account = account.push(text(days_ago(days)).size(14).color(ink));
        }
        line = line.push(account.wrap().vertical_spacing(2));
    }
    if let Some(joined) = &profile.joined {
        // The bullet leads the server's piece, so it goes with it.
        let mut server = piece();
        if profile.created.is_some() {
            server = server.push(text("\u{2022}").size(14).color(ink));
        }
        let icon: Element<'a, Message> = match profile
            .server_icon
            .as_deref()
            .and_then(|url| crate::profile::profile_picture(ctx, shown, url, 16, 16, true))
        {
            Some(picture) => Pic::square(picture, 16.0).radius(4.0).into(),
            None => {
                let raised = ctx.look.theme.raised;
                container(
                    text(crate::pictures::initials(&profile.server_name))
                        .size(8)
                        .font(BOLD)
                        .color(ink),
                )
                .center(16)
                .style(move |_| rounded(raised, 4))
                .into()
            }
        };
        server = server
            .push(icon)
            .push(text(backcord_iced_kit::i18n::t(joined)).size(14).color(ink));
        if better_dates && let Some(days) = profile.joined_at.and_then(days_since) {
            server = server.push(text(days_ago(days)).size(14).color(ink));
        }
        line = line.push(server.wrap().vertical_spacing(2));
    }
    line.wrap().vertical_spacing(4).into()
}

/// The server whose roles this account may give and take on the profile,
/// as Discord's "+" and X: the open channel's, once Discord's profile has
/// said they're a member there, while this account has Manage Roles.
fn role_place<'a>(ctx: crate::ctx::Ctx<'a>, shown: &Shown) -> Option<&'a str> {
    let place = ctx.state.selected.as_deref()?;
    let profile = shown.look.profile();
    (!ctx.state.preview
        && !shown.look.view.loading
        && profile.joined.is_some()
        && ctx
            .app
            .may(place, backcord_core::chat::Permission::ManageRoles))
    .then_some(place)
}

/// Their roles as chips: the role's colour in a dot, its name. Where this
/// account manages roles (`managing`), a role it may take away shows an X
/// in its dot under the pointer, and a "+" after them opens those it may
/// give.
fn role_chips<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    inks: &Inks,
    managing: Option<&str>,
) -> Element<'a, Message> {
    let profile = shown.look.profile();
    let ink = inks.ink;
    use crate::widgets::come;
    let faint = ctx.look.theme.faint;
    let mut chips = row![].spacing(4);
    // Discord's card shows the first roles and a "+N" that opens the rest.
    const FIRST_ROLES: usize = 2;
    let open = ctx.profiles.roles_open || plugin_on(ctx, Plugin::AlwaysExpandRoles);
    let hidden = profile.roles.len().saturating_sub(FIRST_ROLES);
    let shown_roles = if open || hidden < 2 {
        profile.roles.len()
    } else {
        FIRST_ROLES
    };
    // Clickable Roles: a chip opens the card of who holds the role.
    let clickable = ctx.layout.prefs.clickable_roles.unwrap_or(true);
    // Better Role Dot: a click on a coloured dot copies its colour.
    let copies_colour = plugin_on(ctx, Plugin::BetterRoleDot);
    // Local Roles: the account's own, before Discord's.
    for chip in crate::channel_extras::role_chips(ctx, shown.look.own, ink) {
        chips = chips.push(chip);
    }
    let place = shown
        .look
        .view
        .room
        .as_deref()
        .or(ctx.state.selected.as_deref());
    for (index, role) in profile.roles.iter().take(shown_roles).enumerate() {
        let dot = role.color.map_or(faint, hex);
        // A gradient or holographic role's dot in all its colours.
        let gradient = place
            .filter(|_| role.color.is_some() && !role.id.is_empty())
            .and_then(|place| ctx.app.role_gradient(place, std::slice::from_ref(&role.id)));
        let paint = crate::access::role_paint(dot, gradient, 1.0);
        let dot_face = container(Space::new())
            .width(12)
            .height(12)
            .style(move |_| container::Style {
                background: Some(paint),
                ..rounded(dot, 6)
            });
        let dot_face: Element<'a, Message> = match role.color.filter(|_| copies_colour) {
            Some(color) => tooltip(
                key_button(
                    backcord_iced_kit::i18n::tr("Copy colour"),
                    ctx.look.theme.text,
                    6.0,
                    Some(Message::Profile(Event::Copy(role_colour(color)))),
                    mouse_area(dot_face)
                        .on_press(Message::Profile(Event::Copy(role_colour(color))))
                        .interaction(iced::mouse::Interaction::Pointer),
                ),
                controls::tip(ctx.look.theme, backcord_iced_kit::i18n::tr("Copy colour")),
                tooltip::Position::Top,
            )
            .gap(6)
            .into(),
            None => dot_face.into(),
        };
        let chip = container(
            row![
                dot_face,
                // One line, cut where a long name is wider than the card.
                container(
                    crate::elide::elide(role.name.as_str())
                        .size(12)
                        .font(SEMIBOLD)
                        .color(ink)
                )
                .width(Length::Shrink)
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(Padding {
            right: 8.0,
            left: 6.0,
            ..Padding::ZERO
        })
        .height(24)
        .align_y(Alignment::Center)
        .clip(true)
        .style(move |_| container::Style {
            border: crate::style::edge(faded(ink, 0.2), 8.0),
            ..Default::default()
        });
        let chip = if clickable && !role.id.is_empty() {
            key_button(
                role.name.as_str(),
                ctx.look.theme.text,
                8.0,
                Some(Message::Profile(Event::Role(role.id.clone()))),
                button(chip)
                    .padding(0)
                    .on_press(Message::Profile(Event::Role(role.id.clone())))
                    .style(|_, _| iced::widget::button::Style::default()),
            )
        } else {
            chip.into()
        };
        let removable =
            !role.id.is_empty() && managing.is_some_and(|place| ctx.app.may_grant(place, &role.id));
        let chip = if removable {
            let remove = remove_role(ctx, (dot, paint), &profile.id, &role.id);
            iced::widget::hover(
                chip,
                container(remove)
                    .padding(Padding {
                        left: 6.0,
                        ..Padding::ZERO
                    })
                    .height(24)
                    .align_y(Alignment::Center),
            )
        } else {
            chip
        };
        // The rest rise into view as they're uncovered.
        chips = chips.push(if ctx.profiles.roles_open && index >= FIRST_ROLES {
            come::appear(chip, come::How::Rise(8.0))
        } else {
            chip
        });
    }
    if !open && shown_roles < profile.roles.len() {
        let more = profile.roles.len() - shown_roles;
        let face = container(text(format!("+{more}")).size(12).font(SEMIBOLD).color(ink))
            .padding([0, 8])
            .height(24)
            .align_y(Alignment::Center)
            .style(move |_| container::Style {
                border: crate::style::edge(faded(ink, 0.2), 8.0),
                ..Default::default()
            });
        chips = chips.push(
            tooltip(
                key_button(
                    backcord_iced_kit::i18n::tr("View All Roles"),
                    ctx.look.theme.text,
                    8.0,
                    Some(Message::Profile(Event::Roles)),
                    button(face)
                        .padding(0)
                        .on_press(Message::Profile(Event::Roles))
                        .style(|_, _| iced::widget::button::Style::default()),
                ),
                controls::tip(
                    ctx.look.theme,
                    backcord_iced_kit::i18n::tr("View All Roles"),
                ),
                tooltip::Position::Top,
            )
            .gap(6),
        );
    }
    if managing.is_some() {
        let face = container(ctx.look.glyph(Icon::Plus, 14, ink))
            .width(24)
            .height(24)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_| container::Style {
                border: crate::style::edge(faded(ink, 0.2), 8.0),
                ..Default::default()
            });
        let add = Message::Profile(Event::AddRole(profile.id.clone()));
        chips = chips.push(
            tooltip(
                key_button(
                    backcord_iced_kit::i18n::tr("Add Role"),
                    ctx.look.theme.text,
                    8.0,
                    Some(add.clone()),
                    button(face)
                        .padding(0)
                        .on_press(add)
                        .style(|_, _| iced::widget::button::Style::default()),
                ),
                controls::tip(ctx.look.theme, backcord_iced_kit::i18n::tr("Add Role")),
                tooltip::Position::Top,
            )
            .gap(6),
        );
    }
    crate::widgets::unroll::unroll(chips.wrap().vertical_spacing(4), open)
}

/// A role's X, in its dot (its first colour, and what fills it): it takes
/// the role away.
fn remove_role<'a>(
    ctx: crate::ctx::Ctx<'a>,
    (dot, paint): (Color, iced::Background),
    user: &str,
    role: &str,
) -> Element<'a, Message> {
    // Dark on a light role, white on the rest.
    let light = 0.299 * dot.r + 0.587 * dot.g + 0.114 * dot.b > 0.6;
    let ink = if light { Color::BLACK } else { Color::WHITE };
    let face = container(ctx.look.glyph(Icon::X, 10, ink))
        .width(12)
        .height(12)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .style(move |_| container::Style {
            background: Some(paint),
            ..rounded(dot, 6)
        });
    let remove = Message::Profile(Event::RemoveRole(user.to_owned(), role.to_owned()));
    tooltip(
        key_button(
            backcord_iced_kit::i18n::tr("Remove Role"),
            ctx.look.theme.text,
            6.0,
            Some(remove.clone()),
            button(face)
                .padding(0)
                .on_press(remove)
                .style(|_, _| iced::widget::button::Style::default()),
        ),
        controls::tip(ctx.look.theme, backcord_iced_kit::i18n::tr("Remove Role")),
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// Their accounts on other services: each one's name, verified, and
/// where it opens.
fn connections<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    inks: &Inks,
) -> Element<'a, Message> {
    let profile = shown.look.profile();
    let mut list = column![title(backcord_iced_kit::i18n::tr("Connections"), inks.ink)].spacing(8);
    // Fake Connections: those made up, after one's own real ones.
    let fakes = if shown.look.own {
        crate::settings::call_rules_page::fake_connections(&ctx.layout.prefs)
    } else {
        Vec::new()
    };
    for connection in profile.connections.iter().chain(&fakes) {
        // The marks after it keep their room.
        let marks = u8::from(connection.verified) + u8::from(connection.url.is_some());
        let mut name = row![
            container(
                crate::elide::elide(connection.name.clone())
                    .size(14)
                    .font(MEDIUM)
                    .color(inks.ink)
                    .reserve(18.0 * f32::from(marks))
            )
            .width(Length::Shrink)
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        if connection.verified {
            name = name.push(ctx.look.glyph(Icon::Check, 14, inks.ink2));
        }
        if connection.url.is_some() {
            name = name.push(ctx.look.glyph(Icon::Link, 14, inks.ink2));
        }
        let mut words = column![name];
        if let Some(since) = &connection.since {
            words = words.push(
                text(backcord_iced_kit::i18n::t(format!("Member since {since}")))
                    .size(12)
                    .color(inks.ink3),
            );
        }
        // The service's logo, as Discord's profile shows it, in its own
        // colour or the text's.
        let logo = match backcord_iced_kit::icons::Brand::of(&connection.kind) {
            Some((icon, Some(rgb))) => ctx.look.glyph(
                icon,
                24,
                iced::Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8),
            ),
            Some((icon, None)) => ctx.look.glyph(icon, 24, inks.ink),
            None => ctx.look.glyph(Icon::Chain, 24, inks.ink2),
        };
        let entry = row![logo, words].spacing(8).align_y(Alignment::Center);
        list = list.push(match &connection.url {
            Some(url) => key_button(
                connection.name.clone(),
                ctx.look.theme.text,
                4.0,
                Some(Message::Link(url.clone(), Point::ORIGIN)),
                button(entry)
                    .padding(0)
                    .on_press(Message::Link(url.clone(), Point::ORIGIN))
                    .style(|_, _| iced::widget::button::Style::default()),
            ),
            None => entry.into(),
        });
    }
    list.into()
}

/// The note this account keeps on them, saved on Enter or as the full
/// profile closes. Until Discord told it, the field takes no text and says
/// why; once it didn't come, a press asks again.
fn note_editor<'a>(ctx: crate::ctx::Ctx<'a>, inks: &Inks, load: NoteLoad) -> Element<'a, Message> {
    let (ground, ink, hint, accent) = (inks.field, inks.ink, inks.ink3, ctx.look.theme.accent);
    let unknown = |words: &'static str| {
        container(text(words).size(14).color(hint))
            .padding(8)
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(ground.into()),
                border: Border {
                    radius: 4.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            })
    };
    let field: Element<'a, Message> = match load {
        NoteLoad::Loading => {
            unknown(backcord_iced_kit::i18n::tr("Your note is still loading.")).into()
        }
        NoteLoad::Failed => {
            let words =
                backcord_iced_kit::i18n::tr("Couldn't load your note. Click here to try again.");
            let again = Message::Profile(Event::LoadNote);
            key_button(
                words,
                ink,
                4.0,
                Some(again.clone()),
                button(unknown(words))
                    .padding(0)
                    .width(Length::Fill)
                    .on_press(again)
                    .style(|_, _| iced::widget::button::Style::default()),
            )
        }
        NoteLoad::Came => text_input(
            backcord_iced_kit::i18n::tr("Click to add a note"),
            &ctx.profiles.note,
        )
        .id(iced::widget::Id::new(NOTE_FIELD))
        .size(14)
        .padding(8)
        .on_input(|text| Message::Profile(Event::Note(text)))
        .on_submit(Message::Profile(Event::SaveNote))
        .style(move |_, status| text_input::Style {
            background: ground.into(),
            border: Border {
                color: accent,
                width: if matches!(status, text_input::Status::Focused { .. }) {
                    1.0
                } else {
                    0.0
                },
                radius: 4.0.into(),
            },
            icon: ink,
            placeholder: hint,
            value: ink,
            selection: Color { a: 0.35, ..accent },
        })
        .into(),
    };
    container(
        column![
            title(
                backcord_iced_kit::i18n::tr("Note (only visible to you)"),
                inks.ink
            ),
            field
        ]
        .spacing(6),
    )
    .id(iced::widget::Id::new(super::NOTE_BOX))
    .into()
}

/// The card's box that messages them in their DM, its smile at the end.
fn message_box<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: &'a Shown,
    inks: &Inks,
) -> Element<'a, Message> {
    let (ground, ink, hint, accent) = (inks.message, inks.ink, inks.ink2, ctx.look.theme.accent);
    let replying;
    let words = if ctx.profiles.status_reply {
        replying =
            backcord_iced_kit::i18n::t(format!("Reply to {}'s status", shown.look.profile().name));
        &replying
    } else {
        &shown.look.message_hint
    };
    let field = text_input(words, &ctx.profiles.field)
        .id(iced::widget::Id::new(MESSAGE_FIELD))
        .size(14)
        .padding(iced::Padding {
            top: 10.0,
            right: 36.0,
            bottom: 10.0,
            left: 12.0,
        })
        .on_input(|text| Message::Profile(Event::Field(text)))
        .on_submit(Message::Profile(Event::Send))
        .style(move |_, _| text_input::Style {
            background: ground.into(),
            border: crate::style::round(8),
            icon: ink,
            placeholder: hint,
            value: ink,
            selection: Color { a: 0.35, ..accent },
        });
    stack![
        field,
        container(ctx.look.glyph(Icon::Smile, 20, inks.ink2))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::End)
            .align_y(Alignment::Center)
            .padding([0, 10]),
    ]
    .into()
}
