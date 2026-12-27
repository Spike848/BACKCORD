//! Which messages and reactions notify.

use super::*;

impl Tracker {
    /// Whether a new message should notify this account; see [`Self::verdict`].
    #[cfg(test)]
    pub(in crate::service) fn notifies(&self, message: &Value) -> bool {
        self.verdict(message).notify
    }

    /// What a new message does: whether it notifies this account, and why.
    /// Message requests, spam, people blocked and people silenced
    /// ([`crate::notify_rules`]) never notify, and while the status is Do
    /// Not Disturb only what Bypass Do Not Disturb lets through does.
    /// Someone watched always notifies; else the account's settings decide,
    /// without the mentions Anti Ping takes away, and One Ping per DM holds
    /// back a DM's messages while it's unread. A keyword of Keyword Notify
    /// notifies as a mention, and is told even when nothing notifies, for
    /// its list. What Mute Topics mutes ([`crate::quiet_topics`]) notifies only
    /// for someone watched or a keyword, and One Ping per DM waits for the
    /// first it doesn't mute. One sent with `@silent` notifies nobody, but
    /// still counts as unread.
    pub(in crate::service) fn verdict(&self, message: &Value) -> Verdict {
        crate::quiet_topics::saw(message);
        let rules = crate::notify_rules::current();
        let channel = message["channel_id"].as_str().unwrap_or_default();
        let guild = message["guild_id"].as_str();
        let author = message["author"]["id"].as_str().unwrap_or_default();
        let unwanted = self
            .blocked
            .iter()
            .chain(&self.ignored)
            .any(|hushed| hushed == author)
            || self
                .private
                .iter()
                .any(|private| private.id == channel && (private.request || private.spam));
        if unwanted
            || rules.silenced(author)
            || !crate::message::written(message["type"].as_u64().unwrap_or_default())
        {
            return Verdict::default();
        }
        let keyword = rules.keyword(message, &self.me);
        let told = Verdict {
            keyword,
            ..Verdict::default()
        };
        if author == self.me {
            return told;
        }
        let flags = message["flags"].as_u64().unwrap_or_default();
        if flags & crate::api::SUPPRESS_NOTIFICATIONS != 0 {
            return told;
        }
        let server = guild.and_then(|guild| self.servers.iter().find(|server| server.id == guild));
        let known = server.and_then(|server| server.channel(channel));
        let thread = known.and_then(|known| known.thread.as_deref());
        // A thread notifies as its channel does, unless it says otherwise.
        let place = match (thread, known) {
            (Some(_), Some(known)) => known.parent.as_deref().unwrap_or(channel),
            _ => channel,
        };
        let bypass = self.status == DO_NOT_DISTURB;
        if bypass && !rules.bypasses(author, channel, Some(place), guild) {
            return told;
        }
        let category = server
            .and_then(|server| server.channel(place))
            .filter(|known| known.thread.is_none())
            .and_then(|known| known.parent.as_deref());
        let ping_quieted = rules.quiets_ping(guild, author);
        let notify = rules.watched(author)
            || keyword
            || self.unreads.notifies(
                message,
                &self.me,
                &self.my_roles,
                (place, category, thread),
                !ping_quieted,
            ) && !self
                .private
                .iter()
                .find(|private| private.id == channel)
                .is_some_and(|private| {
                    let mentioned = message["mentions"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|user| user["id"] == self.me.as_str());
                    let (_, unread, _, read) = self.unreads.private_marks(channel);
                    let unread = unread && !crate::quiet_topics::all_quieted(channel, read);
                    rules.holds_back(author, private.group, unread, mentioned)
                });
        let called = !ping_quieted
            && guild.is_some_and(|guild| {
                self.unreads
                    .calls_on(guild, message, self.my_roles.get(guild))
            });
        let quieted = notify
            && !keyword
            && !rules.watched(author)
            && crate::quiet_topics::quiets(message, &self.me, place, called);
        if notify && guild.is_none() {
            let (_, unread, _, read) = self.unreads.private_marks(channel);
            crate::quiet_topics::told(channel, quieted, read, unread);
        }
        let notify = notify && !quieted;
        Verdict {
            notify,
            keyword,
            bypass: bypass && notify,
            ping_quieted,
        }
    }

