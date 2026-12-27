//! Media Wall on one person (`media_wall.rs`): "Their files and links" in
//! someone's menu, while Media Wall is on. It shows what they sent in one
//! place at a time, as Discord's search goes: a DM, or a whole server, with
//! their links as rows of their own. What a channel that asks something
//! first holds (an age, a password, its spoilers) is left out.

use backcord_core::{
    application::{MediaWall, WallKind, WallPerson},
    chat::{WallItem, WallLink},
    discord, links,
};
use backcord_iced_kit::i18n::{t, tf, tr};
use iced::{
    Alignment, Element, Length, Point, Size, Task,
    widget::{button, column, container, row},
};

use crate::{
    app::{App, Message},
    controls,
    ctx::Ctx,
    elide::elide,
    media_wall::Event,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    widgets::press::ByKeys as _,
};

/// The row in the menu of `user`, a Discord user: with more than one place
/// to look in, each is a row of its submenu.
pub fn person_rows(app: &App, user: &str) -> Vec<MenuRow> {
    let discords = !user.is_empty() && user.bytes().all(|byte| byte.is_ascii_digit());
    if !app.layout.prefs.media_wall.unwrap_or(false) || !discords || app.stream_hidden() {
        return Vec::new();
    }
    let mut places: Vec<MenuRow> = places(app, user)
        .into_iter()
        .map(|(name, place)| {
            MenuRow::plain(MenuAct::PersonWall, name).key(format!("{user}|{place}"))
        })
        .collect();
    let own = app.client.state().discord_user.as_deref() == Some(user);
    let label = if own {
        tr("Your files and links")
    } else {
        tr("Their files and links")
    };
    let row = MenuRow::new(MenuAct::PersonWall, label, Icon::Image);
    match places.len() {
        0 => Vec::new(),
        1 => vec![row.key(places.remove(0).key)],
        _ => vec![MenuRow {
            submenu: places,
            ..row
        }],
    }
}

/// Where what `user` sent can be looked for, each by its name and id: the
/// server the menu is in, or the group open with them; their DM; and the
/// servers shared with them, when their open profile says which.
fn places(app: &App, user: &str) -> Vec<(String, String)> {
    let core = &app.client.app;
    let state = app.client.state();
    let mut found: Vec<(String, String)> = Vec::new();
    if let Some(place) = core.member_place(user) {
        let server = match discord::parse_room(place) {
            Some((guild, _)) => discord::server_id(guild),
            None => place.to_owned(),
        };
        let listed = state.servers.iter().find(|one| one.id == server);
        let name = listed.map_or_else(|| tr("This server").to_owned(), |one| one.name.clone());
        found.push((name, place.to_owned()));
    } else if let Some(room) = state.selected_room()
        && room.direct
        && room.person.is_none()
        && discord::parse_room(&room.id).is_some()
        && writes_here(app, user)
    {
        found.push((room.name.clone(), room.id.clone()));
    }
    let dm = state.rooms.iter().find(|room| {
        room.direct
            && room.person.as_deref() == Some(user)
            && discord::parse_room(&room.id).is_some()
    });
    if let Some(room) = dm {
        found.push((tr("Your direct messages").to_owned(), room.id.clone()));
    }
    let profile = state.profile.as_ref();
    if let Some(view) = profile.filter(|view| view.profile.id == user) {
        for server in &view.profile.servers {
            let known = found.iter().any(|(_, place)| {
                *place == server.id
                    || discord::parse_room(place)
                        .is_some_and(|(guild, _)| discord::server_id(guild) == server.id)
            });
            if !known {
                found.push((server.name.clone(), server.id.clone()));
            }
        }
    }
    found
}

/// Whether `user` is in the open conversation, as far as its members and
/// the messages loaded say.
fn writes_here(app: &App, user: &str) -> bool {
    let state = app.client.state();
    let mut members = state.members.iter().flatten().flat_map(|all| all.iter());
    members.any(|member| member.id == user)
        || state
            .messages
            .iter()
            .any(|message| discord::sender_user(&message.sender) == Some(user))
}

/// The row was chosen: `key` says whose and where.
pub fn choose(app: &mut App, key: &str) -> Task<Message> {
    let Some((user, place)) = key.split_once('|') else {
        return Task::none();
    };
    let known = app.client.state().person(user).map(|person| person.name);
    let person = WallPerson {
        id: user.to_owned(),
        name: known.unwrap_or_else(|| tr("Someone").to_owned()),
    };
    crate::media_wall::update(app, Event::OpenPerson(place.to_owned(), person))
}

/// The wall's title.
pub fn title(wall: &MediaWall) -> String {
    match &wall.person {
        Some(person) => tf(
            "Files and links from {}",
            std::slice::from_ref(&person.name),
        ),
        None => tr("Media Wall").to_owned(),
    }
}

/// The kinds its tabs offer.
pub fn kinds(wall: &MediaWall) -> &'static [WallKind] {
    if wall.person.is_some() {
        &WallKind::PERSON
    } else {
        &WallKind::ALL
    }
}

/// A tab's words: on a person's wall All has the files alone, the links
/// having a tab of their own.
pub fn kind_name(wall: &MediaWall, kind: WallKind) -> &'static str {
    if wall.person.is_some() && kind == WallKind::All {
        tr("All files")
    } else {
        tr(kind.name())
    }
}

