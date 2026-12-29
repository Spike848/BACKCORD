//! Testcord's message and server plug-ins, as the window does them: Auto
//! Jump to Message, Dead Members' and Show Badges in Chat's marks by a
//! name, Reaction Tracker's and Save User GIFs' rows in someone's menu,
//! Boost Counts' and Mutual Server Members' rows in a server's, Server
//! Pruner's figures in Bulk Actions, Better Invites' line on an invite's
//! card, Context Menu Select Fix, and Who Reacted's faces in reaction chips. Their switches are in Plugins
//! (`settings/pages/server_plugins.rs`); each is off unless turned on.

use std::{sync::Mutex, time::Instant};

use backcord_core::{
    application::{Action, Application},
    chat::{Alert, ChatMessage, InvitePreview},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Color, Element, Point, Task,
    widget::{container, operation, text, tooltip},
};

use crate::{
    app::{App, Message, NOBODY},
    controls,
    ctx::Ctx,
    fonts::BOLD,
    layout::Prefs,
    menus::{Menu, MenuAct, MenuRow},
    settings::server_plugins::Plugin,
    style::rounded,
    widgets::Pic,
};

/// Discord's public flags that show as a badge, each with its badge's
/// icon (as Discord's CDN names it) and its name.
const BADGES: [(u64, &str, &str); 12] = [
    (1 << 0, "5e74e9b61934fc1f67c65515d1f7e60d", "Discord Staff"),
    (
        1 << 1,
        "3f9748e53446a137a052f3454e2de41e",
        "Partnered Server Owner",
    ),
    (
        1 << 18,
        "fee1624003e2fee35cb398e125dc479b",
        "Moderator Programs Alumni",
    ),
    (
        1 << 2,
        "bf01d1073931f921909045f3a39fd264",
        "HypeSquad Events",
    ),
    (
        1 << 6,
        "8a88d63823d8a71cd5e390baa45efa02",
        "HypeSquad Bravery",
    ),
    (
        1 << 7,
        "011940fd013da3f7fb926e4a1cd2e618",
        "HypeSquad Brilliance",
    ),
    (
        1 << 8,
        "3aa41de486fa12454c3761e8e223442e",
        "HypeSquad Balance",
    ),
    (
        1 << 3,
        "2717692c7dca7289b35297368a940dd0",
        "Discord Bug Hunter",
    ),
    (
        1 << 14,
        "848f79194d4be5ff5f81505cbd0ce1e6",
        "Discord Bug Hunter",
    ),
    (
        1 << 22,
        "6bdc42827a38498929a4920da12695d9",
        "Active Developer",
    ),
    (
        1 << 17,
        "6df5892e0f35b051f8b61eace34f4967",
        "Early Verified Bot Developer",
    ),
    (
        1 << 9,
        "7060786766c9c840eb3019e725d2b358",
        "Early Supporter",
    ),
];

/// Show Badges in Chat: the badges `flags` (someone's public flags) give,
/// each its icon's hash and its name, in the order Discord's profile shows
/// them.
pub fn badges(flags: u64) -> Vec<(&'static str, &'static str)> {
    BADGES
        .iter()
        .filter(|(flag, ..)| flags & flag != 0)
        .map(|&(_, hash, name)| (hash, name))
        .collect()
}

/// The address of a badge's picture, by its icon's hash.
pub fn badge_url(hash: &str) -> String {
    backcord_core::backcord_discord::ready::badge_icon(hash)
}

/// A badge by a name, `size` pixels square, its name under the pointer;
/// nothing until its picture has come.
pub fn badge_mark<'a>(
    ctx: Ctx<'a>,
    hash: &str,
    name: &'static str,
    size: f32,
) -> Option<Element<'a, Message>> {
    let side = (size * 2.0) as u32;
    let picture = ctx.picture(&badge_url(hash), side, side, false)?;
    Some(
        tooltip(
            Pic::square(picture, size),
            controls::tip(ctx.look.theme, tr(name)),
            tooltip::Position::Top,
        )
        .gap(6)
        .into(),
    )
}

