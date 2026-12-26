//! The dock's Activities button and what it opens, as Discord's: the
//! Activities Discord offers in the call's channel (its shelf), each by its
//! name; choosing one starts it in the channel, or joins the one going on
//! there, and opens it in a window of its own (`backcord_core::activity_host`
//! and the desktop's web view) once Discord has launched it.

use std::time::Duration;

use backcord_core::{
    activity_host::{self, Asking, Bridge, Launch, Listed},
    application::{Action, ActivityConsent},
};
use iced::{
    Element, Length, Task,
    widget::{column, container, row, text},
};
use serde_json::{Value, json};

use crate::{
    app::{App, Message},
    controls::heading,
    pictures::Icon,
};
use backcord_iced_kit::i18n::{t, tr};

/// The menu's width.
pub const WIDTH: f32 = 300.0;
/// How many looks a started Activity is waited for (15 s), as Discord
/// tells of it.
const WAIT: u32 = 150;
/// The menu's search field.
pub const SEARCH: &str = "activities-search";
/// Between looks for it.
const LOOK: Duration = Duration::from_millis(100);

/// What the menu's shelf holds, and an Activity being started.
#[derive(Debug, Default)]
pub struct Activities {
    pub shelf: Option<Result<Vec<Listed>, String>>,
    /// The server the shelf is for (none for a DM's call).
    pub shelf_for: Option<Option<String>>,
    /// The application started, by id, its name, and when.
    pub starting: Option<(String, String, std::time::Instant)>,
    pub error: Option<String>,
    /// What's typed in its search.
    pub query: String,
    /// The room whose call the Activity open belongs to.
    pub open_in: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// The shelf of a server (none for a DM's call), as it comes.
    Shelf(Option<String>, Result<Vec<Listed>, String>),
    Start(String),
    Launched(Result<(), String>),
    /// Looks again for the Activity started, this many times more.
    Look(u32),
    DismissError,
    /// Waits to be in the voice channel (the room) to join its Activity of
    /// this application, this many times more.
    JoinWhenIn(String, String, u32),
    /// In that voice channel now: starts its Activity after this many
    /// looks more, once Discord knows this account is there.
    Settle(String, String, u32),
    Search(String),
    /// The Activity open asks to be authorized with the account, or takes
    /// that back.
    Asks(Asking),
}

fn call_event(event: Event) -> Message {
    Message::Call(crate::call::Event::Activities(event))
}

/// The call's Discord channel and its server (none for a DM's call).
fn channel(app: &App) -> Option<(String, Option<String>)> {
    let room = app.client.state().voice.room.as_deref()?;
    let (guild, channel) = backcord_core::discord::parse_room(room)?;
    let guild = (guild != backcord_core::discord::DM_GUILD).then(|| guild.to_owned());
    Some((channel.to_owned(), guild))
}

/// Whether a call in `room` can start one: a Discord voice call, with a
/// desktop that has a web view.
pub fn offered(room: Option<&str>) -> bool {
    room.and_then(backcord_core::discord::parse_room).is_some()
        && crate::desktop::desktop().activities()
}

