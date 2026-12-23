//! Content & Social and Activity Privacy: the Discord account's privacy
//! settings, which Discord keeps for all its devices.

use backcord_core::chat::privacy::{
    ActivityDefault, FROM_EVERYONE, FROM_FRIENDS_OF_FRIENDS, FROM_SERVER_MEMBERS, MediaFrom,
    ProfileVisibility, Redaction, SpamFilter,
};
use backcord_core::{application::Action, chat::PrivacyChange};
use iced::{Element, widget::column};

use crate::settings::{Event, Page, Settings};
use crate::{
    app::Message,
    controls::{Kind, action},
    ctx::Cx,
    form::{self, Choice, switch},
};

/// What's done on the privacy pages.
#[derive(Clone, Debug)]
pub enum PrivacyEvent {
    /// A change sent as it is.
    Change(PrivacyChange),
    /// "Allow DMs from other server members" flipped: Discord asks whether
    /// it goes for the servers joined already too.
    AskDms(bool),
    /// The answer: for the servers already joined too, or not; none closes
    /// the question.
    AnswerDms(Option<bool>),
}

fn message(event: PrivacyEvent) -> Message {
    Message::Settings(Event::Privacy(event))
}

fn change(change: PrivacyChange) -> Message {
    message(PrivacyEvent::Change(change))
}

impl Settings {
    pub(in crate::settings) fn privacy_event(&mut self, event: PrivacyEvent, cx: &mut Cx<'_>) {
        match event {
            PrivacyEvent::Change(change) => cx.dispatch(Action::Privacy(change)),
            PrivacyEvent::AskDms(allowed) => self.dms_question = Some(allowed),
            PrivacyEvent::AnswerDms(answer) => {
                let asked = self.dms_question.take();
                if let (Some(allowed), Some(existing)) = (asked, answer) {
                    // The core fills in the servers joined already.
                    cx.dispatch(Action::Privacy(PrivacyChange::DmsInNewServers {
                        allowed,
                        existing: existing.then(Vec::new),
                    }));
                }
            }
        }
    }
}

/// A radio list of titles alone.
fn plain<'a>(titles: &[&'static str]) -> Vec<Choice<'a>> {
    titles
        .iter()
        .map(|title| Choice {
            title: backcord_iced_kit::i18n::tr(title).into(),
            description: "".into(),
            colour: None,
            offered: true,
        })
        .collect()
}

const REDACTIONS: [Redaction; 3] = [Redaction::Show, Redaction::Blur, Redaction::Block];

