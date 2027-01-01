//! The linked Discord account: its friends and requests, linking, the custom status, and what its snapshots list.

use super::{members, *};

impl Application {
    pub(super) fn open_dm_screen(&mut self, screen: DmScreen) -> Vec<Effect> {
        if self.state.dm_screen == Some(screen)
            || self.state.navigation != Navigation::DirectMessages
        {
            return vec![];
        }
        // Bot Accounts: friends, requests and the shop are a person's.
        #[cfg(feature = "discord")]
        if crate::botlogin::active() {
            return vec![];
        }
        let open = self.state.dm_screen.is_some();
        // The add-friend page is part of the friends screen.
        self.state.add_friend = None;
        if !self.state.nav_walking {
            let previous = self.state.place();
            self.state.record_visit(previous, &HistoryPlace::Dm(screen));
        }
        self.state.dm_screen = Some(screen);
        let mut effects = if open { vec![] } else { self.deselect() };
        if screen == DmScreen::Shop {
            effects.extend(self.shop_input(ShopInput::Load));
        }
        if screen == DmScreen::Apps {
            effects.extend(self.directory_input(DirectoryInput::Load));
        }
        effects
    }

    pub(super) fn add_friend(&mut self, username: String) -> Vec<Effect> {
        let username = username.trim().trim_start_matches('@').to_lowercase();
        let Some(dialog) = self
            .state
            .add_friend
            .as_mut()
            .filter(|dialog| !dialog.sending)
        else {
            return vec![];
        };
        if username.is_empty() {
            return vec![];
        }
        dialog.sending = true;
        dialog.outcome = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::AddFriend { username },
        ))]
    }

    pub(super) fn set_custom_status(
        &mut self,
        emoji: Option<String>,
        text: String,
        clear_after: ClearAfter,
    ) -> Vec<Effect> {
        let text = text.trim().to_owned();
        let emoji = emoji.filter(|emoji| !emoji.is_empty());
        if text.is_empty() && emoji.is_none() {
            return self.dispatch(Action::ClearCustomStatus);
        }
        let mut emoji_animated = false;
        let (emoji, emoji_id) = match emoji {
            Some(name) if name.contains(':') => match self.status_emoji(&name) {
                Ok(found) => {
                    emoji_animated = found.animated;
                    (
                        Some(found.text.trim_matches(':').to_owned()),
                        Some(found.id),
                    )
                }
                Err(error) => {
                    if let Some(editor) = &mut self.state.status_editor {
                        editor.error = Some(error.into());
                    } else {
                        // No dialog shows it, as from a Mode.
                        self.state.notice = Some(error.into());
                    }
                    return vec![];
                }
            },
            emoji => (emoji, None),
        };
        let status = chat::CustomStatus {
            text,
            emoji,
            emoji_id,
            emoji_animated,
            expires_at_ms: clear_after.at(chrono::Local::now()),
        };
        self.save_status(Some(status))
    }

    pub(super) fn answer_request(&self, accept: bool) -> Vec<Effect> {
        match self.state.selected_room() {
            Some(room) if room.request && room.network == Network::Matrix => {
                vec![Effect::Backend(Command::AnswerInvitation {
                    room: room.id.clone(),
                    accept,
                })]
            }
            Some(room) if room.request && self.state.discord_online => {
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::AnswerRequest {
                        room: room.id.clone(),
                        accept,
                    },
                ))]
            }
            _ => vec![],
        }
    }

    /// Keeps the profile beside a one-to-one DM to the open DM's other
    /// person, fetching the rest of a Discord profile once per person.
    pub(super) fn show_panel_profile(&mut self) -> Vec<Effect> {
        let room = self.state.one_to_one().filter(|_| self.state.profile_panel);
        let Some((room, person)) = room.and_then(|room| Some((room, room.person.clone()?))) else {
            self.state.panel_profile = None;
            return vec![];
        };
        if self
            .state
            .panel_profile
            .as_ref()
            .is_some_and(|view| view.profile.id == person)
        {
            return vec![];
        }
        let fetch = room.network == Network::Discord && !self.state.preview;
        let (room, profile) = (room.id.clone(), dm_profile(room, person.clone()));
        self.state.panel_profile = Some(Arc::new(ProfileView {
            profile,
            room: Some(room.clone()),
            large: false,
            loading: fetch,
            asked: fetch.then(std::time::Instant::now),
            kept: false,
            note: None,
            note_load: if fetch {
                NoteLoad::Loading
            } else {
                NoteLoad::Came
            },
            ..Default::default()
        }));
        if fetch {
            vec![Effect::Backend(Command::Discord(DiscordCommand::Profile {
                room,
                user: person,
                effect: self.state.cosmetics.effects,
                // The DM's panel wears the frame, as Discord's sidebar does.
                frame: self.state.cosmetics.frames,
            }))]
        } else {
            vec![]
        }
    }

    /// Reading the newest messages of an unread Discord channel reads it,
    /// as Discord's client does: once they're in view with the window in
    /// front, and the "New" divider is placed, so the view isn't about to
    /// jump to it, and Mark Unread didn't mark it unread since it opened. A
    /// forum reads on showing it. A muted one, which never shows as unread,
    /// reads the same. Matrix rooms are read in the backend.
    pub(super) fn mark_discord_read(&self) -> Vec<Effect> {
        match self.state.selected_room() {
            Some(room)
                // A window of older messages doesn't read the newest.
                if self.state.room_ready
                    && !self.state.detached
                    && (room.forum && self.looked_at()
                        || self.state.reading && self.read_marker.is_none())
                    && room.network == Network::Discord
                    && rooms::to_read(room)
                    && self.held_unread.as_ref() != Some(&room.id) =>
            {
                vec![Effect::Backend(Command::MarkRead {
                    room: room.id.clone(),
                    sync: self.state.sync_discord_reads,
                })]
            }
            _ => vec![],
        }
    }

    pub(super) fn list_discord(&mut self) -> Vec<Effect> {
        #[allow(unused_mut, reason = "only builds with Discord add to it")]
        let mut effects = vec![];
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord {
            let rung: Vec<String> = self
                .discord_index
                .rooms()
                .filter(|room| room.incoming)
                .map(|room| room.id.clone())
                .collect();
            self.discord_index
                .update(snapshot, self.state.show_hidden_channels);
            // A call that starts ringing this account notifies once, unless
            // it's set to Do Not Disturb.
            let silent = self.state.do_not_disturb();
            for room in self.discord_index.rooms() {
                if room.incoming
                    && !silent
                    && !rung.contains(&room.id)
                    && self.state.voice.room.as_ref() != Some(&room.id)
                {
                    let caller = room.people.first();
                    effects.push(Effect::Notify(chat::Alert {
                        room: room.id.clone(),
                        title: room.name.clone(),
                        body: match caller {
                            Some(caller) if room.person.is_none() => {
                                format!("{} is calling", caller.name)
                            }
                            _ => "Incoming call".into(),
                        },
                        picture: room
                            .avatar
                            .as_ref()
                            .and_then(|avatar| self.state.pictures.get(avatar).cloned()),
                        call: true,
                        mention: false,
                        relationship: false,
                        friend: None,
                        event: false,
                        notice: None,
                        english_body: true,
                    }));
                }
            }
        }
        #[cfg(feature = "discord")]
        effects.extend(self.new_channel_alerts());
        #[cfg(feature = "discord")]
        effects.extend(self.watch_voice());
        effects.extend(self.show_lists());
        effects
    }

    /// New Channel Alerts: a notification for each server channel listed
    /// since the last list, once the first list is known.
    #[cfg(feature = "discord")]
    fn new_channel_alerts(&mut self) -> Vec<Effect> {
        if !crate::extras::new_channel_alerts() {
            self.known_channels = None;
            return vec![];
        }
        // The same channels as before: nothing to make or compare a set of.
        if let Some(known) = &self.known_channels {
            let mut count = 0;
            let same = self
                .discord_index
                .rooms()
                .filter(|room| !room.direct && room.parent.is_none())
                .all(|room| {
                    count += 1;
                    known.contains(&room.id)
                });
            if same && count == known.len() {
                return vec![];
            }
        }
        let listed: std::collections::HashSet<String> = self
            .discord_index
            .rooms()
            .filter(|room| !room.direct && room.parent.is_none())
            .map(|room| room.id.clone())
            .collect();
        // An account signed in to for the first time lists nothing until it
        // connects: taken as the first list, all its channels would be new.
        if listed.is_empty() && self.known_channels.is_none() {
            return vec![];
        }
        let Some(known) = self.known_channels.replace(listed.clone()) else {
            return vec![];
        };
        if self.state.do_not_disturb() {
            return vec![];
        }
        // A server just joined, or back from an outage, lists all its
        // channels at once: none of them is new.
        let servers: std::collections::HashSet<&str> = known
            .iter()
            .filter_map(|room| discord::parse_room(room).map(|(guild, _)| guild))
            .collect();
        self.discord_index
            .rooms()
            .filter(|room| listed.contains(&room.id) && !known.contains(&room.id))
            .filter(|room| {
                discord::parse_room(&room.id).is_some_and(|(guild, _)| servers.contains(guild))
            })
            .take(5)
            .map(|room| {
                let guild = discord::parse_room(&room.id).map(|(guild, _)| guild.to_owned());
                let server =
                    self.state.servers.iter().find(|server| {
                        discord::parse_server(&server.id).map(str::to_owned) == guild
                    });
                Effect::Notify(chat::Alert {
                    room: room.id.clone(),
                    title: server
                        .map_or_else(|| "New Channel".to_owned(), |server| server.name.clone()),
                    body: if room.voice {
                        format!("New voice channel: {}", room.name)
                    } else {
                        format!("New channel: #{}", room.name)
                    },
                    picture: server
                        .and_then(|server| server.icon.as_ref())
                        .and_then(|icon| self.state.pictures.get(icon).cloned()),
                    call: false,
                    mention: false,
                    relationship: false,
                    friend: None,
                    event: false,
                    notice: None,
                    english_body: true,
                })
            })
            .collect()
    }

    /// Signs in with a passkey: on the two-factor step, when Discord offered
    /// one, as its second factor; on the sign-in form, with no password.
    pub(super) fn link_passkey(&mut self) -> Vec<Effect> {
        if self.state.preview || self.state.discord_linked || !cfg!(feature = "discord") {
            return vec![];
        }
        let effect = match &self.state.discord_link {
            // What the step offered and texted stays for a passkey
            // cancelled or refused.
            Some(DiscordLink::Mfa {
                ticket,
                passkey: Some(passkey),
                sms,
                texted,
                totp,
                instance,
                ..
            }) => Effect::LinkDiscordMfa {
                ticket: ticket.clone(),
                passkey: Some(passkey.clone()),
                code: None,
                sms: *sms,
                texted: texted.clone(),
                totp: *totp,
                instance: instance.clone(),
            },
            None | Some(DiscordLink::Failed(_)) => Effect::LinkDiscordPasskey,
            _ => return vec![],
        };
        self.state.discord_link = Some(DiscordLink::Checking);
        vec![effect]
    }

    /// How linking a Discord account goes, from [`Effect::LinkDiscord`].
    #[cfg(feature = "discord")]
    pub fn linking(&mut self, progress: crate::discord_link::Progress) -> Vec<Effect> {
        use crate::discord_link::Progress;
        let progress = match progress {
            // The banner asks for a new password once the account is in.
            Progress::PasswordOutdated => {
                self.state.update_password = true;
                return vec![];
            }
            // A username's check goes beside linking.
            Progress::Username { name, free } => {
                self.new_username_checked(name, free);
                return vec![];
            }
            Progress::Refused(errors) => {
                self.registration_refused(errors);
                return vec![];
            }
            progress => progress,
        };
        // Linking that was stopped says nothing more.
        let Some(link) = &mut self.state.discord_link else {
            return vec![];
        };
        match progress {
            // The QR code's news comes through `linking_qr`.
            Progress::Code(_)
            | Progress::Scanned { .. }
            | Progress::Expired
            | Progress::Cancelled
            | Progress::PasswordOutdated => {}
            Progress::Mfa {
                ticket,
                passkey,
                error,
                sms,
                texted,
                totp,
                instance,
            } => {
                *link = DiscordLink::Mfa {
                    ticket,
                    passkey,
                    error,
                    sms,
                    texted,
                    totp,
                    instance,
                }
            }
            Progress::Disabled {
                login,
                password,
                scheduled,
            } => {
                *link = DiscordLink::Disabled {
                    login,
                    password,
                    scheduled,
                }
            }
            Progress::Location {
                login,
                password,
                phone,
                error,
                sent,
            } => {
                *link = DiscordLink::Location {
                    login,
                    password,
                    phone,
                    error,
                    sent,
                }
            }
            Progress::Recover(recover) => *link = DiscordLink::Recover(recover),
            Progress::Suspended(suspension) => *link = DiscordLink::Suspended(suspension),
            Progress::Resent(failed) => self.code_resent(failed),
            Progress::ResetTexted(texted) => self.reset_texted(texted),
            // The browser shows the captcha; the dialog says so and can
            // open it again.
            Progress::Captcha(page) => {
                *link = DiscordLink::Captcha(page.clone());
                return vec![Effect::OpenPage(page)];
            }
            Progress::Failed(error) => {
                let ended = error == crate::discord_link::SAVED_LOGGED_OUT;
                *link = DiscordLink::Failed(error);
                // Not signed in after all: no password to change.
                self.state.update_password = false;
                // The saved account it was is listed as signed out now.
                if ended {
                    return vec![Effect::ListSavedAccounts];
                }
            }
            Progress::Refused(_) | Progress::Username { .. } => {}
            Progress::Linked => {
                // The QR code beside it goes.
                let mut effects = Vec::new();
                if self.state.discord_qr.take().is_some() {
                    effects.push(Effect::StopDiscordQr);
                }
                effects.extend(self.discord_linked_now());
                return effects;
            }
        }
        vec![]
    }

    /// How linking by QR code goes, from [`Effect::LinkDiscord`]: beside
    /// the sign-in form, which its news leaves as it is.
    #[cfg(feature = "discord")]
    pub fn linking_qr(&mut self, progress: crate::discord_link::Progress) -> Vec<Effect> {
        use crate::discord_link::Progress;
        // Linking that was stopped says nothing more.
        let Some(qr) = &mut self.state.discord_qr else {
            return vec![];
        };
        match progress {
            Progress::Code(address) => *qr = QrLink::Code(address),
            Progress::Scanned { name, avatar } => *qr = QrLink::Scanned { name, avatar },
            // The browser shows the captcha; the card says so and can open
            // it again.
            Progress::Captcha(page) => {
                *qr = QrLink::Captcha(page.clone());
                return vec![Effect::OpenPage(page)];
            }
            // A code that showed expired, so a new one replaces it. Without
            // one, the service turned BACKCORD away.
            Progress::Expired if *qr == QrLink::Starting => {
                *qr = QrLink::Failed(
                    "Discord's login service closed the connection. Try again.".into(),
                );
            }
            // Said no on the phone: a new code, as Discord's client shows.
            // One that already failed stays so, not connecting in a loop.
            Progress::Expired | Progress::Cancelled if qr.running() => {
                *qr = QrLink::Starting;
                return vec![Effect::LinkDiscord];
            }
            Progress::Failed(error) => *qr = QrLink::Failed(error),
            Progress::Linked => {
                self.state.discord_qr = None;
                // A password's sign-in under way beside it stops.
                let mut effects = Vec::new();
                if self.state.discord_link.take().is_some() {
                    effects.push(Effect::StopDiscordLink);
                }
                effects.extend(self.discord_linked_now());
                return effects;
            }
            // Only the form's linking says these.
            _ => {}
        }
        vec![]
    }

    /// An account just linked: a running BACKCORD connects it; one without
    /// Matrix signs in with it.
    #[cfg(feature = "discord")]
    fn discord_linked_now(&mut self) -> Vec<Effect> {
        self.state.discord_link = None;
        self.state.discord_linked = true;
        if self.state.account.is_some() {
            vec![Effect::Backend(Command::Discord(DiscordCommand::Start))]
        } else {
            self.start(chat::Start::Restore)
        }
    }

    /// Sends the custom status to Discord from its dialog, or from a Mode.
    pub(super) fn save_status(&mut self, status: Option<chat::CustomStatus>) -> Vec<Effect> {
        let from = if let Some(editor) = &mut self.state.status_editor {
            if editor.saving {
                return vec![];
            }
            editor.saving = true;
            editor.error = None;
            chat::StatusFrom::Dialog
        } else if self.state.discord_user.is_none() || self.state.preview {
            // A Mode sets it with no dialog open: only an account can.
            return vec![];
        } else {
            chat::StatusFrom::Mode
        };
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SetCustomStatus(status, from),
        ))]
    }

    /// The custom emoji for a status, by its `:name:` or its `name:id` key,
    /// which only Nitro may use.
    pub(super) fn status_emoji(&self, name: &str) -> Result<chat::CustomEmoji, &'static str> {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord {
            if !snapshot
                .account
                .as_ref()
                .is_some_and(|account| account.premium_type > 0)
            {
                return Err("A custom emoji in a status needs Discord Nitro.");
            }
            return snapshot
                .servers
                .iter()
                .flat_map(|server| server.emojis.iter())
                .find(|emoji| {
                    emoji.available
                        && (format!(":{}:", emoji.name) == name
                            || format!("{}:{}", emoji.name, emoji.id) == name)
                })
                .map(|emoji| chat::CustomEmoji {
                    text: format!(":{}:", emoji.name),
                    id: emoji.id.clone(),
                    animated: emoji.animated,
                    usable: true,
                    picture: backcord_discord::ready::custom_emoji(
                        &emoji.id,
                        emoji.animated,
                        chat::EMOJI_PICTURE_SIZE,
                    ),
                })
                .ok_or("None of your servers has that emoji.");
        }
        let _ = name;
        Err("Discord isn't linked on this device.")
    }

    pub(super) fn change_relationship(
        &self,
        user: String,
        change: chat::RelationshipChange,
        location: &'static str,
    ) -> Vec<Effect> {
        if self.state.discord_user.is_none() || self.state.preview {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::Relationship {
                user,
                change,
                location,
            },
        ))]
    }

    /// The messages shown made again with what changed here; in the
    /// preview they're the window's own.
    pub(super) fn render_again(&self) -> Vec<Effect> {
        if self.state.preview {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::RenderAgain,
        ))]
    }

    /// Mark User: marks `user`, holding the name they show by now (their
    /// local nickname, or a friend's, over theirs), or unmarks them.
    pub(super) fn mark_user(&mut self, user: &str, on: bool) -> Vec<Effect> {
        #[cfg(feature = "discord")]
        {
            let name = on.then(|| {
                backcord_discord::local_names::of(user)
                    .map(str::to_owned)
                    .or_else(|| {
                        let friend = self.state.friends.iter().find(|friend| friend.id == user)?;
                        friend.nickname.clone()
                    })
                    .or_else(|| self.state.person(user).map(|person| person.name))
                    .or_else(|| self.state.dm_with(user).map(|room| room.name.clone()))
                    .or_else(|| {
                        let names = self.discord.as_ref()?.names.read();
                        names.user_name(user).map(str::to_owned)
                    })
                    .unwrap_or_default()
            });
            backcord_discord::local_names::mark(user, name.as_deref());
        }
        #[cfg(not(feature = "discord"))]
        let _ = (user, on);
        self.state.people_changed();
        self.render_again()
    }

    /// Opens a dialog about a Discord user, from their DM's menu, their
    /// menu as a server member or their profile's, which `location` names,
    /// fetching the note it shows. A server's own dialogs open through
    /// [`Self::ask_member`].
    pub(super) fn ask_person(
        &mut self,
        user: String,
        ask: PersonAsk,
        location: &'static str,
    ) -> Vec<Effect> {
        if self.state.discord_user.is_none()
            || self.state.preview
            || self.state.relation(&user) == Relation::Me
            || user.starts_with('@')
        {
            return vec![];
        }
        if ask == PersonAsk::Call && self.state.skip_call_prompt {
            return self.call_person(user);
        }
        let friend = self.state.friends.iter().find(|friend| friend.id == user);
        // As their DM names them, or the open channel, or their profile.
        let name = self
            .state
            .dm_with(&user)
            .map(|room| room.name.clone())
            .or_else(|| self.state.person(&user).map(|person| person.name))
            .or_else(|| friend.map(|friend| friend.name.clone()))
            .or_else(|| {
                self.state
                    .profile
                    .as_ref()
                    .filter(|view| view.profile.id == user)
                    .map(|view| view.profile.name.clone())
            });
        let Some(name) = name else {
            return vec![];
        };
        let text = match ask {
            PersonAsk::Note => None,
            PersonAsk::Nickname => match friend {
                Some(friend) => Some(friend.nickname.clone().unwrap_or_default()),
                None => return vec![],
            },
            PersonAsk::NameHistory => Some(String::new()),
            PersonAsk::LocalName => {
                #[cfg(feature = "discord")]
                let kept = backcord_discord::local_names::given(&user)
                    .unwrap_or_default()
                    .to_owned();
                #[cfg(not(feature = "discord"))]
                let kept = String::new();
                Some(kept)
            }
            PersonAsk::LocalNote | PersonAsk::LocalFlag => {
                #[cfg(feature = "discord")]
                let kept = if ask == PersonAsk::LocalNote {
                    backcord_discord::local_notes::NOTES.of(&user)
                } else {
                    backcord_discord::local_notes::FLAGS.of(&user)
                }
                .unwrap_or_default();
                #[cfg(not(feature = "discord"))]
                let kept = String::new();
                Some(kept)
            }
            PersonAsk::LocalLook(crate::people_plus::LocalLook::Birthday) => {
                if !self.state.bookmarks.shelf.came() {
                    let again = self.state.bookmarks.shelf.failed();
                    let read: Vec<Effect> = self.read_shelf(again).into_iter().collect();
                    if !self.state.bookmarks.shelf.came() {
                        self.state.notice = Some(super::birthdays::NOT_READ.into());
                        return read;
                    }
                }
                let known = self.state.bookmarks.shelf.birthday(&user);
                Some(known.map(Birthday::written).unwrap_or_default())
            }
            PersonAsk::LocalLook(look) => Some(crate::people_plus::kept(look, &user)),
            PersonAsk::Call | PersonAsk::Unfriend | PersonAsk::Block => Some(String::new()),
            PersonAsk::ServerNickname | PersonAsk::Timeout | PersonAsk::Kick | PersonAsk::Ban => {
                return vec![];
            }
        };
        self.state.person_dialog = Some(PersonDialog {
            user: user.clone(),
            name,
            ask,
            location,
            text,
            saving: false,
            error: None,
            server: None,
            choice: 0,
            length: String::new(),
            others: Vec::new(),
            pending: 0,
            done: Vec::new(),
        });
        if ask == PersonAsk::Note {
            vec![Effect::Backend(Command::Discord(DiscordCommand::Note {
                user,
            }))]
        } else {
            vec![]
        }
    }

    /// Carries out what the person dialog asks for: saving the note or
    /// nickname written, unfriending or blocking, or a member's change with
    /// its reason.
    pub(super) fn answer_person(&mut self, text: String) -> Vec<Effect> {
        let Some(dialog) = self
            .state
            .person_dialog
            .as_mut()
            .filter(|dialog| !dialog.saving && dialog.text.is_some())
        else {
            return vec![];
        };
        let user = dialog.user.clone();
        let location = dialog.location;
        let text = text.trim().to_owned();
        let command = match dialog.ask {
            PersonAsk::Call => {
                self.state.person_dialog = None;
                return self.call_person(user);
            }
            PersonAsk::NameHistory => {
                self.state.person_dialog = None;
                return vec![];
            }
            PersonAsk::LocalName => {
                #[cfg(feature = "discord")]
                backcord_discord::local_names::set(&user, &text);
                self.state.person_dialog = None;
                self.state.people_changed();
                return self.render_again();
            }
            PersonAsk::LocalNote | PersonAsk::LocalFlag => {
                #[cfg(feature = "discord")]
                if dialog.ask == PersonAsk::LocalNote {
                    backcord_discord::local_notes::NOTES.set(&user, &text);
                } else {
                    backcord_discord::local_notes::FLAGS.set(&user, &text);
                }
                self.state.person_dialog = None;
                self.state.people_changed();
                return vec![];
            }
            PersonAsk::LocalLook(crate::people_plus::LocalLook::Birthday) => {
                let day = Birthday::parse(&text);
                if day.is_none() && !text.is_empty() {
                    dialog.error = Some(super::birthdays::NO_DATE.to_owned());
                    return vec![];
                }
                self.state.person_dialog = None;
                self.state.people_changed();
                return self.shelf(ShelfInput::Birthday { user, day });
            }
            PersonAsk::LocalLook(look) => {
                crate::people_plus::keep(look, &user, &text);
                self.state.person_dialog = None;
                self.state.people_changed();
                return self.render_again();
            }
            PersonAsk::Note => DiscordCommand::SetNote { user, note: text },
            PersonAsk::Nickname => DiscordCommand::SetNickname {
                user,
                nickname: text,
            },
            PersonAsk::Unfriend | PersonAsk::Block => {
                let change = if dialog.ask == PersonAsk::Block {
                    chat::RelationshipChange::Block
                } else {
                    chat::RelationshipChange::Unfriend
                };
                let others = std::mem::take(&mut dialog.others);
                self.state.person_dialog = None;
                if !others.is_empty() {
                    self.state.picked.clear();
                }
                // Discord's client names a confirmation by the menu it came from.
                return std::iter::once(user)
                    .chain(others)
                    .flat_map(|user| self.change_relationship(user, change, location))
                    .collect();
            }
            PersonAsk::ServerNickname | PersonAsk::Timeout | PersonAsk::Kick | PersonAsk::Ban => {
                let Some(server) = dialog.server.clone() else {
                    return vec![];
                };
                let own = dialog.ask == PersonAsk::Timeout && dialog.choice >= TIMEOUT_TIMES.len();
                let length = own.then(|| members::timeout_length(&dialog.length));
                if length == Some(None) {
                    dialog.error = Some(
                        "Write how long, such as 60s, 90m, 2h 30m or 3d, up to 28 days.".to_owned(),
                    );
                    return vec![];
                }
                let change = members::change(dialog.ask, dialog.choice, length.flatten(), text);
                // Several picked together: one change each, the dialog
                // waiting for every answer.
                let users: Vec<String> = std::iter::once(user)
                    .chain(dialog.others.iter().cloned())
                    .filter(|user| !dialog.done.contains(user))
                    .collect();
                dialog.saving = true;
                dialog.error = None;
                dialog.pending = users.len();
                return users
                    .into_iter()
                    .map(|user| {
                        Effect::Backend(Command::Discord(DiscordCommand::Member {
                            server: server.clone(),
                            user,
                            change: change.clone(),
                        }))
                    })
                    .collect();
            }
        };
        dialog.saving = true;
        dialog.error = None;
        vec![Effect::Backend(Command::Discord(command))]
    }

    /// The notification of a friend who started playing `game`: Phoenix's
    /// words, translated by the window. A click opens their DM where
    /// there's one.
    #[cfg(feature = "discord")]
    fn game_alert(&self, friend: &backcord_discord::service::Friend, game: &str) -> chat::Alert {
        let room = self
            .state
            .rooms
            .iter()
            .find(|room| room.direct && room.person.as_deref() == Some(friend.user_id.as_str()))
            .map(|room| room.id.clone())
            .unwrap_or_default();
        chat::Alert {
            room,
            title: "Somebody Playin'".into(),
            body: format!("{} started playing {game}!", friend.name),
            picture: self.state.pictures.get(&friend.avatar).cloned(),
            call: false,
            mention: false,
            relationship: false,
            friend: None,
            event: false,
            notice: Some(chat::OwnNotice::Game),
            english_body: true,
        }
    }

    /// Status Alerts' notification of what someone watched did: the words
    /// are English, translated by the window. A click opens their DM where
    /// there's one.
    #[cfg(feature = "discord")]
    fn status_alert(&self, told: crate::localedit_status::Told) -> chat::Alert {
        let room = self
            .state
            .rooms
            .iter()
            .find(|room| room.direct && room.person.as_deref() == Some(told.user.as_str()))
            .map(|room| room.id.clone())
            .unwrap_or_default();
        chat::Alert {
            room,
            title: "Status Alerts".into(),
            body: told.words,
            picture: told
                .avatar
                .as_ref()
                .and_then(|avatar| self.state.pictures.get(avatar).cloned()),
            call: false,
            mention: false,
            relationship: false,
            friend: None,
            event: false,
            notice: Some(chat::OwnNotice::Status),
            english_body: true,
        }
    }

    /// Shows what a Discord snapshot says about the account and its lists.
    #[cfg(feature = "discord")]
    pub(super) fn show_snapshot(
        &mut self,
        snapshot: Arc<backcord_discord::service::Snapshot>,
    ) -> Vec<Effect> {
        // I Remember You: who and which servers it has now.
        crate::people_plus::remember(&snapshot);
        // Presence Lab: where the people followed are in voice; Mutual
        // Scanner: whose account it is.
        crate::presence_lab::observe(&snapshot);
        crate::mutual_scanner::observe(&snapshot);
        // Stalking: where the people stalked are in voice.
        crate::stalking::observe(&snapshot);
        if let Some(effects) = self.sign_in_again(&snapshot) {
            return effects;
        }
        self.state.discord_online = snapshot.status == backcord_discord::service::Status::Online;
        if let Some(account) = &snapshot.account {
            self.state.account_username =
                Some(account.username.clone()).filter(|name| !name.is_empty());
        }
        // Without Matrix, the account is Discord's.
        #[cfg(not(feature = "matrix"))]
        {
            use backcord_discord::service::Status;
            self.state.online = self.state.discord_online;
            if let Some(account) = &snapshot.account {
                self.state.account_name = Some(account.name.clone());
                self.state.account_avatar = Some(account.avatar.clone());
                self.state
                    .account_decoration
                    .clone_from(&account.decoration);
                self.state.account_nameplate = account.nameplate.clone().map(Into::into);
                self.state.account_style = snapshot
                    .user_id
                    .as_deref()
                    .and_then(|me| snapshot.names.read().style(None, me))
                    .map(Into::into);
            }
            self.state.account_status = Some(match &snapshot.status {
                Status::Online => "Online".into(),
                Status::Connecting => "Connecting to Discord...".into(),
                Status::Offline(reason) => reason.clone(),
            });
        }
        self.state.discord_linked = true;
        if self.state.discord_user != snapshot.user_id {
            self.ask_pictures_again();
            // Another account's servers have others in voice.
            self.voice_seen = None;
            // Signed in again, it's no longer one to sign in to.
            if let Some(me) = &snapshot.user_id {
                self.state
                    .signed_out_accounts
                    .retain(|account| account.id != *me);
            }
        }
        self.state.discord_user.clone_from(&snapshot.user_id);
        self.state.discord_presence =
            Some(snapshot.presence.clone()).filter(|presence| !presence.is_empty());
        if !Arc::ptr_eq(&self.state.discord_friends, &snapshot.friends) {
            self.state.discord_friends = snapshot.friends.clone();
            self.state.people_changed();
        }
        use backcord_discord::service::Snapshot;
        // The tracker shares each list of people between snapshots while it
        // stays the same, so one the last snapshot shared shows already.
        let earlier = self.discord.as_deref();
        let changed = |same: fn(&Snapshot, &Snapshot) -> bool| {
            earlier.is_none_or(|earlier| !same(earlier, &snapshot))
        };
        if changed(|a, b| Arc::ptr_eq(&a.blocked_list, &b.blocked_list)) {
            self.state.discord_blocked = snapshot
                .blocked_list
                .iter()
                .map(|blocked| chat::Blocked {
                    id: blocked.user_id.clone(),
                    name: blocked.name.clone(),
                    username: blocked.username.clone(),
                    avatar: Some(blocked.avatar.clone()),
                })
                .collect();
            self.state.people_changed();
        }
        self.state.discord_ignored = snapshot.ignored.clone();
        self.state.discord_names = Some(snapshot.names.clone());
        // Status Alerts: what the people watched did since the last
        // snapshot; none in Do Not Disturb unless its settings say so.
        let status: Vec<Effect> = crate::localedit_status::watch(
            earlier,
            &snapshot,
            crate::clock::now_ms(),
            self.state.do_not_disturb(),
        )
        .into_iter()
        .map(|told| Effect::Notify(self.status_alert(told)))
        .collect();
        let mut games = Vec::new();
        if changed(|a, b| Arc::ptr_eq(&a.friend_list, &b.friend_list)) {
            // A friend who starts a game notifies, as Phoenix's Friend
            // Gaming Activity does where the window turns it on.
            if let Some(earlier) = earlier
                && !self.state.do_not_disturb()
            {
                games = started_games(&earlier.friend_list, &snapshot.friend_list)
                    .map(|(friend, game)| self.game_alert(friend, game))
                    .map(Effect::Notify)
                    .collect();
            }
            let same_people = earlier
                .is_some_and(|earlier| same_friends(&earlier.friend_list, &snapshot.friend_list));
            self.state.friends = snapshot
                .friend_list
                .iter()
                .map(|friend| chat::Friend {
                    id: friend.user_id.clone(),
                    name: friend.name.clone(),
                    nickname: friend.nickname.clone(),
                    avatar: Some(friend.avatar.clone()),
                    decoration: friend.decoration.clone(),
                    presence: friend.presence.map(discord::presence),
                    activity: friend.activity.clone(),
                    activities: friend.activities.clone(),
                    since: friend.since,
                })
                .collect();
            if same_people {
                self.state.friends_moved();
            } else {
                self.state.people_changed();
            }
        }
        self.state.custom_status =
            snapshot
                .custom_status
                .as_ref()
                .map(|custom| chat::CustomStatus {
                    text: custom.text.clone(),
                    emoji: custom.emoji_name.clone(),
                    emoji_id: custom.emoji_id.clone(),
                    emoji_animated: custom.emoji_animated,
                    expires_at_ms: custom.expires_at_ms,
                });
        self.state.discord_show_game = snapshot.show_game;
        self.state.reaction_notifications = snapshot
            .account
            .as_ref()
            .map_or(0, |account| account.reaction_notifications);
        self.state.discord_status_until = snapshot.status_until;
        if changed(|a, b| Arc::ptr_eq(&a.privacy, &b.privacy)) {
            self.state.discord_privacy = snapshot.privacy.clone();
        }
        self.state.soundboard_volume = snapshot
            .soundboard_volume
            .unwrap_or(backcord_discord::soundboard::DEFAULT_VOLUME);
        self.state.stream_previews_hidden = snapshot.stream_previews_hidden;
        self.state.clips_voice_allowed = snapshot.clips_voice_allowed;
        if changed(|a, b| Arc::ptr_eq(&a.join_sounds, &b.join_sounds)) {
            self.state.join_sounds = snapshot
                .join_sounds
                .iter()
                .map(|join| JoinSound {
                    server: join.server.clone(),
                    sound: join.sound.clone(),
                    guild: join.guild.clone(),
                })
                .collect();
        }
        let mut favorites_changed = false;
        if changed(|a, b| Arc::ptr_eq(&a.favorites, &b.favorites)) {
            let favorites: Vec<chat::Favorite> = snapshot
                .favorites
                .items
                .iter()
                .map(|item| chat::Favorite {
                    id: item.id.clone(),
                    category: item.category,
                    name: item.nickname.clone(),
                    parent: item.parent.clone(),
                    collapsed: item.collapsed,
                    channel_type: item.channel_type,
                })
                .collect();
            if self.state.favorites != favorites {
                self.state.favorites = favorites;
                self.state.list_changes = self.state.list_changes.wrapping_add(1);
                favorites_changed = true;
            }
        }
        if changed(|a, b| Arc::ptr_eq(&a.own_activities, &b.own_activities)) {
            self.state.discord_activities = snapshot.own_activities.clone();
        }
        self.state.spotify_linked = snapshot.spotify_linked;
        if changed(|a, b| {
            a.now_playing.as_ref().map(Arc::as_ptr) == b.now_playing.as_ref().map(Arc::as_ptr)
        }) {
            self.state.spotify = snapshot.now_playing.as_deref().map(|now| chat::NowPlaying {
                title: now.title.clone(),
                artists: now.artists.clone(),
                cover: now.cover.clone(),
                playing: now.playing,
                likeable: now.track.is_some(),
                liked: now.liked,
            });
        }
        let playing = snapshot.playing.as_deref();
        // Snapshots come often; the game rarely changes.
        let shown = self.state.discord_playing.as_ref();
        if shown.map(|shown| (shown.name.as_str(), shown.started_ms))
            != playing.map(|playing| (playing.name.as_str(), playing.started_ms))
        {
            self.state.discord_playing = playing.map(|playing| chat::Playing {
                name: playing.name.clone(),
                started_ms: playing.started_ms,
            });
        }
        let mut requested = Vec::new();
        if changed(|a, b| Arc::ptr_eq(&a.friend_requests, &b.friend_requests)) {
            // A request that comes while BACKCORD runs notifies, as on
            // Discord, with Accept and Ignore; not those READY lists.
            if earlier.is_some() && !self.state.do_not_disturb() {
                requested = snapshot
                    .friend_requests
                    .iter()
                    .filter(|request| request.incoming && !request.spam)
                    .filter(|request| {
                        !self
                            .state
                            .friend_requests
                            .iter()
                            .any(|known| known.id == request.user_id)
                    })
                    .map(|request| chat::Alert {
                        room: String::new(),
                        title: request.name.clone(),
                        body: "Sent a friend request.".into(),
                        picture: self.state.pictures.get(&request.avatar).cloned(),
                        call: false,
                        mention: false,
                        relationship: false,
                        friend: Some(request.user_id.clone()),
                        event: false,
                        notice: None,
                        english_body: false,
                    })
                    .map(Effect::Notify)
                    .collect();
            }
            self.state.friend_requests = snapshot
                .friend_requests
                .iter()
                .map(|request| chat::FriendRequest {
                    id: request.user_id.clone(),
                    name: request.name.clone(),
                    username: request.username.clone(),
                    avatar: Some(request.avatar.clone()),
                    incoming: request.incoming,
                    spam: request.spam,
                    since: request.since,
                })
                .collect();
            self.state.people_changed();
        }
        // The earlier snapshot still holds its servers' categories and roles,
        // so sharing them means nothing about them changed.
        let changed = self.discord.as_ref().is_none_or(|earlier| {
            snapshot.servers.len() != earlier.servers.len()
                || snapshot
                    .servers
                    .iter()
                    .zip(&earlier.servers)
                    .any(|(now, then)| {
                        now.id != then.id
                            || !Arc::ptr_eq(&now.categories, &then.categories)
                            || !Arc::ptr_eq(&now.roles, &then.roles)
                    })
        });
        if changed {
            self.state.category_changes = self.state.category_changes.wrapping_add(1);
        }
        let emoji_changed = self.discord.as_ref().is_none_or(|earlier| {
            snapshot.servers.len() != earlier.servers.len()
                || snapshot
                    .servers
                    .iter()
                    .zip(&earlier.servers)
                    .any(|(now, then)| now.id != then.id || !Arc::ptr_eq(&now.emojis, &then.emojis))
        });
        let stickers_changed = self.discord.as_ref().is_none_or(|earlier| {
            snapshot.servers.len() != earlier.servers.len()
                || snapshot
                    .servers
                    .iter()
                    .zip(&earlier.servers)
                    .any(|(now, then)| {
                        now.id != then.id || !Arc::ptr_eq(&now.stickers, &then.stickers)
                    })
        });
        let watched = self.watch_relationships(&snapshot, &requested);
        self.discord = Some(snapshot);
        self.follow_profile_roles();
        let mut effects = self.list_discord();
        // In the Favorites, a conversation taken out of them elsewhere
        // gives way to another of them.
        if favorites_changed {
            effects.extend(self.leave_unfavorited());
        }
        effects.extend(requested);
        effects.extend(games);
        effects.extend(status);
        effects.extend(self.follow_game());
        effects.extend(watched);
        self.refresh_browse();
        effects.extend(self.refresh_boosts());
        effects.extend(self.follow_server_settings());
        effects.extend(self.follow_channel_settings());
        effects.extend(self.mark_discord_read());
        effects.extend(self.mark_aside_read());
        self.follow_found_threads();
        // Posts that came to the forum on screen want their first messages.
        effects.extend(self.ask_starters());
        if emoji_changed {
            effects.extend(self.cache_emoji_pictures());
        }
        effects.extend(self.prefetch_gifs());
        // The main window fetches them into the disk cache that a chat window
        // reads too, and keeps the Shop's catalog there.
        let ahead = !scheduled::chat_window();
        if ahead {
            effects.extend(self.prefetch_server_icons());
        }
        // The sticker picker's default packs, their pictures fetched ahead,
        // so it opens at once.
        effects.extend(self.load_sticker_packs());
        // The Shop's catalog and its first pictures, read ahead in the
        // background, so the Shop opens at once.
        if ahead {
            effects.extend(self.precache_shop());
        }
        // The profile frames and effects, kept and the shop's, so each card
        // wears its own at once.
        effects.extend(self.remember_account());
        if (self.state.cosmetics.frames || self.state.cosmetics.effects) && !self.frames_asked {
            self.frames_asked = true;
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::ProfileFrames,
            )));
        }
        // Every server's stickers come with the snapshot, as Discord's client
        // reads them from READY: their pictures are fetched ahead as a list
        // comes or changes, and an open picker lists what changed.
        if stickers_changed {
            if self.state.stickers.open {
                self.follow_sticker_server();
            }
            effects.extend(self.prefetch_stickers());
        }
        effects.extend(self.ask_activity());
        effects.extend(self.badge_farm_reload());
        effects
    }

    /// Fetches every server's icon into the disk cache ahead of the sticker
    /// and emoji pickers, whose rails show them all: each is a small picture,
    /// and asking for them as a picker opens leaves the rail blank meanwhile.
    #[cfg(feature = "discord")]
    fn prefetch_server_icons(&mut self) -> Option<Effect> {
        let prefetched = &mut self.server_icons_prefetched;
        let icons: Vec<String> = self
            .discord
            .as_ref()?
            .servers
            .iter()
            .filter_map(|server| server.icon.as_ref())
            .filter(|url| !url.is_empty() && !prefetched.contains(*url))
            .cloned()
            .collect();
        prefetched.extend(icons.iter().cloned());
        (!icons.is_empty()).then_some(Effect::Backend(Command::Discord(
            DiscordCommand::PrefetchPictures(icons),
        )))
    }

    /// Keeps the connected account's login to switch back to, as it connects
    /// and when its name or avatar change, so Switch Accounts and the
    /// sign-in screen offer every account used here, not only those left by
    /// a switch.
    #[cfg(feature = "discord")]
    fn remember_account(&mut self) -> Vec<Effect> {
        let (Some(id), Some(name)) = (&self.state.discord_user, &self.state.account_name) else {
            return vec![];
        };
        if self.state.preview || !self.state.discord_online {
            return vec![];
        }
        let account = chat::SavedAccount {
            id: id.clone(),
            name: name.clone(),
            avatar: self.state.account_avatar.clone(),
        };
        if self.remembered.as_ref() == Some(&account) {
            return vec![];
        }
        self.remembered = Some(account.clone());
        // The main window keeps it, for both.
        if scheduled::chat_window() {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::Remember(
            account,
        )))]
    }

    /// Keeps the linked account's login and switches to the saved account
    /// `to`, or to the sign-in for another; BACKCORD connects again after.
    pub(super) fn switch_account(&mut self, to: Option<String>) -> Vec<Effect> {
        if !self.state.discord_linked || self.state.busy {
            return vec![];
        }
        if to.is_some() && to == self.state.discord_user {
            return vec![];
        }
        // The login is the main window's too, which would stay on the
        // account left while the next start signs in to the other.
        if scheduled::chat_window() {
            self.state.notice = Some("Switch accounts in BACKCORD's main window.".into());
            return vec![];
        }
        let current = self
            .state
            .discord_user
            .clone()
            .map(|id| chat::SavedAccount {
                name: self
                    .state
                    .account_name
                    .clone()
                    .unwrap_or_else(|| id.clone()),
                avatar: self.state.account_avatar.clone(),
                id,
            });
        // What this account was doing that the next mustn't inherit: its
        // deletions stop, and what Undo Send held waits in its composer.
        let mut effects = self.stop_every_deletion();
        effects.extend(self.sendguard_put_back());
        // An emoji deleted that Undo could still bring back goes now, as when
        // its page closes: the settings close with the account.
        effects.extend(self.leave_expressions());
        self.leave_place(to.is_some());
        self.state.busy = true;
        self.state.notice = Some("Switching accounts...".into());
        effects.push(Effect::Backend(Command::Discord(DiscordCommand::Switch {
            current,
            to,
        })));
        effects
    }

    /// Discord refused the saved login (4004): it was signed out, from
    /// Devices, by a new password or a security check, and won't connect
    /// again. Rather than "can't connect" under the profile and in every
    /// conversation until the person signs out and in themselves, the dead
    /// login is forgotten and the sign-in shows, saying why, the account
    /// offered there to sign in to again, its name and picture kept. Once:
    /// the sign-in's note marks it.
    #[cfg(feature = "discord")]
    fn sign_in_again(
        &mut self,
        snapshot: &backcord_discord::service::Snapshot,
    ) -> Option<Vec<Effect>> {
        use backcord_discord::service::{REFUSED_LOGIN, Status};
        let refused =
            matches!(&snapshot.status, Status::Offline(reason) if reason == REFUSED_LOGIN);
        let noted = matches!(
            &self.state.discord_link,
            Some(DiscordLink::Failed(note)) if note == REFUSED_LOGIN
        );
        if !refused || noted || self.state.preview {
            return None;
        }
        self.state.discord_link = Some(DiscordLink::Failed(REFUSED_LOGIN.into()));
        // A chat window only closes (`chatwin::sync` in backcord-iced): the
        // saved login is the main window's to forget, and by now may be one
        // it signed in to again.
        if scheduled::chat_window() {
            tracing::warn!("Discord refused this chat window's login");
            return Some(vec![]);
        }
        tracing::warn!("Discord refused the saved login: signing out, to sign in again");
        // The account is kept before unlinking, which forgets the saved
        // entries holding the linked login and what each signs in with:
        // after it, the email to type was already gone.
        let mut effects = self.cancel_every_mfa();
        let user = snapshot
            .user_id
            .clone()
            .or_else(|| self.state.discord_user.clone());
        let name = self
            .state
            .account_name
            .clone()
            .or_else(|| {
                snapshot
                    .account
                    .as_ref()
                    .map(|account| account.name.clone())
            })
            .filter(|name| !name.is_empty());
        // The account stays, without its login, for the sign-in screen to
        // offer signing in to it again, as Discord's does; one whose name
        // isn't known yet has nothing to show, and goes.
        effects.extend(user.map(|id| {
            Effect::Backend(Command::Discord(match name {
                Some(name) => DiscordCommand::SignedOut(chat::SavedAccount {
                    id,
                    name,
                    avatar: self.state.account_avatar.clone(),
                }),
                None => DiscordCommand::ForgetAccount(id),
            }))
        }));
        effects.push(Effect::Backend(Command::Discord(DiscordCommand::Unlink)));
        Some(effects)
    }

    /// Forgets the Discord account after it was unlinked.
    pub(super) fn forget_discord(&mut self) -> Vec<Effect> {
        // Its deletions stop: they'd go on with the login just forgotten.
        let mut effects = self.stop_every_deletion();
        #[cfg(feature = "discord")]
        {
            self.discord = None;
            self.discord_real = None;
            self.state.view_as = None;
            self.discord_index = discord::Index::default();
            self.emoji_prefetched.clear();
            self.frames_asked = false;
            self.remembered = None;
        }
        self.state.discord_linked = false;
        self.state.discord_online = false;
        self.state.sign_out_deletes = false;
        // Anti-Disconnect has no account left to join a channel with.
        self.state.rejoining = None;
        if let Some(user) = self.state.discord_user.take() {
            self.account_places.forget(&user);
        }
        // Linked again, its Delete all DMs goes on, and so does Delete my
        // messages in servers.
        self.wipe_asked = None;
        self.servers_asked = None;
        self.state.discord_friends = Arc::default();
        self.state.discord_blocked.clear();
        self.state.discord_ignored = Arc::default();
        self.forget_activity_feed();
        #[cfg(feature = "discord")]
        {
            self.state.discord_names = None;
        }
        self.state.person_dialog = None;
        self.state.server_settings = None;
        self.state.channel_settings = None;
        self.state.browse = None;
        self.state.boosts_page = None;
        self.state.mfa.clear();
        self.state.linked = Linked::default();
        self.state.family = Family::default();
        self.state.bookmarks = Bookmarks::default();
        // The next account's inbox would open on the old one's mentions.
        self.state.inbox = Inbox::default();
        self.state.peek = None;
        self.state.for_you = Loaded::default();
        self.state.friends.clear();
        self.state.friend_requests.clear();
        self.state.people_changed();
        self.state.custom_status = None;
        // The next account's popover would show the old one's card until its
        // own came.
        self.state.account_profile = None;
        self.state.discord_show_game = false;
        self.state.discord_status_until = None;
        self.state.discord_privacy = Arc::default();
        self.state.data_privacy = Default::default();
        self.state.discord_playing = None;
        self.state.discord_activities = Default::default();
        self.state.join_sounds.clear();
        self.state.sound_catalog = None;
        // Developer Portal's applications and teams, and a change whose
        // answer won't come now.
        self.state.developer_tools_dev.clear();
        // Summaries and hubs of servers the next account may not be in.
        self.state.channel_extras_reads.clear();
        // My Account's pages, and what the account was asked to do. They
        // used to stay: after unlinking, or a login Discord refused, My
        // Account showed the old account's email and devices, and an
        // answer still owed to its dialog blocked the next one.
        self.state.security = Default::default();
        self.state.update_password = false;
        self.state.accepting_agreements = false;
        self.forget_discord_work();
        effects.extend(self.show_lists());
        // Its forum and pins, closed with its rooms, were just kept again.
        self.forget_put_aside();
        effects
    }

    /// What was written in Discord's rooms and waited to go, and the pages
    /// and dialogs only its answers fill: with Matrix signed in the window
    /// stays, and the next account linked would send and show them as its
    /// own.
    fn forget_discord_work(&mut self) {
        let other = |room: &str| Network::of(room) != Network::Discord;
        self.sendguard_forget_discord();
        self.forget_bring_backs();
        self.scheduled_hold = Default::default();
        self.forget_unfinished();
        // Nor what's kept to show at once.
        self.forget_put_aside();
        self.inbox_wait = None;
        let state = &mut self.state;
        state.drafts.retain(|room, _| other(room));
        state.compose.retain(|room, _| other(room));
        state.staged.retain(|room, _| other(room));
        // Only Discord's channels have these.
        state.new_posts.clear();
        state.channel_dialog = None;
        state.edit.take_if(|edit| !other(&edit.room));
        state.sending.take_if(|room| !other(room));
        state.saving.retain(|saving| other(&saving.edit.room));
        state.scheduled = Default::default();
        state.unsent = Arc::default();
        state.pending_server_voice.clear();
        state.asked_voice.clear();
        state.slash = Default::default();
        state.app_commands = Default::default();
        state.places_used = PlacesUsed {
            visited: std::mem::take(&mut state.places_used.visited)
                .into_iter()
                .filter(|room| other(room))
                .collect(),
            ..Default::default()
        };
        state.gifs = Default::default();
        state.favorite_gifs = None;
        state.favorite_gifs_changed = state.favorite_gifs_changed.wrapping_add(1);
        // A star would write the old account's favourites to the next one's.
        state.discord_emojis = Default::default();
        state.shop = Default::default();
        state.inventory = Default::default();
        state.billing = Default::default();
        // The Quests page's sort, filters and Questify's settings are this
        // device's, as in `reset`.
        let quests = std::mem::take(&mut state.quests);
        state.quests.sort = quests.sort;
        state.quests.filters = quests.filters;
        state.quests.questify = quests.questify.map(|questify| Questify {
            auto_enroll: false,
            auto_complete: false,
            ..questify
        });
        state.invite = None;
        state.join = None;
        state.explore = None;
        state.membership = None;
        state.server_guide = None;
        state.guide_task = None;
        state.oauth = None;
        state.scheduled_event = None;
        state.events_dialog = None;
        state.event_sent.clear();
        state.event_starting = None;
        state.gift = None;
        state.leave = None;
        state.group_member = None;
        state.delete_all = None;
        state.clean_up = None;
        state.profile_editor = None;
        state.report = None;
        state.app_purchase = None;
        state.app_purchase_unsure.clear();
        // The inbox, and the channels shown lately, were the old account's.
        state.inbox = Inbox::default();
        state.peek = None;
        state.keyword_hits.retain(|hit| other(&hit.room));
        self.shown.retain(|shown| other(&shown.room));
        self.known_channels = None;
        self.pending_aside = None;
        self.pending_join = None;
        self.pending_open.take_if(|room| !other(room));
        self.starting_dm = false;
        self.pending_call = None;
        self.pending_message = None;
        self.unsent_messages.clear();
    }
}

