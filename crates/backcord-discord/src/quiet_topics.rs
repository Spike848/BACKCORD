//! Mute Topics: a conversation (a message and the replies under it) and the
//! words of a chat that BACKCORD doesn't tell of, on this device alone, as
//! the window hands them over ([`set`]). Discord marks no topic on a message,
//! so who goes on without Reply and without the words is still told of. What
//! they say shows and counts as unread as ever.
//!
//! The replies are followed as they come, those that tell of nothing too, in
//! memory alone: after a restart a conversation goes on from the replies to
//! its first message. With nothing muted a message costs a look at a lock.

use std::collections::{HashMap, VecDeque};

use serde_json::Value;

use crate::notify_rules::Keywords;

/// Discord's type of a message that answers another.
const REPLY: u64 = 19;
/// The most replies followed of a conversation; the first go past them.
const MOST_REPLIES: usize = 500;
/// The longest a conversation is muted, a day, and a few minutes more for a
/// clock set right meanwhile.
const LONGEST: u64 = (24 * 60 + 5) * 60_000;

/// Whether a conversation muted until `until` still is at `now`: not once
/// its end is further than it ever was, as after a clock put back.
pub fn ongoing(until: u64, now: u64) -> bool {
    until > now && until - now <= LONGEST
}

/// A conversation muted until `until`, in Unix milliseconds, by the ids of
/// its channel and first message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversation {
    pub channel: u64,
    pub root: u64,
    pub until: u64,
}

impl Conversation {
    /// Whether `message` of `channel` is in it, `replies` being those seen:
    /// by itself, or in the thread begun from its first message. A forum
    /// post's first message has the post's own id, and mutes itself and its
    /// replies alone.
    fn has(&self, replies: &VecDeque<u64>, channel: u64, message: u64) -> bool {
        channel == self.channel && (message == self.root || replies.contains(&message))
            || channel == self.root && self.channel != self.root
    }
}

/// What's muted: conversations, words by the id of their channel, and with
/// `mentions` the messages that name this account there too, by itself,
/// through a role of its or with @everyone.
#[derive(Clone, Debug, Default)]
pub struct QuietTopics {
    pub conversations: Vec<Conversation>,
    pub words: Vec<(u64, Keywords)>,
    pub mentions: bool,
}

/// What's muted, with the replies seen of each conversation, in its place.
#[derive(Default)]
struct Held {
    topics: QuietTopics,
    replies: Vec<VecDeque<u64>>,
    /// The DMs whose unread messages were all quieted here, each with the
    /// last message read then: One Ping per DM still owes them its one.
    quieted: HashMap<u64, u64>,
}

fn id(value: &Value) -> Option<u64> {
    value.as_str()?.parse().ok()
}

impl Held {
    /// The place of the first conversation going on at `now` that the message
    /// `message` of `channel` is in.
    fn conversation(&self, channel: u64, message: u64, now: u64) -> Option<usize> {
        let mut all = self.topics.conversations.iter().zip(&self.replies);
        all.position(|(one, replies)| ongoing(one.until, now) && one.has(replies, channel, message))
    }

    /// Adds `message` to the conversation at `place`.
    fn add(&mut self, place: usize, message: u64) {
        let replies = &mut self.replies[place];
        if replies.contains(&message) {
            return;
        }
        if replies.len() == MOST_REPLIES {
            replies.pop_front();
        }
        replies.push_back(message);
    }

    /// Follows a new gateway message that answers one of a conversation, in
    /// each it's in. What's in a thread is told by the thread.
    fn saw(&mut self, message: &Value, now: u64) {
        if self.topics.conversations.is_empty() || message["type"] != REPLY {
            return;
        }
        let of = id(&message["message_reference"]["message_id"]);
        if let (Some(channel), Some(new), Some(of)) =
            (id(&message["channel_id"]), id(&message["id"]), of)
        {
            for place in 0..self.replies.len() {
                let one = &self.topics.conversations[place];
                if one.channel == channel
                    && ongoing(one.until, now)
                    && one.has(&self.replies[place], channel, of)
                {
                    self.add(place, new);
                }
            }
        }
    }

