//! Status Alerts and Local Edits, in Plugins, each off unless turned on.
//!
//! Status Alerts (Notification plugins): the people chosen from their
//! menus, or every friend, notify as they come online, go offline, change
//! status, start or stop an activity or change their custom status; the
//! core tells them apart (`backcord_core::localedit_status`).
//!
//! Local Edits (Servers and lists): a server's, channel's, category's or
//! role's name, icon, banner, colour and emoji as shown on this PC alone
//! (`backcord_discord::localedit` keeps them and lays them over each
//! server). Their switches and settings are kept in `layout.json`.

use backcord_core::{
    application::AppState,
    backcord_discord::localedit::{self as edits, Edit, Kind},
    discord, localedit_status as status,
};
use backcord_iced_kit::i18n::tr;
use iced::{Element, Task, widget::row};

use super::extras::{Extra, PluginGroup};
use super::{Pref, pref};
use crate::{
    app::{App, Message},
    controls,
    ctx::{Ctx, Cx, Pref as Shown, Request},
    form::{self, switch},
    layout::Prefs,
};

/// The events every friend tells of unless chosen: coming, going and what
/// they do.
const FRIEND_EVENTS: u8 = status::ONLINE | status::OFFLINE | status::ACTIVITY;
/// The most roles and edits a dialog lists.
const LISTED: usize = 150;

const STATUS_NAME: &str = "Status Alerts";
const STATUS_ABOUT: &str = "Notifies you when the people you choose, or all your friends, come online, go offline, change status, start or stop an activity such as a game, or change their custom status. Choose them from their menu: Status alerts…";
const EDITS_NAME: &str = "Local Edits";
const EDITS_ABOUT: &str = "Adds Edit locally… to the menus of servers, channels and categories: a name, icon, banner, colour and emoji of your choice, shown in place of Discord's only on this PC. Its settings edit a server's roles and list every edit.";

/// What's being edited in Local Edits' dialog, with what's written so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub kind: Kind,
    /// Its Discord id.
    pub id: String,
    pub edit: Edit,
}

/// One of an edit's fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Icon,
    Banner,
    Colour,
    Emoji,
}

/// A setting of theirs changed.
#[derive(Clone, Debug)]
pub enum Setting {
    StatusOn(bool),
    /// Every friend tells, of the events chosen for them.
    StatusFriends(bool),
    StatusFriendEvent(u8, bool),
    /// One of a person's events, by their user id.
    StatusPersonEvent(String, u8, bool),
    StatusRemove(String),
    /// The cooldown, in seconds as written.
    StatusCooldown(String),
    StatusSound(bool),
    /// Nothing tells while this account is in Do Not Disturb.
    StatusDnd(bool),
    EditsOn(bool),
    /// A field of what's being edited, as written: the draft's, kept only
    /// once saved.
    Edit(Field, String),
    /// The draft is kept, and shows.
    EditSave,
    /// Choose a picture file for the icon or the banner; and the one
    /// chosen for what was being edited then, none when the dialog was
    /// closed.
    PickFile(Field),
    Picked(Field, (Kind, String), Option<std::path::PathBuf>),
    /// What's being edited shows as Discord has it again.
    EditReset,
    /// A kept edit, or a role of the server being edited, to edit.
    EditPick(Kind, String),
    EditRemove(Kind, String),
    /// Nothing is being edited any more.
    EditDone,
}

impl Setting {
    /// The section of Plugins its card goes in.
    pub fn group(&self) -> PluginGroup {
        match self {
            Self::StatusOn(_)
            | Self::StatusFriends(_)
            | Self::StatusFriendEvent(..)
            | Self::StatusPersonEvent(..)
            | Self::StatusRemove(_)
            | Self::StatusCooldown(_)
            | Self::StatusSound(_)
            | Self::StatusDnd(_) => PluginGroup::Notifications,
            _ => PluginGroup::Servers,
        }
    }
}

fn status_on(prefs: &Prefs) -> bool {
    prefs.status_alerts.unwrap_or(false)
}