impl Application {
    /// A change to the privacy settings: shown at once, and sent. A
    /// server's change names it by its room id or its Discord id.
    pub(super) fn change_privacy(&mut self, change: chat::PrivacyChange) -> Vec<Effect> {
        if self.state.preview || self.state.discord_user.is_none() {
            return vec![];
        }
        #[cfg(feature = "discord")]
        {
            use backcord_discord::privacy::Change;
            let guild = |server: String| {
                discord::parse_server(&server)
                    .map(str::to_owned)
                    .unwrap_or(server)
            };
            let change = match change {
                Change::DmsInNewServers {
                    allowed,
                    existing: Some(_),
                } => Change::DmsInNewServers {
                    allowed,
                    existing: Some(
                        self.state
                            .servers
                            .iter()
                            .filter(|server| server.discord)
                            .filter_map(|server| discord::parse_server(&server.id))
                            .map(str::to_owned)
                            .collect(),
                    ),
                },
                Change::DmsIn { server, allowed } => Change::DmsIn {
                    server: guild(server),
                    allowed,
                },
                Change::ActivityIn { server, shared } => Change::ActivityIn {
                    server: guild(server),
                    shared,
                },
                Change::JoiningIn { server, allowed } => Change::JoiningIn {
                    server: guild(server),
                    allowed,
                },
                other => other,
            };
            Arc::make_mut(&mut self.state.discord_privacy).apply(&change);
            vec![Effect::Backend(Command::Discord(DiscordCommand::Privacy(
                change,
            )))]
        }
        #[cfg(not(feature = "discord"))]
        match change {}
    }

