//! What the window reads from `AppState`: rooms, people, drafts and what
//! this account may do.

use super::*;

/// Someone a message may mention, as the lists hold them.
struct Mentionable<'a> {
    /// Their id on their network.
    id: &'a str,
    name: &'a str,
    username: Option<&'a str>,
    avatar: Option<&'a str>,
    color: Option<u32>,
    on_discord: bool,
}

impl Mentionable<'_> {
    fn candidate(&self) -> Candidate {
        let id = self.id;
        Candidate {
            name: self.name.to_owned(),
            username: self.username.map(str::to_owned),
            mention: if self.on_discord {
                format!("<@{id}>")
            } else {
                let name = self.name.replace(['[', ']'], "");
                format!("[{name}](https://matrix.to/#/{id})")
            },
            avatar: self.avatar.map(str::to_owned),
            color: self.color,
            group: false,
            channel: false,
            voice: false,
        }
    }
}

/// A role, a group such as @everyone, or a channel, as a message may mention
/// it.
fn group_candidate(group: &MentionGroup) -> Candidate {
    Candidate {
        name: group.name.clone(),
        username: None,
        mention: group.mention.clone(),
        avatar: None,
        color: group.color,
        group: true,
        channel: group.channel,
        voice: group.voice,
    }
}

impl AppState {
    /// Whether a Discord account may be linked now: not in the preview,
    /// none linked yet, and Discord built in.
    pub fn may_link_discord(&self) -> bool {
        !self.preview && !self.discord_linked && cfg!(feature = "discord")
    }

    /// The Discord server call this account is connected to, as its server
    /// and channel ids.
    pub fn connected_server_call(&self) -> Option<(String, String)> {
        server_call(&self.voice)
    }

    /// The profile editor, to change: counted in
    /// [`Self::profile_editor_changes`].
    pub fn edited_profile(&mut self) -> Option<&mut ProfileEditor> {
        let editor = self.profile_editor.as_mut()?;
        self.profile_editor_changes = self.profile_editor_changes.wrapping_add(1);
        Some(editor)
    }

    pub fn profile_editor_changed(&mut self) {
        self.profile_editor_changes = self.profile_editor_changes.wrapping_add(1);
    }

    /// One of the people lists changed (see [`Self::people_changes`]).
    pub fn people_changed(&mut self) {
        self.friends_moved();
        self.people_set_changes = self.people_set_changes.wrapping_add(1);
    }

    /// Only what friends are up to changed: their presence or activities.
    pub fn friends_moved(&mut self) {
        self.people_changes = self.people_changes.wrapping_add(1);
    }

    /// The Discord account's status is Do Not Disturb, `dnd`, which silences
    /// its notifications and ringing.
    pub fn do_not_disturb(&self) -> bool {
        self.discord_presence.as_deref() == Some("dnd")
    }

    /// What comes into the selected room's messages from now on is new,
    /// rather than the rest of what was there as it opened. Matrix keeps no
    /// page to show before its own.
    pub fn follows_newest(&self) -> bool {
        self.preview
            || self.newest_loaded
            || self.room_ready
                && self
                    .selected_room()
                    .is_some_and(|room| room.network != Network::Discord)
    }

    pub fn selected_room(&self) -> Option<&ChatRoom> {
        use std::sync::atomic::Ordering::Relaxed;
        let selected = self.selected.as_ref()?;
        let hint = self.selected_at.load(Relaxed);
        if let Some(room) = self.rooms.get(hint)
            && room.id == *selected
        {
            return Some(room);
        }
        let (index, room) = self
            .rooms
            .iter()
            .enumerate()
            .find(|(_, room)| room.id == *selected)?;
        self.selected_at.store(index, Relaxed);
        Some(room)
    }

    /// The room `id`, looked for first where it last was, and used from there
    /// only when it's still that one.
    pub fn room(&self, id: &str) -> Option<&Arc<ChatRoom>> {
        let mut at = self
            .rooms_at
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(room) = at.rooms.get(id).and_then(|at| self.rooms.get(*at))
            && room.id == id
        {
            return Some(room);
        }
        let index = self.rooms.iter().position(|room| room.id == id)?;
        if at.rooms.len() >= ROOMS_AT {
            at.rooms.clear();
        }
        at.rooms.insert(id.to_owned(), index);
        self.rooms.get(index)
    }

    /// Forgets what `at` has of another list than the one there is, or too
    /// much of.
    fn renew(&self, at: &mut RoomsAt) {
        let of = (
            self.list_changes,
            self.rooms.as_ptr().addr(),
            self.rooms.len(),
        );
        if at.of != of || at.people.len() >= ROOMS_AT || at.none.len() >= ROOMS_AT {
            at.people.clear();
            at.none.clear();
            at.ringing = None;
            at.of = of;
        }
    }

    /// The rooms whose call rings this account, looked for once in each list:
    /// every view and every event ask, and there can be thousands.
    pub fn incoming_calls(&self) -> impl Iterator<Item = &Arc<ChatRoom>> {
        let mut at = self
            .rooms_at
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.renew(&mut at);
        let ringing = at.ringing.get_or_insert_with(|| {
            let rooms = self.rooms.iter().enumerate();
            rooms
                .filter(|(_, room)| room.incoming)
                .map(|(index, _)| index)
                .collect()
        });
        ringing
            .clone()
            .into_iter()
            .filter_map(|index| self.rooms.get(index))
            .filter(|room| room.incoming)
    }