/// The menu opens: the shelf is asked for, unless it came already.
pub fn opened(app: &mut App) -> Task<Message> {
    app.call.activities.error = None;
    app.call.activities.query.clear();
    let guild = channel(app).and_then(|(_, guild)| guild);
    // Kept for the run, for each server: it opens at once the next time.
    if matches!(app.call.activities.shelf, Some(Ok(_)))
        && app.call.activities.shelf_for.as_ref() == Some(&guild)
    {
        return Task::none();
    }
    app.call.activities.shelf = None;
    app.call.activities.shelf_for = Some(guild.clone());
    Task::perform(activity_host::shelf(guild.clone()), move |shelf| {
        call_event(Event::Shelf(guild, shelf))
    })
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Shelf(guild, shelf) => {
            // Another server's shelf was asked for since.
            if app.call.activities.shelf_for.as_ref() != Some(&guild) {
                return Task::none();
            }
            if let Err(error) = &shelf {
                tracing::warn!(%error, "could not list Discord's Activities");
            }
            app.call.activities.shelf = Some(shelf);
            app.sync()
        }
        Event::Start(application) => {
            let Some((channel, _)) = channel(app) else {
                return Task::none();
            };
            let name = listed_name(app, &application);
            app.call.activities.starting =
                Some((application.clone(), name, std::time::Instant::now()));
            app.call.activities.error = None;
            Task::batch([
                app.sync(),
                Task::perform(activity_host::launch(channel, application), |launched| {
                    call_event(Event::Launched(launched))
                }),
            ])
        }
        // Discord may have told of it already, as the answer came.
        Event::Launched(Ok(())) => update(app, Event::Look(WAIT)),
        Event::Launched(Err(error)) => {
            tracing::warn!(%error, "could not start an Activity");
            app.call.activities.starting = None;
            fail(app, error)
        }
        Event::Look(left) => {
            let Some((application, name, since)) = app.call.activities.starting.clone() else {
                return Task::none();
            };
            match found(app, &application, &name, since) {
                Some(launch) => {
                    app.call.activities.starting = None;
                    app.call.activities.open_in = app.client.state().voice.room.clone();
                    if app.call.popup == Some(crate::call::Popup::Activities) {
                        crate::call::popups::close_popup(app);
                    }
                    Task::batch([open(app, launch), app.sync()])
                }
                None if left == 0 => {
                    app.call.activities.starting = None;
                    fail(app, tr("Discord didn't start the Activity. Try again."))
                }
                None => look_again(left - 1),
            }
        }
        Event::JoinWhenIn(room, application, left) => {
            // The call names its room as soon as joining starts; only once
            // it is connected is this account in the channel.
            match (in_channel(app, &room), left) {
                (true, _) => settle(room, application, JOIN_SETTLED),
                (false, 0) => fail(app, tr("Couldn't join the voice channel of the Activity.")),
                (false, left) => wait_to_join(room, application, left - 1),
            }
        }
        Event::Settle(room, application, left) => {
            if !in_channel(app, &room) {
                return fail(app, tr("Couldn't join the voice channel of the Activity."));
            }
            // In the channel a moment: Discord knows this account is there.
            if left == 0 {
                update(app, Event::Start(application))
            } else {
                settle(room, application, left - 1)
            }
        }
        Event::DismissError => {
            app.call.activities.error = None;
            app.sync()
        }
        Event::Asks(Asking::Question(consent)) => {
            // Nobody reads the question under App Lock.
            if app.lock.locked {
                activity_host::answer(consent.id, None);
                return Task::none();
            }
            if allowed(&app.layout.prefs, &consent) {
                activity_host::answer(consent.id, Some(true));
                return Task::none();
            }
            app.client.dispatch(Action::AskActivity(consent));
            app.sync()
        }
        Event::Asks(Asking::Withdrawn(id)) => {
            app.client.dispatch(Action::WithdrawActivity(Some(id)));
            app.sync()
        }
        Event::Search(typed) => {
            app.call.activities.query = typed;
            app.sync()
        }
    }
}

/// Says why no Activity opened: in the menu while it's open, else in a
/// notice. Joined from the channel list, or its window failing once the menu
/// had closed, nothing said so: the menu forgets the last error as it opens.
fn fail(app: &mut App, why: impl Into<String>) -> Task<Message> {
    let why = why.into();
    if app.call.popup == Some(crate::call::Popup::Activities) {
        app.call.activities.error = Some(why);
    } else {
        app.client.dispatch(Action::Notice(t(why)));
    }
    app.sync()
}

/// How many looks (`LOOK` apart) joining waits once in the channel, and
/// at most to get in.
const JOIN_SETTLED: u32 = 8;
const JOIN_WAIT: u32 = 150;

