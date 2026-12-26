//! This account's settings: its status, server order, favorites and Nitro.

use super::*;

/// A user's Nitro from their user object, as [`Account::premium_type`].
/// Discord's premium source for Nitro that comes from a premium
/// subscription group, a Nitro Squad.
const SUBSCRIPTION_GROUP: u64 = 4;
/// How many server lists of this session's own wait at most for Discord's
/// word of them.
const MOVED_LISTS: usize = 16;
/// How long after the last move they wait for it: one sent takes about a
/// second, and past that a list like an older one is another device's.
const MOVES_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// The account's place in a Nitro Squad, as READY's `premium_state` gives
/// it: its group role when its Nitro comes from a group, else 0. See
/// https://docs.discord.food/resources/user#premium-state-structure.
pub(super) fn premium_group(user: &Value) -> u8 {
    let state = &user["premium_state"];
    if state["premium_source"].as_u64() != Some(SUBSCRIPTION_GROUP) {
        return 0;
    }
    state["premium_subscription_group_role"]
        .as_u64()
        .and_then(|role| u8::try_from(role).ok())
        .unwrap_or_default()
}

/// What Discord asks of the account before it may go on, as READY's and
/// USER_REQUIRED_ACTION_UPDATE's `required_action` say: none when empty or
/// null.
pub(super) fn required_action(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|action| !action.is_empty())
        .map(str::to_owned)
}

pub(super) fn premium_type(user: &Value) -> u8 {
    user["premium_type"]
        .as_u64()
        .and_then(|premium| u8::try_from(premium).ok())
        .unwrap_or_default()
}

impl Tracker {
    /// Learns the status from settings, all or some of them, in base64.
    pub(super) fn settings(&mut self, encoded: &str) {
        // Each change to the status settings starts from these, whole.
        if let Some(status) = settings::status_field(encoded) {
            self.status_settings = Some(status.into());
        }
        if let Some(until) = settings::status_until(encoded) {
            self.status_until = until;
        }
        if crate::privacy::Privacy::in_settings(encoded) {
            let mut privacy = (*self.privacy).clone();
            privacy.update(encoded);
            self.privacy = Arc::new(privacy);
        }
        let read = settings::read(encoded);
        if let Some(status) = read.status.filter(|status| !status.is_empty()) {
            self.status = status;
        }
        if let Some(custom) = read.custom {
            self.custom_status = custom;
        }
        if let Some(timeout) = read.afk_timeout {
            self.afk_timeout = timeout;
        }
        if let Some(shown) = read.show_game {
            self.show_game = shown;
        }
        if let Some(offered) = read.nsfw_commands_in_dms {
            self.nsfw_commands_in_dms = offered;
        }
        if let Some(kind) = read.reaction_notifications {
            self.reaction_notifications = kind;
        }
        if let Some(converts) = read.convert_emoticons {
            self.convert_emoticons = converts;
        }
        let soundboard = crate::soundboard::read_settings(encoded);
        if let Some(volume) = soundboard.volume {
            self.soundboard_volume = Some(volume);
        }
        if let Some(join_sounds) = soundboard.join_sounds {
            self.join_sounds = join_sounds.into();
        }
        if let Some(allowed) = settings::clips_voice_allowed(encoded) {
            self.clips_voice_allowed = allowed;
        }
        if let Some(hidden) = settings::stream_previews_hidden(encoded) {
            self.stream_previews_hidden = hidden;
        }
        if let Some(list) = settings::server_list(encoded)
            && !self.outdated(&list)
        {
            self.order = list.order;
            if *self.folders != *list.folders {
                self.folders = list.folders.into();
            }
            self.sort_servers();
        }
        if let Some(favorites) = crate::favorites::read(encoded) {
            self.set_favorites(favorites);
        }
        crate::client_theme::learn(encoded);
    }

    /// The Favorites as the settings hold them, or as this session just
    /// set them, before Discord's settings update says the same; shared
    /// with the snapshots while they stay the same.
    pub(in crate::service) fn set_favorites(&mut self, favorites: crate::favorites::Favorites) {
        if *self.favorites != favorites {
            self.favorites = Arc::new(favorites);
        }
    }

