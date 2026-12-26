//! The dialogs of the plug-ins about people and servers.

use super::{column, *};

impl<'a> Page<'a> {
    pub(super) fn show_me_your_name_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let chosen = prefs
            .name_format
            .unwrap_or(0)
            .min(crate::name_tags::NAME_FORMATS.len() - 1);
        let options = vec![
            form::heading(theme, tr("FORMAT")),
            choices(
                theme,
                &crate::name_tags::NAME_FORMATS.map(tr),
                chosen,
                |index| pref(Pref::NameFormat(index)),
            ),
        ];
        (
            tr("Show Me Your Name"),
            tr(
                "What shows in brackets after the name on each message. A name already shown isn't shown twice.",
            ),
            options,
        )
    }

    pub(super) fn staff_tags_dialog(self) -> Options<'a> {
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let kinds = [
            (
                prefs.staff_owner,
                "Owner",
                "The server's owner, with a crown.",
            ),
            (
                prefs.staff_admin,
                "Administrators",
                "Those whose roles give Administrator, marked ADMIN.",
            ),
            (
                prefs.staff_moderator,
                "Moderators",
                "Those who may manage messages, kick, ban or time out members, marked MOD.",
            ),
        ];
        let options = kinds
            .into_iter()
            .enumerate()
            .map(|(index, (kept, name, about))| {
                let on = kept.unwrap_or(true);
                switch(tr(name), on, Some(pref(Pref::StaffShown(index, !on))))
                    .description(tr(about))
                    .view(look)
            })
            .collect();
        (
            tr("Staff Tags"),
            tr(
                "Which of a server's staff are marked by their name. The member list always crowns the owner.",
            ),
            options,
        )
    }

    pub(super) fn client_block_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Client Side Block"),
            tr(CLIENT_BLOCK_ABOUT),
            vec![
                form::heading(theme, tr("PEOPLE")),
                form::field(
                    theme,
                    "client-blocked",
                    "123456789012345678, 987654321098765432",
                    prefs.client_blocked.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::ClientBlocked(typed)))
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

    pub(super) fn husk_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Husk"),
            tr("The emoji Husk's button reacts with."),
            vec![
                form::heading(theme, tr("EMOJI")),
                form::field(
                    theme,
                    "husk-emoji",
                    crate::fun::HUSK,
                    prefs.husk_emoji.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::HuskEmoji(typed)))
                .into(),
                form::note(
                    theme,
                    tr("One emoji, as you'd write it in a message. Empty for 💀."),
                ),
            ],
        )
    }

    pub(super) fn punishment_commands_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Punishment Commands"),
            tr("What your moderation bot's commands start with."),
            vec![
                form::heading(theme, tr("PREFIX")),
                form::field(
                    theme,
                    "punish-prefix",
                    crate::mod_tools::PREFIX,
                    prefs.punish_prefix.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::PunishPrefix(typed)))
                .into(),
                form::note(
                    theme,
                    tr(
                        "Such as ! or ?. Empty for !. The command is written in the composer, never sent by itself.",
                    ),
                ),
            ],
        )
    }

    pub(super) fn better_ban_reasons_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Better Ban Reasons"),
            tr("Your own reasons, offered in the ban dialog after Discord's."),
            vec![
                form::heading(theme, tr("REASONS")),
                form::field(
                    theme,
                    "ban-reasons",
                    "Spam; Raid; Alt account",
                    prefs.ban_reasons.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::BanReasons(typed)))
                .into(),
                form::note(theme, tr("Separated by semicolons.")),
            ],
        )
    }

    pub(super) fn collapsible_ui_dialog(self) -> Options<'a> {
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let channels = prefs.collapse_channels.unwrap_or(true);
        let card = prefs.collapse_card.unwrap_or(false);
        (
            tr("Collapsible UI"),
            tr(COLLAPSIBLE_ABOUT),
            vec![
                switch(
                    tr("Hide the channel list"),
                    channels,
                    Some(pref(Pref::CollapseChannels(!channels))),
                )
                .description(tr("The channels and your account card go too: only the chat and the member list stay."))
                .view(look),
                switch(
                    tr("Hide your account card"),
                    card,
                    Some(pref(Pref::CollapseCard(!card))),
                )
                .description(tr("The card at the foot of the channel list, with your mic and headphones, while the channels stay."))
                .view(look),
            ],
        )
    }

    pub(super) fn timezones_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Timezones"),
            tr(TIMEZONES_ABOUT),
            vec![
                form::heading(theme, tr("TIMEZONES")),
                form::field(
                    theme,
                    "user-timezones",
                    "123456789012345678 +1",
                    prefs.user_timezones.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::UserTimezones(typed)))
                .into(),
                form::note(
                    theme,
                    tr(
                        "A user ID and their offset from UTC for each person, separated by commas: 123456789012345678 +1, 987654321098765432 -5:30. Discord doesn't share people's timezones, so you write them.",
                    ),
                ),
            ],
        )
    }

    pub(super) fn custom_user_colors_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        (
            tr("Custom User Colors"),
            tr(USER_COLORS_ABOUT),
            vec![
                form::heading(theme, tr("COLOURS")),
                form::field(
                    theme,
                    "user-colors",
                    "123456789012345678 #ff8800",
                    prefs.user_colors.as_deref().unwrap_or_default(),
                )
                .on_input(|typed| pref(Pref::UserColors(typed)))
                .into(),
                form::note(
                    theme,
                    tr(
                        "A user ID and a hex colour for each person, separated by commas: 123456789012345678 #ff8800, 987654321098765432 #33ccff. Copy ID is in a person's menu with Developer Mode on.",
                    ),
                ),
            ],
        )
    }

    pub(super) fn bulk_actions_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        use backcord_core::application::{MassInput, MassKind};
        let bulk = |input: MassInput| Message::Settings(Event::Mass(input));
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        match self.cx.state.mass_actions.as_ref() {
            None => options.push(form::note(theme, tr("Loading…"))),
            Some(dialog) => {
                let on = prefs.bulk_actions.unwrap_or(false);
                let idle = on && dialog.running.is_none();
                if !on {
                    options.push(form::note(theme, tr("Turn Bulk Actions on to use these.")));
                }
                if let Some(steps) = dialog.running {
                    options.push(form::note_in(
                        backcord_iced_kit::i18n::t(format!(
                            "Working on {steps}: one a second, so Discord takes them all."
                        )),
                        theme.text,
                    ));
                } else if let Some((done, failed)) = dialog.ended {
                    options.push(form::note_in(
                        backcord_iced_kit::i18n::t(format!(
                            "Last time: {done} done, {failed} failed."
                        )),
                        theme.secondary,
                    ));
                }
                let run = |kind: MassKind, count: usize, label: String, again: String| {
                    let label = if dialog.confirm == Some(kind) {
                        again
                    } else {
                        label
                    };
                    action(
                        theme,
                        label,
                        Kind::Danger,
                        (idle && count > 0).then(|| bulk(MassInput::Run(kind))),
                    )
                    .into()
                };
                options.push(form::heading(theme, tr("DIRECT MESSAGES")));
                let dms = dialog.dms.len();
                options.push(run(
                    MassKind::CloseDms,
                    dms,
                    backcord_iced_kit::i18n::t(format!("Close the open DMs ({dms})")),
                    backcord_iced_kit::i18n::t(format!("Click again to close them ({dms})")),
                ));
                self.wipe_dms(idle, &mut options);
                self.wipe_servers(idle, &mut options);
                options.push(form::heading(theme, tr("FRIEND REQUESTS")));
                let requests = dialog.requests.len();
                options.push(run(
                    MassKind::IgnoreRequests,
                    requests,
                    backcord_iced_kit::i18n::t(format!("Ignore every request ({requests})")),
                    backcord_iced_kit::i18n::t(format!("Click again to ignore them ({requests})")),
                ));
                options.push(form::heading(theme, tr("FRIENDS LIST")));
                options.push(form::note(
                    theme,
                    tr("Save your friends to a file, or send friend requests to everyone a file lists, as from another account. Discord may ask for a captcha."),
                ));
                options.push(
                    row![
                        action(
                            theme,
                            tr("Export friends"),
                            Kind::Plain,
                            Some(Message::Settings(Event::ExportFriends)),
                        ),
                        action(
                            theme,
                            tr("Add friends from a file"),
                            Kind::Plain,
                            idle.then_some(Message::Settings(Event::ImportFriends)),
                        ),
                    ]
                    .spacing(8)
                    .into(),
                );
                if let Some(note) = &self.s.mass_note {
                    options.push(form::note_in(
                        backcord_iced_kit::i18n::t(note),
                        theme.secondary,
                    ));
                }
                options.push(form::heading(theme, tr("CLOSED DMS")));
                options.push(form::note(
                    theme,
                    tr("Pick the zip Discord mails from Data & Privacy › Request all of my data: the DMs and groups it lists that aren't open here can be searched, or every message you wrote in them deleted, one DM at a time. Deleting can take hours."),
                ));
                options.push(
                    action(
                        theme,
                        tr("Read a data package"),
                        Kind::Plain,
                        idle.then_some(Message::Settings(Event::PickPackage)),
                    )
                    .into(),
                );
                if dialog
                    .package
                    .as_ref()
                    .is_some_and(|package| !package.is_empty())
                {
                    options.push(
                        row![
                            iced::widget::text_input(tr("Search them for…"), &dialog.query)
                                .on_input(|typed| Message::Settings(Event::Mass(MassInput::Query(
                                    typed
                                ))))
                                .on_submit(bulk(MassInput::Search))
                                .padding(8)
                                .size(14),
                            action(
                                theme,
                                if dialog.searching {
                                    tr("Searching…")
                                } else {
                                    tr("Search")
                                },
                                Kind::Plain,
                                (!dialog.searching && !dialog.query.trim().is_empty())
                                    .then(|| bulk(MassInput::Search)),
                            ),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center)
                        .into(),
                    );
                    if !dialog.found.is_empty() || dialog.searched {
                        options.push(form::note(
                            theme,
                            backcord_iced_kit::i18n::t(format!("{} found", dialog.found.len())),
                        ));
                    }
                    if dialog.missed > 0 {
                        options.push(form::note(
                            theme,
                            backcord_iced_kit::i18n::t(format!(
                                "{} chats couldn't be searched. Discord may still be getting them ready: search again in a while.",
                                dialog.missed
                            )),
                        ));
                    }
                    for hit in dialog.found.iter().take(200) {
                        let when = backcord_core::clock::timestamp(
                            i64::try_from(hit.at / 1000).unwrap_or(0),
                            'f',
                        );
                        let link = format!(
                            "https://discord.com/channels/@me/{}/{}",
                            hit.channel, hit.id
                        );
                        options.push(crate::widgets::press::key_button(
                            format!("{}, {when}: {}", hit.author, hit.content),
                            theme.text,
                            4.0,
                            Some(Message::Settings(Event::CopyText(
                                link.clone(),
                                "Message link copied",
                            ))),
                            button(
                                column![
                                    text(format!("{} · {when}", hit.author))
                                        .size(12)
                                        .color(theme.secondary),
                                    text(self.cx.app.written(None, &hit.content).into_owned())
                                        .size(14)
                                        .color(theme.text),
                                ]
                                .spacing(2),
                            )
                            .padding(0)
                            .on_press(Message::Settings(Event::CopyText(
                                link,
                                "Message link copied",
                            )))
                            .style(|_, _| iced::widget::button::Style::default()),
                        ));
                    }
                }
                if let Some(package) = &dialog.package {
                    let closed = package.len();
                    options.push(run(
                        MassKind::WipeDms,
                        closed,
                        backcord_iced_kit::i18n::t(format!(
                            "Delete my messages in {closed} closed DMs"
                        )),
                        backcord_iced_kit::i18n::t(format!(
                            "Click again to delete them in {closed} DMs"
                        )),
                    ));
                }
                options.push(form::heading(theme, tr("SERVERS")));
                options.push(form::note(
                    theme,
                    tr("Tick the servers to leave. Those you own aren't listed."),
                ));
                let all = !dialog.servers.is_empty() && dialog.picked.len() == dialog.servers.len();
                options.push(
                    action(
                        theme,
                        if all {
                            tr("Unselect All")
                        } else {
                            tr("Select All")
                        },
                        Kind::Plain,
                        idle.then(|| bulk(MassInput::All(!all))),
                    )
                    .into(),
                );
                let mut rows = column![].spacing(8);
                for (id, name) in &dialog.servers {
                    let ticked = dialog.picked.contains(id);
                    rows = rows.push(
                        crate::widgets::press::press(
                            name.as_str(),
                            crate::widgets::press::Role::Switch(ticked),
                            theme.text,
                            idle.then(|| bulk(MassInput::Pick(id.clone()))),
                        )
                        .round(4.0, -1.0)
                        .wrap(
                            button(
                                row![
                                    look.checkbox(ticked, false),
                                    // Server Pruner: its figures under its name.
                                    column![text(name.clone()).size(14).color(theme.text)]
                                        .push(
                                            crate::server_plugins::server_figures(self.cx, id).map(
                                                |figures| {
                                                    text(figures).size(12).color(theme.muted)
                                                }
                                            )
                                        )
                                        .width(Length::Fill)
                                ]
                                .spacing(10)
                                .align_y(Alignment::Center),
                            )
                            .padding(0)
                            .width(Length::Fill)
                            .on_press_maybe(idle.then(|| bulk(MassInput::Pick(id.clone()))))
                            .style(|_, _| iced::widget::button::Style::default()),
                        ),
                    );
                }
                options.push(rows.into());
                let picked = dialog.picked.len();
                options.push(run(
                    MassKind::LeaveServers,
                    picked,
                    backcord_iced_kit::i18n::t(format!("Leave {picked} servers")),
                    backcord_iced_kit::i18n::t(format!("Click again to leave {picked} servers")),
                ));
            }
        }
        (
            tr("Bulk Actions"),
            tr(
                "Close every DM, ignore every friend request, or leave many servers at once. Discord gets them one a second, so it doesn't refuse them for coming too fast.",
            ),
            options,
        )
    }

    pub(super) fn hide_servers_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let folder = prefs.hidden_servers_folder.unwrap_or(false);
        let mut options = vec![
            switch(
                tr("Hidden servers folder"),
                folder,
                Some(pref(Pref::HiddenServersFolder(!folder))),
            )
            .description(tr(
                "The hidden servers show in a folder of their own at the end of the server list.",
            ))
            .view(look),
            form::heading(theme, tr("HIDDEN SERVERS")),
        ];
        options.extend(self.server_list(
            &prefs.hidden_servers,
            tr("Show"),
            Pref::ShowServer,
            tr("No server is hidden. Hide one from its menu in the server list."),
        ));
        (
            tr("Hide Servers"),
            tr("Hidden servers leave the server list and the quick switcher. Show one again here."),
            options,
        )
    }

    pub(super) fn server_pinner_dialog(self) -> Options<'a> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let mut options = vec![form::heading(theme, tr("PINNED SERVERS"))];
        options.extend(self.server_list(
            &prefs.pinned_servers,
            tr("Unpin"),
            Pref::UnpinServer,
            tr("No server is pinned. Pin one from its menu in the server list."),
        ));
        (
            tr("Server Pinner"),
            tr("Pinned servers stay at the top of the server list, in the order pinned."),
            options,
        )
    }

    pub(super) fn unread_count_badge_dialog(self) -> Options<'a> {
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let muted = prefs.unread_count_muted.unwrap_or(false);
        (
            tr("Unread Count Badge"),
            tr("Shows how many messages are unread beside each channel, up to 50+."),
            vec![
                switch(
                    tr("Count in muted servers"),
                    muted,
                    Some(pref(Pref::UnreadCountMuted(!muted))),
                )
                .description(tr("Muted channels never show a count; muted servers' channels do only with this on."))
                .view(look),
            ],
        )
    }

    pub(super) fn relationship_notifier_dialog(self) -> Options<'a> {
        let look = self.cx.look;
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let switches = relationship_switches(prefs);
        (
            tr("Relationship Notifier"),
            tr(
                "Tells you when a friend removes you, a friend request ends, or you're removed from a group DM or a server, and lists it in the inbox's Friend Alerts.",
            ),
            RELATIONSHIP_KINDS
                .into_iter()
                .zip(switches)
                .enumerate()
                .map(|(index, ((name, description), on))| {
                    switch(tr(name), on, Some(pref(Pref::RelationshipKind(index, !on))))
                        .description(tr(description))
                        .view(look)
                })
                .collect(),
        )
    }
}
