//! What each `Action` from the window does: a small one here, the rest in
//! the module for their area.

use super::*;

impl Application {
    pub(super) fn dispatch_action(&mut self, action: Action) -> Vec<Effect> {
        match action {
            Action::UseButton { item, custom_id } => self.use_button(item, custom_id),
            Action::OpenSelect { item, custom_id } => self.open_select(item, custom_id),
            Action::OpenModalSelect(index) => self.open_modal_select(index),
            Action::ToggleSelect(index) => self.toggle_select(index),
            Action::SearchSelect(query) => self.search_select(query),
            Action::ScrollMembers(first) => self.scroll_members(first),
            Action::PeekServer(server) => {
                if self.state.preview
                    || !self
                        .state
                        .servers
                        .iter()
                        .any(|known| known.id == server && known.discord && !known.unavailable)
                {
                    Vec::new()
                } else {
                    vec![Effect::Backend(Command::Discord(
                        DiscordCommand::PeekServer { server },
                    ))]
                }
            }
            Action::HearServers(mut servers) => {
                if self.state.preview {
                    return Vec::new();
                }
                // DMs are in none, and come live anyway.
                let known = &self.state.servers;
                servers.retain(|id| known.iter().any(|known| known.id == *id && known.discord));
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::HearServers { servers },
                ))]
            }
            Action::SubmitSelect => self.submit_select(),
            Action::CloseSelect => self.close_select(),
            Action::SetModalField { index, value } => self.set_modal_field(index, value),
            Action::AddModalFiles { index, files } => self.add_modal_files(index, files),
            Action::RemoveModalFile { index, file } => self.remove_modal_file(index, file),
            Action::SubmitModal => self.submit_modal(),
            Action::LaunchCommand(picked) => self.launch_command(picked),
            Action::SlashQuery(_)
            | Action::AskUsedOptions(_)
            | Action::PickCommand(_)
            | Action::SetCommandOption { .. }
            | Action::RunAppCommand { .. }
            | Action::AskAppCommands
            | Action::FocusCommandOption(_)
            | Action::CloseCommand(_)
            | Action::CommandBeside(_) => self.command_action(action),
            Action::DismissEphemeral(item) => self.dismiss_ephemeral(item),
            Action::DismissDeleted(room) => self.dismiss_deleted(room),
            Action::SecretChat {
                room,
                password,
                send,
            } => {
                if self.state.preview || Network::of(&room) != Network::Discord {
                    vec![]
                } else {
                    vec![Effect::Backend(Command::Discord(
                        DiscordCommand::SecretChat {
                            room,
                            password: password.filter(|password| !password.is_empty()),
                            send,
                        },
                    ))]
                }
            }
            Action::PrefetchPictures(urls) => {
                if self.state.preview || urls.is_empty() {
                    vec![]
                } else {
                    vec![Effect::Backend(Command::Discord(
                        DiscordCommand::PrefetchPictures(urls),
                    ))]
                }
            }
            Action::SaveUrl { url, path } => {
                if self.state.preview {
                    vec![]
                } else {
                    vec![Effect::Backend(Command::Discord(DiscordCommand::SaveUrl {
                        room: self.state.selected.clone().unwrap_or_default(),
                        url,
                        path,
                    }))]
                }
            }
            Action::CloseModal => {
                // A form being sent stays until Discord answers.
                if self
                    .state
                    .interaction_modal
                    .as_ref()
                    .is_none_or(|modal| modal.nonce.is_none())
                {
                    self.state.interaction_modal = None;
                }
                vec![]
            }
            // The preview has no backend to tell, and its messages are all
            // there.
            Action::VisibleMessages { .. } if self.state.preview => vec![],
            Action::VisibleMessages {
                room,
                items,
                at_end,
            } if self
                .state
                .aside
                .as_ref()
                .is_some_and(|aside| aside.room == room) =>
            {
                if self.aside_visible == items {
                    return vec![];
                }
                self.aside_visible.clone_from(&items);
                vec![Effect::Backend(Command::VisibleMessages {
                    room,
                    items,
                    at_end,
                })]
            }
            Action::VisibleMessages {
                room,
                items,
                at_end,
            } => {
                if self.state.selected.as_ref() != Some(&room) || self.visible_messages == items {
                    return vec![];
                }
                self.visible_messages.clone_from(&items);
                self.pictured_timeline = Arc::new(Vec::new());
                self.carded_timeline = Arc::new(Vec::new());
                vec![Effect::Backend(Command::VisibleMessages {
                    room,
                    items,
                    at_end,
                })]
            }
            Action::Navigate(navigation) => self.navigate(navigation),
            Action::OpenDmScreen(screen) => self.open_dm_screen(screen),
            Action::BrowseChannels => self.open_browse(),
            Action::OpenBoosts if self.state.boosts_page.is_some() => self.ask_boosts(),
            Action::OpenBoosts => self.open_boosts(),
            Action::BrowseFollow { room, follow } => self.browse_follow(room, follow),
            Action::MessagePerson(user) => self.message_person(user),
            Action::MessageById(user) => self.message_by_id(user),
            Action::MessageFromProfile { user, text } => self.message_from_profile(user, text),
            Action::ShowProfilePanel(shown) => {
                self.state.profile_panel = shown;
                self.show_panel_profile()
            }
            Action::Open(id) => self.open(id, false),
            Action::OpenChat(id) => self.open(id, true),
            Action::ShowVoiceChat(chat) => self.show_voice_chat(chat),
            Action::GoToCall => self.go_to_call(),
            Action::OpenAside(id) => self.open_aside(id),
            Action::OpenBeside(id) => self.open_beside(id),
            Action::KeepSplit(room) => {
                self.state.split = room;
                self.state.split_folded = true;
                vec![]
            }
            Action::FoldSplit(folded) => {
                self.state.split_folded = folded;
                vec![]
            }
            Action::MentionBeside(beside) => {
                self.state.mention_beside = beside;
                vec![]
            }
            Action::CloseAside => self.leave_aside(),
            Action::ExpandAside => self.expand_aside(),
            Action::AsideEarlier => self.aside_earlier(),
            Action::SetAsideDraft(body) => match self.state.composer_room(true) {
                Some(room) => self.write_in(&room, body),
                None => vec![],
            },
            Action::SendAside => self.send_aside(),
            Action::CancelAsideCompose => {
                if let Some(aside) = self.state.aside.as_ref().map(|aside| aside.room.clone()) {
                    self.finish_compose(&aside);
                }
                vec![]
            }
            Action::StageAside(paths) => {
                self.stage_aside(paths);
                vec![]
            }
            Action::UnstageAside(index) => match self.state.aside.as_ref() {
                Some(aside) => self.unstage_in(aside.room.clone(), index),
                None => vec![],
            },
            Action::ToggleAsideSpoiler(index) => match self.state.aside.as_ref() {
                Some(aside) => self.toggle_spoiler_in(aside.room.clone(), index),
                None => vec![],
            },
            Action::SelectRoom(id) => self.select_room(id),
            Action::MarkRead(id) => self.mark_read(id),
            Action::MarkAllRead => self.mark_all_read(),
            Action::EditLast => self.edit_last(),
            Action::OpenNewDm => self.open_new_dm(),
            Action::NewDmQuery(query) => {
                let Some(new_dm) = &mut self.state.new_dm else {
                    return vec![];
                };
                new_dm.query.clone_from(&query);
                new_dm.error = None;
                vec![Effect::Backend(Command::FindPeople { query })]
            }
            Action::StartDm(contact) => self.start_dm(contact),
            Action::TickNewDm(contact) => self.tick_new_dm(contact),
            Action::StartTicked => self.start_ticked(),
            Action::CloseNewDm => {
                self.state.new_dm = None;
                vec![]
            }
            Action::MentionQuery(query) => self.mention_query(query),
            Action::SetDraft(body) => self.set_draft(body),
            Action::KeepDraft { room, body } => {
                if !self.state.rooms.iter().any(|listed| listed.id == room) {
                    return vec![];
                }
                let mut effects = self.set_draft_in(room, body);
                // Nobody types there.
                effects.retain(|effect| !matches!(effect, Effect::Backend(Command::Typing { .. })));
                effects
            }
            Action::Send => self.send(),
            Action::SendHeld(until) => {
                self.send_hold = Some(until);
                let effects = self.send();
                self.send_hold = None;
                effects
            }
            Action::Sendguard(act) => self.sendguard_act(act),
            Action::Reply(item) => self.reply(item),
            Action::Edit(item) => self.begin_edit(item),
            Action::SilentEdit(item) => self.begin_silent_edit(item),
            Action::EditBody { item, text } => self.edit_body(item, &text),
            Action::SetEditText(text) => self.set_edit_text(text),
            Action::ToggleEditFile(at) => self.toggle_edit_file(at),
            Action::AddEditFiles(paths) => self.add_edit_files(paths),
            Action::RemoveEditAdded(at) => self.remove_edit_added(at),
            Action::SilentSend(on) => {
                self.state.silent_send = on;
                vec![]
            }
            Action::Schedule(action) => self.schedule_action(action),
            Action::SaveEdit => self.save_edit(),
            Action::CancelEdit => self.cancel_edit(),
            Action::CancelCompose => {
                if let Some(id) = self.state.selected.clone() {
                    self.finish_compose(&id);
                }
                vec![]
            }
            Action::React { item, key } => self.react(item, key),
            Action::SendBeside { text, reply } => match self.state.selected.clone() {
                Some(room) => self.send_beside_composer(room, text, reply, false),
                None => vec![],
            },
            Action::SendSlash { text, reply } => self.send_slash(text, reply),
            Action::RepeatMessage { item, reply } => self.repeat_message(item, reply),
            Action::SuperReact { item, key } => self.super_react(item, key),
            Action::RequestDelete(item) => self.request_delete(item),
            Action::RequestDeleteMany(items) => self.request_delete_many(items),
            Action::DeleteNow(item) => self.delete_now(item),
            Action::DeleteManyNow(items) => self.delete_many_now(items),
            Action::StopPaced(kind) => self.stop_paced(kind),
            Action::GroupMove(refused) => {
                self.group_move(refused);
                vec![]
            }
            Action::Vote { item, answers } => self.vote(item, answers),
            Action::OpenPollDraft => self.open_poll_draft(),
            Action::EditPoll(edit) => self.edit_poll(edit),
            Action::PostPoll => self.post_poll(),
            Action::ClosePollDraft => self.close_poll_draft(),
            Action::AskEndPoll(item) => self.ask_end_poll(item),
            Action::CancelEndPoll => {
                self.state.confirm_end_poll = None;
                vec![]
            }
            Action::EndPoll => self.end_poll(),
            Action::AskAboutMessage { item, ask } => self.ask_about_message(item, ask),
            Action::PreviewFile { item, index } => self.preview_file(item, index),
            Action::AnswerAboutMessage(yes) => self.answer_about_message(yes),
            Action::AskActivity(consent) => self.ask_activity_consent(consent),
            Action::WithdrawActivity(id) => self.withdraw_activity(id),
            Action::ActOnMessage { item, ask } => self.act_on_message(item, ask),
            Action::Publish(action) => self.publish_action(action),
            Action::Follow(action) => self.follow_action(action),
            Action::ShowVoters { item, answer } => self.show_voters(item, answer),
            Action::PinMessage(item) => self.pin_message(item),
            Action::MarkUnread(item) => self.mark_unread(item),
            Action::StartForward(item) => self.start_forward(vec![item]),
            Action::StartForwardMany(items) => self.start_forward(items),
            Action::ChooseForward(target) => self.choose_forward(target),
            Action::SearchForward(query) => self.search_forward(query),
            Action::Forward(note) => self.forward(note),
            Action::CloseForward => {
                self.state.forwarding = None;
                vec![]
            }
            Action::ToggleSwitcher => self.toggle_switcher(),
            Action::FindConversation => self.find_conversation(),
            Action::SearchSwitcher(query) => self.search_switcher(query),
            Action::SwitchTo(id) => self.switch_to(id),
            Action::CloseSwitcher => {
                self.state.switcher = None;
                self.state.switcher_people.clear();
                vec![]
            }
            Action::CancelDelete => {
                self.state.confirm_delete = None;
                self.state.confirm_delete_more.clear();
                vec![]
            }
            Action::ConfirmDelete => self.confirm_delete(),
            Action::Retry(item) if item.starts_with("c:") => self.retry_command(&item),
            Action::Retry(item) => {
                self.queue_action(item, |room, item| Command::Retry { room, item })
            }
            Action::CancelSend(item) if item.starts_with("c:") => {
                self.cancel_command(&item);
                vec![]
            }
            Action::CancelSend(item) => {
                self.queue_action(item, |room, item| Command::Cancel { room, item })
            }
            Action::TakeBack(item) => self.take_back(item),
            Action::Unsent { room, item, retry } => {
                let listed = self
                    .state
                    .unsent
                    .iter()
                    .any(|unsent| unsent.room == room && unsent.item == item);
                if self.state.preview || !listed {
                    return vec![];
                }
                vec![Effect::Backend(if retry {
                    Command::Retry { room, item }
                } else {
                    Command::Cancel { room, item }
                })]
            }
            Action::Stage(paths) => {
                self.stage(paths);
                vec![]
            }
            Action::StageIn { room, paths } => {
                self.stage_for(room, paths);
                vec![]
            }
            Action::Unstage(index) => self.unstage(index),
            Action::MoveStaged {
                aside,
                index,
                later,
            } => {
                let room = self.state.composer_room(aside);
                if let Some(staged) = room.and_then(|room| self.state.staged.get_mut(&room)) {
                    let other = if later {
                        index.checked_add(1)
                    } else {
                        index.checked_sub(1)
                    };
                    if let Some(other) = other
                        && index < staged.len()
                        && other < staged.len()
                    {
                        staged.swap(index, other);
                    }
                }
                vec![]
            }
            Action::PlaceStaged { aside, from, to } => {
                let room = self.state.composer_room(aside);
                if let Some(staged) = room.and_then(|room| self.state.staged.get_mut(&room))
                    && from < staged.len()
                {
                    let file = staged.remove(from);
                    staged.insert(to.min(staged.len()), file);
                }
                vec![]
            }
            Action::ToggleSpoiler(index) => self.toggle_spoiler(index),
            Action::ModifyStaged {
                aside,
                index,
                name,
                description,
                spoiler,
            } => {
                let room = self.state.composer_room(aside);
                match room {
                    Some(room) => self.modify_staged_in(room, index, &name, description, spoiler),
                    None => vec![],
                }
            }
            Action::ModifyStagedIn {
                room,
                index,
                name,
                description,
                spoiler,
            } => self.modify_staged_in(room, index, &name, description, spoiler),
            Action::SplitAt { room, text, cuts } => {
                self.chosen_cuts = Some((room, text, cuts));
                vec![]
            }
            Action::ZipStaged { room, index, job } => {
                if let Some(file) = self
                    .state
                    .staged
                    .get_mut(&room)
                    .and_then(|staged| staged.get_mut(index))
                {
                    file.packing = Some(job);
                }
                vec![]
            }
            Action::StagedZipped { job, made } => {
                self.staged_zipped(job, made);
                vec![]
            }
            Action::SaveAttachment { item, index, path } => self.save_attachment(item, index, path),
            Action::CopyAttachment { item, index } => self.copy_attachment(item, index),
            Action::ViewImage { item, index } => self.view_image(item, index),
            Action::ImageAhead { item, index } => self.image_ahead(item, index),
            Action::PlayVideo {
                item,
                index,
                width,
                height,
            } => self.play_video(item, index, (width, height)),
            Action::WarmVideo { item, index } => self.warm_video(item, index),
            Action::Video(command) => {
                if command == chat::VideoCommand::Stop {
                    self.state.video = None;
                }
                vec![Effect::Backend(Command::Video(command))]
            }
            Action::ToggleVoiceMessage(item, index) => self.toggle_voice_message(item, index),
            Action::SendVoiceMessage { room, path, clip } => {
                self.send_voice_message(room, path, clip)
            }
            Action::PlayRecording { room, path } => self.play_recording(room, path),
            Action::StopRecording => self.stop_recording(),
            Action::MoveVoiceMessage(item, index, fraction) => {
                self.move_voice_message(item, index, fraction)
            }
            Action::CycleVoiceMessageSpeed => {
                let speed = &mut self.state.voice_tuning.speed;
                *speed = if *speed < 1.25 {
                    1.5
                } else if *speed < 1.75 {
                    2.0
                } else {
                    1.0
                };
                self.tune_voice_message()
            }
            Action::VoiceMessageVolume(volume) => {
                let tuning = &mut self.state.voice_tuning;
                let volume = volume.clamp(0.0, 1.0);
                tuning.muted = volume == 0.0;
                if volume > 0.0 {
                    tuning.volume = volume;
                }
                self.tune_voice_message()
            }
            Action::MuteVoiceMessages(muted) => {
                self.state.voice_tuning.muted = muted;
                self.tune_voice_message()
            }
            Action::StepImage(step) => self.step_image(step),
            Action::CloseImage => {
                if self.state.viewer.take().is_some() {
                    // Its pictures, tens of MB each, went with it.
                    crate::memory::free_unused(VIEWER_SETTLES);
                }
                vec![]
            }
            Action::DismissNotice => {
                self.state.notice = None;
                self.state.full_voice = None;
                vec![]
            }
            Action::Jump(item) => self.jump(item, false),
            Action::JumpInRoom { room, item } => self.jump_in_room(room, item),
            Action::JumpToUnread => match self.state.first_unread.clone() {
                Some(item) => self.jump(item, true),
                None => vec![],
            },
            Action::JumpToDate(since) => self.jump_to_date(since),
            Action::Reading(reading) => {
                self.state.reading = reading;
                self.read_latest()
            }
            Action::Later => self.later(),
            Action::JumpToPresent => self.jump_to_present(),
            Action::ReplyChain(input) => self.reply_chain_input(input),
            Action::LoadPictures(urls) => self.load_pictures(urls),
            Action::LoadPicturesFirst(urls) => self.load_pictures_first(urls),
            Action::UnloadEmojiPictures => self.unload_emoji_pictures(),
            Action::KeepEmojiPictures(keep) => self.keep_emoji_pictures(keep),
            Action::CacheEmojiPictures => self.cache_emoji_pictures(),
            Action::Earlier => self.earlier(),
            Action::Login {
                homeserver,
                username,
                password,
            } => self.login(homeserver, username, password),
            Action::Restore => {
                if self.state.busy || self.state.account.is_some() || self.state.preview {
                    vec![]
                } else {
                    self.start(chat::Start::Restore)
                }
            }
            Action::Recover(key) => self.recover(key),
            Action::RefreshTrust => {
                if self.state.busy || self.state.preview || self.state.account.is_none() {
                    return vec![];
                }
                self.state.busy = true;
                vec![Effect::Backend(Command::RefreshTrust)]
            }
            Action::AttachmentLink(url, to) => {
                #[cfg(feature = "discord")]
                if !self.state.preview && crate::discord_text::link::has_run_out(&url) {
                    return vec![Effect::Backend(Command::Discord(
                        DiscordCommand::AttachmentLink(url, to),
                    ))];
                }
                vec![Effect::AttachmentLink(url, to)]
            }
            Action::RetrySync => {
                // Discord connects now, rather than at the end of its wait.
                #[cfg(feature = "discord")]
                if !self.state.preview {
                    backcord_discord::network::nudge();
                }
                if self.state.busy || self.state.preview || self.state.account.is_none() {
                    vec![]
                } else {
                    vec![Effect::Backend(Command::RetrySync)]
                }
            }
            Action::Logout => self.logout(),
            Action::LogoutKeeping => self.logout_keeping(),
            Action::Preview => self.start_preview(),
            Action::RequestJoinVoice(id) => self.request_join_voice(id),
            Action::JoinAndShow(id) => {
                let mut effects = self.show_stage(&id);
                effects.extend(self.request_join_voice(id));
                effects
            }
            Action::JoinVoiceQuietly(id) => {
                let mut effects = self.show_stage(&id);
                #[cfg(feature = "discord")]
                if let Some((_, channel)) = discord::parse_room(&id) {
                    crate::soundboard::join_quietly(channel);
                }
                effects.extend(self.request_join_voice(id));
                effects
            }
            Action::StartVideoCall(id) => self.request_video_call(id),
            Action::NavigateBack => self.walk_history(true),
            Action::NavigateForward => self.walk_history(false),
            Action::AcceptCall(id) => self.accept_call(id, false),
            Action::AcceptVideoCall(id) => self.accept_call(id, true),
            Action::DeclineCall(room) => vec![Effect::Backend(Command::Discord(
                DiscordCommand::DeclineCall { room },
            ))],
            // Discord takes no request to someone blocked.
            Action::Befriend(user) => match self.state.relation(&user) {
                Relation::Stranger | Relation::Incoming if !self.state.is_blocked(&user) => {
                    vec![Effect::Backend(Command::Discord(DiscordCommand::Friend {
                        user,
                        add: true,
                    }))]
                }
                _ => vec![],
            },
            Action::RemoveFriendRequest(user) => match self.state.relation(&user) {
                Relation::Incoming | Relation::Outgoing => {
                    vec![Effect::Backend(Command::Discord(DiscordCommand::Friend {
                        user,
                        add: false,
                    }))]
                }
                _ => vec![],
            },
            Action::ReplyFromNotification { room, text } => {
                if text.trim().is_empty() {
                    return vec![];
                }
                // A room on screen sends from its composer, a Discord room
                // elsewhere straight to Discord, and only while nothing else
                // is sending: a reply that can't go says why rather than
                // vanishing.
                if let Some(why) = self.state.send_refusal(&room) {
                    return self.reply_not_sent(room, &text, why);
                }
                // Nor does a saved reply with blanks left to fill.
                let saved = self.saved_reply(&room, &text);
                if let Some(why) = saved.and_then(|filled| filled.refusal()) {
                    return self.reply_not_sent(room, &text, &why);
                }
                self.send_reply_in(room, text)
            }
            Action::ReplyNotSent { room, text, why } => self.reply_not_sent(room, &text, &why),
            Action::Pin { room, pinned } => self.pin(room, pinned),
            Action::SetDmFolders(folders) => {
                self.state.dm_folders = folders;
                self.state.people_changed();
                vec![]
            }
            Action::DmFolder(change) => self.change_dm_folders(change),
            Action::Favorite(change) => self.change_favorites(change),
            Action::SetPinned(pinned) => {
                self.state.pinned = pinned;
                self.state.people_changed();
                vec![]
            }
            Action::CloseDm(room) => self.close_dm(room),
            Action::ShowPins(shown) => self.show_pins(shown),
            Action::HoverReaction(hovered) => self.hover_reaction(hovered),
            Action::WantReactionFaces(items) => self.want_reaction_faces(items),
            Action::OpenGifs => self.open_gifs(),
            Action::OpenStickers => self.open_stickers(),
            Action::CloseStickers => self.close_stickers(),
            Action::StickersShown(shown) => self.stickers_shown(shown),
            Action::SearchStickers(query) => self.search_stickers(query),
            Action::PickSticker(id) => self.pick_sticker(id),
            Action::SendSuggestedSticker(id) => self.send_suggested_sticker(id),
            Action::FavoriteSticker(id) => self.favorite_sticker(id),
            Action::FavoriteEmoji(key) => self.favorite_emoji(key),
            Action::CloseGifs => self.close_gifs(),
            Action::SearchGifs(query) => self.search_gifs(query),
            Action::ShowGifs(view) => self.show_gifs(view),
            Action::SearchGifCategory(name) => self.search_gif_category(name),
            Action::GifsShown { shown, near_end } => self.gifs_shown(shown, near_end),
            Action::PickGif { url, insert } => self.pick_gif(url, insert),
            Action::FavoriteGif(url) => self.favorite_gif(url),
            Action::KeepFavoriteGif(gif) => self.keep_favorite_gif(gif),
            Action::FavoriteMessageGif { item, index } => self.favorite_message_gif(item, index),
            Action::LoadFavoriteGifs => self.load_favorite_gifs(),
            Action::ImportFavoriteGifs(gifs) => self.import_favorite_gifs(gifs),
            Action::ShowReactions { item, key } => self.show_reactions(item, key),
            Action::CloseReactions => self.close_reactions(),
            Action::ShowReactors(key) => self.show_reactors(key),
            Action::MoreReactors => self.more_reactors(),
            Action::RemoveReactor(user) => self.remove_reactor(user),
            Action::ShowThreads(shown) => self.show_threads(shown),
            Action::SearchThreads(query) => self.search_threads(query),
            Action::MoreThreads => self.more_threads(),
            Action::SearchPosts(query) => self.search_posts(query),
            Action::MorePosts => self.more_posts(),
            Action::ForumView(change) => self.change_forum_view(change),
            Action::ForumTags(input) => self.forum_tags_input(input),
            Action::NewPost => {
                self.open_new_post();
                vec![]
            }
            Action::WriteNewPost { title, body } => {
                self.write_new_post(title, body);
                vec![]
            }
            Action::TogglePostTag(tag) => {
                self.toggle_post_tag(tag);
                vec![]
            }
            Action::CreatePost => self.create_post(),
            Action::CloseNewPost => {
                self.close_new_post(false);
                vec![]
            }
            Action::LeaveNewPost => {
                self.close_new_post(true);
                vec![]
            }
            Action::StayInNewPost => {
                if let Some(post) = self.state.new_post_mut() {
                    post.leaving = false;
                }
                vec![]
            }
            Action::NewThread { message, from } => self.open_new_thread(message, from),
            Action::WriteNewThread { name, body } => {
                self.write_new_thread(name, body);
                vec![]
            }
            Action::SetThreadPrivate(private) => {
                self.set_thread_private(private);
                vec![]
            }
            Action::CreateThread => self.create_thread(),
            Action::CloseNewThread => {
                self.close_new_thread(false);
                vec![]
            }
            Action::LeaveNewThread => {
                self.close_new_thread(true);
                vec![]
            }
            Action::StayInNewThread => {
                if let Some(form) = &mut self.state.new_thread {
                    form.leaving = false;
                }
                vec![]
            }
            Action::Search(query) => self.search(query),
            Action::SearchTab(query) => self.search_tab(query),
            Action::SearchPage(page) => self.search_page(page),
            Action::SearchSort(sort) => self.search_sort(sort),
            Action::SearchKept(rooms) => self.search_kept(rooms),
            Action::ShowHiddenResults(shown) => {
                if let Some(search) = &mut self.state.search {
                    search.show_hidden = shown;
                }
                vec![]
            }
            Action::OpenMediaWall(room) => self.open_media_wall(room),
            Action::OpenPersonWall { place, person } => self.open_person_wall(place, person),
            Action::CloseMediaWall => self.close_media_wall(),
            Action::MediaWallKind(kind) => self.media_wall_kind(kind),
            Action::MoreMediaWall => self.more_media_wall(),
            Action::MediaWallNear(near) => self.media_wall_near(near),
            Action::OpenAddPeople => self.open_add_people(),
            Action::AddPeopleQuery(query) => {
                if let Some(picker) = &mut self.state.add_people {
                    picker.query = query;
                }
                vec![]
            }
            Action::ChoosePerson(user) => self.choose_person(user),
            Action::AddPeople => self.add_people(),
            Action::GroupInviteLink => self.group_invite_link(),
            Action::CloseAddPeople => {
                self.state.add_people = None;
                vec![]
            }
            Action::MuteDm { room, muting } => self.mute_dm(room, muting),
            Action::ChangeNotifications { place, change } => {
                self.change_notifications(place, change)
            }
            Action::PinChannel { room, pinned } => self.pin_channel(room, pinned),
            Action::MoveChannel { room, landing } => self.move_channel(room, landing),
            Action::AnswerMoveSync(sync) => self.answer_move_sync(sync),
            Action::AskReorder(room) => self.ask_reorder(room),
            Action::AnswerReorder(go) => self.answer_reorder(go),
            Action::OpenNotificationSettings(server) => self.open_notification_settings(server),
            Action::CloseNotificationSettings => {
                self.state.notification_settings = None;
                vec![]
            }
            Action::StopViewingAs => self.stop_viewing_as(),
            Action::FollowChannel { room, follow } => self.follow_channel(room, follow),
            Action::ShowAllChannels { server, show } => self.show_all_channels(server, show),
            Action::JoinThread {
                room,
                join,
                location,
            } => self.join_thread(room, join, location),
            Action::ChangeThread { room, choice } => self.change_thread(room, choice),
            Action::OpenInvite(place) => self.open_invite(place),
            Action::MakeInvite {
                max_age,
                max_uses,
                temporary,
                guest,
            } => self.make_invite(max_age, max_uses, temporary, guest),
            Action::CloseInvite => {
                self.state.invite = None;
                vec![]
            }
            Action::InviteToServer { user, server } => self.invite_to_server(user, server),
            Action::AddToGroup { user, room } => self.add_to_group(user, room),
            Action::InviteFromDialog(user) => self.invite_from_dialog(user),
            Action::InviteToActivity { room, application } => {
                self.open_activity_invite(room, application)
            }
            Action::JoinActivity(room) => self.join_activity(room),
            Action::OpenJoinServer => self.open_join(),
            Action::FindInvite(typed) => self.find_invite(typed),
            Action::OpenInviteLink(code) => self.open_invite_link(code),
            Action::JoinFromInviteCard(code) => self.join_from_card(code),
            Action::JoinServer => self.join_server(),
            Action::OpenJoinCaptcha => self.open_join_captcha(),
            Action::CloseJoin => {
                self.state.join = None;
                vec![]
            }
            Action::OpenExplore => self.open_explore(),
            Action::ExploreMore => self.explore_more(),
            Action::ExploreAgain => self.explore_again(),
            Action::ExploreSearch(typed) => {
                if let Some(explore) = self.state.explore.as_mut() {
                    explore.search = typed;
                }
                vec![]
            }
            Action::ExploreSort(sort) => {
                self.explore_sort(sort);
                vec![]
            }
            Action::ExploreExpand(guild) => {
                self.explore_expand(guild);
                vec![]
            }
            Action::ExploreJoin(guild) => self.explore_join(guild),
            Action::ExploreInBrowser(guild) => self.explore_in_browser(&guild),
            Action::CloseExplore => {
                self.state.explore = None;
                // A join waiting for its captcha would keep every other
                // from starting until it ran out.
                self.state
                    .join
                    .take_if(|join| join.explore.is_some() && join.captcha.is_some());
                vec![]
            }
            Action::OpenMembership(server) => self.open_membership(server),
            Action::AnswerMemberField { index, answer } => {
                self.answer_member_field(index, answer);
                vec![]
            }
            Action::SendMemberForm => self.send_member_form(),
            Action::ToggleMemberChoice { question, option } => {
                self.toggle_member_choice(question, option);
                vec![]
            }
            Action::MemberQuestion(question) => {
                self.go_to_member_question(question);
                vec![]
            }
            Action::FinishOnboarding => self.finish_onboarding(),
            Action::OpenMembershipInBrowser => self.open_membership_in_browser(),
            Action::CloseMembership => {
                self.state.membership = None;
                vec![]
            }
            Action::AskWithdraw(ask) => {
                self.ask_withdraw(ask);
                vec![]
            }
            Action::WithdrawApplication => self.withdraw_application(),
            Action::OpenServerGuide(server) => self.open_server_guide(server),
            Action::GuideChannel(channel) => self.guide_channel(channel),
            Action::CloseServerGuide => {
                self.state.server_guide = None;
                vec![]
            }
            Action::OpenEventLink { guild, event } => self.open_event_link(guild, event),
            Action::ToggleEventInterest => self.toggle_event_interest(),
            Action::ToggleEventCard(event) => self.toggle_card_interest(&event),
            Action::Events(action) => self.events_action(action),
            Action::NewServer(action) => self.new_server_action(action),
            Action::OpenTemplateLink(code) => self.open_template_link(code),
            Action::CloseEvent => {
                self.state.scheduled_event = None;
                vec![]
            }
            Action::OpenGiftLink(code) => self.open_gift_link(code),
            Action::OpenGiftCode(code) => self.open_gift_code(code),
            Action::RedeemGift => self.redeem_gift(),
            Action::OpenGiftInBrowser => self.open_gift_in_browser(),
            Action::CloseGift => {
                self.state.gift = None;
                vec![]
            }
            Action::OpenOAuthLink(query) => self.open_oauth_link(query),
            Action::ChooseOAuthGuild(guild) => self.choose_oauth_guild(guild),
            Action::AuthorizeOAuth => self.authorize_oauth(),
            Action::CloseOAuth => self.close_oauth(),
            Action::NewChannel { place, kind } => self.new_channel(place, kind),
            Action::AskChannel(ask) => self.ask_channel(ask),
            Action::OpenChannelSettings(room) => self.open_channel_settings(room),
            Action::ChannelSettings(input) => self.channel_input(input),
            Action::SaveChannel { kind, settings } => self.save_channel(kind, settings),
            Action::ChannelAccess(input) => self.channel_access(input),
            Action::GroupIcon(icon) => self.group_icon(icon),
            Action::LoadInbox {
                mentions,
                everyone,
                roles,
                all_servers,
            } => self.load_inbox(mentions, everyone, roles, all_servers),
            Action::LeaveUnreads => self.leave_unreads(),
            Action::Peek(room) => self.peek(room),
            Action::MarkMentionRead(message) => self.mark_mention_read(message),
            Action::ForYou(input) => self.for_you_input(input),
            Action::ClearRelationshipAlerts => self.clear_relationship_alerts(),
            Action::ClearKeywordHits => {
                self.state.keyword_hits.clear();
                self.state.keyword_hits.shrink_to_fit();
                vec![]
            }
            Action::LoadBookmarks => self.load_bookmarks(),
            Action::Bookmark { item, saved } => self.bookmark(item, saved),
            Action::Shelf(input) => self.shelf(input),
            Action::ToDo(input) => self.run_to_do(input),
            Action::Reminder(action) => self.reminder_action(action),
            Action::CloseChannelDialog => {
                // Saving, it waits for Discord's answer, which names no
                // channel: closed, another's save would take it for its own.
                self.state.channel_dialog.take_if(|dialog| !dialog.saving);
                vec![]
            }
            Action::AskLeaveServer(server) => self.ask_leave(server),
            Action::AskLeaveGroup(room) => self.ask_leave_group(room),
            Action::ToggleSilentLeave => {
                if let Some(dialog) = self
                    .state
                    .leave
                    .as_mut()
                    .filter(|dialog| dialog.group && !dialog.leaving)
                {
                    dialog.silent = !dialog.silent;
                }
                vec![]
            }
            Action::Leave => self.leave(),
            Action::AskGroupMember { room, user, remove } => {
                self.ask_group_member(room, user, remove)
            }
            Action::AnswerGroupMember => self.answer_group_member(),
            Action::CloseGroupMember => {
                self.state.group_member = None;
                vec![]
            }
            Action::AskDeleteAll(place) => self.ask_delete_all(place),
            Action::DeleteAll => self.delete_all(),
            Action::CloseDeleteAll => {
                self.state.delete_all = None;
                vec![]
            }
            Action::StopDeleteAll(place) => self.stop_delete_all(place),
            Action::PurgeSent(messages) => self.purge_sent(messages),
            Action::StopPurgeSent => self.stop_purge_sent(),
            Action::AutoPurge(input) => self.auto_purge_input(input),
            Action::CleanUp(input) => self.clean_up(input),
            Action::MassActions(input) => self.mass_actions(input),
            Action::WipeDms(input) => self.wipe_dms(input),
            Action::WipeServers(input) => self.wipe_servers(input),
            Action::CopyExpressions(input) => self.copy_expressions(input),
            Action::Notice(notice) => {
                self.state.notice = Some(notice);
                vec![]
            }
            Action::FakeTyping => match self.state.selected.clone() {
                Some(room)
                    if Network::of(&room) == Network::Discord
                        && !self.state.preview
                        && self
                            .state
                            .selected_room()
                            .is_some_and(|known| self.state.writable(known)) =>
                {
                    vec![Effect::Backend(Command::Typing { room, typing: true })]
                }
                _ => vec![],
            },
            Action::AskExportChat(room) => self.ask_export_chat(room),
            Action::ExportFormat(format) => self.change_export(|dialog| dialog.format = format),
            Action::ExportSpan(span) => self.change_export(|dialog| dialog.span = span),
            Action::ExportCount(count) => self.change_export(|dialog| dialog.count = count),
            Action::ExportSince(since) => self.change_export(|dialog| dialog.since = since),
            Action::ToggleExportAttachments => {
                self.change_export(|dialog| dialog.attachments = !dialog.attachments)
            }
            Action::ToggleExportFiles => {
                self.change_export(|dialog| dialog.save_files = !dialog.save_files)
            }
            Action::StartExportChat(path) => self.start_export_chat(path),
            Action::StopExportChat => self.stop_export_chat(),
            Action::CloseExportChat => {
                self.state.chat_export = None;
                vec![]
            }
            Action::CloseLeave => {
                self.state.leave = None;
                vec![]
            }
            Action::EditProfile => self.edit_profile(),
            Action::EditServerProfile(place) => self.edit_server_profile(place),
            Action::WriteProfile { field, text } => self.write_profile(field, text),
            Action::PickProfilePicture { kind, path } => self.pick_profile_picture(kind, path),
            Action::ResetProfilePicture(kind) => {
                self.reset_profile_picture(kind);
                vec![]
            }
            Action::UndoProfileEdits => {
                self.undo_profile_edits();
                vec![]
            }
            Action::SaveProfile => self.save_profile(),
            Action::UnlockNitro => self.unlock_nitro(),
            Action::CloseProfileEditor => {
                self.state.profile_editor_changed();
                self.state.profile_editor = None;
                vec![]
            }
            Action::OpenServerSettings(place) => self.open_server_settings(place),
            Action::ServerSettingsSection(section) => self.server_settings_section(section),
            Action::WriteServerSetting { field, text } => {
                self.write_server_setting(field, text);
                vec![]
            }
            Action::ToggleServerSetting(toggle) => {
                self.toggle_server_setting(toggle);
                vec![]
            }
            Action::ChooseServerSetting(choice) => self.choose_server_setting(choice),
            Action::PickServerPicture { kind, path } => self.pick_server_picture(kind, path),
            Action::RemoveServerPicture(kind) => {
                self.remove_server_picture(kind);
                vec![]
            }
            Action::UndoServerSettings => {
                self.undo_server_settings();
                vec![]
            }
            Action::SaveServerSettings => self.save_server_settings(),
            Action::Roles(input) => self.role_input(input),
            Action::Emoji(input) => self.emoji_input(input),
            Action::Stickers(input) => self.sticker_input(input),
            Action::Members(input) => self.member_input(input),
            Action::Ownership(input) => self.ownership_input(input),
            Action::Invites(input) => self.invite_input(input),
            Action::Webhooks(input) => self.webhook_input(input),
            Action::Community(input) => self.community_input(input),
            Action::ServerAccess(input) => {
                self.access_input(input);
                vec![]
            }
            Action::Sounds(input) => self.sound_input(input),
            Action::CallSound(input) => self.call_sound_input(input),
            Action::Applications(input) => self.application_input(input),
            Action::Insights(input) => self.insights_input(input),
            Action::Bans(input) => self.ban_input(input),
            Action::Automod(input) => self.automod_input(input),
            Action::AuditLog(input) => self.audit_log_input(input),
            Action::ModBoard(input) => self.board_input(input),
            Action::ServerBackup(input) => self.backup_input(input),
            Action::RoomTemplate(input) => self.room_template_input(input),
            Action::CloseServerSettings => self.close_server_settings(),
            Action::ChooseMfa(method) => self.choose_mfa(method),
            Action::WriteMfa(code) => {
                self.write_mfa(code);
                vec![]
            }
            Action::ResendMfa => self.resend_mfa(),
            Action::ConfirmMfa => self.confirm_mfa(),
            Action::CancelMfa => self.cancel_mfa(),
            Action::Security(input) => self.security_input(input),
            Action::Data(input) => self.data_input(input),
            Action::AskReportMessage(item) => self.ask_report_message(item),
            Action::AskReportUser { user, profile } => self.ask_report_user(user, profile),
            Action::Report(input) => self.report_input(input),
            Action::Linked(input) => self.linked_input(input),
            Action::Family(input) => self.family_input(input),
            Action::Inventory(input) => self.inventory_input(input),
            Action::Billing(input) => self.billing_input(input),
            Action::Shop(input) => self.shop_input(input),
            Action::AppDirectory(input) => self.directory_input(input),
            Action::AppPurchase(input) => self.app_purchase_input(input),
            Action::Quests(input) => self.quest_input(input),
            Action::BadgeFarm(input) => self.badge_farm_input(input),
            Action::Henchmen(input) => self.henchmen_input(input),
            Action::Identity(input) => self.identity_input(input),
            Action::StageChannel(input) => self.stage_input(input),
            Action::ChangeRelationship {
                user,
                change,
                location,
            } => self.change_relationship(user, change, location),
            Action::AskPerson {
                user,
                ask,
                location,
            } => self.ask_person(user, ask, location),
            Action::AnswerPerson(text) => self.answer_person(text),
            Action::ClosePersonDialog => {
                self.state.person_dialog = None;
                vec![]
            }
            Action::MentionPerson(user) => self.mention_person(user),
            Action::CallPerson(user) => self.call_person(user),
            Action::SaveNote { user, note } => self.save_note(user, note),
            Action::LoadNote(user) => self.load_note(user),
            Action::AskMember { place, user, ask } => self.ask_member(place, user, ask),
            Action::ChoosePersonOption(choice) => {
                if let Some(dialog) = &mut self.state.person_dialog {
                    dialog.choice = choice;
                }
                vec![]
            }
            Action::Pick { place, user } => self.pick(place, user),
            Action::ClearPicks => {
                self.state.picked.clear();
                vec![]
            }
            Action::PickThese(picks) => self.pick_these(picks),
            Action::MovePeople { people, to } => self.move_people(&people, &to),
            Action::MoveEach(people) => self.move_people_each(&people),
            Action::AskPicked(ask) => self.ask_picked(ask),
            Action::PersonLength(length) => {
                if let Some(dialog) = &mut self.state.person_dialog {
                    dialog.length = length;
                    dialog.choice = TIMEOUT_TIMES.len();
                }
                vec![]
            }
            Action::ChangeMember {
                place,
                user,
                change,
            } => {
                let moves = matches!(change, crate::chat::MemberChange::Move(Some(_)));
                let effects = self.change_member(place, user, change);
                // As a job even alone, which any moved meanwhile joins:
                // where they were sent last is where they end.
                if moves { self.pace(effects) } else { effects }
            }
            Action::LinkDiscord => {
                if !self.state.may_link_discord()
                    || self.state.discord_qr.as_ref().is_some_and(QrLink::running)
                {
                    return vec![];
                }
                self.state.discord_qr = Some(QrLink::Starting);
                vec![Effect::LinkDiscord]
            }
            Action::RestartDiscordQr => {
                if !self.state.may_link_discord() {
                    return vec![];
                }
                let running = self.state.discord_qr.replace(QrLink::Starting).is_some();
                let mut effects = Vec::new();
                if running {
                    effects.push(Effect::StopDiscordQr);
                }
                effects.push(Effect::LinkDiscord);
                effects
            }
            Action::DiscordLinkEnded { qr: true } => {
                if self.state.discord_qr.as_ref().is_some_and(QrLink::running) {
                    self.state.discord_qr = Some(QrLink::Failed(LINK_BROKE.into()));
                }
                vec![]
            }
            Action::DiscordLinkEnded { qr: false } => {
                if matches!(
                    self.state.discord_link,
                    Some(DiscordLink::Checking | DiscordLink::Captcha(_))
                ) {
                    self.state.discord_link = Some(DiscordLink::Failed(LINK_BROKE.into()));
                }
                vec![]
            }
            Action::ResetRegistration => {
                self.state.registration = Default::default();
                vec![]
            }
            Action::StopDiscordQr => match self.state.discord_qr.take() {
                Some(_) => vec![Effect::StopDiscordQr],
                None => vec![],
            },
            Action::LinkDiscordToken(token) => {
                if !self.state.may_link_discord() {
                    return vec![];
                }
                if token.trim().is_empty() {
                    return vec![];
                }
                self.state.discord_link = Some(DiscordLink::Checking);
                vec![Effect::LinkDiscordToken(token)]
            }
            Action::LinkDiscordPassword { login, password } => {
                if !self.state.may_link_discord() {
                    return vec![];
                }
                if login.trim().is_empty() || password.is_empty() {
                    return vec![];
                }
                self.state.discord_link = Some(DiscordLink::Checking);
                vec![Effect::LinkDiscordPassword {
                    login,
                    password,
                    undelete: false,
                }]
            }
            Action::AcceptDiscordAgreements => {
                if self.state.accepting_agreements
                    || self.required_action() != Some(REQUIRED_AGREEMENTS)
                {
                    return vec![];
                }
                self.state.accepting_agreements = true;
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::ChangeAccount(crate::chat::AccountChange::AcceptAgreements),
                ))]
            }
            Action::RestoreDiscordAccount => {
                let Some(DiscordLink::Disabled {
                    login, password, ..
                }) = &self.state.discord_link
                else {
                    return vec![];
                };
                let (login, password) = (login.clone(), password.expose().to_owned());
                self.state.discord_link = Some(DiscordLink::Checking);
                vec![Effect::LinkDiscordPassword {
                    login,
                    password,
                    undelete: true,
                }]
            }
            Action::LinkDiscordMfaSms => {
                let Some(DiscordLink::Mfa {
                    ticket,
                    passkey,
                    sms: true,
                    totp,
                    instance,
                    ..
                }) = &self.state.discord_link
                else {
                    return vec![];
                };
                let (ticket, passkey, totp, instance) =
                    (ticket.clone(), passkey.clone(), *totp, instance.clone());
                self.state.discord_link = Some(DiscordLink::Checking);
                vec![Effect::LinkDiscordMfaSms {
                    ticket,
                    passkey,
                    totp,
                    instance,
                }]
            }
            Action::LinkDiscordMfaApp => {
                if let Some(DiscordLink::Mfa { texted, error, .. }) = &mut self.state.discord_link {
                    *texted = None;
                    *error = None;
                }
                vec![]
            }
            Action::RegisterDiscord(account) => self.register_discord(account),
            Action::CheckUsername(name) => self.check_username(name),
            Action::LinkDiscordMfa(code) => {
                let Some(DiscordLink::Mfa {
                    ticket,
                    passkey,
                    sms,
                    texted,
                    totp,
                    instance,
                    ..
                }) = &mut self.state.discord_link
                else {
                    return vec![];
                };
                // Discord's own "This field is required".
                if code.trim().is_empty() {
                    if let Some(DiscordLink::Mfa { error, .. }) = &mut self.state.discord_link {
                        *error = Some(FIELD_REQUIRED.to_owned());
                    }
                    return vec![];
                }
                let (ticket, passkey, sms, texted, totp, instance) = (
                    ticket.clone(),
                    passkey.clone(),
                    *sms,
                    texted.clone(),
                    *totp,
                    instance.clone(),
                );
                self.state.discord_link = Some(DiscordLink::Checking);
                vec![Effect::LinkDiscordMfa {
                    ticket,
                    passkey,
                    code: Some(code),
                    sms,
                    texted,
                    totp,
                    instance,
                }]
            }
            Action::LinkDiscordPasskey => self.link_passkey(),
            Action::OpenDiscordRecover(forgot) => self.open_recover(forgot),
            Action::DiscordStep { text, password } => self.discord_step(text, password),
            Action::DiscordResend => self.discord_resend(),
            Action::ResetMfaMethod(method) => self.reset_method(Some(method)),
            Action::ResetMfaMethods => self.reset_method(None),
            Action::DiscordReview {
                violation,
                signal,
                note,
            } => self.suspended_review(violation, signal, note),
            Action::OpenDiscordCaptcha => {
                match (&self.state.discord_link, &self.state.discord_qr) {
                    (Some(DiscordLink::Captcha(page)), _) | (_, Some(QrLink::Captcha(page))) => {
                        vec![Effect::OpenPage(page.clone())]
                    }
                    _ => vec![],
                }
            }
            Action::CancelDiscordLink => match self.state.discord_link.take() {
                Some(_) => vec![Effect::StopDiscordLink],
                None => vec![],
            },
            Action::LoadAccounts => {
                if self.state.discord_linked {
                    vec![Effect::Backend(Command::Discord(DiscordCommand::Accounts))]
                } else if cfg!(feature = "discord") && !self.state.preview {
                    vec![Effect::ListSavedAccounts]
                } else {
                    vec![]
                }
            }
            Action::UseSavedAccount(id) => {
                if !self.state.may_link_discord() {
                    return vec![];
                }
                self.state.discord_link = Some(DiscordLink::Checking);
                vec![Effect::LinkDiscordSaved(id)]
            }
            Action::SwitchAccount(to) => self.switch_account(to),
            Action::ForgetAccount(id) => {
                self.account_places.forget(&id);
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::ForgetAccount(id),
                ))]
            }
            // As signing out: the login is the main window's too.
            Action::UnlinkDiscord if scheduled::chat_window() => {
                self.state.notice = Some("Sign out in BACKCORD's main window.".into());
                vec![]
            }
            Action::UnlinkDiscord => {
                if self.state.discord_linked && self.state.account.is_some() {
                    self.state.sign_out_deletes = true;
                    vec![Effect::Backend(Command::Discord(DiscordCommand::Unlink))]
                } else {
                    vec![]
                }
            }
            Action::OpenAddFriend => {
                if self.state.discord_user.is_some() {
                    self.state.add_friend = Some(AddFriend::default());
                }
                self.load_friend_suggestions()
            }
            Action::LoadFriendSuggestions => self.load_friend_suggestions(),
            Action::AnswerSuggestion { user, add } => self.answer_suggestion(user, add),
            Action::AddFriend(username) => self.add_friend(username),
            Action::CloseAddFriend => {
                self.state.add_friend = None;
                vec![]
            }
            Action::OpenStatusEditor => {
                if self.state.discord_user.is_some() {
                    self.state.status_editor = Some(StatusEditor::default());
                }
                vec![]
            }
            Action::SetCustomStatus {
                emoji,
                text,
                clear_after,
            } => self.set_custom_status(emoji, text, clear_after),
            Action::ClearCustomStatus => self.save_status(None),
            Action::CycleStatus(text) => {
                if self.state.discord_user.is_none() || self.state.preview {
                    return vec![];
                }
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::SetCustomStatus(
                        Some(chat::CustomStatus {
                            text,
                            ..chat::CustomStatus::default()
                        }),
                        chat::StatusFrom::Itself,
                    ),
                ))]
            }
            Action::RestoreStatus(status) => {
                if self.state.discord_user.is_none() || self.state.preview {
                    return vec![];
                }
                let now = crate::clock::now_ms();
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::SetCustomStatus(
                        status.filter(|status| status.expires_at_ms.is_none_or(|at| at > now)),
                        chat::StatusFrom::Itself,
                    ),
                ))]
            }
            Action::CloseStatusEditor => {
                self.state.status_editor = None;
                vec![]
            }
            Action::SetStatus(status) => {
                if self.state.preview
                    || self.state.discord_user.is_none()
                    || (self.state.discord_presence.as_ref() == Some(&status)
                        && self.state.discord_status_until.is_none())
                {
                    return vec![];
                }
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::SetStatus(status, None),
                ))]
            }
            Action::SetStatusFor(status, minutes) => {
                if self.state.preview || self.state.discord_user.is_none() {
                    return vec![];
                }
                let until = u64::try_from(chrono::Utc::now().timestamp_millis())
                    .unwrap_or_default()
                    .saturating_add(minutes.saturating_mul(60_000));
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::SetStatus(status, Some(until)),
                ))]
            }
            Action::Privacy(change) => self.change_privacy(change),
            Action::ShowGame(shown) => {
                if self.state.preview
                    || self.state.discord_user.is_none()
                    || self.state.discord_show_game == shown
                {
                    return vec![];
                }
                // The switch moves at once; a refusal moves it back.
                self.state.discord_show_game = shown;
                vec![Effect::Backend(Command::Discord(DiscordCommand::ShowGame(
                    shown,
                )))]
            }
            Action::Spotify(control) => {
                if self.state.preview || self.state.discord_user.is_none() {
                    return vec![];
                }
                // The player changes at once; Spotify's own word follows.
                if let Some(now) = &mut self.state.spotify {
                    match control {
                        chat::SpotifyControl::Play => now.playing = true,
                        chat::SpotifyControl::Pause => now.playing = false,
                        chat::SpotifyControl::Like(on) if now.likeable => now.liked = Some(on),
                        _ => {}
                    }
                }
                vec![Effect::Backend(Command::Discord(DiscordCommand::Spotify(
                    control,
                )))]
            }
            Action::ReactionNotifications(kind) => {
                if self.state.preview
                    || self.state.discord_user.is_none()
                    || self.state.reaction_notifications == kind
                    || kind > 2
                {
                    return vec![];
                }
                self.state.reaction_notifications = kind;
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::ReactionNotifications(kind),
                ))]
            }
            Action::Games(ask) => {
                if self.state.preview || self.state.discord_user.is_none() {
                    return vec![];
                }
                vec![Effect::Backend(Command::Discord(DiscordCommand::Games(
                    ask,
                )))]
            }
            Action::DeveloperToolsDev {
                key,
                method,
                path,
                body,
            } => {
                if self.state.preview || self.state.discord_user.is_none() {
                    self.state
                        .developer_tools_dev
                        .insert(key, Some(Err("Discord isn't linked".to_owned())));
                    return vec![];
                }
                self.state.developer_tools_dev.insert(key.clone(), None);
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::DeveloperToolsDev {
                        key,
                        method,
                        path,
                        body,
                    },
                ))]
            }
            Action::DeveloperToolsDevForget(key) => {
                self.state.developer_tools_dev.remove(&key);
                vec![]
            }
            Action::ChannelExtrasRead { key, path } => {
                if self.state.preview || self.state.discord_user.is_none() {
                    self.state
                        .channel_extras_reads
                        .insert(key, Some(Err("Discord isn't linked".to_owned())));
                    return vec![];
                }
                self.state.channel_extras_reads.insert(key.clone(), None);
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::ChannelExtrasRead { key, path },
                ))]
            }
            Action::SetHypesquad(house) => {
                if self.state.preview
                    || self.state.discord_user.is_none()
                    || house.is_some_and(|house| !(1..=3).contains(&house))
                {
                    return vec![];
                }
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::Hypesquad(house),
                ))]
            }
            Action::SoundboardVolume(slider) => {
                // Discord keeps the volume on its slider's curve.
                let volume = crate::volume::from_slider(slider.clamp(0.0, 100.0)) * 100.0;
                if self.state.preview
                    || self.state.discord_user.is_none()
                    || (self.state.soundboard_volume - volume).abs() < 0.01
                {
                    return vec![];
                }
                self.state.soundboard_volume = volume;
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::SoundboardVolume(volume),
                ))]
            }
            Action::SaveSound { id, name, path } => {
                if self.state.preview || self.state.discord_user.is_none() {
                    return vec![];
                }
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::SaveSound { id, name, path },
                ))]
            }
            Action::HideStreamPreviews(hidden) => {
                if self.state.preview
                    || self.state.discord_user.is_none()
                    || self.state.stream_previews_hidden == hidden
                {
                    return vec![];
                }
                self.state.stream_previews_hidden = hidden;
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::HideStreamPreviews(hidden),
                ))]
            }
            Action::ClipsVoice(allowed) => {
                if self.state.preview
                    || self.state.discord_user.is_none()
                    || self.state.clips_voice_allowed == allowed
                {
                    return vec![];
                }
                self.state.clips_voice_allowed = allowed;
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::ClipsVoice(allowed),
                ))]
            }
            Action::LoadSoundCatalog => {
                if self.state.preview || self.state.discord_user.is_none() {
                    return vec![];
                }
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::SoundCatalog,
                ))]
            }
            Action::SetJoinSound { server, sound } => {
                if self.state.preview || self.state.discord_user.is_none() {
                    return vec![];
                }
                // The sound's own server, from the sounds Settings offered
                // or the call's soundboard.
                let sound = match sound {
                    None => None,
                    Some(id) => {
                        let found = self
                            .state
                            .sound_catalog
                            .iter()
                            .chain(&self.state.voice.soundboard)
                            .flat_map(|groups| groups.iter())
                            .flat_map(|group| &group.sounds)
                            .find(|sound| sound.id == id);
                        let Some(found) = found else { return vec![] };
                        Some((id, found.guild.clone()))
                    }
                };
                // Shown at once; the settings Discord sends back confirm it.
                self.state.join_sounds.retain(|join| join.server != server);
                if let Some((id, guild)) = &sound {
                    self.state.join_sounds.push(JoinSound {
                        server: server.clone(),
                        sound: id.clone(),
                        guild: guild.clone(),
                    });
                }
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::SetJoinSound { server, sound },
                ))]
            }
            Action::Inactive { since, show_idle } => {
                // Discord keeps it through reconnecting, so it goes even
                // before Discord connects. On the sign-in screen nothing
                // runs to hear it.
                let signed_out = self.state.account.is_none() && !self.state.busy;
                if self.state.preview || signed_out {
                    return vec![];
                }
                let mut effects = self.feed_quiet_since(since);
                effects.push(Effect::Backend(Command::Discord(
                    DiscordCommand::Inactive { since, show_idle },
                )));
                effects
            }
            Action::ConfirmVoiceSwitch => self.confirm_voice_switch(),
            Action::CancelVoiceSwitch => {
                self.state.switch_voice = None;
                self.state.pending_watch = None;
                self.state.pending_camera = None;
                vec![]
            }
            Action::ShowVoicePerson { room, user } => self.show_voice_person(room, user),
            Action::DismissVoiceError => {
                self.state.voice.error = None;
                // Dismissed while Anti-Disconnect waits to join again, it
                // stops, and so does a join just asked for.
                if self.stop_rejoining() {
                    return self.voice_command_quietly(voice::Command::Leave);
                }
                vec![]
            }
            Action::ReplyPing(ping) => {
                self.state.reply_ping = ping;
                vec![]
            }
            Action::ToggleReplyPing { aside } => {
                if let Some(room) = self.state.composer_room(aside)
                    && let Some(Compose::Reply { ping, .. }) = self.state.compose.get_mut(&room)
                {
                    *ping = !*ping;
                }
                vec![]
            }
            Action::StripTracking(strip) => {
                self.state.strip_tracking = strip;
                vec![]
            }
            Action::GameBefore(kept) => {
                self.game_kept = kept;
                vec![]
            }
            Action::StatusWhilePlaying(status) => {
                self.state.status_while_playing = status;
                self.follow_game().into_iter().collect()
            }
            Action::HideNameplates(hide) => {
                self.state.hide_nameplates = hide;
                vec![]
            }
            Action::HideMessageLinks(hide) => self.hide_message_links(hide),
            Action::SpoofBadges(settings) => {
                self.state.badge_spoofer = settings;
                vec![]
            }
            Action::OpenProfileTab(tab) => self.open_profile_tab(tab),
            Action::LoadOwnProfile => self.load_own_profile(),
            Action::OpenWishlist => self.open_wishlist(),
            Action::OpenWardrobe => self.open_wardrobe(),
            Action::Wear { kind, sku } => self.wear(kind, sku),
            Action::ChooseCollectible(chosen) => self.choose_collectible(chosen),
            Action::OpenRecentAvatars => self.open_recent_avatars(),
            Action::ChooseRecentAvatar(id) => {
                self.choose_recent_avatar(&id);
                vec![]
            }
            Action::DeleteRecentAvatar(id) => self.delete_recent_avatar(id),
            Action::FindBoardGames(query) => self.find_board_games(&query),
            Action::MoveBoardGame { list, game, to } => self.move_board_game(list, &game, to),
            Action::EditBoard(edit) => {
                self.edit_board(edit);
                vec![]
            }
            Action::OpenBadges => self.open_badges(),
            Action::ArrangeBadges { order, hidden } => self.arrange_badges(order, hidden),
            Action::ChooseServerTag(server) => {
                self.choose_server_tag(server);
                vec![]
            }
            Action::ChooseNameStyle {
                font,
                effect,
                colours,
            } => {
                self.choose_name_style(font, effect, &colours);
                vec![]
            }
            Action::ChooseTypingStyle(style) => {
                self.choose_typing_style(style);
                vec![]
            }
            Action::SetCosmetics(cosmetics) => {
                self.state.cosmetics = cosmetics;
                vec![]
            }
            Action::WindowFocused(focused) => {
                let mut effects = self.window_focused(focused);
                effects.extend(self.linked_refocused(focused));
                effects.extend(self.age_check_returned(focused));
                effects.extend(self.draft_refocused(focused));
                effects.extend(self.mark_aside_read());
                effects.extend(self.refresh_profiles(profiles::REFRESH_ON_RETURN));
                effects
            }
            Action::ActivityCardsHidden(hidden) => self.set_activity_cards_hidden(hidden),
            Action::SkipCallPrompt(skip) => {
                self.state.skip_call_prompt = skip;
                vec![]
            }
            Action::SkipSwitchPrompt(skip) => {
                self.state.skip_switch_prompt = skip;
                vec![]
            }
            Action::AntiDisconnect(on) => {
                self.state.anti_disconnect = on;
                if !on {
                    self.state.rejoining = None;
                }
                vec![]
            }
            Action::ModUndo(input) => self.mod_undo_input(input),
            Action::JoinRush(joins) => {
                self.warn_of_rushes(joins);
                vec![]
            }
            Action::AutoUnmute(on) => {
                self.state.auto_unmute = on;
                self.unmuted_at = 0;
                self.unmute_seen = None;
                self.unmute_myself()
            }
            Action::ActivityButton {
                user,
                session,
                application,
                at,
            } => vec![Effect::Backend(Command::Discord(
                DiscordCommand::ActivityButton {
                    user,
                    session,
                    application,
                    at,
                },
            ))],
            Action::JoinGame(invite) => {
                vec![Effect::Backend(Command::Discord(DiscordCommand::JoinGame(
                    invite,
                )))]
            }
            Action::ListenAlong { user, message } => vec![Effect::Backend(Command::Discord(
                DiscordCommand::ListenAlong { user, message },
            ))],
            Action::InviteToListenAlong => match self.state.selected.clone() {
                Some(room) if self.can_invite_to_listen_along() => {
                    vec![Effect::Backend(Command::Discord(
                        DiscordCommand::InviteToListenAlong { room },
                    ))]
                }
                _ => vec![],
            },
            Action::AskToJoin {
                user,
                application,
                party,
            } => vec![Effect::Backend(Command::Discord(
                DiscordCommand::AskToJoin {
                    user,
                    application,
                    party,
                },
            ))],
            Action::AutoVoiceStatus(status) => {
                self.state.auto_voice_status = status.and_then(AutoVoiceStatus::tidy);
                self.status_seen = None;
                let mut effects = self.keep_voice_status();
                effects.extend(self.tell_henchmen_status());
                effects
            }
            Action::AntiGroupCall(on) => {
                self.state.anti_group_call = on;
                #[cfg(not(test))]
                crate::extras::set_anti_group_call(on);
                self.groups_left.clear();
                self.leave_group_calls()
            }
            Action::WaitForSpot(wait) => self.wait_for_spot(wait),
            Action::FollowVoice(user) => self.follow_voice(user),
            Action::MarkUser { user, on } => self.mark_user(&user, on),
            Action::VoiceAutomationsTick => self.voice_automations_tick(),
            Action::MoveServer {
                moved,
                before,
                into,
            } => {
                if self.state.preview || self.state.discord_user.is_none() {
                    return vec![];
                }
                // Discord knows a server and a folder by its own id.
                let discord_id = |id: String| {
                    id.strip_prefix(crate::discord::FOLDER_PREFIX)
                        .or_else(|| id.strip_prefix(crate::discord::PREFIX))
                        .map_or_else(|| id.clone(), str::to_owned)
                };
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::MoveServer {
                        moved: discord_id(moved),
                        before: before.map(discord_id),
                        into: into.map(discord_id),
                    },
                ))]
            }
            Action::SetServerFolder {
                folder,
                name,
                color,
            } => {
                if self.state.preview || self.state.discord_user.is_none() {
                    return vec![];
                }
                let Some(id) = folder.strip_prefix(crate::discord::FOLDER_PREFIX) else {
                    return vec![];
                };
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::SetFolder {
                        folder: id.to_owned(),
                        name,
                        color,
                    },
                ))]
            }
            Action::HideBlocked(hide) => {
                if self.state.hide_blocked == hide {
                    return vec![];
                }
                self.state.hide_blocked = hide;
                self.refilter_blocked();
                vec![]
            }
            Action::SetPictureFrom { item, index, kind } => {
                self.set_picture_from(item, index, kind)
            }
            Action::RefilterHidden => {
                self.refilter_blocked();
                vec![]
            }
            Action::RenderAgain => self.render_again(),
            Action::ShowHiddenChannels(shown) => {
                if self.state.show_hidden_channels == shown {
                    return vec![];
                }
                self.state.show_hidden_channels = shown;
                // Those it lists or leaves out aren't news.
                self.known_channels = None;
                self.list_discord()
            }
            Action::SyncDiscordReads(sync) => {
                self.state.sync_discord_reads = sync;
                vec![]
            }
            Action::ShowProfile { user, large } => self.show_profile(user, large),
            Action::ShowScannedProfile { guild, user } => self.show_scanned_profile(guild, user),
            Action::ShowDmProfile(id) => self.show_dm_profile(id),
            Action::PreviewServer(server) => self.preview_server(server),
            Action::OpenServerTag(server) => self.open_server_tag(server),
            Action::ShowFriendProfile { user, large } => self.show_friend_profile(user, large),
            Action::RetryProfile { panel } => self.retry_profile(panel),
            Action::EnlargeProfile => {
                if let Some(view) = self.state.profile.as_mut().filter(|view| !view.large) {
                    Arc::make_mut(view).large = true;
                }
                vec![]
            }
            Action::CloseProfile => {
                self.state.profile = None;
                vec![]
            }
            Action::ShowRole(role) => self.show_role(role),
            Action::CloseRole => {
                self.state.role = None;
                vec![]
            }
            Action::ShowPermissions(of) => self.show_permissions(of),
            Action::ClosePermissions => {
                self.state.permissions = None;
                vec![]
            }
            Action::OpenModView { place, user } => self.open_mod_view(place, user),
            Action::RetryModView => self.retry_mod_view(),
            Action::ModViewAuditLog => self.mod_view_audit_log(),
            Action::CloseModView => {
                self.state.mod_view = None;
                vec![]
            }
            Action::ShowBadgeDirectory(open) => self.open_badge_directory(open),
            Action::PickBadge(at) => {
                self.pick_badge(at);
                vec![]
            }
            Action::ViewOwnBadges(own) => self.view_own_badges(own),
            Action::CloseBadgeDirectory => {
                self.state.badges = None;
                vec![]
            }
            Action::AnswerRequest(accept) => self.answer_request(accept),
            Action::Voice(voice::Command::Join(id)) => self.dispatch(Action::RequestJoinVoice(id)),
            Action::LeaveCallByItself => self.leave_call_by_itself(),
            Action::Voice(command) => self.voice_command(command),
            Action::MuteQuietly(muted) => {
                let mut effects = self.voice_command(voice::Command::Mute(muted));
                effects.retain(|effect| !matches!(effect, Effect::Sound(_)));
                effects
            }
            Action::StreamPreview { room, user } => vec![Effect::Backend(Command::Discord(
                DiscordCommand::StreamPreview { room, user },
            ))],
            // Muted or deafened while it connected, it stays so: the
            // preference would undo what was just asked.
            Action::UnmuteOnJoin => match self.silenced_joining {
                (true, _) => vec![],
                (false, true) => self.voice_command_quietly(voice::Command::DeafenUnmuted),
                (false, false) => self.voice_command_quietly(voice::Command::Mute(false)),
            },
            Action::DeafenOnJoin { unmuted } => {
                self.voice_command_quietly(if unmuted && !self.silenced_joining.0 {
                    voice::Command::DeafenUnmuted
                } else {
                    voice::Command::Deafen(true)
                })
            }
        }
    }
}