    /// The server list as this session just set it, before Discord's
    /// settings update says the same.
    pub(in crate::service) fn set_server_list(&mut self, entries: &[settings::Folder]) {
        self.order = entries
            .iter()
            .flat_map(|entry| entry.servers.iter().cloned())
            .collect();
        let folders: Vec<settings::Folder> = entries
            .iter()
            .filter(|entry| !entry.id.is_empty())
            .cloned()
            .collect();
        if *self.folders != *folders {
            self.folders = folders.into();
        }
        self.sort_servers();
    }

    /// Makes a change to the server list as it is now; returns the whole
    /// list for the settings, or `None` when nothing changes.
    pub(in crate::service) fn change_server_list(
        &mut self,
        change: &settings::ListChange,
    ) -> Option<Vec<settings::Folder>> {
        let list = change.apply(&settings::server_entries(
            self.servers.iter().map(|server| server.id.as_str()),
            &self.folders,
        ))?;
        self.set_server_list(&list);
        self.forget_old_moves();
        // Those Discord never tells of, as several sent as one, don't pile up.
        if self.moved_lists.len() >= MOVED_LISTS {
            self.moved_lists.remove(0);
        }
        self.moved_lists.push(settings::ServerList {
            order: self.order.clone(),
            folders: self.folders.to_vec(),
        });
        self.moves_until = Some(std::time::Instant::now() + MOVES_WAIT);
        Some(list)
    }

    /// Lets go of the lists made that waited [`MOVES_WAIT`] for Discord's
    /// word of them.
    fn forget_old_moves(&mut self) {
        if self
            .moves_until
            .is_none_or(|until| std::time::Instant::now() >= until)
        {
            self.moved_lists.clear();
        }
    }

    /// Whether `list`, which Discord just told of, is one this session made
    /// and has changed since, or the one it told of last, said again: the
    /// newer one is on its way. Any other, the last made or another
    /// device's, is the list from now on. Discord tells of them in the order
    /// they were made, so a list made twice is the first of the two.
    fn outdated(&mut self, list: &settings::ServerList) -> bool {
        self.forget_old_moves();
        if !self.moved_lists.is_empty() && self.told_list.as_ref() == Some(list) {
            return true;
        }
        self.told_list = Some(list.clone());
        let made = self.moved_lists.iter().position(|made| made == list);
        match made {
            Some(at) if at + 1 < self.moved_lists.len() => {
                self.moved_lists.drain(..=at);
                true
            }
            _ => {
                self.moved_lists.clear();
                false
            }
        }
    }

    /// A server to change, copied first if a snapshot shares it.
    pub(super) fn server_mut(&mut self, id: &str) -> Option<&mut Server> {
        self.servers
            .iter_mut()
            .find(|server| server.id == id)
            .map(Arc::make_mut)
    }

    /// Counts someone into a server's members, or out of them, while its
    /// count is known.
    pub(super) fn recount(&mut self, guild: &str, by: i64) {
        if let Some(count) = self
            .server_mut(guild)
            .and_then(|server| server.member_count.as_mut())
        {
            *count = count.saturating_add_signed(by);
        }
    }

    /// Orders the servers as the account's server list does. Those its
    /// settings don't list yet go first, the latest joined first, as Discord
    /// shows a server just joined.
    pub(super) fn sort_servers(&mut self) {
        let place: HashMap<&str, usize> = self
            .order
            .iter()
            .enumerate()
            .map(|(index, id)| (id.as_str(), index))
            .collect();
        self.servers.sort_by(|a, b| {
            match (place.get(a.id.as_str()), place.get(b.id.as_str())) {
                (Some(a), Some(b)) => a.cmp(b),
                (Some(_), None) => std::cmp::Ordering::Greater,
                (None, Some(_)) => std::cmp::Ordering::Less,
                (None, None) => b.joined_at.cmp(&a.joined_at),
            }
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
        });
    }