    /// Whether a gateway message is of something muted: in a conversation, or
    /// with one of the words of its channel or of `place`, a thread's. One
    /// that names `me`, more than a reply's ping, or that `called` it through
    /// a role or @everyone, isn't unless those are muted too.
    fn quiets(&self, message: &Value, me: &str, place: &str, called: bool, now: u64) -> bool {
        let content = message["content"].as_str().unwrap_or_default();
        if !self.topics.mentions
            && (called
                || content.contains(&format!("<@{me}>"))
                || content.contains(&format!("<@!{me}>")))
        {
            return false;
        }
        let Some(channel) = id(&message["channel_id"]) else {
            return false;
        };
        let place = place.parse().unwrap_or(channel);
        id(&message["id"]).is_some_and(|new| self.conversation(channel, new, now).is_some())
            || self
                .topics
                .words
                .iter()
                .any(|(of, words)| (*of == channel || *of == place) && words.found(content))
    }

    /// Notes that a message of the DM `channel`, `read` up to there, was
    /// quieted; not when it was `unread` with another told of.
    fn quieted(&mut self, channel: u64, read: u64, unread: bool) {
        if !unread || self.quieted.get(&channel) == Some(&read) {
            self.quieted.insert(channel, read);
        }
    }
}

#[cfg(not(test))]
static HELD: std::sync::Mutex<Option<Held>> = std::sync::Mutex::new(None);

