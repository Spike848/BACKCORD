//! Friends, requests, blocks, presences and members' names.

use super::*;

/// Relationship types: a friend, someone blocked, and friend requests to and
/// from this account.
const FRIEND: u64 = 1;
const BLOCKED: u64 = 2;
const INCOMING_REQUEST: u64 = 3;
const OUTGOING_REQUEST: u64 = 4;
/// The last one BACKCORD knows of: 5 and 6 are people Discord suggests.
const LAST_RELATIONSHIP: u64 = 6;

/// The activity type of a custom status.
const CUSTOM_ACTIVITY: u64 = 4;

impl Tracker {
    /// This account's roles in `guild`.
    pub(in crate::service) fn roles_in(&self, guild: &str) -> &[String] {
        self.my_roles.get(guild).map_or(&[][..], Vec::as_slice)
    }

    /// Whether `user` is this account's friend.
    pub(in crate::service) fn is_friend(&self, user: &str) -> bool {
        self.friends.iter().any(|friend| friend == user)
    }

    /// Who owns the group DM `channel`.
    pub(in crate::service) fn owner_of_group(&self, channel: &str) -> Option<&str> {
        self.private
            .iter()
            .find(|private| private.id == channel)
            .and_then(|private| private.owner.as_deref())
    }

    /// Whether `user` is one of the others in the group DM `channel`.
    pub(in crate::service) fn in_group(&self, channel: &str, user: &str) -> bool {
        self.private.iter().any(|private| {
            private.id == channel && private.recipients.iter().any(|known| known == user)
        })
    }

    pub(super) fn learn_user(&self, user: &Value) {
        self.write_names().learn_user(user);
    }

    /// Learns the user of a presence, which Discord sends whole when a
    /// friend changed their name, avatar, tag or looks, and else as an id
    /// alone; whether anything shown changed. A username with no display name
    /// beside it doesn't say whether they have one.
    pub(in crate::service) fn learn_presence_user(&self, user: &Value) -> bool {
        if user.as_object().is_none_or(|user| user.len() < 2)
            || (user.get("username").is_some() && user.get("global_name").is_none())
        {
            return false;
        }
        let mut names = self.write_names();
        let before = names.version();
        names.learn_user(user);
        names.version() != before
    }

    /// Notes a change of this account's own user or member, whatever of its
    /// profile it was: its kept profiles are out of date.
    pub(in crate::service) fn note_own_change(&self, event: &Event, data: &Value) {
        let user = match event {
            Event::UserUpdate => &data["id"],
            Event::GuildMemberUpdate => &data["user"]["id"],
            _ => return,
        };
        if user.as_str() == Some(self.me.as_str()) {
            self.write_names().own_changed();
        }
    }

    pub(super) fn people_sets(&self) -> &PeopleSets {
        self.people_sets.get_or_init(|| PeopleSets {
            in_private: self
                .private
                .iter()
                .flat_map(|private| private.recipients.iter().cloned())
                .collect(),
            shown: self
                .friends
                .iter()
                .cloned()
                .chain(
                    self.private
                        .iter()
                        .filter(|private| !private.group)
                        .filter_map(|private| private.recipients.first().cloned()),
                )
                .collect(),
        })
    }

    /// Learns someone's presence; returns whether it changed.
    pub(super) fn presence(&mut self, user: Option<&str>, data: &Value) -> bool {
        let Some(user) = user else {
            return false;
        };
        // The activities parsed once: the line under the name is the custom
        // status, else the first of them that has one, which
        // `member_list::activity` would parse them again for.
        let activities = activity::activities(&data["activities"]);
        let custom = data["activities"].as_array().is_some_and(|all| {
            all.iter()
                .any(|activity| activity["type"] == CUSTOM_ACTIVITY)
        });
        let line = if custom {
            member_list::activity(&data["activities"])
        } else {
            activities.iter().find_map(activity::Activity::line)
        };
        let presence = Known {
            presence: Presence::parse(data),
            clients: crate::platforms::learn(user, data),
            activity: line,
            activities,
        };
        // Compared where it's kept, and copied in only when it changed.
        if self.presences.get(user) == Some(&presence) {
            return false;
        }
        self.presences.insert(user.to_owned(), presence);
        self.people_generation += 1;
        true
    }