    /// Takes in the channel on screen; returns whether what lists changed,
    /// which it does when a thread comes or goes.
    pub(in crate::service) fn view(&mut self, guild: &str, channel: Option<&str>) -> bool {
        let changed = self.is_thread(self.viewing.as_deref()) || self.is_thread(channel);
        self.viewing = channel.filter(|_| guild != PRIVATE).map(str::to_owned);
        changed
    }

    /// Takes in the thread shown beside the channel on screen, or that
    /// none is; returns whether what lists changed.
    pub(in crate::service) fn beside(&mut self, thread: Option<&str>) -> bool {
        let changed = self.beside.as_deref() != thread;
        self.beside = thread.map(str::to_owned);
        changed
    }

    fn is_thread(&self, id: Option<&str>) -> bool {
        id.is_some_and(|id| {
            self.servers
                .iter()
                .any(|server| server.threads.iter().any(|thread| thread.id == id))
        })
    }

    /// The channel whose member list shows for a channel: a thread's
    /// channel, as Discord sends no list for a thread.
    pub(in crate::service) fn listed_channel(&self, guild: &str, channel: String) -> String {
        let parent = self
            .servers
            .iter()
            .find(|server| server.id == guild)
            .and_then(|server| {
                let known = server.channel(&channel)?;
                known.thread.as_ref()?;
                known.parent.clone()
            });
        parent.unwrap_or(channel)
    }

    /// Who can read a server's channel; see [`ready::Server::readers`].
    pub(in crate::service) fn readers(&self, guild: &str, channel: &str) -> String {
        self.servers
            .iter()
            .find(|server| server.id == guild)
            .map_or_else(
                || format!("channel:{channel}"),
                |server| server.readers(channel),
            )
    }

    /// The presence this session shows, as the settings say, and `away`.
    pub(in crate::service) fn own_presence(&self, away: settings::Away) -> Value {
        settings::presence(&self.status, self.own_custom().as_ref(), now_ms(), away)
    }

