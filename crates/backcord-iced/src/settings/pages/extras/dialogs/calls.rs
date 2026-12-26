//! The dialogs of the plug-ins about calls, streams and sounds.

use super::{column, *};

impl<'a> Page<'a> {
    pub(super) fn keyboard_sounds_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        use backcord_core::fun_sounds::Switch;
        let chosen = crate::fun::switch(prefs);
        let names = Switch::ALL
            .iter()
            .map(|switch| tr(switch.name()).to_owned())
            .collect();
        let volume = u32::from(prefs.keyboard_volume.unwrap_or(100));
        let options = vec![
            form::group([
                form::heading(theme, tr("SWITCH")),
                form::dropdown(
                    names,
                    Some(chosen.index()),
                    self.s.open == Some(crate::settings::Drop::KeyboardSwitch),
                    Message::Settings(crate::settings::Event::Drop(
                        crate::settings::Drop::KeyboardSwitch,
                    )),
                    |index| pref(Pref::KeyboardSwitch(index)),
                )
                .view(look),
            ]),
            crate::controls::slider(tr("Volume"), volume, 200, move |value| {
                pref(Pref::KeyboardVolume(value, false))
            })
            .on_release(pref(Pref::KeyboardVolume(volume, true)))
            .typed(move |value| pref(Pref::KeyboardVolume(value, true)))
            .view(theme),
            form::note(
                theme,
                tr("Each choice plays as it's picked. 100% is as loud as the message sound."),
            ),
            form::note(
                theme,
                tr(
                    "Switch recordings: Keyboard sounds from Mechvibes (https://mechvibes.com), by Hai Nguyen, CC BY 4.0.",
                ),
            ),
        ];
        (
            tr("Keyboard Sounds"),
            tr(
                "Plays a key's sound as you write in the composer: a letter's, the space bar's, Enter's and Backspace's, each press and release a little different.",
            ),
            options,
        )
    }

    pub(super) fn stream_bitrate_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        use backcord_core::backcord_discord::stream_connection::STREAM_BITRATES;
        let names = STREAM_BITRATES.map(|mbps| match mbps {
            2 => "2 Mbit/s",
            5 => "5 Mbit/s",
            10 => "10 Mbit/s",
            15 => "15 Mbit/s",
            _ => "20 Mbit/s",
        });
        let chosen = prefs.stream_bitrate.unwrap_or(10);
        let current = STREAM_BITRATES
            .iter()
            .position(|mbps| *mbps == chosen)
            .unwrap_or(2);
        (
            tr("Stream Bitrate"),
            tr(
                "Lets your screen share use up to the bit rate you choose, from 2 to 20 Mbit/s. Your connection still sets the limit.",
            ),
            vec![
                form::heading(theme, tr("MOST BIT RATE")),
                choices_within(theme, &names, current, 480.0, |at| {
                    pref(Pref::StreamBitrate(STREAM_BITRATES[at]))
                }),
                form::note(
                    theme,
                    tr(
                        "Discord's client uses 3.5 Mbit/s up to 720p and 9 Mbit/s above. It takes effect from the next stream.",
                    ),
                ),
            ],
        )
    }

    pub(super) fn stream_preview_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let picture = prefs
            .custom_stream_preview
            .as_deref()
            .and_then(|path| std::path::Path::new(path).file_name())
            .map(|name| name.to_string_lossy().into_owned());
        let mut options = vec![form::heading(theme, tr("PICTURE"))];
        options.push(
            text(picture.unwrap_or_else(|| tr("None chosen").to_owned()))
                .size(14)
                .color(theme.text)
                .width(Length::Fill)
                .wrapping(text::Wrapping::WordOrGlyph)
                .into(),
        );
        let mut buttons = row![action(
            theme,
            tr("Choose a Picture"),
            Kind::Plain,
            Some(Message::Settings(Event::PickStreamPreview)),
        )]
        .spacing(8);
        if prefs.custom_stream_preview.is_some() {
            buttons = buttons.push(action(
                theme,
                tr("Remove"),
                Kind::Danger,
                Some(pref(Pref::StreamPreview(None))),
            ));
        }
        options.push(buttons.into());
        options.push(form::note(
            theme,
            tr("PNG, JPEG, GIF or WebP, shown at up to 512 by 288. It doesn't show while your stream previews are hidden."),
        ));
        (
            tr("Custom Stream Preview"),
            tr("The preview others see of your stream is a picture you choose, not your screen."),
            options,
        )
    }

    pub(super) fn sound_pad_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let sounds = prefs.soundpad_sounds.clone().unwrap_or_default();
        let mut options = vec![
            form::heading(theme, tr("SOUNDS")),
            form::note(
                theme,
                tr(
                    "Play sends one into your call, mixed with your microphone, and plays it here too. Nothing goes while you're muted.",
                ),
            ),
        ];
        for (index, path) in sounds.iter().enumerate() {
            let name = std::path::Path::new(path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.clone());
            options.push(
                row![
                    text(name)
                        .size(14)
                        .color(theme.text)
                        .width(Length::Fill)
                        .wrapping(text::Wrapping::WordOrGlyph),
                    action(
                        theme,
                        tr("Play"),
                        Kind::Primary,
                        Some(Message::Settings(Event::SoundPadPlay(index))),
                    ),
                    look.icon_button(Icon::Trash, tr("Remove"), pref(Pref::SoundPadRemove(index)))
                        .size(32.0, 18),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
            );
        }
        options.push(
            row![
                action(
                    theme,
                    tr("Add Sounds"),
                    Kind::Plain,
                    Some(Message::Settings(Event::PickSoundPad)),
                ),
                action(
                    theme,
                    tr("Stop"),
                    Kind::Plain,
                    Some(Message::Settings(Event::SoundPadStop)),
                ),
            ]
            .spacing(8)
            .into(),
        );
        options.push(form::note(
            theme,
            tr("MP3, Ogg or WAV, up to two minutes each."),
        ));
        (
            tr("SoundPad"),
            tr(
                "Plays sound files of yours into the call through your microphone, from this feature's settings.",
            ),
            options,
        )
    }

    pub(super) fn voice_stats_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        let summary = backcord_core::voice_stats::summary();
        let duration = backcord_core::voice_stats::duration;
        let mut rows: Vec<Element<'a, Message>> = vec![
            form::heading(theme, tr("TIME IN VOICE")),
            form::note(
                theme,
                format!(
                    "{}: {}  ·  {}: {}  ·  {}: {}",
                    tr("Today"),
                    duration(summary.today),
                    tr("Last 7 days"),
                    duration(summary.week),
                    tr("Total"),
                    duration(summary.total)
                ),
            ),
        ];
        if !summary.top.is_empty() {
            rows.push(form::heading(theme, tr("TOP CHANNELS")));
            for (name, seconds) in summary.top {
                rows.push(form::note(theme, format!("{name}: {}", duration(seconds))));
            }
        }
        if !summary.people.is_empty() {
            rows.push(form::heading(theme, tr("TOP PEOPLE")));
            for (name, seconds) in summary.people {
                rows.push(form::note(theme, format!("{name}: {}", duration(seconds))));
            }
        }
        (
            tr("Voice Stats"),
            tr("Counted while the plug-in is on, kept only on this PC, each account's on its own."),
            rows,
        )
    }

    pub(super) fn solo_audio_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Solo Audio"),
            tr(SOLO_AUDIO_ABOUT),
            vec![
                form::heading(theme, tr("PEOPLE")),
                form::field(
                    theme,
                    "solo-people",
                    "123456789012345678, 987654321098765432",
                    prefs.solo_people.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::SoloPeople(typed)))
                .into(),
                form::note(
                    theme,
                    tr(
                        "User IDs separated by commas. Copy ID is in a person's menu with Developer Mode on.",
                    ),
                ),
            ],
        )
    }

    pub(super) fn ignore_calls_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Ignore Calls"),
            tr(IGNORE_CALLS_ABOUT),
            vec![
                form::heading(theme, tr("PEOPLE AND GROUPS")),
                form::field(
                    theme,
                    "ignored-callers",
                    "123456789012345678, 987654321098765432",
                    prefs.ignored_callers.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::IgnoredCallers(typed)))
                .into(),
                form::note(
                    theme,
                    tr(
                        "User IDs, or group DM IDs, separated by commas. Copy ID is in the menus with Developer Mode on.",
                    ),
                ),
            ],
        )
    }

    pub(super) fn universal_volume_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let names = UNIVERSAL_LEVELS.map(|level| match level {
            25 => "25%",
            50 => "50%",
            75 => "75%",
            100 => "100%",
            125 => "125%",
            150 => "150%",
            _ => "200%",
        });
        let chosen = prefs.universal_volume_level.unwrap_or(100);
        let current = UNIVERSAL_LEVELS
            .iter()
            .position(|level| *level == chosen)
            .unwrap_or(3);
        (
            tr("Universal Volume"),
            tr(UNIVERSAL_VOLUME_ABOUT),
            vec![
                form::heading(theme, tr("VOLUME")),
                choices_within(theme, &names, current, 480.0, |at| {
                    pref(Pref::UniversalVolumeLevel(UNIVERSAL_LEVELS[at]))
                }),
                form::note(
                    theme,
                    tr("100% plays people as they come, as a volume slider's middle does."),
                ),
            ],
        )
    }

    pub(super) fn sound_triggers_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Sound Triggers"),
            tr(
                "Someone's new message in the chat you have open that says one of these plays a chime.",
            ),
            vec![
                form::heading(theme, tr("WORDS AND EMOJI")),
                form::field(
                    theme,
                    "sound-trigger-words",
                    "hello, gg, 💀",
                    prefs.sound_trigger_words.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::SoundTriggerWords(typed)))
                .into(),
                form::note(
                    theme,
                    tr("Separated by commas. Words count whole, in any case; emoji anywhere."),
                ),
            ],
        )
    }

    pub(super) fn auto_voice_status_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let colors = crate::field::Colors {
            ground: iced::Color::TRANSPARENT,
            text: theme.text,
            placeholder: theme.muted,
            selection: theme.selection,
        };
        let field = crate::field::Field::new(
            &self.s.auto_status,
            iced::widget::Id::new(AUTO_STATUS_FIELD),
            tr("What's going on in the channel?").to_owned(),
            |event| Message::Settings(Event::AutoStatus(event)),
            colors,
        )
        .size(14.0)
        .lines(3.0)
        .passes(crate::app::focus::passes_tab)
        .markdown()
        .emoji(crate::composer::field_emoji(self.cx, &self.s.auto_status))
        .padding(iced::Padding::from([8.0, 10.0]));
        let buttons = column![
            crate::composer::composer_button(
                self.cx,
                Icon::Smile,
                tr("Add an emoji"),
                20,
                theme.secondary,
                Some(Message::Format(crate::format::Event::AutoStatusEmoji)),
            ),
            crate::format::button(self.cx, crate::format::Target::AutoStatus),
        ]
        .spacing(2);
        let (ground, edge) = (theme.sunken, theme.outline_field);
        let learn = prefs.auto_voice_status_learn.unwrap_or(false);
        let plain_field = |id: &'static str,
                           placeholder: &'static str,
                           value: Option<&'a String>,
                           write: fn(String) -> Pref|
         -> Element<'a, Message> {
            form::field(theme, id, tr(placeholder), value.map_or("", String::as_str))
                .padding([8.0, 10.0])
                .on_input(move |typed| pref(write(typed)))
                .into()
        };
        let written = self.s.auto_status.text();
        let left = 500_i64 - written.chars().count() as i64;
        let shown: Element<'a, Message> = match &self.s.auto_status_shown {
            Some(body) => self.cx.body_view(
                body,
                crate::profile::body::BIO_ROW,
                0,
                crate::markdown::Look {
                    size: 14.0,
                    line_height: 18.0,
                    ink: theme.text,
                },
            ),
            None => text(tr("No status")).size(14).color(theme.muted).into(),
        };
        let status = vec![
            container(
                row![
                    field,
                    container(buttons).padding(iced::Padding::ZERO.top(4).right(4))
                ]
                .spacing(2),
            )
            .height(90)
            .width(Length::Fill)
            .style(move |_| crate::style::outlined(ground, edge, 8.0))
            .into(),
            text(if left < 0 {
                backcord_iced_kit::i18n::t(format!("{} characters too many", -left))
            } else {
                backcord_iced_kit::i18n::t(format!("{left} characters left"))
            })
            .size(12)
            .color(if left < 0 {
                theme.danger_text
            } else {
                theme.muted
            })
            .into(),
        ];
        (
            tr("Auto Voice Status"),
            tr(
                "Whenever the status of the voice channel you're in is empty or changed, puts back the one you chose, with its emoji and formatting, where you may set it.",
            ),
            vec![
                setting_card(theme, tr("Preview"), None, vec![shown]),
                setting_card(
                    theme,
                    tr("Status With Emoji"),
                    Some(tr("Markdown and emoji, as in a message: select text and pick a style, or pick an emoji. It's set at most five times a minute, so someone changing it back doesn't start a fight.")),
                    status,
                ),
                setting_card(
                    theme,
                    tr("Status No Emoji"),
                    Some(tr("Set instead where you lack the permission to use external emoji.")),
                    vec![plain_field(
                        "auto-status-plain",
                        "Status without emoji",
                        prefs.auto_voice_status_plain.as_ref(),
                        Pref::AutoVoiceStatusPlain,
                    )],
                ),
                setting_card(
                    theme,
                    tr("Learn Mode"),
                    None,
                    vec![switch(tr("Learn from the voice channel"), learn, Some(pref(Pref::AutoVoiceStatusLearn(!learn))))
                        .description(tr("Turn it on, set the status by hand on the voice channel, and it's copied into Status With Emoji. Then turn it off."))
                        .view(look)],
                ),
                setting_card(
                    theme,
                    tr("Excluded Channels"),
                    Some(tr("Ids of the voice channels left alone, separated by commas.")),
                    vec![plain_field(
                        "auto-status-excluded",
                        "Channel ids",
                        prefs.auto_voice_status_excluded.as_ref(),
                        Pref::AutoVoiceStatusExcluded,
                    )],
                ),
            ],
        )
    }

    pub(super) fn virtual_camera_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let chosen = prefs.virtual_camera_file.clone();
        let mut options: Vec<Element<'a, Message>> = vec![form::note_in(
            match &chosen {
                Some(file) => backcord_iced_kit::i18n::t(format!("Sending: {file}")),
                None => tr("No picture chosen yet.").to_owned(),
            },
            theme.text,
        )];
        options.push(
            row![
                action(
                    theme,
                    tr("Choose a picture or GIF"),
                    Kind::Plain,
                    Some(Message::Settings(Event::PickVirtualCamera)),
                ),
                action(
                    theme,
                    tr("Remove"),
                    Kind::Plain,
                    chosen
                        .is_some()
                        .then_some(Message::Settings(Event::VirtualCameraPicked(None))),
                ),
            ]
            .spacing(8)
            .into(),
        );
        (
            tr("Virtual Camera"),
            tr(
                "A picture or an animated GIF sent in place of your camera. Turn your camera off and on again in a call for a new choice to show.",
            ),
            options,
        )
    }

    pub(super) fn voice_watch_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !prefs.voice_watch.unwrap_or(false) {
            options.push(form::note(theme, tr("Turn Voice Watch on to use this.")));
        }
        options.push(form::heading(theme, tr("LIVE NOW")));
        let state = &self.cx.state;
        let server_of = |room: &str| -> String {
            let guild = backcord_core::discord::parse_room(room).map(|(guild, _)| guild);
            state
                .servers
                .iter()
                .find(|server| backcord_core::discord::parse_server(&server.id) == guild)
                .map(|server| server.name.clone())
                .unwrap_or_default()
        };
        let mut live = 0;
        for room in state.rooms.iter().filter(|room| room.voice && !room.direct) {
            for person in room
                .people
                .iter()
                .filter(|person| person.streaming || person.video)
            {
                live += 1;
                let what = match (person.streaming, person.video) {
                    (true, true) => tr("Live and on camera"),
                    (true, false) => tr("Live"),
                    _ => tr("On camera"),
                };
                options.push(crate::widgets::press::key_button(
                    format!("{} · {what} · {}", person.name, room.name),
                    theme.text,
                    4.0,
                    Some(Message::Settings(Event::OpenRoom(room.id.clone()))),
                    button(
                        text(format!(
                            "{} · {what} · {} · {}",
                            person.name,
                            room.name,
                            server_of(&room.id)
                        ))
                        .size(14)
                        .color(theme.text),
                    )
                    .padding(0)
                    .on_press(Message::Settings(Event::OpenRoom(room.id.clone())))
                    .style(|_, _| iced::widget::button::Style::default()),
                ));
            }
        }
        if live == 0 {
            options.push(form::note(
                theme,
                tr("Nobody is live or on camera in your servers."),
            ));
        }
        options.push(form::heading(theme, tr("VOICE LOG")));
        if state.voice_log.is_empty() {
            options.push(form::note(
                theme,
                tr("Nothing yet: changes are noted from when Voice Watch is on."),
            ));
        }
        for entry in state.voice_log.iter().take(200) {
            let when =
                backcord_core::clock::timestamp(i64::try_from(entry.at / 1000).unwrap_or(0), 'T');
            let place = if entry.server.is_empty() {
                String::new()
            } else {
                format!(" · {}", entry.server)
            };
            options.push(
                text(format!(
                    "{when}  {}{place}",
                    backcord_iced_kit::i18n::t(entry.words())
                ))
                .size(13)
                .color(theme.secondary)
                .into(),
            );
        }
        (
            tr("Voice Watch"),
            tr(
                "Who is live or on camera in your servers right now, and what everyone did in voice, newest first.",
            ),
            options,
        )
    }
}