/// Where a person's wall looks, by its server's or group's name.
pub fn place_name(ctx: Ctx<'_>, wall: &MediaWall) -> Option<String> {
    wall.person.as_ref()?;
    let guild = match discord::parse_room(&wall.room) {
        Some((discord::DM_GUILD, _)) => {
            let room = ctx.state.room(&wall.room)?;
            return Some(if room.person.is_some() {
                tr("Your direct messages").to_owned()
            } else {
                room.name.clone()
            });
        }
        Some((guild, _)) => discord::server_id(guild),
        None => wall.room.clone(),
    };
    let servers = &ctx.state.servers;
    let server = servers.iter().find(|server| server.id == guild)?;
    Some(server.name.clone())
}

/// The rooms of a person's wall that ask something first, whose items it
/// leaves out: a server's search finds in all of them.
pub fn sealed(app: &App, wall: &MediaWall) -> Vec<String> {
    if wall.person.is_none() {
        return Vec::new();
    }
    let asks = |room: &str| crate::split::asks_first(app, room);
    wall.rooms
        .iter()
        .filter(|(room, above)| asks(room) || above.as_deref().is_some_and(asks))
        .map(|(room, _)| room.clone())
        .collect()
}

/// What covers a link in the chat, said in its place: its whole message's
/// cover, its spoiler, or a word of Trigger Warning's.
fn cover(ctx: Ctx<'_>, item: &WallItem, link: &WallLink) -> Option<&'static str> {
    if let Some(line) = crate::message::covered_on_card(ctx, &item.message) {
        return Some(line);
    }
    let prefs = &ctx.layout.prefs;
    if link.spoiler && !crate::message::spoilers_shown(prefs, ctx.app, Some(&item.room)) {
        return Some(tr("Hidden: a spoiler."));
    }
    let words = prefs.trigger_words.as_deref().unwrap_or_default();
    let triggered = prefs.trigger_warning.unwrap_or(false)
        && crate::message::attachments::trigger_matches(words, &link.title, Some(&link.url));
    triggered.then(|| tr("Hidden by Trigger Warning."))
}

/// A click on the wall's link at `index`: it opens as from the chat, its
/// question asked first if it has one. `None` for a file, and for a link
/// covered or known for a scam, whose message is gone to.
pub fn open_link(app: &mut App, index: usize) -> Option<Task<Message>> {
    let url = {
        let ctx = app.ctx();
        let item = ctx.state.media_wall.as_ref()?.items.get(index)?;
        let link = item.link.as_ref()?;
        if cover(ctx, item, link).is_some() || !item.message.scam_links.is_empty() {
            return None;
        }
        // Its row reads as its title, which is its site's wording: it asks
        // first, unless that is the address itself or Discord's own.
        if link.title.trim().is_empty() {
            link.url.clone()
        } else {
            links::labelled(&link.title, &link.url)
        }
    };
    // One of Discord's own opens its place under the wall.
    if discord::discord_route(&url).is_some() {
        crate::media_wall::close(app);
    }
    let followed = crate::links::follow_link(app, &url, Point::ORIGIN);
    Some(Task::batch([followed, app.sync()]))
}

/// A link's row: its title or its address, its site, channel and day; a
/// click opens it, and the button beside goes to its message.
pub fn link_card<'a>(
    ctx: Ctx<'a>,
    item: &'a WallItem,
    link: &'a WallLink,
    index: usize,
    size: Size,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let shown = |words: &str| backcord_core::security::shown_name(words).into_owned();
    let covered = cover(ctx, item, link);
    let name = match covered {
        Some(line) => line.to_owned(),
        None if link.title.trim().is_empty() => shown(&link.url),
        None => shown(&link.title),
    };
    let mut detail = Vec::new();
    if covered.is_none() {
        detail.push(shown(&links::ascii_host(&link.url)));
    }
    let room = ctx.state.room(&item.room).filter(|room| !room.direct);
    detail.extend(room.map(|room| room.name.clone()));
    detail.push(t(backcord_core::clock::sent(
        item.message.timestamp,
        backcord_core::clock::now_ms() / 1000,
        ctx.layout.prefs.twelve_hour_clock,
        false,
    )));
    let mut detail = detail.join(" · ");
    let scams = &item.message.scam_links;
    if !scams.is_empty() {
        detail = t(format!(
            "Known scam link: {}. Don't open it or sign in there.",
            scams.join(", ")
        ));
    }
    let face = container(
        row![
            ctx.look.glyph(Icon::Link, 20, theme.secondary),
            column![
                elide(name.clone()).size(14).color(theme.text),
                elide(detail).size(12).color(theme.muted),
            ]
            .spacing(2)
            .width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([0, 12])
    .center_y(Length::Fill);
    let open = button(face)
        .padding(0)
        .width(Length::Fill)
        .height(size.height)
        .style(controls::lit_style(
            Some(theme.wash(0.04)),
            theme.wash(0.08),
            6.0,
        ))
        .on_press(Message::MediaWall(Event::Show(index)))
        .by_keys(name, theme.text);
    let jump = ctx.look.icon_button(
        Icon::MessageCircle,
        tr("Jump to message"),
        Message::MediaWall(Event::Jump(index)),
    );
    row![open, jump]
        .spacing(4)
        .width(size.width)
        .align_y(Alignment::Center)
        .into()
}
