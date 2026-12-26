//! Discord's own notices in a chat, worded as its client words them.

use super::*;

/// How long a call lasted, as Discord says it.
fn lasted(ms: u64) -> String {
    let minutes = (ms + 30_000) / 60_000;
    match minutes {
        0 => "a few seconds".into(),
        1 => "a minute".into(),
        2..45 => format!("{minutes} minutes"),
        45..90 => "an hour".into(),
        _ => format!("{} hours", (minutes + 30) / 60),
    }
}

/// What a notice in place of a message tells of, as Discord's client marks
/// it with an icon and links.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Notice {
    /// Its author pinned a message, by id, which the notice links to.
    Pinned(Option<String>),
    Joined,
    ThreadStarted,
    /// A call, as kept before BACKCORD knew who took part.
    Call,
    /// A closed poll, as kept before BACKCORD read its results.
    PollResult,
    /// A closed poll and how it went.
    PollClosed(Box<PollClosed>),
    /// A call: who took part, by id, and how long it lasted once it ended.
    Called {
        participants: Vec<String>,
        lasted: Option<String>,
    },
    /// Its author added someone to the group or thread.
    Added(Named),
    /// Its author removed someone from the group or thread.
    Removed(Named),
    /// Its author left the group or thread.
    Left,
    Renamed,
    IconChanged,
    /// Its author boosted the server, which reached this level, if any.
    Boosted(Option<u8>),
    /// An announcement channel was followed into this one.
    Followed,
    DiscoveryRemoved,
    DiscoveryRelisted,
    DiscoveryWarning,
    /// AutoMod flagged its author's message.
    AutoMod,
    /// Its author joined or renewed a role subscription.
    Subscribed,
    StageStarted,
    StageEnded,
    Speaker,
    RaisedHand,
    StageTopic,
    /// Its author turned the server's security actions on, until this
    /// time (milliseconds since the Unix epoch) when Discord says.
    SecurityOn(Option<u64>),
    SecurityOff,
    Raid,
    FalseAlarm,
    /// Its author bought one of the server's products.
    Purchased,
    /// Its author upgraded an app or their streaming for the server.
    Upgraded,
    /// Discord's reminder to invite people to a new server.
    InviteReminder,
    /// The message a thread was started from is gone.
    StarterMissing,
    /// An application to join a server was approved, rejected or withdrawn.
    JoinRequest,
    /// AutoMod's word of a raid, or of its activity alerts.
    Incident,
    /// Its author resolved a report to the moderators by timing out,
    /// kicking or banning someone.
    Report(Named),
    /// Its author resolved a report in another way.
    ReportClosed,
    VoiceHangout,
    /// Its author accepted this account's friend request.
    FriendAccepted,
}

/// How a closed poll went, from its result's embed:
/// <https://docs.discord.food/resources/message#poll-result-notifications>.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PollClosed {
    /// The poll's message, by id.
    pub poll: Option<String>,
    pub question: String,
    /// Every vote cast.
    pub total: u64,
    /// None without votes, or when several answers had the most.
    pub winner: Option<PollWinner>,
    /// Several answers had the most votes.
    pub tied: bool,
}

/// The answer a poll closed with the most votes for.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PollWinner {
    pub text: String,
    /// Its emoji's key and a custom one's id, as [`PollAnswer::emoji`].
    pub emoji: Option<(String, Option<String>)>,
    pub animated: bool,
    pub votes: u64,
}

/// Someone a notice names besides its author: a user's id and name.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Named {
    pub id: String,
    pub name: String,
}

/// In a notice's words, where the person it names goes, or its author
/// when their name doesn't lead (a missed call, AutoMod's alert).
pub const NAMED: &str = "{}";
/// In a notice's words, where its server's name goes.
const SERVER: &str = "{server}";

/// How Discord's client greets who joined, picked by when they did.
const JOINS: [&str; 13] = [
    "joined the party.",
    "is here.",
    "Welcome, {}. We hope you brought pizza.",
    "A wild {} appeared.",
    "just landed.",
    "just slid into the server.",
    "just showed up!",
    "Welcome {}. Say hi!",
    "hopped into the server.",
    "Everyone welcome {}!",
    "Glad you're here, {}.",
    "Good to see you, {}.",
    "Yay you made it, {}!",
];

/// A join's words: Discord's by the millisecond it was sent, so everyone
/// reads the same ones; plain ones without its time.
fn joined(value: &Value) -> &'static str {
    value["timestamp"]
        .as_str()
        .and_then(iso_ms)
        .and_then(|ms| JOINS.get((ms % JOINS.len() as u64) as usize))
        .copied()
        .unwrap_or("joined the server.")
}

