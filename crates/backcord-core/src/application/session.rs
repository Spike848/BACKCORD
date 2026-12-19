//! Signing in, restoring and recovering a session, and signing out.

use super::*;

impl Application {
    pub(super) fn login(
        &mut self,
        homeserver: String,
        username: String,
        password: String,
    ) -> Vec<Effect> {
        if self.state.busy || self.state.account.is_some() || self.state.preview {
            return vec![];
        }
        let homeserver = homeserver.trim().to_owned();
        let username = username.trim().to_owned();
        if homeserver.is_empty() || username.is_empty() || password.is_empty() {
            self.state.notice = Some("Enter your homeserver, Matrix ID, and password.".into());
            return vec![];
        }
        self.start(chat::Start::Login {
            homeserver,
            username,
            password,
        })
    }

    pub(super) fn recover(&mut self, key: String) -> Vec<Effect> {
        if self.state.busy || self.state.preview || self.state.account.is_none() {
            return vec![];
        }
        if self.state.voice.active() {
            self.state.notice = Some("Leave voice before recovering this device.".into());
            return vec![];
        }
        let key = key.trim().to_owned();
        if key.is_empty() {
            self.state.notice = Some("Enter your Matrix recovery key.".into());
            return vec![];
        }
        self.state.busy = true;
        self.state.notice = Some("Recovering encryption keys...".into());
        vec![Effect::Backend(Command::Recover(key))]
    }

    pub(super) fn logout(&mut self) -> Vec<Effect> {
        if self.state.busy || self.state.sending.is_some() {
            return vec![];
        }
        if self.state.preview {
            self.reset();
            vec![]
        } else if self.state.account.is_some() {
            // The account's deletions stop, and what Undo Send held waits
            // as its room's draft, before the session goes.
            let mut effects = self.stop_every_deletion();
            effects.extend(self.sendguard_put_back());
            self.state.busy = true;
            self.state.notice = Some("Signing out...".into());
            effects.push(Effect::Backend(Command::Logout));
            effects
        } else {
            vec![]
        }
    }

    /// Call when the backend could not accept an effect's command.
    pub fn backend_failed(&mut self, command: &Command) {
        match command {
            // A missing picture leaves an initial; it says nothing new.
            Command::Discord(DiscordCommand::Pictures(_) | DiscordCommand::CancelPictures(_)) => {
                return;
            }
            Command::Voice(_) => {
                self.state.voice.error = Some("Voice is unavailable. Reconnect and retry.".into());
                return;
            }
            Command::Send { room, .. } | Command::Edit { room, .. } => {
                if self.state.sending.as_ref() == Some(room) {
                    self.state.sending = None;
                }
                if matches!(command, Command::Send { .. }) {
                    // A message Undo Send let go left its composer when
                    // held: it goes back there, text and files, as a
                    // refusal's does. It used to be lost. The draft's save
                    // would find the backend gone too; the composer has it.
                    if self.sendguard.awaits(room) {
                        let _ = self.sendguard_result(room, Some(STOPPED.into()));
                    } else {
                        self.scheduled_result(room, false);
                    }
                }
            }
            Command::Earlier(room) => {
                if self.state.selected.as_ref() == Some(room) {
                    self.state.loading_history = false;
                    self.state.history_failed = true;
                }
            }
            Command::StartDm { .. } => {
                if let Some(new_dm) = &mut self.state.new_dm {
                    new_dm.starting = false;
                }
                self.starting_dm = false;
                // What was to happen once the DM opened doesn't: it used to
                // wait, and the next DM opened rang the person.
                self.pending_call = false;
                self.pending_message = None;
            }
            Command::Recover(_) | Command::RefreshTrust | Command::Logout => {
                self.state.busy = false;
            }
            Command::Discord(DiscordCommand::DeleteAll { place }) => {
                self.deleted_all(place.clone(), 0, true, Some(STOPPED.into()));
            }
            Command::Discord(DiscordCommand::PurgeSent { .. }) => {
                self.purged_sent(0, 0, true, Some(STOPPED.into()));
            }
            Command::Discord(DiscordCommand::Paced { kind, steps }) => {
                self.paced_done(*kind, 0, steps.len(), &[STOPPED.into()], false);
            }
            Command::Discord(DiscordCommand::Mass { .. }) => self.mass_stopped(),
            Command::Discord(DiscordCommand::ExportChat(_)) => self.export_stopped(),
            Command::Discord(DiscordCommand::AutoPurge { room, mode, .. }) => {
                self.auto_purged(
                    room,
                    *mode,
                    crate::auto_purge::RunReport {
                        ended: true,
                        ..Default::default()
                    },
                );
            }
            _ => {}
        }
        self.stop_waiting();
        self.state.online = false;
        // Signed out, the sign-in's notice says why Discord didn't start
        // (or nothing): a command the stopped backend can't take used to
        // replace it with "La connessione è stata interrotta…", so nobody
        // could tell why the sign-in didn't get in.
        if self.state.account.is_some() {
            self.state.notice = Some(STOPPED.into());
        }
    }