/// Whether Local Edits is on, so the menus offer it.
pub fn edits_on(prefs: &Prefs) -> bool {
    prefs.local_edits.unwrap_or(false)
}

/// The events every friend tells of, as chosen.
fn friend_events(prefs: &Prefs) -> u8 {
    prefs.status_alerts_friend_events.unwrap_or(FRIEND_EVENTS)
}

/// The cooldown as written, in seconds: none for what isn't a number.
fn cooldown(prefs: &Prefs) -> u64 {
    prefs
        .status_alerts_cooldown
        .as_deref()
        .and_then(|written| written.trim().parse().ok())
        .unwrap_or(0)
}

/// What the core is handed of Status Alerts; none while it's off.
fn alerts(prefs: &Prefs) -> Option<status::StatusAlerts> {
    status_on(prefs).then(|| status::StatusAlerts {
        friends: if prefs.status_alerts_friends.unwrap_or(false) {
            friend_events(prefs)
        } else {
            0
        },
        people: prefs
            .status_alert_people
            .iter()
            .map(|(id, (_, events))| (id.clone(), *events))
            .collect(),
        cooldown_ms: cooldown(prefs).saturating_mul(1000),
        quiet_in_dnd: prefs.status_alerts_dnd.unwrap_or(true),
    })
}

/// Hands the core what it does of them, as `prefs` keeps them.
pub fn apply(prefs: &Prefs) {
    status::set(alerts(prefs));
    edits::set_on(edits_on(prefs));
}

/// `events` with `event`'s bit set or cleared.
fn with(events: u8, event: u8, on: bool) -> u8 {
    if on { events | event } else { events & !event }
}