/// What AutoMod's word of an incident says, by its embed's
/// `notification_type`, a raid without one:
/// <https://docs.discord.food/resources/auto-moderation#automod-incident-notification>.
fn incident(embed: &Value) -> &'static str {
    let field = |name: &str| embed_field(embed, name);
    match field("notification_type").unwrap_or("raid") {
        "activity_alerts_enabled" => "Activity alerts are now on in this server.",
        "interaction_blocked" => "AutoMod blocked an app's answer in this server.",
        "mention_raid" => "AutoMod detected a mention raid in this server.",
        _ if field("raid_type") == Some("MENTION_RAID") => {
            "AutoMod detected a mention raid in this server."
        }
        _ => "AutoMod detected a raid in this server.",
    }
}

/// What a notice reads, by Discord's message type, as Discord's client words
/// it after its author's name, and what it tells of; `None` for a kind
/// BACKCORD doesn't show.
pub(super) fn notice_of(kind: u64, value: &Value) -> Option<(String, Notice)> {
    let content = inert(value["content"].as_str().unwrap_or_default());
    let content = content.as_str();
    let named = || {
        let user = &value["mentions"][0];
        Some(Named {
            id: user["id"].as_str()?.to_owned(),
            name: ready::display_name(user)
                .unwrap_or("Discord user")
                .to_owned(),
        })
    };
    Some(match kind {
        RECIPIENT_ADD => (format!("added {NAMED} to the group."), Notice::Added(named()?)),
        RECIPIENT_REMOVE => match named()? {
            named if value["author"]["id"].as_str() == Some(named.id.as_str()) => {
                ("left the group.".to_owned(), Notice::Left)
            }
            named => (
                format!("removed {NAMED} from the group."),
                Notice::Removed(named),
            ),
        },
        // Discord updates it with when the call ended.
        CALL => {
            let lasted = value["call"]["ended_timestamp"]
                .as_str()
                .and_then(iso_ms)
                .map(|ended| {
                    let started = value["id"].as_str().map_or(ended, snowflake_ms);
                    lasted(ended.saturating_sub(started))
                });
            (
                match &lasted {
                    Some(lasted) => format!("started a call that lasted {lasted}."),
                    None => "started a call.".to_owned(),
                },
                Notice::Called {
                    participants: ids(&value["call"]["participants"], Value::as_str),
                    lasted,
                },
            )
        }
        CHANNEL_NAME_CHANGE if content.is_empty() => {
            ("removed the custom group name.".to_owned(), Notice::Renamed)
        }
        CHANNEL_NAME_CHANGE => (
            format!("changed the group name: {content}."),
            Notice::Renamed,
        ),
        CHANNEL_ICON_CHANGE => ("changed the group icon.".to_owned(), Notice::IconChanged),
        PINNED => (
            "pinned a message.".to_owned(),
            Notice::Pinned(
                value["message_reference"]["message_id"]
                    .as_str()
                    .map(str::to_owned),
            ),
        ),
        MEMBER_JOIN => (joined(value).to_owned(), Notice::Joined),
        BOOST..=BOOST_TIER_3 => {
            let boosted = match content {
                "" => "just boosted the server!".to_owned(),
                times => format!("just boosted the server {times} times!"),
            };
            let level = u8::try_from(kind - BOOST).ok().filter(|level| *level > 0);
            (
                match level {
                    Some(level) => format!("{boosted} {SERVER} has achieved Level {level}!"),
                    None => boosted,
                },
                Notice::Boosted(level),
            )
        }
        // Its content names the channel followed.
        CHANNEL_FOLLOW_ADD => (
            format!(
                "has added {content} to this channel. Its most important updates will show up here."
            ),
            Notice::Followed,
        ),
        DISCOVERY_DISQUALIFIED => (
            "This server has been removed from Server Discovery because it no longer passes all the requirements. Check Server Settings for more details.".to_owned(),
            Notice::DiscoveryRemoved,
        ),
        DISCOVERY_REQUALIFIED => (
            "This server is eligible for Server Discovery again and has been automatically relisted!".to_owned(),
            Notice::DiscoveryRelisted,
        ),
        DISCOVERY_INITIAL_WARNING => (
            "This server has failed Discovery activity requirements for 1 week. If this server fails for 4 weeks in a row, it will be automatically removed from Discovery.".to_owned(),
            Notice::DiscoveryWarning,
        ),
        DISCOVERY_FINAL_WARNING => (
            "This server has failed Discovery activity requirements for 3 weeks in a row. If this server fails for 1 more week, it will be removed from Discovery.".to_owned(),
            Notice::DiscoveryWarning,
        ),
        THREAD_CREATED => (format!("started a thread: {content}."), Notice::ThreadStarted),
        AUTO_MODERATION_ACTION
            if value["embeds"][0]["type"] == "auto_moderation_notification" =>
        {
            (incident(&value["embeds"][0]).to_owned(), Notice::Incident)
        }
        // The alert's author is who wrote what AutoMod flagged; its embed's
        // fields name the rule.
        AUTO_MODERATION_ACTION => {
            let rule = embed_field(&value["embeds"][0], "rule_name").map(inert);
            (
                match rule {
                    Some(rule) => {
                        format!("AutoMod flagged a message from {NAMED}. Rule: {rule}")
                    }
                    None => format!("AutoMod flagged a message from {NAMED}"),
                },
                Notice::AutoMod,
            )
        }
        ROLE_SUBSCRIPTION_PURCHASE => {
            let data = &value["role_subscription_data"];
            let tier = inert(data["tier_name"].as_str()?);
            let months = data["total_months_subscribed"].as_u64().unwrap_or_default();
            let renewed = data["is_renewal"].as_bool().unwrap_or(false);
            let month = if months == 1 { "month" } else { "months" };
            (
                match (renewed, months) {
                    (false, 0 | 1) => format!("joined {tier} as a subscriber of {SERVER}!"),
                    (true, 0 | 1) => format!("renewed {tier} in their {SERVER} membership!"),
                    (false, _) => format!(
                        "joined {tier} and has been a subscriber of {SERVER} for {months} {month}!"
                    ),
                    (true, _) => format!(
                        "renewed {tier} and has been a subscriber of {SERVER} for {months} {month}!"
                    ),
                },
                Notice::Subscribed,
            )
        }
        // A Stage's notices carry its topic.
        STAGE_START => (format!("started {content}"), Notice::StageStarted),
        STAGE_END => (format!("ended {content}"), Notice::StageEnded),
        STAGE_SPEAKER => ("is now a speaker.".to_owned(), Notice::Speaker),
        STAGE_RAISE_HAND => ("requested to speak.".to_owned(), Notice::RaisedHand),
        STAGE_TOPIC => (
            format!("changed the Stage topic: {content}"),
            Notice::StageTopic,
        ),
        APPLICATION_PREMIUM => (
            format!(
                "upgraded {} to premium for this server!",
                inert(
                    value["application"]["name"]
                        .as_str()
                        .unwrap_or("a deleted application")
                )
            ),
            Notice::Upgraded,
        ),
        // Its content is when the security actions end.
        SECURITY_ON => (
            format!("enabled security actions until {content}."),
            Notice::SecurityOn(iso_ms(content)),
        ),
        SECURITY_OFF => ("disabled security actions.".to_owned(), Notice::SecurityOff),
        REPORT_RAID => (format!("reported a raid in {SERVER}."), Notice::Raid),
        REPORT_FALSE_ALARM => (
            format!("reported a false alarm in {SERVER}."),
            Notice::FalseAlarm,
        ),
        PURCHASE_NOTIFICATION => (
            format!(
                "has purchased {}!",
                inert(
                    value["purchase_notification"]["guild_product_purchase"]["product_name"]
                        .as_str()?
                )
            ),
            Notice::Purchased,
        ),
        // Its author is the poll's.
        POLL_RESULT => {
            let closed = poll_closed(value);
            (
                inert(&poll_result(&closed)),
                Notice::PollClosed(Box::new(closed)),
            )
        }
        HD_STREAMING_UPGRADED => ("activated HD Splash Potion".to_owned(), Notice::Upgraded),
        PREMIUM_GROUP_INVITE => (
            "sent an invite to join a group Nitro subscription.".to_owned(),
            Notice::Upgraded,
        ),
        INVITE_REMINDER => (
            "Wondering who to invite? Start by inviting anyone who can help you build the server!".to_owned(),
            Notice::InviteReminder,
        ),
        // Only when the message it was started from is gone: see `parse`.
        THREAD_STARTER_MESSAGE => (
            "Sorry, we couldn't load the first message in this thread".to_owned(),
            Notice::StarterMissing,
        ),
        // Who applied is only in the request itself; the content names the
        // server.
        JOIN_REQUEST_ACCEPTED => (
            format!("The application to {content} was approved! Welcome!"),
            Notice::JoinRequest,
        ),
        JOIN_REQUEST_REJECTED => (
            format!("The application to {content} was rejected."),
            Notice::JoinRequest,
        ),
        JOIN_REQUEST_WITHDRAWN => (
            format!("The application to {content} has been withdrawn."),
            Notice::JoinRequest,
        ),
        REPORT_DELETED => ("deleted the message".to_owned(), Notice::ReportClosed),
        REPORT_TIMED_OUT => (format!("timed out {NAMED}"), Notice::Report(named()?)),
        REPORT_KICKED => (format!("kicked {NAMED}"), Notice::Report(named()?)),
        REPORT_BANNED => (format!("banned {NAMED}"), Notice::Report(named()?)),
        REPORT_CLOSED => ("resolved this flag".to_owned(), Notice::ReportClosed),
        VOICE_SESSION => ("started a voice hangout.".to_owned(), Notice::VoiceHangout),
        FRIEND_REQUEST_ACCEPTED => (
            "accepted your friend request.".to_owned(),
            Notice::FriendAccepted,
        ),
        _ => return None,
    })
}