    /// Whether `id` names a room, which is kept too while the list stays as
    /// it is.
    pub(crate) fn has_room(&self, id: &str) -> bool {
        {
            let mut at = self
                .rooms_at
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            self.renew(&mut at);
            if at.none.contains(id) {
                return false;
            }
        }
        let has = self.room(id).is_some();
        if !has {
            self.rooms_at
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .none
                .insert(id.to_owned());
        }
        has
    }

    /// The DM with `person`, by their id. That there's none is kept too, while
    /// the list stays as it is: most people of a call have none.
    pub fn dm_room(&self, person: &str) -> Option<&Arc<ChatRoom>> {
        let mut at = self
            .rooms_at
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.renew(&mut at);
        let is = |room: &&Arc<ChatRoom>| room.person.as_deref() == Some(person);
        match at.people.get(person) {
            Some(None) => return None,
            Some(Some(index)) => {
                if let Some(room) = self.rooms.get(*index).filter(is) {
                    return Some(room);
                }
            }
            None => {}
        }
        let index = self.rooms.iter().position(|room| is(&room));
        at.people.insert(person.to_owned(), index);
        index.and_then(|index| self.rooms.get(index))
    }

    /// How many members the selected room's member list counts, and how
    /// many of them are online when that's known: a Discord channel's as
    /// Discord counts them, else those in the list, online being those
    /// whose presence isn't offline.
    pub fn member_counts(&self) -> Option<(u64, Option<u64>)> {
        let room = self.selected_room()?;
        if room.network == Network::Discord && !room.direct {
            return (room.members > 0).then_some((room.members, room.online));
        }
        let members = self.members.as_ref()?.as_ref().ok()?;
        let known = members.iter().any(|member| member.presence.is_some());
        let online = members
            .iter()
            .filter(|member| {
                member
                    .presence
                    .is_some_and(|presence| presence != crate::chat::Presence::Offline)
            })
            .count() as u64;
        Some((members.len() as u64, known.then_some(online)))
    }

    /// Whether BACKCORD can show the place one of Discord's links names, as
    /// the action it maps to would; the browser opens the rest, such as a
    /// server the account isn't in, or any link while Discord is offline.
    #[cfg(feature = "discord")]
    pub fn opens_discord_route(&self, route: &discord::DiscordRoute) -> bool {
        use discord::DiscordRoute;
        let server = |guild: &str| {
            let id = discord::server_id(guild);
            self.servers.iter().any(|server| server.id == id)
        };
        match route {
            DiscordRoute::Invite { .. } => self.discord_online || self.preview,
            DiscordRoute::Authorize { .. } => self.discord_online || self.preview,
            // The event is looked up before it shows.
            DiscordRoute::Event { guild, .. } => {
                (self.discord_online || self.preview) && server(guild)
            }
            DiscordRoute::Quest { .. } => {
                (self.discord_online || self.preview) && !crate::extras::quests_off()
            }
            DiscordRoute::Gift { .. } => self.discord_online || self.preview,
            DiscordRoute::Template { .. } => self.discord_online || self.preview,
            DiscordRoute::DirectMessages => self.discord_linked,
            DiscordRoute::Server { guild } => server(guild),
            DiscordRoute::Channel { guild, channel }
            | DiscordRoute::Message { guild, channel, .. } => {
                let room = discord::room_id(guild, channel);
                self.rooms.iter().any(|known| known.id == room)
                    // One not listed may be a thread, which opening asks for.
                    || (self.discord_online
                        && !self.preview
                        && guild != discord::DM_GUILD
                        && server(guild))
            }
            DiscordRoute::User { user } => {
                self.discord_online
                    || self.friends.iter().any(|friend| &friend.id == user)
                    || (self.selected_room().is_some() && self.person(user).is_some())
            }
        }
    }

    /// What the open room's composer holds: its draft, or, with a command
    /// being written there, the text of the option it writes.
    pub fn draft(&self) -> &str {
        let room = self.selected.as_deref();
        room.map_or("", |room| self.composer_text(room))
    }

    /// [`Self::draft`] for the composer of `room`, the open one or the one
    /// beside.
    pub fn composer_text(&self, room: &str) -> &str {
        match self.command_draft_in(room) {
            Some(command) => command.typed(),
            None => self.draft_in(room),
        }
    }

    /// The draft of the room with this id, such as the thread beside's:
    /// always a message's, never a command's option.
    pub fn draft_in(&self, room: &str) -> &str {
        self.drafts.get(room).map_or("", String::as_str)
    }

    /// The files waiting in the composer of the room with this id.
    pub fn staged_in(&self, room: &str) -> &[chat::Staged] {
        self.staged.get(room).map_or(&[], Vec::as_slice)
    }