    /// Ends what dialogs wait for once no answer can come: sending a friend
    /// request, saving the custom status and fetching a profile fail.
    fn stop_waiting(&mut self) {
        self.state.security.answer_owed = false;
        if let Some(dialog) = self
            .state
            .add_friend
            .as_mut()
            .filter(|dialog| dialog.sending)
        {
            dialog.sending = false;
            dialog.outcome = Some(Err(STOPPED.into()));
        }
        if let Some(editor) = self
            .state
            .status_editor
            .as_mut()
            .filter(|editor| editor.saving)
        {
            editor.saving = false;
            editor.error = Some(STOPPED.into());
        }
        let views = [&mut self.state.profile, &mut self.state.panel_profile];
        for view in views
            .into_iter()
            .flatten()
            .filter(|view| view.loading)
            .map(Arc::make_mut)
        {
            view.loading = false;
            view.note = Some("Discord didn't share the rest of this profile.".into());
        }
    }

    /// Call after the event stream closes. Error details from the last event survive.
    pub fn stopped(&mut self) {
        let was_busy = self.state.busy;
        self.state.busy = false;
        self.state.online = false;
        self.state.sending = None;
        self.state.loading_history = false;
        // Cancella tutto and Backy Scanner's purge get no more word, nor do
        // Bulk Actions, a chat's export or a scheduled message sent.
        self.stop_deleting();
        self.mass_stopped();
        self.export_stopped();
        self.scheduled_unanswered();
        self.stop_waiting();
        if self.state.account.is_some() && (self.state.notice.is_none() || was_busy) {
            self.state.notice = Some(STOPPED.into());
        }
        self.sign_in_usable();
    }

    /// Signed out, the sign-in can be used again: a login linked whose
    /// start then failed left `discord_linked` set, which hid the QR code
    /// and made Log In do nothing, so people were stuck on the sign-in
    /// with no way forward. Linking again replaces that login.
    pub(super) fn sign_in_usable(&mut self) {
        if self.state.account.is_none() {
            self.state.discord_linked = false;
        }
    }

    /// The backend's actor stopped and starts again by itself
    /// ([`Event::Restarting`]): what waited on it ends, as when it stops,
    /// and `why` shows in place of "La connessione è stata interrotta…",
    /// which asked to sign in again for nothing. Signed in, the account
    /// stays, and the next actor's [`Event::Connected`] clears the notice;
    /// signed out, the sign-in can be used meanwhile.
    pub(super) fn restarting(&mut self, why: String) {
        self.stopped();
        self.state.notice = Some(why);
    }

    /// Starts over, signed out or for another account. What the window
    /// told as it opened, from `layout.json` (`Layout::actions`), is this
    /// device's and stays: the window doesn't tell it again, and it saves
    /// back what it reads here, so the DM list's folders would be lost.
    pub(super) fn reset(&mut self) {
        let was = std::mem::take(self);
        self.reaction_uses = was.reaction_uses;
        let (state, kept) = (&mut self.state, was.state);
        state.selection_version = kept.selection_version.wrapping_add(1);
        state.reset_version = kept.reset_version.wrapping_add(1);
        state.people_changes = kept.people_changes.wrapping_add(1);
        state.pinned = kept.pinned;
        state.dm_folders = kept.dm_folders;
        state.profile_panel = kept.profile_panel;
        state.hide_blocked = kept.hide_blocked;
        state.skip_call_prompt = kept.skip_call_prompt;
        state.skip_switch_prompt = kept.skip_switch_prompt;
        state.activity_cards_hidden = kept.activity_cards_hidden;
        state.show_hidden_channels = kept.show_hidden_channels;
        state.sync_discord_reads = kept.sync_discord_reads;
        state.reply_ping = kept.reply_ping;
        state.cosmetics = kept.cosmetics;
        state.strip_tracking = kept.strip_tracking;
        state.status_while_playing = kept.status_while_playing;
        state.hide_nameplates = kept.hide_nameplates;
        state.anti_disconnect = kept.anti_disconnect;
        state.auto_unmute = kept.auto_unmute;
        state.auto_voice_status = kept.auto_voice_status;
        state.anti_group_call = kept.anti_group_call;
        state.hide_message_links = kept.hide_message_links;
        state.badge_spoofer = kept.badge_spoofer;
        state.voice_tuning = kept.voice_tuning;
        // Solo media's and Solo testo's chats are the window's, kept in
        // `layout.json`; each runs again once its account is connected.
        state.auto_purge = kept.auto_purge;
        for chat in &mut state.auto_purge.chats {
            chat.running = false;
            chat.next_ms = 0;
        }
        // The stickers this device sent and keeps are the device's too, as
        // the reactions it used are.
        state.stickers.uses = kept.stickers.uses;
        state.stickers.favorites = kept.stickers.favorites;
        // BadgeFarmer stays on, as its setting in Extra Features does, and
        // reads the next account's badges once Discord is online for it.
        if kept.badge_farm.on {
            state.badge_farm = BadgeFarmState {
                on: true,
                reload: true,
                ..BadgeFarmState::default()
            };
        }
    }
}
