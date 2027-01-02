//! The menus of places: a server's (from its name over the channels), a
//! channel's, a category's or a DM's (a right click on its row), built
//! from the core's `menu_choices`: Discord's wording, each row with its
//! icon, a line between groups, and Copy ID only with Developer Mode on.
//! Muting opens the times it mutes for (a click on the row itself
//! mutes until it's turned back on), notification settings their levels,
//! and a server's switches tick in place. The header's bell opens the open
//! channel's notification choices.

use backcord_core::{
    application::{
        Action, ChannelAsk, MUTE_TIMES, MenuChoice, PermissionsOf, network_id, network_link,
    },
    chat::{ChannelKind, MemberChange, Muting, NotificationChange, Notifications, NotifyLevel},
};
use iced::{Point, Task, widget::operation};

use crate::{
    app::{App, Message, NOBODY},
    controls::Check,
    menus::{Context, Menu, MenuAct, MenuRow},
    pictures::Icon,
};

/// Opens the menu of the place `id` at `at`: the server's header menu
/// when `header`.
pub fn open_place_menu(app: &mut App, id: &str, at: Point, header: bool) -> Task<Message> {
    let choices = place_choices(app, id, header);
    place_menu(app, id, at, header, choices)
}

/// What the menu of the place `id` offers, which the command palette lists
/// for the server and the conversation open.
pub fn place_choices(app: &App, id: &str, header: bool) -> Vec<MenuChoice> {
    let core = &app.client.app;
    // The Favorites' header opens their own menu.
    let mut choices = if header && id != backcord_core::application::FAVORITES {
        core.header_choices(id)
    } else {
        core.menu_choices(id)
    };
    // A Discord conversation's menu adds it to the Favorites, or takes it
    // out, after Mark as read, as Discord's does.
    if !header && let Some(choice) = core.state.favorite_choice(id) {
        let at = usize::from(choices.first() == Some(&MenuChoice::MarkRead));
        choices.insert(at, choice);
        if core.state.may_nickname_favorite(id) {
            choices.insert(at + 1, MenuChoice::FavoriteNickname);
        }
    }
    // A right click on a server in the list leaves Channels & Roles to its
    // header's dropdown and the row over its channels.
    if !header {
        choices.retain(|choice| *choice != MenuChoice::ChannelsRoles);
    }
    // View Icons: a server's menu, and its header's, show its icon and
    // its banner large.
    if app.layout.prefs.view_icons.unwrap_or(true)
        && (header || choices.contains(&MenuChoice::LeaveServer))
        && let Some(server) = core.state.servers.iter().find(|server| server.id == id)
    {
        let at_end = choices
            .iter()
            .position(|choice| matches!(choice, MenuChoice::CopyLink | MenuChoice::CopyId))
            .unwrap_or(choices.len());
        if server.banner.is_some() {
            choices.insert(at_end, MenuChoice::ViewBanner);
        }
        if server.icon.is_some() {
            choices.insert(at_end, MenuChoice::ViewIcon);
        }
    }
    // Server Pinner and Hide Servers: a server's menu, before View Icons
    // and copying.
    if !header && core.state.servers.iter().any(|server| server.id == id) {
        let prefs = &app.layout.prefs;
        let mut local = Vec::new();
        if prefs.server_pinner.unwrap_or(false) {
            local.push(if prefs.pinned_servers.iter().any(|one| one == id) {
                MenuChoice::UnpinServer
            } else {
                MenuChoice::PinServer
            });
        }
        if prefs.server_info.unwrap_or(false) {
            local.push(MenuChoice::ServerInfo);
        }
        if backcord_core::tweaks::Tweak::IconExport.on() {
            local.push(MenuChoice::CopyEmojiList);
        }
        if crate::settings::risky_on(prefs, crate::settings::Risky::ServerCopier) {
            local.push(MenuChoice::CopyServer);
        }
        if prefs.mute_all_servers.unwrap_or(false) {
            local.push(MenuChoice::MuteAllServers);
            local.push(MenuChoice::UnmuteAllServers);
        }
        if prefs.hide_servers.unwrap_or(false) {
            local.push(if prefs.hidden_servers.iter().any(|one| one == id) {
                MenuChoice::ShowServer
            } else {
                MenuChoice::HideServer
            });
        }
        let at_end = before_copying(&choices);
        choices.splice(at_end..at_end, local);
    }
    // Local Edits: a Discord server's, channel's or category's menu,
    // before View Icons and copying.
    if !header
        && crate::settings::localedit::edits_on(&app.layout.prefs)
        && crate::settings::localedit::target_of(&core.state, id).is_some()
    {
        let at_end = before_copying(&choices);
        choices.insert(at_end, MenuChoice::EditLocally);
    }
    // Bypass Do Not Disturb: a Discord server's, channel's or DM's box,
    // before View Icons and copying, while the plug-in is on.
    if !header && crate::settings::notify_menus(&app.layout.prefs).2 && bypassable(core, id) {
        let at_end = before_copying(&choices);
        choices.insert(at_end, MenuChoice::BypassDnd);
    }
    // Cancella tutto: a DM's and a server's menu, before View Icons and
    // copying; Stop while it's going on.
    if !header {
        let offered = if core.state.deleting_all(id).is_some() {
            Some(MenuChoice::StopDeleteAll)
        } else {
            core.state
                .may_delete_all(id)
                .then_some(MenuChoice::DeleteAll)
        };
        if let Some(choice) = offered {
            let at_end = before_copying(&choices);
            choices.insert(at_end, choice);
        }
    }
    // Permissions Viewer: this account's own in a server, a channel or a
    // category, after Cancella tutto, before View Icons and copying.
    if app.layout.prefs.permissions_viewer.unwrap_or(true) && core.offers_permissions(id) {
        let at_end = before_copying(&choices);
        choices.insert(at_end, MenuChoice::MyPermissions);
    }
    // Jump to Date, then Export Chat: a channel's, a DM's or a group's,
    // before View Icons and copying.
    if !header && core.state.may_jump_to_date(id) {
        let at_end = before_copying(&choices);
        choices.insert(at_end, MenuChoice::JumpToDate);
        choices.insert(at_end + 1, MenuChoice::JumpToFirst);
        // After Gallery, which looks through the messages loaded alone.
        if app.layout.prefs.media_wall.unwrap_or(false)
            && backcord_core::discord::parse_room(id).is_some()
        {
            choices.insert(at_end + 2, MenuChoice::MediaWall);
        }
        if app.layout.prefs.channel_gallery.unwrap_or(true) {
            choices.insert(at_end + 2, MenuChoice::Gallery);
        }
        if app.layout.prefs.auto_translate.unwrap_or(false) {
            choices.insert(
                at_end + 2,
                if app
                    .layout
                    .prefs
                    .auto_translate_rooms
                    .iter()
                    .any(|room| room == id)
                {
                    MenuChoice::AutoTranslateOff
                } else {
                    MenuChoice::AutoTranslateOn
                },
            );
        }
    }
    if !header
        && core.state.may_jump_to_date(id)
        && crate::settings::inbox_to_do_page::is_on(
            &app.layout.prefs,
            crate::settings::inbox_to_do_page::InboxToDo::ReadLater,
        )
    {
        let at_end = before_copying(&choices);
        choices.insert(
            at_end,
            if core.state.bookmarks.to_do.is_later(id) {
                MenuChoice::NotReadLater
            } else {
                MenuChoice::ReadLater
            },
        );
    }
    if !header && core.state.may_export_chat(id) {
        let at_end = before_copying(&choices);
        choices.insert(at_end, MenuChoice::ExportChat);
    }
    // Message Logger: a channel, DM or group on screen takes the deleted
    // messages it kept out of its chat, after Export Chat; greyed while
    // there are none.
    if !header
        && backcord_core::extras::message_logger()
        && core.state.shows_room(id)
        && core.state.may_export_chat(id)
    {
        let at_end = before_copying(&choices);
        choices.insert(at_end, MenuChoice::RemoveDeleted);
    }
    // Encrypted Messages: a Discord chat's password, after Export Chat.
    if !header && backcord_core::security::encrypted_messages() && core.state.may_export_chat(id) {
        let at_end = before_copying(&choices);
        choices.insert(at_end, MenuChoice::EncryptionPassword);
    }
    // A DM out of any folder may start one, after Pin.
    if !header
        && let Some(pin) = choices
            .iter()
            .position(|choice| matches!(choice, MenuChoice::Pin | MenuChoice::Unpin))
        && core.state.dm_folder_of(id).is_none()
    {
        choices.insert(pin + 1, MenuChoice::NewDmFolder);
    }
    choices
}

/// Where the rows that go before View Icons and copying go: before the
/// first of those, or at the end.
fn before_copying(choices: &[MenuChoice]) -> usize {
    choices
        .iter()
        .position(|choice| {
            matches!(
                choice,
                MenuChoice::ViewIcon
                    | MenuChoice::ViewBanner
                    | MenuChoice::CopyLink
                    | MenuChoice::CopyId
            )
        })
        .unwrap_or(choices.len())
}

/// Whether Bypass Do Not Disturb may list the place `id`: a Discord
/// server, or a Discord channel, DM or group with messages.
fn bypassable(core: &backcord_core::application::Application, id: &str) -> bool {
    let state = &core.state;
    state
        .servers
        .iter()
        .any(|server| server.id == id && server.discord)
        || state.may_export_chat(id)
}