    /// The files waiting in the selected room's composer.
    pub fn staged(&self) -> &[chat::Staged] {
        self.selected
            .as_ref()
            .and_then(|id| self.staged.get(id))
            .map_or(&[], Vec::as_slice)
    }

    /// The message being edited, in the selected room or the thread beside.
    pub fn edit(&self) -> Option<&Editing> {
        self.edit.as_ref()
    }

    pub fn compose(&self) -> Option<&Compose> {
        self.selected.as_ref().and_then(|id| self.compose.get(id))
    }

    /// A message the selected room or the thread beside it shows.
    pub fn message(&self, item: &str) -> Option<&ChatMessage> {
        self.messages
            .iter()
            .chain(self.aside.iter().flat_map(|aside| aside.messages.iter()))
            .find(|message| message.item == item)
            .map(Arc::as_ref)
    }

    /// A sent Discord message's link, as Copy Message Link copies it, and
    /// its id, as Copy Message ID does; none for any other message.
    pub fn message_link(&self, item: &str) -> Option<(String, String)> {
        let room = self.room_of(item)?;
        let id = discord::item_order(item)?;
        if Network::of(room) != Network::Discord
            || self.message(item)?.delivery != chat::Delivery::Sent
        {
            return None;
        }
        Some((format!("{}/{id}", network_link(room)), id.to_string()))
    }

    /// Whether this account's devices can write to the selected room.
    pub fn can_write(&self) -> bool {
        !self.busy
            && self.room_ready
            && self.shows_text()
            && self.selected_room().is_some_and(|room| self.writable(room))
    }

    /// Whether this device can write to a conversation: an encrypted Matrix
    /// room from a verified device, once its invitation is accepted, or a
    /// Discord channel that allows it while Discord is connected.
    pub fn writable(&self, room: &ChatRoom) -> bool {
        if !room.has_text() {
            false
        } else if room.network == Network::Discord {
            self.discord_online && !room.locked && !room.read_only && !self.recipient_blocked(room)
        } else {
            !room.read_only && (self.preview || (self.trusted && room.encrypted))
        }
    }

    /// What reacting this device may do in a conversation: what a Discord
    /// channel allows while Discord is connected, which a read-only channel
    /// may; and in a Matrix room, all of it where it may write.
    pub fn reactable(&self, room: &ChatRoom) -> Reacts {
        if !room.has_text() {
            Reacts::None
        } else if room.network == Network::Discord {
            if self.discord_online && !room.locked {
                room.reacts
            } else {
                Reacts::None
            }
        } else if self.writable(room) {
            Reacts::Any
        } else {
            Reacts::None
        }
    }

    /// Text channels and group DMs list their members; voice channels and
    /// one-to-one DMs don't.
    pub fn lists_members(&self) -> bool {
        self.selected_room()
            .is_some_and(|room| !room.voice && !room.forum && !(room.direct && room.members <= 2))
    }

    /// The open one-to-one DM, whose other person has a profile.
    pub fn one_to_one(&self) -> Option<&ChatRoom> {
        self.selected_room()
            .filter(|room| room.direct && room.members <= 2 && room.person.is_some())
    }

    /// A dialog that takes the keyboard is open, over which the quick
    /// switcher doesn't open and a link handed from outside waits.
    pub fn dialog_open(&self) -> bool {
        self.interaction_modal.is_some()
            || self.select_menu.is_some()
            || !self.mfa.is_empty()
            || self.forwarding.is_some()
            || self.new_dm.is_some()
            || self.add_friend.is_some()
            || self.status_editor.is_some()
            || self.person_dialog.is_some()
            || self.invite.is_some()
            || self.join.is_some()
            || self.oauth.is_some()
            || self.scheduled_event.is_some()
            || self.events_dialog.is_some()
            || self.new_server.is_some()
            || self.gift.is_some()
            || self.channel_dialog.is_some()
            || self.leave.is_some()
            || self.group_member.is_some()
            || self.delete_all.is_some()
            || self.clean_up.is_some()
            || self.chat_export.is_some()
            || self.report.is_some()
            || self.move_sync.is_some()
            || self.reorder_ask.is_some()
            || self.notification_settings.is_some()
            || self.profile_editor.is_some()
            || self.server_settings.is_some()
            || self.channel_settings.is_some()
            || self.poll_draft.is_some()
            || self.confirm_delete.is_some()
            || self.confirm_end_poll.is_some()
            || self.asked.is_some()
            || self.publish.is_some()
            || self.follow.is_some()
            || self.reactions.is_some()
            || self.add_people.is_some()
            || self.switch_voice.is_some()
            || self.end_event.is_some()
            || self.stage.editor.is_some()
            || self.stage.ending
            || self.viewer.is_some()
    }

    /// The most places the back arrow remembers.
    const HISTORY: usize = 50;

    /// What the main area shows: a screen of the DM list or Browse Channels
    /// in place of a conversation, or the conversation selected.
    pub fn place(&self) -> Option<HistoryPlace> {
        if let Some(screen) = self.dm_screen {
            Some(HistoryPlace::Dm(screen))
        } else if let Some(browse) = &self.browse {
            Some(HistoryPlace::Browse(browse.server.clone()))
        } else if let Some(page) = &self.boosts_page {
            Some(HistoryPlace::Boosts(page.server.clone()))
        } else {
            self.selected.clone().map(HistoryPlace::Room)
        }
    }

