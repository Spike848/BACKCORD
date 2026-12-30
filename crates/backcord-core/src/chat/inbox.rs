//! The inbox, bookmarks, and what a notification says.

use super::*;

/// The most unread channels the inbox lists, each with its newest unread
/// messages, which Discord is asked for a few channels at a time.
pub const INBOX_ROOMS: usize = 20;

/// Held by who waits for an answer that takes several requests; dropped, the
/// rest of them aren't made.
#[derive(Default)]
pub struct Wait(std::sync::Arc<()>);

impl Wait {
    /// What goes with the command, for whoever carries it out.
    pub fn wanted(&self) -> Wanted {
        Wanted(std::sync::Arc::downgrade(&self.0))
    }
}

/// Whether anyone still waits for a command's answer ([`Wait`]).
#[derive(Clone)]
pub struct Wanted(std::sync::Weak<()>);

impl Wanted {
    pub fn still(&self) -> bool {
        self.0.strong_count() > 0
    }
}

/// What the inbox's Mentions lists, as Discord's filters choose: mentions
/// through `@everyone` and `@here`, through this account's roles, and
/// those of every server or only of `server`, a Discord server's id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionFilter {
    pub everyone: bool,
    pub roles: bool,
    pub server: Option<String>,
}

impl Default for MentionFilter {
    /// Discord's: everything, from every server.
    fn default() -> Self {
        Self {
            everyone: true,
            roles: true,
            server: None,
        }
    }
}

/// A message as the inbox lists it, under its channel or conversation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InboxMessage {
    pub id: String,
    /// Its room's id, as the list knows it.
    pub room: String,
    pub author: String,
    pub author_id: String,
    pub avatar: Option<String>,
    /// When it was sent, in Unix milliseconds.
    pub at: u64,
    /// Its text, with its mentions, times and emoji written out as names.
    pub text: String,
    /// Whom and what the text mentions.
    pub mentions: Vec<crate::mention::Mentioned>,
    /// What it is, when it's no text or file: a sticker or a poll.
    pub kind: Option<&'static str>,
    /// Its first picture, and that picture's width and height.
    pub picture: Option<(String, u32, u32)>,
    /// How many files it has besides.
    pub files: usize,
}

/// A message bookmarked with Bookmark Message, as the inbox's Bookmarks
/// lists it, or given a reminder with Remind Me, as its Reminders lists it:
/// Discord keeps them for the account, across its devices.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bookmark {
    /// Its room's id, and its item there.
    pub room: String,
    pub item: String,
    /// When it was bookmarked, in Unix milliseconds.
    pub saved_at: u64,
    /// When its reminder is due, in Unix milliseconds; none for a bookmark.
    pub due_at: Option<u64>,
    /// The message; none once it was deleted, or can't be seen any more.
    pub message: Option<InboxMessage>,
}

/// Something of the inbox's For You, an item of Discord's notification
/// center: a friend request, a stream started, an event, a reaction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForYou {
    pub id: String,
    /// What it is, as Discord names it (`friend_request_pending`).
    pub kind: String,
    /// Discord's words for it, in the account's language.
    pub body: String,
    /// What the message it's about says; empty for none.
    pub said: String,
    /// Read, here or on another device.
    pub read: bool,
    /// Whom it's about, by their user id, and their name.
    pub user: Option<String>,
    pub name: String,
    pub picture: Option<String>,
    /// The message it's about, by its room and item.
    pub message: Option<(String, String)>,
    /// Where Discord's own client goes for it, on discord.com.
    pub link: Option<String>,
    /// When it came, in Unix milliseconds.
    pub at: u64,
}

/// Where a click on something of For You goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForYouPlace {
    /// The friend requests and suggestions.
    Requests,
    Message {
        room: String,
        item: String,
    },
    Person(String),
    Link(String),
}

