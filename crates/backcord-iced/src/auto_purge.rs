//! Solo media and Solo testo in the window (`backcord_core::auto_purge`):
//! a chat's menu offers each plug-in that's on with how often it runs, and
//! Stop once it runs there; the chat's header says which runs; a tick
//! every so often, while some chat has one, starts the runs due.

use std::time::Duration;

use backcord_core::{
    application::{Action, AutoPurgeInput},
    auto_purge::{EVERY, PurgeMode},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{Subscription, Task};

use crate::{
    app::{App, Message},
    client::Client,
    controls::Check,
    layout::Prefs,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::purge_plugins,
};

/// How often the runs due are looked for: the shortest time a chat runs
/// every is a minute.
const TICK: Duration = Duration::from_secs(15);

/// How often, in words: every so many minutes, hours or days.
pub fn every_label(minutes: u32) -> String {
    match minutes {
        1 => tr("Every minute").to_owned(),
        60 => tr("Every hour").to_owned(),
        1440 => tr("Every day").to_owned(),
        minutes if minutes % 1440 == 0 => t(format!("Every {} days", minutes / 1440)),
        minutes if minutes % 60 == 0 => t(format!("Every {} hours", minutes / 60)),
        minutes => t(format!("Every {minutes} minutes")),
    }
}

fn mode_key(mode: PurgeMode) -> &'static str {
    purge_plugins::key(mode)
}

fn mode_of(key: &str) -> Option<PurgeMode> {
    PurgeMode::ALL
        .into_iter()
        .find(|mode| mode_key(*mode) == key)
}

/// Whether Backy protects the chat `id` from purges: a DM or group it
/// lists, or one with a person it lists, or every DM.
fn protected(client: &Client, prefs: &Prefs, id: &str) -> bool {
    let Some((guild, channel)) = backcord_core::discord::parse_room(id) else {
        return false;
    };
    if guild != backcord_core::discord::DM_GUILD {
        return false;
    }
    let protection = crate::backy::protection(prefs);
    let person = client
        .state()
        .rooms
        .iter()
        .find(|room| room.id == id)
        .and_then(|room| room.person.as_deref())
        .map(backcord_core::application::network_id);
    protection.all_dms
        || protection.channels.iter().any(|kept| kept == channel)
        || person.is_some_and(|person| protection.users.iter().any(|kept| kept == person))
        || client
            .app
            .group_people(id)
            .iter()
            .any(|person| protection.users.contains(person))
}

/// Stops the runs asked for in chats Backy protects by now, and forgets
/// them, as Stop does: whether there were any.
pub fn stop_protected(client: &mut Client, prefs: &Prefs) -> bool {
    let kept: Vec<String> = client
        .state()
        .auto_purge
        .chats
        .iter()
        .filter(|chat| protected(client, prefs, &chat.room))
        .map(|chat| chat.room.clone())
        .collect();
    let any = !kept.is_empty();
    for room in kept {
        client.dispatch(Action::AutoPurge(AutoPurgeInput::Stop(room)));
    }
    any
}

