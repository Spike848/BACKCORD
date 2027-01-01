//! Signing in, restoring and recovering a session, and signing out.

use super::*;

impl AppState {
    /// The account as the sign-in screen would offer it once signed out,
    /// what's kept of it here waiting: none while its name isn't known.
    pub fn keepable_account(&self) -> Option<chat::SavedAccount> {
        if self.preview {
            return None;
        }
        Some(chat::SavedAccount {
            id: self.discord_user.clone()?,
            name: self.account_name.clone().filter(|name| !name.is_empty())?,
            avatar: self.account_avatar.clone(),
        })
    }
}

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
        if self.state.busy || self.state.on_its_way() {
            return vec![];
        }
        if self.state.preview {
            self.reset();
            vec![]
        } else if self.state.account.is_some() {
            // The login is the main window's too, and would go with what's
            // kept of the account.
            if scheduled::chat_window() {
                self.state.notice = Some("Sign out in BACKCORD's main window.".into());
                return vec![];
            }
            // The account's deletions stop, and what Undo Send held waits
            // as its room's draft, before the session goes.
            let mut effects = self.stop_every_deletion();
            effects.extend(self.sendguard_put_back());
            self.state.busy = true;
            self.state.sign_out_deletes = true;
            self.state.notice = Some("Signing out...".into());
            effects.push(Effect::Backend(Command::Logout));
            effects
        } else {
            vec![]
        }
    }

    /// Signs out as [`Self::logout`], the account and what's kept of it on
    /// this computer staying for its next sign-in. One whose name isn't known
    /// has nothing to be offered by: nothing happens, rather than its data
    /// going against what was asked.
    pub(super) fn logout_keeping(&mut self) -> Vec<Effect> {
        let Some(account) = self.state.keepable_account() else {
            return vec![];
        };
        let mut effects = self.logout();
        // Kept before the login goes, as its files wait under its name.
        if matches!(effects.last(), Some(Effect::Backend(Command::Logout))) {
            effects.insert(
                effects.len() - 1,
                Effect::Backend(Command::Discord(DiscordCommand::SignedOut(account))),
            );
            self.state.sign_out_deletes = false;
        }
        effects
    }

    /// Call when the backend could not accept an effect's command.
    pub fn backend_failed(&mut self, command: &Command) {
        match command {
            // A missing picture leaves an initial; it says nothing new.
            Command::Discord(DiscordCommand::Pictures(urls)) => {
                // Asked for again once there is a backend.
                for url in urls {
                    self.requested_pictures.remove(url);
                }
                return;
            }
            Command::Discord(DiscordCommand::CancelPictures(_) | DiscordCommand::StopMediaWall) => {
                return;
            }
            // Read once there is a backend.
            Command::Discord(DiscordCommand::KeptScheduled(_)) => {
                self.scheduled_read_stopped();
                return;
            }
            Command::Discord(
                DiscordCommand::KeptBookmarks(_)
                | DiscordCommand::KeptShelf(_)
                | DiscordCommand::KeptToDo(_),
            ) => {
                self.state.bookmarks.kept_stopped();
                return;
            }
            Command::Voice(_) => {
                self.state.voice.error = Some("Voice is unavailable. Reconnect and retry.".into());
                return;
            }
            Command::Edit { room, item, .. } => {
                let sent = self.state.edit_answered(room, item);
                // The draft's save would find the backend gone too.
                let _ = self.edit_refused(sent);
                self.scheduled_edited(room, item, false, false);
            }
            Command::Send { room, .. } => {
                if self.state.sending.as_ref() == Some(room) {
                    self.state.sending = None;
                }
                self.silent_edit_sent = false;
                // A message Undo Send let go left its composer when held:
                // it goes back there, text and files, as a refusal's does.
                // It used to be lost. The draft's save would find the
                // backend gone too; the composer has it.
                if self.sendguard.awaits(room) {
                    let _ = self.sendguard_result(room, Some(STOPPED.into()));
                } else {
                    self.send_dropped();
                    self.scheduled_result(room, false);
                }
            }
            Command::Earlier(room) => {
                if let Some(aside) = self
                    .state
                    .aside
                    .as_mut()
                    .filter(|aside| aside.room == *room)
                {
                    aside.loading_history = false;
                    aside.history_failed = true;
                } else if self.state.selected.as_ref() == Some(room) {
                    self.state.loading_history = false;
                    self.state.history_failed = true;
                }
            }
            Command::Later(room) => {
                if self.state.selected.as_ref() == Some(room) {
                    self.state.loading_later = false;
                    self.state.later_failed = true;
                }
            }
            Command::Around { room, .. } => {
                if self.state.selected.as_ref() == Some(room) {
                    self.focusing = false;
                    self.seeking = None;
                }
            }
            Command::StartDm { .. } => {
                if let Some(new_dm) = &mut self.state.new_dm {
                    new_dm.starting = false;
                }
                self.starting_dm = false;
                // What was to happen once the DM opened doesn't: it used to
                // wait, and the next DM opened rang the person.
                self.pending_call = None;
                self.drop_pending_message();
            }
            Command::Recover(_) | Command::RefreshTrust | Command::Logout => {
                self.state.busy = false;
                self.state.sign_out_deletes = false;
            }
            Command::Discord(DiscordCommand::Unlink) => self.state.sign_out_deletes = false,
            Command::Discord(DiscordCommand::DeleteAll { place }) => {
                self.deleted_all(place.clone(), 0, true, Some(STOPPED.into()));
            }
            Command::Discord(DiscordCommand::PurgeSent { .. }) => {
                self.purged_sent(0, 0, true, Some(STOPPED.into()));
            }
            Command::Discord(DiscordCommand::Member {
                server,
                user,
                change,
            }) => self.state.asked_voice.refused(server, user, change),
            Command::Discord(DiscordCommand::Paced { kind, steps }) => {
                if *kind == chat::PacedKind::Members {
                    self.state.asked_voice.job_over();
                }
                self.paced_done(*kind, 0, steps.len(), &[STOPPED.into()], false);
            }
            Command::Discord(DiscordCommand::MakeRooms { .. }) => self.rooms_unanswered(),
            Command::Discord(DiscordCommand::Mass { .. }) => self.mass_stopped(),
            Command::Discord(DiscordCommand::WipeDms(_)) => self.wipe_stopped(),
            Command::Discord(
                DiscordCommand::WipeServers(_) | DiscordCommand::CountInServers { .. },
            ) => self.servers_stopped(),
            Command::Discord(DiscordCommand::ExportChat(_)) => self.export_stopped(),
            Command::Discord(DiscordCommand::KeepUnfinished { room, .. }) => {
                self.unfinished_unkept(room);
            }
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
        // replace it with [`SIGN_IN_AGAIN`], so nobody could tell why the sign-in didn't get in.
        if self.state.account.is_some() {
            self.state.notice = Some(SIGN_IN_AGAIN.into());
        }
    }

    /// The message being sent gets no answer: the reply it took from its
    /// composer goes back there, unless another was chosen since, and
    /// nothing of it is taken for the next message's.
    fn send_dropped(&mut self) {
        self.sent_draft = None;
        self.sent_parts = 0;
        self.sent_files.clear();
        self.silent_edit_sent = false;
        if let Some((room, reply)) = self.sent_reply.take() {
            self.state.compose.entry(room).or_insert(reply);
        }
    }

    /// Ends what dialogs wait for once no answer can come: sending a friend
    /// request, saving the custom status and fetching a profile fail.
    fn stop_waiting(&mut self) {
        self.state.security.answer_owed = false;
        self.state.accepting_agreements = false;
        if let Some(dialog) = self
            .state
            .channel_dialog
            .as_mut()
            .filter(|dialog| dialog.saving)
        {
            dialog.saving = false;
            dialog.error = Some(STOPPED.into());
        }
        if let Some(dialog) = self
            .state
            .add_friend
            .as_mut()
            .filter(|dialog| dialog.sending)
        {
            dialog.sending = false;
            dialog.outcome = Some(Err(STOPPED.into()));
        }
        if let Some(page) = self.state.add_friend.as_mut() {
            page.suggestions.busy.clear();
            if page.suggestions.people.is_none() {
                page.suggestions.people = Some(Err(STOPPED.into()));
            }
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
        // One asked for again keeps what it shows, and asks once back.
        for view in [&mut self.state.profile, &mut self.state.panel_profile]
            .into_iter()
            .flatten()
            .filter(|view| view.refreshing)
            .map(Arc::make_mut)
        {
            view.refreshing = false;
            view.changed = true;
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
        // A note on its way won't come either, and can be asked for again.
        for view in [&mut self.state.profile, &mut self.state.panel_profile]
            .into_iter()
            .flatten()
            .filter(|view| view.note_load == NoteLoad::Loading)
            .map(Arc::make_mut)
        {
            view.note_load = NoteLoad::Failed;
        }
        // A full profile's tab waiting on its answer: its wishlist says so,
        // with Try Again, and the others are asked for as they next open.
        if let Some(view) = &mut self.state.profile {
            let profile = &view.profile;
            let recent = profile.recent_asked && !profile.recent_came;
            let board = profile.board_asked && !profile.board_named;
            let wishlist = profile.wishlist == chat::Wishlist::Loading;
            if recent || board || wishlist {
                let profile = &mut Arc::make_mut(view).profile;
                profile.recent_asked &= !recent;
                profile.board_asked &= !board;
                if wishlist {
                    profile.wishlist = chat::Wishlist::Failed;
                }
            }
        }
        if let Some(dialog) = self.state.mass_actions.as_mut() {
            dialog.searching = false;
        }
        if let Some(dialog) = self.state.clean_up.as_mut().filter(|dialog| dialog.leaving) {
            dialog.leaving = false;
            dialog.error = Some(STOPPED.into());
        }
        if self.state.inventory.busy {
            self.state.inventory.busy = false;
            self.state.inventory.error = Some(STOPPED.into());
        }
        // What's written in these stays, to try again: waiting for good,
        // none of them took another try.
        if let Some(dialog) = self
            .state
            .person_dialog
            .as_mut()
            .filter(|dialog| dialog.saving)
        {
            dialog.saving = false;
            dialog.pending = 0;
            dialog.error = Some(STOPPED.into());
        }
        if let Some(draft) = self.state.poll_draft.as_mut().filter(|draft| draft.posting) {
            draft.posting = false;
            draft.error = Some(STOPPED.into());
        }
        if let Some(picker) = self
            .state
            .add_people
            .as_mut()
            .filter(|picker| picker.adding)
        {
            picker.adding = false;
            picker.error = Some(STOPPED.into());
        }
        for post in self.state.new_posts.iter_mut().filter(|post| post.posting) {
            post.posting = false;
            post.error = Some(STOPPED.into());
        }
        if let Some(form) = self.state.new_thread.as_mut().filter(|form| form.starting) {
            form.starting = false;
            form.error = Some(STOPPED.into());
        }
        if let Some(search) = self.state.search.as_mut().filter(|search| search.loading) {
            search.loading = false;
            search.indexing = false;
            search.kept.loading = false;
            search.error = Some(STOPPED.into());
        }
        if let Some(wall) = self.state.media_wall.as_mut().filter(|wall| wall.loading) {
            wall.loading = false;
            wall.indexing = false;
            wall.error = Some(STOPPED.into());
        }
        if let Some(pins) =
            self.state.pins.as_mut().filter(|pins| {
                pins.messages.is_none() || self.put_aside.pins_waiting.take().is_some()
            })
        {
            pins.messages = Some(Err(STOPPED.into()));
        }
        if let Some(new_dm) = self.state.new_dm.as_mut().filter(|new_dm| new_dm.starting) {
            new_dm.starting = false;
            new_dm.error = Some(STOPPED.into());
        }
        if self.starting_dm {
            self.starting_dm = false;
            self.pending_call = None;
            self.drop_pending_message();
        }
        self.stop_loading();
    }

    /// Ends the reads and changes on the pages and pickers once no answer
    /// can come. Taken as still under way, they weren't asked for again
    /// until BACKCORD restarted: the Shop stayed loading, and a checkout or
    /// a bot's form stayed open, as neither closes while it's being sent.
    fn stop_loading(&mut self) {
        if let Some(open) = &mut self.state.call_sound
            && std::mem::take(&mut open.page.busy)
        {
            open.page.error = Some(STOPPED.into());
        }
        if let Some(page) = &mut self.state.boosts_page
            && std::mem::take(&mut page.loading)
        {
            page.error = Some(STOPPED.into());
        }
        self.saves_left.clear();
        self.feed_stopped();
        self.interactions_stopped(STOPPED);
        self.profile_editor_stopped();
        self.server_dialogs_stopped();
        self.link_cards_stopped();
        self.scheduled_read_stopped();
        let state = &mut self.state;
        // Asked as a server was joined, it never showed: nothing says so.
        state
            .membership
            .take_if(|dialog| dialog.loading && !dialog.shown());
        if let Some(dialog) = &mut state.membership
            && std::mem::take(&mut dialog.loading)
        {
            dialog.error = Some(STOPPED.into());
        }
        if let Some(dialog) = &mut state.server_guide
            && std::mem::take(&mut dialog.loading)
        {
            dialog.error = Some(STOPPED.into());
        }
        if let Some(dialog) = &mut state.scheduled_event
            && (dialog.resolving || dialog.marking)
        {
            dialog.resolving = false;
            dialog.marking = false;
            dialog.error = Some(STOPPED.into());
        }
        state.stage.waiting.clear();
        self.ended_event = None;
        if let Some(editor) = &mut state.stage.editor
            && std::mem::take(&mut editor.busy)
        {
            editor.error = Some(STOPPED.into());
        }
        state.mfa.clear();
        state.app_commands.stopped();
        state.gifs.stopped();
        state.stickers.stopped();
        state.bookmarks.stopped();
        state.for_you.stopped();
        state.shop.catalog.stopped();
        if state.shop.using.take().is_some() {
            state.shop.use_error = Some(STOPPED.into());
        }
        // A purchase sent may have gone through; the same id goes with
        // another try, so it's charged once.
        let unsure = || CheckoutStage::Failed {
            why: STOPPED.into(),
            unsure: true,
        };
        if let Some(checkout) = &mut state.shop.checkout {
            checkout.invoice.stopped();
            if checkout.stage == CheckoutStage::Sending {
                checkout.stage = unsure();
                checkout.unanswered = true;
            }
        }
        if let Some(purchase) = &mut state.app_purchase {
            purchase.listing.stopped();
            purchase.invoice.stopped();
            if purchase.stage == CheckoutStage::Sending {
                purchase.stage = unsure();
                purchase.unanswered = true;
            }
        }
        state.app_directory.categories.stopped();
        state.app_directory.results.stopped();
        if let Some((_, page)) = &mut state.app_directory.app {
            page.stopped();
        }
        state.quests.list.stopped();
        state.quests.claimed.stopped();
        state.quests.busy.clear();
        state.quests.auto_enroll.current = None;
        state.inventory.boosts.stopped();
        state.inventory.boosts_stale = false;
        state.inventory.boosts_read = 0;
        state.inventory.gifts.stopped();
        state.inventory.making.clear();
        state.billing.stopped();
        state.redeeming_gifts.clear();
        state.linked.connections.stopped();
        state.linked.apps.stopped();
        if std::mem::take(&mut state.linked.busy) {
            state.linked.error = Some(STOPPED.into());
        }
        state.family.stopped();
        state.data_privacy.harvest.stopped();
        state.data_privacy.consents.stopped();
        state.data_privacy.email.stopped();
        if let Some(dialog) = &mut state.data_privacy.request
            && std::mem::take(&mut dialog.busy)
        {
            dialog.error = Some(STOPPED.into());
        }
        state.security.info.stopped();
        state.security.standing.stopped();
        let devices = &mut state.security.devices;
        if devices.loading || devices.busy {
            devices.loading = false;
            devices.busy = false;
            devices.error = Some(STOPPED.into());
        }
        if let Some(editor) = &mut state.security.editor
            && std::mem::take(&mut editor.busy)
        {
            editor.error = Some(STOPPED.into());
        }
        if std::mem::take(&mut state.identity.busy) {
            state.identity.last = Some(Err(STOPPED.into()));
        }
        if std::mem::take(&mut state.inbox.loading) {
            state.inbox.error = Some(STOPPED.into());
        }
        if let Some(peek) = &mut state.peek
            && peek.messages.is_none()
        {
            peek.messages = Some(Err(STOPPED.into()));
        }
        if let Some(threads) = &mut state.threads {
            threads.stopped();
        }
        if let Some(forum) = &mut state.forum {
            forum.stopped();
        }
        if let Some(shown) = &mut state.mod_view {
            shown.stopped();
        }
        if let Some(window) = &mut state.reactions
            && std::mem::take(&mut window.loading)
        {
            window.error = Some(STOPPED.into());
        }
        // None of these closes while Discord takes what it sent.
        if let Some(settings) = &mut state.channel_settings {
            settings.stopped();
        }
        if let Some(dialog) = &mut state.publish
            && std::mem::take(&mut dialog.sending)
        {
            dialog.error = Some(STOPPED.into());
        }
        if let Some(dialog) = &mut state.follow
            && std::mem::take(&mut dialog.sending)
        {
            dialog.error = Some(STOPPED.into());
        }
        if let Some(dialog) = &mut state.copy_expressions
            && std::mem::take(&mut dialog.busy)
        {
            dialog.result = Some(STOPPED.into());
        }
        // Explore servers' join shows no dialog to close: it kept every
        // other from starting.
        state.join.take_if(|join| join.explore.is_some());
        if let Some(join) = &mut state.join
            && (join.joining || join.resolving)
        {
            join.joining = false;
            join.resolving = false;
            join.captcha = None;
            join.error = Some(STOPPED.into());
        }
        if let Some(explore) = &mut state.explore {
            explore.joining.clear();
            if std::mem::take(&mut explore.loading) && explore.servers.is_empty() {
                explore.error = Some(STOPPED.into());
            }
        }
        if let Some(dialog) = &mut state.membership
            && std::mem::take(&mut dialog.sending)
        {
            dialog.error = Some(STOPPED.into());
        }
        if let Some(dialog) = &mut state.group_member
            && std::mem::take(&mut dialog.sending)
        {
            dialog.error = Some(STOPPED.into());
        }
        if let Some(dialog) = &mut state.leave
            && std::mem::take(&mut dialog.leaving)
        {
            dialog.error = Some(STOPPED.into());
        }
    }

    /// Call after the event stream closes. Error details from the last event survive.
    pub fn stopped(&mut self) {
        let was_busy = self.state.busy;
        self.state.busy = false;
        // One asked for didn't end: a login found gone later wasn't it.
        self.state.sign_out_deletes = false;
        self.state.online = false;
        self.state.sending = None;
        for sent in std::mem::take(&mut self.state.saving) {
            let _ = self.edit_refused(Some(sent));
        }
        self.send_dropped();
        self.chosen_cuts = None;
        self.state.loading_history = false;
        self.state.loading_later = false;
        // The messages around one never come: waiting on them would leave
        // out every timeline that comes after.
        self.focusing = false;
        self.seeking = None;
        if let Some(aside) = &mut self.state.aside {
            aside.loading_history = false;
        }
        // Nobody is told of again as they stop typing.
        self.state.typing.clear();
        self.state.typing_styles.clear();
        // Cancella tutto and Backy Scanner's purge get no more word, nor do
        // Bulk Actions, a chat's export or a scheduled message sent.
        self.stop_deleting();
        self.mass_stopped();
        // One waiting to be confirmed would keep the next login's from going.
        if self.paced_going() {
            #[cfg(feature = "discord")]
            crate::discord_text::stop_paced_now();
        }
        self.forget_paced();
        self.rooms_unanswered();
        self.mod_undo.unanswered();
        self.state.asked_voice.clear();
        self.export_stopped();
        self.scheduled_unanswered();
        self.state.unsent = Arc::default();
        self.stop_waiting();
        if self.state.account.is_some() && (self.state.notice.is_none() || was_busy) {
            self.state.notice = Some(SIGN_IN_AGAIN.into());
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
    /// and `why` shows in place of [`SIGN_IN_AGAIN`],
    /// which asked to sign in again for nothing. Signed in, the account
    /// stays, and the next actor's [`Event::Connected`] clears the notice;
    /// signed out, the sign-in can be used meanwhile.
    pub(super) fn restarting(&mut self, why: String) -> Vec<Effect> {
        // Its voice worker went with it, and the next one says nothing until
        // asked: the call it was in would show as going on for good. Ended
        // as a dropped one, Anti-Disconnect joins it again.
        let effects = if self.state.voice.active() {
            let ended = voice::State {
                error: Some(why.clone()),
                quality: self.state.voice.quality,
                camera_quality: self.state.voice.camera_quality,
                ..self.preview_voice()
            };
            self.apply_event(Event::Voice(ended))
        } else {
            vec![]
        };
        self.stopped();
        self.reopen.clone_from(&self.state.selected);
        self.state.notice = Some(why);
        effects
    }

    /// Opens the conversation on screen, and the thread beside it, again on
    /// the actor that started in place of one that stopped: it has none
    /// open, so no message would come to them, nor an edit go. Once
    /// `network`, whose lists just came, has the conversation, and only if
    /// it still shows: another opened since was opened on the new actor.
    pub(super) fn reopen_after_restart(&mut self, network: Network) -> Vec<Effect> {
        if self.reopen.is_none() {
            return vec![];
        }
        if self.reopen != self.state.selected {
            self.reopen = None;
            return vec![];
        }
        let ready = network != Network::Discord || self.state.discord_online;
        let Some(room) = self
            .state
            .selected_room()
            .filter(|room| ready && room.network == network)
        else {
            return vec![];
        };
        // A forum, a call or a channel this account can't read has no
        // messages open.
        let opens = self.state.shows_text() && !room.forum && !room.locked;
        let Some(room) = self.reopen.take().filter(|_| opens) else {
            return vec![];
        };
        // The new actor knows nothing of the rows in view: the window's
        // next report goes to it, even of the same ones.
        self.visible_messages.clear();
        self.aside_visible.clear();
        // The newest messages come, whatever window showed.
        self.state.newest_loaded = false;
        self.state.detached = false;
        self.state.history_failed = false;
        self.state.later_failed = false;
        let mut effects = vec![Effect::Backend(Command::Open(room))];
        if let Some(aside) = &self.state.aside {
            effects.push(Effect::Backend(Command::Aside(Some(aside.room.clone()))));
        }
        effects
    }

    /// Starts over, signed out or for another account. What the window
    /// told as it opened, from `layout.json` (`Layout::actions`), is this
    /// device's and stays: the window doesn't tell it again, and it saves
    /// back what it reads here, so the DM list's folders would be lost.
    pub(super) fn reset(&mut self) {
        // The call goes with its account, and nothing more is told of it; so
        // do what Voice Stats and Message Statistics count.
        crate::account_counts::leave_account();
        self.forget_exit_leave();
        let was = std::mem::take(self);
        self.game_kept = was.game_before().cloned();
        self.reaction_uses = was.reaction_uses;
        // The runs of Delete all DMs go on counting: one of the account that
        // goes may still end, and isn't the next one's.
        self.wipe_run = was.wipe_run;
        self.servers_run = was.servers_run;
        // Where each account was left, and each server's last channel, which
        // the window told as it opened.
        self.account_places = was.account_places.restarted();
        self.last_selected = was
            .last_selected
            .into_iter()
            .filter(|(navigation, _)| matches!(navigation, Navigation::Server(_)))
            .collect();
        // Where Relationship Notifier keeps each account's lists.
        self.relationships.file = was.relationships.file;
        #[cfg(feature = "discord")]
        {
            crate::presence_lab::leave_account();
            crate::send_trail::leave_account();
            crate::alert_history::leave_account();
            crate::mutual_scanner::leave_account();
            // An export's profile requests would go on with the login left.
            crate::member_profiles::stop();
            // What Surveillance saw and Reaction Tracker counted was its own.
            backcord_discord::live_watch::leave_account();
            backcord_discord::chat_marks::leave_account();
        }
        let (state, kept) = (&mut self.state, was.state);
        state.selection_version = kept.selection_version.wrapping_add(1);
        state.reset_version = kept.reset_version.wrapping_add(1);
        state.people_changes = kept.people_changes.wrapping_add(1);
        state.people_set_changes = kept.people_set_changes.wrapping_add(1);
        state.pinned = kept.pinned;
        state.dm_folders = kept.dm_folders;
        state.profile_panel = kept.profile_panel;
        state.split = kept.split;
        state.split_folded = kept.split_folded;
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
        // So are the Quests page's sort and filters.
        state.quests.sort = kept.quests.sort;
        state.quests.filters = kept.quests.filters;
        // The stickers this device sent and keeps are the device's too, as
        // the reactions it used are.
        state.stickers.uses = kept.stickers.uses;
        state.stickers.favorites = kept.stickers.favorites;
        // Questify's settings are this device's; what acts by itself on an
        // account's quests waits to be turned on for the next one.
        state.quests.questify = kept.quests.questify.map(|questify| Questify {
            auto_enroll: false,
            auto_complete: false,
            ..questify
        });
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
