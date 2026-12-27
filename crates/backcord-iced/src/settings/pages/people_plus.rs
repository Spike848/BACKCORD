//! People plug-ins from Testcord's list, in Plugins › People and friends:
//! User PFP, Edit Users, Disguise, Friend Tags, Streaks, User Messages
//! Pronouns, Message Listening Cover, Server Profiles Toolbox, Account Panel
//! Server Profile, I Remember You and Birthdays. Their switches, kept in
//! `layout.json` (`people_plus`), and what they hand the core
//! (`backcord_discord::people_plus`). Each starts off, and all of it stays
//! on this PC.

use std::collections::BTreeMap;

use backcord_core::backcord_discord::people_plus as plus;
use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::Pref;
use crate::{
    app::Message,
    ctx::{Ctx, Cx, Pref as Shown, Request},
    form,
    layout::Prefs,
    settings::Extra,
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    UserPfp,
    EditUsers,
    Disguise,
    FriendTags,
    Streaks,
    Pronouns,
    ListeningCover,
    ServerProfilesToolbox,
    AccountServerProfile,
    RememberYou,
    BetterImageEditor,
    UnlockedAvatarZoom,
    Birthdays,
}

/// Every one, in the order Plugins lists them.
pub const ALL: [Switch; 13] = [
    Switch::UserPfp,
    Switch::EditUsers,
    Switch::Disguise,
    Switch::FriendTags,
    Switch::Streaks,
    Switch::Pronouns,
    Switch::ListeningCover,
    Switch::ServerProfilesToolbox,
    Switch::AccountServerProfile,
    Switch::RememberYou,
    Switch::BetterImageEditor,
    Switch::UnlockedAvatarZoom,
    Switch::Birthdays,
];

impl Switch {
    /// Its key in `layout.json`'s `people_plus`.
    pub fn key(self) -> &'static str {
        match self {
            Switch::UserPfp => "user_pfp",
            Switch::EditUsers => "edit_users",
            Switch::Disguise => "disguise",
            Switch::FriendTags => "friend_tags",
            Switch::Streaks => "streaks",
            Switch::Pronouns => "user_messages_pronouns",
            Switch::ListeningCover => "message_listening_cover",
            Switch::ServerProfilesToolbox => "server_profiles_toolbox",
            Switch::AccountServerProfile => "account_panel_server_profile",
            Switch::RememberYou => "i_remember_you",
            Switch::BetterImageEditor => "better_image_editor",
            Switch::UnlockedAvatarZoom => "unlocked_avatar_zoom",
            Switch::Birthdays => "birthdays",
        }
    }

    /// Whether it's on in `prefs`.
    pub fn on(self, prefs: &Prefs) -> bool {
        on_in(&prefs.people_plus, self)
    }

    /// Its card's name and what it does, in English for the window to
    /// translate.
    pub(crate) fn card(self) -> (&'static str, &'static str) {
        match self {
            Switch::UserPfp => (
                "User PFP",
                "Adds Local avatar to people's menus, yours too: a picture link of your choice (a GIF moves) shown as their avatar everywhere in BACKCORD, only to you.",
            ),
            Switch::EditUsers => (
                "Edit Users",
                "Adds Local avatar and Local banner to people's menus: pictures of your choice in place of theirs, only here. Local Nicknames changes their name.",
            ),
            Switch::Disguise => (
                "Disguise",
                "Adds Disguise to people's menus: they show with the name and avatar of another person you choose, by their user ID, only to you.",
            ),
            Switch::FriendTags => (
                "Friend Tags",
                "Adds Friend tags to people's menus: tags of your own, separated by commas. In the quick switcher (Ctrl+K), & and a tag lists the people with it.",
            ),
            Switch::Streaks => (
                "Streaks",
                "Beside a DM in the list, a flame with how many days in a row you and the other person both wrote there, as BACKCORD saw it.",
            ),
            Switch::Pronouns => (
                "User Messages Pronouns",
                "Beside the author's name on messages, their pronouns, as their profile said when you last opened it.",
            ),
            Switch::ListeningCover => (
                "Message Listening Cover",
                "Beside the author's name on messages, the cover of the album they're listening to on Spotify right now.",
            ),
            Switch::ServerProfilesToolbox => (
                "Server Profiles Toolbox",
                "The profile editor gets a Profile Toolbox: Copy Profile, Paste Profile and, in a server's profile, Reset Server Profile, so name, pronouns and bio go from one profile to another.",
            ),
            Switch::AccountServerProfile => (
                "Account Panel Server Profile",
                "A right click on your name in the account panel, at the bottom left, opens your profile as the server you're in shows it.",
            ),
            Switch::RememberYou => (
                "I Remember You",
                "Keeps on this PC everyone and every server your account had among its friends, DMs and servers, with their names, in case one is lost: its settings list them.",
            ),
            Switch::BetterImageEditor => (
                "Better Image Editor",
                "Changing an avatar or banner opens on the last picture you chose, framed as you left it, for each profile.",
            ),
            Switch::UnlockedAvatarZoom => (
                "Unlocked Avatar Zoom",
                "Framing a new avatar or banner zooms in up to 12 times rather than 3, for a small part of a large picture.",
            ),
            Switch::Birthdays => (
                "Birthdays",
                "Adds Birthday to people's menus: write the day and it shows on their profile, and BACKCORD reminds you when it comes. Its settings list the next ones. Kept only on this PC.",
            ),
        }
    }

    /// Whether the timeline's rows draw it, so they're made again.
    fn in_rows(self) -> bool {
        matches!(
            self,
            Switch::UserPfp
                | Switch::EditUsers
                | Switch::Disguise
                | Switch::Pronouns
                | Switch::ListeningCover
        )
    }
}