/// The list Bypass Do Not Disturb keeps the place `id` in, and its id
/// there.
fn bypass_list(app: &App, id: &str) -> (crate::settings::People, String) {
    let server = app
        .client
        .state()
        .servers
        .iter()
        .any(|server| server.id == id);
    let people = if server {
        crate::settings::People::BypassServers
    } else {
        crate::settings::People::BypassChannels
    };
    (people, network_id(id).to_owned())
}

/// Server Info's card, where the server's menu was: a line for each fact,
/// which a click copies.
pub fn open_server_info(app: &mut App, server: String, at: Point) -> Task<Message> {
    use backcord_iced_kit::i18n::tr;
    let Some(info) = app.client.app.server_info(&server) else {
        return Task::none();
    };
    let created = chrono::DateTime::from_timestamp_millis(i64::try_from(info.created).unwrap_or(0))
        .map(|when| {
            when.with_timezone(&chrono::Local)
                .format("%d/%m/%Y %H:%M")
                .to_string()
        })
        .unwrap_or_default();
    let yes_no = |on: bool| if on { tr("Yes") } else { tr("No") };
    let mut facts: Vec<(&'static str, String)> = vec![("Created", created)];
    if let Some(owner) = &info.owner {
        facts.push(("Owner", owner.clone()));
    }
    if let Some(members) = info.members {
        facts.push(("Members", members.to_string()));
    }
    facts.extend([
        ("Text channels", info.text_channels.to_string()),
        ("Voice channels", info.voice_channels.to_string()),
        ("Categories", info.categories.to_string()),
        ("Roles", info.roles.to_string()),
        ("Verified or Partnered", yes_no(info.verified).to_owned()),
        ("Community", yes_no(info.community).to_owned()),
    ]);
    let mut rows = vec![MenuRow {
        disabled: true,
        ..MenuRow::plain(MenuAct::CopyWords, info.name.clone())
    }];
    rows.extend(
        facts
            .into_iter()
            .enumerate()
            .map(|(index, (name, value))| MenuRow {
                separated: index == 0,
                subtitle: Some(value.clone().into()),
                key: value,
                ..MenuRow::plain(MenuAct::CopyWords, tr(name))
            }),
    );
    if let Some(owner) = info.owner_id {
        rows.push(MenuRow {
            separated: true,
            key: owner,
            ..MenuRow::plain(MenuAct::CopyWords, tr("Copy Owner ID"))
        });
    }
    app.win.menu = Some(Menu::new(at, rows).width(crate::menus::FIELD_WIDTH));
    operation::focus(NOBODY)
}

/// A thread's header's More, beside its channel or in full view: its
/// menu without Mark as read.
pub fn open_thread_more(app: &mut App, room: &str, at: Point) -> Task<Message> {
    let choices = app.client.app.thread_more_choices(room);
    place_menu(app, room, at, false, choices)
}

fn place_menu(
    app: &mut App,
    id: &str,
    at: Point,
    header: bool,
    mut choices: Vec<MenuChoice>,
) -> Task<Message> {
    let core = &app.client.app;
    let state = &core.state;
    let server = state.servers.iter().any(|server| server.id == id);
    let category = !server && state.is_category(id);
    let voice = state.rooms.iter().any(|room| room.id == id && room.voice);
    // A DM with people in its call offers to join it rather than start one.
    let in_call = state
        .rooms
        .iter()
        .any(|room| room.id == id && !room.people.is_empty());
    // A conversation's and a server's menu starts with Mark as read,
    // greyed when there's nothing to read.
    let mut unread = true;
    if !header
        && !state.preview
        && (server || state.rooms.iter().any(|room| room.id == id))
        && !choices.contains(&MenuChoice::MarkRead)
    {
        choices.insert(0, MenuChoice::MarkRead);
        unread = false;
    }
    // A channel's or DM's menu opens it in a new tab first, as Discord's
    // does.
    if !header
        && !state.preview
        && state
            .rooms
            .iter()
            .any(|room| room.id == id && room.has_text())
    {
        choices.insert(0, MenuChoice::OpenInNewTab);
    }
    // Pop Out Chat: in a window of its own, after the tab.
    if !header
        && crate::chatwin::offers(app)
        && state
            .rooms
            .iter()
            .any(|room| room.id == id && room.has_text())
    {
        let at = usize::from(choices.first() == Some(&MenuChoice::OpenInNewTab));
        choices.insert(at, MenuChoice::OpenInNewWindow);
    }
    // Side by Side: beside the open conversation, after those.
    if !header && crate::split::offers(app, id) {
        let at = choices
            .iter()
            .take_while(|choice| {
                matches!(
                    choice,
                    MenuChoice::OpenInNewTab | MenuChoice::OpenInNewWindow
                )
            })
            .count();
        choices.insert(at, MenuChoice::OpenBeside);
    }
    // Double Call: after joining, the second account's join.
    if !header && voice && crate::call_tools::offers_double(app) {
        let at = choices
            .iter()
            .rposition(|choice| matches!(choice, MenuChoice::JoinVoice | MenuChoice::JoinQuietly))
            .map_or(choices.len(), |at| at + 1);
        choices.insert(at, MenuChoice::JoinWithSecondAccount);
    }
    let developer = app.layout.developer_mode;
    let twelve = app.layout.prefs.twelve_hour_clock;
    let server_notifications = if server {
        core.server_notifications(id)
    } else {
        None
    };
    // A channel's or category's own notification choices.
    let notify = (!server)
        .then(|| core.notifications(id))
        .flatten()
        .filter(|_| state.rooms.iter().any(|room| room.id == id && !room.direct) || category)
        .map(|settings| Notify {
            category,
            in_category: core.category_of(id).is_some(),
            thread: is_thread(state, id),
            settings,
        });
    let person = state
        .rooms
        .iter()
        .find(|room| room.id == id)
        .and_then(|room| room.person.as_deref());
    let bypassed = choices.contains(&MenuChoice::BypassDnd) && {
        let (people, id) = bypass_list(app, id);
        crate::settings::listed_person(&app.layout.prefs, people, &id)
    };
    let mut group = None;
    let mut rows: Vec<MenuRow> = choices
        .into_iter()
        .filter(|choice| developer || *choice != MenuChoice::CopyId)
        .map(|choice| {
            let label = match choice {
                MenuChoice::Invite if server => backcord_iced_kit::i18n::tr("Invite to server"),
                MenuChoice::CreateChannel if server => {
                    backcord_iced_kit::i18n::tr("Create channel")
                }
                MenuChoice::CreateChannel if voice => {
                    backcord_iced_kit::i18n::tr("Create voice channel")
                }
                MenuChoice::EditChannel if category => backcord_iced_kit::i18n::tr("Edit category"),
                MenuChoice::DeleteChannel if category => {
                    backcord_iced_kit::i18n::tr("Delete category")
                }
                MenuChoice::Call if in_call => backcord_iced_kit::i18n::tr("Join call"),
                choice => label(choice),
            };
            let starts = group_of(choice);
            let separated = group.replace(starts).is_some_and(|last| last != starts);
            let mut row = MenuRow {
                icon: Some(icon(choice)),
                danger: crate::person_menu::danger(choice),
                separated,
                disabled: (choice == MenuChoice::MarkRead && !unread)
                    || (choice == MenuChoice::RemoveDeleted && !state.shows_deleted(id)),
                ..MenuRow::plain(MenuAct::Place(choice), label)
            };
            match choice {
                MenuChoice::MuteServer => {
                    row.submenu =
                        mute_times(|muting| MenuAct::Notify(NotificationChange::Mute(muting)));
                    row.click = Some(MenuAct::Notify(NotificationChange::Mute(Muting::Always)));
                }
                MenuChoice::UnmuteServer => {
                    row.act = MenuAct::Notify(NotificationChange::Mute(Muting::Off));
                    row.subtitle = server_notifications
                        .and_then(|known| known.own.muted_until)
                        .map(|until| muted_until(until / 1000, twelve).into());
                }
                MenuChoice::ServerNotifications => {
                    if let Some(known) = server_notifications {
                        let own = known.own;
                        row.subtitle = Some(level_name(own.level.unwrap_or(own.inherited)).into());
                        row.submenu = server_levels(&known);
                        // A click opens the dialog with them all, as
                        // Discord's does.
                        row.click = Some(MenuAct::Place(MenuChoice::ServerNotifications));
                    }
                }
                MenuChoice::HideMuted => {
                    let hidden = server_notifications.is_some_and(|known| known.hide_muted);
                    row.act = MenuAct::Notify(NotificationChange::HideMuted(!hidden));
                    row.check = Check::Box(hidden);
                }
                MenuChoice::PrivacySettings => {
                    row.submenu = server_privacy(&state.discord_privacy, id);
                }
                MenuChoice::ShowAllChannels => {
                    row.act = MenuAct::ShowAll;
                    row.check = Check::Box(
                        server_notifications.is_some_and(|known| known.show_all == Some(true)),
                    );
                }
                MenuChoice::ChannelMute => {
                    if let Some(notify) = &notify {
                        row = MenuRow {
                            separated,
                            ..notify.mute_row(twelve)
                        };
                    }
                }
                MenuChoice::ChannelNotifications => {
                    if let Some(notify) = &notify {
                        let settings = notify.settings;
                        row.subtitle =
                            Some(level_name(settings.level.unwrap_or(settings.inherited)).into());
                        row.submenu = notify.levels();
                    }
                }
                // A DM's, about its person.
                MenuChoice::Mute
                | MenuChoice::InviteToServer
                | MenuChoice::AddToGroup
                | MenuChoice::Apps => {
                    crate::person_menu::submenu(core, &mut row, choice, person, Some(id), None);
                }
                MenuChoice::Unmute => row.act = MenuAct::MuteDm(Muting::Off),
                MenuChoice::BypassDnd => row.check = Check::Box(bypassed),
                MenuChoice::StopDeleteAll => {
                    row.subtitle = state.deleting_all(id).map(|going| {
                        backcord_iced_kit::i18n::tr("{count} deleted")
                            .replace("{count}", &going.deleted.to_string())
                            .into()
                    });
                }
                _ => {}
            }
            row
        })
        .collect();
    // Voice Chat Utilities: everyone in a voice channel at once.
    if voice && !header {
        rows.extend(crate::picks::here_row(&app.client.app, id));
        rows.extend(crate::picks::crowd_row(&app.client.app, id));
        rows.extend(crate::mod_tools::voice_rows(
            &app.layout.prefs,
            &app.client.app,
            id,
        ));
    }
    // Boost Counts and Mutual Server Members.
    if server && !header {
        rows.extend(crate::server_plugins::server_rows(
            &app.layout.prefs,
            &app.client.app,
            id,
        ));
    }
    // Colour Labels: a server's, a channel's or a DM's own colour.
    if !header && (server || state.rooms.iter().any(|room| room.id == id)) {
        rows.extend(crate::colour_labels::rows(&app.layout.prefs, id));
        rows.extend(crate::sound_extras::sound_rows(&app.layout.prefs, id));
        rows.extend(crate::alert_extras::server_rows(&app.layout.prefs, id));
        rows.extend(crate::place_tools::rows(&app.layout.prefs, id, server));
        if !server {
            rows.extend(crate::mute_topics::place_row(&app.layout.prefs, id));
        }
    }
    if server && !header {
        rows.push(crate::server_themes::row(app, id));
        rows.push(crate::server_wallpapers::row(app, id));
    }
    rows.extend(crate::own_order::menu_rows(app, id, server));
    // Channel Statistics, Conversation Summaries and Server Hub.
    if !header {
        rows.extend(crate::channel_extras::place_rows(app, id, server));
    }
    // Solo media and Solo testo: a chat's menu, and a thread's More.
    if !header && !server {
        rows.extend(crate::auto_purge::rows(app, id));
    }
    if rows.is_empty() {
        return Task::none();
    }
    let menu = Menu::new(at, rows).width(crate::menus::FIELD_WIDTH);
    // The header's dropdown stays whole; a row's menu folds its sections.
    let menu = match (header, server) {
        (true, _) => menu,
        (false, true) => menu.folding("server"),
        (false, false) => menu.folding("place"),
    };
    app.win.menu = Some(Menu {
        place: Some(id.to_owned()),
        header,
        ..menu
    });
    crate::menu_folds::refold(app);
    operation::focus(NOBODY)
}

/// The header's bell: the open channel's mute and levels, under the
/// button.
pub fn open_bell(app: &mut App, at: Point) -> Task<Message> {
    let core = &app.client.app;
    let Some(room) = core.state.selected.clone() else {
        return Task::none();
    };
    let Some(settings) = core.notifications(&room) else {
        return Task::none();
    };
    let notify = Notify {
        category: false,
        in_category: core.category_of(&room).is_some(),
        thread: is_thread(&core.state, &room),
        settings,
    };
    let mut rows = vec![notify.mute_row(app.layout.prefs.twelve_hour_clock)];
    let mut levels = notify.levels();
    if let Some(first) = levels.first_mut() {
        first.separated = true;
    }
    rows.extend(levels);
    app.win.menu = Some(Menu {
        place: Some(room),
        ..Menu::new(at, rows).width(crate::menus::FIELD_WIDTH)
    });
    operation::focus(NOBODY)
}

/// Mutes every Discord server for good, or unmutes them: those not so
/// already, one at a time, paced, so Discord takes every one.
fn mute_servers(app: &mut App, muting: Muting) {
    let servers = app.client.app.servers_to_mute(muting);
    app.client.begin_paced();
    for place in servers {
        app.client.dispatch(Action::ChangeNotifications {
            place,
            change: NotificationChange::Mute(muting),
        });
    }
    app.client.end_paced();
}

/// A place's menu row was chosen.
pub fn choose_place(app: &mut App, place: String, choice: MenuChoice) -> Task<Message> {
    let action = match choice {
        MenuChoice::OpenInNewTab => {
            return crate::tabs::update(app, crate::tabs::Event::OpenNew(place));
        }
        MenuChoice::OpenInNewWindow => return crate::chatwin::open(app, &place),
        MenuChoice::OpenBeside => return crate::split::open(app, &place),
        MenuChoice::MarkRead => Action::MarkRead(place),
        MenuChoice::JoinVoice => Action::JoinAndShow(place),
        MenuChoice::JoinQuietly => Action::JoinVoiceQuietly(place),
        MenuChoice::JoinWithSecondAccount => return crate::call_tools::double_join(app, place),
        MenuChoice::NotifyWhenFree | MenuChoice::JoinWhenFree => {
            Action::WaitForSpot(Some(backcord_core::application::SpotWait {
                room: place,
                join: choice == MenuChoice::JoinWhenFree,
            }))
        }
        MenuChoice::StopWaitingForSpot => Action::WaitForSpot(None),
        MenuChoice::OpenChat => Action::OpenChat(place),
        MenuChoice::Profile => Action::ShowDmProfile(place),
        MenuChoice::Call => Action::RequestJoinVoice(place),
        MenuChoice::Pin | MenuChoice::Unpin => Action::Pin {
            room: place,
            pinned: choice == MenuChoice::Pin,
        },
        MenuChoice::NewDmFolder
        | MenuChoice::RemoveFromDmFolder
        | MenuChoice::RenameDmFolder
        | MenuChoice::DeleteDmFolder => {
            return crate::sidebar::folders::choose(app, place, choice);
        }
        MenuChoice::AddToFavorites
        | MenuChoice::RemoveFromFavorites
        | MenuChoice::FavoriteNickname
        | MenuChoice::CreateFavoriteCategory
        | MenuChoice::RenameFavoriteCategory
        | MenuChoice::DeleteFavoriteCategory => {
            return crate::sidebar::favorites::choose(app, place, choice);
        }
        MenuChoice::CloseDm => Action::CloseDm(place),
        MenuChoice::LeaveGroup => Action::AskLeaveGroup(place),
        MenuChoice::EditGroup => Action::AskChannel(ChannelAsk::Group(place)),
        MenuChoice::DeleteAll => Action::AskDeleteAll(place),
        MenuChoice::StopDeleteAll => Action::StopDeleteAll(place),
        MenuChoice::ExportChat => Action::AskExportChat(place),
        MenuChoice::RemoveDeleted => Action::DismissDeleted(place),
        MenuChoice::EncryptionPassword => {
            return crate::secret_chat::update(app, crate::secret_chat::Event::Open(place));
        }
        MenuChoice::JumpToDate => return crate::search_popout::jump_to_date(app, place),
        MenuChoice::JumpToFirst => return crate::search_popout::jump_to_first(app, place),
        MenuChoice::EditServerProfile => Action::EditServerProfile(place),
        MenuChoice::ServerSettings => Action::OpenServerSettings(place),
        MenuChoice::ServerNotifications => Action::OpenNotificationSettings(place),
        MenuChoice::FolderColour => {
            return app.folder_colour_event(crate::folder_colour::Event::Open(place));
        }
        MenuChoice::CollapseAllCategories => {
            crate::sidebar::collapse_all(app, &place);
            return Task::none();
        }
        MenuChoice::CloseAllFolders => return crate::rail::close_all_folders(app),
        MenuChoice::ServerInfo => return open_server_info(app, place, Point::ORIGIN),
        MenuChoice::EditLocally => return crate::settings::localedit::open_edit(app, &place),
        MenuChoice::CopyServer => {
            return crate::settings::run_risky_job(
                app,
                crate::settings::RiskyJob::CopyServer(place),
            );
        }
        MenuChoice::Gallery => {
            let state = app.client.state();
            if state.selected.as_deref() != Some(place.as_str()) || !state.shows_text() {
                let voice = state
                    .rooms
                    .iter()
                    .any(|known| known.id == place && known.voice);
                app.client.dispatch(if voice {
                    Action::OpenChat(place.clone())
                } else {
                    Action::Open(place.clone())
                });
            }
            let sync = app.sync();
            return Task::batch([sync, app.gallery_event(crate::gallery::Event::Open)]);
        }
        // The conversation isn't opened, so it isn't read either.
        MenuChoice::ReadLater | MenuChoice::NotReadLater => {
            let later = choice == MenuChoice::ReadLater;
            return crate::inbox_to_do::update(app, crate::inbox_to_do::Event::Later(place, later));
        }
        MenuChoice::MediaWall => {
            return crate::media_wall::update(app, crate::media_wall::Event::Open(place));
        }
        MenuChoice::CopyEmojiList => {
            let sets = app.client.app.emoji_sets();
            let Some(set) = sets
                .iter()
                .find(|set| place == set.id || place.ends_with(set.id.as_str()))
            else {
                return Task::none();
            };
            let emoji: Vec<(String, String)> = set
                .emoji
                .iter()
                .map(|emoji| (emoji.text.clone(), emoji.picture.clone()))
                .collect();
            return iced::clipboard::write(backcord_core::tweaks::emoji_markdown(
                &set.server,
                &emoji,
            ));
        }
        MenuChoice::AutoTranslateOn | MenuChoice::AutoTranslateOff => {
            let rooms = &mut app.layout.prefs.auto_translate_rooms;
            rooms.retain(|room| *room != place);
            if choice == MenuChoice::AutoTranslateOn {
                rooms.push(place);
            }
            let kept = rooms.clone();
            crate::layout::store(app.client.root(), "auto_translate_rooms", kept);
            return app.sync();
        }
        MenuChoice::UnmuteAllServers => {
            mute_servers(app, Muting::Off);
            return app.sync();
        }
        MenuChoice::MuteAllServers => {
            let servers: Vec<String> = app
                .client
                .state()
                .servers
                .iter()
                .filter(|server| server.id.starts_with("discord:"))
                .map(|server| server.id.clone())
                .collect();
            for server in servers {
                app.client.dispatch(Action::MarkRead(server));
            }
            mute_servers(app, Muting::Always);
            return app.sync();
        }
        MenuChoice::HideServer | MenuChoice::ShowServer => {
            return crate::rail::hide_server(app, &place, choice == MenuChoice::HideServer);
        }
        MenuChoice::PinServer | MenuChoice::UnpinServer => {
            return crate::rail::pin_server(app, &place, choice == MenuChoice::PinServer);
        }
        MenuChoice::ChannelsRoles => Action::OpenMembership(place),
        MenuChoice::EditChannel => Action::OpenChannelSettings(place),
        MenuChoice::Invite => Action::OpenInvite(place),
        MenuChoice::PinChannel | MenuChoice::UnpinChannel => Action::PinChannel {
            room: place,
            pinned: choice == MenuChoice::PinChannel,
        },
        MenuChoice::AddToChannelList | MenuChoice::RemoveFromChannelList => Action::FollowChannel {
            room: place,
            follow: choice == MenuChoice::AddToChannelList,
        },
        // The channel's category goes, with every channel it lists.
        MenuChoice::UnfollowCategory => {
            let Some(category) = app.client.app.category_of(&place) else {
                return Task::none();
            };
            Action::FollowChannel {
                room: category,
                follow: false,
            }
        }
        MenuChoice::CreateChannel => Action::NewChannel {
            place,
            kind: ChannelKind::Text,
        },
        MenuChoice::CreateCategory => Action::NewChannel {
            place,
            kind: ChannelKind::Category,
        },
        MenuChoice::DuplicateChannel => Action::AskChannel(ChannelAsk::Duplicate(place)),
        MenuChoice::DeleteChannel => Action::AskChannel(ChannelAsk::Delete(place)),
        MenuChoice::SetChannelStatus => Action::AskChannel(ChannelAsk::Status(place)),
        MenuChoice::LeaveServer => Action::AskLeaveServer(place),
        MenuChoice::MyPermissions => Action::ShowPermissions(PermissionsOf::Mine(place)),
        MenuChoice::JoinThread | MenuChoice::LeaveThread => Action::JoinThread {
            room: place,
            join: choice == MenuChoice::JoinThread,
            // Discord's own word, whatever the language here.
            location: "Context Menu",
        },
        MenuChoice::CloseThread(_)
        | MenuChoice::OpenThread(_)
        | MenuChoice::LockThread(_)
        | MenuChoice::UnlockThread(_) => Action::ChangeThread {
            room: place,
            choice,
        },
        MenuChoice::BypassDnd => {
            let (people, id) = bypass_list(app, &place);
            let on = !crate::settings::listed_person(&app.layout.prefs, people, &id);
            crate::settings::mark_person(&mut crate::ctx::cx!(app), people, &id, on);
            return Task::none();
        }
        MenuChoice::CopyLink => return iced::clipboard::write(network_link(&place)),
        MenuChoice::CopyId => return iced::clipboard::write(network_id(&place).to_owned()),
        MenuChoice::ViewIcon => {
            let Some(url) = app
                .client
                .state()
                .servers
                .iter()
                .find(|server| server.id == place)
                .and_then(|server| server.icon.clone())
            else {
                return Task::none();
            };
            return app.icon_event(crate::icon_viewer::Event::Open {
                url,
                title: backcord_iced_kit::i18n::tr("Server icon").to_owned(),
            });
        }
        MenuChoice::ViewBanner => {
            let Some(url) = app
                .client
                .state()
                .servers
                .iter()
                .find(|server| server.id == place)
                .and_then(|server| server.banner.clone())
            else {
                return Task::none();
            };
            return app.icon_event(crate::icon_viewer::Event::Open {
                url,
                title: backcord_iced_kit::i18n::tr("Server banner").to_owned(),
            });
        }
        // The rest of a DM's are about its person, as their own menu.
        choice => {
            let person = app
                .client
                .state()
                .rooms
                .iter()
                .find(|room| room.id == place)
                .and_then(|room| room.person.clone());
            return match person {
                Some(user) => crate::person_menu::choose_person(
                    app,
                    user,
                    crate::person_menu::CONTEXT_MENU,
                    choice,
                    None,
                ),
                None => Task::none(),
            };
        }
    };
    app.client.dispatch(action);
    crate::person_menu::keep_pins(app);
    app.sync()
}

/// What a submenu's row, or a row that carries what it's about, does:
/// `ticked` is a checkbox's new state.
pub fn sub_act(
    app: &mut App,
    menu: &Context,
    row: &MenuRow,
    ticked: Option<bool>,
) -> Task<Message> {
    let core = &app.client.app;
    let state = &core.state;
    let place = menu.place.clone().unwrap_or_default();
    // A conversation's menu is about it and its person; someone's
    // about them and their DM.
    let listed = state.rooms.iter().find(|room| room.id == place);
    let (room, user) = match (&menu.voice, listed) {
        (Some((_, user)), _) => (None, Some(user.clone())),
        (None, Some(listed)) => (Some(place.clone()), listed.person.clone()),
        (None, None) => {
            let dm = state
                .rooms
                .iter()
                .find(|room| room.direct && room.person.as_deref() == Some(place.as_str()))
                .map(|room| room.id.clone());
            (dm, Some(place.clone()))
        }
    };
    // A member's choices act in the server of the channel they're in,
    // or of the settings listing them.
    let member_place = |user: &str| match &menu.voice {
        Some((room, _)) => Some(room.clone()),
        None => core
            .member_place(user)
            .map(str::to_owned)
            .or_else(|| state.selected.clone()),
    };
    let action = match row.act {
        MenuAct::Notify(change) => {
            // A switch says what it's turned to now.
            let change = match (change, ticked) {
                (NotificationChange::HideMuted(_), Some(on)) => NotificationChange::HideMuted(on),
                (NotificationChange::SuppressEveryone(_), Some(on)) => {
                    NotificationChange::SuppressEveryone(on)
                }
                (NotificationChange::SuppressRoles(_), Some(on)) => {
                    NotificationChange::SuppressRoles(on)
                }
                (NotificationChange::SuppressHighlights(_), Some(on)) => {
                    NotificationChange::SuppressHighlights(on)
                }
                (NotificationChange::MuteEvents(_), Some(on)) => NotificationChange::MuteEvents(on),
                (NotificationChange::MobilePush(_), Some(on)) => NotificationChange::MobilePush(on),
                (change, _) => change,
            };
            Some(Action::ChangeNotifications { place, change })
        }
        // A DM's own menu, or its person's.
        MenuAct::MuteDm(muting) => room.map(|room| Action::MuteDm { room, muting }),
        MenuAct::ServerPrivacy(which) => {
            use backcord_core::chat::PrivacyChange;
            let on = ticked.unwrap_or(true);
            let server = place;
            Some(Action::Privacy(match which {
                crate::menus::ServerPrivacy::Dms => PrivacyChange::DmsIn {
                    server,
                    allowed: on,
                },
                crate::menus::ServerPrivacy::Activity => {
                    PrivacyChange::ActivityIn { server, shared: on }
                }
                crate::menus::ServerPrivacy::Joining => PrivacyChange::JoiningIn {
                    server,
                    allowed: on,
                },
            }))
        }
        MenuAct::ShowAll => Some(Action::ShowAllChannels {
            server: place,
            show: ticked.unwrap_or(true),
        }),
        MenuAct::Role => user.as_deref().and_then(|user| {
            Some(Action::ChangeMember {
                place: member_place(user)?,
                user: user.to_owned(),
                change: MemberChange::Role {
                    role: row.key.clone(),
                    add: ticked.unwrap_or(true),
                },
            })
        }),
        MenuAct::InviteTo => user.map(|user| Action::InviteToServer {
            user,
            server: row.key.clone(),
        }),
        MenuAct::AddTo => user.map(|user| Action::AddToGroup {
            user,
            room: row.key.clone(),
        }),
        // On a message, by its item; on someone, by their id.
        MenuAct::App => menu
            .item
            .clone()
            .or(user)
            .map(|target| Action::RunAppCommand {
                command: row.key.clone(),
                target: Some(target),
            }),
        // This account moves by joining there.
        MenuAct::MoveTo => menu
            .voice
            .as_ref()
            .and_then(|(room, user)| core.move_to(room, user, &row.key)),
        _ => None,
    };
    match action {
        Some(action) => {
            app.client.dispatch(action);
            app.sync()
        }
        None => Task::none(),
    }
}

/// A Discord channel's or category's notification choices, which its
/// menu and the header's bell build alike.
struct Notify {
    category: bool,
    /// A channel listed under a category, whose default is the category's.
    in_category: bool,
    /// A thread, whose levels are its thread member's, with no default to
    /// choose: the one that applies is checked.
    thread: bool,
    settings: Notifications,
}

/// Whether a room, by its id, is a Discord thread.
fn is_thread(state: &backcord_core::application::AppState, id: &str) -> bool {
    state
        .rooms
        .iter()
        .any(|room| room.id == id && room.parent.is_some())
}

impl Notify {
    /// Mute for a time, in a submenu (a click on the row itself mutes
    /// until it's turned back on), or while muted, unmute, saying till
    /// when.
    fn mute_row(&self, twelve: bool) -> MenuRow {
        let muted = self.settings.muted;
        let label = match (muted, self.category, self.thread) {
            (false, true, _) => backcord_iced_kit::i18n::tr("Mute category"),
            (true, true, _) => backcord_iced_kit::i18n::tr("Unmute category"),
            (false, _, true) => backcord_iced_kit::i18n::tr("Mute thread"),
            (true, _, true) => backcord_iced_kit::i18n::tr("Unmute thread"),
            (false, ..) => backcord_iced_kit::i18n::tr("Mute channel"),
            (true, ..) => backcord_iced_kit::i18n::tr("Unmute channel"),
        };
        let mut row = MenuRow {
            icon: Some(if muted { Icon::Bell } else { Icon::BellOff }),
            subtitle: self
                .settings
                .muted_until
                .map(|until| muted_until(until / 1000, twelve).into()),
            ..MenuRow::plain(
                MenuAct::Notify(NotificationChange::Mute(Muting::Off)),
                label,
            )
        };
        if !muted {
            row.submenu = mute_times(|muting| MenuAct::Notify(NotificationChange::Mute(muting)));
            row.click = Some(MenuAct::Notify(NotificationChange::Mute(Muting::Always)));
        }
        row
    }

    /// The levels, the one chosen checked; following the category's or the
    /// server's says which that is.
    fn levels(&self) -> Vec<MenuRow> {
        let chosen = if self.thread {
            Some(self.settings.level.unwrap_or(self.settings.inherited))
        } else {
            self.settings.level
        };
        [
            None,
            Some(NotifyLevel::All),
            Some(NotifyLevel::Hybrid),
            Some(NotifyLevel::Mentions),
            Some(NotifyLevel::Nothing),
        ]
        .into_iter()
        // A thread has neither a default to follow nor "@mentions + Unreads".
        .filter(|level| !self.thread || level.is_some_and(|level| level != NotifyLevel::Hybrid))
        .map(|level| {
            let label = match level {
                None if self.in_category => backcord_iced_kit::i18n::tr("Use category default"),
                None => backcord_iced_kit::i18n::tr("Use server default"),
                Some(level) => level_name(level),
            };
            MenuRow {
                subtitle: level
                    .is_none()
                    .then(|| level_name(self.settings.inherited).into()),
                check: if chosen == level {
                    Check::Current
                } else {
                    Check::None
                },
                ..MenuRow::plain(MenuAct::Notify(NotificationChange::Level(level)), label)
            }
        })
        .collect()
    }
}

/// A server's Privacy Settings, as boxes to tick: its members' DMs,
/// whether it sees the activity, and whether its members can join it.
fn server_privacy(privacy: &backcord_core::chat::Privacy, server: &str) -> Vec<MenuRow> {
    let guild = backcord_core::discord::parse_server(server).unwrap_or(server);
    [
        (
            crate::menus::ServerPrivacy::Dms,
            backcord_iced_kit::i18n::tr("Direct Messages"),
            backcord_iced_kit::i18n::tr("Allow DMs from other members in this server"),
            privacy.dms_allowed_in(guild),
        ),
        (
            crate::menus::ServerPrivacy::Activity,
            backcord_iced_kit::i18n::tr("Activity Status"),
            backcord_iced_kit::i18n::tr("Share your activity status in this server"),
            privacy.activity_shared_in(guild),
        ),
        (
            crate::menus::ServerPrivacy::Joining,
            backcord_iced_kit::i18n::tr("Activity Joining"),
            backcord_iced_kit::i18n::tr("Allow members of this server to join your game"),
            privacy.joining_allowed_in(guild),
        ),
    ]
    .into_iter()
    .map(|(which, label, subtitle, on)| MenuRow {
        check: Check::Box(on),
        subtitle: Some(subtitle.into()),
        ..MenuRow::plain(MenuAct::ServerPrivacy(which), label)
    })
    .collect()
}

/// The levels a server's notification submenu offers, the one that
/// applies checked, then its switches.
fn server_levels(known: &backcord_core::chat::ServerNotifications) -> Vec<MenuRow> {
    let current = known.own.level.unwrap_or(known.own.inherited);
    let mut rows: Vec<MenuRow> = [
        NotifyLevel::All,
        NotifyLevel::Hybrid,
        NotifyLevel::Mentions,
        NotifyLevel::Nothing,
    ]
    .into_iter()
    .map(|level| MenuRow {
        check: if level == current {
            Check::Current
        } else {
            Check::None
        },
        ..MenuRow::plain(
            MenuAct::Notify(NotificationChange::Level(Some(level))),
            level_name(level),
        )
    })
    .collect();
    rows.push(MenuRow {
        separated: true,
        check: Check::Box(known.suppress_everyone),
        ..MenuRow::plain(
            MenuAct::Notify(NotificationChange::SuppressEveryone(
                !known.suppress_everyone,
            )),
            backcord_iced_kit::i18n::tr("Suppress @everyone and @here"),
        )
    });
    rows.push(MenuRow {
        check: Check::Box(known.suppress_roles),
        ..MenuRow::plain(
            MenuAct::Notify(NotificationChange::SuppressRoles(!known.suppress_roles)),
            backcord_iced_kit::i18n::tr("Suppress all role @mentions"),
        )
    });
    rows.extend(
        [
            (
                known.suppress_highlights,
                NotificationChange::SuppressHighlights(!known.suppress_highlights),
                "Suppress Highlights",
            ),
            (
                known.mute_events,
                NotificationChange::MuteEvents(!known.mute_events),
                "Mute New Events",
            ),
            (
                known.mobile_push,
                NotificationChange::MobilePush(!known.mobile_push),
                "Mobile Push Notifications",
            ),
        ]
        .map(|(on, change, label)| MenuRow {
            check: Check::Box(on),
            ..MenuRow::plain(MenuAct::Notify(change), backcord_iced_kit::i18n::tr(label))
        }),
    );
    rows
}

/// What a level is called, as Discord's client words it.
fn level_name(level: NotifyLevel) -> &'static str {
    match level {
        NotifyLevel::All => backcord_iced_kit::i18n::tr("All messages"),
        NotifyLevel::Hybrid => backcord_iced_kit::i18n::tr("@mentions + Unreads"),
        NotifyLevel::Mentions => backcord_iced_kit::i18n::tr("Only @mentions"),
        NotifyLevel::Nothing => backcord_iced_kit::i18n::tr("Nothing"),
    }
}

