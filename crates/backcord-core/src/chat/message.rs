//! A message as the timeline draws it, with its embeds, cards, polls,
//! replies and threads.

use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply {
    pub author: String,
    /// The address of the author's avatar, where the network gives one; see
    /// [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    pub body: String,
    /// The Discord custom emoji in `body`, which show as pictures once their
    /// pictures arrive.
    pub emoji: Vec<CustomEmoji>,
    /// The original message's item, to jump to it; none when it's gone.
    pub item: Option<String>,
    /// The author's role colour, where the network gives one.
    pub color: Option<u32>,
    /// The author's server tag, which Discord's quote shows after the name.
    pub tag: Option<ServerTag>,
}

/// Who used which Discord app command a message answers, as the line
/// above it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsedCommand {
    /// Who used it, by name in the conversation, and Matrix-style user id,
    /// which opens their card.
    pub user: String,
    pub sender: String,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// Their role colour, where the network gives one.
    pub color: Option<u32>,
    /// The command as the line names it: `/name sub` for a slash command,
    /// its name for one used from a person's or message's menu.
    pub name: String,
    /// A slash command, which clicking puts in the composer for its picker
    /// to find: its name without the `/` or its subcommands.
    pub slash: Option<String>,
    /// The person a command from their menu was used on, by name.
    pub target: Option<String>,
}

/// A Discord thread a message leads to: the one started from it, or that
/// its notice names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadLink {
    /// The thread's room id, which [`crate::application::Action::Open`] opens.
    pub room: String,
    pub name: String,
    /// Its messages after the first, when BACKCORD knows.
    pub messages: Option<u64>,
    pub archived: bool,
}

/// A Discord thread as a channel's list of its threads shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ListedThread {
    /// Its room id, which [`crate::application::Action::Open`] opens.
    pub room: String,
    pub name: String,
    pub private: bool,
    /// This account is in it.
    pub joined: bool,
    pub archived: bool,
    /// The snowflake of its newest message, else its own: lists order by it.
    pub last: u64,
    /// When it was last active, in Unix milliseconds.
    pub active_ms: u64,
    /// Who started it, as an archived thread's row says.
    pub owner: Option<ThreadPerson>,
    /// Its newest message, as an active thread's row shows it.
    pub recent: Option<RecentMessage>,
    /// How many are in it, as Discord counts them: up to 50.
    pub members: u32,
    /// The avatars of a few of them.
    pub member_avatars: Vec<String>,
    /// A forum post's tags, by id, and whether it's pinned to the top.
    pub tags: Vec<String>,
    pub pinned: bool,
    /// Its messages after the first, as Discord counts them.
    pub replies: u64,
    /// This account opened it, and has messages there to read.
    pub opened: bool,
    pub unread: bool,
    /// When it started, in Unix milliseconds.
    pub created_ms: u64,
}

/// A forum post's first message, as its card shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct PostStarter {
    pub author: ThreadPerson,
    /// Its text on one line, mentions and custom emoji as text, and those
    /// emoji.
    pub text: String,
    pub emoji: Vec<CustomEmoji>,
    /// The reaction most given, and how many gave it.
    pub reaction: Option<(ShownEmoji, u64)>,
    /// The address of its first picture, as a thumbnail, and whether it's a
    /// spoiler.
    pub picture: Option<String>,
    pub spoiler: bool,
    /// What Discord marked that picture as showing.
    pub sensitive: Sensitive,
}

/// Forum posts' first messages, by room id; none where it was deleted.
pub type PostStarters = Vec<(String, Option<PostStarter>)>;

/// An emoji as a forum shows it on a tag or a reaction: a Unicode one's
/// text, or the address of a custom one's picture, with its name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ShownEmoji {
    pub text: String,
    pub picture: Option<String>,
}

/// A tag a Discord forum's posts may take.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ForumTag {
    pub id: String,
    pub name: String,
    pub emoji: Option<ShownEmoji>,
    /// Only those who manage threads may give it.
    pub moderated: bool,
}

/// A forum's tag as Edit Tags changes it: an existing one by its id, or a
/// new one without; its emoji as Discord keeps it, a custom one's id or a
/// Unicode one, and as it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForumTagEdit {
    pub id: Option<String>,
    pub name: String,
    pub moderated: bool,
    pub emoji_id: Option<String>,
    pub emoji_name: Option<String>,
    pub shown: Option<ShownEmoji>,
}