/// People's text in a notice (a group's or thread's name, a Stage's topic,
/// a rule's, a tier's), kept from reading as the notice's own words: a word
/// joiner, which doesn't show, breaks [`NAMED`], [`SERVER`] and "the
/// group" in it, which [`Message::notice_words`] and [`Message::said`]
/// replace.
fn inert(text: &str) -> String {
    text.replace('{', "{\u{2060}")
        .replace("the group", "the\u{2060} group")
}

/// Where a notice is read: the name of the server it's in, if any (a
/// thread's notices then speak of the thread, not a group), this account,
/// and how a time reads there.
pub struct Reader<'a> {
    pub server: Option<&'a str>,
    pub me: Option<&'a str>,
    pub time: &'a dyn Fn(u64) -> String,
}

impl Message {
    /// A notice's words where `reader` reads them, as Discord's client words
    /// them: after its author's name, unless [`NAMED`] in them stands for
    /// the author, or the notice is the server's own
    /// ([`Notice::authorless`]). A missed call says so.
    pub fn notice_words(&self, reader: &Reader<'_>) -> Option<String> {
        let system = self.system.as_deref()?;
        let mut words = match &self.notice {
            Some(Notice::Called { lasted, .. }) if self.missed_call(reader.me) => match lasted {
                Some(lasted) => format!("You missed a call from {NAMED} that lasted {lasted}."),
                None => format!("You missed a call from {NAMED}."),
            },
            Some(Notice::SecurityOn(Some(until))) => {
                format!("enabled security actions until {}.", (reader.time)(*until))
            }
            _ => system.to_owned(),
        };
        if reader.server.is_some()
            && matches!(
                self.notice,
                Some(Notice::Added(_) | Notice::Removed(_) | Notice::Left | Notice::Renamed)
            )
        {
            words = words
                .replace("the group name", "the channel name")
                .replace("the group", "the thread");
        }
        Some(words.replace(SERVER, reader.server.unwrap_or("This server")))
    }

