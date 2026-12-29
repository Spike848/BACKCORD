//! The moderation plug-ins, each off unless turned on in Settings →
//! Plugins: Voice Chat Utilities (a voice channel's menu disconnects, mutes,
//! unmutes or moves everyone in it), Punishment Commands (someone's menu
//! writes a moderation bot's command about them in the composer, to send
//! or not), Fast Delete Channels (a trash can on a channel's row, which
//! asks first), Better Ban Reasons (your own reasons in the ban dialog) and
//! Staff Scanner (staff marked in voice lists, and told of as they join
//! your voice channel). Each acts only on the user's click, but Staff
//! Scanner's notice, which only shows here.

use backcord_core::{
    application::{Action, Application},
    chat::{MemberChange, Permission, VoicePerson},
};
use iced::Task;

use crate::{
    app::{App, Message},
    layout::Prefs,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
};

fn on(flag: Option<bool>) -> bool {
    flag.unwrap_or(false)
}

/// What Voice Chat Utilities does to everyone in a voice channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceAll {
    Disconnect,
    Mute,
    Unmute,
    /// Moved into the voice channel this account is in.
    MoveHere,
}

/// The most people one of its rows acts on at once; moving them all has no
/// such end.
pub const MOST_PEOPLE: usize = 99;

/// The ids of the people in voice channel `room` that are `wanted`, this
/// account left out, at most `most`.
pub(crate) fn people_in(
    core: &Application,
    room: &str,
    most: usize,
    wanted: impl Fn(&VoicePerson) -> bool,
) -> Vec<String> {
    let me = core.state.discord_user.as_deref().unwrap_or_default();
    core.state
        .rooms
        .iter()
        .find(|found| found.id == room && found.voice)
        .map(|found| {
            found
                .people
                .iter()
                .filter(|person| person.id != me && wanted(person))
                .take(most)
                .map(|person| person.id.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// Voice Chat Utilities' rows for voice channel `room`'s menu, as this account
/// may: none while it's off or nobody else is there.
pub fn voice_rows(prefs: &Prefs, core: &Application, room: &str) -> Vec<MenuRow> {
    if !on(prefs.voice_chat_utilities) || people_in(core, room, 1, |_| true).is_empty() {
        return Vec::new();
    }
    let tr = backcord_iced_kit::i18n::tr;
    let mut rows = Vec::new();
    let mut add = |which: VoiceAll, label: &'static str, icon: Icon, danger: bool| {
        rows.push(MenuRow {
            separated: rows.is_empty(),
            danger,
            ..MenuRow::new(MenuAct::VoiceAll(which), tr(label), icon).key(room)
        });
    };
    if core.may(room, Permission::MoveMembers) {
        add(VoiceAll::Disconnect, "Disconnect All", Icon::PhoneOff, true);
    }
    if core.may(room, Permission::MuteMembers) {
        add(VoiceAll::Mute, "Server Mute All", Icon::MicOff, false);
        add(VoiceAll::Unmute, "Server Unmute All", Icon::Mic, false);
    }
    let here = core.state.voice.room.as_deref();
    // Discord moves members only within a server.
    let server = |room| backcord_core::discord::parse_room(room).map(|(guild, _)| guild);
    if core.may(room, Permission::MoveMembers)
        && here.is_some_and(|here| here != room && server(here) == server(room))
    {
        add(
            VoiceAll::MoveHere,
            "Move All to My Channel",
            Icon::Volume,
            false,
        );
    }
    rows
}

/// The changes one of Voice Chat Utilities' rows makes, one per person it
/// changes: someone already muted, or not, takes no request, and no place
/// among the [`MOST_PEOPLE`], so another click reaches the rest of a crowd.
pub fn voice_changes(core: &Application, which: VoiceAll, room: &str) -> Vec<Action> {
    let here = core.state.voice.room.clone();
    let wanted = |person: &VoicePerson| match which {
        VoiceAll::Mute => !person.server_muted,
        VoiceAll::Unmute => person.server_muted,
        VoiceAll::Disconnect | VoiceAll::MoveHere => true,
    };
    let most = match which {
        VoiceAll::MoveHere => usize::MAX,
        _ => MOST_PEOPLE,
    };
    people_in(core, room, most, wanted)
        .into_iter()
        .filter_map(|user| {
            let change = match which {
                VoiceAll::Disconnect => MemberChange::Move(None),
                VoiceAll::Mute => MemberChange::ServerMute(true),
                VoiceAll::Unmute => MemberChange::ServerMute(false),
                VoiceAll::MoveHere => MemberChange::Move(Some(here.clone()?)),
            };
            Some(Action::ChangeMember {
                place: room.to_owned(),
                user,
                change,
            })
        })
        .collect()
}

/// One of Voice Chat Utilities' rows was chosen.
pub fn voice_all(app: &mut App, which: VoiceAll, room: &str) -> Task<Message> {
    let core = &app.client.app;
    if which == VoiceAll::MoveHere
        && let Some(here) = core.state.voice.room.clone()
    {
        // However many they are, as people dragged go.
        let people: Vec<_> = people_in(core, room, usize::MAX, |_| true)
            .into_iter()
            .map(|user| backcord_core::application::Picked {
                place: room.to_owned(),
                user,
            })
            .collect();
        if !crate::crowd::asks(app, &people, &here, crate::crowd::Then::Nothing) {
            crate::picks::send(app, &people, &here);
        }
        return app.sync();
    }
    // One at a time, paced, so Discord takes every one.
    app.client.begin_paced();
    for action in voice_changes(&app.client.app, which, room) {
        app.client.dispatch(action);
    }
    app.client.end_paced();
    app.sync()
}

/// What Punishment Commands writes unless a prefix is chosen.
pub const PREFIX: &str = "!";

/// Punishment Commands' commands about `user` (a Discord id): their label,
/// and what goes in the composer.
pub fn bot_commands(prefix: &str, user: &str) -> Vec<(&'static str, String)> {
    let prefix = if prefix.trim().is_empty() {
        PREFIX
    } else {
        prefix.trim()
    };
    [
        ("Warn", "warn"),
        ("Mute", "mute"),
        ("Kick", "kick"),
        ("Ban", "ban"),
    ]
    .into_iter()
    .map(|(label, word)| (label, format!("{prefix}{word} <@{user}> ")))
    .collect()
}

/// Punishment Commands' row for `user`'s menu, its commands in a submenu,
/// in a server's channel.
pub fn bot_command_row(prefs: &Prefs, core: &Application, user: &str) -> Option<MenuRow> {
    let selected = core.state.selected.as_deref()?;
    let in_server = backcord_core::discord::parse_room(selected)
        .is_some_and(|(guild, _)| guild != backcord_core::discord::DM_GUILD);
    if !on(prefs.punishment_commands) || !in_server || !user.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let prefix = prefs.punish_prefix.as_deref().unwrap_or(PREFIX);
    let submenu = bot_commands(prefix, user)
        .into_iter()
        .map(|(label, command)| {
            MenuRow::plain(MenuAct::BotCommand, backcord_iced_kit::i18n::tr(label)).key(command)
        })
        .collect();
    Some(MenuRow {
        separated: true,
        submenu,
        ..MenuRow::new(
            MenuAct::BotCommand,
            backcord_iced_kit::i18n::tr("Bot Commands"),
            Icon::Ban,
        )
    })
}

/// A bot command chosen: it's written in the composer before what's there,
/// which can be its reason, to send with Enter. With an app's command half
/// written it's asked first, as Use Command is: it went in its option.
pub fn write_command(app: &mut App, command: &str) -> Task<Message> {
    if command.is_empty() || app.client.state().selected.is_none() {
        return Task::none();
    }
    if app.client.state().command_draft().is_some() {
        app.client.dispatch(Action::AskAboutMessage {
            item: String::new(),
            ask: backcord_core::application::MessageAsk::BotCommand(command.to_owned()),
        });
        return app.sync();
    }
    // The caret is a place in bytes, as every caller of `replace_text` gives.
    let caret = command.len();
    let written = format!("{command}{}", app.client.state().draft());
    crate::composer::replace_text(app, crate::composer::Writing::Draft, written, caret);
    Task::batch([app.sync(), crate::composer::refocus(app)])
}

/// Better Ban Reasons' own reasons, as written: separated by semicolons.
pub fn ban_reasons(prefs: &Prefs) -> Vec<String> {
    if !on(prefs.better_ban_reasons) {
        return Vec::new();
    }
    prefs
        .ban_reasons
        .as_deref()
        .unwrap_or_default()
        .split(';')
        .map(str::trim)
        .filter(|reason| !reason.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether Fast Delete Channels' trash shows on channel `room`'s row: it's on
/// and this account may delete it.
pub fn fast_delete(prefs: &Prefs, core: &Application, room: &str) -> bool {
    on(prefs.fast_delete_channels)
        && core
            .menu_choices(room)
            .contains(&backcord_core::application::MenuChoice::DeleteChannel)
}

/// Staff Scanner's watch over the voice channel this account is in.
#[derive(Default)]
pub struct Scanner {
    room: Option<String>,
    seen: Vec<String>,
    /// The rooms it last looked in: nobody joins while they stay the same.
    looked: Option<crate::lists_seen::RoomsKey>,
}

/// Staff Scanner: someone the server makes staff joining the voice
/// channel this account is in is told of in a notice, with a chime. Those
/// already there as it joins aren't.
pub fn scan(app: &mut App) {
    if !on(app.layout.prefs.staff_scanner) {
        app.scanner = Scanner::default();
        return;
    }
    let core = &app.client.app;
    let looked = Some(crate::lists_seen::rooms_key(&core.state));
    if app.scanner.looked == looked && app.scanner.room == core.state.voice.room {
        return;
    }
    let room = core.state.voice.room.clone();
    let people = room
        .as_deref()
        // Everyone, not only the rows' 99: a crowd's 100th joiner counts.
        .map(|room| people_in(core, room, usize::MAX, |_| true))
        .unwrap_or_default();
    if room != app.scanner.room {
        app.scanner = Scanner {
            room,
            seen: people,
            looked,
        };
        return;
    }
    app.scanner.looked = looked;
    let Some(room) = room else {
        return;
    };
    if people == app.scanner.seen {
        return;
    }
    let seen: std::collections::HashSet<&String> = app.scanner.seen.iter().collect();
    let joined: Vec<String> = people
        .iter()
        .filter(|person| !seen.contains(person))
        .cloned()
        .collect();
    app.scanner.seen = people;
    let mut told = Vec::new();
    for user in joined {
        if let Some(staff) = core.staff(&room, &user) {
            let name = core
                .state
                .person(&user)
                .map_or_else(|| user.clone(), |person| person.name);
            let what = match staff {
                backcord_core::application::Staff::Owner => "the owner",
                backcord_core::application::Staff::Admin => "an administrator",
                backcord_core::application::Staff::Moderator => "a moderator",
            };
            told.push(format!(
                "Staff Scanner: {name} ({what}) joined your voice channel."
            ));
        }
    }
    if told.is_empty() {
        return;
    }
    for notice in told {
        app.client.dispatch(Action::Notice(notice));
    }
    if crate::call::audible(app, backcord_core::sounds::Sound::Message) {
        backcord_core::sounds::play_made(
            backcord_core::fun_sounds::chime(),
            app.layout
                .voice
                .sound_gain(backcord_core::sounds::Sound::Message),
            app.client.state().voice.speaker.as_deref(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot_commands_mention_whom() {
        let commands = bot_commands("?", "123");
        assert_eq!(commands[0], ("Warn", "?warn <@123> ".to_owned()));
        assert_eq!(commands[3].1, "?ban <@123> ");
        assert_eq!(bot_commands("  ", "9")[2].1, "!kick <@9> ");
    }

    #[test]
    fn ban_reasons_only_while_on() {
        let mut prefs = Prefs {
            ban_reasons: Some("Spam; ; Raid ;Alt account".into()),
            ..Prefs::default()
        };
        assert!(ban_reasons(&prefs).is_empty());
        prefs.better_ban_reasons = Some(true);
        assert_eq!(ban_reasons(&prefs), ["Spam", "Raid", "Alt account"]);
    }

    #[test]
    fn nothing_for_a_channel_nobody_is_in() {
        let core = Application::default();
        let prefs = Prefs {
            voice_chat_utilities: Some(true),
            ..Prefs::default()
        };
        assert!(voice_rows(&prefs, &core, "discord:1:2").is_empty());
        assert!(voice_changes(&core, VoiceAll::Mute, "discord:1:2").is_empty());
    }

    /// The rows act on at most 99 people; Staff Scanner sees everyone, so
    /// a crowd's late joiners are seen, and the window of 99 never shifts.
    #[test]
    fn staff_scanner_sees_past_the_rows_99() {
        let mut core = Application::default();
        let _ = core.dispatch(Action::Preview);
        let template = core
            .state
            .rooms
            .iter()
            .find(|room| room.voice)
            .map(|room| (**room).clone())
            .expect("the preview's voice channel");
        let people = (0..150)
            .map(|at| backcord_core::chat::VoicePerson {
                id: at.to_string(),
                ..Default::default()
            })
            .collect();
        core.state.rooms = vec![std::sync::Arc::new(backcord_core::chat::ChatRoom {
            id: "discord:1:2".into(),
            people,
            ..template
        })];
        core.state.discord_user = Some("me".into());
        let everyone = |most| people_in(&core, "discord:1:2", most, |_| true).len();
        assert_eq!(everyone(MOST_PEOPLE), 99);
        assert_eq!(everyone(usize::MAX), 150);
    }

    /// Muting a crowd again goes on with those not muted yet, and asks
    /// nothing for the rest.
    #[test]
    fn muting_everyone_again_reaches_the_rest_of_a_crowd() {
        let mut core = Application::default();
        let _ = core.dispatch(Action::Preview);
        let template = core
            .state
            .rooms
            .iter()
            .find(|room| room.voice)
            .map(|room| (**room).clone())
            .expect("the preview's voice channel");
        let people = (0..150)
            .map(|at| VoicePerson {
                id: at.to_string(),
                server_muted: at < 99,
                ..Default::default()
            })
            .collect();
        core.state.rooms = vec![std::sync::Arc::new(backcord_core::chat::ChatRoom {
            id: "discord:1:2".into(),
            people,
            ..template
        })];
        let count = |which| voice_changes(&core, which, "discord:1:2").len();
        assert_eq!(count(VoiceAll::Mute), 51);
        assert_eq!(count(VoiceAll::Unmute), 99);
        assert_eq!(count(VoiceAll::Disconnect), 99);
    }
}