/// Someone a thread's row names.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ThreadPerson {
    pub name: String,
    pub avatar: String,
    /// Their role colour, when they have one.
    pub color: Option<u32>,
}

/// A thread's newest message, as its row shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct RecentMessage {
    pub author: ThreadPerson,
    /// Its text on one line, mentions and custom emoji as text, and those
    /// emoji.
    pub text: String,
    pub emoji: Vec<CustomEmoji>,
}

/// A message a search found, and the room it's in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchHit {
    pub room: String,
    pub message: ChatMessage,
    /// A thread it's in that isn't listed, as Discord sent it with the
    /// results: its name, and its channel's room id.
    pub thread: Option<(String, Option<String>)>,
}

/// A message found by the text of a file of its own that BACKCORD had here:
/// the file's name, and the line with the words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileHit {
    pub hit: SearchHit,
    pub name: String,
    pub line: String,
}

/// Search Inside Files' answer: how many it found, and the first of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FilesFound {
    pub total: u32,
    pub hits: Vec<FileHit>,
}

/// The order a search's results come in, as its Sort menu offers them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchSort {
    #[default]
    Newest,
    Oldest,
    Relevant,
}

/// What a search came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Searched {
    /// A page of the messages found, and how many in all, which may grow
    /// while Discord is still `indexing_older` messages; `words` are what
    /// Discord was asked to find, without the filters.
    Page {
        total: u32,
        hits: Vec<SearchHit>,
        words: String,
        indexing_older: bool,
    },
    /// Discord is indexing what's searched: it'll be asked `again`, or it
    /// was asked as often as its client asks.
    Indexing { again: bool },
}

/// A Discord channel's topic, as its header shows it: Markdown with
/// mentions by name, as a message's body is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Topic {
    pub body: String,
    pub mentions: Vec<crate::mention::Mentioned>,
    pub emoji: Vec<CustomEmoji>,
}

/// A Discord link preview or bot card. Empty texts are left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Embed {
    /// The RGB colour of the bar down its side.
    pub color: Option<u32>,
    /// The site, such as "YouTube".
    pub provider: String,
    /// Where the site's and the author's names lead, when anywhere.
    pub provider_url: String,
    pub author: String,
    pub author_url: String,
    /// The address of the picture beside the author's name.
    pub author_icon: Option<String>,
    pub title: String,
    /// The channels and times `title` names, as `description_mentions`.
    pub title_mentions: Vec<crate::mention::Mentioned>,
    /// Where the title leads.
    pub url: String,
    /// Markdown.
    pub description: String,
    /// What `description` mentions, as a message's `mentions` do: each a
    /// link, a channel's opening it.
    pub description_mentions: Vec<crate::mention::Mentioned>,
    pub fields: Vec<EmbedField>,
    pub footer: String,
    /// When it says it is from, in Unix seconds, shown after the footer.
    pub timestamp: Option<u64>,
    /// The address of the picture before the footer.
    pub footer_icon: Option<String>,
    /// Its large picture is a video's poster, which opens `url`.
    pub video: bool,
    /// Every address it names, as the site gave them: Block embeds from
    /// unknown sites reads them (`hardening::hidden_embed`).
    pub sources: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbedField {
    pub name: String,
    /// The channels and times `name` names.
    pub name_mentions: Vec<crate::mention::Mentioned>,
    /// Markdown.
    pub value: String,
    /// What `value` mentions.
    pub value_mentions: Vec<crate::mention::Mentioned>,
    /// Shares a row with the inline fields beside it.
    pub inline: bool,
}