/// Changes a setting, keeps it in `layout.json` or beside the cache, and
/// hands the core what changed.
pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::StatusOn(on) => {
            prefs.status_alerts = Some(on);
            cx.keep("status_alerts", on);
        }
        Setting::StatusFriends(on) => {
            prefs.status_alerts_friends = Some(on);
            cx.keep("status_alerts_friends", on);
        }
        Setting::StatusFriendEvent(event, on) => {
            let events = with(friend_events(prefs), event, on);
            prefs.status_alerts_friend_events = Some(events);
            cx.keep("status_alerts_friend_events", events);
        }
        Setting::StatusPersonEvent(user, event, on) => {
            if let Some((_, events)) = prefs.status_alert_people.get_mut(&user) {
                *events = with(*events, event, on);
            }
            let kept = prefs.status_alert_people.clone();
            cx.keep("status_alert_people", kept);
        }
        Setting::StatusRemove(user) => {
            prefs.status_alert_people.remove(&user);
            let kept = prefs.status_alert_people.clone();
            cx.keep("status_alert_people", kept);
        }
        Setting::StatusCooldown(written) => {
            let written: String = written
                .chars()
                .filter(char::is_ascii_digit)
                .take(6)
                .collect();
            prefs.status_alerts_cooldown = Some(written.clone());
            cx.keep("status_alerts_cooldown", written);
        }
        Setting::StatusSound(on) => {
            prefs.status_alerts_sound = Some(on);
            cx.keep("status_alerts_sound", on);
        }
        Setting::StatusDnd(on) => {
            prefs.status_alerts_dnd = Some(on);
            cx.keep("status_alerts_dnd", on);
        }
        Setting::EditsOn(on) => {
            prefs.local_edits = Some(on);
            cx.keep("local_edits", on);
            cx.request(Request::Changed(Shown::Lists));
        }
        Setting::Edit(field, written) => {
            if let Some(target) = &mut prefs.localedit_target {
                let edit = &mut target.edit;
                *match field {
                    Field::Name => &mut edit.name,
                    Field::Icon => &mut edit.icon,
                    Field::Banner => &mut edit.banner,
                    Field::Colour => &mut edit.colour,
                    Field::Emoji => &mut edit.emoji,
                } = written;
            }
        }
        Setting::EditSave => {
            if let Some(target) = &prefs.localedit_target {
                edits::set(target.kind, &target.id, target.edit.clone());
            }
            cx.request(Request::Changed(Shown::Lists));
        }
        // The file dialog opens from Settings' update (`pick_file`).
        Setting::PickFile(_) | Setting::Picked(_, _, None) => {}
        Setting::Picked(field, (kind, id), Some(path)) => {
            let picture = path
                .extension()
                .and_then(|kind| kind.to_str())
                .is_some_and(|kind| edits::PICTURES.contains(&kind.to_lowercase().as_str()));
            // Another place may be edited by now: the picture isn't its.
            if picture
                && let Some(target) = &mut prefs.localedit_target
                && target.kind == kind
                && target.id == id
            {
                let address = edits::file_address(&path);
                match field {
                    Field::Banner => target.edit.banner = address,
                    _ => target.edit.icon = address,
                }
                edits::set(target.kind, &target.id, target.edit.clone());
                cx.request(Request::Changed(Shown::Lists));
            }
        }
        Setting::EditReset => {
            if let Some(target) = &mut prefs.localedit_target {
                target.edit = Edit {
                    was: std::mem::take(&mut target.edit.was),
                    server: std::mem::take(&mut target.edit.server),
                    ..Edit::default()
                };
                edits::set(target.kind, &target.id, Edit::default());
            }
            cx.request(Request::Changed(Shown::Lists));
        }
        Setting::EditPick(kind, id) => {
            // A kept edit as it is; else a role of the server being
            // edited, by the name it has now.
            let server = prefs
                .localedit_target
                .as_ref()
                .map(|target| target.edit.server.clone())
                .unwrap_or_default();
            let edit = edits::get(kind, &id).or_else(|| {
                (kind == Kind::Role && !server.is_empty()).then(|| Edit {
                    was: cx
                        .client
                        .app
                        .server_roles(&discord::server_id(&server))
                        .into_iter()
                        .find(|role| role.id == id)
                        .map(|role| role.name)
                        .unwrap_or_default(),
                    server,
                    ..Edit::default()
                })
            });
            if let Some(edit) = edit {
                cx.layout.prefs.localedit_target = Some(Target { kind, id, edit });
            }
        }
        Setting::EditRemove(kind, id) => {
            edits::set(kind, &id, Edit::default());
            if prefs
                .localedit_target
                .as_ref()
                .is_some_and(|target| target.kind == kind && target.id == id)
            {
                prefs.localedit_target = None;
            }
            cx.request(Request::Changed(Shown::Lists));
        }
        Setting::EditDone => prefs.localedit_target = None,
    }
    apply(&cx.layout.prefs);
}

/// Their switches on Plugins: each card's name, what it does, whether it's
/// on, what flips it, and the settings its gear opens.
pub fn cards(prefs: &Prefs) -> Vec<(&'static str, &'static str, bool, Pref, Option<Extra>)> {
    let (alerts, edits) = (status_on(prefs), edits_on(prefs));
    vec![
        (
            tr(STATUS_NAME),
            tr(STATUS_ABOUT),
            alerts,
            Pref::LocalEdit(Setting::StatusOn(!alerts)),
            Some(Extra::StatusAlerts),
        ),
        (
            tr(EDITS_NAME),
            tr(EDITS_ABOUT),
            edits,
            Pref::LocalEdit(Setting::EditsOn(!edits)),
            Some(Extra::LocalEdits),
        ),
    ]
}

/// The name BACKCORD has for the person with this user id.
pub(super) fn person_name(state: &AppState, user: &str) -> String {
    state
        .friends
        .iter()
        .find(|friend| friend.id == user)
        .map(|friend| friend.name.clone())
        .or_else(|| {
            state
                .rooms
                .iter()
                .find(|room| room.direct && room.person.as_deref() == Some(user))
                .map(|room| room.name.clone())
        })
        .or_else(|| state.person(user).map(|member| member.name))
        .unwrap_or_else(|| user.to_owned())
}