    /// Discord refused a sound, stream or Clips setting: they show as
    /// Discord last sent them.
    pub(super) fn settings_refused(&mut self) {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = self.discord.as_deref() {
            self.state.soundboard_volume = snapshot
                .soundboard_volume
                .unwrap_or(backcord_discord::soundboard::DEFAULT_VOLUME);
            self.state.stream_previews_hidden = snapshot.stream_previews_hidden;
            self.state.clips_voice_allowed = snapshot.clips_voice_allowed;
            self.state.join_sounds = snapshot
                .join_sounds
                .iter()
                .map(|join| JoinSound {
                    server: join.server.clone(),
                    sound: join.sound.clone(),
                    guild: join.guild.clone(),
                })
                .collect();
        }
    }

    /// Discord refused a change: the settings show as Discord last sent
    /// them.
    pub(super) fn privacy_refused(&mut self) {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = self.discord.as_deref() {
            self.state.discord_privacy = snapshot.privacy.clone();
        }
    }
}

/// Whether two lists hold the same friends, looks and all, whatever each
/// is up to.
#[cfg(feature = "discord")]
fn same_friends(
    before: &[backcord_discord::service::Friend],
    now: &[backcord_discord::service::Friend],
) -> bool {
    before.len() == now.len()
        && before.iter().zip(now).all(|(was, is)| {
            was.user_id == is.user_id
                && was.name == is.name
                && was.nickname == is.nickname
                && was.avatar == is.avatar
                && was.decoration == is.decoration
        })
}