/// A Discord message's container of components, or a run of components
/// outside one, which shows without a frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    pub framed: bool,
    /// The RGB colour of a container's accent bar.
    pub color: Option<u32>,
    pub rows: Vec<CardRow>,
    /// All of it hides under one cover until clicked.
    pub spoiler: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardRow {
    /// Markdown with what it mentions, as a message's `mentions`, and what
    /// a section shows beside it.
    Text {
        text: String,
        mentions: Vec<crate::mention::Mentioned>,
        beside: Option<Beside>,
    },
    /// The attachments placed [`Placement::Component`] with this slot: a
    /// gallery's pictures, or a file.
    Media(usize),
    /// A gap, and with `divider` a line across it.
    Separator {
        divider: bool,
        large: bool,
    },
    Buttons(Vec<CardButton>),
    /// A menu, by what it shows before it's opened.
    Select {
        text: String,
        disabled: bool,
        kind: u64,
        custom_id: String,
        options: Vec<CardOption>,
        defaults: Vec<String>,
        channel_types: Vec<u64>,
        min_values: u64,
        max_values: u64,
    },
    /// What someone did, from the Activity feed, by the name they show as.
    Activity(Box<CardActivity>),
    /// The account's year in Discord, from Checkpoint, its top emoji's
    /// markup written as text.
    Checkpoint(Box<backcord_discord::components::Checkpoint>),
    /// Components of a kind BACKCORD can't show.
    Unknown,
}

/// A content inventory entry on a message: who, by the name they show as,
/// what they did and to what, with its picture beside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardActivity {
    pub author: String,
    pub kind: backcord_discord::activity_feed::Kind,
    pub title: String,
    pub live: bool,
    pub hours: Option<u32>,
    pub tracks: Option<u32>,
    /// The picture placed [`Placement::Component`] with this slot.
    pub thumbnail: Option<usize>,
}

/// What a section shows beside its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Beside {
    /// The picture placed [`Placement::Component`] with this slot.
    Thumbnail(usize),
    Button(CardButton),
}

/// An app's button. Only a link's does anything in BACKCORD: the others
/// would ask the app, which BACKCORD can't yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardButton {
    /// Shown before its label: the emoji itself, or a custom one by
    /// `:name:`, whose picture the message's `emoji` has.
    pub emoji: Option<String>,
    pub label: String,
    pub style: ButtonStyle,
    /// Where a link button leads.
    pub url: Option<String>,
    /// What its app knows it by, when using it asks the app.
    pub custom_id: Option<String>,
    /// What a premium button offers in its app's store.
    pub sku_id: Option<String>,
    pub disabled: bool,
}

/// An option of a select menu in an app's message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardOption {
    pub label: String,
    pub value: String,
    pub description: Option<String>,
    pub default: bool,
    /// Shown before its label: the emoji itself, or a custom one by
    /// `:name:`.
    pub emoji: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonStyle {
    Primary,
    Secondary,
    Success,
    Danger,
    Link,
    Premium,
}

/// A forward's original: who wrote it, once Discord says; where it is,
/// when that's a place this account knows; and when it was written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForwardedFrom {
    pub author: Option<String>,
    pub place: Option<String>,
    pub time: String,
    /// Discord's link to it, where this account knows its channel.
    pub link: Option<String>,
}