/// How long a mute lasts, as its submenu offers: each time, as `act` makes
/// it.
pub fn mute_times(act: fn(Muting) -> MenuAct) -> Vec<MenuRow> {
    MUTE_TIMES
        .into_iter()
        .map(|muting| {
            let label: String = match muting {
                Muting::Minutes(15) => backcord_iced_kit::i18n::tr("For 15 minutes").into(),
                Muting::Minutes(60) => backcord_iced_kit::i18n::tr("For 1 hour").into(),
                Muting::Minutes(minutes) if minutes % 60 == 0 => {
                    backcord_iced_kit::i18n::t(format!("For {} hours", minutes / 60))
                }
                Muting::Minutes(minutes) => {
                    backcord_iced_kit::i18n::t(format!("For {minutes} minutes"))
                }
                Muting::Always | Muting::Off => {
                    backcord_iced_kit::i18n::tr("Until I turn it back on").into()
                }
            };
            MenuRow::plain(act(muting), label)
        })
        .collect()
}

/// When a mute ends, as its Unmute row says it.
fn muted_until(seconds: u64, twelve_hour: bool) -> String {
    backcord_iced_kit::i18n::t(format!("Muted until {}", until(seconds, twelve_hour)))
}

/// When something happened, a Unix time, as the chat stamps its messages:
/// the time today, "Yesterday at" it, or the date and the time.
pub fn sent(seconds: u64, twelve_hour: bool) -> String {
    use backcord_core::clock;
    let now = clock::now_ms() / 1000;
    backcord_iced_kit::i18n::t(clock::sent(seconds, now, twelve_hour, false))
}

