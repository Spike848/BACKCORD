//! The voice channel tools: their rows in someone's menu, Follow Me where
//! this account may move members, Anchor and Share Ban Permission, each
//! ticked while that person is chosen, the row's key (`follow:ID`,
//! `anchor:ID`, `shareban:ID`) saying what [`menu_act`] changes in the
//! risky plug-ins' settings; and Recent Ban's keys.

use backcord_core::application::{Application as Core, network_id};
use backcord_core::chat::Permission;
use backcord_iced_kit::i18n::tr;
use iced::Task;

use crate::app::{App, Message};
use crate::controls::Check;
use crate::menus::{MenuAct, MenuRow};
use crate::pictures::Icon;
use crate::settings::{
    ANCHOR_PERSON, FOLLOW_ME_PEOPLE, Risky, SHARE_BAN_PEOPLE, risky_on, risky_text,
};

/// Whether this account may move `user` in voice: Move Members in the
/// server whose members show them, or in the voice channel they're in.
pub fn may_move(core: &Core, user: &str) -> bool {
    core.member_place(user)
        .is_some_and(|place| core.may(place, Permission::MoveMembers))
        || core.state.rooms.iter().any(|room| {
            room.voice
                && room
                    .people
                    .iter()
                    .any(|person| network_id(&person.id) == user)
                && core.may(&room.id, Permission::MoveMembers)
        })
}

/// The user ids `key` lists, apart by anything but digits.
fn ids(app: &App, key: &str) -> Vec<String> {
    risky_text(&app.layout.prefs, key)
        .split(|c: char| !c.is_ascii_digit())
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether `user` is among the ids `key` lists.
fn listed(app: &App, key: &str, user: &str) -> bool {
    ids(app, key).iter().any(|id| id == user)
}

/// Follow Me and Anchor in `user`'s menu, while each is on: for another
/// Discord user, Follow Me only where this account may move them.
pub fn person_rows(app: &App, user: &str) -> Vec<MenuRow> {
    let core = &app.client.app;
    let prefs = &app.layout.prefs;
    if core.state.discord_user.is_none()
        || core.state.discord_user.as_deref() == Some(user)
        || user.is_empty()
        || !user.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Vec::new();
    }
    let mut rows = Vec::new();
    if risky_on(prefs, Risky::FollowMe) && may_move(core, user) {
        rows.push(MenuRow {
            check: Check::Box(listed(app, FOLLOW_ME_PEOPLE, user)),
            ..MenuRow::new(MenuAct::VcTools, tr("Follow Me"), Icon::Users)
                .key(format!("follow:{user}"))
        });
    }
    if risky_on(prefs, Risky::Anchor) {
        rows.push(MenuRow {
            check: Check::Box(listed(app, ANCHOR_PERSON, user)),
            ..MenuRow::new(MenuAct::VcTools, tr("Anchor"), Icon::Chain)
                .key(format!("anchor:{user}"))
        });
    }
    if risky_on(prefs, Risky::ShareBan) {
        rows.push(MenuRow {
            check: Check::Box(listed(app, SHARE_BAN_PEOPLE, user)),
            ..MenuRow::new(MenuAct::VcTools, tr("Share Ban Permission"), Icon::Gavel)
                .key(format!("shareban:{user}"))
        });
    }
    if let Some(first) = rows.first_mut() {
        first.separated = true;
    }
    rows
}

/// A row of [`person_rows`] chosen: Follow Me adds them to its people or
/// takes them off; Anchor anchors to them, or to nobody if they were.
pub fn menu_act(app: &mut App, key: &str, focus: Task<Message>) -> Task<Message> {
    let Some((what, user)) = key.split_once(':') else {
        return focus;
    };
    let (setting, many) = match what {
        "follow" => (FOLLOW_ME_PEOPLE, true),
        "anchor" => (ANCHOR_PERSON, false),
        "shareban" => (SHARE_BAN_PEOPLE, true),
        _ => return focus,
    };
    let mut ids = ids(app, setting);
    match ids.iter().position(|id| id == user) {
        Some(at) => {
            ids.remove(at);
        }
        None if many => ids.push(user.to_owned()),
        None => ids = vec![user.to_owned()],
    }
    crate::settings::set_risky_text(app, setting, ids.join(", "));
    focus
}

/// Recent Ban's Alt+Z, or Alt+S to kick: the voice bot's command for whoever
/// joined this account's voice channel last, and a notice of it.
pub fn punish_recent(kick: bool) -> Task<Message> {
    use backcord_core::backcord_discord::service::automate::{self, NotPunished};
    let notice = match automate::punish_recent(kick) {
        Ok(user) if kick => backcord_iced_kit::i18n::t(format!("Voice kick sent for {user}.")),
        Ok(user) => backcord_iced_kit::i18n::t(format!("Voice ban sent for {user}.")),
        Err(NotPunished::Off) => return Task::none(),
        Err(NotPunished::NotInVoice) => tr("You're not in a voice channel.").into(),
        Err(NotPunished::NotOwner) => tr("You don't own this voice channel.").into(),
        Err(NotPunished::Nobody) => tr("Nobody joined your voice channel since you came.").into(),
    };
    Task::done(Message::RiskyNotice(notice))
}