/// Whether a message came encrypted (Encrypted Messages), and whether its
/// chat's password opened it; a locked one's body is empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sealed {
    #[default]
    No,
    Opened,
    Locked,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatMessage {
    /// Stable row key across the local echo and its remote event.
    pub id: String,
    /// Link Scams, in Settings › Security: the listed scam domains its
    /// links go to; none while it's off.
    pub scam_links: Vec<String>,
    /// Encrypted Messages, in Settings › Security: whether it came
    /// encrypted, and opened with its chat's password.
    pub sealed: Sealed,
    /// The timeline item that actions apply to: `e:` event ID or `t:` transaction ID.
    pub item: String,
    /// The Discord app that owns interactive components, when one is known.
    pub application_id: Option<String>,
    /// The Discord interaction it answers, by its id.
    pub interaction: Option<String>,
    /// The command whose answer it is, which shows above it as Discord's
    /// "{user} used /{name}", when it doesn't quote a message instead.
    pub used: Option<UsedCommand>,
    pub flags: u64,
    pub author: String,
    /// The author's Matrix user ID, which tells apart people sharing a display name.
    pub sender: String,
    /// Its text hides what's between `||` until clicked, as Discord's does.
    pub spoilers: bool,
    /// The address of the author's avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// The address of the decoration the author wears around it, and how
    /// they draw their name.
    pub decoration: Option<Arc<str>>,
    pub style: Option<Arc<NameStyle>>,
    /// The RGB colour of the author's name, from their highest coloured
    /// Discord role.
    pub color: Option<u32>,
    /// That role's gradient's second colour, and a holographic one's third.
    pub gradient: Option<(u32, Option<u32>)>,
    /// The author is a Discord bot or webhook.
    pub bot: bool,
    /// An app Discord verified, whose tag has a tick.
    pub verified_bot: bool,
    /// The server tag the author wears by their name, on Discord.
    pub tag: Option<ServerTag>,
    /// Forwarded on Discord: its body, files and embeds are the original's.
    pub forwarded: bool,
    /// Where a forward came from, as far as BACKCORD knows.
    pub forwarded_from: Option<ForwardedFrom>,
    /// How many of `attachments`, from the first, are the message's own
    /// files, which its author's edit may take off; none on Matrix.
    pub own_files: usize,
    /// The author joined the server in the last week, which Discord marks
    /// by their name as a new member.
    pub new_member: bool,
    pub body: String,
    /// The body is Markdown source whose sender also sent formatting.
    pub formatted: bool,
    pub time: String,
    /// Seconds since the Unix epoch; zero when unknown.
    pub timestamp: u64,
    pub own: bool,
    pub edited: bool,
    /// When it was last edited, in seconds since the Unix epoch; zero when
    /// it wasn't, or nobody says.
    pub edited_at: u64,
    pub deleted: bool,
    /// Message Logger: what it said before each edit, oldest first, as
    /// Markdown like `body`.
    pub history: Vec<String>,
    /// From someone this account blocked: it shows collapsed until asked for.
    pub blocked: bool,
    /// Mentions this account or a group it's in, other than as a reply to
    /// its message. The timeline highlights it.
    pub mentions_me: bool,
    /// Replies to this account's message, which the timeline highlights
    /// while it's new; see [`Self::highlighted`].
    pub replies_to_me: bool,
    pub delivery: Delivery,
    /// How far its files went, while a Discord message of one's own sends
    /// them.
    pub upload: Option<UploadStage>,
    /// Why it wasn't sent, as Discord said, while [`Delivery::Failed`].
    pub refused: Option<String>,
    pub reply: Option<Reply>,
    pub reactions: Vec<Reaction>,
    /// Files and images, in the order the sender attached them, then the
    /// pictures of `embeds`. Matrix messages carry at most one.
    pub attachments: Vec<Attachment>,
    pub embeds: Vec<Embed>,
    /// A Discord app's buttons and menus, or for a message made of
    /// components, all it shows.
    pub cards: Vec<Card>,
    /// Who and what the body mentions, which it links to.
    pub mentions: Vec<crate::mention::Mentioned>,
    /// The Discord custom emoji its body and reactions show.
    pub emoji: Vec<CustomEmoji>,
    pub can_reply: bool,
    pub can_edit: bool,
    pub can_delete: bool,
    pub can_react: bool,
    /// A sent message whose content can be sent again to another conversation.
    pub can_forward: bool,
    /// Among its conversation's pinned messages.
    pub pinned: bool,
    /// This account may pin it, or unpin it: [`Command::Pin`].
    pub can_pin: bool,
    /// A message of a Discord announcement channel, not published yet,
    /// that this account may publish: [`DiscordCommand::Publish`].
    pub can_publish: bool,
    /// The Discord thread it started, or that it tells of.
    pub thread: Option<ThreadLink>,
    /// The Discord poll it asks.
    pub poll: Option<Poll>,
    /// A Discord voice message's recording, its first attachment, which
    /// plays in place of a file card: [`Command::PlayVoiceMessage`].
    pub voice: Option<VoiceMessage>,
    /// What it tells of, when it's a notice in place of a message, such as
    /// Discord's that someone pinned one; its body says it after its
    /// author's name.
    pub notice: Option<Notice>,
    /// The Discord Activity it tells of, by the id its `activity_instance`
    /// gives, which its card shows while it runs in the conversation
    /// ([`VoiceActivity::named`]).
    pub activity: Option<String>,
    /// The Discord Rich Presence invite it carries, which its card shows.
    pub game_invite: Option<Arc<GameInvite>>,
    /// The Discord soundboard sounds it carries, each a button that plays
    /// it; their tags stay in `body`, for an edit to keep.
    pub sounds: Vec<MessageSound>,
}

/// A soundboard sound in a message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MessageSound {
    pub id: String,
    /// Empty when the message says no more than its id.
    pub name: String,
    /// How loud it plays, from 0 to 100, as whoever added it chose.
    pub volume: u8,
    /// Its Unicode emoji, or its custom emoji's picture.
    pub emoji: Option<String>,
    pub picture: Option<String>,
}