    /// A call's notice that `me` neither started nor took part in.
    pub fn missed_call(&self, me: Option<&str>) -> bool {
        match (&self.notice, me) {
            (Some(Notice::Called { participants, .. }), Some(me)) => {
                me != self.author_id && !participants.iter().any(|joined| joined == me)
            }
            _ => false,
        }
    }

    /// Who a notice names besides its author.
    pub fn named(&self) -> Option<&Named> {
        match self.notice.as_ref()? {
            Notice::Added(named) | Notice::Removed(named) | Notice::Report(named) => Some(named),
            _ => None,
        }
    }

    /// A notice's whole line where `reader` reads it: `author` and
    /// `named`, the names of its author and of who it names, in place.
    pub fn said(&self, author: &str, named: Option<&str>, reader: &Reader<'_>) -> Option<String> {
        let words = self.notice_words(reader)?;
        let named = named.or_else(|| self.named().map(|named| named.name.as_str()));
        Some(match named {
            Some(named) if words.contains(NAMED) => {
                format!("{author} {}", words.replacen(NAMED, named, 1))
            }
            None if words.contains(NAMED) => words.replacen(NAMED, author, 1),
            _ if self.notice.as_ref().is_some_and(Notice::authorless) => words,
            // A possessive follows the name without a space.
            _ if words.starts_with('\'') => format!("{author}{words}"),
            _ => format!("{author} {words}"),
        })
    }
}

impl Notice {
    /// The notice is the server's own, read without its author's name.
    pub fn authorless(&self) -> bool {
        matches!(
            self,
            Self::DiscoveryRemoved
                | Self::DiscoveryRelisted
                | Self::DiscoveryWarning
                | Self::InviteReminder
                | Self::StarterMissing
                | Self::JoinRequest
                | Self::Incident
        )
    }
}

