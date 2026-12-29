//! Eleven plug-ins in Plugins: Channel Statistics, Channel Preview,
//! Conversation Summaries, Server Hub, Local Roles, Profile Music, Undo
//! Moderation Actions, Channel Health, Preview Group Moves, Join Rush
//! Warning and Channel Templates
//! (`channel_extras.rs`, `channel_templates.rs`, `profile_music.rs`, `mod_undo.rs`,
//! `channel_health.rs`, `crowd.rs` and the core's `server_watch.rs` do their
//! work). Each is
//! off unless turned on. Their switches and settings are kept in
//! `layout.json` as `mq8b_on` and `mq8b_text`, by key.

use backcord_core::application::{Action, ModUndoInput, RUSH_JOINS, RUSH_LEAST, RUSH_MOST};
use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, widget::text};

use super::batches::{
    Backed, BatchPlugin,
    Rule::{Ask, Safe},
};
use super::extras::PluginGroup;
use super::{Pref, pref};
use crate::settings::Page;
use crate::{
    app::Message,
    ctx::Cx,
    form::{self, switch},
    layout::Prefs,
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelExtras {
    ChannelStats,
    ChannelPreview,
    Summaries,
    ServerHub,
    LocalRoles,
    ProfileMusic,
    ModUndo,
    ChannelHealth,
    MovePreview,
    JoinRush,
    ChannelTemplates,
}

impl ChannelExtras {
    pub const ALL: [ChannelExtras; 11] = [
        ChannelExtras::ChannelStats,
        ChannelExtras::ChannelPreview,
        ChannelExtras::Summaries,
        ChannelExtras::ServerHub,
        ChannelExtras::LocalRoles,
        ChannelExtras::ProfileMusic,
        ChannelExtras::ModUndo,
        ChannelExtras::ChannelHealth,
        ChannelExtras::MovePreview,
        ChannelExtras::JoinRush,
        ChannelExtras::ChannelTemplates,
    ];

    /// Its key in `mq8b_on`.
    pub fn key(self) -> &'static str {
        match self {
            ChannelExtras::ChannelStats => "channel_stats",
            ChannelExtras::ChannelPreview => "channel_preview",
            ChannelExtras::Summaries => "summaries",
            ChannelExtras::ServerHub => "server_hub",
            ChannelExtras::LocalRoles => "local_roles",
            ChannelExtras::ProfileMusic => "profile_music",
            ChannelExtras::ModUndo => "mod_undo",
            ChannelExtras::ChannelHealth => "channel_health",
            ChannelExtras::MovePreview => "move_preview",
            ChannelExtras::JoinRush => "join_rush",
            ChannelExtras::ChannelTemplates => "channel_templates",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ChannelExtras::ChannelStats => "Channel Statistics",
            ChannelExtras::ChannelPreview => "Channel Preview",
            ChannelExtras::Summaries => "Conversation Summaries",
            ChannelExtras::ServerHub => "Server Hub",
            ChannelExtras::LocalRoles => "Local Roles",
            ChannelExtras::ProfileMusic => "Profile Music",
            ChannelExtras::ModUndo => "Undo Moderation Actions",
            ChannelExtras::ChannelHealth => "Channel Health",
            ChannelExtras::MovePreview => "Preview Group Moves",
            ChannelExtras::JoinRush => "Join Rush Warning",
            ChannelExtras::ChannelTemplates => "Channel Templates",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            ChannelExtras::ChannelStats => {
                "Channel Statistics in a channel's menu: who writes most and at what hours, from the messages already loaded."
            }
            ChannelExtras::ChannelPreview => {
                "Pointing at a text channel shows its last messages beside it, from those already loaded, without opening it."
            }
            ChannelExtras::Summaries => {
                "Conversation Summaries in a channel's menu: the summaries Discord made of the channel's conversations, where the server has them."
            }
            ChannelExtras::ServerHub => {
                "Server Hub in a server's menu: its description, members online, and its hub's leaderboard and popular games, where it has one."
            }
            ChannelExtras::LocalRoles => {
                "Roles only you see, by server, with a name, a colour, a second colour for a gradient and an icon: on your profile and on your name in that server."
            }
            ChannelExtras::ProfileMusic => {
                "A song of yours, a file or an address, plays while your own profile is open, with its volume, start, loop and fade."
            }
            ChannelExtras::ModUndo => {
                "After something you do to members or to channels' permissions in BACKCORD, a bar offers Undo for ten seconds, and the server's menu keeps it for the last one. Kicks, prunes and disconnects can't be undone."
            }
            ChannelExtras::ChannelHealth => {
                "Channel Health in a server's menu: which text channels nobody writes in any more, and when BACKCORD last saw each voice channel in use. It asks Discord nothing, and says what it can't know."
            }
            ChannelExtras::MovePreview => {
                "Moving several people at once to another voice channel, by dragging them, from a menu or bringing them back, shows first who would go where: nobody moves until you press Move. A time set to bring people back waits for your click too."
            }
            ChannelExtras::JoinRush => {
                "When many people join a server you moderate within a minute, one quiet line in BACKCORD says so, at most once every ten minutes for each server. It makes no sound and does nothing to anyone."
            }
            ChannelExtras::ChannelTemplates => {
                "Channel Templates in the menu of a server where you may create channels: a set of channels written once and kept on this PC, made in one go after a preview that holds it against the server's limits."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            ChannelExtras::ChannelStats
            | ChannelExtras::ServerHub
            | ChannelExtras::ModUndo
            | ChannelExtras::ChannelHealth
            | ChannelExtras::MovePreview
            | ChannelExtras::JoinRush
            | ChannelExtras::ChannelTemplates => PluginGroup::Servers,
            ChannelExtras::ChannelPreview | ChannelExtras::Summaries => PluginGroup::Reading,
            ChannelExtras::LocalRoles | ChannelExtras::ProfileMusic => PluginGroup::Profile,
        }
    }
}

impl BatchPlugin for ChannelExtras {
    const BACKUP: &'static [Backed] = &[
        ("channel_stats", Safe, &[]),
        ("channel_preview", Safe, &[("preview_count", Safe)]),
        ("summaries", Safe, &[]),
        ("server_hub", Safe, &[]),
        ("local_roles", Safe, &[("roles:*", Safe)]),
        ("mod_undo", Safe, &[]),
        ("channel_health", Safe, &[]),
        ("move_preview", Safe, &[]),
        ("join_rush", Safe, &[("join_rush_count", Safe)]),
        ("channel_templates", Safe, &[("templates:*", Safe)]),
        (
            "profile_music",
            Safe,
            &[
                ("music_source", Ask),
                ("music_volume", Safe),
                ("music_start", Safe),
                ("music_fade", Safe),
                ("music_loop", Safe),
            ],
        ),
    ];

    fn has_settings(self) -> bool {
        matches!(
            self,
            ChannelExtras::ChannelPreview
                | ChannelExtras::LocalRoles
                | ChannelExtras::ProfileMusic
                | ChannelExtras::JoinRush
        )
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: ChannelExtras) -> bool {
    prefs.mq8b_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mq8b_text.get(key).map_or("", String::as_str)
}

/// How many joins in a minute Join Rush Warning speaks of; none while it's
/// off.
pub fn join_rush(prefs: &Prefs) -> Option<usize> {
    is_on(prefs, ChannelExtras::JoinRush).then(|| {
        let written = text_of(prefs, JOIN_RUSH_COUNT).trim().parse();
        written.unwrap_or(RUSH_JOINS).clamp(RUSH_LEAST, RUSH_MOST)
    })
}

/// Join Rush Warning's count; Channel Preview's count of messages; Profile Music's file or address,
/// volume, start, fade and "off" when it plays once; Local Roles' roles
/// of a server are kept under `ROLES` and the server's id.
pub const JOIN_RUSH_COUNT: &str = "join_rush_count";
pub const PREVIEW_COUNT: &str = "preview_count";
pub const MUSIC_SOURCE: &str = "music_source";
pub const MUSIC_VOLUME: &str = "music_volume";
pub const MUSIC_START: &str = "music_start";
pub const MUSIC_FADE: &str = "music_fade";
pub const MUSIC_LOOP: &str = "music_loop";
pub const ROLES: &str = "roles:";
/// Before a template's name, the key it's kept under; and before a server's
/// id, its menu row's.
pub const TEMPLATES: &str = "templates:";

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(ChannelExtras, bool),
    Text(String, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mq8b_on.insert(plugin.key().to_owned(), on);
            cx.keep("mq8b_on", &cx.layout.prefs.mq8b_on);
            if plugin == ChannelExtras::ModUndo {
                cx.dispatch(Action::ModUndo(ModUndoInput::On(on)));
            }
            if plugin == ChannelExtras::JoinRush {
                cx.dispatch(Action::JoinRush(join_rush(&cx.layout.prefs)));
            }
        }
        Setting::Text(key, written) => {
            let rush = key == JOIN_RUSH_COUNT;
            if written.is_empty() {
                prefs.mq8b_text.remove(&key);
            } else {
                prefs.mq8b_text.insert(key, written);
            }
            cx.keep("mq8b_text", &cx.layout.prefs.mq8b_text);
            if rush {
                cx.dispatch(Action::JoinRush(join_rush(&cx.layout.prefs)));
            }
        }
    }
}