/// Joins the Activity going on in `room` (a voice channel's room id) here,
/// in its window, joining the channel first if this account isn't in it:
/// starting the same Activity there joins the one going on. Where it can't
/// run here, as Join Activity did before: Discord in the browser.
pub fn join(app: &mut App, room: String) -> Task<Message> {
    let application = app
        .client
        .state()
        .rooms
        .iter()
        .find(|known| known.id == room)
        .and_then(|known| known.voice_activities.first())
        .map(|activity| activity.application.to_string());
    let here = crate::desktop::desktop().activities()
        && backcord_core::discord::parse_room(&room).is_some()
        && app.client.app.activity_refusal(&room).is_none();
    let Some(application) = application.filter(|_| here) else {
        app.client
            .dispatch(backcord_core::application::Action::JoinActivity(room));
        return app.sync();
    };
    app.call.activities.error = None;
    if app.client.state().voice.room.as_deref() == Some(room.as_str()) {
        return update(app, Event::Start(application));
    }
    app.client
        .dispatch(backcord_core::application::Action::Voice(
            backcord_core::voice::Command::Join(room.clone()),
        ));
    Task::batch([app.sync(), wait_to_join(room, application, JOIN_WAIT)])
}

fn wait_to_join(room: String, application: String, left: u32) -> Task<Message> {
    Task::perform(tokio::time::sleep(LOOK), move |()| {
        call_event(Event::JoinWhenIn(room, application, left))
    })
}

/// Whether the call is connected in `room`.
fn in_channel(app: &App, room: &str) -> bool {
    let voice = &app.client.state().voice;
    voice.room.as_deref() == Some(room) && crate::call::voice_ready(voice)
}

fn settle(room: String, application: String, left: u32) -> Task<Message> {
    Task::perform(tokio::time::sleep(LOOK), move |()| {
        call_event(Event::Settle(room, application, left))
    })
}

fn look_again(left: u32) -> Task<Message> {
    Task::perform(tokio::time::sleep(LOOK), move |()| {
        call_event(Event::Look(left))
    })
}

fn listed_name(app: &App, application: &str) -> String {
    app.call
        .activities
        .shelf
        .as_ref()
        .and_then(|shelf| shelf.as_ref().ok())
        .and_then(|shelf| {
            shelf
                .iter()
                .find(|listed| listed.application == application)
        })
        .map(|listed| listed.name.clone())
        .or_else(|| backcord_core::chat::application_name(application))
        .unwrap_or_else(|| tr("Activity").to_owned())
}

/// The avatar's hash in its Discord address, as the SDK's users carry it.
fn avatar_hash(address: Option<&str>) -> Value {
    address
        .and_then(|address| address.split("/avatars/").nth(1))
        .and_then(|rest| rest.split('/').nth(1))
        .and_then(|file| file.split(['.', '?']).next())
        .filter(|hash| !hash.is_empty())
        .map_or(Value::Null, |hash| json!(hash))
}

fn user(id: &str, name: &str, avatar: Option<&str>) -> Value {
    json!({
        "id": id,
        "username": name,
        "discriminator": "0",
        "global_name": name,
        "avatar": avatar_hash(avatar),
    })
}

/// The Activity started, once Discord tells of it in the call's channel
/// with this account's session in it.
fn found(app: &App, application: &str, name: &str, since: std::time::Instant) -> Option<Launch> {
    let (channel, guild) = channel(app)?;
    let instance =
        backcord_core::backcord_discord::activity::launched(&channel, application, since)?;
    let state = app.client.state();
    let voice = &state.voice;
    let mine = voice.participants.iter().find(|person| person.local);
    let room = state
        .rooms
        .iter()
        .find(|room| Some(room.id.as_str()) == voice.room.as_deref());
    let people: Vec<Value> = room
        .map(|room| {
            room.people
                .iter()
                .map(|person| user(&person.id, &person.name, person.avatar.as_deref()))
                .collect()
        })
        .unwrap_or_default();
    let me_id = backcord_core::backcord_discord::plugin_feed::me();
    let me = room
        .and_then(|room| room.people.iter().find(|person| person.id == me_id))
        .map(|person| user(&person.id, &person.name, person.avatar.as_deref()))
        .or_else(|| mine.map(|mine| user(&me_id, &mine.user, mine.avatar.as_deref())))
        .unwrap_or_else(|| user(&me_id, "", None));
    Some(Launch {
        application: application.to_owned(),
        name: name.to_owned(),
        channel,
        channel_name: room.map(|room| room.name.clone()).unwrap_or_default(),
        guild,
        instance: instance.instance,
        launch_id: instance.id,
        me,
        people,
        players: instance.users,
        locale: backcord_iced_kit::i18n::language().code().to_owned(),
    })
}