/// Dead Members' chip by the name of someone no longer in the server.
pub fn left_mark<'a>(look: crate::look::Look<'a>, size: f32) -> Element<'a, Message> {
    let ink = look.theme.danger_text;
    let ground = Color {
        a: 0.16,
        ..look.theme.danger
    };
    tooltip(
        container(text(tr("LEFT")).size(size).font(BOLD).color(ink))
            .padding([1.0, size * 0.4])
            .align_y(Alignment::Center)
            .style(move |_| rounded(ground, 4)),
        controls::tip(look.theme, tr("No longer a member of this server")),
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// Dead Members and Show Badges in Chat: whether `user` left the server
/// `place` is in, and the badges their public flags give.
pub fn author_marks(
    prefs_dead: bool,
    prefs_badges: bool,
    place: &str,
    user: &str,
) -> (bool, Vec<(&'static str, &'static str)>) {
    use backcord_core::backcord_discord::chat_marks;
    let left = prefs_dead
        && backcord_core::discord::parse_room(place).is_some_and(|(guild, _)| {
            guild != backcord_core::discord::DM_GUILD && chat_marks::left(guild, user)
        });
    let badges = if prefs_badges {
        chat_marks::public_flags(user)
            .map(badges)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    (left, badges)
}

/// When the last menu opened, which Context Menu Select Fix reads.
static OPENED: Mutex<Option<Instant>> = Mutex::new(None);
/// How long after a menu opens a right button let go of chooses a row: the
/// release of the click that opened it doesn't.
const RELEASE_AFTER_MS: u128 = 250;

/// A menu opened.
pub fn menu_opened() {
    *OPENED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Instant::now());
}

/// Context Menu Select Fix: whether the right button let go over a row
/// chooses it now, the menu having been open long enough.
pub fn right_release_chooses(prefs: &Prefs) -> bool {
    Plugin::ContextMenuSelectFix.on(prefs)
        && OPENED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some_and(|opened| opened.elapsed().as_millis() >= RELEASE_AFTER_MS)
}

/// How many faces a reaction's chip shows, and how big.
const FACES: usize = 3;
const FACE: f32 = 16.0;

/// Who Reacted: asks the core for the faces of the reactions of the
/// timeline's messages in view that don't have them at their counts.
pub fn want_faces(app: &mut App) {
    let prefs = &app.layout.prefs;
    if !Plugin::WhoReacted.on(prefs) || !prefs.reactions.unwrap_or(true) {
        return;
    }
    let (first, last) = app.timeline.in_view(crate::sync::MARGIN);
    let state = app.client.state();
    let items: Vec<String> = app
        .timeline
        .messages
        .get(first..last)
        .unwrap_or_default()
        .iter()
        .filter(|message| !message.reactions.is_empty() && !state.faces_asked(&message.item))
        .map(|message| message.item.clone())
        .collect();
    if !items.is_empty() {
        app.client.dispatch(Action::WantReactionFaces(items));
    }
}

/// Who Reacted: the avatars of the first who reacted with `key` to
/// `item`, their total being `count`, for its chip; none while it's off
/// or before they came.
pub fn chip_faces<'a>(
    ctx: Ctx<'a>,
    item: &str,
    key: &str,
    count: usize,
) -> Option<Element<'a, Message>> {
    if !Plugin::WhoReacted.on(&ctx.layout.prefs) {
        return None;
    }
    let people = ctx.state.reaction_faces(item, key)?;
    if people.is_empty() {
        return None;
    }
    let mut faces = iced::widget::Row::new()
        .spacing(2)
        .align_y(Alignment::Center);
    for person in people.iter().take(FACES) {
        let url = Some(person.avatar.as_str()).filter(|url| !url.is_empty());
        faces = faces.push(ctx.avatar(url, &person.name, FACE, FACE / 2.0, 1.0));
    }
    let more = faces_more(count, people.len().min(FACES));
    if more > 0 {
        faces = faces.push(
            text(format!("+{more}"))
                .size(11)
                .color(ctx.look.theme.muted),
        );
    }
    Some(faces.into())
}

/// How many who reacted a chip doesn't show a face of.
fn faces_more(count: usize, shown: usize) -> usize {
    count.saturating_sub(shown)
}

/// Who Reacted: the avatars of who reacted to the reactions of
/// `message`, for the pictures to ask for.
pub fn face_pictures<'a>(
    state: &'a backcord_core::application::AppState,
    message: &'a ChatMessage,
) -> impl Iterator<Item = &'a str> + 'a {
    message
        .reactions
        .iter()
        .filter_map(move |reaction| state.reaction_faces(&message.item, &reaction.key))
        .flat_map(|people| people.iter().take(FACES))
        .map(|person| person.avatar.as_str())
}

