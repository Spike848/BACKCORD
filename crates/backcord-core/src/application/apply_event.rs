//! What each `Event` from the backend changes in the state.

use super::*;

impl Application {
    /// A person's dialog, or a change like one of its, was answered: with
    /// several picked, for `member`.
    fn person_saved(&mut self, member: Option<String>, result: Result<(), String>) -> Vec<Effect> {
        // The dialog's own answer: a note saved on a profile's card,
        // or a dialog closed since, answers the same way.
        if let Some(dialog) = self
            .state
            .person_dialog
            .as_mut()
            .filter(|dialog| dialog.saving)
        {
            // Several picked: the dialog waits for every answer,
            // and says why any failed.
            dialog.pending = dialog.pending.saturating_sub(1);
            match result {
                Ok(()) => dialog.done.extend(member),
                Err(error) => dialog.error = Some(error),
            }
            if dialog.pending == 0 {
                if dialog.error.is_none() {
                    // Members shows the change.
                    if !dialog.others.is_empty() {
                        self.state.picked.clear();
                    }
                    self.state.person_dialog = None;
                    return self.members_again();
                }
                dialog.saving = false;
            }
        } else if let Err(error) = result {
            // No dialog shows it, as Mod View's Reset Nickname.
            self.state.notice = Some(error);
        }
        vec![]
    }