    /// A group DM's members by name, as Discord lists them.
    pub(in crate::service) fn group_members(&self, channel: &str) -> Option<Vec<ListedMember>> {
        let group = self
            .private
            .iter()
            .find(|private| private.id == channel && private.group)?;
        let names = self
            .names
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let people = std::iter::once(&self.me).chain(&group.recipients);
        let heading = format!("Members — {}", group.recipients.len() + 1);
        let mut members: Vec<_> = people
            .map(|user| {
                // MemberLists gives this account its own presence.
                let known = self.presences.get(user).cloned().unwrap_or_default();
                ListedMember {
                    user_id: user.clone(),
                    bot: names.is_bot(user),
                    name: names.user_name(user).unwrap_or("Discord user").to_owned(),
                    username: names.username(user).map(str::to_owned),
                    avatar: names.avatar(None, user),
                    decoration: names.decoration(None, user),
                    nameplate: names.nameplate(None, user),
                    style: names.style(None, user),
                    group: heading.clone(),
                    tag: names.server_tag(user).cloned(),
                    presence: known.presence,
                    color: None,
                    activity: known.activity,
                    activities: known.activities,
                    roles: Arc::default(),
                    timed_out_until: None,
                    group_icon: None,
                    role_icon: None,
                    boosting_since: None,
                }
            })
            .collect();
        // Each name lowercased once, not at each comparison.
        members.sort_by_cached_key(|member| (member.name.to_lowercase(), member.user_id.clone()));
        Some(members)
    }