/// How far apart the links an Activity's page asks for open.
const LINKS_APART: Duration = Duration::from_secs(1);

/// Opens a link an Activity's page asks for in the browser. The page asks by
/// itself, with nothing pressed: those that come at once after another are
/// left out, or it could fill the screen with tabs.
fn open_link(url: &str) {
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    {
        let mut last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if last.is_some_and(|last| last.elapsed() < LINKS_APART) {
            tracing::info!("an Activity's page asked for too many links");
            return;
        }
        *last = Some(std::time::Instant::now());
    }
    crate::browser::open_for_page(url);
}

/// Where the settings keep what `account` allowed `application`.
fn grant_key(account: &str, application: &str) -> String {
    format!("{account}/{application}")
}

/// Whether the account allowed the Activity all it asks for before.
fn allowed(prefs: &crate::layout::Prefs, consent: &ActivityConsent) -> bool {
    !consent.account.is_empty()
        && prefs
            .activity_grants
            .get(&grant_key(&consent.account, &consent.application))
            .is_some_and(|grant| {
                consent
                    .scopes
                    .iter()
                    .all(|scope| grant.scopes.contains(scope))
            })
}

/// Keeps the person's Allow for the account, with what it allowed the
/// Activity before.
pub fn remember(app: &mut App, consent: &ActivityConsent) {
    if consent.account.is_empty() {
        return;
    }
    let grants = &mut app.layout.prefs.activity_grants;
    let grant = grants
        .entry(grant_key(&consent.account, &consent.application))
        .or_default();
    grant.name.clone_from(&consent.name);
    for scope in &consent.scopes {
        if !grant.scopes.contains(scope) {
            grant.scopes.push(scope.clone());
        }
    }
    crate::layout::store(app.client.root(), "activity_grants", &*grants);
}

/// The Activity's bridge, as its window holds it: the window gone, what it
/// was asking is taken back.
struct Held(std::sync::Arc<Bridge>);