/// What a chat's menu adds: "Media Only every…" and "Text Only every…"
/// for each plug-in on, with the times in a submenu, the chat's own
/// ticked; and Stop for the one that runs there, or waits there for the
/// account that asked for it.
pub fn rows(app: &App, id: &str) -> Vec<MenuRow> {
    let state = app.client.state();
    if !state.may_auto_purge(id) {
        return Vec::new();
    }
    let purges = &state.auto_purge;
    let asked = purges.active(id);
    // Another account's, or one kept from before they were told apart,
    // waits here: Stop still forgets it.
    let running = asked.filter(|chat| chat.runs_for(state.discord_user.as_deref()));
    let protected = protected(&app.client, &app.layout.prefs, id);
    let mut rows = Vec::new();
    for mode in PurgeMode::ALL {
        if !purges.on(mode) {
            continue;
        }
        let mut times: Vec<u32> = EVERY.to_vec();
        if let Some(own) = purge_plugins::custom_minutes(&app.layout.prefs, mode)
            && !times.contains(&own)
        {
            times.push(own);
        }
        let submenu = times
            .into_iter()
            .map(|minutes| {
                let current =
                    running.is_some_and(|chat| chat.mode == mode && chat.every_min == minutes);
                MenuRow {
                    label: every_label(minutes).into(),
                    check: if current { Check::Current } else { Check::None },
                    ..MenuRow::plain(MenuAct::AutoPurge, "")
                }
                .key(format!("start:{}:{minutes}:{id}", mode_key(mode)))
            })
            .collect();
        let label = match mode {
            PurgeMode::MediaOnly => tr("Media Only every…"),
            PurgeMode::TextOnly => tr("Text Only every…"),
        };
        let icon = match mode {
            PurgeMode::MediaOnly => Icon::Image,
            PurgeMode::TextOnly => Icon::TextSelect,
        };
        rows.push(MenuRow {
            submenu: if protected { Vec::new() } else { submenu },
            disabled: protected,
            subtitle: protected.then(|| tr("Protected in Backy").into()),
            ..MenuRow::new(MenuAct::AutoPurge, label, icon)
        });
    }
    if let Some(chat) = asked {
        let label = match chat.mode {
            PurgeMode::MediaOnly => tr("Stop Media Only"),
            PurgeMode::TextOnly => tr("Stop Text Only"),
        };
        let subtitle = if chat.running {
            tr("{count} deleted").replace("{count}", &chat.deleted.to_string())
        } else if running.is_none() {
            tr("Paused").to_owned()
        } else {
            every_label(chat.every_min)
        };
        rows.push(
            MenuRow {
                danger: true,
                subtitle: Some(subtitle.into()),
                ..MenuRow::new(MenuAct::AutoPurge, label, Icon::CircleStop)
            }
            .key(format!("stop:{id}")),
        );
    }
    if let Some(first) = rows.first_mut() {
        first.separated = true;
    }
    rows
}

/// A row of theirs was chosen, by its key: `start:`, the plug-in's key,
/// the minutes and the chat's room id; or `stop:` and the room id.
pub fn menu_act(app: &mut App, key: &str, focus: Task<Message>) -> Task<Message> {
    if let Some(room) = key.strip_prefix("stop:") {
        app.client
            .dispatch(Action::AutoPurge(AutoPurgeInput::Stop(room.to_owned())));
    } else if let Some(rest) = key.strip_prefix("start:") {
        let mut parts = rest.splitn(3, ':');
        let (Some(mode), Some(minutes), Some(room)) = (
            parts.next().and_then(mode_of),
            parts.next().and_then(|minutes| minutes.parse().ok()),
            parts.next(),
        ) else {
            return focus;
        };
        app.client
            .dispatch(Action::AutoPurge(AutoPurgeInput::Start {
                room: room.to_owned(),
                mode,
                every_min: minutes,
            }));
    } else {
        return focus;
    }
    Task::batch([focus, app.sync()])
}

/// What the header shows beside the chat's name while one runs there:
/// which, and how often.
pub fn header_label(ctx: crate::ctx::Ctx<'_>) -> Option<String> {
    let state = ctx.state;
    let chat = state
        .auto_purge
        .active(state.selected.as_deref()?)
        .filter(|chat| chat.runs_for(state.discord_user.as_deref()))?;
    Some(format!(
        "{} · {}",
        tr(chat.mode.name()),
        every_label(chat.every_min)
    ))
}

/// The tick, while a chat has one of them and its plug-in is on. It wakes
/// the window only once a run is due, or at once for a chat Backy protects
/// by now, whose runs are to stop.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let state = app.client.state();
    let purges = &state.auto_purge;
    let stops = purges
        .chats
        .iter()
        .any(|chat| purges.on(chat.mode) && protected(&app.client, &app.layout.prefs, &chat.room));
    let next = if stops { 0 } else { state.next_auto_purge()? };
    Some(looks(TICK, next, state.auto_purge_put_back()))
}

/// A look `every` so often, which sends its tick from `next` on, in Unix
/// milliseconds, or with the clock put back before `back`.
pub(crate) fn looks(every: Duration, next: u64, back: u64) -> Subscription<Message> {
    iced::time::every(every)
        .with((next, back))
        .filter_map(|((next, back), _)| {
            let now = backcord_core::clock::now_ms();
            (now >= next || now < back).then_some(Message::AutoPurgeTick)
        })
}

pub fn tick(app: &mut App) -> Task<Message> {
    // Before the runs due: a chat protected since it was asked for has none.
    stop_protected(&mut app.client, &app.layout.prefs);
    app.client.dispatch(Action::AutoPurge(AutoPurgeInput::Tick));
    app.sync()
}