    /// The custom status, with whether its custom emoji moves, which the
    /// settings leave out: without it everyone sees the emoji still.
    pub(super) fn own_custom(&self) -> Option<CustomStatus> {
        let mut custom = self.custom_status.clone()?;
        if let Some(id) = custom.emoji_id.as_ref().filter(|_| !custom.emoji_animated) {
            // Each snapshot asks, and the servers have thousands of emoji.
            let mut looked = self
                .status_emoji
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let (_, moves) = match looked.take() {
                Some(known) if known.0 == *id => looked.insert(known),
                _ => looked.insert((
                    id.clone(),
                    self.servers
                        .iter()
                        .flat_map(|server| server.emojis.iter())
                        .any(|emoji| emoji.animated && emoji.id == *id),
                )),
            };
            custom.emoji_animated = *moves;
        }
        Some(custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// READY's `premium_state` says the account's place in a Nitro Squad
    /// only when its Nitro comes from one.
    #[test]
    fn a_nitro_squad_is_read_from_the_premium_state() {
        let user = |state| json!({"id": "1", "premium_type": 2, "premium_state": state});
        let owner = user(json!({"premium_source": 4, "premium_subscription_type": 4,
                                "premium_subscription_group_role": 1}));
        assert_eq!(premium_group(&owner), crate::service::SQUAD_OWNER);
        let member = user(json!({"premium_source": 4, "premium_subscription_group_role": 2}));
        assert_eq!(premium_group(&member), crate::service::SQUAD_MEMBER);
        let own = user(json!({"premium_source": 1, "premium_subscription_group_role": 1}));
        assert_eq!(premium_group(&own), 0, "its own subscription");
        assert_eq!(premium_group(&json!({"id": "1"})), 0);
    }

    /// What Discord asks of the account comes in READY's `required_action`
    /// and goes with USER_REQUIRED_ACTION_UPDATE's null, as the snapshot's
    /// account says.
    #[test]
    fn tracks_what_discord_requires_of_the_account() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "required_action": "REQUIRE_VERIFIED_PHONE",
            "guilds": [],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let required = |tracker: &mut Tracker| {
            tracker
                .snapshot()
                .account
                .and_then(|account| account.required_action)
        };
        assert_eq!(
            required(&mut tracker).as_deref(),
            Some("REQUIRE_VERIFIED_PHONE")
        );
        let update = |action| json!({ "required_action": action });
        assert!(tracker.apply(
            &Event::UserRequiredActionUpdate,
            &update(json!("AGREEMENTS"))
        ));
        assert_eq!(required(&mut tracker).as_deref(), Some("AGREEMENTS"));
        assert!(!tracker.apply(
            &Event::UserRequiredActionUpdate,
            &update(json!("AGREEMENTS"))
        ));
        assert!(tracker.apply(&Event::UserRequiredActionUpdate, &update(json!(null))));
        assert_eq!(required(&mut tracker), None);
        let none =
            json!({"user": {"id": "1", "username": "me"}, "required_action": "", "guilds": []});
        let mut tracker = Tracker::from_ready("1".into(), &none, Default::default());
        assert_eq!(required(&mut tracker), None, "empty is none");
    }

    #[test]
    fn orders_servers_as_the_settings_do() {
        let guild = |id: &str, name: &str, joined: &str| json!({"id": id, "name": name, "joined_at": joined, "channels": [], "roles": []});
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [
                guild("10", "Alpha", "2026-01-01T00:00:00+00:00"),
                guild("20", "Bravo", "2026-02-01T00:00:00+00:00"),
                guild("30", "Charlie", "2026-03-01T00:00:00+00:00"),
                guild("40", "Delta", "2026-04-01T00:00:00+00:00"),
            ],
            // Charlie on its own, then a folder of Alpha and Delta; Bravo is
            // missing, as a server joined from another client may be.
            "user_settings_proto": settings::write_server_order(&[&[30], &[10, 40]]),
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let order = |tracker: &Tracker| -> Vec<String> {
            tracker
                .servers
                .iter()
                .map(|server| server.name.clone())
                .collect()
        };
        assert_eq!(order(&tracker), ["Bravo", "Charlie", "Alpha", "Delta"]);

        // A server just joined goes first, until the settings place it.
        tracker.apply(
            &Event::GuildCreate,
            &guild("50", "Echo", "2026-05-01T00:00:00+00:00"),
        );
        assert_eq!(
            order(&tracker),
            ["Echo", "Bravo", "Charlie", "Alpha", "Delta"]
        );
        tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 1, "proto":
                settings::write_server_order(&[&[40], &[50], &[30], &[20], &[10]])}}),
        );
        assert_eq!(
            order(&tracker),
            ["Delta", "Echo", "Charlie", "Bravo", "Alpha"]
        );

        // Changing only the status leaves the order alone.
        tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 1, "proto": settings::encode_status(&settings::write_custom(&[], None, 1))}, "partial": true}),
        );
        assert_eq!(
            order(&tracker),
            ["Delta", "Echo", "Charlie", "Bravo", "Alpha"]
        );
        assert!(tracker.snapshot().folders.is_empty());

        // A folder keeps its servers together, in its order.
        let games = settings::Folder {
            id: "7".into(),
            name: Some("Games".into()),
            color: None,
            servers: vec!["40".into(), "10".into()],
        };
        tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 1, "proto": settings::write_server_list(&[
                settings::Folder { servers: vec!["20".into()], ..Default::default() },
                games.clone(),
                settings::Folder { servers: vec!["30".into()], ..Default::default() },
            ])}}),
        );
        assert_eq!(
            order(&tracker),
            ["Echo", "Bravo", "Delta", "Alpha", "Charlie"]
        );
        assert_eq!(*tracker.snapshot().folders, [games]);
    }

    /// Two servers dragged one right after the other: the second move was
    /// made to the list of the last snapshot, which the first hadn't
    /// reached, and undid it; and Discord's word of the first, come after
    /// the second, put the list back.
    #[test]
    fn two_server_moves_in_a_row_both_stay() {
        let guild = |id: &str| {
            json!({"id": id, "name": id, "joined_at": "2026-01-01T00:00:00+00:00",
                   "channels": [], "roles": []})
        };
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [guild("10"), guild("20"), guild("30")],
            "user_settings_proto": settings::write_server_order(&[&[10], &[20], &[30]]),
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let order = |tracker: &Tracker| -> Vec<String> {
            tracker
                .servers
                .iter()
                .map(|server| server.id.clone())
                .collect()
        };
        let before = |moved: &str, before: &str| settings::ListChange::Move {
            moved: moved.into(),
            before: Some(before.into()),
        };
        let told = |tracker: &mut Tracker, proto: String| {
            tracker.apply(
                &Event::UserSettingsProtoUpdate,
                &json!({"settings": {"type": 1, "proto": proto}, "partial": true}),
            )
        };
        let first = tracker.change_server_list(&before("30", "10")).unwrap();
        let second = tracker.change_server_list(&before("20", "30")).unwrap();
        assert_eq!(order(&tracker), ["20", "30", "10"], "both moves");
        assert_eq!(
            tracker.change_server_list(&before("20", "30")),
            None,
            "nothing changes"
        );
        told(&mut tracker, settings::write_server_list(&first));
        assert_eq!(order(&tracker), ["20", "30", "10"], "the older one");
        told(&mut tracker, settings::write_server_list(&second));
        assert_eq!(order(&tracker), ["20", "30", "10"]);
        // Another device's list is taken as ever, be it one had before.
        told(&mut tracker, settings::write_server_list(&first));
        assert_eq!(order(&tracker), ["30", "10", "20"]);
    }

    /// A server dragged away and back: Discord's word of the first list,
    /// the same as the last, was taken for the last's, and the one between
    /// then showed for a moment.
    #[test]
    fn a_server_moved_away_and_back_stays_through_discords_word_of_each() {
        let guild = |id: &str| {
            json!({"id": id, "name": id, "joined_at": "2026-01-01T00:00:00+00:00",
                   "channels": [], "roles": []})
        };
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [guild("10"), guild("20"), guild("30")],
            "user_settings_proto": settings::write_server_order(&[&[10], &[20], &[30]]),
        });
        let order = |tracker: &Tracker| -> Vec<String> {
            tracker
                .servers
                .iter()
                .map(|server| server.id.clone())
                .collect()
        };
        let moves = |tracker: &mut Tracker, moved: &str, before: &str| {
            let change = settings::ListChange::Move {
                moved: moved.into(),
                before: Some(before.into()),
            };
            assert!(tracker.change_server_list(&change).is_some());
        };
        let (a, b) = (["30", "10", "20"], ["30", "20", "10"]);
        let told = |tracker: &mut Tracker, list: [&str; 3]| {
            let entries = list.map(|id| settings::Folder {
                servers: vec![id.into()],
                ..Default::default()
            });
            tracker.apply(
                &Event::UserSettingsProtoUpdate,
                &json!({"settings": {"type": 1, "proto": settings::write_server_list(&entries)},
                        "partial": true}),
            );
        };
        let start = || {
            let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
            moves(&mut tracker, "30", "10");
            assert_eq!(order(&tracker), a);
            tracker
        };
        let there_and_back = |tracker: &mut Tracker| {
            moves(tracker, "20", "10");
            assert_eq!(order(tracker), b);
            moves(tracker, "10", "20");
            assert_eq!(order(tracker), a);
        };

        // Word of each, all late, once and then twice over.
        for echoes in [vec![a, b, a], vec![a, a, b, b, a, a]] {
            let mut tracker = start();
            there_and_back(&mut tracker);
            for echo in echoes {
                told(&mut tracker, echo);
                assert_eq!(order(&tracker), a);
            }
            // Nothing waits any more: another device's is taken.
            told(&mut tracker, b);
            assert_eq!(order(&tracker), b);
        }

        // The first's before the other moves, and again after them.
        let mut tracker = start();
        told(&mut tracker, a);
        there_and_back(&mut tracker);
        for echo in [a, b, a] {
            told(&mut tracker, echo);
            assert_eq!(order(&tracker), a);
        }

        // All three sent as one, so told of once: after the wait, another
        // device's list is taken though this session made the same.
        let mut tracker = start();
        there_and_back(&mut tracker);
        told(&mut tracker, a);
        assert_eq!(order(&tracker), a);
        tracker.moves_until = Some(std::time::Instant::now());
        told(&mut tracker, b);
        assert_eq!(order(&tracker), b);
    }

    #[test]
    fn keeps_the_favorites_the_settings_hold() {
        use crate::favorites::{Favorite, Favorites};
        let favorites = |ids: &[&str]| Favorites {
            items: ids
                .iter()
                .map(|id| Favorite {
                    id: (*id).into(),
                    ..Favorite::default()
                })
                .collect(),
            rest: Vec::new(),
        };
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [],
            "user_settings_proto": crate::favorites::write(&favorites(&["30", "10"])),
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        assert_eq!(*tracker.snapshot().favorites, favorites(&["30", "10"]));
        let shared = tracker.snapshot().favorites;
        // Another field changing leaves them as they were, shared.
        tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 1, "proto": settings::write_server_order(&[&[30]])}, "partial": true}),
        );
        assert!(Arc::ptr_eq(&shared, &tracker.snapshot().favorites));
        tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 1, "proto": crate::favorites::write(&favorites(&["10"]))}, "partial": true}),
        );
        assert_eq!(*tracker.snapshot().favorites, favorites(&["10"]));
    }

    #[test]
    fn shows_the_status_the_settings_hold() {
        let away = CustomStatus {
            text: "Fixing the bridge".into(),
            emoji_name: Some("🔧".into()),
            ..Default::default()
        };
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "user_settings_proto": settings::encode_status(&settings::write_custom(&[], Some(&away), 1)),
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        assert_eq!(tracker.snapshot().custom_status, Some(away));
        // Kept whole, for the next change to start from.
        assert!(tracker.snapshot().status_settings.is_some());
        assert_eq!(tracker.snapshot().presence, "online");
        assert_eq!(
            tracker.own_presence(settings::Away::default())["activities"][0]["state"],
            "Fixing the bridge"
        );

        // Settings of another type say nothing of it; clearing it does.
        let cleared = settings::encode_status(&settings::write_custom(&[], None, 1));
        assert!(!tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 2, "proto": cleared}, "partial": true}),
        ));
        assert!(tracker.snapshot().custom_status.is_some());
        assert!(tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 1, "proto": cleared}, "partial": true}),
        ));
        assert_eq!(tracker.snapshot().custom_status, None);
        assert_eq!(
            tracker.own_presence(settings::Away::default())["activities"],
            json!([])
        );
    }

    /// The settings don't say a status's custom emoji moves; the server it's
    /// from does, and others see it move only when the presence says so.
    #[test]
    fn a_moving_status_emoji_is_sent_as_moving() {
        let shown = |id: &str| {
            let custom = CustomStatus {
                emoji_name: Some("blob".into()),
                emoji_id: Some(id.into()),
                ..Default::default()
            };
            let ready = json!({
                "user": {"id": "1", "username": "me"},
                "guilds": [{"id": "10", "properties": {"name": "Server", "owner_id": "2"},
                    "emojis": [{"id": "61", "name": "blob", "animated": true},
                               {"id": "62", "name": "calm"}]}],
                "user_settings_proto":
                    settings::encode_status(&settings::write_custom(&[], Some(&custom), 1)),
            });
            let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
            let presence = tracker.own_presence(settings::Away::default());
            (
                presence["activities"][0]["emoji"]["animated"] == true,
                tracker.snapshot().custom_status.unwrap().emoji_animated,
                tracker,
            )
        };
        let (sent, here, _) = shown("61");
        assert!(sent && here);
        let (sent, here, mut tracker) = shown("62");
        assert!(!sent && !here);
        // The servers' emoji changed: it's looked for again.
        tracker.apply(
            &Event::GuildEmojisUpdate,
            &json!({"guild_id": "10", "emojis": [{"id": "62", "name": "calm", "animated": true}]}),
        );
        assert!(tracker.snapshot().custom_status.unwrap().emoji_animated);
    }
}