impl ForYou {
    /// Where a click on it goes, if anywhere.
    pub fn place(&self) -> Option<ForYouPlace> {
        let person = || self.user.clone().map(ForYouPlace::Person);
        match self.kind.as_str() {
            "friend_request_pending" | "friend_request_reminder" | "friend_suggestion_created" => {
                return Some(ForYouPlace::Requests);
            }
            "friend_request_accepted" | "game_friend_request_accepted" | "dm_friend_nudge"
                if self.user.is_some() =>
            {
                return person();
            }
            _ => {}
        }
        match (&self.message, &self.link) {
            (Some((room, item)), _) => Some(ForYouPlace::Message {
                room: room.clone(),
                item: item.clone(),
            }),
            (None, Some(link)) => Some(ForYouPlace::Link(link.clone())),
            (None, None) => person(),
        }
    }
}

/// A new message that should notify the person, by their notification settings on its
/// network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    /// The conversation it came in.
    pub room: String,
    pub author: String,
    /// The message as plain text.
    pub body: String,
    /// The address of the author's picture; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// It mentions this account, rather than notifying as any message there does.
    pub mention: bool,
    /// The body is BACKCORD's English, such as an activity invite's, not
    /// what was written: see [`Alert::english_body`].
    pub english_body: bool,
    /// What BACKCORD's own notification rules made of it.
    pub told: Told,
}

/// What BACKCORD's own notification rules made of a Discord message's
/// notification (`backcord_discord::notify_rules`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// Bypass Do Not Disturb lets it notify while the status is Do Not
    /// Disturb.
    pub bypass: bool,
    /// Keyword Notify found one of its words in it: its timeline item, for
    /// the inbox's Keywords.
    pub keyword: Option<String>,
    /// It goes only to the inbox's Keywords, and doesn't notify.
    pub quiet: bool,
}

/// A message Keyword Notify found one of its words in, as the inbox's
/// Keywords lists it: where it is, titled as its notification, what it
/// says, its author's picture, and when it came, in Unix milliseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeywordHit {
    pub room: String,
    pub item: String,
    pub title: String,
    pub body: String,
    pub avatar: Option<String>,
    pub at: u64,
}

/// A notification ready to show: its conversation, a title naming who wrote where, the
/// message, and the author's picture when BACKCORD has it.
#[derive(Clone, Debug)]
pub struct Alert {
    pub room: String,
    pub title: String,
    pub body: String,
    pub picture: Option<Arc<Picture>>,
    /// A call ringing this account, rather than a message.
    pub call: bool,
    /// A message mentioning this account.
    pub mention: bool,
    /// Relationship Notifier's: someone removed this account, as
    /// [`crate::relationship_alerts`] tells. The window translates its
    /// English body, and shows it while BACKCORD is in front too.
    pub relationship: bool,
    /// A friend request someone sent this account, by their user id: its
    /// notification offers Accept and Ignore.
    pub friend: Option<String>,
    /// An event this account is interested in started: the window
    /// translates its English title and body, and shows it while
    /// BACKCORD is in front too.
    pub event: bool,
    /// BACKCORD's own notice rather than someone's message, which offers
    /// no reply: the window translates its English title.
    pub notice: Option<OwnNotice>,
    /// Its body is BACKCORD's English rather than what someone wrote, such
    /// as an activity invite's "{} invited you to play {}": the window
    /// translates it.
    pub english_body: bool,
}

/// What BACKCORD itself tells of in a notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnNotice {
    /// A message of this account's failed to send; its body is the message.
    Unsent,
    /// A friend started playing a game, which notifies only while the
    /// window's Friend Gaming Activity is on; its body is English too.
    Game,
    /// A message's reminder came due; its body is the message.
    Reminder,
    /// Questify's: a quest completed, new quests, new excluded quests. The
    /// window plays the sound chosen for each and notifies as chosen; the
    /// body is English, translated with its `{}`.
    QuestCompleted,
    NewQuests,
    NewExcludedQuests,
    /// A spot opened up in the full voice channel waited on; its body is
    /// the channel's name.
    Spot,
    /// This account was invited to speak on the stage it's on; its body is
    /// the stage's name. It goes once it's answered or taken back.
    Invited,
    /// Voice Alerts', Anti Mod's or Typing Alerts': someone watched did
    /// something. Its title is the plug-in's name, English like its body;
    /// it shows in front of its conversation too.
    Watched,
    /// Status Alerts': someone watched came, went or changed what they
    /// show. Like `Watched`, but its sound plays only where the window's
    /// Status Alerts say so.
    Status,
}