/// Status alerts…, from someone's menu: they're added to the people chosen,
/// telling of everything, and Status Alerts' settings open on them.
pub fn open_status(app: &mut App, user: &str) -> Task<Message> {
    let name = person_name(app.client.state(), user);
    {
        let cx = crate::ctx::cx!(app);
        let people = &mut cx.layout.prefs.status_alert_people;
        match people.get_mut(user) {
            Some((kept, _)) => *kept = name,
            None => {
                people.insert(user.to_owned(), (name, status::EVERY));
            }
        }
        let kept = people.clone();
        cx.keep("status_alert_people", kept);
        apply(&cx.layout.prefs);
    }
    open(app, Extra::StatusAlerts)
}

/// Plugins, with one of their dialogs over it.
fn open(app: &mut App, extra: Extra) -> Task<Message> {
    use crate::settings::{Event, Section};
    let opened = app.open_settings(Section::Extras);
    let shown = app.settings_event(Event::Extra(Some(extra)));
    Task::batch([opened, shown])
}

/// What Edit locally… edits for a listed place: a Discord server, or a
/// channel, thread or category of one; none for anything else.
pub fn target_of(state: &AppState, place: &str) -> Option<Target> {
    let (kind, guild, id, name) = if let Some(server) = state
        .servers
        .iter()
        .find(|server| server.discord && server.id == place)
    {
        let guild = discord::parse_server(place)?;
        (Kind::Server, guild, guild, server.name.clone())
    } else {
        let (guild, channel) = discord::parse_room(place)?;
        if guild == discord::DM_GUILD
            || !state
                .servers
                .iter()
                .any(|server| discord::parse_server(&server.id) == Some(guild))
        {
            return None;
        }
        let name = state
            .rooms
            .iter()
            .find(|room| room.id == place)
            .map(|room| room.name.clone())
            .unwrap_or_default();
        (Kind::Channel, guild, channel, name)
    };
    Some(Target {
        kind,
        id: id.to_owned(),
        // One already edited keeps the name Discord gave it.
        edit: edits::get(kind, id).unwrap_or_else(|| Edit {
            was: name,
            server: guild.to_owned(),
            ..Edit::default()
        }),
    })
}

/// Edit locally…, from a place's menu: Local Edits' settings open on it.
pub fn open_edit(app: &mut App, place: &str) -> Task<Message> {
    let Some(target) = target_of(app.client.state(), place) else {
        return Task::none();
    };
    app.layout.prefs.localedit_target = Some(target);
    open(app, Extra::LocalEdits)
}

/// The file dialog for a server's icon or banner, as Custom Folder Icons
/// opens its own; what's chosen comes back as [`Setting::Picked`].
pub fn pick_file(field: Field, prefs: &Prefs) -> Task<Message> {
    let Some(target) = &prefs.localedit_target else {
        return Task::none();
    };
    let place = (target.kind, target.id.clone());
    Task::perform(
        async {
            crate::file_dialog::new()
                .set_title(tr("Choose a Picture"))
                .add_filter("PNG, JPEG, WebP, GIF", &edits::PICTURES)
                .pick_file()
                .await
                .map(|file| file.path().to_owned())
        },
        move |path| pref(Pref::LocalEdit(Setting::Picked(field, place, path))),
    )
}

/// The colour Local Edits gives a listed channel's name, by its room id.
pub fn channel_ink(room: &str) -> Option<iced::Color> {
    if !edits::on() {
        return None;
    }
    let (_, channel) = discord::parse_room(room)?;
    let colour = edits::channel_colour(channel)?;
    Some(iced::Color::from_rgb8(
        (colour >> 16) as u8,
        (colour >> 8) as u8,
        colour as u8,
    ))
}