impl<'a> Page<'a> {
    pub(in crate::settings) fn privacy_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let privacy = &*self.cx.state.discord_privacy;
        let linked = self.linked();
        let locked = backcord_iced_kit::i18n::tr("Link a Discord account first.");
        let mut parts = vec![
            form::title(theme, backcord_iced_kit::i18n::tr("Content & Social")),
            form::note(
                theme,
                if linked {
                    backcord_iced_kit::i18n::tr(
                        "Your Discord account keeps these settings, so they're the same in Discord's apps.",
                    )
                } else {
                    backcord_iced_kit::i18n::tr(
                        "Your Discord account keeps these settings. Link one to change them.",
                    )
                },
            ),
            form::heading(theme, backcord_iced_kit::i18n::tr("SOCIAL PERMISSIONS")),
        ];
        let dms = !privacy.dms_off_in_new_servers;
        parts.push(
            switch(
                backcord_iced_kit::i18n::tr("Allow DMs from other server members"),
                dms,
                linked.then(|| message(PrivacyEvent::AskDms(!dms))),
            )
            .description(backcord_iced_kit::i18n::tr(
                "Applies to servers you join from now on. Each server's own choice is in its menu, under Privacy Settings.",
            ))
            .locked(locked)
            .view(look),
        );
        if self.s.dms_question.is_some() {
            parts.push(form::card(
                theme,
                column![
                    form::heading(theme, backcord_iced_kit::i18n::tr("Server Privacy")),
                    form::note(
                        theme,
                        backcord_iced_kit::i18n::tr(
                            "Do you want to also apply this change to all your existing servers? You can also disable direct messages on individual servers by visiting that server's settings page.",
                        ),
                    ),
                    form::buttons([
                        // Cancel changes nothing: the switch stays as it is.
                        action(
                            theme,
                            backcord_iced_kit::i18n::tr("Cancel"),
                            Kind::Plain,
                            Some(message(PrivacyEvent::AnswerDms(None))),
                        )
                        .into(),
                        action(
                            theme,
                            backcord_iced_kit::i18n::tr("No"),
                            Kind::Plain,
                            Some(message(PrivacyEvent::AnswerDms(Some(false)))),
                        )
                        .into(),
                        action(
                            theme,
                            backcord_iced_kit::i18n::tr("Yes"),
                            Kind::Primary,
                            Some(message(PrivacyEvent::AnswerDms(Some(true)))),
                        )
                        .into(),
                    ]),
                ]
                .spacing(8),
            ));
        }
        parts.push(form::heading(
            theme,
            backcord_iced_kit::i18n::tr("FRIEND REQUESTS"),
        ));
        parts.push(form::note(
            theme,
            backcord_iced_kit::i18n::tr("Control who can send you friend requests."),
        ));
        let sources = privacy.friend_sources;
        let everyone = sources & FROM_EVERYONE == FROM_EVERYONE;
        parts.push(
            switch(
                backcord_iced_kit::i18n::tr("Everyone"),
                everyone,
                linked.then(|| {
                    change(PrivacyChange::FriendSources(if everyone {
                        FROM_FRIENDS_OF_FRIENDS | FROM_SERVER_MEMBERS
                    } else {
                        FROM_EVERYONE
                    }))
                }),
            )
            .locked(locked)
            .view(look),
        );
        for (label, flag, note) in [
            ("Friends of friends", FROM_FRIENDS_OF_FRIENDS, ""),
            (
                "Server members",
                FROM_SERVER_MEMBERS,
                "Server members can only send you friend requests from servers where you also allow Direct Messages.",
            ),
        ] {
            let on = sources & flag != 0;
            parts.push(
                switch(
                    backcord_iced_kit::i18n::tr(label),
                    on,
                    // Everyone takes both.
                    (linked && !everyone)
                        .then(|| change(PrivacyChange::FriendSources(sources ^ flag))),
                )
                .description(backcord_iced_kit::i18n::tr(note))
                .locked(if linked {
                    backcord_iced_kit::i18n::tr("Everyone already includes them.")
                } else {
                    locked
                })
                .view(look),
            );
        }
        parts.push(form::heading(
            theme,
            backcord_iced_kit::i18n::tr("SPAM FILTERS"),
        ));
        parts.push(form::note(
            theme,
            backcord_iced_kit::i18n::tr(
                "Discord can filter out some messages that contain spam. These messages go to your Spam inbox.",
            ),
        ));
        let spams = [SpamFilter::All, SpamFilter::NonFriends, SpamFilter::Off];
        parts.push(form::options(
            theme,
            plain(&[
                "Filter all spam",
                "Filter messages from non-friends (Recommended)",
                "Don't filter spam",
            ]),
            spams.iter().position(|spam| *spam == privacy.spam),
            linked,
            move |index| change(PrivacyChange::Spam(spams[index])),
        ));
        parts.push(form::heading(
            theme,
            backcord_iced_kit::i18n::tr("SENSITIVE CONTENT FILTERS"),
        ));
        parts.push(form::note(
            theme,
            backcord_iced_kit::i18n::tr(
                "Mature Sexual Media: helps detect image-based media that may contain sexually explicit or suggestive material involving adults.",
            ),
        ));
        for (label, from) in [
            ("Direct messages from friends", MediaFrom::FriendDms),
            ("Direct messages from others", MediaFrom::OtherDms),
            ("Messages in server channels", MediaFrom::Servers),
        ] {
            parts.push(form::heading(theme, backcord_iced_kit::i18n::tr(label)));
            parts.push(form::options(
                theme,
                plain(&["Show", "Blur", "Block"]),
                REDACTIONS
                    .iter()
                    .position(|redaction| *redaction == privacy.media[from as usize]),
                linked,
                move |index| change(PrivacyChange::Media(from, REDACTIONS[index])),
            ));
        }
        let adult_commands = privacy.nsfw_commands_in_dms;
        parts.push(
            switch(
                backcord_iced_kit::i18n::tr("Age-restricted app commands in direct messages"),
                adult_commands,
                linked.then(|| change(PrivacyChange::NsfwCommandsInDms(!adult_commands))),
            )
            .description(backcord_iced_kit::i18n::tr(
                "Apps offer them in your DMs, if Discord knows you as an adult.",
            ))
            .locked(locked)
            .view(look),
        );
        parts.push(form::heading(
            theme,
            backcord_iced_kit::i18n::tr("PROFILE PRIVACY"),
        ));
        parts.push(form::note(
            theme,
            backcord_iced_kit::i18n::tr("Share my full profile with"),
        ));
        let profiles = [
            ProfileVisibility::FriendsAndAllServers,
            ProfileVisibility::FriendsAndSmallServers,
            ProfileVisibility::FriendsOnly,
        ];
        let described = |title: &'static str, description: &'static str| Choice {
            title: backcord_iced_kit::i18n::tr(title).into(),
            description: backcord_iced_kit::i18n::tr(description).into(),
            colour: None,
            offered: true,
        };
        parts.push(form::options(
            theme,
            vec![
                described(
                    "Friends & All Servers",
                    "Your full profile is visible to friends and any server you join.",
                ),
                described(
                    "Friends & Small Servers Only",
                    "Your full profile is visible to friends and any server you join with 200 or fewer members. Everyone else sees a limited version.",
                ),
                described(
                    "Friends Only",
                    "Your full profile is visible to friends. Everyone else sees a limited version.",
                ),
            ],
            profiles.iter().position(|shown| *shown == privacy.profile),
            linked,
            move |index| change(PrivacyChange::Profile(profiles[index])),
        ));
        parts.extend(self.homed_plugins(crate::settings::Section::Privacy));
        form::page(parts)
    }

    pub(in crate::settings) fn activity_privacy_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let state = self.cx.state;
        let privacy = &*state.discord_privacy;
        let linked = self.linked();
        let locked = backcord_iced_kit::i18n::tr("Link a Discord account first.");
        let mut parts = vec![
            form::title(theme, backcord_iced_kit::i18n::tr("Activity Privacy")),
            form::heading(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Automatically share my activity when joining a server",
                ),
            ),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr("Your activity is always shared with your friends."),
            ),
        ];
        let defaults = [
            ActivityDefault::All,
            ActivityDefault::Small,
            ActivityDefault::None,
        ];
        parts.push(form::options(
            theme,
            plain(&[
                "Share in all servers",
                "Share in servers with 200 or fewer members",
                "Do not share in any servers",
            ]),
            defaults
                .iter()
                .position(|default| *default == privacy.activity_default),
            linked,
            move |index| change(PrivacyChange::ActivityDefault(defaults[index])),
        ));
        let servers: Vec<_> = state
            .servers
            .iter()
            .filter(|server| server.discord)
            .collect();
        if !servers.is_empty() {
            parts.push(form::heading(
                theme,
                backcord_iced_kit::i18n::tr("SHARE IN"),
            ));
            for server in servers {
                let guild = backcord_core::discord::parse_server(&server.id).unwrap_or(&server.id);
                let shared = privacy.activity_shared_in(guild);
                parts.push(
                    switch(
                        server.name.as_str(),
                        shared,
                        linked.then(|| {
                            change(PrivacyChange::ActivityIn {
                                server: server.id.clone(),
                                shared: !shared,
                            })
                        }),
                    )
                    .view(look),
                );
            }
        }
        parts.push(form::heading(
            theme,
            backcord_iced_kit::i18n::tr("ACTIVITY JOINING"),
        ));
        parts.push(form::note(
            theme,
            backcord_iced_kit::i18n::tr(
                "Some games allow users to join the game you're playing when viewing your activity.",
            ),
        ));
        parts.push(
            switch(
                backcord_iced_kit::i18n::tr("Allow friends to join my game"),
                privacy.party_friends,
                linked.then(|| change(PrivacyChange::PartyFriends(!privacy.party_friends))),
            )
            .description(backcord_iced_kit::i18n::tr(
                "Allows friends to join without sending a request.",
            ))
            .locked(locked)
            .view(look),
        );
        parts.push(
            switch(
                backcord_iced_kit::i18n::tr("Allow voice channel participants to join my game"),
                privacy.party_voice,
                linked.then(|| change(PrivacyChange::PartyVoice(!privacy.party_voice))),
            )
            .description(backcord_iced_kit::i18n::tr(
                "Allow anyone in a shared voice channel to join my game without sending a request. This feature only works in non-Community enabled servers.",
            ))
            .locked(locked)
            .view(look),
        );
        form::page(parts)
    }
}