    /// Whether a MESSAGE_REACTION_ADD notifies this account: someone else's
    /// reaction to its message, in a DM unless its settings let all
    /// reactions notify, from nobody it blocked, outside message requests
    /// and what's muted, and not in Do Not Disturb.
    pub(in crate::service) fn notifies_reaction(&self, reaction: &Value) -> bool {
        let user = reaction["user_id"].as_str().unwrap_or_default();
        let channel = reaction["channel_id"].as_str().unwrap_or_default();
        let in_dm = reaction["guild_id"].as_str().is_none();
        let wanted = match self.reaction_notifications {
            settings::REACTIONS_ALL => true,
            settings::REACTIONS_ONLY_DMS => in_dm,
            _ => false,
        };
        wanted
            && self.status != DO_NOT_DISTURB
            && reaction["message_author_id"].as_str() == Some(self.me.as_str())
            && user != self.me
            && !crate::notify_rules::silenced(user)
            && !self
                .blocked
                .iter()
                .chain(&self.ignored)
                .any(|hushed| hushed == user)
            && !self
                .private
                .iter()
                .any(|private| private.id == channel && (private.request || private.spam))
            && !self.place_muted(reaction["guild_id"].as_str(), channel)
    }

    /// Whether `channel`, a DM without `guild`, is muted: itself, or through
    /// its server, its category, or for a thread its channel.
    fn place_muted(&self, guild: Option<&str>, channel: &str) -> bool {
        let Some(guild) = guild else {
            return self.unreads.private_marks(channel).0;
        };
        if self.unreads.server_muted(guild) {
            return true;
        }
        let Some(server) = self.servers.iter().find(|server| server.id == guild) else {
            return false;
        };
        let muted =
            |known: &ready::Channel| self.unreads.channel(guild, known, ready::Access::Join).0;
        server.channel(channel).is_some_and(|known| {
            muted(known)
                || known.thread.is_some()
                    && known
                        .parent
                        .as_deref()
                        .and_then(|parent| server.channel(parent))
                        .is_some_and(muted)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What someone ignored or blocked writes is unread but calls on
    /// nobody, and their reactions notify of nothing; whoever writes next
    /// counts again.
    #[test]
    fn someone_ignored_or_blocked_never_notifies_nor_counts_as_a_mention() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [],
            "relationships": [{"id": "970021", "type": 2}],
            "private_channels": [
                {"id": "30", "type": 3, "recipient_ids": ["970020", "970021", "970022"],
                 "last_message_id": "100"},
            ],
            "read_state": {"entries": [{"id": "30", "last_message_id": "100"}]},
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::RelationshipUpdate,
            &json!({"id": "970020", "type": 0, "user_ignored": true}),
        );
        let said = |id: &str, author: &str| {
            json!({"id": id, "channel_id": "30", "type": 0, "author": {"id": author},
                "content": "hi", "mentions": [{"id": "1"}]})
        };
        let reacted = |user: &str| {
            json!({"user_id": user, "channel_id": "30", "message_id": "9",
                "message_author_id": "1", "emoji": {"name": "👍", "id": null}})
        };
        for (id, author) in [("200", "970020"), ("201", "970021")] {
            assert!(!tracker.notifies(&said(id, author)));
            assert!(!tracker.notifies_reaction(&reacted(author)));
            tracker.apply(&Event::MessageCreate, &said(id, author));
            let (_, unread, mentions, _) = tracker.unreads.private_marks("30");
            assert_eq!((unread, mentions), (true, 0), "{author}");
        }
        assert!(tracker.notifies(&said("202", "970022")));
        assert!(tracker.notifies_reaction(&reacted("970022")));
        tracker.apply(&Event::MessageCreate, &said("202", "970022"));
        assert_eq!(tracker.unreads.private_marks("30").2, 1);
    }

    /// `@silent` keeps a message from notifying, a mention too, while its
    /// conversation still turns unread.
    #[test]
    fn a_silent_message_is_unread_but_does_not_notify() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["5"], "last_message_id": "100"},
            ],
            "read_state": {"entries": [
                {"id": "20", "last_message_id": "100", "mention_count": 0},
            ], "partial": false},
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let said = |flags: u64| {
            json!({"id": "200", "channel_id": "20", "type": 0, "flags": flags,
                "author": {"id": "5"}, "content": "hi", "mentions": [{"id": "1"}]})
        };
        assert!(tracker.notifies(&said(0)));
        // Another flag, a link's previews hidden, changes nothing.
        assert!(tracker.notifies(&said(1 << 2)));
        let silent = said(1 << 12);
        assert!(!tracker.notifies(&silent));
        tracker.apply(&Event::MessageCreate, &silent);
        assert!(tracker.unreads.private_marks("20").1, "still unread");
    }

    #[test]
    fn people_chosen_notify_always_never_or_once_per_dm() {
        use crate::notify_rules::{NotifyRules, OnePing, set};
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "general", "type": 0, "position": 0},
            ]}],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"], "last_message_id": "100"},
                {"id": "30", "type": 3, "recipient_ids": ["2", "3"], "last_message_id": "100"},
            ],
            "read_state": {"entries": [
                {"id": "20", "last_message_id": "100", "mention_count": 0},
                {"id": "30", "last_message_id": "100", "mention_count": 0},
            ], "partial": false},
            "user_guild_settings": {"entries": [
                {"guild_id": "10", "muted": true, "message_notifications": 2, "channel_overrides": []},
            ]},
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let said = |id: u64, channel: &str, author: &str, mention: bool| {
            let mut message = json!({"id": id.to_string(), "channel_id": channel, "type": 0,
                "author": {"id": author}, "content": "hi", "mentions": []});
            if channel == "11" {
                message["guild_id"] = json!("10");
            }
            if mention {
                message["mentions"] = json!([{"id": "1"}]);
            }
            message
        };
        // The server is muted and set to nothing, but someone watched notifies.
        assert!(!tracker.notifies(&said(200, "11", "2", true)));
        set(NotifyRules {
            watched: vec!["2".into()],
            silenced: vec!["3".into()],
            ..NotifyRules::default()
        });
        assert!(tracker.notifies(&said(200, "11", "2", false)));
        // Someone silenced doesn't, even mentioning this account, nor makes
        // the group unread or counts as a mention there.
        assert!(!tracker.notifies(&said(201, "30", "3", true)));
        tracker.apply(&Event::MessageCreate, &said(201, "30", "3", true));
        let (_, unread, mentions, _) = tracker.unreads.private_marks("30");
        assert!(!unread && mentions == 0);
        tracker.apply(&Event::MessageCreate, &said(202, "30", "2", false));
        assert!(tracker.unreads.private_marks("30").1, "others' do");

        // One Ping per DM: the first message after reading notifies, the
        // next waits for the DM to be read, but for a mention.
        set(NotifyRules {
            one_ping: Some(OnePing {
                dms: true,
                groups: true,
                mentions: true,
                excluded: vec![],
            }),
            ..NotifyRules::default()
        });
        assert!(tracker.notifies(&said(300, "20", "2", false)));
        tracker.apply(&Event::MessageCreate, &said(300, "20", "2", false));
        assert!(!tracker.notifies(&said(301, "20", "2", false)));
        assert!(tracker.notifies(&said(301, "20", "2", true)));
        tracker.apply(
            &Event::MessageAck,
            &json!({"channel_id": "20", "message_id": "300", "mention_count": 0}),
        );
        assert!(tracker.notifies(&said(302, "20", "2", false)));
        // Someone excluded always notifies.
        assert!(!tracker.notifies(&said(303, "30", "2", false)));
        set(NotifyRules {
            one_ping: Some(OnePing {
                dms: true,
                groups: true,
                mentions: false,
                excluded: vec!["2".into()],
            }),
            ..NotifyRules::default()
        });
        assert!(tracker.notifies(&said(303, "30", "2", false)));
        set(NotifyRules::default());
    }

    #[test]
    fn bypass_anti_ping_and_keywords_decide_as_chosen() {
        use crate::notify_rules::{AntiPing, Bypass, Keywords, NotifyRules, set};
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [
                {"id": "10", "properties": {"name": "Test"}, "channels": [
                    {"id": "11", "name": "general", "type": 0, "position": 0},
                ]},
                {"id": "40", "properties": {"name": "Friends"}, "channels": [
                    {"id": "41", "name": "chat", "type": 0, "position": 0},
                ]},
            ],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"], "last_message_id": "100"},
            ],
            "read_state": {"entries": [
                {"id": "11", "last_message_id": "100", "mention_count": 0},
                {"id": "20", "last_message_id": "100", "mention_count": 0},
            ], "partial": false},
            "user_guild_settings": {"entries": [
                {"guild_id": "10", "muted": false, "message_notifications": 1, "channel_overrides": []},
                {"guild_id": "40", "muted": false, "message_notifications": 1, "channel_overrides": []},
            ]},
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let said = |id: u64, channel: &str, author: &str, mention: bool, content: &str| {
            let mut message = json!({"id": id.to_string(), "channel_id": channel, "type": 0,
                "author": {"id": author}, "content": content, "mentions": []});
            match channel {
                "11" => message["guild_id"] = json!("10"),
                "41" => message["guild_id"] = json!("40"),
                _ => {}
            }
            if mention {
                message["mentions"] = json!([{"id": "1"}]);
            }
            message
        };
        // Anti Ping: a server's mentions are quiet, but in a server or from
        // someone let through, and in DMs.
        set(NotifyRules {
            anti_ping: Some(AntiPing {
                servers: vec!["40".into()],
                users: vec!["7".into()],
            }),
            ..NotifyRules::default()
        });
        let pinged = tracker.verdict(&said(200, "11", "2", true, "hi"));
        assert!(!pinged.notify && pinged.ping_quieted);
        assert!(tracker.notifies(&said(201, "11", "7", true, "hi")));
        assert!(tracker.notifies(&said(202, "41", "2", true, "hi")));
        assert!(tracker.notifies(&said(203, "20", "2", false, "hi")));
        // Its badge counts only those let through.
        let mentions = |tracker: &Tracker| {
            let server = tracker
                .servers
                .iter()
                .find(|server| server.id == "10")
                .unwrap();
            let channel = server.channel("11").unwrap();
            tracker
                .unreads
                .channel("10", channel, ready::Access::Join)
                .2
        };
        tracker.apply(&Event::MessageCreate, &said(200, "11", "2", true, "hi"));
        assert_eq!(mentions(&tracker), 0);
        tracker.apply(&Event::MessageCreate, &said(201, "11", "7", true, "hi"));
        assert_eq!(mentions(&tracker), 1);
        set(NotifyRules::default());
        assert_eq!(mentions(&tracker), 2, "off, Discord's count shows");

        // Do Not Disturb: nothing notifies but what Bypass lets through, as
        // the settings say.
        tracker.status = DO_NOT_DISTURB.into();
        assert!(!tracker.notifies(&said(300, "20", "2", false, "hi")));
        set(NotifyRules {
            bypass: Some(Bypass {
                users: vec!["2".into()],
                channels: vec!["11".into()],
                servers: vec![],
            }),
            ..NotifyRules::default()
        });
        let through = tracker.verdict(&said(300, "20", "2", false, "hi"));
        assert!(through.notify && through.bypass);
        assert!(tracker.notifies(&said(301, "11", "3", true, "hi")));
        assert!(
            !tracker.notifies(&said(302, "11", "3", false, "hi")),
            "no mention"
        );
        assert!(!tracker.notifies(&said(303, "41", "3", true, "hi")));

        // Keyword Notify: a keyword notifies as a mention would, and in Do
        // Not Disturb, or one's own, goes only to the list.
        let (keywords, _) = Keywords::new("deploy", "", false);
        set(NotifyRules {
            keywords: Some(keywords),
            ..NotifyRules::default()
        });
        let busy = tracker.verdict(&said(400, "11", "3", false, "Deploy now"));
        assert!(busy.keyword && !busy.notify);
        tracker.status = "online".into();
        let free = tracker.verdict(&said(400, "11", "3", false, "Deploy now"));
        assert!(free.keyword && free.notify && !free.bypass);
        assert!(!tracker.notifies(&said(401, "11", "3", false, "Deployed")));
        let own = tracker.verdict(&said(402, "11", "1", false, "deploy"));
        assert!(own.keyword && !own.notify);
        set(NotifyRules::default());
    }

    /// Mute Topics: quiet but for someone watched, a keyword and one's name,
    /// with one's own replies followed too.
    #[test]
    fn a_muted_topic_notifies_of_nothing_but_what_was_asked_for() {
        use crate::notify_rules::{Keywords, NotifyRules, set};
        use crate::quiet_topics::{self, Conversation, QuietTopics};
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [],
            "private_channels": [{"id": "20", "type": 1, "recipient_ids": ["2"]}],
        });
        let tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let said = |id: u64, author: &str, of: u64, content: &str| {
            json!({"id": id.to_string(), "channel_id": "20", "type": 19,
                "author": {"id": author}, "content": content, "mentions": [],
                "message_reference": {"message_id": of.to_string()}})
        };
        assert!(tracker.notifies(&said(201, "2", 200, "yes")));
        quiet_topics::set(QuietTopics {
            conversations: vec![Conversation {
                channel: 20,
                root: 200,
                until: crate::service::now_ms() + 3_600_000,
            }],
            ..QuietTopics::default()
        });
        assert!(!tracker.notifies(&said(201, "2", 200, "yes")));
        assert!(!tracker.notifies(&said(202, "1", 201, "no")), "its own");
        assert!(!tracker.notifies(&said(203, "2", 202, "why?")), "under it");
        assert!(tracker.notifies(&said(204, "2", 203, "<@1> why?")));
        assert!(tracker.notifies(&said(205, "2", 150, "lunch?")));
        set(NotifyRules {
            keywords: Some(Keywords::new("deploy", "", false).0),
            ..NotifyRules::default()
        });
        assert!(tracker.notifies(&said(206, "2", 203, "deploy")));
        set(NotifyRules {
            watched: vec!["2".into()],
            ..NotifyRules::default()
        });
        assert!(tracker.notifies(&said(207, "2", 203, "so")));
        set(NotifyRules::default());
        quiet_topics::set(QuietTopics::default());
    }

    /// One Ping per DM tells of the first message Mute Topics doesn't mute,
    /// though those it did left the DM unread; then holds back the next.
    #[test]
    fn one_ping_waits_for_the_first_message_not_muted() {
        use crate::notify_rules::{Keywords, NotifyRules, OnePing, set};
        use crate::quiet_topics::{self, QuietTopics};
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"], "last_message_id": "100"},
            ],
            "read_state": {"entries": [
                {"id": "20", "last_message_id": "100", "mention_count": 0},
            ], "partial": false},
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let mut comes = |id: u64, content: &str| {
            let message = json!({"id": id.to_string(), "channel_id": "20", "type": 0,
                "author": {"id": "2"}, "content": content, "mentions": []});
            let notifies = tracker.notifies(&message);
            tracker.apply(&Event::MessageCreate, &message);
            notifies
        };
        set(NotifyRules {
            one_ping: Some(OnePing {
                dms: true,
                groups: true,
                mentions: false,
                excluded: vec![],
            }),
            ..NotifyRules::default()
        });
        let muted = || QuietTopics {
            words: vec![(20, Keywords::new("football", "", false).0)],
            ..QuietTopics::default()
        };
        quiet_topics::set(muted());
        assert!(!comes(101, "football"));
        assert!(!comes(102, "football again"));
        assert!(comes(103, "are you there?"), "the one ping");
        assert!(!comes(104, "hello?"), "held back");
        assert!(!comes(105, "football"));
        assert!(!comes(106, "hello?"), "it was told of before");
        quiet_topics::set(QuietTopics::default());
        set(NotifyRules::default());
    }

    /// A role's ping and @everyone notify over what's muted, unless the
    /// server's settings suppress them.
    #[test]
    fn a_role_and_everyone_are_told_of_over_a_muted_topic() {
        use crate::notify_rules::Keywords;
        use crate::quiet_topics::{self, QuietTopics};
        for suppressed in [false, true] {
            let ready = json!({
                "user": {"id": "1", "username": "me"},
                "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                    {"id": "11", "name": "general", "type": 0, "position": 0},
                ]}],
                "user_guild_settings": {"entries": [
                    {"guild_id": "10", "muted": false, "message_notifications": 0,
                        "suppress_everyone": suppressed, "suppress_roles": suppressed,
                        "channel_overrides": []},
                ]},
            });
            let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
            tracker.my_roles.insert("10".into(), vec!["7".into()]);
            let said = |everyone: bool, role: &str| {
                json!({"id": "200", "channel_id": "11", "guild_id": "10", "type": 0,
                    "author": {"id": "2"}, "content": "football", "mentions": [],
                    "mention_everyone": everyone, "mention_roles": [role]})
            };
            quiet_topics::set(QuietTopics {
                words: vec![(11, Keywords::new("football", "", false).0)],
                ..QuietTopics::default()
            });
            assert!(!tracker.notifies(&said(false, "8")), "another's role");
            assert_eq!(tracker.notifies(&said(false, "7")), !suppressed);
            assert_eq!(tracker.notifies(&said(true, "8")), !suppressed);
        }
        quiet_topics::set(QuietTopics::default());
    }

    #[test]
    fn reactions_in_a_muted_place_notify_of_nothing() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "4", "type": 4, "position": 0},
                {"id": "11", "type": 0, "position": 0},
                {"id": "12", "type": 0, "position": 1, "parent_id": "4"},
            ]}],
            "user_guild_settings": {"entries": [
                {"guild_id": "10", "channel_overrides": [{"channel_id": "4", "muted": true}]},
                {"guild_id": null, "channel_overrides": [{"channel_id": "50", "muted": true}]},
            ]},
        });
        let tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let notifies = |channel: &str, guild: Option<&str>| {
            let mut data = json!({"user_id": "2", "channel_id": channel, "message_id": "9",
                "message_author_id": "1", "emoji": {"name": "👍", "id": null}});
            if let Some(guild) = guild {
                data["guild_id"] = json!(guild);
            }
            tracker.notifies_reaction(&data)
        };
        assert!(notifies("11", Some("10")));
        assert!(!notifies("12", Some("10")), "its category is muted");
        assert!(notifies("40", None));
        assert!(!notifies("50", None));
    }

    #[test]
    fn reactions_to_its_messages_notify_as_its_settings_say() {
        let ready = json!({"user": {"id": "1", "username": "me"}, "guilds": []});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let reaction = |user: &str, author: &str, guild: Option<&str>| {
            let mut data = json!({"user_id": user, "channel_id": "5", "message_id": "9",
                "message_author_id": author, "emoji": {"name": "👍", "id": null}});
            if let Some(guild) = guild {
                data["guild_id"] = json!(guild);
            }
            data
        };
        assert!(tracker.notifies_reaction(&reaction("2", "1", Some("10"))));
        assert!(tracker.notifies_reaction(&reaction("2", "1", None)));
        assert!(
            !tracker.notifies_reaction(&reaction("2", "3", None)),
            "not its message"
        );
        assert!(
            !tracker.notifies_reaction(&reaction("1", "1", None)),
            "its own"
        );
        let set = |tracker: &mut Tracker, kind| {
            tracker.apply(
                &Event::UserSettingsProtoUpdate,
                &json!({"settings": {"type": 1, "proto":
                    settings::write_reaction_notifications("", kind)}, "partial": true}),
            );
        };
        set(&mut tracker, settings::REACTIONS_ONLY_DMS);
        assert!(!tracker.notifies_reaction(&reaction("2", "1", Some("10"))));
        assert!(tracker.notifies_reaction(&reaction("2", "1", None)));
        set(&mut tracker, settings::REACTIONS_NEVER);
        assert!(!tracker.notifies_reaction(&reaction("2", "1", None)));
        // Another top-level field changing leaves it as it was.
        tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 1, "proto":
                settings::write_server_order(&[&[30]])}, "partial": true}),
        );
        assert!(!tracker.notifies_reaction(&reaction("2", "1", None)));
    }
}