/// Auto Jump to Message: a message told of, in a conversation not in
/// front, opens that conversation.
pub fn auto_jump(app: &mut App, alert: &Alert, reading: bool) {
    if !Plugin::AutoJumpToMessage.on(&app.layout.prefs)
        || reading
        || alert.call
        || alert.relationship
        || alert.event
        || alert.notice.is_some()
        || alert.friend.is_some()
        || alert.room.is_empty()
        || !app
            .client
            .state()
            .rooms
            .iter()
            .any(|room| room.id == alert.room)
    {
        return;
    }
    app.client.dispatch(Action::OpenChat(alert.room.clone()));
}

/// The GIFs among `message`'s files: linked ones and attached `.gif`s.
fn gifs_of(message: &ChatMessage) -> impl Iterator<Item = backcord_core::chat::Gif> + '_ {
    message
        .attachments
        .iter()
        .filter_map(|attachment| attachment.gif.clone())
}

/// Save User GIFs: the GIFs `user` sent among `messages`, each once.
pub fn user_gifs(
    messages: &[std::sync::Arc<ChatMessage>],
    user: &str,
) -> Vec<backcord_core::chat::Gif> {
    let mut found: Vec<backcord_core::chat::Gif> = Vec::new();
    for message in messages {
        if message.deleted || backcord_core::discord::sender_user(&message.sender) != Some(user) {
            continue;
        }
        for gif in gifs_of(message) {
            if !found.iter().any(|known| known.url == gif.url) {
                found.push(gif);
            }
        }
    }
    found
}

/// Reaction Tracker's and Save User GIFs' rows in `user`'s menu.
pub fn person_rows(app: &App, user: &str) -> Vec<MenuRow> {
    let prefs = &app.layout.prefs;
    let mut rows = Vec::new();
    if Plugin::SaveUserGifs.on(prefs) {
        let count = user_gifs(&app.client.state().messages, user).len();
        rows.push(MenuRow {
            separated: true,
            disabled: count == 0,
            subtitle: Some(t(format!("{count} in this channel")).into()),
            ..MenuRow::plain(MenuAct::ServerPlugin, tr("Save Their GIFs"))
                .key(format!("gifs:{user}"))
        });
    }
    if Plugin::ReactionTracker.on(prefs) {
        let counted = backcord_core::backcord_discord::chat_marks::reactions_from(user);
        let total: u32 = counted.iter().map(|(_, times)| times).sum();
        let submenu = counted
            .into_iter()
            .map(|(emoji, times)| {
                let line = format!("{emoji}  ×{times}");
                MenuRow::plain(MenuAct::CopyWords, line.clone()).key(line)
            })
            .collect();
        rows.push(MenuRow {
            separated: !Plugin::SaveUserGifs.on(prefs),
            disabled: total == 0,
            subtitle: Some(t(format!("{total} to your messages")).into()),
            submenu,
            ..MenuRow::plain(MenuAct::ServerPlugin, tr("Their Reactions"))
        });
    }
    rows
}

/// Boost Counts' and Mutual Server Members' rows in the menu of the server
/// `server` (its server id).
pub fn server_rows(prefs: &Prefs, core: &Application, server: &str) -> Vec<MenuRow> {
    let mut rows = Vec::new();
    let discord = backcord_core::discord::parse_server(server).is_some();
    if !discord {
        return rows;
    }
    if Plugin::BoostCounts.on(prefs) {
        rows.push(MenuRow {
            separated: true,
            ..MenuRow::plain(MenuAct::ServerPlugin, tr("Boosters"))
                .key(format!("boosters:{server}"))
        });
    }
    if Plugin::MutualServerMembers.on(prefs) {
        let submenu: Vec<MenuRow> = core
            .state
            .servers
            .iter()
            .filter(|other| other.discord && other.id != server)
            .map(|other| {
                MenuRow::plain(MenuAct::ServerPlugin, other.name.clone())
                    .key(format!("common:{server}|{}", other.id))
            })
            .collect();
        rows.push(MenuRow {
            separated: !Plugin::BoostCounts.on(prefs),
            disabled: submenu.is_empty(),
            submenu,
            ..MenuRow::plain(MenuAct::ServerPlugin, tr("Members in Common With"))
        });
    }
    rows
}

/// The most rows a list in a menu shows.
const LISTED: usize = 60;