/// How joining a Rich Presence invite's game went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameJoin {
    /// The game running here has its join secret.
    Joined,
    /// Its sender no longer plays it.
    Ended,
    /// No game of its application runs here, ready to be joined.
    NotRunning,
}

/// A Discord message's Rich Presence invite, as its card shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameInvite {
    /// Asking to be invited (type 5), rather than inviting (type 1).
    pub request: bool,
    /// Who sent it, and where: the Discord user, channel and message.
    pub user: String,
    pub channel: String,
    pub message: String,
    /// The game's application, and its name.
    pub application: String,
    pub name: String,
    /// This account sent it.
    pub own: bool,
    /// Inviting to listen along on Spotify (type 3), which names no game:
    /// `application` is empty and `name` is "Spotify".
    pub listen: bool,
}

/// How a Listen Along went, as the linked Spotify answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenAlong {
    /// Spotify plays their song, at their place.
    Playing,
    /// It already plays here.
    Already,
    /// Only a Premium account can be played from elsewhere.
    Premium,
    /// None of the account's Spotify players is open.
    NoDevice,
    /// Spotify refused.
    Refused,
    /// No Spotify is linked, or it didn't answer.
    NoSpotify,
    /// They aren't listening any more.
    Ended,
    /// They're this account.
    Yourself,
}

/// A notice in place of a message, as Discord's client marks it: with an
/// icon, its author's name, and what it tells of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub kind: NoticeKind,
    /// What follows the author's name, such as "joined the server.", in
    /// English. `{}` in it stands for the person it names
    /// (`NoticeKind::Added`, `NoticeKind::Removed`), or else for its author,
    /// whose name then doesn't lead; a notice of the server's own
    /// ([`NoticeKind::authorless`]) has no author's name.
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    /// Its author pinned a message, by item, which it links to.
    Pinned(Option<String>),
    Joined,
    ThreadStarted,
    Call,
    /// A call this account wasn't in.
    MissedCall,
    PollResult,
    /// A closed poll and how it went, which a card under it shows.
    PollClosed(Arc<PollClosed>),
    /// Its author added someone, by user id and name, to the group or thread.
    Added {
        user: String,
        name: String,
    },
    /// Its author removed someone from the group or thread.
    Removed {
        user: String,
        name: String,
    },
    Left,
    Renamed,
    IconChanged,
    Boosted,
    /// An announcement channel was followed into this one.
    Followed,
    DiscoveryRemoved,
    DiscoveryRelisted,
    DiscoveryWarning,
    AutoMod,
    /// A role subscription joined or renewed.
    Subscribed,
    /// A Stage started or ended, or its topic changed.
    Stage,
    Speaker,
    RaisedHand,
    /// The server's security actions turned on or off.
    Security,
    Raid,
    FalseAlarm,
    Purchased,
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
    /// kicking or banning someone, by user id and name.
    Report {
        user: String,
        name: String,
    },
    /// Its author resolved a report in another way.
    ReportClosed,
    VoiceHangout,
    FriendAccepted,
    /// A Matrix sticker or poll, which BACKCORD doesn't show.
    Sticker,
    Poll,
}

/// How a closed poll went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PollClosed {
    /// The poll's message, by item, which the notice leads to.
    pub poll: Option<String>,
    pub question: String,
    /// Every vote cast.
    pub total: usize,
    /// None without votes, or when several answers had the most.
    pub winner: Option<PollWinner>,
    /// Several answers had the most votes.
    pub tied: bool,
}

/// The answer a poll closed with the most votes for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PollWinner {
    pub text: String,
    /// Its emoji, as [`PollAnswer::emoji`].
    pub emoji: Option<String>,
    pub votes: usize,
    /// Its share of the votes, in hundredths.
    pub percent: Option<u64>,
}