    /// Whether a place can be shown again: its conversation is still there,
    /// and its server still offers Browse Channels.
    pub fn place_exists(&self, place: &HistoryPlace) -> bool {
        match place {
            HistoryPlace::Room(id) => self.rooms.iter().any(|room| &room.id == id),
            HistoryPlace::Dm(_) => true,
            HistoryPlace::Browse(server) => self.offers_browse(server),
            HistoryPlace::Boosts(server) => self.offers_boosts(server),
        }
    }

    /// Notes that the place on screen, `previous`, gives way to `next`,
    /// which forgets what going back would have gone forward to.
    pub(crate) fn record_visit(&mut self, previous: Option<HistoryPlace>, next: &HistoryPlace) {
        let Some(previous) = previous.filter(|previous| previous != next) else {
            return;
        };
        if self.nav_back.last() != Some(&previous) {
            self.nav_back.push(previous);
            if self.nav_back.len() > Self::HISTORY {
                self.nav_back.remove(0);
            }
        }
        self.nav_forward.clear();
    }

    /// Whether the title bar's back arrow has somewhere to go.
    pub fn can_go_back(&self) -> bool {
        self.can_go(&self.nav_back)
    }

    /// Whether the title bar's forward arrow has somewhere to go.
    pub fn can_go_forward(&self) -> bool {
        self.can_go(&self.nav_forward)
    }

    fn can_go(&self, places: &[HistoryPlace]) -> bool {
        let current = self.place();
        places
            .iter()
            .any(|place| Some(place) != current.as_ref() && self.place_exists(place))
    }

    pub fn in_scope(&self, room: &ChatRoom) -> bool {
        match &self.navigation {
            Navigation::DirectMessages => room.direct,
            Navigation::Server(id) => {
                !room.direct
                    && self
                        .servers
                        .iter()
                        .any(|server| &server.id == id && server.channels.contains(&room.id))
            }
            Navigation::Favorites => self.is_favorite(&room.id),
        }
    }

    /// Whether a muted channel stays out of the list, in a server set to
    /// hide them: the open one stays, and so does one that mentions this
    /// account, whose count the server shows on the rail.
    fn hidden_muted(&self, room: &ChatRoom) -> bool {
        room.muted && room.mentions == 0 && self.selected.as_ref() != Some(&room.id)
    }

    /// The rooms [`Self::in_scope`], in order, but for the muted channels a
    /// server hides, and the channels it leaves off a list of those this
    /// account follows, with their threads. It finds the server once, so it
    /// suits going through every room, as [`Self::in_scope`] for each
    /// doesn't with many servers.
    pub fn scoped_rooms(&self) -> impl Iterator<Item = &ChatRoom> {
        self.scoped_room_arcs().map(Arc::as_ref)
    }

    /// [`Self::scoped_rooms`], as the list shares them: the same `Arc`
    /// while a room stays as it was.
    pub fn scoped_room_arcs(&self) -> impl Iterator<Item = &Arc<ChatRoom>> {
        let server = match &self.navigation {
            Navigation::DirectMessages | Navigation::Favorites => None,
            Navigation::Server(id) => self.servers.iter().find(|server| &server.id == id),
        };
        let favorites = (self.navigation == Navigation::Favorites).then(|| self.favorite_ids());
        let channels: Option<HashSet<&str>> = match &self.navigation {
            Navigation::DirectMessages | Navigation::Favorites => None,
            Navigation::Server(_) => Some(
                server
                    .map(|server| server.channels.iter().map(String::as_str).collect())
                    .unwrap_or_default(),
            ),
        };
        let hide_muted = server.is_some_and(|server| server.hide_muted);
        // A channel left off the list still shows while it, or a thread of
        // it, is open or mentions this account, as in Discord's client.
        let shown: HashSet<&str> = self
            .rooms
            .iter()
            .filter(|room| {
                room.unlisted && (room.mentions > 0 || self.selected.as_ref() == Some(&room.id))
            })
            .map(|room| room.parent.as_deref().unwrap_or(&room.id))
            .collect();
        self.rooms
            .iter()
            .filter(move |room| match (&channels, &favorites) {
                (_, Some(favorites)) => favorites.contains(network_id(&room.id)),
                (None, None) => room.direct,
                (Some(channels), None) => {
                    !room.direct
                        && channels.contains(room.id.as_str())
                        && !(hide_muted && self.hidden_muted(room))
                        && !(room.unlisted
                            && !shown.contains(room.parent.as_deref().unwrap_or(&room.id)))
                }
            })
    }

    /// Who else is typing in the open conversation, as the composer says it; empty
    /// when nobody is.
    pub fn typing_line(&self) -> String {
        let names = self
            .selected
            .as_ref()
            .and_then(|room| self.typing.get(room))
            .map(Vec::as_slice)
            .unwrap_or_default();
        let style = self
            .selected
            .as_ref()
            .and_then(|room| self.typing_styles.get(room));
        match names {
            [] => String::new(),
            // A custom typing indicator's word, as Discord's line says it.
            [one] if let Some(style) = style => format!("{one} is {}...", style.word()),
            [one] => format!("{one} is typing..."),
            [one, two] => format!("{one} and {two} are typing..."),
            [one, two, three] => format!("{one}, {two} and {three} are typing..."),
            _ => "Several people are typing...".into(),
        }
    }

