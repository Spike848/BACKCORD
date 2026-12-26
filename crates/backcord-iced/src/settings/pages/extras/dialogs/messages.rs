//! The dialogs of the plug-ins about messages, what is sent and what is hidden.

use super::*;

impl<'a> Page<'a> {
    pub(super) fn message_logger_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        use crate::message_log::Setting;
        use backcord_core::message_log::{DEFAULT_FILE_BUDGET_MB, FILE_BUDGETS_MB};
        let own = prefs.message_logger_own.unwrap_or(true);
        let keep = prefs.message_log_keep.unwrap_or(true);
        let files = prefs.message_log_files.unwrap_or(true);
        let ghosts = prefs.ghost_ping_alert.unwrap_or(true);
        let bots = prefs.message_log_ignore_bots.unwrap_or(false);
        let log = |setting| pref(Pref::MessageLog(setting));
        let mut options = vec![
            switch(
                tr("Log my own messages"),
                own,
                Some(pref(Pref::MessageLoggerOwn(!own))),
            )
            .description(tr("Your deleted messages stay, marked deleted, and your edited ones keep what they said before, as others' do."))
            .view(look),
            switch(tr("Keep the log after restarting"), keep, Some(log(Setting::Keep(!keep))))
                .description(tr("The log stays on this computer, encrypted as the messages BACKCORD keeps are; off, it's gone when BACKCORD closes."))
                .view(look),
            switch(tr("Save deleted files"), files, Some(log(Setting::Files(!files))))
                .description(tr("The pictures and files of deleted messages are downloaded and kept, encrypted, while Discord still has them; the oldest go past the space below."))
                .view(look),
        ];
        if files {
            let space = prefs.message_log_space.unwrap_or(DEFAULT_FILE_BUDGET_MB);
            let at = FILE_BUDGETS_MB
                .iter()
                .position(|each| *each == space)
                .unwrap_or(usize::MAX);
            options.push(form::heading(theme, tr("SPACE FOR FILES")));
            options.push(choices(theme, &LOG_SPACES, at, move |index| {
                log(Setting::Space(index))
            }));
        }
        options.push(
            switch(tr("Ghost ping warning"), ghosts, Some(log(Setting::GhostPings(!ghosts))))
                .description(tr("Tells you when a message that mentioned you, @everyone or @here is deleted, and marks it in the log."))
                .view(look),
        );
        options.push(
            switch(
                tr("Ignore bots"),
                bots,
                Some(log(Setting::IgnoreBots(!bots))),
            )
            .description(tr("Messages from bots and webhooks aren't logged."))
            .view(look),
        );
        let lists = [
            (
                "message-log-users",
                "IGNORED USERS",
                &prefs.message_log_users,
                Setting::Users as fn(String) -> Setting,
            ),
            (
                "message-log-channels",
                "IGNORED CHANNELS",
                &prefs.message_log_channels,
                Setting::Channels,
            ),
            (
                "message-log-servers",
                "IGNORED SERVERS",
                &prefs.message_log_servers,
                Setting::Servers,
            ),
        ];
        for (id, heading, written, make) in lists {
            options.push(form::heading(theme, tr(heading)));
            options.push(
                form::field(
                    theme,
                    id,
                    tr("IDs, separated by commas"),
                    written.as_deref().unwrap_or_default(),
                )
                .padding([8.0, 10.0])
                .on_input(move |typed| log(make(typed)))
                .into(),
            );
        }
        options.push(
            crate::controls::action(
                theme,
                tr("Open Message Log"),
                crate::controls::Kind::Primary,
                Some(Message::Logger(crate::message_log::Event::Open)),
            )
            .into(),
        );
        (
            tr("Message Logger"),
            tr("Logs deleted and edited messages, wherever they were, in a log you can search."),
            options,
        )
    }

    pub(super) fn silent_typing_dialog(self) -> Options<'a> {
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let others = prefs.hide_others_typing.unwrap_or(false);
        (
            tr("Silent Typing"),
            tr("Hide that you are typing."),
            vec![
                switch(
                    tr("Hide others typing"),
                    others,
                    Some(pref(Pref::HideOthersTyping(!others))),
                )
                .description(tr(
                    "Hide other users' typing indicators from above the chat bar.",
                ))
                .view(look),
            ],
        )
    }

    pub(super) fn view_icons_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("View Icons"),
            tr(
                "Makes avatars and banners in user profiles clickable, and adds View Avatar and View Icon to the menus of people and servers.",
            ),
            vec![
                form::heading(theme, tr("FORMAT")),
                form::note(
                    theme,
                    tr("For still pictures. Moving ones always open animated."),
                ),
                choices(theme, &FORMATS, prefs.icon_format.unwrap_or(0), |index| {
                    pref(Pref::IconFormat(index))
                }),
                form::heading(theme, tr("IMAGE SIZE")),
                choices(
                    theme,
                    &SIZE_NAMES,
                    prefs.icon_size.unwrap_or(DEFAULT_SIZE),
                    |index| pref(Pref::IconSize(index)),
                ),
            ],
        )
    }

    pub(super) fn auto_delete_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let chosen = auto_delete_after(prefs);
        let row = |from: usize| {
            let labels: [&str; 4] = std::array::from_fn(|at| tr(AUTO_DELETE_AFTER[from + at].0));
            let current = chosen
                .checked_sub(from)
                .filter(|at| *at < 4)
                .unwrap_or(usize::MAX);
            choices_within(theme, &labels, current, 480.0, move |at| {
                pref(Pref::AutoDeleteAfter(from + at))
            })
        };
        (
            tr("Auto Delete"),
            tr(
                "Deletes the messages you send, anywhere, once they're as old as you choose. Those due while BACKCORD is closed go when it next connects.",
            ),
            vec![
                form::heading(theme, tr("DELETE AFTER")),
                form::note(
                    theme,
                    tr(
                        "How long after you send a message it's deleted. Turning Auto Delete off forgets the messages still waiting: they stay.",
                    ),
                ),
                row(0),
                row(4),
            ],
        )
    }

    pub(super) fn auto_bump_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let on = prefs.auto_bump.unwrap_or(false);
        let written = prefs.auto_bump_channel.as_deref().unwrap_or_default();
        let status = &self.cx.state.auto_bump;
        let mut channel = vec![
            form::field(theme, AUTO_BUMP_FIELD, tr("Channel ID"), written)
                .padding([8.0, 10.0])
                .on_input(|typed| pref(Pref::AutoBumpChannel(typed)))
                .into(),
        ];
        // What's wrong with the channel: the id written, then what
        // Discord's side found.
        let problem = if written.trim().is_empty() {
            None
        } else if backcord_core::extras::auto_bump_channel_id(written).is_none() {
            Some(tr("This isn't a channel ID: it's 17 to 20 digits, as Copy ID in the channel's menu gives it.").to_owned())
        } else {
            status
                .error
                .as_deref()
                .filter(|_| on)
                .map(backcord_iced_kit::i18n::t)
        };
        if let Some(problem) = problem {
            channel.push(form::error(theme, problem).width(Length::Fill).into());
        }
        let twelve_hour = prefs.twelve_hour_clock;
        let now = backcord_core::clock::now_ms() / 1000;
        let when = |ms: u64| {
            backcord_iced_kit::i18n::t(backcord_core::clock::calendar(ms / 1000, now, twelve_hour))
        };
        let last = status
            .last_ms
            .or(prefs.auto_bump_last)
            .map_or_else(|| tr("Never").to_owned(), when);
        let next = match status.next_ms.filter(|_| on) {
            Some(next) => when(next),
            None if on && status.error.is_none() => tr("Once it's set").to_owned(),
            None => tr("Not planned").to_owned(),
        };
        let line = |label: &'static str, value: String| -> Element<'a, Message> {
            row![
                text(tr(label))
                    .size(14)
                    .color(theme.secondary)
                    .width(Length::Fill),
                text(value).size(14).color(theme.text),
            ]
            .spacing(12)
            .into()
        };
        let mut times = vec![line("Last bump", last), line("Next bump", next)];
        if let Some(answer) = status.answer.clone().filter(|_| on) {
            times.push(form::note(
                theme,
                backcord_iced_kit::i18n::t(format!("DISBOARD answered: {answer}")),
            ));
        }
        (
            tr("Auto-bump"),
            tr(
                "Sends DISBOARD's /bump in the channel you choose every two hours and a few random minutes, only while you're connected, to keep your server near the top of DISBOARD's list.",
            ),
            vec![
                setting_card(
                    theme,
                    tr("Auto-bump"),
                    None,
                    vec![
                        switch(
                            tr("Bump automatically"),
                            on,
                            Some(pref(Pref::AutoBump(!on))),
                        )
                        .view(look),
                        form::note_in(
                            tr(
                                "Automating commands from a user account goes against Discord's and DISBOARD's terms, and may get your account or your server penalised. Use it at your own risk.",
                            ),
                            theme.danger_text,
                        ),
                    ],
                ),
                setting_card(
                    theme,
                    tr("Channel"),
                    Some(tr(
                        "The ID of a channel you can see, in a server where DISBOARD is.",
                    )),
                    channel,
                ),
                setting_card(theme, tr("Bumps"), None, times),
            ],
        )
    }

    pub(super) fn fake_nitro_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        use backcord_core::fake_nitro::SIZES;
        let masked = prefs.fake_nitro_masked.unwrap_or(true);
        let received = prefs.fake_nitro_received.unwrap_or(true);
        let size = fake_nitro_size(prefs);
        (
            tr("Fake Nitro"),
            tr("Lets you pick any server's emoji and stickers without Nitro: those you can't use are sent as links to their pictures, and such links you receive show as emoji."),
            vec![
                form::heading(theme, tr("EMOJI SIZE")),
                form::note(theme, tr("The size, in pixels, of the emoji pictures you send as links.")),
                choices_within(
                    theme,
                    &FAKE_NITRO_SIZES,
                    SIZES.iter().position(|known| *known == size).unwrap_or(1),
                    480.0,
                    |index| pref(Pref::FakeNitroSize(index)),
                ),
                switch(tr("Use masked links"), masked, Some(pref(Pref::FakeNitroMasked(!masked))))
                    .description(tr("Sends each link under the emoji's or sticker's name, as [name](link), rather than bare."))
                    .view(look),
                switch(tr("Show received emoji links as emoji"), received, Some(pref(Pref::FakeNitroReceived(!received))))
                    .description(tr("Links to emoji pictures in messages show as the emoji, in the text, without their picture under it."))
                    .view(look),
            ],
        )
    }

    pub(super) fn timed_messages_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let chosen = timed_after(prefs);
        let row = |from: usize| {
            let labels: [&str; 4] = std::array::from_fn(|at| tr(TIMED_AFTER[from + at].0));
            let current = chosen
                .checked_sub(from)
                .filter(|at| *at < 4)
                .unwrap_or(usize::MAX);
            choices_within(theme, &labels, current, 480.0, move |at| {
                pref(Pref::TimedAfter(from + at))
            })
        };
        (
            tr("Timed Messages"),
            tr(
                "While the clock beside the composer is lit, each message you send is deleted after this time.",
            ),
            vec![form::heading(theme, tr("DELETE AFTER")), row(0), row(4)],
        )
    }

    pub(super) fn quick_reactions_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Custom Quick Reactions"),
            tr(
                "The hover bar and a message's menu offer the reactions you choose, more than three, instead of your most used.",
            ),
            vec![
                form::heading(theme, tr("REACTIONS")),
                form::field(
                    theme,
                    "quick-reactions",
                    "👍 ❤️ 😂 🔥 👀 🎉",
                    prefs.quick_reactions.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::QuickReactions(typed)))
                .into(),
                form::note(
                    theme,
                    tr(
                        "Emoji separated by spaces; the hover bar shows up to six. Empty: your six most used.",
                    ),
                ),
            ],
        )
    }

    pub(super) fn content_warning_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Content Warning"),
            tr(
                "Covers the messages that say one of the words you choose with a blur: a click shows them.",
            ),
            vec![
                form::heading(theme, tr("WORDS")),
                form::field(
                    theme,
                    "content-warned",
                    "spoiler, gore",
                    prefs.content_warned.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::ContentWarned(typed)))
                .into(),
                form::note(theme, tr("Words separated by commas; case doesn't matter.")),
            ],
        )
    }

    pub(super) fn url_highlighter_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("URL Highlighter"),
            tr("Highlights the links whose address has one of the words you choose."),
            vec![
                form::heading(theme, tr("WORDS")),
                form::field(
                    theme,
                    "url-patterns",
                    "github.com, docs.rs",
                    prefs.url_patterns.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::UrlPatterns(typed)))
                .into(),
                form::note(
                    theme,
                    tr("Words separated by commas; a link whose address has one is highlighted."),
                ),
            ],
        )
    }

    pub(super) fn auto_translate_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Auto Translate"),
            tr(
                "Adds Auto Translate to a channel's or DM's menu: there, the newest messages of others are translated as they come, with the translation service chosen in Settings → Language; those already in your language are left alone.",
            ),
            vec![
                form::heading(theme, tr("PEOPLE")),
                form::field(
                    theme,
                    "auto-translate-people",
                    "123456789012345678",
                    prefs.auto_translate_people.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::AutoTranslatePeople(typed)))
                .into(),
                form::note(
                    theme,
                    tr(
                        "Their newest messages are translated in every channel and DM, as those of the channels turned on are. User IDs separated by commas.",
                    ),
                ),
            ],
        )
    }

    pub(super) fn whitelisted_emojis_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Whitelisted Emojis"),
            tr(WHITELIST_ABOUT),
            vec![
                form::heading(theme, tr("EMOJI")),
                form::field(
                    theme,
                    "emoji-whitelist",
                    "👍 ❤️ :kekw:",
                    prefs.emoji_whitelist.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::EmojiWhitelist(typed)))
                .into(),
                form::note(
                    theme,
                    tr("Emoji or their names, separated by spaces or commas."),
                ),
            ],
        )
    }

    pub(super) fn sticker_blocker_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Sticker Blocker"),
            tr(STICKER_BLOCKER_ABOUT),
            vec![
                form::heading(theme, tr("STICKERS")),
                form::field(
                    theme,
                    "blocked-stickers",
                    tr("Sticker IDs or names"),
                    prefs.blocked_stickers.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::BlockedStickers(typed)))
                .into(),
                form::note(
                    theme,
                    tr(
                        "Sticker IDs or names separated by commas; Block Sticker in a message's menu adds its stickers here.",
                    ),
                ),
            ],
        )
    }

    pub(super) fn trigger_warning_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Trigger Warning"),
            tr(TRIGGER_WARNING_ABOUT),
            vec![
                form::heading(theme, tr("WORDS")),
                form::field(
                    theme,
                    "trigger-words",
                    tr("spider, gore"),
                    prefs.trigger_words.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::TriggerWords(typed)))
                .into(),
                form::note(
                    theme,
                    tr(
                        "Words separated by commas; case doesn't matter. They're looked for in file names and links.",
                    ),
                ),
            ],
        )
    }

    pub(super) fn gif_transfer_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("GIF Transfer"),
            tr(GIF_TRANSFER_ABOUT),
            vec![form::buttons([
                action(
                    theme,
                    tr("Export Favorites…"),
                    Kind::Plain,
                    Some(Message::Settings(Event::ExportGifs)),
                )
                .into(),
                action(
                    theme,
                    tr("Import Favorites…"),
                    Kind::Plain,
                    Some(Message::Settings(Event::ImportGifs)),
                )
                .into(),
            ])],
        )
    }

    pub(super) fn block_keywords_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Block Keywords"),
            tr(BLOCK_KEYWORDS_ABOUT),
            vec![
                form::heading(theme, tr("WORDS")),
                form::field(
                    theme,
                    "blocked-words",
                    tr("spoiler, giveaway"),
                    prefs.blocked_words.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::BlockedWords(typed)))
                .into(),
                form::note(
                    theme,
                    tr(
                        "Words or phrases separated by commas; case doesn't matter. Your own messages always show.",
                    ),
                ),
            ],
        )
    }

    pub(super) fn auto_zip_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let list: &'a str = prefs
            .auto_zip_types
            .as_deref()
            .unwrap_or(backcord_core::extras::AUTO_ZIP_DEFAULT);
        (
            tr("Auto ZIP"),
            tr(
                "Files of the types you list are sent packed in a ZIP, as name.zip. Discord can't block or scan what's inside, and people open it with any archive manager.",
            ),
            vec![
                form::heading(theme, tr("FILE TYPES")),
                form::field(theme, "auto-zip-types", "exe, psd, blend", list)
                    .on_input(|typed| pref(Pref::AutoZipTypes(typed)))
                    .into(),
                form::note(theme, tr("Extensions separated by commas.")),
            ],
        )
    }

    pub(super) fn file_host_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        use backcord_core::backcord_discord::file_hosts::{CUSTOM_FIELD, CUSTOM_LINK, HOSTS};
        let names: Vec<&str> = HOSTS
            .iter()
            .map(|(name, _, _)| *name)
            .chain([tr("Your own host")])
            .collect();
        let mut options = vec![
            form::heading(theme, tr("HOST")),
            choices_within(theme, &names, crate::file_hosts::host(prefs), 480.0, |at| {
                pref(Pref::FileHost(at))
            }),
        ];
        if crate::file_hosts::host(prefs) == HOSTS.len() {
            let fields: [(&str, &str, &'a str, &'a Option<String>); 4] = [
                (
                    "UPLOAD ADDRESS",
                    "file-host-url",
                    "https://zipline.example.com/api/upload",
                    &prefs.file_host_url,
                ),
                (
                    "AUTHORIZATION",
                    "file-host-token",
                    tr("Your token"),
                    &prefs.file_host_token,
                ),
                (
                    "FILE FIELD",
                    "file-host-field",
                    CUSTOM_FIELD,
                    &prefs.file_host_field,
                ),
                (
                    "LINK IN THE ANSWER",
                    "file-host-link",
                    CUSTOM_LINK,
                    &prefs.file_host_link,
                ),
            ];
            for (at, (heading, id, placeholder, value)) in fields.into_iter().enumerate() {
                options.push(form::heading(theme, tr(heading)));
                options.push(
                    form::field(theme, id, placeholder, value.as_deref().unwrap_or_default())
                        .on_input(move |typed| pref(Pref::FileHostCustom(at, typed)))
                        .into(),
                );
            }
            options.push(form::note(
                theme,
                tr("For Zipline, Nest or any host that takes a file in a form, as ShareX's custom uploaders do. The link is read from the JSON answer at the dotted path given (files.0.url for Zipline); left empty, the whole answer is the link. The token is kept on this computer."),
            ));
        }
        (
            tr("External Upload"),
            tr(
                "The + in the composer offers Upload to the host you choose: the file goes there and its link goes in your message. Catbox keeps files up to 200 MB; Litterbox takes up to 1 GB and deletes them after the time chosen. No account needed; anyone with the link can download it.",
            ),
            options,
        )
    }
}