/// The value of the field `name` in an embed whose fields are a list of
/// keys and values: AutoMod's or a poll's result.
fn embed_field<'a>(embed: &'a Value, name: &str) -> Option<&'a str> {
    embed["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|field| field["name"] == name)
        .and_then(|field| field["value"].as_str())
}

/// How the poll went whose result `value` tells.
fn poll_closed(value: &Value) -> PollClosed {
    let field = |name: &str| {
        embed_field(&value["embeds"][0], name).filter(|value| !value.trim().is_empty())
    };
    let count = |name: &str| field(name).and_then(|votes| votes.parse::<u64>().ok());
    let votes = count("victor_answer_votes").unwrap_or_default();
    let emoji = match (
        field("victor_answer_emoji_id"),
        field("victor_answer_emoji_name"),
    ) {
        (Some(id), name) => Some((format!(":{}:", name.unwrap_or(id)), Some(id.to_owned()))),
        (None, Some(name)) => Some((name.to_owned(), None)),
        (None, None) => None,
    };
    // An answer may be an emoji alone.
    let text = field("victor_answer_text").unwrap_or_default().to_owned();
    let winner = (votes > 0 && (!text.is_empty() || emoji.is_some())).then(|| PollWinner {
        text,
        emoji,
        animated: field("victor_answer_emoji_animated")
            .is_some_and(|animated| animated.eq_ignore_ascii_case("true")),
        votes,
    });
    let total = count("total_votes").unwrap_or(votes);
    PollClosed {
        poll: value["message_reference"]["message_id"]
            .as_str()
            .map(str::to_owned),
        question: field("poll_question_text").unwrap_or_default().to_owned(),
        total,
        tied: winner.is_none() && total > 0,
        winner,
    }
}

impl PollClosed {
    /// The winner's share of the votes, in hundredths.
    pub fn percent(&self) -> Option<u64> {
        let votes = self.winner.as_ref()?.votes;
        (self.total > 0).then(|| (votes * 100 + self.total / 2) / self.total)
    }
}

/// The notice of a closed poll in one line, said after its author's name as
/// Discord's client says it: "'s poll … has closed."
fn poll_result(closed: &PollClosed) -> String {
    let question = &closed.question;
    let winner = match &closed.winner {
        Some(winner) => {
            // A custom emoji is a picture, which a line of words leaves out.
            let emoji = match &winner.emoji {
                Some((emoji, None)) if winner.text.is_empty() => emoji.clone(),
                Some((emoji, None)) => format!("{emoji} "),
                Some((name, Some(_))) if winner.text.is_empty() => name.clone(),
                _ => String::new(),
            };
            let share = closed
                .percent()
                .map(|percent| format!(" ({percent}%)"))
                .unwrap_or_default();
            format!(
                "Winning answer: {emoji}{}, {}{share}.",
                winner.text,
                votes_text(winner.votes)
            )
        }
        None if closed.tied => "The results were tied.".to_owned(),
        None => "There was no winner.".to_owned(),
    };
    format!("'s poll \u{201c}{question}\u{201d} has closed. {winner}")
}