    /// Someone in the selected room, as far as BACKCORD knows them: listed, found by a
    /// search, holding a role on show, writing lately, or only mentioned.
    pub fn person(&self, user: &str) -> Option<ChatMember> {
        let known = self
            .members
            .iter()
            .flatten()
            .flat_map(|members| members.iter())
            .chain(&self.found_members)
            .chain(
                self.role
                    .iter()
                    .flat_map(|role| role.members.iter().flatten()),
            )
            .find(|member| member.id == user);
        if let Some(member) = known {
            return Some(member.clone());
        }
        let sender = |message: &&Arc<ChatMessage>| {
            message.sender == user || discord::sender_user(&message.sender) == Some(user)
        };
        let beside = self
            .aside
            .iter()
            .flat_map(|aside| aside.messages.iter().rev());
        if let Some(message) = self.messages.iter().rev().chain(beside).find(sender) {
            return Some(ChatMember {
                bot: false,
                id: user.to_owned(),
                name: message.author.clone(),
                username: None,
                role: Role::Member,
                avatar: message.avatar.clone(),
                decoration: None,
                nameplate: None,
                style: None,
                group: None,
                presence: None,
                color: message.color,
                activity: None,
                activities: Default::default(),
                roles: Default::default(),
                timed_out_until: None,
                tag: None,
                group_icon: None,
                role_icon: None,
                boosting_since: None,
            });
        }
        // Someone in a Discord voice channel, as it lists them, the open
        // one's first; their profile fills in the rest.
        if let Some(person) = self
            .selected_room()
            .into_iter()
            .chain(self.rooms.iter().map(Arc::as_ref))
            .flat_map(|room| &room.people)
            .find(|person| person.id == user)
        {
            return Some(ChatMember {
                bot: false,
                id: user.to_owned(),
                name: person.name.clone(),
                username: None,
                role: Role::Member,
                avatar: person.avatar.clone(),
                decoration: None,
                nameplate: None,
                style: None,
                group: None,
                presence: None,
                color: None,
                activity: None,
                activities: Default::default(),
                roles: Default::default(),
                timed_out_until: None,
                tag: None,
                group_icon: None,
                role_icon: None,
                boosting_since: None,
            });
        }
        let target = Target::User(user.to_owned());
        let mentioned = self
            .messages
            .iter()
            .flat_map(|message| &message.mentions)
            .find(|mention| mention.target == target)
            .map(|mention| mention.text.trim_start_matches('@').to_owned());
        // Matrix links name no one; their id does.
        let name = mentioned.or_else(|| user.starts_with('@').then(|| user.to_owned()))?;
        Some(ChatMember {
            bot: false,
            id: user.to_owned(),
            name,
            username: None,
            role: Role::Member,
            avatar: None,
            decoration: None,
            nameplate: None,
            style: None,
            group: None,
            presence: None,
            color: None,
            activity: None,
            activities: Default::default(),
            roles: Default::default(),
            timed_out_until: None,
            tag: None,
            group_icon: None,
            role_icon: None,
            boosting_since: None,
        })
    }

    /// Who and what a message in the selected room may mention: its members, those
    /// found by name and those who wrote lately, then its roles and groups. This
    /// account isn't one of them.
    pub fn mention_candidates(&self) -> Vec<Candidate> {
        self.mention_candidates_from(self.mention_beside)
    }