impl Held {
    fn bridge(&self) -> &std::sync::Arc<Bridge> {
        &self.0
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// Opens the Activity in its window.
fn open(app: &App, launch: Launch) -> Task<Message> {
    let Some(window) = app.shell.window else {
        return Task::none();
    };
    let (asks, asked) = iced::futures::channel::mpsc::unbounded();
    let bridge = Held(Bridge::new(
        launch,
        Box::new(move |asking| {
            // With nothing left to hear it, it's refused at once.
            if let Err(unheard) = asks.unbounded_send(asking)
                && let Asking::Question(consent) = unheard.into_inner()
            {
                activity_host::answer(consent.id, None);
            }
        }),
    ));
    let page = crate::desktop::ActivityPage {
        url: bridge.bridge().url(),
        origin: bridge.bridge().origin(),
        title: bridge.bridge().title().to_owned(),
        script: activity_host::SCRIPT,
        folder: app.client.root().join("cache").join("activities"),
        open: open_link,
        heard: std::sync::Arc::new(move |message, reply| {
            bridge.bridge().hear(message, &reply, open_link);
        }),
    };
    let opened = iced::window::run(window, move |window| {
        crate::desktop::desktop().open_activity(window, page)
    })
    .map(|opened| {
        if opened {
            Message::Nothing
        } else {
            call_event(Event::Launched(Err(tr(
                "The Activity's window couldn't open.",
            )
            .to_owned())))
        }
    });
    Task::batch([
        opened,
        Task::run(asked, |asking| call_event(Event::Asks(asking))),
    ])
}

/// The menu: Discord's Activities by name, each starting or joining its
/// own; while one starts, it says so.
pub fn menu<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let state = &ctx.call.activities;
    let mut rows = column![
        heading(theme, tr("ACTIVITIES"), 4.0),
        container(
            backcord_iced_kit::controls::field(
                theme,
                SEARCH,
                tr("Search Activities"),
                &state.query,
                false,
                true,
            )
            .size(13)
            .padding([6, 8])
            .width(Length::Fill)
            .on_input(|typed| call_event(Event::Search(typed))),
        )
        .padding([4, 6]),
    ]
    .spacing(2);
    if let Some(error) = &state.error {
        rows = rows.push(
            row![
                container(
                    text(backcord_iced_kit::i18n::t(error.clone()))
                        .size(12)
                        .color(theme.danger_text)
                )
                .width(Length::Fill),
                ctx.look
                    .icon_button(Icon::X, tr("Dismiss"), call_event(Event::DismissError)),
            ]
            .spacing(4)
            .padding([4, 8]),
        );
    }
    if let Some((_, name, _)) = &state.starting {
        rows = rows.push(
            container(
                backcord_iced_kit::elide::elide(t(format!("Starting {name}…")))
                    .size(13)
                    .color(theme.muted),
            )
            .padding([6, 8]),
        );
    }
    // Those going on in the call's channel, joined by choosing them.
    let running: Vec<String> = ctx
        .state
        .rooms
        .iter()
        .find(|room| Some(room.id.as_str()) == ctx.state.voice.room.as_deref())
        .map(|room| {
            room.voice_activities
                .iter()
                .map(|activity| activity.application.to_string())
                .collect()
        })
        .unwrap_or_default();
    let list: Element<'a, Message> = match &state.shelf {
        None => crate::form::coming(theme, tr("Loading Activities…")),
        Some(Err(_)) => text(tr("Discord's Activities couldn't be listed."))
            .size(13)
            .color(theme.muted)
            .into(),
        Some(Ok(shelf)) if shelf.is_empty() => text(tr("No Activities are offered here."))
            .size(13)
            .color(theme.muted)
            .into(),
        Some(Ok(shelf)) => {
            // By name or what it says of itself, as typed in the search.
            let query = state.query.trim().to_lowercase();
            let matching: Vec<&Listed> = shelf
                .iter()
                .filter(|listed| {
                    query.is_empty()
                        || listed.name.to_lowercase().contains(&query)
                        || listed.description.to_lowercase().contains(&query)
                })
                .collect();
            let mut list = column![].spacing(2);
            if matching.is_empty() {
                list = list.push(
                    container(
                        backcord_iced_kit::elide::elide(t(format!(
                            "No Activities match \"{}\"",
                            state.query.trim()
                        )))
                        .size(13)
                        .color(theme.muted),
                    )
                    .padding([6, 8]),
                );
            }
            for listed in matching {
                let going = running.contains(&listed.application);
                let subtitle = if going {
                    Some(std::borrow::Cow::Borrowed(tr("Going on — choose to join")))
                } else if listed.age_gated {
                    Some(std::borrow::Cow::Borrowed(tr("18+")))
                } else {
                    None
                };
                list = list.push(ctx.look.choice_item(
                    backcord_iced_kit::controls::Item {
                        picture: None,
                        label: std::borrow::Cow::Borrowed(listed.name.as_str()),
                        icon: Some(Icon::Gamepad),
                        danger: false,
                        slot: false,
                        disabled: state.starting.is_some(),
                        subtitle,
                        check: backcord_iced_kit::controls::Check::None,
                    },
                    crate::widgets::press::Role::Option { chosen: false },
                    if state.starting.is_some() {
                        Message::Nothing
                    } else {
                        call_event(Event::Start(listed.application.clone()))
                    },
                ));
            }
            crate::widgets::scroll_view(list)
                .height(Length::Shrink)
                .into()
        }
    };
    rows = rows.push(container(list).max_height(360.0).padding([0, 2]));
    rows.padding(6).into()
}
