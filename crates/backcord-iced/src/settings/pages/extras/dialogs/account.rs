//! The dialogs of the plug-ins about this account: its status, activity and
//! profile, and what others are told of it.

use super::{column, *};

impl<'a> Page<'a> {
    pub(super) fn emulate_platforms_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let chosen = prefs.emulated_platform.unwrap_or(0);
        let mut options = vec![
            form::heading(theme, tr("PLATFORM TO EMULATE")),
            form::note(
                theme,
                tr(
                    "Discord sees you on it from your next start. Saying you're on a platform you aren't on may get your account flagged: use it at your own risk.",
                ),
            ),
        ];
        for indices in PLATFORM_ROWS {
            let names = indices.map(|index| tr(PLATFORM_NAMES[index]));
            let current = indices
                .iter()
                .position(|index| *index == chosen)
                .unwrap_or(usize::MAX);
            options.push(choices(theme, &names, current, move |at| {
                pref(Pref::EmulatedPlatform(indices[at]))
            }));
        }
        (
            tr("Emulate Platforms"),
            tr(
                "Chooses the platform Discord sees you on: only the system and client names your connection sends change, as Testcord's do. Where people are online shows with Platform Indicators.",
            ),
            options,
        )
    }

    pub(super) fn larp_cord_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let button = prefs.larpcord_button.unwrap_or(true);
        (
            tr("LarpCord"),
            tr(
                "How your own account shows on this computer, edited in one panel. Nothing is sent to Discord.",
            ),
            vec![
                switch(
                    tr("Show the pencil button"),
                    button,
                    Some(pref(Pref::LarpCordButton(!button))),
                )
                .description(tr(
                    "A pencil on the title bar, by the Inbox, opens the LarpCord panel.",
                ))
                .view(look),
                form::buttons(vec![
                    action(
                        theme,
                        tr("Open LarpCord"),
                        Kind::Primary,
                        Some(Message::LarpCord(crate::larpcord::Event::Open)),
                    )
                    .into(),
                ]),
            ],
        )
    }

    pub(super) fn stream_proof_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let mut options = vec![
            form::heading(theme, tr("BUTTON LOCATION")),
            choices_within(
                theme,
                &LOCATIONS.map(tr),
                prefs.stream_proof_location.unwrap_or(DEFAULT_LOCATION),
                480.0,
                |index| pref(Pref::StreamProofLocation(index)),
            ),
        ];
        options.extend(self.stream_proof_options());
        (
            tr("Stream Proof"),
            tr(
                "Hides messages on your screen while you stream, until you show one. Turn it on and off with its button.",
            ),
            options,
        )
    }

    pub(super) fn badge_spoofer_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        use backcord_core::badge_spoofer::{BADGES, BOOSTS, HOUSES, NITRO};
        let settings = prefs.badge_spoofer();
        let boxed = |label: &'static str, ticked: bool, press: Pref| -> Element<'a, Message> {
            crate::widgets::press::press(
                tr(label),
                crate::widgets::press::Role::Switch(ticked),
                theme.text,
                Some(pref(press.clone())),
            )
            .round(4.0, -1.0)
            .wrap(
                button(
                    row![
                        look.checkbox(ticked, false),
                        text(tr(label))
                            .size(14)
                            .color(theme.text)
                            .width(Length::Fill)
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .padding(0)
                .width(Length::Fill)
                .on_press(pref(press))
                .style(|_, _| iced::widget::button::Style::default()),
            )
        };
        // Two to a row, in their list's order.
        let grid = |labels: Vec<Element<'a, Message>>| -> Element<'a, Message> {
            let mut rows = column![].spacing(10);
            let mut labels = labels.into_iter();
            while let Some(first) = labels.next() {
                let second = labels
                    .next()
                    .unwrap_or_else(|| Space::new().width(Length::Fill).into());
                rows = rows.push(row![first, second].spacing(12));
            }
            rows.into()
        };
        let levels = |list: &'static [backcord_core::badge_spoofer::Spoofable],
                      mask: u16,
                      make: fn(usize, bool) -> Pref| {
            list.iter()
                .enumerate()
                .map(|(index, badge)| {
                    let ticked = backcord_core::badge_spoofer::BadgeSpoofer::picked(mask, index);
                    boxed(badge.label, ticked, make(index, !ticked))
                })
                .collect::<Vec<_>>()
        };
        let tick = |index: usize| -> Element<'a, Message> {
            let ticked = settings.has(index);
            crate::widgets::press::press(
                tr(BADGES[index].label),
                crate::widgets::press::Role::Switch(ticked),
                theme.text,
                Some(pref(Pref::SpoofedBadge(index, !ticked))),
            )
            .round(4.0, -1.0)
            .wrap(
                button(
                    row![
                        look.checkbox(ticked, false),
                        text(tr(BADGES[index].label))
                            .size(14)
                            .color(theme.text)
                            .width(Length::Fill)
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .padding(0)
                .width(Length::Fill)
                .on_press(pref(Pref::SpoofedBadge(index, !ticked)))
                .style(|_, _| iced::widget::button::Style::default()),
            )
        };
        let mut options = vec![
            form::heading(theme, tr("BADGES")),
            form::note(
                theme,
                tr("Your profile shows them in Discord's order, with Discord's own pictures."),
            ),
        ];
        // Two to a row, in Discord's order down each row.
        let mut ticks = column![].spacing(10);
        for pair in (0..BADGES.len()).collect::<Vec<_>>().chunks(2) {
            let second: Element<'a, Message> = match pair.get(1) {
                Some(index) => tick(*index),
                None => Space::new().width(Length::Fill).into(),
            };
            ticks = ticks.push(row![tick(pair[0]), second].spacing(12));
        }
        options.push(ticks.into());
        options.push(form::heading(theme, tr("HYPESQUAD HOUSE")));
        options.push(grid(levels(&HOUSES, settings.house, Pref::SpoofedHouse)));
        options.push(form::heading(theme, tr("NITRO")));
        options.push(grid(levels(&NITRO, settings.nitro, Pref::SpoofedNitro)));
        options.push(form::heading(theme, tr("SERVER BOOSTER")));
        options.push(grid(levels(&BOOSTS, settings.boost, Pref::SpoofedBoost)));
        options.push(
            switch(
                tr("Show my real badges too"),
                settings.keep_real,
                Some(pref(Pref::SpoofRealBadges(!settings.keep_real))),
            )
            .description(tr("The badges your profile really has stay beside those chosen. Chosen house, Nitro or boost badges take the place of your own of that kind."))
            .view(look),
        );
        (
            tr("Badge Spoofer"),
            tr(
                "Shows the Discord badges you choose on your own profile, as if you had them. Only you see them, in BACKCORD on this computer: nothing is sent to Discord.",
            ),
            options,
        )
    }

    pub(super) fn plugin_console_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let lines = backcord_core::plugins::console();
        let shown = if lines.is_empty() {
            tr("Nothing yet: what plugins print, and their errors, show here.").to_owned()
        } else {
            lines[lines.len().saturating_sub(200)..].join("\n")
        };
        (
            tr("Plugin Console"),
            tr("What custom plugins print, and their errors, newest last."),
            vec![
                text(shown).size(13).color(theme.text).into(),
                form::buttons([action(
                    theme,
                    tr("Clear"),
                    Kind::Plain,
                    Some(Message::Settings(Event::PluginConsoleClear)),
                )
                .into()]),
            ],
        )
    }

    pub(super) fn status_cycler_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        use crate::status_cycler::{Event as Cycle, MINUTES, MOST};
        let cycle = |event| Message::StatusCycler(event);
        let statuses = prefs.status_cycler_statuses.clone().unwrap_or_default();
        let full = statuses.len() >= MOST;
        let draft: &'a str = &self.s.status_draft;
        let mut options = vec![form::heading(theme, tr("STATUSES"))];
        for (index, status) in statuses.iter().enumerate() {
            options.push(
                row![
                    text(status.clone())
                        .size(14)
                        .color(theme.text)
                        .width(Length::Fill)
                        .wrapping(text::Wrapping::WordOrGlyph),
                    look.icon_button(
                        Icon::Trash,
                        tr("Remove"),
                        pref(Pref::StatusCyclerRemove(index))
                    )
                    .size(32.0, 18),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
            );
        }
        let adding = !full && !draft.trim().is_empty();
        options.push(form::beside(
            form::field(theme, "status-cycler-draft", tr("A status to add"), draft)
                .on_input(move |typed| cycle(Cycle::Draft(typed)))
                .on_submit(cycle(Cycle::Add)),
            action(
                theme,
                tr("Add"),
                Kind::Primary,
                adding.then(|| cycle(Cycle::Add)),
            ),
        ));
        let names = MINUTES.map(|minutes| match minutes {
            1 => tr("1 minute"),
            2 => tr("2 minutes"),
            5 => tr("5 minutes"),
            10 => tr("10 minutes"),
            _ => tr("30 minutes"),
        });
        let chosen = prefs.status_cycler_minutes.unwrap_or(5);
        let current = MINUTES.iter().position(|m| *m == chosen).unwrap_or(2);
        options.push(form::heading(theme, tr("CHANGES EVERY")));
        options.push(choices_within(theme, &names, current, 480.0, |at| {
            pref(Pref::StatusCyclerMinutes(MINUTES[at]))
        }));
        options.push(form::note(
            theme,
            tr("Up to 20 statuses. The status goes through Discord, so everyone sees it change; a minute is the shortest wait, as faster looks like a selfbot."),
        ));
        (
            tr("Status Cycler"),
            tr(
                "Your custom status changes to the next of the statuses you list, every few minutes, round and round.",
            ),
            options,
        )
    }

    pub(super) fn custom_activity_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let kept = prefs.custom_activity_data.as_ref();
        let data = kept.cloned().unwrap_or_default();
        let field = |at: usize| -> Element<'a, Message> {
            let (id, heading, placeholder) = ACTIVITY_FIELDS[at];
            column![
                form::heading(theme, tr(heading)),
                form::field(theme, id, tr(placeholder), activity_text(kept, at))
                    .padding([8.0, 10.0])
                    .on_input(move |typed| pref(Pref::CustomActivityText(at, typed))),
            ]
            .spacing(6)
            .width(Length::Fill)
            .into()
        };
        let pair = |left: usize, right: usize| -> Element<'a, Message> {
            row![field(left), field(right)].spacing(12).into()
        };
        let kind = ACTIVITY_KINDS
            .iter()
            .position(|(_, kind)| *kind == data.kind)
            .unwrap_or(0);
        // How others see it: Discord's card, and its buttons.
        let mut preview: Vec<Element<'a, Message>> = Vec::new();
        match &self.s.activity_preview {
            Some(shown) => {
                let inks = crate::profile::look::Inks::new(theme, None, theme.panel);
                preview.push(crate::profile::activity::activity_card_view(
                    self.cx, shown, &inks, None,
                ));
            }
            None => preview.push(form::note(theme, tr("Write a name to see it."))),
        }
        let mut what = vec![choices_within(
            theme,
            &ACTIVITY_KINDS.map(|(name, _)| tr(name)),
            kind,
            CARD_CHOICES,
            |at| pref(Pref::CustomActivityKind(ACTIVITY_KINDS[at].1)),
        )];
        if data.kind == 1 {
            what.push(field(6));
        }
        let mut times = vec![choices_within(
            theme,
            &ACTIVITY_TIMES.map(tr),
            usize::from(data.times.min(3)),
            CARD_CHOICES,
            |at| pref(Pref::CustomActivityTimes(at as u8)),
        )];
        if data.times == 3 {
            times.push(pair(7, 8));
        }
        (
            tr("Custom Activity"),
            tr(
                "Shows a Rich Presence you make on your profile: a game, a stream, music, a show or a match, with two lines, times, pictures, a party and two buttons.",
            ),
            vec![
                setting_card(theme, tr("Preview"), None, preview),
                setting_card(
                    theme,
                    tr("Activity"),
                    Some(tr(
                        "It shows while Activity Privacy shares the game you play, before a game's own.",
                    )),
                    std::iter::once(field(1)).chain(what).collect(),
                ),
                setting_card(
                    theme,
                    tr("Lines"),
                    Some(tr(
                        "The two lines under the name, each opening a link if you like.",
                    )),
                    vec![pair(2, 3), pair(4, 5)],
                ),
                setting_card(theme, tr("Times"), None, times),
                setting_card(
                    theme,
                    tr("Pictures"),
                    Some(tr(
                        "Paste each picture's link, such as https://i.imgur.com/abc123.png.",
                    )),
                    vec![pair(9, 10), pair(11, 12), field(0)],
                ),
                setting_card(theme, tr("Buttons"), None, vec![pair(13, 14), pair(15, 16)]),
                setting_card(theme, tr("Party"), None, vec![pair(17, 18)]),
            ],
        )
    }

    pub(super) fn music_presence_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        use backcord_core::extras::{LASTFM, LISTENBRAINZ, MusicPresence};
        let kept = prefs.music_presence_data.as_ref();
        let lastfm = kept.is_none_or(|data| data.service == LASTFM);
        let spotify_first = kept.is_none_or(|data| data.spotify_first);
        let text = |pick: fn(&MusicPresence) -> &str| kept.map(pick).unwrap_or_default();
        let mut account = vec![
            choices_within(
                theme,
                &MUSIC_SERVICES,
                usize::from(!lastfm),
                CARD_CHOICES,
                |at| {
                    pref(Pref::MusicPresenceService(if at == 0 {
                        LASTFM
                    } else {
                        LISTENBRAINZ
                    }))
                },
            ),
            form::field(
                theme,
                "music-username",
                tr("Username"),
                text(|data| &data.username),
            )
            .padding([8.0, 10.0])
            .on_input(|typed| pref(Pref::MusicPresenceText(0, typed)))
            .into(),
        ];
        if lastfm {
            account.push(
                form::field(
                    theme,
                    "music-api-key",
                    tr("Last.fm API key"),
                    text(|data| &data.api_key),
                )
                .padding([8.0, 10.0])
                .on_input(|typed| pref(Pref::MusicPresenceText(1, typed)))
                .into(),
            );
        }
        (
            tr("Music Rich Presence"),
            tr(
                "Shows the song Last.fm or ListenBrainz says you're listening to as Listening on your profile, with its artist, album, cover and a button to it, gone once you stop.",
            ),
            vec![
                setting_card(
                    theme,
                    tr("Account"),
                    Some(if lastfm {
                        tr(
                            "Last.fm needs your username and an API key of yours, made at last.fm/api/account/create. It's asked every 20 seconds.",
                        )
                    } else {
                        tr("ListenBrainz needs only your username. It's asked every 20 seconds.")
                    }),
                    account,
                ),
                switch(
                    tr("Spotify first"),
                    spotify_first,
                    Some(pref(Pref::MusicPresenceSpotifyFirst(!spotify_first))),
                )
                .description(tr(
                    "While your linked Spotify shares a song, that one shows instead.",
                ))
                .view(look),
            ],
        )
    }
}