    /// The people of [`Self::mention_candidates`] with a username whom `word`
    /// may name, at most `most`, best first, as [`mention::matching`] finds
    /// them; `other` comes after the rest unless its username is among
    /// theirs. Only those kept are copied.
    pub fn people_named(
        &self,
        word: &str,
        most: usize,
        other: Option<Candidate>,
    ) -> Vec<Candidate> {
        let (people, _) = self.mentionable(self.mention_beside);
        let other = other.filter(|other| {
            let username = other.username.as_deref();
            !people.iter().any(|person| person.username == username)
        });
        let mut ranks = mention::Ranks::new(word);
        // None stands for `other`.
        let mut matched: Vec<(u8, Option<&Mentionable<'_>>)> = people
            .iter()
            .filter(|person| person.username.is_some())
            .filter_map(|person| Some((ranks.of(person.name, person.username)?, Some(person))))
            .collect();
        if let Some(other) = &other
            && let Some(rank) = ranks.of(&other.name, other.username.as_deref())
        {
            matched.push((rank, None));
        }
        // Stable, so those who match as well keep the lists' order.
        matched.sort_by_key(|(rank, _)| *rank);
        matched
            .into_iter()
            .take(most)
            .filter_map(|(_, person)| {
                person.map_or_else(|| other.clone(), |found| Some(found.candidate()))
            })
            .collect()
    }

    /// [`Self::mention_candidates`] for what's written in `room`, the open
    /// one or the one beside, whichever is typed in.
    pub(super) fn mention_candidates_in(&self, room: &str) -> Vec<Candidate> {
        self.mention_candidates_from(self.selected.as_deref() != Some(room))
    }

    fn mention_candidates_from(&self, beside: bool) -> Vec<Candidate> {
        let (people, groups) = self.mentionable(beside);
        people
            .iter()
            .map(Mentionable::candidate)
            .chain(groups.iter().map(group_candidate))
            .collect()
    }

    /// The people and the groups of [`Self::mention_candidates`], borrowed: a
    /// server lists thousands, of whom a word being typed keeps a few.
    fn mentionable(&self, beside: bool) -> (Vec<Mentionable<'_>>, &[MentionGroup]) {
        let Some(room) = self.selected.as_deref() else {
            return (vec![], &[]);
        };
        let on_discord = Network::of(room) == Network::Discord;
        let mut seen: HashSet<&str> = [&self.discord_user, &self.account]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        // A DM beside another has people of its own, and nobody of the open
        // one's; a channel beside another shares its server's.
        let beside = self
            .aside_room()
            .filter(|room| beside && room.direct)
            .zip(self.aside.as_ref());
        let listed = self
            .members
            .iter()
            .flatten()
            .flat_map(|members| members.iter());
        let people = listed
            .chain(&self.found_members)
            .filter(|_| beside.is_none())
            .map(|member| {
                (
                    member.id.as_str(),
                    &member.name,
                    member.username.as_ref(),
                    &member.avatar,
                    member.color,
                )
            });
        let person = beside.and_then(|(room, _)| {
            let person = room.person.as_deref()?;
            Some((person, &room.name, None, &room.avatar, None))
        });
        let people = people.chain(person);
        let messages = beside.map_or(&self.messages, |(_, aside)| &aside.messages);
        let authors = messages.iter().map(|message| {
            (
                message.sender.as_str(),
                &message.author,
                None,
                &message.avatar,
                message.color,
            )
        });
        let mut found = Vec::new();
        for (id, name, username, avatar, color) in people.chain(authors) {
            let id = discord::sender_user(id).unwrap_or(id);
            if id.is_empty() || name.is_empty() || !seen.insert(id) {
                continue;
            }
            found.push(Mentionable {
                id,
                name,
                // Matrix names people by their user id.
                username: if on_discord {
                    username.map(String::as_str)
                } else {
                    Some(id)
                },
                avatar: avatar.as_deref(),
                color,
                on_discord,
            });
        }
        let groups = if beside.is_none() {
            self.mention_groups.as_slice()
        } else {
            &[]
        };
        (found, groups)
    }

    /// What the word being typed may mean: for `@`, people, best first, then
    /// roles and groups; for `#`, channels. Only those kept are copied.
    pub fn mention_suggestions(&self) -> Vec<Candidate> {
        let Some((sigil, query)) = &self.mention_query else {
            return vec![];
        };
        let (people, groups) = self.mentionable(self.mention_beside);
        let mut ranks = mention::Ranks::new(query);
        let channels = *sigil == '#';
        let mut found = Vec::new();
        if !channels {
            // Of those who match as well, whoever wrote last here first.
            let mut wrote = HashMap::new();
            for (ago, message) in self.messages.iter().rev().enumerate() {
                let sender = message.sender.as_str();
                wrote
                    .entry(discord::sender_user(sender).unwrap_or(sender))
                    .or_insert(ago);
            }
            let mut matched: Vec<(u8, usize, &Mentionable<'_>)> = people
                .iter()
                .filter_map(|person| {
                    let rank = ranks.of(person.name, person.username)?;
                    let ago = wrote.get(person.id).copied().unwrap_or(usize::MAX);
                    Some((rank, ago, person))
                })
                .collect();
            // Stable, so the rest keep the lists' order.
            matched.sort_by_key(|(rank, ago, _)| (*rank, *ago));
            matched.truncate(MENTION_SUGGESTIONS);
            found.extend(matched.iter().map(|(.., person)| person.candidate()));
        }
        let mut matched: Vec<(u8, &MentionGroup)> = groups
            .iter()
            .filter(|group| group.channel == channels)
            .filter_map(|group| Some((ranks.of(&group.name, None)?, group)))
            .collect();
        matched.sort_by_key(|(rank, _)| *rank);
        matched.truncate(if channels {
            MENTION_SUGGESTIONS
        } else {
            MENTION_GROUPS
        });
        found.extend(matched.iter().map(|(_, group)| group_candidate(group)));
        found
    }

    /// Text, or files to go with it.
    pub fn can_send(&self) -> bool {
        self.can_write()
            && self.sending.is_none()
            && (!self.draft().trim().is_empty() || !self.staged().is_empty())
    }

    pub fn can_attach(&self) -> bool {
        self.can_write() && !self.preview && self.staged().len() < chat::MAX_FILES
    }

    /// Why files dropped on the window can't go with the next message, if
    /// they can't.
    pub fn drop_refusal(&self, paths: &[PathBuf]) -> Option<chat::Refusal> {
        let limit = self.selected_room().map_or(0, |room| room.upload_limit);
        chat::Refusal::of(paths, self.staged().len(), limit)
    }

    /// Where files dropped on the window go, as Discord's client names it:
    /// `#general`, `@Sam` for a DM, `"Plans"` for a thread, and a group DM
    /// or voice channel by its name alone.
    pub fn upload_destination(&self) -> String {
        self.selected_room()
            .map(|room| self.destination(room))
            .unwrap_or_default()
    }

    /// A conversation's name as Discord's client names it where a message
    /// goes: `#general`, `@Sam` for a DM, `"Plans"` for a thread, and a
    /// group DM or voice channel by its name alone.
    pub fn destination(&self, room: &ChatRoom) -> String {
        if room.parent.is_some() {
            format!("\"{}\"", room.name)
        } else if room.direct && room.members <= 2 && room.person.is_some() {
            format!("@{}", room.name)
        } else if room.direct || room.voice {
            room.name.clone()
        } else {
            format!("#{}", room.name)
        }
    }

    /// Whether the next message's files can be marked as spoilers.
    pub fn can_mark_spoilers(&self) -> bool {
        self.selected_room()
            .is_some_and(|room| room.capabilities.spoilers)
    }

    /// Whether a message of room `from` can be forwarded into this
    /// conversation from this device: one of the same network that it may
    /// write in, other than a forum, whose posts start with their own title.
    pub fn can_forward_to(&self, from: &str, room: &ChatRoom) -> bool {
        !self.busy
            && room.network == Network::of(from)
            && room.capabilities.forward
            && !room.forum
            && self.writable(room)
    }

    /// How this Discord account stands with a Discord user.
    pub fn relation(&self, user: &str) -> Relation {
        if self.discord_user.as_deref() == Some(user) {
            Relation::Me
        } else if self.discord_friends.iter().any(|friend| friend == user) {
            Relation::Friend
        } else {
            match self
                .friend_requests
                .iter()
                .find(|request| request.id == user)
            {
                Some(request) if request.incoming => Relation::Incoming,
                Some(_) => Relation::Outgoing,
                None if self.is_discord_bot(user) => Relation::Bot,
                None => Relation::Stranger,
            }
        }
    }

    /// Whether a Discord user is a bot or an app, as far as it's known.
    fn is_discord_bot(&self, user: &str) -> bool {
        #[cfg(feature = "discord")]
        return self
            .discord_names
            .as_ref()
            .is_some_and(|names| names.read().is_bot(user));
        #[cfg(not(feature = "discord"))]
        {
            let _ = user;
            false
        }
    }

    /// Whether this Discord account blocked a Discord user.
    pub fn is_blocked(&self, user: &str) -> bool {
        self.discord_blocked
            .iter()
            .any(|blocked| blocked.id == user)
    }

    /// What the account's content filters do with a picture or video
    /// Discord marked as `sensitive`, which the Discord user `author` sent
    /// in the open conversation.
    #[cfg(feature = "discord")]
    pub fn redaction(&self, author: &str, sensitive: chat::Sensitive) -> chat::privacy::Redaction {
        let direct = self.selected_room().is_some_and(|room| room.direct);
        self.redaction_from(direct, author, sensitive)
    }

    /// As [`AppState::redaction`], for what `author` sent in `room`,
    /// which needn't be the open conversation, nor one this account has.
    #[cfg(feature = "discord")]
    pub fn redaction_in(
        &self,
        room: &str,
        author: &str,
        sensitive: chat::Sensitive,
    ) -> chat::privacy::Redaction {
        if !sensitive.any() {
            return chat::privacy::Redaction::Show;
        }
        let direct = match self.rooms.iter().find(|known| known.id == room) {
            Some(known) => known.direct,
            // Not listed: a server's by its id, else as from a stranger.
            None => discord::parse_room(room).is_none_or(|(guild, _)| guild == discord::DM_GUILD),
        };
        self.redaction_from(direct, author, sensitive)
    }

    #[cfg(feature = "discord")]
    fn redaction_from(
        &self,
        direct: bool,
        author: &str,
        sensitive: chat::Sensitive,
    ) -> chat::privacy::Redaction {
        use chat::privacy::{MediaFrom, Redaction};
        if !sensitive.any() {
            return Redaction::Show;
        }
        let from = if !direct {
            MediaFrom::Servers
        } else if self.friends.iter().any(|friend| friend.id == author) {
            MediaFrom::FriendDms
        } else {
            MediaFrom::OtherDms
        };
        self.discord_privacy.redaction(sensitive, from)
    }

    /// Whether `room` is a one-to-one Discord DM with someone this account
    /// has blocked, where Discord lets nothing be sent.
    pub fn recipient_blocked(&self, room: &ChatRoom) -> bool {
        room.direct
            && room.network == Network::Discord
            && room
                .person
                .as_deref()
                .is_some_and(|person| self.is_blocked(person))
    }

    /// The selected conversation, when it's a DM or group DM whose network
    /// lets it do what `can` asks, and not a message request.
    pub fn dm_that(
        &self,
        can: impl Fn(&crate::network::Capabilities) -> bool,
    ) -> Option<&ChatRoom> {
        self.selected_room()
            .filter(|room| room.direct && !room.request && can(&room.capabilities))
    }

    /// Where a search from the selected conversation looks: a DM itself,
    /// and a Discord server channel's whole server, as Discord's does.
    pub fn search_place(&self) -> Option<String> {
        let room = self.conversation_that(|can| can.search)?;
        Some(match discord::parse_room(&room.id) {
            Some((guild, _)) if !room.direct => discord::server_id(guild),
            _ => room.id.clone(),
        })
    }

    /// The search showing beside the selected conversation.
    /// It runs on every frame, so it compares the places without writing
    /// [`Self::search_place`] out.
    pub fn search_shown(&self) -> Option<&Search> {
        let room = self.conversation_that(|can| can.search)?;
        let search = self.search.as_ref()?;
        let here = match discord::parse_room(&room.id) {
            Some((guild, _)) if !room.direct => discord::parse_server(&search.place) == Some(guild),
            _ => search.place == room.id,
        };
        here.then_some(search)
    }

    /// The selected conversation, when it shows messages this account may
    /// read, its network lets it do what `can` asks, and it isn't a message
    /// request.
    pub fn conversation_that(
        &self,
        can: impl Fn(&crate::network::Capabilities) -> bool,
    ) -> Option<&ChatRoom> {
        self.selected_room().filter(|room| {
            self.shows_text() && !room.locked && !room.request && can(&room.capabilities)
        })
    }

    /// The selected room shows messages: it isn't a voice room, or it's a
    /// voice channel showing its chat.
    pub fn shows_text(&self) -> bool {
        self.selected_room()
            .is_some_and(|room| !room.voice || self.voice_chat)
    }

    /// Who is in the selected DM besides this account, as far as BACKCORD knows:
    /// the other person, or a group's members once they're listed.
    fn dm_people(&self) -> HashSet<&str> {
        let room = self.selected_room();
        room.and_then(|room| room.person.as_deref())
            .into_iter()
            .chain(
                self.members
                    .iter()
                    .flatten()
                    .flat_map(|members| members.iter())
                    .map(|member| member.id.as_str()),
            )
            .collect()
    }

    /// How many more people the friends picker may choose: a group holds
    /// [`GROUP_LIMIT`].
    pub fn group_room(&self) -> usize {
        let members = self.selected_room().map_or(0, |room| room.members.max(2));
        GROUP_LIMIT.saturating_sub(members as usize)
    }

    /// The friends the picker offers: those not in the DM already, whose
    /// names start with its query, or a word of them.
    pub fn addable_friends(&self) -> Vec<&chat::Friend> {
        let Some(picker) = &self.add_people else {
            return vec![];
        };
        let query = picker.query.trim().to_lowercase();
        let present = self.dm_people();
        self.friends
            .iter()
            .filter(|friend| !present.contains(friend.id.as_str()))
            .filter(|friend| {
                let name = friend.name.to_lowercase();
                name.starts_with(&query)
                    || name.split_whitespace().any(|word| word.starts_with(&query))
            })
            .collect()
    }

    /// Whether the call is busy joining or leaving, so another join waits.
    /// A Discord join that's still waiting for its server isn't: Discord
    /// says nothing for a channel it won't let this account into, so
    /// another channel may be chosen meanwhile, which leaves that one.
    pub(super) fn voice_busy(&self) -> bool {
        match self.voice.phase {
            Phase::Leaving => true,
            Phase::Joining => self
                .voice
                .room
                .as_deref()
                .is_none_or(|room| Network::of(room) != Network::Discord),
            _ => false,
        }
    }

    /// Whether a Discord voice channel is full for this account: it holds as
    /// many as its limit, and this account may not move members, who may join
    /// one anyway. Discord's client checks it before asking to join, as
    /// Discord answers nothing to a join it refuses. This account's own place
    /// there, as a call that dropped leaves it for a while, is its to take.
    pub fn voice_full(&self, id: &str) -> bool {
        let me = self.discord_user.as_deref();
        self.rooms.iter().any(|room| {
            room.id == id
                && room.voice
                && !room.direct
                && room.voice_limit > 0
                && !room.voice_moves
                && room
                    .people
                    .iter()
                    .filter(|person| me != Some(super::rooms::network_id(&person.id)))
                    .count()
                    >= room.voice_limit as usize
        })
    }

    pub fn can_join_voice(&self, id: &str) -> bool {
        !self.voice_busy()
            && self.room(id).is_some_and(|room| {
                // A Discord DM or group DM has a call; a request waits for an answer.
                (room.voice || (room.direct && room.capabilities.dm_calls && !room.request))
                    && !room.locked
                    && !room.join_locked
                    && if room.network == Network::Discord {
                        self.discord_online && !self.busy
                    } else {
                        self.preview
                            || (self.trusted && self.online && room.encrypted && !self.busy)
                    }
            })
    }
}

/// How the linked Discord account stands with someone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Me,
    Friend,
    /// They sent this account a friend request.
    Incoming,
    /// This account sent them one.
    Outgoing,
    /// A bot or an app, which Discord refuses friend requests to.
    Bot,
    Stranger,
}