/// Whether `switch` is on in the kept switches.
fn on_in(kept: &BTreeMap<String, bool>, switch: Switch) -> bool {
    kept.get(switch.key()).copied().unwrap_or(false)
}

/// A switch flipped, as `Pref::PeoplePlus` carries it.
#[derive(Clone, Copy, Debug)]
pub struct Setting(pub Switch, pub bool);

/// Hands the core what it decides, as `prefs` keeps them: each off
/// unless turned on.
pub fn apply(prefs: &Prefs) {
    let on = |switch: Switch| switch.on(prefs);
    plus::set_on(
        on(Switch::UserPfp) || on(Switch::EditUsers),
        on(Switch::EditUsers),
        on(Switch::Disguise),
        on(Switch::FriendTags),
        on(Switch::Streaks),
    );
    plus::set_remember(on(Switch::RememberYou));
    plus::set_birthdays(on(Switch::Birthdays));
}

/// Flips one, keeps it, and hands the core what changed.
pub fn change(Setting(switch, on): Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    prefs.people_plus.insert(switch.key().to_owned(), on);
    let kept = prefs.people_plus.clone();
    cx.keep("people_plus", kept);
    apply(&cx.layout.prefs);
    if switch.in_rows() {
        cx.request(Request::Changed(Shown::Rows));
    }
    if matches!(
        switch,
        Switch::Streaks | Switch::UserPfp | Switch::EditUsers | Switch::Disguise
    ) {
        cx.request(Request::Changed(Shown::Lists));
        // The names and pictures the messages shown hold.
        cx.dispatch(backcord_core::application::Action::RenderAgain);
    }
}

/// Their switches on Plugins: each card's name, what it does, whether it's
/// on, what flips it, and the settings its gear opens.
pub fn cards(prefs: &Prefs) -> Vec<(&'static str, &'static str, bool, Pref, Option<Extra>)> {
    ALL.into_iter()
        .map(|switch| {
            let (name, about) = switch.card();
            let on = switch.on(prefs);
            (
                tr(name),
                tr(about),
                on,
                Pref::PeoplePlus(Setting(switch, !on)),
                match switch {
                    Switch::RememberYou => Some(Extra::RememberYou),
                    Switch::Birthdays => Some(Extra::Birthdays),
                    _ => None,
                },
            )
        })
        .collect()
}