    pub(super) fn apply_event(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::InteractionModal(modal) => self.open_interaction_modal(modal),
            Event::InteractionFailed { nonce, reason } => {
                self.interaction_answered(&nonce, Some(reason), false);
            }
            Event::InteractionSucceeded(nonce) => self.interaction_answered(&nonce, None, false),
            Event::InteractionSettled(nonce) => self.interaction_answered(&nonce, None, true),
            Event::AutoBump(status) => self.state.auto_bump = status,
            // Phase 1 of the bot commands: application/commands.rs.
            Event::InteractionCreated { .. }
            | Event::CommandIndex { .. }
            | Event::CommandIndexChanged { .. }
            | Event::AutocompleteChoices { .. } => return self.command_event(event),
            Event::Voice(state) => {
                if state.sharing.is_some() {
                    self.state.family.screen_shared();
                }
                let mut sounds = call_sounds(&self.state.voice, &state);
                // Do Not Disturb holds back Screen Share Alert, not the sounds.
                if self.state.do_not_disturb() {
                    sounds.retain(|effect| !matches!(effect, Effect::Notify(_)));
                }
                if self.state.voice.active() && !state.active() {
                    // The call's buffers, pictures and people went with it.
                    crate::memory::free_unused(CALL_SETTLES);
                }
                if crate::extras::voice_narrator() {
                    if !state.active() || self.state.voice.room != state.room {
                        crate::narrator::leave_call();
                    }
                    // Quieter while anyone in the call is speaking.
                    let talked_over = state
                        .participants
                        .iter()
                        .any(|person| person.speaking.now() && person.connected);
                    for sentence in calls::narration(&self.state.voice, &state) {
                        crate::narrator::say_of_call(sentence, talked_over);
                    }
                }
                // Voice Stats: the call this account is in, by room, and the
                // time with each other person in it; nothing while it's off.
                if !crate::voice_stats::idle() {
                    // Voice Stats: the call this account is in, by room.
                    let in_room = matches!(
                        state.phase,
                        voice::Phase::Connected | voice::Phase::Reconnecting
                    )
                    .then_some(())
                    .and(state.room.as_deref());
                    let room_name = in_room
                        .and_then(|room| self.state.rooms.iter().find(|known| known.id == room))
                        .map(|known| known.name.clone())
                        .unwrap_or_default();
                    crate::voice_stats::in_call(in_room.map(|room| (room, room_name.as_str())));
                    // And the time with each other person in it.
                    let with: Vec<(String, String)> = if in_room.is_some() {
                        state
                            .participants
                            .iter()
                            .filter(|person| !person.local && person.connected)
                            .map(|person| (person.person.clone(), person.user.clone()))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    crate::voice_stats::with_people(&with);
                }
                // A call that got connected and ended with an error, not
                // left: someone disconnected this account, or the connection
                // dropped. It leaves on its way out, so the error comes after
                // `Leaving`, not straight after `Connected`.
                if state.phase == voice::Phase::Connected {
                    self.voice_was_connected = true;
                    // The next call, not the one left saying a last thing.
                    if !matches!(
                        self.state.voice.phase,
                        voice::Phase::Connected | voice::Phase::Reconnecting
                    ) || self.state.voice.room != state.room
                    {
                        self.left_on_purpose = false;
                    }
                }
                let was_connected = self.voice_was_connected;
                if !state.active() {
                    self.voice_was_connected = false;
                }
                let dropped = (was_connected
                    && !self.left_on_purpose
                    && !state.active()
                    && state.error.is_some())
                .then(|| self.state.voice.room.clone())
                .flatten();
                // Someone moved the call to another channel, as a bot does
                // from one that makes rooms: its view goes along.
                if let (Some(from), Some(to)) = (&self.state.voice.room, &state.room)
                    && from != to
                    && self.state.voice.active()
                    && self.state.selected.as_ref() == Some(from)
                {
                    self.pending_open = Some(to.clone());
                }
                // The call a stream waited for failed to join, or was left.
                if let Some((room, _)) = &self.state.pending_watch
                    && self.state.voice.room.as_ref() == Some(room)
                    && state.room.as_ref() != Some(room)
                {
                    self.state.pending_watch = None;
                }
                // The same for a video call's camera.
                if let Some(room) = &self.state.pending_camera
                    && self.state.voice.room.as_ref() == Some(room)
                    && state.room.as_ref() != Some(room)
                {
                    self.state.pending_camera = None;
                }
                // What plays moves to the speakers just chosen.
                let plays = self.state.video.is_some() || self.state.voice_message.is_some();
                let speakers = (plays && self.state.voice.speaker != state.speaker)
                    .then(|| Effect::Backend(Command::PlayOn(state.speaker.clone())));
                let was_active = self.state.voice.active();
                self.state.voice = state;
                self.end_stage_asks();
                // BadgeFarmer's blank stream: forgotten as soon as it ends,
                // so a share started after it is never taken for it.
                self.blank_still_live();
                let mut effects = sounds;
                effects.extend(speakers);
                effects.extend(self.tell_invitation());
                effects.extend(self.watch_when_connected());
                effects.extend(self.film_when_connected());
                // Back in a call, or one left by hand: Anti-Disconnect is done.
                // No call before either, it's only news of something else, as
                // of a headset plugged in, and the wait goes on.
                if self.state.voice.phase == voice::Phase::Connected
                    || (was_active
                        && !self.state.voice.active()
                        && self.state.voice.error.is_none())
                {
                    self.state.rejoining = None;
                }
                // Ended while Exit Sounds' sound played: it was being left, so
                // it stays left, and the next call isn't left in its place.
                let was_leaving = !self.state.voice.active() && self.forget_exit_leave();
                if let Some(room) = dropped
                    && !was_leaving
                {
                    effects.extend(self.rejoin_voice(room));
                }
                // One the call kept Follow from joining.
                effects.extend(self.follow_into_voice());
                effects.extend(self.unmute_myself());
                effects.extend(self.keep_voice_status());
                effects.extend(self.leave_group_calls());
                effects.extend(self.voice_automations());
                return effects;
            }
            Event::Connected {
                user,
                trusted,
                storage,
            } => {
                self.state.account = Some(user);
                self.state.trusted = trusted;
                self.state.storage = Some(storage);
                self.state.busy = false;
                self.state.notice = self.state.notice_when_connected.take();
            }
            Event::Rooms(index) => {
                // Those that didn't change stay shared with the state's.
                chat::share_list(&mut self.matrix_rooms, index.rooms);
                chat::share_list(&mut self.matrix_servers, index.servers);
                let mut effects = self.show_lists();
                effects.extend(self.reopen_after_restart(Network::Matrix));
                return effects;
            }
            Event::Image {
                room,
                item,
                index,
                picture,
            } => {
                // The room it came from: the selected one, or the thread
                // beside it.
                let count = self
                    .state
                    .message(&item)
                    .map_or(0, |message| message.attachments.len());
                if self.state.room_of(&item) == Some(&room)
                    && let Some(viewer) = &mut self.state.viewer
                    && viewer.item == item
                {
                    viewer.keep(index, count, picture);
                }
            }
            Event::Picture { url, picture } => {
                self.keep_picture(url.clone(), picture);
                self.late_pictures.remove(&url);
                return self.release_notices(&url);
            }
            Event::Video(video) => {
                // A quest's plays on the Quests page, over any room.
                self.state.video = video.filter(|video| {
                    video.room == crate::quests::VIDEO_ROOM || self.state.shows_room(&video.room)
                });
                // A quest's video paused or ended: what played and isn't
                // yet told goes to Discord.
                if self.state.video.as_ref().is_some_and(|video| {
                    video.room == crate::quests::VIDEO_ROOM && (!video.playing || video.ended)
                }) {
                    return self.quest_video_paused();
                }
            }
            Event::VoiceMessage(playback) => {
                self.state.voice_message =
                    playback.filter(|playback| self.state.shows_room(&playback.room));
            }
            Event::Notify(notification) => {
                // Its author's picture is on its way: it waits for it.
                if notification
                    .avatar
                    .as_ref()
                    .is_some_and(|avatar| self.notice_pictures.contains(avatar))
                {
                    self.held_notices.push(notification);
                    return vec![];
                }
                return self.notify(notification);
            }
            Event::NotifyPicture(avatar) => return self.notice_picture(avatar),
            Event::NotifyDue(avatar) => {
                if self.notice_pictures.contains(&avatar)
                    && !self.state.pictures.contains_key(&avatar)
                {
                    self.late_pictures.insert(avatar.clone());
                }
                return self.release_notices(&avatar);
            }
            Event::AttachmentLink(url, to) => return vec![Effect::AttachmentLink(url, to)],
            Event::SendEnded {
                report,
                sent,
                unsure,
            } => self.scheduled_ended(report, sent, unsure),
            Event::Unsent(unsent) => self.state.unsent = unsent,
            // Do Not Disturb holds back a message that failed to send too.
            Event::SendFailed { room, body } => {
                // Sent to a room not on screen, as a reply from a
                // notification goes, no timeline shows it failed.
                if !self.state.shows_room(&room) {
                    self.state.notice = Some("Your message failed to send!".into());
                }
                if self.state.do_not_disturb() {
                    return vec![];
                }
                return vec![Effect::Notify(chat::Alert {
                    room,
                    title: "Your message failed to send!".into(),
                    body: chat::notification_text(&body),
                    picture: None,
                    call: false,
                    mention: false,
                    relationship: false,
                    friend: None,
                    event: false,
                    notice: Some(chat::OwnNotice::Unsent),
                    english_body: false,
                })];
            }
            Event::Typing { room, names, style } => {
                let mut pictures = Vec::new();
                match style.filter(|_| names.len() == 1) {
                    Some(style) => {
                        // Its custom emojis' pictures, for the typing line.
                        pictures = style
                            .shown_emojis()
                            .iter()
                            .filter_map(|emoji| match emoji {
                                chat::TypingEmoji::Custom { id, animated } => {
                                    crate::discord::custom_emoji_picture(id, *animated)
                                }
                                chat::TypingEmoji::Unicode(_) => None,
                            })
                            .collect();
                        self.state.typing_styles.insert(room.clone(), style);
                    }
                    None => {
                        self.state.typing_styles.remove(&room);
                    }
                }
                let pictures = self.wanted_pictures(pictures);
                // Typing Alerts: those watched who start typing notify.
                let started = crate::watch_alerts::started_typing(
                    self.state
                        .typing
                        .get(&room)
                        .map(Vec::as_slice)
                        .unwrap_or_default(),
                    &names,
                    &crate::watch_alerts::typing_alerts(),
                );
                let alerts: Vec<Effect> = if self.state.do_not_disturb() {
                    Vec::new()
                } else {
                    let place = self
                        .state
                        .rooms
                        .iter()
                        .find(|known| known.id == room)
                        .map_or_else(|| "a conversation".to_owned(), |known| known.name.clone());
                    started
                        .into_iter()
                        .map(|name| {
                            Effect::Notify(chat::Alert {
                                room: room.clone(),
                                title: "Typing Alerts".into(),
                                body: format!("{name} started typing in {place}"),
                                picture: None,
                                call: false,
                                mention: false,
                                relationship: false,
                                friend: None,
                                event: false,
                                notice: Some(chat::OwnNotice::Watched),
                                english_body: true,
                            })
                        })
                        .collect()
                };
                if names.is_empty() {
                    self.state.typing.remove(&room);
                } else {
                    self.state.typing.insert(room, names);
                }
                if !alerts.is_empty() || !pictures.is_empty() {
                    return alerts.into_iter().chain(pictures).collect();
                }
            }
            #[cfg(feature = "discord")]
            Event::Discord(snapshot) => {
                self.discord_real = Some(Arc::clone(&snapshot));
                let snapshot = self.viewed_as(snapshot);
                let awaited = self.awaited_events();
                let session = snapshot.session.clone();
                let mut effects = self.show_snapshot(snapshot);
                let now = std::time::Instant::now();
                self.state.asked_voice.said(&self.state.rooms, now);
                effects.extend(self.resume_wipe());
                effects.extend(self.resume_in_servers());
                // Bot Accounts: a bot has no friends page and, until it
                // opens one, no DMs: it lands on its first server.
                #[cfg(feature = "discord")]
                if crate::botlogin::active()
                    && self.state.navigation == Navigation::DirectMessages
                    && self.state.selected.is_none()
                    && !self.state.rooms.iter().any(|room| room.direct)
                    && let Some(server) = self.state.servers.first().map(|server| server.id.clone())
                {
                    effects.extend(self.navigate(Navigation::Server(server)));
                }
                effects.extend(self.started_events(&awaited));
                effects.extend(self.ask_bookmarks(session));
                effects.extend(self.load_scheduled());
                effects.extend(self.send_pending_voice());
                effects.extend(self.reopen_after_restart(Network::Discord));
                return effects;
            }
            Event::Timeline { room, messages }
                if self
                    .state
                    .aside
                    .as_ref()
                    .is_some_and(|aside| aside.room == room) =>
            {
                return self.aside_timeline(messages);
            }
            Event::Timeline { room, messages } => {
                // A window on its way replaces what showed before.
                if self.state.selected.as_ref() == Some(&room) && !self.focusing {
                    // A backend can drop its oldest messages, as Discord does
                    // after missing many; what came before them loads again.
                    if let Some(first) = self.state.messages.first()
                        && !messages.iter().any(|message| message.item == first.item)
                    {
                        self.state.history_start = false;
                    }
                    if !std::mem::replace(&mut self.state.room_ready, true) {
                        self.state.history_failed = false;
                    }
                    self.time_opening(&room, messages.len());
                    let before = self.state.messages.clone();
                    self.state.messages = self.without_blocked(Arc::new(messages));
                    let now = self.state.messages.clone();
                    self.end_deleted(&room, &before, &now);
                    drop((before, now));
                    self.follow_reply_chain();
                    self.show_sent_commands();
                    let mut effects = self.place_unread();
                    effects.extend(self.seek());
                    effects.extend(self.read_latest());
                    return effects;
                }
            }
            Event::RoomError { room, message } => {
                if self.state.selected.as_ref() == Some(&room)
                    || self
                        .state
                        .aside
                        .as_ref()
                        .is_some_and(|aside| aside.room == room)
                {
                    self.state.notice = Some(message);
                }
            }
            Event::Profile { room, user, result } => {
                return self.show_fetched_profile(room.as_deref(), user, result);
            }
            Event::ActivityFeed(entries) => return self.show_activity_feed(entries),
            Event::ActivityFeedDue => return self.activity_feed_due(),
            Event::ActivityButton(url) => self.state.activity_link = Some(url),
            Event::GameJoined { invite, result } => self.game_joined(&invite, result),
            Event::ListenedAlong { message, result } => {
                self.listened_along(message, result);
            }
            Event::ListenInviteFailed(error) => {
                self.state.notice = Some(format!("Couldn't invite to listen along: {error}"));
            }
            // Game Mentions: the window keeps the games it asked for.
            Event::Games { .. } => {}
            Event::DeveloperToolsDev { key, body } => {
                self.state.developer_tools_dev.insert(key, Some(body));
            }
            // One let go of meanwhile, as another account was linked, isn't
            // kept.
            Event::ChannelExtrasRead { key, body } => {
                if let Some(read) = self.state.channel_extras_reads.get_mut(&key) {
                    *read = Some(body);
                }
            }
            Event::HypesquadSet { house, error } => {
                self.state.notice = Some(match (error, house) {
                    (Some(error), _) => format!("Couldn't change your HypeSquad house: {error}"),
                    (None, Some(1)) => "You're now in HypeSquad Bravery.".to_owned(),
                    (None, Some(2)) => "You're now in HypeSquad Brilliance.".to_owned(),
                    (None, Some(_)) => "You're now in HypeSquad Balance.".to_owned(),
                    (None, None) => "You left HypeSquad.".to_owned(),
                });
            }
            Event::AskedToJoin(error) => {
                self.state.notice = Some(format!("Couldn't ask to join: {error}"));
            }
            Event::ActivityPeople { room, people } => self.show_activity_people(room, people),
            Event::KeptProfile { user, profile } => return self.show_kept_profile(user, profile),
            Event::ProfileChanged { user } => return self.profile_changed(&user),
            Event::ProfileColours {
                user,
                theme,
                accent,
            } => self.keep_colours(&user, theme, accent),
            Event::Wishlist { id, wishlist } => self.wishlist_loaded(&id, wishlist),
            Event::Wardrobe(wardrobe) => self.wardrobe_loaded(wardrobe),
            Event::WardrobeOwned(owned) => self.wardrobe_owned(owned),
            Event::WardrobeShop(shop) => self.wardrobe_shop(shop),
            Event::OwnBadges(badges) => self.own_badges_loaded(badges),
            Event::RecentAvatars(avatars) => self.recent_avatars_loaded(avatars),
            Event::RecentAvatarDeleted { id, result } => self.recent_avatar_deleted(&id, result),
            Event::BoardGames { query, games } => self.board_games_found(&query, games),
            Event::FriendSuggestions(people) => self.friend_suggestions_loaded(people),
            Event::FriendSuggested(person) => self.friend_suggested(person),
            Event::FriendSuggestionGone(user) => self.suggestion_gone(&user),
            Event::SuggestionAnswered { user, add, result } => {
                self.suggestion_answered(&user, add, result);
            }
            Event::Badges { user, result } => self.show_badges(user, result),
            Event::BadgesArranged(result) => return self.badges_arranged(result),
            Event::ExplorePage {
                source,
                result,
                saved,
            } => return self.explore_page(source, result, saved),
            Event::ExploreInvite { guild, result } => return self.explore_invite(guild, result),
            Event::Membership { server, result } => {
                return self.membership_loaded(server, result);
            }
            Event::MemberFormSent { server, result } => self.member_form_sent(server, result),
            Event::OnboardingAnswered { server, result } => {
                self.onboarding_answered(server, result);
            }
            Event::ApplicationWithdrawn { server, result } => {
                self.application_withdrawn(server, result);
            }
            Event::ServerGuide { server, result } => self.server_guide_loaded(server, result),
            Event::ServerBoosts { server, result } => {
                self.boosts_loaded(&server, result);
                #[cfg(feature = "discord")]
                return self.refresh_boosts();
            }
            Event::BoostsChanged(server) => return self.boosts_changed(server.as_deref()),
            Event::Worn { kind, result } => {
                self.shop_worn(kind, &result);
                return self.worn(kind, result);
            }
            Event::StreamPreview { user, url } => match url {
                Some(url) => {
                    self.state.stream_previews.insert(user, url);
                }
                None => {
                    self.state.stream_previews.remove(&user);
                }
            },
            Event::ProfileBoard { user, widgets } => self.profile_board_named(&user, widgets),
            Event::ProfileRecent { user, recent } => self.profile_recent_came(&user, recent),
            Event::BadgeLevels { user, badges } => self.show_badge_levels(&user, badges),
            Event::ProfileFrame { user, frame } => self.show_profile_frame(&user, &frame),
            Event::ProfileEffect(effect) => {
                // The few of the cards seen lately.
                let profile_effects = &mut self.state.profile_effects;
                profile_effects.retain(|kept| kept.sku != effect.sku);
                profile_effects.push(effect);
                if profile_effects.len() > 8 {
                    profile_effects.remove(0);
                }
            }
            Event::Members {
                room,
                readers,
                members,
            } => {
                // A list that came stays when a later check finds none came.
                let listed = members.is_err() && matches!(self.state.members, Some(Ok(_)));
                if self.state.selected.as_ref() == Some(&room) && !listed {
                    self.readers = readers;
                    self.state.members = Some(members.map(Arc::new));
                }
            }
            Event::People {
                query,
                discord,
                people,
            } => {
                if let Some(new_dm) = &mut self.state.new_dm
                    && new_dm.query.trim() == query.trim()
                {
                    if discord {
                        new_dm.discord = people;
                    } else {
                        new_dm.matrix = people;
                    }
                }
            }
            Event::DmStarted(Ok(room)) => {
                // Taken first: with the dialog open it used to stay set,
                // and a later DM opened as this one.
                // A call waiting keeps its DM's answer awaited, when one
                // started after it came first.
                let starting = std::mem::take(&mut self.starting_dm) || self.pending_call.is_some();
                if self.state.new_dm.is_some() || starting {
                    self.state.new_dm = None;
                    self.pending_open = Some(room);
                }
            }
            Event::ThreadOpened { room, result } => self.thread_opened(room, result),
            Event::Pins { room, result } => self.pins_came(room, result),
            Event::UnpinRefused { room, item } => self.unpin_refused(&room, &item),
            Event::GifCategories { provider, result } => self.gif_categories_came(provider, result),
            Event::Gifs {
                provider,
                query,
                result,
            } => self.gifs_came(provider, query, result),
            Event::GifSuggestions {
                provider,
                query,
                terms,
            } => self.gif_suggestions_came(provider, query, terms),
            Event::FavoriteGifs(result) => return self.favorite_gifs_came(result),
            Event::KeptFavoriteGifs(favorites) => self.kept_favorite_gifs_came(favorites),
            Event::PlacesUsed(result) => self.state.places_used.came(result),
            Event::CommandsUsed(result) => self.state.slash.used.came(result),
            Event::DiscordEmojis(emojis) => {
                let (known, now) = (&mut self.state.discord_emojis, crate::clock::now_ms());
                if let Some(favorites) = emojis.favorites {
                    known.favorites = favorites;
                    known.favorites_came = true;
                }
                if let Some(used) = emojis.used {
                    known.frequent = place_search::rank_emojis(used, now);
                }
                if let Some(reactions) = emojis.reactions {
                    known.reactions = place_search::rank_emojis(reactions, now);
                }
            }
            Event::GifPicture { url, picture } => self.gif_picture_came(url, picture),
            Event::StickerPacks(result) => return self.sticker_packs_came(result),
            Event::KeptStickerPacks(packs) => return self.kept_sticker_packs_came(packs),
            Event::StickerPicture { url, picture } => self.sticker_picture_came(url, picture),
            Event::StickerSent { room, result } => self.sticker_sent(room, result),
            Event::Reactors {
                item,
                key,
                after,
                limit,
                result,
                ..
            } => self.reactors_came(item, key, after, limit, result),
            Event::Threads {
                room,
                query,
                offset,
                result,
                starters,
            } => return self.threads_came(room, query, offset, result, starters),
            Event::Posts {
                room,
                posts,
                result,
            } => return self.posts_came(room, posts, result),
            Event::ForumTagsSaved { room, result } => self.forum_tags_saved(&room, result),
            Event::ThreadStarted { room, result } => return self.thread_started(room, result),
            Event::ForumPosted { room, result } => return self.forum_posted(room, result),
            Event::Found {
                place,
                query,
                sort,
                offset,
                result,
            } => self.found(place, query, sort, offset, result),
            Event::FoundKept {
                place,
                query,
                sort,
                total,
                hits,
                words,
                files,
            } => self.found_kept((place, query, sort), total, hits, words, files),
            Event::MediaWall {
                place,
                query,
                offset,
                result,
            } => self.media_wall_found(&place, &query, offset, result),
            Event::Topic { room, topic } => {
                if self.state.selected.as_ref() == Some(&room) {
                    self.state.topic = topic;
                }
            }
            Event::GroupChanged(result) => self.group_changed(result),
            Event::InviteMade { room, ask, result } => {
                let made = result.is_ok();
                self.group_link_made(&room, &result);
                self.invite_made(&room, ask, result);
                if made {
                    return self.invites_after(&room);
                }
            }
            Event::InviteSent { user, room, result } => self.invite_sent(&user, &room, result),
            Event::InviteResolved { code, result } => return self.invite_resolved(code, result),
            Event::LinkedMessage { id, result } => {
                let effects = self.chain_message(&id, &result);
                self.linked_message(&id, result);
                return effects;
            }
            Event::JoinCaptcha { code, page } => return self.join_captcha(code, page),
            Event::ServerJoined { code, result } => return self.server_joined(code, result),
            Event::OAuthResolved { query, result } => return self.oauth_resolved(query, result),
            Event::OAuthAuthorized { query, result } => {
                return self.oauth_authorized(query, result);
            }
            Event::Rpc(ask) => return self.rpc_ask(ask),
            Event::EventResolved { event, result } => return self.event_resolved(event, result),
            Event::EventInterestSet {
                event,
                interested,
                result,
            } => {
                self.events_interest_answered(&event, &result);
                return self.event_interest_set(event, interested, result);
            }
            Event::Events(answer) => return self.events_answered(answer),
            Event::NewServer(answer) => return self.new_server_answered(answer),
            Event::GiftResolved { code, result } => return self.gift_resolved(code, result),
            Event::GiftRedeemed { code, result } => return self.gift_redeemed(code, result),
            Event::ChannelLoaded { room, result } => self.channel_settings_loaded(&room, result),
            Event::VoiceRegions { server, regions } => self.voice_regions(&server, regions),
            Event::Published(result) => self.published(result),
            Event::FollowedAnnouncements(result) => self.followed_announcements(result),
            Event::ChannelSaved(result) => {
                if !self.channel_settings_saved(&result) {
                    self.channel_saved(result);
                }
            }
            Event::OverwritesChanged { room, result } => {
                self.rights_changed(&room, result.is_ok());
                self.overwrites_changed(room, result);
            }
            Event::OverwriteNames { room, members } => self.overwrite_names(room, members),
            Event::Removed { place, result } => self.removed(&place, result),
            Event::Left { place, result } => self.left(place, result),
            Event::GroupsLeft(result) => self.groups_left(result),
            Event::MassDone { done, failed } => self.mass_done(done, failed),
            Event::WipedDms(report) => self.wiped_dms(report),
            Event::CountedInServers(counts) => self.counted_in_servers(counts),
            Event::WipedServers(report) => self.wiped_servers(report),
            Event::PacedProgress {
                kind,
                done,
                failed,
                total,
                left,
            } => self.paced_progress(kind, done, failed, total, left),
            Event::PacedDone {
                kind,
                done,
                total,
                failures,
                stopped,
                jobs,
            } => {
                self.moves_joined(kind, jobs);
                if kind == chat::PacedKind::Members {
                    self.state.asked_voice.job_over();
                }
                self.paced_done(kind, done, total, &failures, stopped);
                if !self.paced_going() {
                    self.jobs_over();
                }
                return self.many_over(kind, done, total, &failures);
            }
            Event::ClosedFound {
                hits,
                missed,
                ended,
            } => self.closed_found(hits, missed, ended),
            Event::ExpressionsCopied { added, failed } => self.expressions_copied(added, failed),
            Event::GroupMemberChanged { room, user, result } => {
                self.group_member_changed(room, user, result);
            }
            Event::DeletedAll {
                place,
                deleted,
                ended,
                error,
            } => self.deleted_all(place, deleted, ended, error),
            Event::PurgedSent {
                deleted,
                skipped,
                ended,
                error,
            } => self.purged_sent(deleted, skipped, ended, error),
            Event::AutoPurged {
                room,
                mode,
                deleted,
                ended,
                newest,
                whole,
                error,
            } => self.auto_purged(
                &room,
                mode,
                crate::auto_purge::RunReport {
                    deleted,
                    ended,
                    newest,
                    whole,
                    error,
                },
            ),
            Event::ChatExported {
                room,
                messages,
                end,
            } => self.chat_exported(room, messages, end),
            Event::ServerDeleted { server, result } => {
                if result.is_err() {
                    self.forget_own_removal(&server);
                }
                self.server_deleted(server, result);
            }
            Event::ServerTransferred { server, result } => self.server_transferred(server, result),
            Event::ServerPincodeSent { server, result } => self.server_pincode_sent(server, result),
            Event::OwnProfile { server, result } => return self.own_profile_loaded(server, result),
            Event::ProfilePicture { kind, path, result } => {
                self.profile_picture_read(kind, path, result);
            }
            Event::ProfileSaved { server, result } => return self.profile_saved(server, result),
            Event::MfaRequired { id, methods } => return self.mfa_required(id, methods),
            Event::MfaFinished { id, result } => return self.mfa_finished(id, result),
            Event::MfaTexted { id, result } => self.mfa_texted(id, result),
            Event::Devices(result) => self.devices_listed(result),
            Event::DevicesLoggedOut { hashes, result } => self.devices_logged_out(hashes, result),
            Event::UsernameChecked { username, taken } => self.username_checked(username, taken),
            Event::AccountChanged(result) => return self.account_changed(result),
            Event::AgreementsAccepted(result) => self.agreements_accepted(result),
            Event::AccountInfo(result) => self.account_read(result),
            Event::Standing(result) => self.standing_read(result),
            Event::Data(answer) => self.data_answered(answer),
            Event::Report(answer) => self.report_answered(answer),
            Event::Linked(answer) => return self.linked_answered(answer),
            Event::Family(answer) => return self.family_answered(answer),
            Event::Inventory(answer) => return self.inventory_answered(answer),
            Event::Billing(answer) => return self.billing_answered(answer),
            Event::Shop(answer) => return self.shop_answered(answer),
            Event::AppDirectory(answer) => return self.directory_answered(answer),
            Event::AppPurchase(answer) => return self.app_purchase_answered(answer),
            Event::Quests(answer) => return self.quest_answered(answer),
            Event::BadgeFarm(answer) => return self.badge_farm_answered(answer),
            Event::Henchmen(answer) => return self.henchmen_answered(answer),
            Event::Identity(answer) => return self.identity_answered(answer),
            Event::StageChanged {
                room,
                change,
                result,
            } => self.stage_changed(&room, change, result),
            Event::ServerSettingsLoaded {
                server,
                section,
                result,
            } => return self.server_settings_loaded(server, section, result),
            Event::ServerPicture { kind, path, result } => {
                self.server_picture_read(kind, path, result);
            }
            Event::ServerSettingsChanged { server, settings } => {
                self.server_settings_changed(server.clone(), *settings);
                return self.welcome_stale(&server);
            }
            Event::ServerSettingsStale { server, section } => {
                return self.server_settings_stale(&server, section);
            }
            Event::ServerSettingsSaved { server, result } => {
                self.server_settings_saved(server, result);
            }
            Event::ServerRoleChanged { server, role } => {
                self.server_role_changed(server, Some(*role), None);
            }
            Event::ServerRoleDeleted { server, role } => {
                self.server_role_changed(server, None, Some(role));
            }
            Event::ServerSoundChanged { server, sound } => {
                self.server_sound_changed(&server, *sound);
            }
            Event::ServerSoundDeleted { server, sound } => {
                self.server_sound_deleted(&server, &sound);
            }
            Event::ServerSounds { server, sounds } => {
                self.server_sounds_listed(&server, sounds);
            }
            Event::ThreadDeleted { room } => self.thread_deleted(&room),
            Event::BansLoaded {
                server,
                searched,
                result,
            } => return self.bans_loaded(server, searched, result),
            Event::Unbanned {
                server,
                user,
                result,
            } => {
                if result.is_ok() {
                    self.ban_lifted(&server, &user);
                }
                self.unbanned(server, user, result);
            }
            Event::AutomodDone {
                server,
                did,
                result,
            } => self.automod_done(server, did, result),
            Event::AuditLogLoaded {
                server,
                query,
                result,
            } => {
                if self.board_asked(&server, &query) {
                    return self.board_audited(&server, &query, result);
                }
                self.audit_log_loaded(server, query, result);
            }
            Event::MembersFound {
                server,
                query,
                result,
            } => {
                if self.board_searched(&server, &query) {
                    return self.board_found(&server, result.map(|(found, _)| found));
                }
                return self.members_found(server, query, result);
            }
            Event::MembersIndexing { server, query } => self.members_indexing(server, query),
            Event::ModViewLoaded {
                server,
                user,
                member,
                messages,
            } => self.mod_view_loaded(server, user, member, messages),
            Event::MembersBulkDone {
                server,
                action,
                succeeded,
                failed,
                why,
            } => {
                self.bulk_changes_made(&server, &action, &failed);
                return self.members_bulk_done(server, action, succeeded, &failed, why);
            }
            Event::ChangesMade { went, failed } => {
                self.sent_away(&went);
                self.changes_made(&went, &failed);
                let now = std::time::Instant::now();
                self.state.asked_voice.answered(&went, &failed, now);
                self.state.asked_voice.said(&self.state.rooms, now);
                self.many_answered(&went, &failed);
            }
            Event::MembersListed {
                server,
                entries,
                result,
            } => {
                self.many_listed(&server, &entries, &result);
                self.members_listed(server, &entries, result);
            }
            Event::Pruned {
                server,
                days,
                roles,
                prune,
                result,
            } => return self.pruned(server, days, roles, prune, result),
            Event::InvitesLoaded { server, result } => self.invites_loaded(server, result),
            Event::WebhooksLoaded { server, result } => self.webhooks_loaded(server, result),
            Event::ServerAppsLoaded { server, result } => self.server_apps_loaded(server, result),
            Event::AppCommandsLoaded {
                server,
                app,
                result,
            } => self.app_commands_loaded(server, app, result),
            Event::ChannelInvitesLoaded { room, result } => {
                self.channel_invites_loaded(&room, result);
            }
            Event::ChannelWebhooksLoaded { room, result } => {
                self.channel_webhooks_loaded(&room, result);
            }
            Event::SoundsLoaded { server, result } => {
                self.call_sound_loaded(&server, &result);
                self.sounds_loaded(server, result);
            }
            Event::Made { place, made } => self.made(&place, *made),
            Event::ApplicationsLoaded {
                server,
                status,
                result,
            } => self.applications_loaded(server, status, result),
            Event::InsightsLoaded {
                server,
                tab,
                result,
            } => self.insights_loaded(&server, tab, result),
            Event::InviteRevoked {
                server,
                code,
                result,
            } => self.invite_revoked(server, code, result),
            Event::ServerPaused { server, result } => self.server_paused(server, result),
            Event::ServerPreview { server, result } => self.show_server_preview(server, result),
            Event::TagServer { server, result } => self.show_tag_server(server, result),
            Event::EmojisChanged {
                server,
                upload,
                result,
                emojis,
            } => return self.emojis_changed(server, upload, result, emojis),
            Event::StickersChanged {
                server,
                form,
                result,
                stickers,
            } => return self.stickers_changed(server, form, result, stickers),
            Event::ServerStickers { server, stickers } => self.server_stickers(server, stickers),
            Event::ServerBan {
                server,
                ban,
                banned,
            } => {
                if !banned {
                    self.ban_lifted(&server, &ban.user.id);
                }
                self.server_ban(server, *ban, banned);
            }
            Event::ApplicationChanged {
                server,
                id,
                status,
                request,
                created,
            } => self.application_changed(
                &server,
                &id,
                status,
                request.map(|request| *request),
                created,
            ),
            Event::MemberLeft { server, user } => {
                self.member_left(&server, &user);
                self.member_came(&server, user, None, None);
            }
            Event::MemberJoined {
                server,
                user,
                name,
                joined,
            } => self.member_came(&server, user, Some(name), Some(joined)),
            Event::Moderated { server, log } => self.board_entry(&server, *log),
            Event::RoomsMade {
                server,
                done,
                failed,
                ended,
            } => self.rooms_made(&server, done, failed, ended),
            Event::ServerBackupDone {
                server,
                work,
                result,
            } => self.backup_done(&server, work, result),
            Event::RoleHolders {
                server,
                role,
                result,
                count,
            } => return self.role_holders(server, role, result, count),
            Event::RoleChecked {
                server,
                ask,
                result,
            } => self.roles_checked(&server, &ask, result),
            Event::RoleMembersRefused {
                server,
                role,
                members,
                added,
                why,
            } => self.role_members_refused(&server, &role, &members, added, why),
            Event::RoleLinks {
                server,
                role,
                result,
            } => self.role_links(server, role, result),
            Event::RoleCandidates {
                server,
                query,
                members,
            } => {
                if !self.access_candidates(&server, &query, &members)
                    && !self.overwrite_candidates(&server, &query, &members)
                    && !self.command_candidates(&server, &query, &members)
                {
                    self.role_candidates(server, query, members);
                }
            }
            Event::RoleFindFailed { server, query, why } => {
                if !self.overwrite_find_failed(&server, &query, &why) {
                    self.role_find_failed(&server, &query, why);
                }
            }
            Event::RoleSearched {
                server,
                role,
                query,
                result,
            } => self.role_searched(&server, &role, query, result),
            Event::FriendAdded(outcome) => {
                if let Some(dialog) = &mut self.state.add_friend {
                    dialog.sending = false;
                    dialog.outcome = Some(outcome);
                }
            }
            Event::DiscordUnlinked => {
                let effects = self.forget_discord();
                // Without Matrix, Discord's account is all there was: the
                // window starts over at the sign-in, which keeps why it
                // shows and the accounts it offers.
                if !cfg!(feature = "matrix") && !self.state.preview {
                    let link = self.state.discord_link.take();
                    let saved = std::mem::take(&mut self.state.saved_accounts);
                    let signed_out = std::mem::take(&mut self.state.signed_out_accounts);
                    self.reset();
                    self.state.discord_link = link;
                    self.state.saved_accounts = saved;
                    self.state.signed_out_accounts = signed_out;
                }
                return effects;
            }
            Event::SignedOutAccounts(accounts) => self.state.signed_out_accounts = accounts,
            Event::SavedAccounts(accounts) => {
                self.state.saved_accounts = accounts;
                // Summon Henchmen and its "react with all" waited for them.
                let mut effects = self.henchmen_react();
                if self.state.henchmen.pending {
                    effects.extend(self.summon_henchmen());
                }
                return effects;
            }
            Event::AccountSwitched { restart, failed } => {
                self.reset();
                if restart {
                    let effects = self.start(chat::Start::Restore);
                    // Said once the account is back, in place of
                    // "Connecting...".
                    self.state.notice_when_connected = failed;
                    return effects;
                }
                self.state.notice = failed;
            }
            Event::ForYou(result) => self.for_you_came(result),
            Event::Peeked { room, result } => self.peeked(&room, result),
            Event::InboxRoom { room, messages } => self.inbox_room_came(&room, messages),
            event @ (Event::Bookmarks(_)
            | Event::Bookmarked { .. }
            | Event::SavedMessage { .. }) => {
                return self.bookmarks_event(event);
            }
            Event::Inbox {
                mentions,
                filter,
                result,
            } => {
                if self.state.inbox.mentions == mentions
                    && (!mentions || self.state.inbox.filter == filter)
                {
                    self.state.inbox.loading = false;
                    match result {
                        Ok(mut messages) => {
                            if mentions {
                                let dismissed = &self.state.inbox.dismissed;
                                messages.retain(|message| !dismissed.contains(&message.id));
                            }
                            self.state.inbox.messages = messages;
                            self.state.inbox.error = None;
                        }
                        Err(error) => self.state.inbox.error = Some(error),
                    }
                }
            }
            Event::Note { user, result } => {
                self.note_came(&user, result.as_deref().ok());
                if let Some(dialog) = self
                    .state
                    .person_dialog
                    .as_mut()
                    .filter(|dialog| dialog.user == user && dialog.ask == PersonAsk::Note)
                {
                    match result {
                        Ok(note) => {
                            // Why it didn't come before, if it didn't.
                            if dialog.text.is_none() {
                                dialog.error = None;
                            }
                            dialog.text = Some(note);
                        }
                        // No text: saving over a note not seen would
                        // erase it.
                        Err(error) if dialog.text.is_none() => {
                            dialog.error = Some(format!("Couldn't load your note: {error}"));
                        }
                        // The dialog has it; a profile's asking failed.
                        Err(_) => {}
                    }
                }
            }
            Event::PersonSaved(result) => return self.person_saved(None, result),
            Event::MemberSaved { user, result } => return self.person_saved(Some(user), result),
            // Status Cycler, the lyrics and the like set it too: only the
            // dialog's own save closes it, not one still being written in.
            Event::CustomStatusSet(chat::StatusFrom::Dialog, Ok(())) => {
                self.state.status_editor.take_if(|editor| editor.saving);
            }
            Event::StatusSet(result) => {
                if let Err(error) = result {
                    self.state.notice = Some(format!("Couldn't change your status: {error}"));
                }
            }
            Event::SoundboardVolumeSet(Err(error)) => {
                self.settings_refused();
                self.state.notice = Some(format!("Couldn't change the soundboard volume: {error}"));
            }
            Event::JoinSoundSet(Err(error)) => {
                self.settings_refused();
                self.state.notice = Some(format!("Couldn't change your entrance sound: {error}"));
            }
            Event::SoundSaved { name, result } => {
                self.state.notice = Some(match result {
                    Ok(()) => format!("Saved {name}."),
                    Err(error) => format!("Couldn't download {name}: {error}"),
                });
            }
            Event::StreamPreviewsSet(Err(error)) => {
                self.settings_refused();
                self.state.notice = Some(format!(
                    "Couldn't change whether your stream previews show: {error}"
                ));
            }
            Event::ClipsVoiceSet(Err(error)) => {
                self.settings_refused();
                self.state.notice = Some(format!(
                    "Couldn't change whether your voice can be in Clips: {error}"
                ));
            }
            Event::SoundboardVolumeSet(Ok(()))
            | Event::ClipsVoiceSet(Ok(()))
            | Event::JoinSoundSet(Ok(()))
            | Event::StreamPreviewsSet(Ok(())) => {}
            Event::SoundCatalog(result) => match result {
                Ok(groups) => {
                    // The sounds' custom emoji, for the chooser.
                    let pictures = groups
                        .iter()
                        .flat_map(|group| &group.sounds)
                        .filter_map(|sound| sound.picture.clone())
                        .collect();
                    self.state.sound_catalog = Some(groups);
                    return self.load_pictures(pictures);
                }
                Err(error) => {
                    self.state.notice =
                        Some(format!("Couldn't list the soundboard's sounds: {error}"));
                }
            },
            Event::PrivacySet(result) => {
                if let Err(error) = result {
                    self.privacy_refused();
                    self.state.notice =
                        Some(format!("Couldn't change your privacy settings: {error}"));
                }
            }
            Event::ShowGameSet { shown, result } => {
                if let Err(error) = result {
                    // The one refused goes back, not a later one still on
                    // its way.
                    self.state.discord_show_game = !shown;
                    self.state.notice = Some(format!(
                        "Couldn't change sharing the game you play: {error}"
                    ));
                }
            }
            Event::CustomStatusSet(chat::StatusFrom::Dialog, Err(error)) => {
                if let Some(editor) = &mut self.state.status_editor
                    && editor.saving
                {
                    editor.saving = false;
                    editor.error = Some(error);
                }
            }
            // No dialog shows it.
            Event::CustomStatusSet(chat::StatusFrom::Mode, Err(error)) => {
                self.state.notice = Some(format!("Couldn't change your status: {error}"));
            }
            Event::CustomStatusSet(..) => {}
            Event::DmStarted(Err(error)) => {
                if let Some(new_dm) = &mut self.state.new_dm {
                    new_dm.starting = false;
                    new_dm.error = Some(error);
                } else if std::mem::take(&mut self.starting_dm) || self.pending_call.is_some() {
                    self.pending_call = None;
                    self.drop_pending_message();
                    self.state.notice = Some(error);
                }
            }
            Event::RoleMembers {
                room,
                role,
                name,
                color,
                members,
            } => {
                if self.state.selected.as_ref() == Some(&room)
                    && let Some(view) = self.state.role.as_mut().filter(|view| view.id == role)
                {
                    view.name = name;
                    view.color = color;
                    view.members = Some(members);
                }
            }
            Event::MentionGroups { room, groups } => {
                if self.state.selected.as_ref() == Some(&room) {
                    self.state.mention_groups = groups;
                }
            }
            Event::SwitcherPeople { query, people } => self.switcher_people_came(&query, people),
            Event::MemberMatches {
                room,
                query,
                members,
            } => {
                self.select_member_matches(&room, &query, &members);
                if self.state.selected.as_ref() == Some(&room) {
                    for member in members {
                        if !self
                            .state
                            .found_members
                            .iter()
                            .any(|known| known.id == member.id)
                        {
                            self.state.found_members.push(member);
                        }
                    }
                }
            }
            Event::HistoryLoaded {
                room,
                direction,
                history,
            } => {
                if self
                    .state
                    .aside
                    .as_ref()
                    .is_some_and(|aside| aside.room == room)
                {
                    self.aside_history(direction, history);
                } else if self.state.selected.as_ref() == Some(&room) {
                    return self.history_loaded(direction, history);
                }
            }
            // Undo Send's, which left the composer when it was held.
            Event::SendResult { room, result, .. } if self.sendguard.awaits(&room) => {
                return self.sendguard_result(&room, result.err().map(Into::into));
            }
            // A part of a long message sent, with more to come.
            Event::SendResult { result: Ok(()), .. } if self.sent_parts > 1 => {
                self.sent_parts -= 1;
            }
            Event::SendResult { room, body, result } => {
                self.sent_parts = 0;
                // A scheduled message then waits for Discord's own answer.
                self.scheduled_result(&room, result.is_ok());
                if self.state.sending.as_ref() == Some(&room) {
                    self.state.sending = None;
                }
                let sent = self.sent_draft.take().unwrap_or(body);
                let files = std::mem::take(&mut self.sent_files);
                let silent_edit = std::mem::take(&mut self.silent_edit_sent);
                match result {
                    Ok(()) => {
                        if silent_edit {
                            self.state.edit.take_if(|edit| edit.silent);
                        }
                        let mut cleared = false;
                        if self.state.drafts.get(&room) == Some(&sent) {
                            self.state.drafts.remove(&room);
                            cleared = !sent.is_empty();
                        }
                        if let Some(staged) = self.state.staged.get_mut(&room) {
                            staged.retain(|file| !files.contains(&file.path));
                        }
                        self.sent_reply = None;
                        self.state.notice = None;
                        // Nor is it kept for the next start.
                        if cleared {
                            return vec![Effect::Backend(Command::SaveDraft {
                                room,
                                body: String::new(),
                            })];
                        }
                    }
                    Err(error) => {
                        #[cfg(feature = "discord")]
                        crate::extras::disarm_timed(&room);
                        // Not sent: the reply comes back, to try again,
                        // unless another was chosen since.
                        if let Some((replied, compose)) = self.sent_reply.take()
                            && replied == room
                            && !self.state.compose.contains_key(&room)
                        {
                            self.state.compose.insert(room, compose);
                        }
                        self.state.notice = Some(error.into());
                    }
                }
            }
            Event::EditResult { room, item, result } => {
                // A scheduled message Message Burst joined to it.
                let unsure = result
                    .as_ref()
                    .is_err_and(|why| crate::chat::may_have_gone(why));
                self.scheduled_edited(&room, &item, result.is_ok(), unsure);
                let sent = self.state.edit_answered(&room, &item);
                match result {
                    Ok(()) => {
                        if let Some(Saving { edit: sent, .. }) = sent {
                            self.state.edit_saved(sent);
                        }
                        self.state.notice = None;
                    }
                    Err(error) => {
                        self.state.notice = Some(error);
                        return self.edit_refused(sent);
                    }
                }
            }
            Event::Forwarded { room, result } => self.forwarded(room, result),
            Event::UsedOptions { item, result } => self.used_options_came(item, result),
            Event::PollPosted { room, result } => self.poll_posted(room, result),
            Event::Draft { room, body } => {
                // Text typed since opening the room wins over the saved draft.
                // What Undo Send holds is in the saved one too.
                if self.state.drafts.get(&room).is_none_or(String::is_empty)
                    && !self.state.compose.contains_key(&room)
                    && !self.sendguard_holds(&room)
                {
                    let here = self.state.shows_room(&room);
                    self.state.drafts.insert(room.clone(), body);
                    // The quick switcher lists it under Drafts.
                    if self.state.switcher.is_some() {
                        self.state.switcher_found += 1;
                    }
                    if here {
                        return self.slash_again(&room);
                    }
                }
            }
            Event::Unfinished { room, what, gone } => self.unfinished_back(room, *what, gone),
            Event::FilesKeyCame => return self.files_key_came(),
            #[cfg(feature = "discord")]
            Event::KeptBookmarks { number, kept } => {
                return self.private_bookmarks_came(number, kept);
            }
            #[cfg(feature = "discord")]
            Event::KeptShelf { number, kept } => return self.shelf_came(number, kept),
            #[cfg(feature = "discord")]
            Event::KeptScheduled { number, kept } => self.scheduled_read(number, kept),
            #[cfg(feature = "discord")]
            Event::KeptToDo { number, kept } => return self.kept_to_do_came(number, kept),
            Event::DraftElsewhere { room, was, body } => {
                self.draft_elsewhere(room, &was, body);
            }
            Event::Saved { room, name, result } => {
                // Fast PFP: the picture came; the profile editor opens with it.
                if let Some((_, path, came)) = &mut self.fast_picture
                    && path
                        .file_name()
                        .is_some_and(|file| file.to_string_lossy() == name)
                {
                    if result.is_err() {
                        self.fast_picture = None;
                        self.state.notice =
                            Some("Could not download the picture from Discord.".into());
                        return vec![];
                    }
                    *came = true;
                    return self.edit_profile();
                }
                if self.state.selected.as_ref() == Some(&room) {
                    match result {
                        // Another file asked for along with it failed, and
                        // the notice still says so.
                        Ok(())
                            if self.save_error.is_some()
                                && self.save_error == self.state.notice => {}
                        Ok(()) => self.state.notice = Some(format!("Saved {name}.")),
                        Err(error) => {
                            self.save_error = Some(error.to_owned());
                            self.state.notice = Some(error.to_owned());
                        }
                    }
                }
            }
            // Asked for just now, from the conversation or the thread beside it.
            Event::FilePreview { item, index, text } => {
                let key = file_preview_key(&item, index);
                // One hidden, or of a room left, while it loaded stays so.
                if let Some(preview) = self.state.file_previews.get_mut(&key) {
                    *preview = match text {
                        Ok((text, cut)) => FilePreview::Shown(text.into(), cut),
                        Err(why) => FilePreview::Failed(why),
                    };
                }
            }
            Event::FilePages { item, index, pages } => {
                let key = file_preview_key(&item, index);
                if let Some(preview) = self.state.file_previews.get_mut(&key) {
                    *preview = match pages {
                        Ok((pages, total)) => FilePreview::Pages(pages, total),
                        Err(why) => FilePreview::Failed(why),
                    };
                }
            }
            Event::Copied(picture) => match picture {
                Ok(picture) => return vec![Effect::CopyPicture(picture)],
                Err(error) => self.state.notice = Some(error.into()),
            },
            Event::Trust { trusted, error } => {
                self.state.busy = false;
                self.state.trusted = trusted;
                self.state.notice = error.map(str::to_owned).or_else(|| {
                    (!trusted).then(|| "This device is still unverified. Verify it in another client or enter your recovery key.".into())
                });
            }
            Event::Sync(online) => self.state.online = online,
            Event::Error(error) => {
                self.state.busy = false;
                self.state.sign_out_deletes = false;
                self.state.notice = Some(error);
                self.sign_in_usable();
            }
            Event::Restarting(why) => return self.restarting(why),
            Event::LoggedOut => self.reset(),
        }
        vec![]
    }
}