/// A date, as this PC writes it.
fn day(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(i64::try_from(ms).unwrap_or(0))
        .map(|when| {
            when.with_timezone(&chrono::Local)
                .format("%d/%m/%Y")
                .to_string()
        })
        .unwrap_or_default()
}

/// A list shown as a menu at `at`: its heading greyed, then each line, a
/// click on one copying its key.
fn list_menu(
    app: &mut App,
    at: Point,
    heading: String,
    lines: Vec<(String, Option<String>, String)>,
) -> Task<Message> {
    let mut rows = vec![MenuRow {
        disabled: true,
        ..MenuRow::plain(MenuAct::CopyWords, heading)
    }];
    let more = lines.len().saturating_sub(LISTED);
    rows.extend(lines.into_iter().take(LISTED).enumerate().map(
        |(index, (label, subtitle, key))| MenuRow {
            separated: index == 0,
            subtitle: subtitle.map(Into::into),
            key,
            ..MenuRow::plain(MenuAct::CopyWords, label)
        },
    ));
    if more > 0 {
        rows.push(MenuRow {
            disabled: true,
            ..MenuRow::plain(MenuAct::CopyWords, t(format!("and {more} more")))
        });
    }
    app.win.menu = Some(Menu::new(at, rows).width(crate::menus::FIELD_WIDTH));
    operation::focus(NOBODY)
}

/// A row of theirs chosen, by its key, in the menu that was at `at`;
/// `focus` gives the keys back, unless it opens a list of its own.
pub fn menu_act(app: &mut App, key: &str, at: Point, focus: Task<Message>) -> Task<Message> {
    if let Some(user) = key.strip_prefix("gifs:") {
        let gifs = user_gifs(&app.client.state().messages, user);
        if !gifs.is_empty() {
            app.client.dispatch(Action::ImportFavoriteGifs(gifs));
        }
        return Task::batch([focus, app.sync()]);
    }
    if let Some(server) = key.strip_prefix("boosters:") {
        let Some(boosters) = app.client.app.boosters(server) else {
            return focus;
        };
        let heading = t(format!(
            "{} boosts · {} boosters known",
            boosters.total,
            boosters.known.len()
        ));
        let lines = boosters
            .known
            .into_iter()
            .map(|(user, name, since)| {
                (
                    name,
                    Some(t(format!("Boosting since {}", day(since)))),
                    user,
                )
            })
            .collect();
        return list_menu(app, at, heading, lines);
    }
    if let Some((first, second)) = key
        .strip_prefix("common:")
        .and_then(|pair| pair.split_once('|'))
    {
        let common = app.client.app.common_members(first, second);
        let heading = t(format!("{} members in common", common.len()));
        let lines = common
            .into_iter()
            .map(|(user, name)| (name, None, user))
            .collect();
        return list_menu(app, at, heading, lines);
    }
    focus
}

/// Server Pruner: what Bulk Actions says under a server it lists: its
/// members, channels, unread messages and mentions, and whether it's muted.
pub fn server_figures(ctx: Ctx<'_>, server: &str) -> Option<String> {
    if !Plugin::ServerPruner.on(&ctx.layout.prefs) {
        return None;
    }
    let state = ctx.state;
    let found = state.servers.iter().find(|known| known.id == server)?;
    let (unread, mentions) = state
        .rooms
        .iter()
        // Its own rooms by their id first: Bulk Actions asks this of every
        // server listed, on each look.
        .filter(|room| room.id.starts_with(server) && found.channels.contains(&room.id))
        .fold((0u64, 0u64), |(unread, mentions), room| {
            (
                unread + u64::from(room.unread > 0),
                mentions + room.mentions,
            )
        });
    let mut parts = Vec::new();
    if let Some(members) = ctx.app.server_info(server).and_then(|info| info.members) {
        parts.push(t(format!("{members} members")));
    }
    parts.push(t(format!("{} channels", found.channels.len())));
    parts.push(t(format!("{unread} unread")));
    parts.push(t(format!("{mentions} mentions")));
    if found.muted {
        parts.push(tr("muted").to_owned());
    }
    Some(parts.join(" · "))
}