/// Each friend playing a game now that they weren't before, while their
/// presence was known: not one seen first, as READY's are.
#[cfg(feature = "discord")]
fn started_games<'a>(
    before: &'a [backcord_discord::service::Friend],
    now: &'a [backcord_discord::service::Friend],
) -> impl Iterator<Item = (&'a backcord_discord::service::Friend, &'a str)> {
    use backcord_discord::activity::Kind;
    let games = |friend: &'a backcord_discord::service::Friend| {
        friend
            .activities
            .iter()
            .filter(|activity| activity.kind == Kind::Playing)
            .map(|activity| &*activity.name)
    };
    now.iter().flat_map(move |friend| {
        let was = before
            .iter()
            .find(|was| was.user_id == friend.user_id)
            .filter(|was| was.presence.is_some());
        games(friend)
            .filter(move |game| was.is_some_and(|was| !games(was).any(|played| played == *game)))
            .map(move |game| (friend, game))
    })
}

#[cfg(all(test, feature = "discord"))]
mod tests {
    use backcord_discord::{
        activity::{Activity, Kind},
        service::Friend,
    };

    fn friend(id: &str, known: bool, games: &[&str]) -> Friend {
        Friend {
            user_id: id.into(),
            name: id.into(),
            avatar: String::new(),
            decoration: None,
            nickname: None,
            since: None,
            presence: known.then(Default::default),
            activity: None,
            activities: games
                .iter()
                .map(|game| Activity {
                    kind: Kind::Playing,
                    name: (*game).into(),
                    details: None,
                    state: None,
                    party: None,
                    party_id: None,
                    application_id: None,
                    start: None,
                    end: None,
                    large_image: None,
                    large_text: None,
                    small_image: None,
                    small_text: None,
                    url: None,
                    link: None,
                    emoji: None,
                    buttons: Box::default(),
                    session_id: None,
                    joinable: false,
                })
                .collect(),
        }
    }

    #[test]
    fn a_friend_starting_a_game_is_told_once_their_presence_was_known() {
        let before = [
            friend("ann", true, &[]),
            friend("bob", false, &[]),
            friend("cat", true, &["Chess"]),
        ];
        let now = [
            friend("ann", true, &["Minecraft"]),
            friend("bob", true, &["Factorio"]),
            friend("cat", true, &["Chess"]),
        ];
        let started: Vec<_> = super::started_games(&before, &now)
            .map(|(friend, game)| (friend.user_id.as_str(), game))
            .collect();
        assert_eq!(started, [("ann", "Minecraft")]);
    }
}