/// When something ends, a Unix time: the time today, or the day too. In
/// English: it goes in a sentence that's translated whole.
pub fn until(seconds: u64, twelve_hour: bool) -> String {
    use backcord_core::clock;
    let now = clock::now_ms() / 1000;
    let time = clock::time_on(seconds, twelve_hour);
    let on = clock::day(seconds);
    if on == clock::day(now) {
        time
    } else {
        format!("{on}, {time}")
    }
}

/// Which group a choice is in, for the lines drawn between them: what it
/// does; how this account stands with someone; notifications; copying and
/// the channel list; roles; moderation; a channel's management; deleting
/// or leaving.
pub fn group_of(choice: MenuChoice) -> u8 {
    match choice {
        MenuChoice::InviteToServer
        | MenuChoice::AddToGroup
        | MenuChoice::AddFriend
        | MenuChoice::AcceptFriend
        | MenuChoice::CancelFriendRequest
        | MenuChoice::Unfriend
        | MenuChoice::Ignore
        | MenuChoice::Unignore
        | MenuChoice::Block
        | MenuChoice::Unblock
        | MenuChoice::ReportUser => 1,
        MenuChoice::Mute
        | MenuChoice::Unmute
        | MenuChoice::ChannelMute
        | MenuChoice::ChannelNotifications
        | MenuChoice::MuteServer
        | MenuChoice::UnmuteServer
        | MenuChoice::ServerNotifications
        | MenuChoice::MuteAllServers
        | MenuChoice::UnmuteAllServers
        | MenuChoice::ShowAllChannels
        | MenuChoice::HideMuted => 2,
        MenuChoice::CopyLink
        | MenuChoice::CopyId
        | MenuChoice::ViewAvatar
        | MenuChoice::CopyProfileLink
        | MenuChoice::CopyAvatarLink
        | MenuChoice::CopyBannerLink
        | MenuChoice::CopyName
        | MenuChoice::CopyUsername
        | MenuChoice::CopyStatus
        | MenuChoice::CopyMention
        | MenuChoice::CopyStatusLink
        | MenuChoice::CopyProfileColors
        | MenuChoice::ViewIcon
        | MenuChoice::ViewBanner
        | MenuChoice::MyPermissions
        | MenuChoice::JoinThread
        | MenuChoice::LeaveThread
        | MenuChoice::Invite
        | MenuChoice::PinChannel
        | MenuChoice::UnpinChannel
        | MenuChoice::AddToChannelList
        | MenuChoice::RemoveFromChannelList
        | MenuChoice::UnfollowCategory
        | MenuChoice::SetChannelStatus => 3,
        MenuChoice::ServerInfo
        | MenuChoice::EditLocally
        | MenuChoice::CopyServer
        | MenuChoice::ServerNickname
        | MenuChoice::Roles
        | MenuChoice::Permissions
        | MenuChoice::ModView
        | MenuChoice::MoveTo
        | MenuChoice::ExportChat
        | MenuChoice::RemoveDeleted
        | MenuChoice::EncryptionPassword
        | MenuChoice::JumpToDate
        | MenuChoice::JumpToFirst
        | MenuChoice::AutoTranslateOn
        | MenuChoice::Gallery
        | MenuChoice::MediaWall
        | MenuChoice::ReadLater
        | MenuChoice::NotReadLater
        | MenuChoice::CopyEmojiList
        | MenuChoice::AutoTranslateOff => 4,
        MenuChoice::Apps => 10,
        MenuChoice::LocalMute
        | MenuChoice::SoundboardMute
        | MenuChoice::DisableVideo
        | MenuChoice::BypassEffects
        | MenuChoice::SelfMute
        | MenuChoice::SelfDeafen => 8,
        MenuChoice::ServerMute
        | MenuChoice::ServerDeafen
        | MenuChoice::Disconnect
        | MenuChoice::InviteToSpeak
        | MenuChoice::MoveToAudience
        | MenuChoice::Timeout
        | MenuChoice::RemoveTimeout
        | MenuChoice::Kick
        | MenuChoice::Ban => 5,
        MenuChoice::TransferOwnership => 9,
        MenuChoice::RemoveFromGroup | MenuChoice::MakeGroupOwner => 11,
        MenuChoice::ServerSettings
        | MenuChoice::PrivacySettings
        | MenuChoice::EditServerProfile
        | MenuChoice::CreateChannel
        | MenuChoice::CreateCategory
        | MenuChoice::EditChannel
        | MenuChoice::DuplicateChannel
        | MenuChoice::CreateFavoriteCategory
        | MenuChoice::RenameFavoriteCategory
        | MenuChoice::CloseThread(_)
        | MenuChoice::OpenThread(_)
        | MenuChoice::LockThread(_)
        | MenuChoice::UnlockThread(_) => 6,
        MenuChoice::DeleteChannel
        | MenuChoice::LeaveServer
        | MenuChoice::LeaveGroup
        | MenuChoice::EditGroup
        | MenuChoice::DeleteAll
        | MenuChoice::StopDeleteAll
        | MenuChoice::DeleteDmFolder
        | MenuChoice::DeleteFavoriteCategory => 7,
        MenuChoice::CollapseAllCategories | MenuChoice::CloseAllFolders => 12,
        MenuChoice::PinServer
        | MenuChoice::UnpinServer
        | MenuChoice::HideServer
        | MenuChoice::ShowServer => 13,
        _ => 0,
    }
}