/// Better Invites: what an invite's card adds to its heading: who made it
/// and when it runs out.
pub fn invite_note(prefs: &Prefs, preview: &InvitePreview, now_ms: u64) -> Option<String> {
    if !Plugin::BetterInvites.on(prefs) {
        return None;
    }
    let mut parts = Vec::new();
    if let Some(inviter) = preview.inviter.as_deref().filter(|name| !name.is_empty()) {
        parts.push(t(format!("By {inviter}")));
    }
    parts.push(match preview.expires {
        None => tr("Never expires").to_owned(),
        Some(when) if when <= now_ms => tr("Expired##link").to_owned(),
        Some(when) => {
            let left = (when - now_ms) / 1000;
            let (count, unit) = if left >= 86_400 {
                (left / 86_400, "d")
            } else if left >= 3_600 {
                (left / 3_600, "h")
            } else {
                ((left / 60).max(1), "min")
            };
            t(format!("Expires in {count}{unit}"))
        }
    });
    Some(parts.join(" · "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_reacted_counts_the_rest() {
        assert_eq!(faces_more(5, 3), 2);
        assert_eq!(faces_more(2, 2), 0);
        assert_eq!(faces_more(1, 3), 0);
    }

    #[test]
    fn public_flags_give_their_badges_in_order() {
        assert!(badges(0).is_empty());
        let shown = badges((1 << 6) | (1 << 0) | (1 << 9) | (1 << 12));
        let names: Vec<&str> = shown.iter().map(|(_, name)| *name).collect();
        assert_eq!(
            names,
            ["Discord Staff", "HypeSquad Bravery", "Early Supporter"]
        );
        assert!(
            badge_url(shown[1].0).ends_with("/badge-icons/8a88d63823d8a71cd5e390baa45efa02.png")
        );
    }

    #[test]
    fn better_invites_says_who_and_how_long() {
        let mut prefs = Prefs::default();
        let mut preview = InvitePreview {
            code: "abc".into(),
            server: "discord:1".into(),
            name: "Builders".into(),
            icon: None,
            room: "discord:1:2".into(),
            channel: "general".into(),
            channel_type: 0,
            voice: false,
            members: None,
            online: None,
            expires: None,
            inviter: Some("Ann".into()),
            description: None,
            background: None,
            verified: false,
        };
        prefs.better_invites = Some(false);
        assert_eq!(invite_note(&prefs, &preview, 0), None, "turned off");
        prefs.better_invites = None;
        assert_eq!(
            invite_note(&prefs, &preview, 0).as_deref(),
            Some("By Ann · Never expires")
        );
        preview.inviter = None;
        preview.expires = Some(3 * 86_400_000 + 5_000);
        assert_eq!(
            invite_note(&prefs, &preview, 5_000).as_deref(),
            Some("Expires in 3d")
        );
        assert_eq!(
            invite_note(&prefs, &preview, 2 * 3_600_000 + 3 * 86_400_000).as_deref(),
            Some("Expired")
        );
        preview.expires = Some(90_000);
        assert_eq!(
            invite_note(&prefs, &preview, 0).as_deref(),
            Some("Expires in 1min")
        );
    }

    #[test]
    fn save_user_gifs_takes_only_their_gifs_once() {
        use backcord_core::chat::{Attachment, Gif, Placement};
        let file = |gif: Option<&str>| Attachment {
            name: "a.gif".into(),
            size: None,
            image: true,
            dimensions: None,
            preview: None,
            preview_failed: false,
            placeholder: None,
            shown_size: None,
            placement: Placement::Message,
            gif: gif.map(|url| Gif {
                url: url.into(),
                src: url.into(),
                ..Gif::default()
            }),
            spoiler: false,
            video: false,
            url: None,
            description: None,
            ..Default::default()
        };
        let gif = |url: &str| file(Some(url));
        let said = |user: &str, attachments: Vec<Attachment>| {
            std::sync::Arc::new(ChatMessage {
                sender: backcord_core::discord::sender_id(user),
                attachments,
                ..ChatMessage::default()
            })
        };
        let messages = vec![
            said(
                "1",
                vec![gif("https://tenor.com/a"), gif("https://cdn.example/b.gif")],
            ),
            said("1", vec![gif("https://tenor.com/a"), file(None)]),
            said("2", vec![gif("https://tenor.com/d")]),
        ];
        let urls: Vec<String> = user_gifs(&messages, "1")
            .into_iter()
            .map(|gif| gif.url)
            .collect();
        assert_eq!(urls, ["https://tenor.com/a", "https://cdn.example/b.gif"]);
        assert!(user_gifs(&messages, "3").is_empty());
    }
}