    /// Learns a relationship object: a friend, or someone who no longer is one.
    pub(super) fn relationship(&mut self, relationship: &Value) {
        // Whatever it changes is in the lists of people, and the person it
        // carries may be learned for the first time.
        self.people_generation += 1;
        if relationship["user"].is_object() {
            self.learn_user(&relationship["user"]);
        }
        let Some(id) = relationship["id"]
            .as_str()
            .or_else(|| relationship["user_id"].as_str())
        else {
            let wanted = [("id", crate::changes::Shape::Text)];
            crate::changes::fields("relationship", relationship, &wanted);
            return;
        };
        // An update may leave out what hasn't changed.
        if let Some(ignored) = relationship["user_ignored"].as_bool() {
            self.ignored.retain(|user| user != id);
            if ignored {
                self.ignored.push(id.to_owned());
            }
        }
        if relationship.get("nickname").is_some() {
            match relationship["nickname"]
                .as_str()
                .filter(|nickname| !nickname.is_empty())
            {
                Some(nickname) => self.nicknames.insert(id.to_owned(), nickname.to_owned()),
                None => self.nicknames.remove(id),
            };
        }
        // When a friendship began, kept for friends alone: a request keeps
        // its own `since`, and a block needs none.
        let since = relationship["since"]
            .as_str()
            .and_then(crate::message::iso_ms);
        let Some(kind) = relationship["type"].as_u64() else {
            if let Some(since) = since
                && self.friends.iter().any(|friend| friend == id)
            {
                self.friends_since.insert(id.to_owned(), since);
            }
            return;
        };
        self.friends.retain(|friend| friend != id);
        self.people_sets = std::sync::OnceLock::new();
        self.blocked.retain(|blocked| blocked != id);
        self.requests.remove(id);
        if kind != FRIEND {
            self.friends_since.remove(id);
        }
        match kind {
            FRIEND => {
                self.friends.push(id.to_owned());
                self.people_sets = std::sync::OnceLock::new();
                if let Some(since) = since {
                    self.friends_since.insert(id.to_owned(), since);
                }
            }
            BLOCKED => {
                self.blocked.push(id.to_owned());
                self.forget_unheard_presence(id);
            }
            INCOMING_REQUEST | OUTGOING_REQUEST => {
                let spam = relationship["is_spam_request"].as_bool().unwrap_or(false);
                let since = relationship["since"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                self.requests
                    .insert(id.to_owned(), (kind == INCOMING_REQUEST, spam, since));
            }
            _ if kind > LAST_RELATIONSHIP => crate::changes::kind("relationship type", kind),
            _ => {}
        }
    }

    /// The lists of people a snapshot gives: those that stayed the same
    /// since the last are shared with it.
    pub(super) fn people(&self, names: &Names, kept: &mut Kept) -> People {
        // Nothing they're made from changed: all shared as they were. Each
        // person's name is looked up all the same, as building would, so
        // the names stay remembered and one learned since shows.
        // Users' own names alone: no server's member changes show in them.
        let version = names.version_in("");
        if let Some(made) = &kept.people
            && made.generation == self.people_generation
            && made.names == version
            && self.people_names(names).eq(made.shown.iter().copied())
            && let (
                Some((_, friends)),
                Some((_, friend_list)),
                Some((_, blocked)),
                Some((_, blocked_list)),
                Some((_, ignored)),
                Some((_, friend_requests)),
            ) = (
                &kept.friends,
                &kept.friend_list,
                &kept.blocked,
                &kept.blocked_list,
                &kept.ignored,
                &kept.friend_requests,
            )
        {
            return People {
                friends: friends.clone(),
                friend_list: friend_list.clone(),
                blocked: blocked.clone(),
                blocked_list: blocked_list.clone(),
                ignored: ignored.clone(),
                friend_requests: friend_requests.clone(),
                conversations: self.conversations(names, &mut kept.conversations),
            };
        }
        kept.people = Some(PeopleMade {
            generation: self.people_generation,
            names: version,
            shown: self.people_names(names).collect(),
        });
        let friends = shared(&mut kept.friends, fingerprint(&self.friends), || {
            self.friends.as_slice().into()
        });
        let blocked = shared(&mut kept.blocked, fingerprint(&self.blocked), || {
            self.blocked.as_slice().into()
        });
        let ignored = shared(&mut kept.ignored, fingerprint(&self.ignored), || {
            self.ignored.as_slice().into()
        });
        // What each list shows of a person, found as building it would, so
        // the names it uses stay remembered.
        // The avatar shown may be a local one (User PFP, Edit Users), which
        // changes only these counters.
        let overrides = (crate::people_plus::generation(), crate::larp::generation());
        let shown = |hasher: &mut DefaultHasher, user: &String| {
            (
                user,
                names.user_name(user),
                names.avatar_hash(user),
                overrides,
            )
                .hash(hasher);
        };
        let mut hasher = DefaultHasher::new();
        for user in &self.friends {
            shown(&mut hasher, user);
            (
                self.nicknames.get(user),
                self.friends_since.get(user),
                self.presences.get(user),
                names.decoration_sku(None, user),
            )
                .hash(&mut hasher);
        }
        let friend_list = shared(&mut kept.friend_list, hasher.finish(), || {
            self.friend_list(names).into()
        });
        let mut hasher = DefaultHasher::new();
        for user in &self.blocked {
            shown(&mut hasher, user);
            names.username(user).hash(&mut hasher);
        }
        let blocked_list = shared(&mut kept.blocked_list, hasher.finish(), || {
            self.blocked_list(names).into()
        });
        let mut hasher = DefaultHasher::new();
        for (user, request) in &self.requests {
            shown(&mut hasher, user);
            request.hash(&mut hasher);
        }
        let friend_requests = shared(&mut kept.friend_requests, hasher.finish(), || {
            self.friend_requests(names).into()
        });
        People {
            conversations: self.conversations(names, &mut kept.conversations),
            friends,
            friend_list,
            blocked,
            blocked_list,
            ignored,
            friend_requests,
        }
    }

    /// The fingerprints of the names of the friends, the blocked and those
    /// with requests, in that order; see [`name_print`]. A friend's Local Nickname comes
    /// before their name, as the friends list shows it, and the others'
    /// usernames after theirs, as their lists show them.
    fn people_names<'a>(&'a self, names: &'a Names) -> impl Iterator<Item = usize> + 'a {
        let friends = self.friends.iter().flat_map(|user| {
            [
                name_print(crate::local_names::of(user)),
                name_print(names.user_name(user)),
            ]
        });
        // A new username changes no version either.
        let others = self
            .blocked
            .iter()
            .chain(self.requests.keys())
            .flat_map(|user| {
                [
                    name_print(names.user_name(user)),
                    name_print(names.username(user)),
                ]
            });
        friends.chain(others)
    }

    /// Friend requests waiting for an answer, incoming then outgoing, the
    /// newest first.
    pub(super) fn friend_requests(&self, names: &Names) -> Vec<FriendRequest> {
        let mut requests: Vec<_> = self.requests.iter().collect();
        requests.sort_by(|(_, a), (_, b)| b.0.cmp(&a.0).then_with(|| b.2.cmp(&a.2)));
        requests
            .into_iter()
            .map(|(user, (incoming, spam, since))| FriendRequest {
                user_id: user.clone(),
                name: names.user_name(user).unwrap_or("Discord user").to_owned(),
                username: names.username(user).map(str::to_owned),
                avatar: names.avatar(None, user),
                incoming: *incoming,
                spam: *spam,
                since: crate::message::iso_ms(since),
            })
            .collect()
    }

    /// The friends by name, with what Discord says of each.
    pub(super) fn friend_list(&self, names: &Names) -> Vec<Friend> {
        let mut friends: Vec<Friend> = self
            .friends
            .iter()
            .map(|user| {
                let known = self.presences.get(user);
                let nickname = crate::local_names::of(user)
                    .map(str::to_owned)
                    .or_else(|| self.nicknames.get(user).cloned());
                Friend {
                    user_id: user.clone(),
                    name: nickname.clone().unwrap_or_else(|| {
                        names.user_name(user).unwrap_or("Discord user").to_owned()
                    }),
                    nickname,
                    since: self.friends_since.get(user).copied(),
                    avatar: names.avatar(None, user),
                    decoration: names.decoration(None, user),
                    presence: known.map(|known| known.presence),
                    activity: known.and_then(|known| known.activity.clone()),
                    activities: known
                        .map(|known| known.activities.clone())
                        .unwrap_or_default(),
                }
            })
            .collect();
        friends.sort_by_cached_key(|friend| (friend.name.to_lowercase(), friend.user_id.clone()));
        friends
    }

    /// Those this account blocked, by name.
    pub(super) fn blocked_list(&self, names: &Names) -> Vec<BlockedUser> {
        let mut blocked: Vec<BlockedUser> = self
            .blocked
            .iter()
            .map(|user| {
                let name = names.user_name(user).unwrap_or("Discord user");
                BlockedUser {
                    user_id: user.clone(),
                    name: name.to_owned(),
                    // Under their name only when it's a display name.
                    username: names
                        .username(user)
                        .filter(|username| *username != name)
                        .map(str::to_owned),
                    avatar: names.avatar(None, user),
                }
            })
            .collect();
        blocked.sort_by_cached_key(|user| (user.name.to_lowercase(), user.user_id.clone()));
        blocked
    }

    pub(super) fn learn_member(&mut self, guild: &str, member: &Value) {
        self.write_names().learn_member(guild, member);
        let user = member["user_id"]
            .as_str()
            .or_else(|| member["user"]["id"].as_str());
        if user == Some(self.me.as_str()) {
            self.unreads.learn_own_member(guild, member);
            self.marks_hold_until = 0;
            match member["pending"].as_bool() {
                Some(true) => {
                    self.my_pending.insert(guild.to_owned());
                }
                Some(false) => {
                    self.my_pending.remove(guild);
                }
                None => {}
            }
            if let Some(roles) = member["roles"].as_array() {
                let roles = roles
                    .iter()
                    .filter_map(|role| role.as_str().map(str::to_owned))
                    .collect();
                self.my_roles.insert(guild.to_owned(), roles);
            }
        }
    }

    /// `merged_members` lists members per guild, in the same order as `guilds`.
    pub(super) fn learn_members(&mut self, guilds: &Value, merged: &Value) {
        let guilds = guilds.as_array().into_iter().flatten();
        let merged = merged.as_array().into_iter().flatten();
        for (guild, members) in guilds.zip(merged) {
            let Some(guild) = guild["id"].as_str() else {
                continue;
            };
            for member in members.as_array().into_iter().flatten() {
                self.learn_member(guild, member);
            }
        }
    }

    pub(super) fn read_names(&self) -> std::sync::RwLockReadGuard<'_, Names> {
        self.names
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(super) fn write_names(&self) -> std::sync::RwLockWriteGuard<'_, Names> {
        self.names
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Something unread changed outside an event (a read here, marking
    /// unread): the next snapshot marks every server again.
    pub(in crate::service) fn marks_changed(&mut self) {
        self.marks_hold_until = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Someone unfriended is told of no more: their DM showed them as they
    /// were then, for good.
    #[test]
    fn a_friend_removed_shows_no_presence_left_behind() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "970003", "username": "ann"}],
            "relationships": [{"id": "970003", "type": 1}],
            "private_channels": [{"id": "20", "type": 1, "recipient_ids": ["970003"]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::PresenceUpdate,
            &json!({"user": {"id": "970003"}, "status": "online",
                    "client_status": {"web": "online"}}),
        );
        assert!(tracker.snapshot().conversations[0].presence.is_some());
        tracker.apply(
            &Event::RelationshipRemove,
            &json!({"id": "970003", "type": 1}),
        );
        assert_eq!(tracker.snapshot().conversations[0].presence, None);
        assert!(crate::platforms::of("970003").is_empty());
    }

    /// Someone who still shares a server is told of there: unfriending them
    /// leaves their presence. Blocked, with no server shared, it goes.
    #[test]
    fn a_friend_removed_keeps_the_presence_a_shared_server_tells_of() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": []}],
            "relationships": [{"id": "970013", "type": 1}, {"id": "970014", "type": 1}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::GuildMemberUpdate,
            &json!({"guild_id": "10", "roles": [], "user": {"id": "970013", "username": "ann"}}),
        );
        for user in ["970013", "970014"] {
            tracker.apply(
                &Event::PresenceUpdate,
                &json!({"user": {"id": user}, "status": "online", "activities": []}),
            );
        }
        tracker.apply(
            &Event::RelationshipRemove,
            &json!({"id": "970013", "type": 1}),
        );
        tracker.apply(&Event::RelationshipAdd, &json!({"id": "970014", "type": 2}));
        assert!(tracker.presences.contains_key("970013"));
        assert!(!tracker.presences.contains_key("970014"));
    }