/// A choice's icon, in every menu that offers it.
pub fn icon(choice: MenuChoice) -> Icon {
    use MenuChoice as C;
    match choice {
        C::OpenInNewTab => Icon::Link,
        C::OpenInNewWindow => Icon::Maximize,
        C::OpenBeside => Icon::Chat,
        C::MarkRead => Icon::Check,
        C::DeleteAll | C::StopDeleteAll => Icon::Trash,
        C::ExportChat => Icon::Download,
        C::RemoveDeleted => Icon::Trash,
        C::EncryptionPassword => Icon::Lock,
        C::JumpToDate => Icon::Calendar,
        C::JumpToFirst => Icon::ChevronUp,
        C::ServerInfo => Icon::CircleInfoFilled,
        C::EditLocally => Icon::Pencil,
        C::StatusAlerts => Icon::Bell,
        C::CopyServer => Icon::Copy,
        C::AutoTranslateOn | C::AutoTranslateOff => Icon::Globe,
        C::Gallery | C::MediaWall => Icon::Image,
        C::ReadLater | C::NotReadLater => Icon::ClipboardList,
        C::CopyEmojiList => Icon::SmilePlus,
        C::JoinVoice | C::Call | C::JoinWhenFree | C::JoinWithSecondAccount => Icon::Phone,
        C::NotifyWhenFree => Icon::Bell,
        C::StopWaitingForSpot => Icon::X,
        C::JoinQuietly => Icon::VolumeOff,
        C::OpenChat => Icon::ForumPost,
        C::Profile => Icon::User,
        C::Message => Icon::Dm,
        C::AddFriend | C::AcceptFriend | C::InviteToServer | C::Invite => Icon::UserPlus,
        C::AddToGroup => Icon::Users,
        C::CancelFriendRequest | C::CloseDm => Icon::X,
        C::Pin | C::PinChannel => Icon::Pin,
        C::Unpin | C::UnpinChannel => Icon::PinOff,
        C::NewDmFolder => Icon::FolderPlus,
        C::RemoveFromDmFolder => Icon::Folder,
        C::RenameDmFolder => Icon::Pencil,
        C::DeleteDmFolder => Icon::Trash,
        C::AddToFavorites => Icon::Star,
        C::RemoveFromFavorites => Icon::StarFilled,
        C::FavoriteNickname => Icon::Pencil,
        C::CreateFavoriteCategory => Icon::FolderPlus,
        C::RenameFavoriteCategory => Icon::Pencil,
        C::DeleteFavoriteCategory => Icon::Trash,
        C::AddNote => Icon::StickyNote,
        C::AddNickname | C::EditNickname | C::LocalName | C::MarkUser => Icon::UserPen,
        C::NameHistory => Icon::Clock,
        C::LeaveGroup | C::LeaveServer | C::LeaveThread => Icon::LogOut,
        C::EditGroup => Icon::Pencil,
        C::Apps => Icon::Slash,
        C::ServerSettings => Icon::Settings,
        C::PrivacySettings => Icon::Shield,
        C::ChannelsRoles => Icon::ListSearch,
        C::Unfriend => Icon::UserMinus,
        C::Ignore | C::Unignore | C::HideMuted | C::RemoveFromChannelList | C::UnfollowCategory => {
            Icon::EyeOff
        }
        C::ShowAllChannels | C::AddToChannelList => Icon::Eye,
        C::Block | C::Unblock => Icon::Ban,
        C::ReportUser => Icon::Flag,
        C::Mute | C::ChannelMute | C::MuteServer | C::MuteAllServers => Icon::BellOff,
        C::Unmute
        | C::ChannelNotifications
        | C::UnmuteServer
        | C::ServerNotifications
        | C::UnmuteAllServers => Icon::Bell,
        C::CopyLink => Icon::Copy,
        C::CopyId => Icon::Id,
        C::ViewAvatar | C::ViewIcon | C::ViewBanner => Icon::Image,
        C::CopyProfileLink | C::CopyAvatarLink | C::CopyBannerLink => Icon::Link,
        C::CopyName | C::CopyUsername | C::CopyStatus | C::CopyProfileColors => Icon::Copy,
        C::CopyMention => Icon::AtSign,
        C::CopyStatusLink => Icon::Link,
        C::LocalNote | C::LocalFlag | C::LocalLook(_) => Icon::Pencil,
        C::FollowVoice => Icon::Headphones,
        C::AlwaysNotify => Icon::Bell,
        C::SilencePings => Icon::BellOff,
        C::BypassDnd | C::VoiceAlert => Icon::Bell,
        C::Mention => Icon::AtSign,
        C::ServerNickname | C::EditChannel | C::EditServerProfile => Icon::Pencil,
        C::Roles | C::ModView => Icon::Shield,
        C::Permissions | C::MyPermissions => Icon::Lock,
        C::Timeout | C::RemoveTimeout => Icon::Clock,
        C::Kick => Icon::UserX,
        C::Ban => Icon::Gavel,
        C::TransferOwnership | C::MakeGroupOwner => Icon::Crown,
        C::RemoveFromGroup => Icon::UserX,
        C::LocalMute | C::SelfMute | C::ServerMute => Icon::MicOff,
        C::SoundboardMute => Icon::Soundboard,
        C::DisableVideo => Icon::VideoOff,
        C::BypassEffects => Icon::Volume,
        C::SelfDeafen | C::ServerDeafen => Icon::HeadphoneOff,
        C::MoveTo => Icon::Forward,
        C::Disconnect => Icon::PhoneOff,
        C::InviteToSpeak => Icon::Mic,
        C::MoveToAudience => Icon::Headphones,
        C::CreateChannel => Icon::CirclePlus,
        C::CreateCategory => Icon::FolderPlus,
        C::DuplicateChannel => Icon::CopyPlus,
        C::DeleteChannel => Icon::Trash,
        C::SetChannelStatus => Icon::Pencil,
        C::JoinThread | C::OpenThread(_) => Icon::Thread,
        C::CloseThread(_) => Icon::X,
        C::LockThread(_) | C::UnlockThread(_) => Icon::Lock,
        C::FolderColour => Icon::Folder,
        C::CollapseAllCategories | C::CloseAllFolders => Icon::ChevronUp,
        C::PinServer => Icon::Pin,
        C::UnpinServer => Icon::PinOff,
        C::HideServer => Icon::EyeOff,
        C::ShowServer => Icon::Eye,
    }
}