#[cfg(test)]
thread_local! {
    /// A test's own, so it doesn't change the others'.
    static TEST_HELD: std::cell::RefCell<Option<Held>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn with<T>(work: impl FnOnce(&mut Option<Held>) -> T) -> T {
    TEST_HELD.with(|held| work(&mut held.borrow_mut()))
}

#[cfg(not(test))]
fn with<T>(work: impl FnOnce(&mut Option<Held>) -> T) -> T {
    work(&mut HELD.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
}

/// Hands over what's muted. A conversation muted before keeps the replies
/// seen of it.
pub fn set(topics: QuietTopics) {
    with(|held| {
        let mut before = held.take().unwrap_or_default();
        let quieted = std::mem::take(&mut before.quieted);
        if topics.conversations.is_empty() && topics.words.is_empty() && quieted.is_empty() {
            return;
        }
        let replies = topics
            .conversations
            .iter()
            .map(|one| {
                let mut known = before.topics.conversations.iter();
                known
                    .position(|other| (other.channel, other.root) == (one.channel, one.root))
                    .map(|place| std::mem::take(&mut before.replies[place]))
                    .unwrap_or_default()
            })
            .collect();
        *held = Some(Held {
            topics,
            replies,
            quieted,
        });
    });
}

/// Follows `replies`, the ids of messages already under the first message
/// `root` of a muted conversation.
pub fn follow(root: u64, replies: &[u64]) {
    with(|held| {
        let Some(held) = held else {
            return;
        };
        let mut all = held.topics.conversations.iter();
        if let Some(place) = all.position(|one| one.root == root) {
            for reply in replies {
                held.add(place, *reply);
            }
        }
    });
}

/// The first message of the muted conversation that `message` of `channel`
/// is in.
pub fn root_of(channel: u64, message: u64) -> Option<u64> {
    with(|held| {
        let held = held.as_ref()?;
        let place = held.conversation(channel, message, crate::service::now_ms())?;
        Some(held.topics.conversations[place].root)
    })
}

/// Follows a new gateway message, whoever wrote it.
pub(crate) fn saw(message: &Value) {
    with(|held| {
        if let Some(held) = held {
            held.saw(message, crate::service::now_ms());
        }
    });
}

/// Whether a new gateway message is of something muted; `place` is its
/// channel, or a thread's, and `called` whether it names this account
/// through a role or @everyone.
pub(crate) fn quiets(message: &Value, me: &str, place: &str, called: bool) -> bool {
    with(|held| {
        held.as_ref()
            .is_some_and(|held| held.quiets(message, me, place, called, crate::service::now_ms()))
    })
}

/// Whether all that's unread in the DM `channel`, `read` up to there, was
/// quieted, and nobody was told of any.
pub(crate) fn all_quieted(channel: &str, read: u64) -> bool {
    with(|held| {
        held.as_ref().is_some_and(|held| {
            let channel: u64 = channel.parse().unwrap_or_default();
            held.quieted.get(&channel) == Some(&read)
        })
    })
}

/// A message of the DM `channel` notifies, or was `quieted`: the DM is read
/// up to `read`, and was `unread` before it.
pub(crate) fn told(channel: &str, quieted: bool, read: u64, unread: bool) {
    with(|held| {
        if let (Some(held), Ok(channel)) = (held, channel.parse()) {
            if quieted {
                held.quieted(channel, read, unread);
            } else {
                held.quieted.remove(&channel);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn said(new: u64, channel: u64, of: Option<u64>, content: &str) -> Value {
        let mut message = json!({"id": new.to_string(), "channel_id": channel.to_string(),
            "type": 0, "content": content});
        if let Some(of) = of {
            message["type"] = json!(REPLY);
            message["message_reference"] = json!({"message_id": of.to_string()});
        }
        message
    }

    fn muted(mentions: bool) -> Held {
        Held {
            topics: QuietTopics {
                conversations: vec![Conversation {
                    channel: 11,
                    root: 100,
                    until: 1_000,
                }],
                words: vec![(20, Keywords::new("football, big match", "", false).0)],
                mentions,
            },
            replies: vec![VecDeque::new()],
            quieted: HashMap::new(),
        }
    }

    fn quiet(held: &mut Held, message: &Value, now: u64) -> bool {
        held.saw(message, now);
        let channel = message["channel_id"].as_str().unwrap();
        held.quiets(message, "1", channel, false, now)
    }

    #[test]
    fn a_conversation_is_quiet_reply_after_reply_until_its_end() {
        let mut held = muted(false);
        assert!(quiet(&mut held, &said(101, 11, Some(100), "yes"), 1));
        assert!(
            quiet(&mut held, &said(102, 11, Some(101), "no"), 1),
            "deeper"
        );
        assert!(!quiet(&mut held, &said(103, 11, None, "lunch?"), 1));
        assert!(!quiet(&mut held, &said(104, 11, Some(103), "yes"), 1));
        assert!(!quiet(&mut held, &said(105, 12, Some(100), "yes"), 1));
        assert!(
            quiet(&mut held, &said(106, 100, None, "hi"), 1),
            "its thread"
        );
        assert!(!quiet(&mut held, &said(107, 11, Some(102), "late"), 1_000));
    }

    #[test]
    fn a_forward_of_one_of_its_messages_is_no_reply() {
        let mut held = muted(false);
        let mut forward = said(101, 11, Some(100), "");
        forward["type"] = json!(0);
        assert!(!quiet(&mut held, &forward, 1));
    }

    #[test]
    fn words_are_quiet_in_their_chat_and_its_threads_alone() {
        let mut held = muted(false);
        assert!(quiet(&mut held, &said(1, 20, None, "The BIG match!"), 1));
        assert!(!quiet(&mut held, &said(2, 20, None, "footballer"), 1));
        assert!(!quiet(&mut held, &said(3, 21, None, "football"), 1));
        let in_thread = said(4, 21, None, "football");
        assert!(held.quiets(&in_thread, "1", "20", false, 1));
    }

    #[test]
    fn one_who_names_this_account_is_told_of_unless_chosen() {
        for named in ["<@1> football", "<@!1> football"] {
            let message = said(1, 20, None, named);
            assert!(!quiet(&mut muted(false), &message, 1));
            assert!(quiet(&mut muted(true), &message, 1));
        }
        // A reply's ping is in `mentions` alone.
        let mut ping = said(101, 11, Some(100), "yes");
        ping["mentions"] = json!([{"id": "1"}]);
        assert!(quiet(&mut muted(false), &ping, 1));
        // Through a role or @everyone, as the tracker says.
        let all = said(100, 11, None, "@everyone");
        assert!(!muted(false).quiets(&all, "1", "11", true, 1));
        assert!(muted(true).quiets(&all, "1", "11", true, 1));
    }

    #[test]
    fn a_busy_thread_takes_no_reply_of_the_conversation_out() {
        let mut held = muted(false);
        held.saw(&said(101, 11, Some(100), ""), 1);
        for new in 0..MOST_REPLIES as u64 + 10 {
            let in_thread = said(200 + new, 100, Some(199 + new), "");
            assert!(quiet(&mut held, &in_thread, 1));
        }
        assert_eq!(held.replies[0], [101]);
    }

    #[test]
    fn a_reply_is_followed_in_every_conversation_it_is_in() {
        let mut held = muted(false);
        held.saw(&said(101, 11, Some(100), ""), 1);
        held.topics.conversations.push(Conversation {
            channel: 11,
            root: 101,
            until: 5_000,
        });
        held.replies.push(VecDeque::new());
        held.saw(&said(102, 11, Some(101), ""), 1);
        assert_eq!(held.replies, [vec![101, 102], vec![102]]);
        // The first is over; the second goes on.
        assert!(quiet(&mut held, &said(103, 11, Some(102), ""), 2_000));
    }

    #[test]
    fn a_clock_put_back_ends_it() {
        let day = 24 * 60 * 60_000;
        assert!(ongoing(10 * day, 9 * day));
        assert!(ongoing(10 * day, 9 * day - 1), "a moment set right");
        assert!(!ongoing(10 * day, 10 * day));
        assert!(!ongoing(10 * day, 8 * day), "further than it ever was");
        let mut held = muted(false);
        held.topics.conversations[0].until = 10 * day;
        assert!(quiet(&mut held, &said(101, 11, Some(100), ""), 9 * day));
        assert!(!quiet(&mut held, &said(102, 11, Some(100), ""), day));
    }

    #[test]
    fn a_forum_posts_first_message_mutes_its_replies_not_the_post() {
        let mut held = muted(false);
        held.topics.conversations[0].channel = 100;
        assert!(quiet(&mut held, &said(101, 100, Some(100), "yes"), 1));
        assert!(quiet(&mut held, &said(102, 100, Some(101), "no"), 1));
        assert!(!quiet(&mut held, &said(103, 100, None, "else"), 1));
        assert!(!quiet(&mut held, &said(104, 100, Some(103), "yes"), 1));
    }

    #[test]
    fn a_long_conversation_keeps_its_last_replies() {
        let mut held = muted(false);
        for new in 0..MOST_REPLIES as u64 + 10 {
            held.saw(&said(200 + new, 11, Some(100), ""), 1);
        }
        assert_eq!(held.replies[0].len(), MOST_REPLIES);
        assert!(held.conversation(11, 200, 1).is_none());
        assert!(
            held.conversation(11, 209 + MOST_REPLIES as u64, 1)
                .is_some()
        );
    }

    #[test]
    fn another_change_keeps_the_replies_seen_and_a_restart_the_first_message() {
        let topics = || QuietTopics {
            conversations: vec![Conversation {
                channel: 11,
                root: 100,
                until: crate::service::now_ms() + 3_600_000,
            }],
            ..QuietTopics::default()
        };
        set(topics());
        follow(100, &[90]);
        saw(&said(101, 11, Some(90), "yes"));
        let mut more = topics();
        more.conversations.insert(
            0,
            Conversation {
                channel: 12,
                root: 7,
                until: crate::service::now_ms() + 3_600_000,
            },
        );
        set(more);
        assert_eq!(root_of(11, 101), Some(100));
        set(QuietTopics::default());
        assert_eq!(root_of(11, 100), None);
        set(topics());
        assert_eq!(root_of(11, 101), None, "seen before");
        saw(&said(103, 11, Some(100), "yes"));
        assert!(quiets(&said(103, 11, Some(100), "yes"), "1", "11", false));
        set(QuietTopics::default());
    }
}