/// A field of a dialog: its key in `mq8b_text`, what it shows empty.
fn field<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    key: String,
    example: &'a str,
) -> iced::widget::TextInput<'a, Message> {
    let id: &'static str = match key.as_str() {
        PREVIEW_COUNT => PREVIEW_COUNT,
        JOIN_RUSH_COUNT => JOIN_RUSH_COUNT,
        MUSIC_SOURCE => MUSIC_SOURCE,
        MUSIC_VOLUME => MUSIC_VOLUME,
        MUSIC_START => MUSIC_START,
        MUSIC_FADE => MUSIC_FADE,
        _ => ROLES,
    };
    let written = prefs.mq8b_text.get(&key).map_or("", String::as_str);
    form::field(theme, id, example, written)
        .on_input(move |typed| pref(Pref::ChannelExtras(Setting::Text(key.clone(), typed))))
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn channel_extras_extra(
        self,
        plugin: ChannelExtras,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = is_on(prefs, plugin);
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !on {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            ChannelExtras::ChannelPreview => {
                options.push(form::heading(theme, tr("MESSAGES SHOWN")));
                options.push(field(theme, prefs, PREVIEW_COUNT.to_owned(), "5").into());
                options.push(form::note(
                    theme,
                    tr("From 1 to 15. The messages are those BACKCORD keeps of channels opened before: a channel never opened shows nothing."),
                ));
            }
            ChannelExtras::JoinRush => {
                options.push(form::heading(theme, tr("PEOPLE JOINING IN A MINUTE")));
                options.push(field(theme, prefs, JOIN_RUSH_COUNT.to_owned(), "10").into());
                options.push(form::note(
                    theme,
                    tr("From 3 to 100. It counts only joins Discord tells BACKCORD of while it's open, in servers where you can kick, ban, time out or manage members, or see the audit log."),
                ));
            }
            ChannelExtras::LocalRoles => {
                let state = self.cx.state;
                let server = state
                    .selected
                    .as_deref()
                    .and_then(backcord_core::discord::parse_room)
                    .map(|(guild, _)| guild)
                    .filter(|guild| *guild != backcord_core::discord::DM_GUILD);
                match server {
                    Some(guild) => {
                        let name = state
                            .servers
                            .iter()
                            .find(|server| {
                                backcord_core::discord::parse_server(&server.id) == Some(guild)
                            })
                            .map_or(guild, |server| server.name.as_str());
                        options.push(form::heading(theme, tr("ROLES IN THIS SERVER")));
                        options.push(text(name.to_owned()).size(13).color(theme.secondary).into());
                        options.push(
                            field(
                                theme,
                                prefs,
                                format!("{ROLES}{guild}"),
                                "Owner #e74c3c 👑, VIP #9b59b6 #3498db",
                            )
                            .into(),
                        );
                        let roles = crate::channel_extras::roles(text_of(
                            prefs,
                            &format!("{ROLES}{guild}"),
                        ));
                        if !roles.is_empty() {
                            let names: Vec<String> = roles
                                .iter()
                                .map(|role| match &role.icon {
                                    Some(icon) => format!("{icon} {}", role.name),
                                    None => role.name.clone(),
                                })
                                .collect();
                            options.push(
                                text(t(format!("Shown: {}", names.join(" · "))))
                                    .size(13)
                                    .color(theme.secondary)
                                    .into(),
                            );
                        }
                    }
                    None => options.push(form::note(
                        theme,
                        tr("Open a channel of a server to give yourself roles there."),
                    )),
                }
                options.push(form::note(
                    theme,
                    tr("Roles apart by commas, the highest first: a name, its colour as #RRGGBB, a second colour for a gradient, and an emoji as its icon. The highest with a colour colours your name in your messages there. Only this PC shows them; Discord's roles and permissions don't change."),
                ));
            }
            ChannelExtras::ProfileMusic => {
                options.push(form::heading(theme, tr("SONG")));
                options.push(
                    field(
                        theme,
                        prefs,
                        MUSIC_SOURCE.to_owned(),
                        tr("An MP3 or Ogg file on this PC, or its https:// address"),
                    )
                    .into(),
                );
                options.push(form::heading(theme, tr("VOLUME")));
                options.push(field(theme, prefs, MUSIC_VOLUME.to_owned(), "50").into());
                options.push(form::heading(theme, tr("START AT (SECONDS)")));
                options.push(field(theme, prefs, MUSIC_START.to_owned(), "0").into());
                options.push(form::heading(theme, tr("FADE (SECONDS)")));
                options.push(field(theme, prefs, MUSIC_FADE.to_owned(), "1").into());
                let looping = text_of(prefs, MUSIC_LOOP) != "off";
                options.push(
                    switch(
                        tr("Loop"),
                        looping,
                        Some(pref(Pref::ChannelExtras(Setting::Text(
                            MUSIC_LOOP.to_owned(),
                            if looping { "off".into() } else { String::new() },
                        )))),
                    )
                    .view(self.cx.look),
                );
                options.push(form::note(
                    theme,
                    tr("Volume from 0 to 100. It plays on this PC only, while your own profile shows, and stops with a fade as it closes. A song from an address is downloaded once each time BACKCORD starts, without your account, up to 20 MB; the first 10 minutes play."),
                ));
            }
            ChannelExtras::ChannelStats
            | ChannelExtras::Summaries
            | ChannelExtras::ServerHub
            | ChannelExtras::ModUndo
            | ChannelExtras::ChannelHealth
            | ChannelExtras::MovePreview
            | ChannelExtras::ChannelTemplates => {}
        }
        (tr(plugin.name()), tr(plugin.about()), options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_one_starts_off_with_a_key_of_its_own() {
        let mut prefs = Prefs::default();
        let mut keys: Vec<&str> = ChannelExtras::ALL
            .iter()
            .map(|plugin| plugin.key())
            .collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), ChannelExtras::ALL.len());
        for plugin in ChannelExtras::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mq8b_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