/// The most of each list I Remember You's dialog shows.
const SHOWN: usize = 200;

/// I Remember You's dialog: who and which servers it kept, those no longer
/// among this account's friends, DMs and servers first.
/// None is `kept` while it's being read.
pub fn dialog<'a>(
    ctx: Ctx<'a>,
    kept: Option<&plus::Memory>,
) -> (&'a str, &'a str, Vec<Element<'a, Message>>) {
    let theme = ctx.look.theme;
    let state = ctx.state;
    let about = tr(Switch::RememberYou.card().1);
    let person_here = |id: &str| {
        state.discord_friends.iter().any(|friend| friend == id)
            || state
                .rooms
                .iter()
                .any(|room| room.person.as_deref() == Some(id))
    };
    let server_here = |id: &str| {
        state
            .servers
            .iter()
            .any(|server| server.id == backcord_core::discord::server_id(id))
    };
    let mut parts: Vec<Element<'a, Message>> = Vec::new();
    if !Switch::RememberYou.on(&ctx.layout.prefs) {
        parts.push(form::note(
            theme,
            tr("Turn it on to start keeping them: what's already kept stays."),
        ));
    }
    let Some(memory) = kept else {
        parts.push(form::note(theme, tr("Reading…")));
        return (tr("I Remember You"), about, parts);
    };
    for (heading, kept, here) in [
        (
            tr("PEOPLE: {count}"),
            &memory.people,
            &person_here as &dyn Fn(&str) -> bool,
        ),
        (tr("SERVERS: {count}"), &memory.servers, &server_here),
    ] {
        parts.push(form::heading(
            theme,
            heading.replace("{count}", &kept.len().to_string()),
        ));
        let mut listed: Vec<(bool, &String, &plus::Remembered)> = kept
            .iter()
            .map(|(id, remembered)| (here(id), id, remembered))
            .collect();
        listed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.name.cmp(&b.2.name)));
        if listed.is_empty() {
            parts.push(form::note(theme, tr("None yet.")));
        }
        for (here, id, remembered) in listed.into_iter().take(SHOWN) {
            parts.push(form::note(theme, line(remembered, id, here)));
        }
    }
    (tr("I Remember You"), about, parts)
}

/// A remembered person's or server's line: name, username and id, and
/// whether it's gone.
fn line(remembered: &plus::Remembered, id: &str, here: bool) -> String {
    let username = remembered
        .username
        .as_ref()
        .map(|username| format!(" ({username})"))
        .unwrap_or_default();
    let gone = if here {
        String::new()
    } else {
        format!(" · {}", tr("no longer here"))
    };
    format!("{}{username} · {id}{gone}", remembered.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_switch_starts_off_and_keeps_its_own_key() {
        let mut prefs = Prefs::default();
        for switch in ALL {
            assert!(!switch.on(&prefs), "{switch:?} starts off");
            prefs.people_plus.insert(switch.key().to_owned(), true);
            assert!(switch.on(&prefs));
        }
        let mut keys: Vec<_> = ALL.map(Switch::key).to_vec();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), ALL.len(), "a key each");
        assert_eq!(cards(&prefs).len(), ALL.len());
    }

    #[test]
    fn a_remembered_line_says_who_and_whether_theyre_gone() {
        let ann = plus::Remembered {
            name: "Ann".into(),
            username: Some("ann".into()),
            ..plus::Remembered::default()
        };
        assert_eq!(line(&ann, "1", true), "Ann (ann) · 1");
        assert!(line(&ann, "1", false).ends_with("no longer here"));
    }
}