    /// A friend's presence brings their new name, avatar and tag; an id
    /// alone, or a username with no display name beside it, changes nothing.
    #[test]
    fn a_presence_teaches_who_changed() {
        let ready = json!({"user": {"id": "1", "username": "me"}, "guilds": []});
        let tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let ann = json!({"id": "2", "username": "ann", "global_name": "Ann", "avatar": "a"});
        tracker.learn_user(&ann);
        assert!(!tracker.learn_presence_user(&json!({"id": "2"})));
        assert!(!tracker.learn_presence_user(&json!({"id": "2", "username": "ann"})));
        assert!(!tracker.learn_presence_user(&ann), "nothing new");
        let tagged = json!({
            "id": "2", "username": "ann", "global_name": "Anna", "avatar": "b",
            "primary_guild": {
                "identity_guild_id": "9", "identity_enabled": true, "tag": "CREW", "badge": "c",
            },
        });
        assert!(tracker.learn_presence_user(&tagged));
        let names = tracker.read_names();
        assert_eq!(names.user_name("2"), Some("Anna"));
        assert!(names.avatar(None, "2").contains("/avatars/2/b"));
        assert_eq!(names.server_tag("2").map(|tag| &*tag.text), Some("CREW"));
    }

    #[test]
    fn dms_show_their_persons_presence() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [
                {"id": "2", "username": "ann", "global_name": "Ann"},
                {"id": "3", "username": "cy"},
            ],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"]},
                {"id": "30", "type": 3, "recipient_ids": ["2", "3"], "name": "Group"},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        assert_eq!(
            tracker.snapshot().conversations[0].presence,
            None,
            "unknown until Discord says"
        );
        let away = json!({"user": {"id": "2"}, "status": "idle",
            "activities": [{"type": 4, "name": "Custom Status", "state": "making tea"}]});
        assert!(
            tracker.apply(&Event::PresenceUpdate, &away),
            "Ann's DM shows it"
        );
        assert!(
            !tracker.apply(&Event::PresenceUpdate, &away),
            "the same again changes nothing"
        );
        let snapshot = tracker.snapshot();
        let dm = snapshot
            .conversations
            .iter()
            .find(|dm| dm.id == "20")
            .unwrap();
        assert_eq!(dm.presence, Some(Presence::Idle));
        assert_eq!(dm.activity.as_deref(), Some("making tea"));
        let group = snapshot
            .conversations
            .iter()
            .find(|dm| dm.id == "30")
            .unwrap();
        assert_eq!(group.presence, None, "a group has no one person");
        // Someone with no one-to-one DM doesn't change the list.
        assert!(!tracker.apply(
            &Event::PresenceUpdate,
            &json!({"user": {"id": "3"}, "status": "online"})
        ));
    }

    #[test]
    fn every_presence_says_where_its_person_is_online() {
        let ready =
            json!({"user": {"id": "1", "username": "me"}, "users": [], "private_channels": []});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::ReadySupplemental,
            &json!({"merged_presences": {"friends": [], "guilds": [[
                {"user_id": "platforms-guild-a", "status": "online",
                 "client_status": {"desktop": "online", "mobile": "online"}},
            ]]}}),
        );
        let a = crate::platforms::of("platforms-guild-a");
        assert!(a.status(crate::platforms::Platform::Desktop).is_some());
        assert!(a.status(crate::platforms::Platform::Mobile).is_some());
        // A server's presence for someone with no DM nor list on screen.
        tracker.apply(
            &Event::PresenceUpdate,
            &json!({"guild_id": "10", "user": {"id": "platforms-guild-b"}, "status": "idle",
                    "client_status": {"web": "idle"}}),
        );
        assert_eq!(
            crate::platforms::of("platforms-guild-b").status(crate::platforms::Platform::Web),
            Some(crate::platforms::Status::Idle)
        );
    }

    #[test]
    fn a_dm_shows_the_presence_of_a_shared_server() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann"}, {"id": "3", "username": "cy"}],
            "private_channels": [{"id": "20", "type": 1, "recipient_ids": ["2"]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let presence = |tracker: &mut Tracker| tracker.snapshot().conversations[0].presence;
        tracker.apply(
            &Event::ReadySupplemental,
            &json!({"merged_presences": {"friends": [], "guilds": [[
                {"user_id": "2", "status": "idle"},
                {"user_id": "3", "status": "online"},
            ]]}}),
        );
        assert_eq!(presence(&mut tracker), Some(Presence::Idle));
        assert!(
            !tracker.presences.contains_key("3"),
            "nobody keeps the presence of a member with no DM"
        );
        assert!(tracker.apply(
            &Event::PresenceUpdate,
            &json!({"guild_id": "10", "user": {"id": "2"}, "status": "dnd"})
        ));
        assert_eq!(presence(&mut tracker), Some(Presence::DoNotDisturb));
        assert!(
            !tracker.apply(
                &Event::PresenceUpdate,
                &json!({"guild_id": "11", "user": {"id": "2"}, "status": "dnd"})
            ),
            "another server's copy changes nothing"
        );
        assert!(!tracker.apply(
            &Event::PresenceUpdate,
            &json!({"guild_id": "10", "user": {"id": "3"}, "status": "idle"})
        ));
        assert!(!tracker.presences.contains_key("3"));
        let row = |user: &str, status: &str| json!({"member": {"user": {"id": user}, "presence": {"status": status}}});
        assert!(
            tracker.apply(
                &Event::GuildMemberListUpdate,
                &json!({"guild_id": "10", "id": "everyone", "ops": [
                    {"op": "SYNC", "range": [0, 99], "items": [{"group": {"id": "online"}}, row("3", "online")]},
                    {"op": "UPDATE", "index": 4, "item": row("2", "online")},
                ]}),
            ),
            "a member list's row shows in the DM"
        );
        assert_eq!(presence(&mut tracker), Some(Presence::Online));
        assert!(!tracker.presences.contains_key("3"));
    }

    #[test]
    fn tracks_friend_requests_both_ways() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "relationships": [
                {"id": "2", "type": 1, "user": {"id": "2", "username": "ann"}},
                {"id": "3", "type": 3, "since": "2026-10-01T10:00:00+00:00",
                    "user": {"id": "3", "username": "bob"}},
                {"id": "4", "type": 4, "since": "2026-10-02T10:00:00+00:00",
                    "user": {"id": "4", "username": "cat"}},
                {"id": "5", "type": 3, "since": "2026-10-03T10:00:00+00:00",
                    "is_spam_request": true, "user": {"id": "5", "username": "spam"}},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let listed = |tracker: &mut Tracker| -> Vec<(String, bool, bool)> {
            tracker
                .snapshot()
                .friend_requests
                .iter()
                .map(|request| (request.name.clone(), request.incoming, request.spam))
                .collect()
        };
        assert_eq!(
            listed(&mut tracker),
            [
                ("spam".to_owned(), true, true),
                ("bob".to_owned(), true, false),
                ("cat".to_owned(), false, false),
            ],
            "those sent to this account first, the newest first"
        );

        // Accepting Bob's makes him a friend; Cat's is cancelled.
        tracker.apply(
            &Event::RelationshipAdd,
            &json!({"id": "3", "type": 1, "user": {"id": "3", "username": "bob"}}),
        );
        tracker.apply(&Event::RelationshipRemove, &json!({"id": "4", "type": 4}));
        tracker.apply(
            &Event::RelationshipUpdate,
            &json!({"id": "5", "nickname": "x"}),
        );
        assert_eq!(listed(&mut tracker), [("spam".to_owned(), true, true)]);
        assert_eq!(*tracker.snapshot().friends, ["2", "3"]);
        let friends: Vec<_> = tracker
            .snapshot()
            .friend_list
            .iter()
            .map(|friend| (friend.name.clone(), friend.presence))
            .collect();
        assert_eq!(
            friends,
            [("ann".to_owned(), None), ("bob".to_owned(), None)],
            "by name"
        );
        // A friend's presence changes the friends list, though there's no DM with them.
        assert!(tracker.apply(
            &Event::PresenceUpdate,
            &json!({"user": {"id": "3"}, "status": "idle", "activities": []}),
        ));
        assert_eq!(
            tracker.snapshot().friend_list[1].presence,
            Some(Presence::Idle)
        );

        // Blocking Ann ends the friendship, and her messages stop notifying.
        tracker.apply(&Event::RelationshipAdd, &json!({"id": "2", "type": 2}));
        assert_eq!(*tracker.snapshot().friends, ["3"]);
        assert_eq!(*tracker.snapshot().blocked, ["2"]);
        let blocked = &tracker.snapshot().blocked_list[0];
        assert_eq!(
            (blocked.name.as_str(), blocked.username.as_deref()),
            ("ann", None),
            "the blocked list names her, her username once"
        );
        let from =
            |author: &str| json!({"channel_id": "9", "author": {"id": author}, "content": "hi"});
        assert!(!tracker.notifies(&from("2")));
        tracker.apply(&Event::RelationshipRemove, &json!({"id": "2", "type": 2}));
        assert!(tracker.snapshot().blocked.is_empty());
        assert!(tracker.notifies(&from("2")));

        // Do Not Disturb silences everyone, until the status changes.
        tracker.status = DO_NOT_DISTURB.into();
        assert!(!tracker.notifies(&from("3")));
        tracker.status = "idle".into();
        assert!(tracker.notifies(&from("3")));
    }

    #[test]
    fn a_dm_follows_what_its_person_equips() {
        let ready = json!({
            "user": {"id": "1"},
            "users": [{"id": "2", "username": "ann"}],
            "private_channels": [{"id": "20", "type": 1, "recipient_ids": ["2"]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let dm = |tracker: &mut Tracker| tracker.snapshot().conversations[0].clone();
        assert_eq!(dm(&mut tracker).decoration, None);
        tracker.names.write().unwrap().learn_user(&json!({
            "id": "2", "username": "ann",
            "avatar_decoration_data": {"asset": "a", "sku_id": "77"},
            "collectibles": {"nameplate": {"sku_id": "88", "palette": "sky"}},
            "display_name_styles": {"font_id": 3, "effect_id": 1, "colors": [1]},
        }));
        let equipped = dm(&mut tracker);
        assert!(
            equipped
                .decoration
                .as_deref()
                .is_some_and(|url| url.contains("/collectibles-shop/77/"))
        );
        let plate = equipped.nameplate.as_ref().unwrap();
        assert!(plate.picture.contains("/collectibles-shop/88/"));
        assert_eq!(equipped.style.map(|style| style.font), Some(3));
    }

    #[test]
    fn snapshots_share_the_people_until_a_presence_or_a_name_changes() {
        let ready = json!({
            "user": {"id": "1"},
            "users": [{"id": "2", "username": "ann"}, {"id": "3", "username": "bob"}],
            "relationships": [
                {"id": "2", "type": 1},
                {"id": "3", "type": 2},
                {"id": "5", "type": 3, "since": "2026-01-01T00:00:00+00:00",
                 "user": {"id": "5", "username": "eve"}},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let first = tracker.snapshot();
        let same = tracker.snapshot();
        assert!(Arc::ptr_eq(&first.friends, &same.friends));
        assert!(Arc::ptr_eq(&first.friend_list, &same.friend_list));
        assert!(Arc::ptr_eq(&first.blocked, &same.blocked));
        assert!(Arc::ptr_eq(&first.blocked_list, &same.blocked_list));
        assert!(Arc::ptr_eq(&first.ignored, &same.ignored));
        assert!(Arc::ptr_eq(&first.friend_requests, &same.friend_requests));

        // A friend's presence shows in the next snapshot.
        tracker.apply(
            &Event::PresenceUpdate,
            &json!({"user": {"id": "2"}, "status": "dnd",
                    "activities": [{"type": 0, "name": "Chess"}]}),
        );
        let busy = tracker.snapshot();
        assert_eq!(busy.friend_list[0].presence, Some(Presence::DoNotDisturb));
        assert!(!Arc::ptr_eq(&first.friend_list, &busy.friend_list));
        assert!(Arc::ptr_eq(
            &busy.friend_list,
            &tracker.snapshot().friend_list
        ));

        // A friend added unknown, then learned elsewhere, which changes no
        // version: their name shows all the same.
        tracker.apply(&Event::RelationshipAdd, &json!({"id": "4", "type": 1}));
        let added = tracker.snapshot();
        let name = |snapshot: &Snapshot, user: &str| {
            let friend = snapshot
                .friend_list
                .iter()
                .find(|friend| friend.user_id == user);
            friend.unwrap().name.clone()
        };
        assert_eq!(name(&added, "4"), "Discord user");
        tracker
            .write_names()
            .learn_user(&json!({"id": "4", "username": "dee", "global_name": "Dee"}));
        let learned = tracker.snapshot();
        assert_eq!(name(&learned, "4"), "Dee");
        assert!(Arc::ptr_eq(
            &learned.friend_list,
            &tracker.snapshot().friend_list
        ));

        // A known person's new name shows in each list they're in.
        for (user, name) in [("3", "Bobby"), ("5", "Evie")] {
            tracker
                .write_names()
                .learn_user(&json!({"id": user, "username": "x", "global_name": name}));
        }
        let renamed = tracker.snapshot();
        assert_eq!(renamed.blocked_list[0].name, "Bobby");
        assert_eq!(renamed.friend_requests[0].name, "Evie");

        // A new username alone changes no version, and shows all the same.
        tracker
            .write_names()
            .learn_user(&json!({"id": "3", "username": "robert", "global_name": "Bobby"}));
        let blocked = tracker.snapshot().blocked_list;
        assert_eq!(blocked[0].username.as_deref(), Some("robert"));
    }

    /// Kinds of relationships and channels Discord added are noted by number,
    /// those BACKCORD knows and doesn't show aren't.
    #[test]
    fn kinds_newer_than_backcord_are_noted() {
        crate::changes::on_this_thread_alone();
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "970003", "username": "ann"}],
            "relationships": [{"id": "970003", "type": 6}, {"id": "970004", "type": 12}],
            "private_channels": [{"id": "20", "type": 1, "recipient_ids": ["970003"]}],
            "guilds": [{
                "id": "10",
                "properties": {"name": "Test"},
                "roles": [{"id": "10", "name": "@everyone", "permissions": "0", "position": 0}],
                "channels": [
                    {"id": "11", "name": "rules", "type": 0, "position": 0},
                    {"id": "12", "name": "hub", "type": 14, "position": 1},
                    {"id": "13", "name": "new", "type": 40, "position": 2},
                ],
            }],
        });
        let _tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let mut noted: Vec<String> = crate::changes::list()
            .iter()
            .map(|change| change.what.detail())
            .collect();
        noted.sort();
        assert_eq!(noted, ["channel type 40", "relationship type 12"]);
    }
}