impl NoticeKind {
    /// A notice of the server's own, read without its author's name.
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

/// A Discord poll as a message shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Poll {
    pub question: String,
    pub answers: Vec<PollAnswer>,
    /// When it closes, in seconds since the Unix epoch.
    pub expiry: Option<u64>,
    /// It takes votes no more: Discord counted them for the last time.
    pub finalized: bool,
    /// One may pick several answers.
    pub multiselect: bool,
    /// This account may close it now: its author.
    pub can_end: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PollAnswer {
    pub id: u64,
    pub text: String,
    /// Its emoji, as a reaction's key: the emoji itself, or `:name:` for a
    /// custom one, among the message's [`ChatMessage::emoji`].
    pub emoji: Option<String>,
    pub votes: usize,
    pub mine: bool,
}

/// A Discord poll to post.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewPoll {
    pub question: String,
    pub answers: Vec<NewPollAnswer>,
    /// How long it takes votes, in hours.
    pub hours: u32,
    pub multiselect: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewPollAnswer {
    pub text: String,
    /// The emoji itself, or a custom one's `name:id`, as a reaction takes it.
    pub emoji: Option<String>,
}

impl Poll {
    /// Whether it takes votes no more at `now`, in seconds since the Unix epoch.
    pub fn closed(&self, now: u64) -> bool {
        self.finalized || self.expiry.is_some_and(|expiry| expiry <= now)
    }

    /// This account voted.
    pub fn voted(&self) -> bool {
        self.answers.iter().any(|answer| answer.mine)
    }
}

impl ChatMessage {
    /// Whether its pictures open in the viewer: those of a message Discord
    /// doesn't have yet show from the person's own files, and there's
    /// nothing larger to fetch.
    pub fn opens_pictures(&self) -> bool {
        !self.item.starts_with("n:")
    }

    /// Whether the timeline highlights it: a mention always, as Discord's
    /// client does, and a reply to this account's message while it's `new`.
    pub fn highlighted(&self, new: bool) -> bool {
        self.mentions_me || (self.replies_to_me && new)
    }

    /// Its text without what its spoilers hide, for a quote of it.
    pub fn quoted(&self) -> std::borrow::Cow<'_, str> {
        let body = self.naming_sounds(&self.body);
        if self.spoilers {
            crate::spoiler::hide(&body).into()
        } else {
            body
        }
    }

    /// Its text to copy or to show as it is: its sounds, the channels it
    /// links and its times by what they read as, with no tag and no
    /// backslash of BACKCORD's own.
    pub fn as_text(&self) -> String {
        let body = crate::mention::plain(&self.body, &self.mentions);
        self.naming_sounds(&body).into_owned()
    }

    /// Its text `body` with its sounds' names in place of their tags.
    #[cfg(feature = "discord")]
    fn naming_sounds<'a>(&self, body: &'a str) -> std::borrow::Cow<'a, str> {
        if self.sounds.is_empty() {
            return body.into();
        }
        backcord_discord::message::naming_sounds(body, |id| {
            let sound = self.sounds.iter().find(|sound| sound.id == id)?;
            Some(sound.name.clone())
        })
    }

    /// Only Discord's messages carry sounds.
    #[cfg(not(feature = "discord"))]
    #[allow(
        clippy::unused_self,
        reason = "only Discord's build reads the message's sounds"
    )]
    fn naming_sounds<'a>(&self, body: &'a str) -> std::borrow::Cow<'a, str> {
        body.into()
    }

    /// Its first line as plain text ([`plain_snippet`]), its spoilers
    /// hidden: what a dialog about it quotes.
    pub fn snippet(&self) -> String {
        plain_snippet(&self.quoted())
    }

    /// Custom emoji shown by this message's body, reactions and reply quote.
    pub fn all_emoji(&self) -> impl Iterator<Item = &CustomEmoji> {
        self.emoji
            .iter()
            .chain(self.reply.iter().flat_map(|reply| &reply.emoji))
    }
}

/// Where a timeline's new messages start: the index of the first after
/// `seen`, the message last read when it opened or its newest then. A
/// Discord message is after it by its snowflake, which holds even when
/// `seen` isn't loaded, and a Matrix one by its place. It's past the end
/// while `seen` isn't known, or the timeline doesn't have it.
pub fn first_new(messages: &[Arc<ChatMessage>], seen: Option<&str>) -> usize {
    let Some(seen) = seen else {
        return messages.len();
    };
    match crate::discord::item_order(seen) {
        Some(seen) => messages.iter().position(|message| {
            crate::discord::item_order(&message.item).is_some_and(|order| order > seen)
        }),
        None => messages
            .iter()
            .position(|message| message.item == seen)
            .map(|at| at + 1),
    }
    .unwrap_or(messages.len())
}