/// Status Alerts' dialog: every friend's events, each person chosen with
/// theirs, the cooldown and the sound.
pub fn status_dialog<'a>(ctx: Ctx<'a>) -> (&'a str, &'a str, Vec<Element<'a, Message>>) {
    let theme = ctx.look.theme;
    let prefs = &ctx.layout.prefs;
    let set = |setting| pref(Pref::LocalEdit(setting));
    let friends = prefs.status_alerts_friends.unwrap_or(false);
    let mut parts: Vec<Element<'a, Message>> = vec![
        switch(
            tr("All my friends"),
            friends,
            Some(set(Setting::StatusFriends(!friends))),
        )
        .view(ctx.look),
    ];
    if friends {
        let events = friend_events(prefs);
        parts.push(form::heading(theme, tr("FOR EVERY FRIEND")));
        for (event, name) in status::EVENTS {
            let on = events & event != 0;
            parts.push(
                switch(
                    tr(name),
                    on,
                    Some(set(Setting::StatusFriendEvent(event, !on))),
                )
                .view(ctx.look),
            );
        }
    }
    parts.push(form::heading(theme, tr("PEOPLE")));
    if prefs.status_alert_people.is_empty() {
        parts.push(form::note(
            theme,
            tr("Nobody yet. Right-click someone and choose Status alerts…"),
        ));
    }
    for (user, (name, events)) in prefs.status_alert_people.iter().take(LISTED) {
        parts.push(
            row![
                form::note(theme, format!("{name} · {user}")),
                controls::action(
                    theme,
                    tr("Remove"),
                    controls::Kind::Danger,
                    Some(set(Setting::StatusRemove(user.clone()))),
                ),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center)
            .into(),
        );
        for (event, label) in status::EVENTS {
            let on = events & event != 0;
            parts.push(
                switch(
                    tr(label),
                    on,
                    Some(set(Setting::StatusPersonEvent(user.clone(), event, !on))),
                )
                .view(ctx.look),
            );
        }
    }
    parts.push(form::heading(theme, tr("COOLDOWN")));
    parts.push(
        form::field(
            theme,
            "status-alerts-cooldown",
            "0",
            prefs.status_alerts_cooldown.as_deref().unwrap_or_default(),
        )
        .padding([8.0, 10.0])
        .on_input(move |typed| set(Setting::StatusCooldown(typed)))
        .into(),
    );
    parts.push(form::note(
        theme,
        tr("Seconds after someone's alert before they notify again; 0 for none."),
    ));
    let quiet = prefs.status_alerts_dnd.unwrap_or(true);
    parts.push(
        switch(
            tr("No alerts while I'm in Do Not Disturb"),
            quiet,
            Some(set(Setting::StatusDnd(!quiet))),
        )
        .view(ctx.look),
    );
    let sound = prefs.status_alerts_sound.unwrap_or(true);
    parts.push(
        switch(
            tr("Play a sound"),
            sound,
            Some(set(Setting::StatusSound(!sound))),
        )
        .view(ctx.look),
    );
    (tr(STATUS_NAME), tr(STATUS_ABOUT), parts)
}

fn kind_name(kind: Kind) -> &'static str {
    tr(match kind {
        Kind::Server => "Server",
        Kind::Channel => "Channel",
        Kind::Role => "Role",
    })
}

/// The fields an edit of this kind has, each with its label and an
/// example.
fn fields(kind: Kind) -> &'static [(Field, &'static str, &'static str)] {
    const NAME: (Field, &str, &str) = (Field::Name, "Local name", "");
    const COLOUR: (Field, &str, &str) = (Field::Colour, "Local colour", "#ff8800");
    match kind {
        Kind::Server => &[
            NAME,
            (Field::Icon, "Local icon (picture link)", "https://…"),
            (Field::Banner, "Local banner (picture link)", "https://…"),
        ],
        Kind::Channel => &[
            NAME,
            (Field::Emoji, "Emoji or symbol before the name", "🎮"),
            COLOUR,
        ],
        Kind::Role => &[NAME, COLOUR],
    }
}