/// What a menu row says for a choice.
pub fn label(choice: MenuChoice) -> &'static str {
    match choice {
        MenuChoice::OpenInNewTab => backcord_iced_kit::i18n::tr("Open in New Tab"),
        MenuChoice::OpenInNewWindow => backcord_iced_kit::i18n::tr("Open in New Window"),
        MenuChoice::OpenBeside => backcord_iced_kit::i18n::tr("Open beside"),
        MenuChoice::MarkRead => backcord_iced_kit::i18n::tr("Mark as read"),
        MenuChoice::JoinVoice => backcord_iced_kit::i18n::tr("Join voice"),
        MenuChoice::JoinQuietly => backcord_iced_kit::i18n::tr("Join Without Entrance Sound"),
        MenuChoice::JoinWithSecondAccount => {
            backcord_iced_kit::i18n::tr("Join with Second Account")
        }
        MenuChoice::NotifyWhenFree => backcord_iced_kit::i18n::tr("Notify me when a spot frees up"),
        MenuChoice::JoinWhenFree => backcord_iced_kit::i18n::tr("Join as soon as there is room"),
        MenuChoice::StopWaitingForSpot => backcord_iced_kit::i18n::tr("Stop waiting for a spot"),
        MenuChoice::OpenChat => backcord_iced_kit::i18n::tr("Open chat"),
        MenuChoice::Profile => backcord_iced_kit::i18n::tr("Profile"),
        MenuChoice::Message => backcord_iced_kit::i18n::tr("Message"),
        MenuChoice::AddFriend => backcord_iced_kit::i18n::tr("Add friend"),
        MenuChoice::AcceptFriend => backcord_iced_kit::i18n::tr("Accept friend request"),
        MenuChoice::CancelFriendRequest => backcord_iced_kit::i18n::tr("Cancel friend request"),
        MenuChoice::Pin => backcord_iced_kit::i18n::tr("Pin"),
        MenuChoice::Unpin => backcord_iced_kit::i18n::tr("Unpin"),
        MenuChoice::NewDmFolder => backcord_iced_kit::i18n::tr("New folder"),
        MenuChoice::RemoveFromDmFolder => backcord_iced_kit::i18n::tr("Remove from folder"),
        MenuChoice::RenameDmFolder => backcord_iced_kit::i18n::tr("Rename folder"),
        MenuChoice::DeleteDmFolder => backcord_iced_kit::i18n::tr("Delete folder"),
        MenuChoice::AddToFavorites => backcord_iced_kit::i18n::tr("Add to Favorites"),
        MenuChoice::RemoveFromFavorites => backcord_iced_kit::i18n::tr("Remove from Favorites"),
        MenuChoice::FavoriteNickname => backcord_iced_kit::i18n::tr("Change nickname"),
        MenuChoice::CreateFavoriteCategory => backcord_iced_kit::i18n::tr("Create Category"),
        MenuChoice::RenameFavoriteCategory => backcord_iced_kit::i18n::tr("Rename Category"),
        MenuChoice::DeleteFavoriteCategory => backcord_iced_kit::i18n::tr("Delete Category"),
        MenuChoice::Call => backcord_iced_kit::i18n::tr("Start call"),
        MenuChoice::AddNote => backcord_iced_kit::i18n::tr("Add note"),
        MenuChoice::AddNickname => backcord_iced_kit::i18n::tr("Add friend nickname"),
        MenuChoice::EditNickname => backcord_iced_kit::i18n::tr("Change friend nickname"),
        MenuChoice::LocalName => backcord_iced_kit::i18n::tr("Local nickname"),
        MenuChoice::MarkUser => backcord_iced_kit::i18n::tr("Mark user"),
        MenuChoice::NameHistory => backcord_iced_kit::i18n::tr("Name history"),
        MenuChoice::StatusAlerts => backcord_iced_kit::i18n::tr("Status alerts…"),
        MenuChoice::EditLocally => backcord_iced_kit::i18n::tr("Edit locally…"),
        MenuChoice::CloseDm => backcord_iced_kit::i18n::tr("Close DM"),
        MenuChoice::LeaveGroup => backcord_iced_kit::i18n::tr("Leave group"),
        MenuChoice::EditGroup => backcord_iced_kit::i18n::tr("Edit Group"),
        MenuChoice::DeleteAll => backcord_iced_kit::i18n::tr("Delete all"),
        MenuChoice::StopDeleteAll => backcord_iced_kit::i18n::tr("Stop deleting"),
        MenuChoice::ExportChat => backcord_iced_kit::i18n::tr("Export chat…"),
        MenuChoice::RemoveDeleted => backcord_iced_kit::i18n::tr("Remove deleted messages"),
        MenuChoice::EncryptionPassword => backcord_iced_kit::i18n::tr("Encryption Password…"),
        MenuChoice::JumpToDate => backcord_iced_kit::i18n::tr("Jump to Date"),
        MenuChoice::JumpToFirst => backcord_iced_kit::i18n::tr("Jump to First Message"),
        MenuChoice::InviteToServer => backcord_iced_kit::i18n::tr("Invite to server"),
        MenuChoice::AddToGroup => backcord_iced_kit::i18n::tr("Add to group"),
        MenuChoice::Apps => backcord_iced_kit::i18n::tr("Apps"),
        MenuChoice::Unfriend => backcord_iced_kit::i18n::tr("Remove friend"),
        MenuChoice::Ignore => backcord_iced_kit::i18n::tr("Ignore"),
        MenuChoice::Unignore => backcord_iced_kit::i18n::tr("Stop ignoring"),
        MenuChoice::Block => backcord_iced_kit::i18n::tr("Block"),
        MenuChoice::Unblock => backcord_iced_kit::i18n::tr("Unblock"),
        MenuChoice::ReportUser => backcord_iced_kit::i18n::tr("Report User"),
        MenuChoice::Mute => backcord_iced_kit::i18n::tr("Mute"),
        MenuChoice::Unmute => backcord_iced_kit::i18n::tr("Unmute"),
        MenuChoice::CopyLink => backcord_iced_kit::i18n::tr("Copy link"),
        MenuChoice::CopyId => backcord_iced_kit::i18n::tr("Copy ID"),
        MenuChoice::ViewAvatar => backcord_iced_kit::i18n::tr("View Avatar"),
        MenuChoice::CopyProfileLink => backcord_iced_kit::i18n::tr("Copy Profile Link"),
        MenuChoice::CopyAvatarLink => backcord_iced_kit::i18n::tr("Copy Avatar Image Link"),
        MenuChoice::CopyName => backcord_iced_kit::i18n::tr("Copy Name"),
        MenuChoice::CopyUsername => backcord_iced_kit::i18n::tr("Copy Username"),
        MenuChoice::CopyStatus => backcord_iced_kit::i18n::tr("Copy Status"),
        MenuChoice::CopyMention => backcord_iced_kit::i18n::tr("Copy Mention"),
        MenuChoice::CopyStatusLink => backcord_iced_kit::i18n::tr("Copy Status Link"),
        MenuChoice::CopyProfileColors => backcord_iced_kit::i18n::tr("Copy Profile Colors"),
        MenuChoice::LocalNote => backcord_iced_kit::i18n::tr("Local note"),
        MenuChoice::LocalFlag => backcord_iced_kit::i18n::tr("Local label"),
        MenuChoice::LocalLook(look) => crate::people_plus::menu_label(look),
        MenuChoice::CopyBannerLink => backcord_iced_kit::i18n::tr("Copy Banner Image Link"),
        MenuChoice::FollowVoice => backcord_iced_kit::i18n::tr("Follow"),
        MenuChoice::AlwaysNotify => backcord_iced_kit::i18n::tr("Notify When They Write"),
        MenuChoice::SilencePings => backcord_iced_kit::i18n::tr("Silence Pings"),
        MenuChoice::BypassDnd => backcord_iced_kit::i18n::tr("Notify in Do Not Disturb"),
        MenuChoice::VoiceAlert => backcord_iced_kit::i18n::tr("Notify When in Voice"),
        MenuChoice::ViewIcon => backcord_iced_kit::i18n::tr("View Icon"),
        MenuChoice::ViewBanner => backcord_iced_kit::i18n::tr("View Banner"),
        MenuChoice::Mention => backcord_iced_kit::i18n::tr("Mention"),
        MenuChoice::ServerNickname => backcord_iced_kit::i18n::tr("Change nickname"),
        MenuChoice::Roles => backcord_iced_kit::i18n::tr("Roles"),
        MenuChoice::Permissions => backcord_iced_kit::i18n::tr("Permissions"),
        MenuChoice::ModView => backcord_iced_kit::i18n::tr("Open in Mod View"),
        MenuChoice::MyPermissions => backcord_iced_kit::i18n::tr("My Permissions"),
        MenuChoice::RemoveTimeout => backcord_iced_kit::i18n::tr("Remove timeout"),
        MenuChoice::Timeout => backcord_iced_kit::i18n::tr("Time out"),
        MenuChoice::Kick => backcord_iced_kit::i18n::tr("Kick"),
        MenuChoice::Ban => backcord_iced_kit::i18n::tr("Ban"),
        MenuChoice::TransferOwnership => backcord_iced_kit::i18n::tr("Transfer Ownership"),
        MenuChoice::RemoveFromGroup => backcord_iced_kit::i18n::tr("Remove From Group"),
        MenuChoice::MakeGroupOwner => backcord_iced_kit::i18n::tr("Make Group Owner"),
        MenuChoice::LocalMute | MenuChoice::SelfMute => backcord_iced_kit::i18n::tr("Mute"),
        MenuChoice::SoundboardMute => backcord_iced_kit::i18n::tr("Mute Soundboard"),
        MenuChoice::DisableVideo => backcord_iced_kit::i18n::tr("Disable Video"),
        MenuChoice::BypassEffects => backcord_iced_kit::i18n::tr("Bypass Effects"),
        MenuChoice::SelfDeafen => backcord_iced_kit::i18n::tr("Deafen"),
        MenuChoice::MoveTo => backcord_iced_kit::i18n::tr("Move to"),
        MenuChoice::ServerMute => backcord_iced_kit::i18n::tr("Server mute"),
        MenuChoice::ServerDeafen => backcord_iced_kit::i18n::tr("Server deafen"),
        MenuChoice::Disconnect => backcord_iced_kit::i18n::tr("Disconnect"),
        MenuChoice::InviteToSpeak => backcord_iced_kit::i18n::tr("Invite to Speak"),
        MenuChoice::MoveToAudience => backcord_iced_kit::i18n::tr("Move to Audience"),
        MenuChoice::ChannelMute => backcord_iced_kit::i18n::tr("Mute"),
        MenuChoice::ChannelNotifications => backcord_iced_kit::i18n::tr("Notification settings"),
        MenuChoice::MuteServer => backcord_iced_kit::i18n::tr("Mute server"),
        MenuChoice::MuteAllServers => backcord_iced_kit::i18n::tr("Mute all servers"),
        MenuChoice::UnmuteAllServers => backcord_iced_kit::i18n::tr("Unmute all servers"),
        MenuChoice::ServerInfo => backcord_iced_kit::i18n::tr("Server Info"),
        MenuChoice::CopyServer => backcord_iced_kit::i18n::tr("Copy Server"),
        MenuChoice::AutoTranslateOn => backcord_iced_kit::i18n::tr("Turn On Auto Translate"),
        MenuChoice::Gallery => backcord_iced_kit::i18n::tr("Gallery"),
        MenuChoice::MediaWall => backcord_iced_kit::i18n::tr("Media Wall"),
        MenuChoice::ReadLater => backcord_iced_kit::i18n::tr("Read later"),
        MenuChoice::NotReadLater => backcord_iced_kit::i18n::tr("Remove from Read later"),
        MenuChoice::CopyEmojiList => backcord_iced_kit::i18n::tr("Copy Emoji List"),
        MenuChoice::AutoTranslateOff => backcord_iced_kit::i18n::tr("Turn Off Auto Translate"),
        MenuChoice::UnmuteServer => backcord_iced_kit::i18n::tr("Unmute server"),
        MenuChoice::ServerNotifications => backcord_iced_kit::i18n::tr("Notification settings"),
        MenuChoice::ShowAllChannels => backcord_iced_kit::i18n::tr("Show all channels"),
        MenuChoice::HideMuted => backcord_iced_kit::i18n::tr("Hide muted channels"),
        MenuChoice::Invite => backcord_iced_kit::i18n::tr("Invite to channel"),
        MenuChoice::PinChannel => backcord_iced_kit::i18n::tr("Pin channel to top"),
        MenuChoice::UnpinChannel => backcord_iced_kit::i18n::tr("Unpin channel"),
        MenuChoice::AddToChannelList => backcord_iced_kit::i18n::tr("Add to channel list"),
        MenuChoice::RemoveFromChannelList => {
            backcord_iced_kit::i18n::tr("Remove from channel list")
        }
        MenuChoice::UnfollowCategory => backcord_iced_kit::i18n::tr("Unfollow channel category"),
        MenuChoice::CreateChannel => backcord_iced_kit::i18n::tr("Create text channel"),
        MenuChoice::CreateCategory => backcord_iced_kit::i18n::tr("Create category"),
        MenuChoice::EditChannel => backcord_iced_kit::i18n::tr("Edit channel"),
        MenuChoice::DuplicateChannel => backcord_iced_kit::i18n::tr("Duplicate channel"),
        MenuChoice::DeleteChannel => backcord_iced_kit::i18n::tr("Delete channel"),
        MenuChoice::SetChannelStatus => backcord_iced_kit::i18n::tr("Set channel status"),
        MenuChoice::LeaveServer => backcord_iced_kit::i18n::tr("Leave server"),
        MenuChoice::JoinThread => backcord_iced_kit::i18n::tr("Join thread"),
        MenuChoice::LeaveThread => backcord_iced_kit::i18n::tr("Leave thread"),
        MenuChoice::CloseThread(false) => backcord_iced_kit::i18n::tr("Close Thread"),
        MenuChoice::CloseThread(true) => backcord_iced_kit::i18n::tr("Close Post"),
        MenuChoice::OpenThread(false) => backcord_iced_kit::i18n::tr("Open Thread"),
        MenuChoice::OpenThread(true) => backcord_iced_kit::i18n::tr("Open Post"),
        MenuChoice::LockThread(false) => backcord_iced_kit::i18n::tr("Lock Thread"),
        MenuChoice::LockThread(true) => backcord_iced_kit::i18n::tr("Lock Post"),
        MenuChoice::UnlockThread(false) => backcord_iced_kit::i18n::tr("Unlock Thread"),
        MenuChoice::UnlockThread(true) => backcord_iced_kit::i18n::tr("Unlock post"),
        MenuChoice::EditServerProfile => backcord_iced_kit::i18n::tr("Edit server profile"),
        MenuChoice::ServerSettings => backcord_iced_kit::i18n::tr("Server settings"),
        MenuChoice::PrivacySettings => backcord_iced_kit::i18n::tr("Privacy Settings"),
        MenuChoice::ChannelsRoles => backcord_iced_kit::i18n::tr("Channels & Roles"),
        MenuChoice::FolderColour => backcord_iced_kit::i18n::tr("Folder colour"),
        MenuChoice::CollapseAllCategories => backcord_iced_kit::i18n::tr("Collapse All Categories"),
        MenuChoice::CloseAllFolders => backcord_iced_kit::i18n::tr("Close All Folders"),
        MenuChoice::PinServer => backcord_iced_kit::i18n::tr("Pin to Top"),
        MenuChoice::UnpinServer => backcord_iced_kit::i18n::tr("Unpin from Top"),
        MenuChoice::HideServer => backcord_iced_kit::i18n::tr("Hide Server"),
        MenuChoice::ShowServer => backcord_iced_kit::i18n::tr("Show Server"),
    }
}