/// "1 vote", "3 votes".
pub fn votes_text(votes: u64) -> String {
    if votes == 1 {
        "1 vote".to_owned()
    } else {
        format!("{votes} votes")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn notices_read_as_discords_client_words_them() {
        let notice = |kind: u64, extra: Value| {
            let mut value = json!({"id": "5", "channel_id": "1", "type": kind, "content": "",
                "author": {"id": "2", "username": "bob"}});
            if let (Value::Object(value), Value::Object(extra)) = (&mut value, extra) {
                value.extend(extra);
            }
            parse(&value)
        };
        let time = |ms: u64| format!("@{ms}");
        let group = Reader {
            server: None,
            me: Some("9"),
            time: &time,
        };
        let server = Reader {
            server: Some("Crew"),
            ..group
        };
        let said = |kind: u64, extra: Value, reader: &Reader<'_>| {
            notice(kind, extra).and_then(|message| message.said("Bob", None, reader))
        };
        // A name of people's own isn't read as the notice's words.
        let renamed = said(
            4,
            json!({"content": "{} and {server} in the group"}),
            &server,
        )
        .expect("a renamed thread")
        .replace('\u{2060}', "");
        assert_eq!(
            renamed,
            "Bob changed the channel name: {} and {server} in the group."
        );
        let carol = json!({"mentions": [{"id": "3", "username": "carol", "global_name": "Carol"}]});
        assert_eq!(
            said(1, carol.clone(), &group).as_deref(),
            Some("Bob added Carol to the group.")
        );
        assert_eq!(
            said(2, carol.clone(), &server).as_deref(),
            Some("Bob removed Carol from the thread.")
        );
        assert_eq!(
            notice(1, carol).and_then(|message| message.named().cloned()),
            Some(Named {
                id: "3".into(),
                name: "Carol".into()
            })
        );
        let himself = json!({"mentions": [{"id": "2", "username": "bob"}]});
        assert_eq!(
            said(2, himself, &group).as_deref(),
            Some("Bob left the group.")
        );
        // Without the person it names, it isn't shown.
        assert!(notice(1, json!({})).is_none());
        assert_eq!(
            said(4, json!({"content": "Trip"}), &group).as_deref(),
            Some("Bob changed the group name: Trip.")
        );
        assert_eq!(
            said(4, json!({}), &group).as_deref(),
            Some("Bob removed the custom group name.")
        );
        assert_eq!(
            said(5, json!({}), &group).as_deref(),
            Some("Bob changed the group icon.")
        );
        assert_eq!(
            said(8, json!({}), &server).as_deref(),
            Some("Bob just boosted the server!")
        );
        assert_eq!(
            said(10, json!({"content": "3"}), &server).as_deref(),
            Some("Bob just boosted the server 3 times! Crew has achieved Level 2!")
        );
        assert_eq!(
            notice(11, json!({})).and_then(|message| message.notice),
            Some(Notice::Boosted(Some(3)))
        );
        assert_eq!(
            said(12, json!({"content": "News #updates"}), &server).as_deref(),
            Some(
                "Bob has added News #updates to this channel. Its most important updates will show up here."
            )
        );
        // The server's own notice has no author.
        assert_eq!(
            said(15, json!({}), &server).as_deref(),
            Some(
                "This server is eligible for Server Discovery again and has been automatically relisted!"
            )
        );
        let automod = json!({"embeds": [{"description": "bad word", "fields": [
            {"name": "rule_name", "value": "No swearing"},
            {"name": "keyword", "value": "bad"}]}]});
        let flagged = notice(24, automod).unwrap();
        assert_eq!(
            flagged.said("Bob", None, &server).as_deref(),
            Some("AutoMod flagged a message from Bob. Rule: No swearing")
        );
        assert_eq!(flagged.embeds.len(), 1, "the words flagged, in a card");
        // AutoMod Context: off, no link; on, to the message flagged, or to
        // the alert's own moment in the channel when it was blocked.
        let alert = |message: Option<&str>| {
            let mut fields = vec![json!({"name": "channel_id", "value": "11"})];
            if let Some(message) = message {
                fields.push(json!({"name": "flagged_message_id", "value": message}));
            }
            json!({"id": "5", "guild_id": "10",
                "embeds": [{"description": "bad word", "fields": fields}]})
        };
        assert_eq!(automod_context_link(&alert(Some("12"))), None);
        set_automod_context(true);
        assert_eq!(
            automod_context_link(&alert(Some("12"))).as_deref(),
            Some("https://discord.com/channels/10/11/12")
        );
        assert_eq!(
            automod_context_link(&alert(None)).as_deref(),
            Some("https://discord.com/channels/10/11/5")
        );
        assert_eq!(automod_context_link(&json!({"id": "5"})), None);
        set_automod_context(false);
        let subscribed = |months: u64, renewal: bool| {
            said(
                25,
                json!({"role_subscription_data": {"role_subscription_listing_id": "7",
                    "tier_name": "Gold", "total_months_subscribed": months, "is_renewal": renewal}}),
                &server,
            )
        };
        assert_eq!(
            subscribed(1, false).as_deref(),
            Some("Bob joined Gold as a subscriber of Crew!")
        );
        assert_eq!(
            subscribed(4, true).as_deref(),
            Some("Bob renewed Gold and has been a subscriber of Crew for 4 months!")
        );
        let topic = json!({"content": "Town hall"});
        assert_eq!(
            said(27, topic.clone(), &server).as_deref(),
            Some("Bob started Town hall")
        );
        assert_eq!(
            said(28, topic.clone(), &server).as_deref(),
            Some("Bob ended Town hall")
        );
        assert_eq!(
            said(29, json!({}), &server).as_deref(),
            Some("Bob is now a speaker.")
        );
        assert_eq!(
            said(30, json!({}), &server).as_deref(),
            Some("Bob requested to speak.")
        );
        assert_eq!(
            said(31, topic, &server).as_deref(),
            Some("Bob changed the Stage topic: Town hall")
        );
        assert_eq!(
            said(36, json!({"content": "2015-01-01T00:00:01+00:00"}), &server).as_deref(),
            Some("Bob enabled security actions until @1420070401000.")
        );
        assert_eq!(
            said(37, json!({}), &server).as_deref(),
            Some("Bob disabled security actions.")
        );
        assert_eq!(
            said(38, json!({}), &server).as_deref(),
            Some("Bob reported a raid in Crew.")
        );
        assert_eq!(
            said(39, json!({}), &server).as_deref(),
            Some("Bob reported a false alarm in Crew.")
        );
        assert_eq!(
            said(
                44,
                json!({"purchase_notification": {"type": 0,
                    "guild_product_purchase": {"listing_id": "8", "product_name": "Emotes"}}}),
                &server
            )
            .as_deref(),
            Some("Bob has purchased Emotes!")
        );
        // Kinds Discord shows as their content are shown as messages.
        let changelog = notice(47, json!({"content": "What's new"})).unwrap();
        assert_eq!(
            (changelog.system, changelog.content.as_str()),
            (None, "What's new")
        );
        // A gift shows the link its embed has.
        let gift = json!({"embeds": [{"type": "gift", "url": "https://discord.gift/abc"}]});
        let gift = notice(41, gift).unwrap();
        assert_eq!(gift.content, "https://discord.gift/abc");
        assert!(gift.embeds.is_empty());
        // Kinds BACKCORD doesn't show stay hidden.
        assert!(notice(48, json!({})).is_none());
    }

    #[test]
    fn joins_requests_and_reports_read_as_discords_client_words_them() {
        let said = |kind: u64, extra: Value| {
            let mut value = json!({"id": "5", "channel_id": "1", "type": kind, "content": "",
                "author": {"id": "2", "username": "bob"}});
            if let (Value::Object(value), Value::Object(extra)) = (&mut value, extra) {
                value.extend(extra);
            }
            let time = |_| String::new();
            let reader = Reader {
                server: Some("Crew"),
                me: None,
                time: &time,
            };
            parse(&value)?.said("Bob", None, &reader)
        };
        // The Unix epoch's first milliseconds pick the first greetings.
        let joined = |ms: u64| {
            said(
                7,
                json!({"timestamp": format!("1970-01-01T00:00:00.{ms:03}000+00:00")}),
            )
        };
        assert_eq!(joined(0).as_deref(), Some("Bob joined the party."));
        assert_eq!(
            joined(2).as_deref(),
            Some("Welcome, Bob. We hope you brought pizza.")
        );
        assert_eq!(joined(12).as_deref(), Some("Yay you made it, Bob!"));
        assert_eq!(joined(13), joined(0), "round again");
        assert_eq!(
            said(7, json!({})).as_deref(),
            Some("Bob joined the server.")
        );
        let carol = json!({"mentions": [{"id": "3", "username": "carol", "global_name": "Carol"}]});
        for (kind, words) in [
            (58, "Bob deleted the message"),
            (59, "Bob timed out Carol"),
            (60, "Bob kicked Carol"),
            (61, "Bob banned Carol"),
            (62, "Bob resolved this flag"),
            (65, "Bob started a voice hangout."),
            (67, "Bob accepted your friend request."),
        ] {
            assert_eq!(said(kind, carol.clone()).as_deref(), Some(words), "{kind}");
        }
        // Without an author's name.
        assert_eq!(
            said(52, json!({"content": "Crew"})).as_deref(),
            Some("The application to Crew was approved! Welcome!")
        );
        assert_eq!(
            said(22, json!({})).as_deref(),
            Some(
                "Wondering who to invite? Start by inviting anyone who can help you build the server!"
            )
        );
        // AutoMod's word of a raid isn't of a message flagged.
        let raid = json!({"embeds": [{"type": "auto_moderation_notification", "fields": [
            {"name": "raid_type", "value": "MENTION_RAID"}]}]});
        assert_eq!(
            said(24, raid).as_deref(),
            Some("AutoMod detected a mention raid in this server.")
        );
    }

    #[test]
    fn a_call_someone_else_had_without_this_account_was_missed() {
        // Two minutes after Discord's epoch, as a snowflake.
        let id = snowflake_at(DISCORD_EPOCH_MS + 120_000).to_string();
        let call = parse(
            &json!({"id": id, "type": 3, "author": {"id": "1"}, "call": {
                "participants": ["1"], "ended_timestamp": "2015-01-01T00:07:10+00:00",
            }}),
        )
        .unwrap();
        let time = |_| String::new();
        let reader = |me| Reader {
            server: None,
            me,
            time: &time,
        };
        assert!(call.missed_call(Some("9")));
        assert_eq!(
            call.said("Ann", None, &reader(Some("9"))).as_deref(),
            Some("You missed a call from Ann that lasted 5 minutes.")
        );
        assert!(!call.missed_call(Some("1")));
        assert_eq!(
            call.said("Ann", None, &reader(Some("1"))).as_deref(),
            Some("Ann started a call that lasted 5 minutes.")
        );
        assert!(!call.missed_call(None), "nobody to have missed it");
    }

    #[test]
    fn a_pin_notice_links_to_the_message_pinned() {
        let notice = parse(&json!({
            "id": "5", "channel_id": "1", "type": 6, "content": "",
            "author": {"id": "2", "username": "bob"},
            "message_reference": {"channel_id": "1", "message_id": "4"},
        }))
        .unwrap();
        assert_eq!(notice.system.as_deref(), Some("pinned a message."));
        assert_eq!(notice.notice, Some(Notice::Pinned(Some("4".into()))));
        let joined = parse(&json!({
            "id": "6", "channel_id": "1", "type": 7, "content": "",
            "author": {"id": "2", "username": "bob"},
        }))
        .unwrap();
        assert_eq!(joined.notice, Some(Notice::Joined));
    }

    #[test]
    fn says_how_long_calls_lasted() {
        // Two minutes after Discord's epoch, as a snowflake.
        let id = snowflake_at(DISCORD_EPOCH_MS + 120_000).to_string();
        let call = |ended: Value| {
            parse(
                &json!({"id": id, "type": 3, "author": {"id": "1"}, "call": {
                    "participants": ["1"], "ended_timestamp": ended,
                }}),
            )
            .and_then(|message| message.system)
        };
        assert_eq!(call(Value::Null).as_deref(), Some("started a call."));
        assert_eq!(
            call(json!("2015-01-01T00:07:10+00:00")).as_deref(),
            Some("started a call that lasted 5 minutes.")
        );
        assert_eq!(lasted(10_000), "a few seconds");
        assert_eq!(lasted(50 * 60_000), "an hour");
        assert_eq!(lasted(150 * 60_000), "3 hours");
    }

    #[test]
    fn tells_of_a_closed_poll_and_its_winner() {
        let notice = |fields: Value| {
            parse(&json!({
                "id": "5", "type": 46, "content": "", "author": {"id": "2"},
                "message_reference": {"message_id": "1"},
                "embeds": [{"type": "poll_result", "fields": fields}],
            }))
            .unwrap()
            .system
            .unwrap()
        };
        let field =
            |name: &str, value: &str| json!({"name": name, "value": value, "inline": false});
        assert_eq!(
            notice(json!([
                field("poll_question_text", "Lunch?"),
                field("victor_answer_votes", "3"),
                field("total_votes", "4"),
                field("victor_answer_id", "1"),
                field("victor_answer_text", "Pizza"),
                field("victor_answer_emoji_name", "🍕"),
            ])),
            "'s poll \u{201c}Lunch?\u{201d} has closed. Winning answer: 🍕 Pizza, 3 votes (75%)."
        );
        assert_eq!(
            notice(json!([
                field("poll_question_text", "Lunch?"),
                field("total_votes", "0")
            ])),
            "'s poll \u{201c}Lunch?\u{201d} has closed. There was no winner."
        );
        assert_eq!(
            notice(json!([
                field("poll_question_text", "Lunch?"),
                field("victor_answer_votes", "2"),
                field("total_votes", "4")
            ])),
            "'s poll \u{201c}Lunch?\u{201d} has closed. The results were tied."
        );
    }

    #[test]
    fn a_closed_poll_keeps_its_winner_and_where_the_poll_is() {
        let result = parse(&json!({
            "id": "5", "type": 46, "content": "", "author": {"id": "2"},
            "message_reference": {"message_id": "1"},
            "embeds": [{"type": "poll_result", "fields": [
                {"name": "poll_question_text", "value": "Lunch?"},
                {"name": "victor_answer_votes", "value": "2"},
                {"name": "total_votes", "value": "3"},
                {"name": "victor_answer_text", "value": "Soup"},
                {"name": "victor_answer_emoji_id", "value": "77"},
                {"name": "victor_answer_emoji_name", "value": "bowl"},
                {"name": "victor_answer_emoji_animated", "value": "true"},
            ]}],
        }))
        .unwrap();
        let Some(Notice::PollClosed(closed)) = result.notice else {
            panic!("a closed poll");
        };
        assert_eq!(closed.poll.as_deref(), Some("1"));
        assert_eq!(closed.percent(), Some(67));
        assert_eq!(
            closed.winner,
            Some(PollWinner {
                text: "Soup".into(),
                emoji: Some((":bowl:".into(), Some("77".into()))),
                animated: true,
                votes: 2,
            })
        );
        // Kept on disk before the results were read, it still reads.
        assert_eq!(
            serde_json::from_value::<Notice>(json!("PollResult")).ok(),
            Some(Notice::PollResult)
        );
    }
}