/// A kept edit's line in the list: what it's of, and what it shows as.
fn line(kind: Kind, id: &str, edit: &Edit) -> String {
    let was = if edit.was.is_empty() { id } else { &edit.was };
    let mut shown: Vec<String> = Vec::new();
    if kind == Kind::Server {
        if !edit.name.trim().is_empty() {
            shown.push(edit.name.trim().to_owned());
        }
        if !edit.icon.trim().is_empty() {
            shown.push(tr("icon").to_owned());
        }
        if !edit.banner.trim().is_empty() {
            shown.push(tr("banner").to_owned());
        }
    } else {
        if !edit.name.trim().is_empty() || !edit.emoji.trim().is_empty() {
            shown.push(edit.shown(was));
        }
        if !edit.colour.trim().is_empty() {
            shown.push(edit.colour.trim().to_owned());
        }
    }
    format!("{} · {was} → {}", kind_name(kind), shown.join(", "))
}

/// Local Edits' dialog: what's being edited with its fields, the roles of
/// its server, and every edit kept.
pub fn edits_dialog<'a>(ctx: Ctx<'a>) -> (&'a str, &'a str, Vec<Element<'a, Message>>) {
    let theme = ctx.look.theme;
    let prefs = &ctx.layout.prefs;
    let set = |setting| pref(Pref::LocalEdit(setting));
    let button = |label: &'static str, kind: controls::Kind, setting: Setting| {
        Element::from(controls::action(
            theme,
            tr(label),
            kind,
            Some(pref(Pref::LocalEdit(setting))),
        ))
    };
    let mut parts: Vec<Element<'a, Message>> = Vec::new();
    if !edits_on(prefs) {
        parts.push(form::note(
            theme,
            tr("Turn it on to show the edits: what's already kept stays."),
        ));
    }
    match &prefs.localedit_target {
        Some(target) => {
            let was = if target.edit.was.is_empty() {
                target.id.as_str()
            } else {
                target.edit.was.as_str()
            };
            parts.push(form::heading(
                theme,
                format!("{}: {was}", kind_name(target.kind).to_uppercase()),
            ));
            for &(field, label, example) in fields(target.kind) {
                let (written, id) = match field {
                    Field::Name => (&target.edit.name, "local-edit-name"),
                    Field::Icon => (&target.edit.icon, "local-edit-icon"),
                    Field::Banner => (&target.edit.banner, "local-edit-banner"),
                    Field::Colour => (&target.edit.colour, "local-edit-colour"),
                    Field::Emoji => (&target.edit.emoji, "local-edit-emoji"),
                };
                parts.push(form::note(theme, tr(label)));
                parts.push(
                    form::field(theme, id, example, written)
                        .padding([8.0, 10.0])
                        .on_input(move |typed| set(Setting::Edit(field, typed)))
                        .on_submit(set(Setting::EditSave))
                        .into(),
                );
                if matches!(field, Field::Icon | Field::Banner) {
                    parts.push(button(
                        "Choose a picture file…",
                        controls::Kind::Plain,
                        Setting::PickFile(field),
                    ));
                }
            }
            // Kept once saved: Save lights while the draft differs.
            let kept = edits::get(target.kind, &target.id);
            let unsaved = match &kept {
                Some(kept) => *kept != target.edit,
                None => !target.edit.is_empty(),
            };
            parts.push(form::note(
                theme,
                tr(
                    "Shown only on this PC once saved (Save, or Enter); Discord isn't told, and what you change on Discord starts from its own names. A field left empty stays as Discord has it. Colours are written as #rrggbb; a picture is a link or a PNG, JPEG, WebP or GIF file.",
                ),
            ));
            parts.push(
                row![
                    Element::from(controls::action(
                        theme,
                        tr("Save"),
                        controls::Kind::Primary,
                        unsaved.then(|| set(Setting::EditSave)),
                    )),
                    button("Reset", controls::Kind::Danger, Setting::EditReset),
                    button("Close", controls::Kind::Plain, Setting::EditDone),
                ]
                .spacing(8)
                .into(),
            );
            // The roles of its server, each to edit.
            let roles = ctx
                .app
                .server_roles(&discord::server_id(&target.edit.server));
            if !roles.is_empty() {
                parts.push(form::heading(theme, tr("ROLES OF THIS SERVER")));
                let mut listed = row![].spacing(6);
                for role in roles.into_iter().take(LISTED) {
                    listed = listed.push(controls::action(
                        theme,
                        role.name,
                        controls::Kind::Plain,
                        Some(set(Setting::EditPick(Kind::Role, role.id))),
                    ));
                }
                parts.push(listed.wrap().into());
            }
        }
        None => parts.push(form::note(
            theme,
            tr(
                "Right-click a server, a channel or a category and choose Edit locally… A server's roles are listed here once one of its edits is open.",
            ),
        )),
    }
    let kept = edits::all();
    parts.push(form::heading(
        theme,
        tr("EDITS: {count}").replace("{count}", &kept.len().to_string()),
    ));
    if kept.is_empty() {
        parts.push(form::note(theme, tr("None yet.")));
    }
    for (kind, id, edit) in kept.into_iter().take(LISTED) {
        parts.push(
            row![
                form::note(theme, line(kind, &id, &edit)),
                button(
                    "Edit",
                    controls::Kind::Plain,
                    Setting::EditPick(kind, id.clone())
                ),
                button(
                    "Remove",
                    controls::Kind::Danger,
                    Setting::EditRemove(kind, id)
                ),
            ]
            .spacing(8)
            .align_y(iced::Alignment::Center)
            .into(),
        );
    }
    (tr(EDITS_NAME), tr(EDITS_ABOUT), parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_start_off_and_hand_the_core_what_is_chosen() {
        let mut prefs = Prefs::default();
        assert!(!status_on(&prefs) && !edits_on(&prefs));
        assert_eq!(alerts(&prefs), None);
        assert_eq!(cards(&prefs).len(), 2);
        assert!(cards(&prefs).iter().all(|card| !card.2 && card.4.is_some()));
        prefs.status_alerts = Some(true);
        prefs
            .status_alert_people
            .insert("7".into(), ("Ann".into(), status::ONLINE));
        prefs.status_alerts_cooldown = Some("30".into());
        let handed = alerts(&prefs).expect("on");
        assert_eq!(handed.friends, 0, "every friend only once chosen");
        assert_eq!(handed.events("7", false), status::ONLINE);
        assert_eq!(handed.cooldown_ms, 30_000);
        prefs.status_alerts_friends = Some(true);
        assert_eq!(alerts(&prefs).expect("on").friends, FRIEND_EVENTS);
        prefs.status_alerts_cooldown = Some("soon".into());
        assert_eq!(alerts(&prefs).expect("on").cooldown_ms, 0);
    }

    #[test]
    fn an_events_bit_is_set_and_cleared() {
        assert_eq!(with(0, status::ONLINE, true), status::ONLINE);
        assert_eq!(
            with(status::EVERY, status::CUSTOM, false),
            status::EVERY & !status::CUSTOM
        );
    }

    #[test]
    fn each_kind_has_its_fields_and_its_line() {
        assert_eq!(fields(Kind::Server).len(), 3);
        assert!(
            fields(Kind::Channel)
                .iter()
                .any(|(field, ..)| *field == Field::Emoji)
        );
        assert!(
            !fields(Kind::Role)
                .iter()
                .any(|(field, ..)| *field == Field::Icon)
        );
        let edit = Edit {
            was: "general".into(),
            name: "chat".into(),
            emoji: "💬".into(),
            colour: "#00ff00".into(),
            ..Edit::default()
        };
        assert_eq!(
            line(Kind::Channel, "10", &edit),
            "Channel · general → 💬 chat, #00ff00"
        );
        let server = Edit {
            icon: "https://example.org/a.png".into(),
            ..Edit::default()
        };
        assert_eq!(line(Kind::Server, "1", &server), "Server · 1 → icon");
    }
}
