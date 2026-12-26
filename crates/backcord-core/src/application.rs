//! Shared client behavior. UI adapters dispatch actions and render the resulting state.
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
};

use crate::{
    chat::{
        self, ChatMember, ChatMessage, ChatRoom, ChatServer, Command, Contact, DiscordCommand,
        Event, ForwardFailure, MentionGroup, Picture, Profile, ProfileRole, Reaction, Reacts,
        Reply, Role,
    },
    discord,
    mention::{self, Candidate, Target},
    network::Network,
    voice::{self, JoinSound, Phase},
};

mod account_places;
mod activity_panel;
mod announcements;
mod arrange;
mod aside;
mod auto_purge;
mod backy;
mod badge_directory;
mod billing;
mod bookmarks;
mod boosts;
mod browse;
mod bulk;
mod call_sound;
mod calls;
mod channel_settings;
mod chat_export;
mod clean_up;
mod commands;
mod compose;
mod cosmetics;
mod data_privacy;
mod delete_all;
mod discord_account;
mod dm_folders;
mod ephemeral;
mod event_calendar;
mod explore;
mod family;
mod favorites;
mod for_you;
mod forum;
mod game_invites;
mod game_status;
pub use game_status::STATUSES_WHILE_PLAYING;
mod badge_farm;
mod gifs;
mod gift;
mod gone;
mod header;
mod henchmen;
mod identity;
mod interactions;
mod inventory;
mod join;
mod limits;
mod link_cards;
mod link_prompts;
mod linked;
mod members;
mod membership;
mod message_asks;
mod messages;
mod mfa;
mod mod_view;
mod new_post;
mod notification_settings;
mod oauth;
mod paced;
mod permissions_viewer;
mod picks;
mod place_search;
mod questify;
mod questify_auto;
mod quests;
mod scheduled;
mod sendguard_hold;
pub use scheduled::{SCHEDULE_DELAYS, ScheduleAction, ScheduleDialog, Scheduled, ScheduledMessage};
pub use sendguard_hold::{HeldSend, MassMentions, MassRole, SendguardAct};
mod app_directory;
mod app_purchase;
mod registration;
mod shop;
pub mod steal;
mod view_as;
mod voice_automations;
mod voice_watch;
pub use picks::Picked;
pub use reaction_faces::{FACE_PEOPLE, ReactionFaces};
pub use server::ServerInfo;
pub use server_lists::Boosters;
pub use voice_automations::{
    VoiceAutomations, leaving_soon, set_voice_automations, voice_automations,
};
mod new_server;
mod own_people;
mod places;
mod polls;
mod preview;
mod profile_editor;
mod profiles;
mod reaction_faces;
mod reactions;
mod recovery;
mod relationships;
mod reporting;
mod rooms;
mod scheduled_event;
mod security;
mod server;
mod server_events;
mod server_lists;
mod server_settings;
mod session;
mod slash;
mod staff;
mod stage;
mod stickers;
mod threads;
mod wipe_dms;

pub use announcements::{FollowAction, FollowDialog, FollowTarget, PublishAction, PublishDialog};
pub use app_directory::{AppDirectory, DirectoryInput};
pub use app_purchase::{AppPurchase, AppPurchaseInput};
pub use arrange::{Landing, MoveSync, ReorderAsk, ReorderRefusal};
pub use auto_purge::AutoPurgeInput;
pub use badge_directory::{BadgeDirectory, BadgesOpen};
pub use badge_farm::{BadgeFarmState, FarmInput};
pub use billing::{Billing, BillingInput, BillingNotice, BillingQuestion, OrderDialog, OrderStage};
pub use bookmarks::{Bookmarks, CustomReminder, ReminderAction, ReminderChoice, reminder_near};
pub use boosts::BoostsPage;
pub use browse::{BrowseChannels, BrowsedChannel, BrowsedKind};
pub use bulk::{ClosedHit, MassActions, MassInput, MassKind, MassStep, user_ids_in};
pub use call_sound::{CallSound, CallSoundInput};
pub use calls::{FULL_VOICE_NOTICE, SpotWait};
pub use channel_settings::{
    BITRATE_FLOOR, ChannelInput, ChannelSection, ChannelSettingsScreen, OverwriteConfirm,
    OverwriteRules, OverwriteState, Overwrites, REQUIRE_TAG, SPOILER_CHANNEL, USER_LIMIT_MOST,
    channel_groups, channel_permission,
};
pub use chat_export::{EXPORT_COUNT, ExportDialog, ExportSpan, Exporting};
pub use clean_up::{CLEAN_UP_MOST, CleanUp, CleanUpInput, INACTIVE_MS, InactiveGroup};
pub use commands::{AppCommands, CommandTarget, SlashCommand};
pub use cosmetics::Cosmetics;
pub use data_privacy::{
    DataInput, DataPrivacy, EMAIL_KINDS, REQUEST_KINDS, RequestBlock, RequestDialog,
};
pub use delete_all::{DeleteAllDialog, DeletingAll, SentPurge};
pub use dm_folders::{DmFolder, DmFolderChange};
pub use event_calendar::{
    CalendarSite, EventCalendar, Occurrence, calendar_link, event_ics, occurrences,
};
pub use explore::{Explore, ExploreJoin, ExploreSort};
pub use family::{Family, FamilyInput};
pub use favorites::{FAVORITE_CATEGORY, FAVORITE_CATEGORY_NAME, FAVORITES, FavoriteChange};
pub use for_you::ForYouInput;
pub use forum::{
    FORUM_TAG_NAME, FORUM_TAGS, ForumInfo, ForumPost, ForumPosts, ForumSort, ForumTagsEditor,
    ForumTagsInput, ForumView, ForumViewChange,
};
pub use gifs::{
    AskedPicture, GifPicker, GifPicture, GifView, favorite_gifs_file, read_favorite_gifs_file,
};
pub use gift::GiftDialog;
pub use gone::deleted_since;
pub use henchmen::{HenchInput, ProfileField};
pub use identity::IdentityInput;
pub use interactions::{InteractionModal, Interactions, ModalField, SelectChoice, SelectMenu};
pub use inventory::{BoostNotice, BoostQuestion, Inventory, InventoryInput};
pub use join::{InviteCard, JoinDialog};
pub use limits::{Disabled, FORWARD_FROM_AGE_RESTRICTED, FORWARD_TO_AGE_RESTRICTED};
pub use link_cards::{EventCard, MessageCard, QuestCard};
pub use link_prompts::{EventPrompt, GiftPrompt, OAuthPrompt, permission_names};
pub use linked::{Linked, LinkedInput, Unlink};
pub use members::{BAN_HISTORY, LONGEST_TIMEOUT, RoleChoice, TIMEOUT_TIMES, timeout_length};
#[cfg(all(feature = "discord", any(test, feature = "test-fixtures")))]
pub use members::{member_server, with_clubs};
pub use membership::{GuideDialog, MembershipDialog, MembershipStep};
pub use message_asks::{ActivityConsent, Asked, FilePreview, MessageAsk, file_preview_key};
pub use mfa::MfaPrompt;
pub use mod_view::{Fetched, ModPermissions, ModView};
pub use new_post::{NewPost, POST_TAGS, POST_TITLE_LIMIT};
pub use new_server::{
    NewServerAction, NewServerDialog, NewServerStep, SERVER_NAME_LIMIT, SERVER_TEMPLATES,
};
pub use notification_settings::NotificationPlace;
pub use oauth::OAuthDialog;
pub use own_people::{BoardEdit, BoardGames, COMMENT_LIMIT, FriendSuggestions};
pub use paced::{PacedRun, all_went, paced_step};
pub use permissions_viewer::{
    PermissionRow, PermissionSource, PermissionsGroup, PermissionsOf, PermissionsView,
};
pub use place_search::{Place, SWITCHER_LINK, SWITCHER_PERSON, SwitcherLink, SwitcherSection};
pub use places::{
    ARCHIVE_AFTER, AccessInput, CHANNEL_TOPIC_LIMIT, ChannelAccess, ChannelAsk, ChannelDialog,
    DEFAULT_ARCHIVE_AFTER, GroupChoice, GroupMemberDialog, INVITE_AGES, INVITE_USES, InviteDialog,
    InvitePerson, LeaveDialog, ListedCategory, SLOWMODES, ThreadStatus, set_invite_defaults,
    topic_limit,
};
pub use polls::{
    ANSWER_LIMIT, DraftAnswer, POLL_ANSWERS, POLL_HOURS, PollDraft, PollEdit, QUESTION_LIMIT,
};
pub use profile_editor::{
    BIO_LIMIT, NAME_LIMIT, NitroSquad, NotAColour, PRONOUNS_LIMIT, PictureEdit, ProfileEditor,
    ProfileText, parse_colour,
};
pub use questify::{
    QuestGroup, Questify, REWARD_KINDS, Subsort, TASK_KINDS, TOLD_COMPLETED, TOLD_EXCLUDED,
    TOLD_NEW,
};
pub use quests::{QuestBeat, QuestBusy, QuestFilter, QuestInput, QuestSort, QuestTab, QuestsPage};
pub use reactions::{ReactionTip, ReactionsWindow, TIP_PEOPLE};
pub use recovery::{
    Done, LinkIntent, LinkStep, PasswordKind, Recover, ResetMfa, Secret, Suspension,
};
pub use registration::{NewAccount, Registration, UsernameCheck};
pub use reporting::{
    Button as ReportButton, Choice as ReportChoice, Element as ReportElement,
    ElementKind as ReportElementKind, FreeText as ReportFreeText, Menu as ReportMenu,
    Node as ReportNode, Offer as ReportOffer, Preview as ReportPreview, Remedy as ReportRemedy,
    ReportDialog, ReportInput, ReportProblem, ReportStage, ReportTarget, Step as ReportStep,
    Walk as ReportWalk,
};
pub use rooms::{MUTE_TIMES, MenuChoice, network_id, network_link};
pub use scheduled_event::EventDialog;
pub use security::{
    AccountEditor, Devices, Dialog as AccountDialog, Field as AccountField, Loaded, LogOut,
    PASSWORD_LENGTH, REVIEW_NOTE_LENGTH, Security, SecurityInput, Step as AccountStep,
    totp_address,
};
pub use server_events::{
    EVENT_DESCRIPTION_LIMIT, EVENT_EXTERNAL, EVENT_LOCATION_LIMIT, EVENT_NAME_LIMIT, EVENT_STAGE,
    EVENT_STEPS, EVENT_UPCOMING, EVENT_VOICE, EndEventAsk, EventField, EventForm, EventsAction,
    EventsDialog, EventsPage, RsvpAsk, SERIES_SHOWN, local_date_time,
};
pub use server_settings::{
    ADD_MEMBERS_LIMIT, AFK_TIMEOUTS, AUDIT_ACTIONS, AUDIT_PAGE, AUTOMOD_PRESETS, AUTOMOD_TIMEOUTS,
    AddMembers, ApplicationInput, ApplicationsPage, AuditInput, AuditKind, AuditLine, AuditLogPage,
    AuditRow, AuditSpan, AuditTarget, AuditWords, AutomodForm, AutomodInput, AutomodPage,
    AutomodText, BAN_REASONS, BANNERS, BANS_BATCH, BANS_PER_PAGE, BOOSTED, BULK_ROLES_LIMIT,
    BanInput, BansPage, BoostPage, BulkDialog, BulkKind, DEFAULT_ROLE_COLOR, DESCRIPTION_LIMIT,
    DeleteAsk, EMOJI_NAME_LIMIT, EmojiInput, EmojiPage, EmojiUpload, EngagementPage,
    ExpressionRules, FILTER_ALL, HIGHEST_VERIFICATION, HOLOGRAPHIC, InsightsInput, InsightsPage,
    InviteInput, InvitesPage, LEVEL_BOOSTS, ListDialog, MEMBER_DATES, MEMBER_JOIN_METHODS,
    MEMBER_PAGE_SIZES, MEMBER_SIGNALS, MEMBER_SORTS, MEMBERS_CHUNK, MemberFilters, MemberInput,
    MembersPage, MfaRule, OFFICIAL_DEFAULT_COLOR, OfficialPage, Ownership, OwnershipInput,
    PAUSE_HOURS, PRUNE_DAYS, Page as SettingsPage, PermissionGroup, PermissionInfo, PermissionLock,
    ProfilePage, PruneDialog, ROLE_COLORS, ROLE_NAME_LIMIT, ROLE_PERMISSIONS, RoleConfirm,
    RoleDraft, RoleInput, RoleLock, RoleRules, RoleStyle, RoleTab, RolesPage, SELECT_LIMIT,
    SETUP_TIPS, SOUND_NAME_LIMIT, SOUND_NAME_MIN, STICKER_DESCRIPTION_LIMIT, STICKER_NAME_LIMIT,
    SafetyChoice, SafetyPage, SecurityDraft, ServerSettings, SettingsChoice, SettingsText,
    SettingsToggle, SoundForm, SoundInput, SoundsPage, StickerCard, StickerDraft, StickerInput,
    StickersPage, TransferAsk, WEBHOOK_NAME_LIMIT, WEBHOOK_NAMES, WELCOME, WELCOME_STICKER,
    WebhookDraft, WebhookInput, WebhooksPage, elevated_permissions, emoji_name, list_entries,
};
pub use server_settings::{AccessPage, RULE_LIMIT, RULES_MOST, ServerAccessInput};
pub use server_settings::{
    COMMAND_OVERRIDE_LIMIT, CommandContext, CommandEdit, CommandInput, CommandLock, CommandPerms,
    DenyLock, OVERWRITE_CHANNEL, OVERWRITE_ROLE, OVERWRITE_USER, Picker, PickerRow, SelfDeny,
    all_channels,
};
pub use server_settings::{
    CommunityInput, CommunityPage, EnableForm, EnableTick, LOCALES, NEW_CHANNEL, OnboardingPage,
    PromptFlag, TEMPLATE_DESCRIPTION_LIMIT, TEMPLATE_NAME_LIMIT, TemplatePage, WelcomePage,
};
pub use server_settings::{HeldDelete, LEAVE_TRIES, TAG_PALETTES, TagPage};
pub use server_settings::{IntegrationsTab, ListedKind, audit_kind, audit_target};
pub use shop::{
    BILLING_PAGE, Checkout, CheckoutStage, Shop, ShopFilter, ShopInput, ShopPay, ShopSection,
    ShopSort,
};
pub use slash::{CommandDraft, CommandRow, OptionDraft};
pub use staff::{AuthorFacts, Staff};
pub use stage::{
    CallStage, LiveStage, STAGE_TOPIC_LIMIT, StageInput, StagePerson, StageRole, StageState,
    Standing, TopicEditor,
};
pub use steal::{CopyDialog, CopyInput, Copyable};
pub use stickers::{FREQUENT_STICKERS, ServerStickers, StickerPicker, StickerPicture, StickerUse};
pub use threads::{
    NewThread, THREAD_NAME_LIMIT, ThreadFrom, ThreadList, ThreadSearch, ThreadSections,
    default_thread_name,
};
pub use view_as::ViewAs;
pub use voice_watch::{VoiceChange, VoiceLogEntry};
pub use wipe_dms::{WipeDms, WipeInput, WipeQueue, WipeReport, WipeTarget};

use calls::call_sounds;
use compose::has_markdown;
use preview::{preview_members, sample_actions};
use profiles::{dm_profile, keep_board, names_games, same_board};

/// How many people the composer suggests for an `@` word, and how many roles
/// and groups after them.
const MENTION_SUGGESTIONS: usize = 8;
const MENTION_GROUPS: usize = 4;

/// The notice once the chat backend stopped for good.
const SIGN_IN_AGAIN: &str = "The connection was lost. Sign in again to continue the session.";

/// Why what waited on a backend that stopped didn't end: it often starts
/// again by itself, so this doesn't ask to sign in.
const STOPPED: &str = "The connection was lost before this finished. Try again.";

/// Reactions offered before someone has used any, in order.
pub const DEFAULT_REACTIONS: [&str; 4] = ["👍", "❤️", "😂", "🎉"];

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Navigation {
    #[default]
    DirectMessages,
    Server(String),
    /// The Discord account's Favorites, from any server; see `favorites.rs`.
    Favorites,
}

/// The dialog for starting a DM, while it's open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewDm {
    pub query: String,
    /// Who each network found for the query.
    pub discord: Vec<Contact>,
    pub matrix: Vec<Contact>,
    /// The friends ticked for a new group DM, in the order chosen; with one
    /// alone, their DM.
    pub chosen: Vec<Contact>,
    /// A DM is starting, or a group being made.
    pub starting: bool,
    pub error: Option<String>,
}

/// What [`DiscordLink::Failed`] says when Discord turns the email or phone
/// number and password away, which the sign-in form shows beside both
/// fields, as Discord's does.
pub const INVALID_LOGIN: &str = "Login or password is invalid.";

/// The required action of a password Discord wants changed, as the
/// sign-in's `required_actions` names it.
pub const REQUIRED_PASSWORD: &str = "UPDATE_PASSWORD";

/// A linking's task that ended without its result.
pub const LINK_BROKE: &str = "Something went wrong. Try again.";

/// What a field left empty says, as Discord's forms say it.
pub const FIELD_REQUIRED: &str = "This field is required";

/// The required action that asks the account to agree again to Discord's
/// Terms of Service and Privacy Policy, after they changed; it doesn't stop
/// the account from using Discord. The others start `REQUIRE_`.
pub const REQUIRED_AGREEMENTS: &str = "AGREEMENTS";

/// Linking a Discord account by QR code or token, while it's under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscordLink {
    /// Discord is checking a pasted token.
    Checking,
    /// Discord wants a two-factor code to finish a password sign-in: the
    /// ticket it sent, the options of a passkey's request when the account
    /// has one, and what was wrong with the last try.
    Mfa {
        ticket: String,
        passkey: Option<String>,
        error: Option<String>,
        /// The account can get the code by text message, as Discord's
        /// "Receive auth code via SMS" offers; and where it went, partly
        /// hidden, once texted, the code typed then being that one, until
        /// the person turns back to their app's or a backup code.
        sms: bool,
        texted: Option<String>,
        /// The account has an authenticator app's codes; without, a backup
        /// code, a text or a passkey.
        totp: bool,
        /// The sign-in, as Discord named it, which goes back with the code.
        instance: Option<String>,
    },
    /// Its owner disabled the account, or asked for it to be deleted
    /// (`scheduled`): Discord's "Restore Account" signs in again with the
    /// same login and password and restores it.
    Disabled {
        login: String,
        password: Secret,
        scheduled: bool,
    },
    /// Discord wants a captcha solved first, on the page at this address,
    /// open in the browser.
    Captcha(String),
    /// Discord doesn't know the place the password sign-in came from: the
    /// email's link, or for a phone number the code texted to it
    /// (`phone`), confirms it. The sign-in goes again with the same login.
    Location {
        login: String,
        password: Secret,
        phone: Option<String>,
        error: Option<String>,
        /// A new code was texted.
        sent: bool,
    },
    /// Forgotten password and account recovery: the screens that take an
    /// email's link.
    Recover(Recover),
    /// Discord suspended the account: its violations, to ask a review of.
    Suspended(Suspension),
    Failed(String),
}

/// Linking by QR code, beside the sign-in form, as Discord's login page
/// keeps its code beside the form: a password tried, refused or asking for
/// a second factor leaves it, and its news leaves the form's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QrLink {
    /// BACKCORD is asking Discord for a code.
    Starting,
    /// The code to scan, as the address it carries.
    Code(String),
    /// Someone scanned it, by their username and avatar, and confirms on
    /// their phone.
    Scanned { name: String, avatar: String },
    /// They confirmed, and Discord wants a captcha solved first, on the
    /// page at this address, open in the browser.
    Captcha(String),
    /// No code could be had: why, with Try again.
    Failed(String),
}

impl QrLink {
    /// Whether its connection is under way, so asking again starts nothing.
    pub fn running(&self) -> bool {
        !matches!(self, QrLink::Failed(_))
    }
}

/// The dialog that sends a friend request by Discord username.
#[derive(Clone, Debug, Default)]
pub struct AddFriend {
    pub sending: bool,
    /// The last request's outcome: who it went to, or why it didn't.
    pub outcome: Option<Result<String, String>>,
    /// Whom Discord suggests, below.
    pub suggestions: FriendSuggestions,
}

/// A dialog from a Discord DM's or member's menu about its person: writing
/// a note or a friend nickname, confirming an unfriending or a block, or in
/// a server, their nickname, a timeout, a kick or a ban.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonDialog {
    pub user: String,
    /// Their name, as the DM or the server shows it.
    pub name: String,
    pub ask: PersonAsk,
    /// Where in Discord's client it was asked from, which unfriending and
    /// blocking tell Discord, such as "ContextMenu".
    pub location: &'static str,
    /// The note, nickname or reason as it stands; `None` while the note is
    /// on its way.
    pub text: Option<String>,
    pub saving: bool,
    pub error: Option<String>,
    /// The Discord server, by its server id, for a member's dialog.
    pub server: Option<String>,
    /// Which of a timeout's [`TIMEOUT_TIMES`], or of a ban's
    /// [`BAN_HISTORY`], is chosen; one past a timeout's, its own length.
    pub choice: usize,
    /// A timeout's own length as written, such as "2h 30m", which
    /// [`timeout_length`] reads.
    pub length: String,
    /// The others picked with `user`, whom its answer acts on too.
    pub others: Vec<String>,
    /// How many of a member change's answers are still to come.
    pub pending: usize,
}

/// What a [`PersonDialog`] asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersonAsk {
    /// Whether to start a call with them, unless told not to ask again.
    Call,
    Note,
    /// The nickname this account gives a friend.
    Nickname,
    /// Local Nicknames: a name only this account sees, for anyone.
    LocalName,
    /// User Notes: a note only this account sees, without Discord's limit.
    LocalNote,
    /// User Flags: a label only this account sees, by their messages.
    LocalFlag,
    /// User PFP, Edit Users, Disguise and Friend Tags: a look of theirs
    /// only this account sees.
    LocalLook(crate::people_plus::LocalLook),
    /// Name History: the names they went by, to read.
    NameHistory,
    Unfriend,
    Block,
    // A server member's, with [`Action::AskMember`].
    /// Their nickname in the server, this account's own included.
    ServerNickname,
    Timeout,
    Kick,
    Ban,
}

/// The dialog that sets the Discord custom status.
#[derive(Clone, Debug, Default)]
pub struct StatusEditor {
    pub saving: bool,
    pub error: Option<String>,
}

/// When a custom status clears itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearAfter {
    Never,
    Minutes(u32),
    /// At the next local midnight.
    Today,
}

impl ClearAfter {
    /// Unix milliseconds when it clears, from `now`.
    fn at(self, now: chrono::DateTime<chrono::Local>) -> Option<u64> {
        let at = match self {
            ClearAfter::Never => return None,
            ClearAfter::Minutes(minutes) => now + chrono::Duration::minutes(minutes.into()),
            ClearAfter::Today => now
                .date_naive()
                .succ_opt()?
                .and_hms_opt(0, 0, 0)?
                .and_local_timezone(chrono::Local)
                .earliest()?,
        };
        u64::try_from(at.timestamp_millis()).ok()
    }
}

impl NewDm {
    /// Everyone found, Discord's first.
    pub fn people(&self) -> impl Iterator<Item = &Contact> {
        self.discord.iter().chain(&self.matrix)
    }

    /// Whether `user` is ticked.
    pub fn has_chosen(&self, user: &str) -> bool {
        self.chosen.iter().any(|person| person.id == user)
    }

    /// How many more may be ticked: a group holds [`GROUP_LIMIT`], this
    /// account included.
    pub fn room_left(&self) -> usize {
        (GROUP_LIMIT - 1).saturating_sub(self.chosen.len())
    }

    /// A group of those ticked is being made.
    fn grouping(&self) -> bool {
        self.starting && self.chosen.len() > 1
    }
}

/// A DM's pinned messages, while their list is open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pins {
    pub room: String,
    /// The latest pinned first; `None` while they're on their way.
    pub messages: Option<Result<Vec<ChatMessage>, String>>,
    /// The items unpinned since: an answer still on its way lists them.
    pub unpinned: Vec<String>,
    /// Those of them taken off the list, each with its place among all of
    /// them, to put back should Discord refuse.
    pub removed: Vec<(usize, ChatMessage)>,
}

/// A search, while its results show: of a DM, or of a whole Discord server,
/// which stays open while its channels do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Search {
    /// Where it looks: a DM's room id, or a Discord server's id.
    pub place: String,
    pub query: String,
    pub sort: chat::SearchSort,
    /// The words Discord was asked for, which the results highlight.
    pub words: String,
    /// How many messages it found in all, and the page of them shown, in
    /// `sort`'s order, from 0.
    pub total: u32,
    pub page: u32,
    pub results: Vec<chat::SearchHit>,
    /// A page of results is on its way.
    pub loading: bool,
    /// Discord is indexing what's searched, before it finds anything.
    pub indexing: bool,
    /// Discord found some but is still indexing older messages.
    pub indexing_older: bool,
    pub error: Option<String>,
    /// The results from people this account blocked or ignores show, as
    /// they don't until asked for.
    pub show_hidden: bool,
}

/// How many results a page of a search holds, as Discord sends them, and
/// the most pages Discord's client goes to.
pub const SEARCH_PAGE: u32 = 25;
pub const SEARCH_PAGES: u32 = 400;

impl Search {
    /// How many pages its results take, at most [`SEARCH_PAGES`].
    pub fn pages(&self) -> u32 {
        self.total
            .min(SEARCH_PAGE * SEARCH_PAGES)
            .div_ceil(SEARCH_PAGE)
    }
}

/// Adding friends to a DM, while the picker is open: to a one-to-one DM
/// it makes a new group, with the other person too.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddPeople {
    pub room: String,
    pub query: String,
    /// The friends chosen, by user id, in the order chosen.
    pub chosen: Vec<String>,
    pub adding: bool,
    pub error: Option<String>,
    /// The group DM that already holds just the DM's other person and those
    /// chosen, by room id and name.
    pub same: Option<(String, String)>,
    /// A group's invite link, once made with "Or, send an invite link":
    /// being made, the link, or why it wasn't.
    pub making_link: bool,
    pub link: Option<String>,
    pub link_error: Option<String>,
}

/// The most people in a Discord group DM, this account included.
pub const GROUP_LIMIT: usize = 10;
/// How long a group DM's invite link lasts, in seconds: a day, as
/// Discord's client asks.
pub const GROUP_INVITE_AGE: u32 = 86_400;

/// The most conversations a message is forwarded to at once, as Discord's
/// client allows.
pub const FORWARD_LIMIT: usize = 5;

/// The most messages the inbox's Keywords keeps, Keyword Notify's.
pub const KEYWORD_HITS: usize = 100;

/// A message being forwarded, while its dialog is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Forwarding {
    /// The room the messages are in, and their items there, in the
    /// timeline's order.
    pub room: String,
    pub items: Vec<String>,
    /// What the dialog shows of it: its text, or its first file's name.
    pub quote: String,
    /// The conversations chosen, in the order chosen, up to
    /// [`FORWARD_LIMIT`].
    pub chosen: Vec<String>,
    /// The message added to it when it was last sent, which the dialog
    /// shows again after a failure.
    pub note: String,
    /// Why it couldn't be forwarded to those chosen, after a try that
    /// failed there.
    pub error: Option<String>,
    /// What the dialog's search looks for.
    pub query: String,
    /// Those chosen when the search last changed, which list first while
    /// it's empty; see [`AppState::forward_places`].
    pub pinned: Vec<String>,
}

/// The conversations this account used, which rank where a message is
/// forwarded and where the quick switcher goes; see
/// [`AppState::forward_places`] and [`AppState::switcher_places`].
#[derive(Default)]
pub struct PlacesUsed {
    /// By Discord server or channel id, as Discord's clients counted them,
    /// with this session's uses added.
    uses: HashMap<String, chat::PlaceUses>,
    /// This session's uses, by channel id, added again to each count that
    /// comes.
    pending: Vec<(String, u64)>,
    /// The conversations opened this session, of every network, the latest
    /// first, up to sixteen.
    visited: Vec<String>,
    /// Discord's counts came, or were asked for.
    fresh: bool,
    asked: bool,
    /// Counts changes to the counts and to those opened lately.
    changes: u64,
}

/// A forward sent, until each conversation it went to answers.
struct ForwardSent {
    forwarding: Forwarding,
    waiting: Vec<String>,
    /// Where it wasn't forwarded, and why.
    failed: Vec<(String, String)>,
    /// Where the message added to it wasn't sent, and why.
    notes_unsent: Vec<(String, String)>,
}

/// An image attachment shown large, and the message's other images to step to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Viewer {
    pub item: String,
    /// The attachment shown, by its place in the message.
    pub index: usize,
    /// Images at viewing size by attachment: `None` while one downloads,
    /// else the image or why it can't show.
    pub pictures: HashMap<usize, Option<Result<Arc<Picture>, &'static str>>>,
}

/// The most the viewer's pictures take beside the one shown, but for the
/// nearest [`VIEWED_NEAREST`]: about five at one pixel each. One stepped
/// back to after it went comes from the disk again.
const VIEWED_BYTES: usize = 48 * 1024 * 1024;
/// The pictures beside the one shown that stay however large: a step either
/// way shows its picture at once.
const VIEWED_NEAREST: usize = 2;

impl Viewer {
    /// Keeps the picture that came for the attachment at `index` of `count`,
    /// letting go of those furthest from the one shown past [`VIEWED_BYTES`].
    fn keep(&mut self, index: usize, count: usize, picture: Result<Arc<Picture>, &'static str>) {
        self.pictures.insert(index, Some(picture));
        let shown = self.index;
        let mut others: Vec<(usize, usize)> = self
            .pictures
            .iter()
            .filter(|(at, _)| **at != shown)
            .filter_map(|(at, kept)| match kept {
                Some(Ok(picture)) => Some((*at, picture.rgba.len())),
                _ => None,
            })
            .collect();
        // Stepping goes round: the last is beside the first.
        others.sort_by_key(|(at, _)| {
            let apart = at.abs_diff(shown);
            apart.min(count.saturating_sub(apart))
        });
        let mut bytes = 0;
        for (place, (at, size)) in others.into_iter().enumerate() {
            bytes += size;
            if place >= VIEWED_NEAREST && bytes > VIEWED_BYTES {
                self.pictures.remove(&at);
            }
        }
    }
}

/// A person's profile card: beside the member list, or large over the window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileView {
    pub profile: Profile,
    /// The room it was opened in, whose server's profile it shows.
    pub room: Option<String>,
    pub large: bool,
    /// The rest of a Discord profile is on its way.
    pub loading: bool,
    /// It shows the profile BACKCORD kept from before while Discord's comes.
    pub kept: bool,
    /// Why Discord didn't give the rest.
    pub note: Option<String>,
    /// Whether `profile`'s note, this account's on them, is Discord's.
    pub note_load: NoteLoad,
    /// When Discord was last asked for it.
    pub asked: Option<std::time::Instant>,
    /// It's asked for again while it shows, which nothing on screen says.
    pub refreshing: bool,
    /// Its person changed since it was asked for.
    pub changed: bool,
    /// This account's board was put in another order since it was asked for
    /// again: the answer on its way may have the order before.
    pub board_moved: bool,
    /// The full profile's Board, Activity or Wishlist tab has been opened,
    /// so a profile that comes later is asked after in turn.
    pub board_open: bool,
    pub activity_open: bool,
    pub wishlist_open: bool,
}

/// Whether Discord told this account's note on someone. Until it did there
/// may be one, which a note written over it would erase unseen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoteLoad {
    #[default]
    Loading,
    /// It didn't come, and can be asked for again.
    Failed,
    /// It came, empty for none.
    Came,
}

/// A tab on the full profile that asks Discord for more when it first opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileTab {
    Board,
    Activity,
    Wishlist,
}

/// A screen the top of the DM list opens in place of a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DmScreen {
    /// The Discord friends list.
    Friends,
    /// Friend requests, message requests and spam.
    Requests,
    /// Discord's Shop.
    Shop,
    /// Discord's App Directory.
    Apps,
}

/// Somewhere the main area shows, which the title bar's back and forward
/// arrows return to. Settings are not one: they open over the window, as in
/// Discord's client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryPlace {
    /// A conversation, by its room id.
    Room(String),
    /// A screen of the DM list.
    Dm(DmScreen),
    /// Browse Channels, for the server with this id.
    Browse(String),
    /// Server Boosts, for the server with this id.
    Boosts(String),
}

/// A role someone clicked in a message: its name and the members known to have it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleView {
    pub id: String,
    pub name: String,
    pub color: Option<u32>,
    /// `None` while they're on their way.
    pub members: Option<Vec<ChatMember>>,
}

/// What the composer's next send does in a room, besides sending a new message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Compose {
    Reply {
        item: String,
        author: String,
        body: String,
        emoji: Vec<chat::CustomEmoji>,
        /// Whether the reply notifies the person it replies to.
        ping: bool,
    },
}

/// A message of this account's being edited in place, as Discord's inline
/// editor does: its own field, apart from the room's draft and from a reply
/// the composer has open. One message is edited at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editing {
    /// The room the message is in, which may be the thread beside.
    pub room: String,
    pub item: String,
    /// The text as it stands in the field.
    pub text: String,
    /// The text the field started with, to tell an edit that changed nothing.
    pub original: String,
    /// The message's own files taken off, by their place among its
    /// attachments, in the order taken.
    pub removed: Vec<usize>,
    /// Add Attachments: files that go with the edit, after those it keeps.
    pub added: Vec<chat::Staged>,
    /// Silent Edit: saved as a new message with the new text, quietly,
    /// answering what the old one answered, and the old one deleted, so
    /// nobody is notified and no "(edited)" shows.
    pub silent: bool,
}

/// An edit on its way to Discord, as it was saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saving {
    pub edit: Editing,
    /// What was written in the composer and went as this edit, with Message
    /// Burst or Sed Edit: refused, it goes back there.
    pub joined: Option<String>,
}

/// The inbox's messages: those of its Mentions tab, or of its Unreads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inbox {
    /// The mentions marked read here: an answer on its way lists them.
    pub dismissed: Vec<String>,
    pub mentions: bool,
    /// The Mentions tab's filters its messages were asked with.
    pub filter: crate::chat::MentionFilter,
    pub messages: Vec<crate::chat::InboxMessage>,
    /// Asked for, and not come yet.
    pub loading: bool,
    pub error: Option<String>,
}

/// The most rooms, and the most people, [`RoomsAt`] keeps: many times what a
/// window asks for at once.
const ROOMS_AT: usize = 512;

/// Places in [`AppState::rooms`], which holds every channel of every server:
/// looking through it took a while for each tile of a call.
#[derive(Default)]
struct RoomsAt {
    rooms: HashMap<String, usize>,
    /// By the person of a DM; none for one without, which only holds for the
    /// list `of` says: how many times it changed, and where and how long it is.
    people: HashMap<String, Option<usize>>,
    of: (u64, usize, usize),
}

#[derive(Default)]
pub struct AppState {
    /// Server mutes and deafens waiting for someone to join voice, by
    /// server and user, as Discord takes them only in voice.
    pub pending_server_voice: Vec<(String, String, crate::chat::MemberChange)>,
    /// The inbox's messages, for its tab, as Discord last gave them.
    pub inbox: Inbox,
    /// The inbox's For You, the newest first, as Discord last gave it.
    pub for_you: Loaded<Vec<crate::chat::ForYou>>,
    /// Those taken away since: an answer still on its way lists them.
    pub for_you_removed: Vec<String>,
    /// The account's bookmarked messages, as the inbox's Bookmarks lists them.
    pub bookmarks: Bookmarks,
    /// Relationship Notifier's alerts, the newest first, as the inbox's
    /// Friend Alerts lists them.
    pub relationship_alerts: Vec<crate::relationship_alerts::RelationshipAlert>,
    /// Keyword Notify's messages, the newest first, as the inbox's Keywords
    /// lists them; the newest [`KEYWORD_HITS`] since BACKCORD started.
    pub keyword_hits: Vec<chat::KeywordHit>,
    /// The "channel_extras" plug-ins' reads, by key: `None` while asked, then
    /// Discord's JSON or what went wrong. Those that came go as the dialog
    /// that shows them closes.
    pub channel_extras_reads:
        std::collections::BTreeMap<String, Option<Result<serde_json::Value, String>>>,
    /// Developer Portal's requests (`developer_tools`), by key: `None` while one is
    /// on its way, then Discord's answer or why it failed.
    pub developer_tools_dev:
        std::collections::BTreeMap<String, Option<Result<serde_json::Value, String>>>,
    /// Bots' controls and forms used, waiting for Discord's word.
    pub interactions: Interactions,
    /// The open room's apps' commands, once the person typed `/`.
    pub app_commands: AppCommands,
    /// A bot's form, open.
    pub interaction_modal: Option<InteractionModal>,
    /// The `/` picker and the app command being written in the composer.
    slash: slash::Slash,
    /// The message whose control last failed, and what its components say.
    pub interaction_failed: Option<(String, String)>,
    /// The choices of a bot's select menu, in a message or a form, open.
    pub select_menu: Option<SelectMenu>,
    pub voice: voice::State,
    /// Discord is linked on this device and connected.
    pub discord_online: bool,
    /// The linked Discord account's user id.
    pub discord_user: Option<String>,
    /// The other Discord accounts whose logins are kept, to switch to.
    pub saved_accounts: Vec<chat::SavedAccount>,
    /// The Discord accounts Discord signed out of this device, which the
    /// sign-in screen offers to sign in to again.
    pub signed_out_accounts: Vec<chat::SignedOutAccount>,
    /// Its status as its settings keep it: `online`, `idle`, `dnd` or
    /// `invisible`.
    pub discord_presence: Option<String>,
    /// Its friends, by user id, and friend requests waiting for an answer.
    pub discord_friends: Arc<[String]>,
    /// Those it blocked, by name, and those it ignores, by user id.
    pub discord_blocked: Vec<chat::Blocked>,
    pub discord_ignored: Arc<[String]>,
    /// Who is who, as the Discord service knows them.
    #[cfg(feature = "discord")]
    pub discord_names: Option<backcord_discord::service::SharedNames>,
    /// DMs pinned to the top of the DM list on this device, by room id, the
    /// first pinned first.
    pub pinned: Vec<String>,
    /// The DM list's folders on this device, in order; see `dm_folders.rs`.
    pub dm_folders: Vec<DmFolder>,
    /// The Discord account's Favorites, in order; see `favorites.rs`.
    pub favorites: Vec<chat::Favorite>,
    pub person_dialog: Option<PersonDialog>,
    /// The people picked together with Ctrl, whose menu acts on them all.
    pub picked: Vec<Picked>,
    /// The invite dialog of a Discord server or channel, while it's open.
    pub invite: Option<InviteDialog>,
    /// Join a Server, while it's open.
    pub join: Option<JoinDialog>,
    /// The cards under messages for the invites they link to, by the
    /// invite's code: each is asked of Discord once, as a message linking
    /// to it first shows.
    pub invite_cards: HashMap<String, InviteCard>,
    /// The cards under messages for the scheduled events they link to, by
    /// the event's id, asked of Discord as the invites.
    pub event_cards: HashMap<String, EventCard>,
    /// The cards under messages for the quests they link to that aren't in
    /// this account's list, by the quest's id, asked of Discord as the
    /// invites.
    pub quest_cards: HashMap<String, QuestCard>,
    /// The cards under messages for the Discord messages they link to, by
    /// the linked message's id: each is taken from the timeline or asked
    /// of Discord once, as a message linking to it first shows.
    pub message_cards: HashMap<String, MessageCard>,
    /// Message links show no card under their message, and aren't looked
    /// up; see [`Action::HideMessageLinks`].
    pub hide_message_links: bool,
    /// Badge Spoofer's settings: the badges this account's own profile
    /// shows on this screen alone; see [`Action::SpoofBadges`].
    pub badge_spoofer: crate::badge_spoofer::BadgeSpoofer,
    /// Explore servers, while it's open.
    pub explore: Option<Explore>,
    /// A Discord server's rules and questions for its members, while
    /// their dialog is open.
    pub membership: Option<MembershipDialog>,
    /// A Discord server's Server Guide, while its dialog is open.
    pub server_guide: Option<GuideDialog>,
    /// The room a Server Guide's task was opened in that's done by talking
    /// there, until a message goes.
    pub guide_task: Option<String>,
    /// The application a clicked authorization link opened, while its
    /// dialog is open.
    pub oauth: Option<OAuthDialog>,
    /// The scheduled event a clicked event link opened, while its
    /// dialog is open.
    pub scheduled_event: Option<EventDialog>,
    /// A server's Events dialog, while it's open.
    pub events_dialog: Option<EventsDialog>,
    /// Create a server, while it's open.
    pub new_server: Option<NewServerDialog>,
    /// The gift a clicked gift link opened, while its dialog is open.
    pub gift: Option<GiftDialog>,
    /// The codes of the gifts being redeemed, until Discord answers, so a
    /// dialog closed and opened again meanwhile shows the answer.
    pub redeeming_gifts: Vec<String>,
    /// The dialog that makes, changes or deletes a Discord channel or
    /// category, while it's open.
    pub channel_dialog: Option<ChannelDialog>,
    /// Asks before leaving a Discord server or group DM, while it's open.
    pub leave: Option<LeaveDialog>,
    /// Asks before a Discord group DM's owner removes someone from it or
    /// makes them its owner, while it's open.
    pub group_member: Option<GroupMemberDialog>,
    /// Asks before Cancella tutto in a Discord DM or server, while it's open.
    pub delete_all: Option<DeleteAllDialog>,
    /// Cancella tutto going on, in each DM or server.
    pub deleting_all: Vec<DeletingAll>,
    /// Backy Scanner's selective purge going on, or the last one, ended.
    pub sent_purge: Option<SentPurge>,
    /// Solo media and Solo testo: the chats asked for, and the plug-ins'
    /// switches.
    pub auto_purge: crate::auto_purge::AutoPurges,
    /// Clean Up Inactive Group DMs' dialog, while it's open.
    pub clean_up: Option<CleanUp>,
    /// Bulk Actions' dialog, while it's open.
    pub mass_actions: Option<MassActions>,
    /// Delete all DMs going on, or the last run, ended.
    pub wipe_dms: Option<WipeDms>,
    /// The DMs and groups the data package read lists, open ones too.
    pub dm_package: Vec<crate::data_package::PackageDm>,
    /// Voice Watch's log, newest first.
    pub voice_log: std::collections::VecDeque<VoiceLogEntry>,
    /// Copy Emoji & Stickers' dialog, while it's open.
    pub copy_expressions: Option<CopyDialog>,
    /// Export Chat's dialog, while it's open.
    pub chat_export: Option<ExportDialog>,
    /// The chat being exported, while one is.
    pub exporting: Option<Exporting>,
    /// Asks whether a channel dragged into a category takes its
    /// permissions, while it's open.
    pub move_sync: Option<MoveSync>,
    /// Asks about a channel that can't be dragged, as Discord's client
    /// does for a pinned one or while only the channels followed show.
    pub reorder_ask: Option<ReorderAsk>,
    /// The Discord server, by its server id, whose Notification Settings
    /// are open.
    pub notification_settings: Option<String>,
    /// "Do you want to also end the event?", asked of a host leaving the
    /// channel of their event under way.
    pub end_event: Option<EndEventAsk>,
    /// The events whose host's prompt in the channel list was put away.
    pub event_prompts_dismissed: Vec<(String, i64)>,
    /// The Discord server viewed as some of its roles, from a role's menu
    /// on Roles, until the bar's Back to Roles Settings.
    pub view_as: Option<ViewAs>,
    /// The editor of this account's Discord profile, its main one or one
    /// server's, while it's open; its pictures go when it closes.
    pub profile_editor: Option<ProfileEditor>,
    /// Counts changes to [`Self::profile_editor`], its opening and closing
    /// too, so a client can tell when what it made of it is out of date.
    pub profile_editor_changes: u64,
    /// A Discord server's settings, while they're open: the open page's,
    /// and only while it is.
    pub server_settings: Option<ServerSettings>,
    /// A Discord channel's or category's settings, while they're open.
    pub channel_settings: Option<ChannelSettingsScreen>,
    /// Requests Discord holds back for two-factor authentication, the
    /// first one's prompt showing.
    pub mfa: Vec<MfaPrompt>,
    /// The Discord account's devices and the dialogs that change it, from
    /// Settings.
    pub security: Security,
    /// The Discord account's data request, consents and email settings,
    /// from Settings.
    pub data_privacy: DataPrivacy,
    /// Report Message, Report User or Report User Profile's dialog, while
    /// it's open.
    pub report: Option<ReportDialog>,
    /// Connections and Authorized Apps, from Settings.
    pub linked: Linked,
    /// Family Center, from Settings, while its page is open.
    pub family: Family,
    /// Server Boost and Gift Inventory, from Settings.
    pub inventory: Inventory,
    /// Nitro, Subscriptions and Billing, while Settings is open.
    pub billing: Billing,
    /// Discord's Shop, a screen of the DM list.
    pub shop: Shop,
    /// Discord's App Directory, a screen of the DM list.
    pub app_directory: AppDirectory,
    /// A purchase from an app's store, while its dialog is open.
    pub app_purchase: Option<AppPurchase>,
    /// The checkouts' ids, by item, of the app purchases closed before
    /// Discord gave a final answer: opened again each is the same one, which
    /// Discord charges once.
    pub app_purchase_unsure: HashMap<String, String>,
    /// The Quests page, from the rail, and the quests while it's shut.
    pub quests: QuestsPage,
    /// BadgeFarmer, from Extra Features.
    pub badge_farm: BadgeFarmState,
    /// Summon Henchmen, from the call's dock.
    pub henchmen: crate::henchmen::HenchmenState,
    /// Identity, from the title bar.
    pub identity: crate::identity::IdentityState,
    /// The stage the call is on: its topic's dialog, and why the last
    /// change didn't happen.
    pub stage: StageState,
    /// The same friends by name, as the friends list shows them.
    pub friends: Vec<chat::Friend>,
    pub friend_requests: Vec<chat::FriendRequest>,
    /// The Discord account's custom status, while it lasts.
    pub custom_status: Option<chat::CustomStatus>,
    /// Whether the Discord account shares the game it plays, and the game
    /// it shows.
    pub discord_show_game: bool,
    /// Which reactions to this account's messages notify it, as Discord's
    /// settings keep it: 0 for all, 1 for those in DMs, 2 for none.
    pub reaction_notifications: u8,
    /// When the Discord status ends by itself and goes back to online, in
    /// Unix milliseconds.
    pub discord_status_until: Option<u64>,
    /// The Discord account's privacy and safety settings, a change showing
    /// at once and going back if Discord refuses it.
    pub discord_privacy: Arc<chat::Privacy>,
    pub discord_playing: Option<chat::Playing>,
    /// What the linked Spotify plays, paused or not, and whether a Spotify
    /// sharing what it plays is linked.
    pub spotify: Option<chat::NowPlaying>,
    pub spotify_linked: bool,
    /// What the Discord account shows it's doing, on this device and its
    /// others, as its own profile shows it.
    pub discord_activities: chat::Activities,
    /// How loud the Discord account's soundboard plays, as Discord keeps
    /// it: from 0 to 100, on its slider's curve.
    pub soundboard_volume: f32,
    /// The Discord account's streams send no preview (Show Stream Previews
    /// off, or Go Live's "Hide stream preview"), as its settings keep it.
    pub stream_previews_hidden: bool,
    /// The Discord account's voice may be in Clips (Allow my voice to be
    /// recorded in Clips), as its settings keep it.
    pub clips_voice_allowed: bool,
    /// The Discord account's join sounds: each one's server, none for
    /// every server without its own, then its sound's id and its sound's
    /// own server.
    pub join_sounds: Vec<JoinSound>,
    /// Every sound a join sound may be, once Settings asked for them.
    pub sound_catalog: Option<Arc<[voice::SoundGroup]>>,
    /// Upload a Sound or Edit Sound, opened from the call's soundboard.
    pub call_sound: Option<CallSound>,
    /// A Discord account is linked on this device, whether or not it's
    /// connected, and linking one, while that's under way.
    pub discord_linked: bool,
    pub discord_link: Option<DiscordLink>,
    /// Linking by QR code, beside [`Self::discord_link`].
    pub discord_qr: Option<QrLink>,
    /// A notice to show once the account connects, in place of
    /// "Connecting...": why a switch of accounts didn't happen.
    pub notice_when_connected: Option<String>,
    /// Discord asked for the password to be changed as the account signed
    /// in: a required action until it is ([`REQUIRED_PASSWORD`]).
    pub update_password: bool,
    /// The account's agreement to Discord's new terms is on its way, as
    /// its required action's banner asked ([`Action::AcceptDiscordAgreements`]).
    pub accepting_agreements: bool,
    /// The register form's username check and Discord's mistakes in it.
    pub registration: Registration,
    pub add_friend: Option<AddFriend>,
    /// A screen of the DM list open in place of a conversation.
    pub dm_screen: Option<DmScreen>,
    /// Browse Channels, open in place of a server's conversation.
    pub browse: Option<BrowseChannels>,
    /// Server Boosts, open in place of a server's conversation.
    pub boosts_page: Option<BoostsPage>,
    /// Whether a one-to-one DM shows its other person's profile beside it.
    pub profile_panel: bool,
    /// That profile, for the open DM. Shared, so a client can tell a
    /// profile that changed from the one it showed without comparing them.
    pub panel_profile: Option<Arc<ProfileView>>,
    pub status_editor: Option<StatusEditor>,
    /// Whether Discord channels hidden from this account are listed, locked.
    pub show_hidden_channels: bool,
    /// Reading a Discord channel in BACKCORD marks it read on Discord too.
    pub sync_discord_reads: bool,
    /// Whether a new reply notifies the person it replies to, until it's
    /// switched for that reply.
    pub reply_ping: bool,
    /// Silent Message Toggle's bell, struck through: what the composer
    /// sends in Discord notifies nobody, as `@silent` does.
    pub silent_send: bool,
    /// Scheduled Messages: those waiting for their time, the dialog that
    /// schedules one, and those whose time passed while BACKCORD was closed.
    pub scheduled: scheduled::Scheduled,
    /// This account's messages Discord doesn't have yet, in every channel.
    pub unsent: Arc<Vec<chat::UnsentMessage>>,
    /// Tracking parameters come out of the links in sent messages.
    pub strip_tracking: bool,
    /// The status a game played sets, and the one before back after it;
    /// none while it's off. See `game_status`.
    pub status_while_playing: Option<String>,
    /// Nameplates aren't fetched or shown, in member lists or on the
    /// account's card.
    pub hide_nameplates: bool,
    /// Messages from people this account blocked don't show at all, rather
    /// than collapsed.
    pub hide_blocked: bool,
    /// A call from someone's menu starts without asking first.
    pub skip_call_prompt: bool,
    /// Joining another voice channel while in a call switches without
    /// asking first.
    pub skip_switch_prompt: bool,
    /// Anti-Disconnect is on; see [`Action::AntiDisconnect`].
    pub anti_disconnect: bool,
    /// Auto Unmute is on; see [`Action::AutoUnmute`].
    pub auto_unmute: bool,
    /// Anti-Disconnect's channel to join again, while it isn't back in it:
    /// tried again every few seconds until it is, or the call is left by
    /// hand.
    pub rejoining: Option<String>,
    /// The status Auto Voice Status keeps, none while it's off; see
    /// [`Action::AutoVoiceStatus`].
    pub auto_voice_status: Option<AutoVoiceStatus>,
    /// The status Auto Voice Status's Learn Mode last copied from the voice
    /// channel, for the window to keep as the status chosen.
    pub voice_status_learned: Option<String>,
    /// Auto-bump as the Discord side last said; off as it starts.
    pub auto_bump: crate::chat::AutoBumpStatus,
    /// The link of an activity's button pressed, for the window to follow
    /// and take.
    pub activity_link: Option<String>,
    /// The Rich Presence invites whose games were joined from here, by
    /// their messages' ids: their cards say Joined.
    pub joined_games: Vec<String>,
    /// Anti Group Call is on; see [`Action::AntiGroupCall`].
    pub anti_group_call: bool,
    /// The full voice channel waited on for a spot; see
    /// [`Action::WaitForSpot`].
    pub spot_wait: Option<SpotWait>,
    /// The full voice channel a join was last refused for, while its
    /// notice shows: the notice offers to wait for a spot in it.
    pub full_voice: Option<String>,
    /// The Discord user Follow follows into voice; see
    /// [`Action::FollowVoice`].
    pub following: Option<String>,
    /// The member list's Activity panel's feed, in Discord's order: what
    /// everyone this account knows is doing, not just one server.
    pub activity_feed: Arc<[crate::chat::FeedEntry]>,
    /// Who of that feed a room's panel may show, as last answered for it.
    pub activity_people: Option<(String, Arc<[crate::chat::FeedPerson]>)>,
    /// The panel shows its header alone.
    pub activity_cards_hidden: bool,
    /// Which of the cosmetics people wear show, and are fetched.
    pub cosmetics: Cosmetics,
    pub switch_voice: Option<String>,
    /// A stream to watch once its call connects and they show sharing in
    /// it, as clicking them in the channel list asks: the voice channel and
    /// their user id. Discord drops a watch made before.
    pub pending_watch: Option<(String, String)>,
    /// A video call's room: the camera goes on once its call connects.
    pub pending_camera: Option<String>,
    /// The places visited before this one, newest last, and those stepped
    /// back from, for the title bar's back and forward arrows.
    pub nav_back: Vec<HistoryPlace>,
    pub nav_forward: Vec<HistoryPlace>,
    /// A step through that history is under way: it records no visit.
    pub nav_walking: bool,
    pub account: Option<String>,
    /// The account's name, avatar address and connection status, where the
    /// network gives them; a Discord-only build shows Discord's.
    pub account_name: Option<String>,
    /// The account's Discord username, shown in place of its status while
    /// the pointer is on the account card.
    pub account_username: Option<String>,
    pub account_avatar: Option<String>,
    /// The decoration around the account's avatar and its nameplate, which
    /// the account card at the bottom of the sidebar shows; Discord's.
    pub account_decoration: Option<Arc<str>>,
    /// The profile effects fetched lately, oldest first, which the profiles
    /// shown name.
    pub profile_effects: Vec<Arc<crate::chat::ProfileEffect>>,
    pub account_nameplate: Option<crate::chat::Nameplate>,
    /// The account's display name style outside servers, which Settings
    /// draws its name in.
    pub account_style: Option<crate::chat::NameStyle>,
    /// The account's own Discord profile, for its card's banner, theme, name
    /// and badges, once its card asked for it.
    pub account_profile: Option<Arc<Profile>>,
    /// The themes of the Discord profiles fetched so far, by user id, which
    /// their call tiles run down as Phoenix's do. Two colours each, kept
    /// until BACKCORD closes; no profile is fetched for them.
    pub profile_themes: HashMap<String, [u32; 2]>,
    /// The custom colour of the Discord profiles fetched so far that have no
    /// theme, by user id: their call tiles run down from it. Kept as
    /// [`Self::profile_themes`] is.
    pub profile_accents: HashMap<String, u32>,
    /// The people in calls whose profiles were asked for their tiles'
    /// colours: when, and whether they changed since, so each is asked for
    /// again only then.
    pub call_profiles_asked: HashMap<String, (std::time::Instant, bool)>,
    pub account_status: Option<String>,
    pub preview: bool,
    pub busy: bool,
    pub trusted: bool,
    pub online: bool,
    pub storage: Option<&'static str>,
    pub notice: Option<String>,
    /// The paced bulk action going on, for its banner, and how many are
    /// going on or waiting.
    pub paced: Option<PacedRun>,
    pub paced_jobs: usize,
    /// Shared with the networks' lists they're shown from.
    pub rooms: Vec<Arc<ChatRoom>>,
    pub servers: Vec<Arc<ChatServer>>,
    /// What the card of a server's emoji shows of it beyond its name and icon,
    /// by server id, once Discord answered for it: how many of its members are
    /// online, and whether Discover lists it.
    pub server_previews: HashMap<String, chat::ServerPreview>,
    /// The preview of someone's live stream, by their user id, as Discord
    /// last gave it for their profile's card.
    pub stream_previews: HashMap<String, String>,
    /// What Discord last answered for a server tag's card, by the id of the
    /// server it asked about; the card shows it while it's for its server.
    pub tag_server: Option<(String, chat::TagServerAnswer)>,
    /// Who else is typing, by room.
    pub typing: HashMap<String, Vec<String>>,
    /// The custom typing indicator of the one typing alone in a room, by
    /// room ([`chat::TypingStyle`]).
    pub typing_styles: HashMap<String, chat::TypingStyle>,
    /// The `@` or `#` word being typed in the composer, if any: its sigil and
    /// what follows it.
    pub mention_query: Option<(char, String)>,
    /// What the selected room's messages may mention besides people: Discord's
    /// roles, @everyone and @here, and its server's channels.
    pub mention_groups: Vec<MentionGroup>,
    /// Members of the selected room a search found for mentioning, beyond those
    /// listed.
    pub found_members: Vec<ChatMember>,
    /// Server icons and avatars that arrived, by address; those off screen
    /// go once many have.
    pub pictures: HashMap<String, Arc<Picture>>,
    /// Counts pictures arriving and going, so a client can tell when its own
    /// copies of them are out of date.
    pub picture_changes: u64,
    /// Counts changes to Discord servers' categories, and to the roles that
    /// decide who sees them, so a client can tell when
    /// [`Application::categories`] may list others.
    pub category_changes: u64,
    /// Counts changes to [`Self::rooms`] and [`Self::servers`], so a client
    /// can tell when its own copies of them are out of date. Whatever
    /// changes either counts it.
    pub list_changes: u64,
    /// Counts changes to the people lists: [`Self::friends`],
    /// [`Self::friend_requests`], [`Self::discord_friends`],
    /// [`Self::discord_blocked`] and [`Self::pinned`], so a client can
    /// tell when what it made from them is out of date without comparing
    /// them.
    pub people_changes: u64,
    /// Counts the changes [`Self::people_changes`] does but for those only
    /// to what friends are up to (their presence and activities), which
    /// the server and channel lists don't show.
    pub people_set_changes: u64,
    pub navigation: Navigation,
    pub selected: Option<String>,
    /// Where [`Self::selected_room`] last found the selected room in
    /// [`Self::rooms`]: looked at first, and used only when the room there
    /// is still the one selected. The window asks for it many times a frame.
    selected_at: std::sync::atomic::AtomicUsize,
    /// Where [`Self::room`] and [`Self::dm_room`] last found theirs.
    rooms_at: std::sync::Mutex<RoomsAt>,
    /// The selected voice channel shows its chat in place of its call.
    pub voice_chat: bool,
    /// A Discord thread shown beside the selected channel.
    pub aside: Option<aside::Aside>,
    pub room_ready: bool,
    pub messages: Arc<Vec<Arc<ChatMessage>>>,
    /// The selected room's joined members, by role and then name; `None` while loading.
    /// Shared, so a channel's kept view holds the same list, and a list that
    /// came anew is one the UI can tell from the one it showed.
    pub members: Option<Result<Arc<Vec<ChatMember>>, &'static str>>,
    /// A page of earlier history is on its way.
    pub loading_history: bool,
    /// The selected room's first message is loaded, so there's no earlier
    /// history to load.
    pub history_start: bool,
    /// Loading earlier history failed. It loads again only when asked
    /// with [`Action::Earlier`], rather than as the timeline scrolls.
    pub history_failed: bool,
    /// The timeline is a window of older messages, such as those around one
    /// jumped to, that doesn't reach the newest: live messages don't go in
    /// it, and the room counts them as unread. Newer pages load as it
    /// scrolls to its end, and [`Action::JumpToPresent`] leaves it.
    pub detached: bool,
    /// A page of newer messages, after the window, is on its way.
    pub loading_later: bool,
    /// Loading newer messages failed. They load again only when asked with
    /// [`Action::Later`], rather than as the timeline scrolls.
    pub later_failed: bool,
    /// The message the timeline should bring into view and highlight, and a
    /// count that changes with each jump, even to the same message.
    pub jump: Option<(String, u64)>,
    /// The selected room's first unread message as it was on opening the
    /// room, which the timeline draws the "New" divider above. It stays put
    /// while the room is open, as newer messages are read as they come.
    pub first_unread: Option<String>,
    /// The selected room's message that its new ones follow, as
    /// [`chat::first_new`] takes it: the last read on opening the room, or
    /// once its timeline came without that one, the newest it had. A reply
    /// to this account's message is highlighted only while it's new.
    pub seen: Option<String>,
    /// Changes each time the timeline should bring [`Self::first_unread`]
    /// to its top: once when it's found, and on [`Action::JumpToUnread`].
    pub unread_jump: u64,
    /// The newest message of the selected room is in view, with the window
    /// in front, as [`Action::Reading`] says; a Discord channel is read only
    /// then, as Discord's client reads it.
    pub reading: bool,
    /// The newest message was read since the "New" divider was placed, so
    /// the bar that jumps back to it is gone.
    pub caught_up: bool,
    pub sending: Option<String>,
    /// The edits Discord hasn't answered yet. They hold back no message, only
    /// another save of the same one.
    pub saving: Vec<Saving>,
    /// The selected room's message the user is asked to confirm deleting.
    pub confirm_delete: Option<String>,
    /// More messages deleted with it, picked together: the question asks
    /// about them all.
    pub confirm_delete_more: Vec<String>,
    /// The message whose poll the user is asked to confirm closing now.
    pub confirm_end_poll: Option<String>,
    /// A question before acting on a message for everyone: removing its
    /// reactions or its embeds.
    pub asked: Option<Asked>,
    /// Text files' previews in the open room, by
    /// [`message_asks::file_preview_key`]: while one loads, its start as
    /// kept, or why there's none.
    pub file_previews: HashMap<String, FilePreview>,
    /// Publish's question, and Follow's dialog, for a Discord
    /// announcement channel.
    pub publish: Option<PublishDialog>,
    pub follow: Option<FollowDialog>,
    /// The poll being made, while its dialog is open.
    pub poll_draft: Option<PollDraft>,
    /// A message being forwarded, while its dialog is open.
    pub forwarding: Option<Forwarding>,
    pub places_used: PlacesUsed,
    /// The Discord account's favourite emoji and the emoji it uses, which the
    /// emoji picker shows first.
    pub discord_emojis: DiscordEmojiLists,
    /// What the quick switcher searches for, while it's open.
    pub switcher: Option<String>,
    /// The people Discord found for the quick switcher's search, in every
    /// server in common too; and how many times they or a draft came, so a
    /// list made of them knows when it's out of date.
    pub switcher_people: Vec<crate::chat::SwitcherPerson>,
    pub switcher_found: u64,
    /// The search, without what narrows it, the people were found for.
    pub switcher_people_for: String,
    /// Discord's drafts kept on disk were asked for, for the quick
    /// switcher's Drafts.
    switcher_drafts: bool,
    pub new_dm: Option<NewDm>,
    /// The selected DM's pinned messages, a search of it, and adding friends
    /// to it, each while it's open.
    pub pins: Option<Pins>,
    pub search: Option<Search>,
    /// The open Discord channel's list of its threads.
    pub threads: Option<ThreadList>,
    /// The Discord forum on screen.
    pub forum: Option<ForumView>,
    /// The "New Thread" form beside the open Discord channel.
    pub new_thread: Option<NewThread>,
    /// The forms for a post in Discord forums, one a forum, kept while
    /// other rooms show.
    pub new_posts: Vec<NewPost>,
    /// The reaction the pointer stayed over, by item and key, who the
    /// latest reactions hovered were, and the Reactions window.
    pub hovered_reaction: Option<(String, String)>,
    pub reaction_tips: Vec<ReactionTip>,
    /// Who Reacted: the first few who reacted, by item and reaction key.
    pub reaction_faces: std::collections::HashMap<(String, String), ReactionFaces>,
    pub reactions: Option<ReactionsWindow>,
    /// The GIF picker, and the account's favourite GIFs once fetched,
    /// counting each change for the stars on messages' GIFs.
    pub gifs: GifPicker,
    pub favorite_gifs: Option<Vec<chat::FavoriteGif>>,
    pub favorite_gifs_changed: u32,
    /// The sticker picker, and Discord's default packs once they came.
    pub stickers: StickerPicker,
    pub add_people: Option<AddPeople>,
    /// The selected Discord channel's topic, once the backend has said it.
    pub topic: Option<Arc<chat::Topic>>,
    /// The image viewer, open over the selected room.
    pub viewer: Option<Viewer>,
    /// The video playing in the selected room.
    pub video: Option<chat::Video>,
    /// The voice message playing, or paused, in the selected room.
    pub voice_message: Option<chat::VoicePlayback>,
    /// How fast and loud voice messages play, until BACKCORD closes.
    pub voice_tuning: chat::VoiceTuning,
    /// The profile card that's open, shared as [`Self::panel_profile`] is.
    pub profile: Option<Arc<ProfileView>>,
    pub role: Option<RoleView>,
    /// Permissions Viewer's window, while it's open.
    pub permissions: Option<PermissionsView>,
    /// Mod View, while it's open.
    pub mod_view: Option<ModView>,
    /// The badge directory a profile's badge opened, while it's open.
    pub badges: Option<BadgeDirectory>,
    /// Changes when selecting a room, including selecting the same room to retry opening it.
    pub selection_version: u64,
    /// Changes after logout so adapters can clear their inputs and focus sign-in.
    pub reset_version: u64,
    drafts: HashMap<String, String>,
    compose: HashMap<String, Compose>,
    edit: Option<Editing>,
    /// Files waiting in each room's composer for the next message.
    staged: HashMap<String, Vec<chat::Staged>>,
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

    /// The DM with `person`, by their id. That there's none is kept too, while
    /// the list stays as it is: most people of a call have none.
    pub fn dm_room(&self, person: &str) -> Option<&Arc<ChatRoom>> {
        let mut at = self
            .rooms_at
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let of = (
            self.list_changes,
            self.rooms.as_ptr().addr(),
            self.rooms.len(),
        );
        if at.of != of || at.people.len() >= ROOMS_AT {
            at.people.clear();
            at.of = of;
        }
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

    pub fn draft(&self) -> &str {
        self.selected
            .as_ref()
            .and_then(|id| self.drafts.get(id))
            .map_or("", String::as_str)
    }

    /// The draft of the room with this id, such as the thread beside's.
    pub fn draft_in(&self, room: &str) -> &str {
        self.drafts.get(room).map_or("", String::as_str)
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
    /// room from a verified device, or a Discord channel that allows it while
    /// Discord is connected.
    pub fn writable(&self, room: &ChatRoom) -> bool {
        if !room.has_text() {
            false
        } else if room.network == Network::Discord {
            self.discord_online && !room.locked && !room.read_only && !self.recipient_blocked(room)
        } else {
            self.preview || (self.trusted && room.encrypted)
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
        if let Some(message) = self.messages.iter().rev().find(sender) {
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
        let Some(room) = self.selected.as_deref() else {
            return vec![];
        };
        let on_discord = Network::of(room) == Network::Discord;
        let mut seen: HashSet<String> = [&self.discord_user, &self.account]
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        let mut candidates = Vec::new();
        let listed = self
            .members
            .iter()
            .flatten()
            .flat_map(|members| members.iter());
        let people = listed.chain(&self.found_members).map(|member| {
            (
                member.id.as_str(),
                &member.name,
                member.username.as_ref(),
                &member.avatar,
                member.color,
            )
        });
        let authors = self.messages.iter().map(|message| {
            (
                message.sender.as_str(),
                &message.author,
                None,
                &message.avatar,
                message.color,
            )
        });
        for (id, name, username, avatar, color) in people.chain(authors) {
            let id = discord::sender_user(id).unwrap_or(id);
            if id.is_empty() || name.is_empty() || !seen.insert(id.to_owned()) {
                continue;
            }
            candidates.push(Candidate {
                name: name.clone(),
                // Matrix names people by their user id.
                username: if on_discord {
                    username.cloned()
                } else {
                    Some(id.to_owned())
                },
                mention: if on_discord {
                    format!("<@{id}>")
                } else {
                    let name = name.replace(['[', ']'], "");
                    format!("[{name}](https://matrix.to/#/{id})")
                },
                avatar: avatar.clone(),
                color,
                group: false,
                channel: false,
                voice: false,
            });
        }
        candidates.extend(self.mention_groups.iter().map(|group| Candidate {
            name: group.name.clone(),
            username: None,
            mention: group.mention.clone(),
            avatar: None,
            color: group.color,
            group: true,
            channel: group.channel,
            voice: group.voice,
        }));
        candidates
    }

    /// What the word being typed may mean: for `@`, people, best first, then
    /// roles and groups; for `#`, channels.
    pub fn mention_suggestions(&self) -> Vec<Candidate> {
        let Some((sigil, query)) = &self.mention_query else {
            return vec![];
        };
        let (groups, people): (Vec<Candidate>, Vec<Candidate>) = self
            .mention_candidates()
            .into_iter()
            .filter(|candidate| candidate.sigil() == *sigil)
            .partition(|candidate| candidate.group);
        if *sigil == '#' {
            return mention::matching(&groups, query, MENTION_SUGGESTIONS)
                .into_iter()
                .cloned()
                .collect();
        }
        // Of those who match as well, whoever wrote last here first.
        let mut wrote = HashMap::new();
        for (ago, message) in self.messages.iter().rev().enumerate() {
            let sender = message.sender.as_str();
            wrote
                .entry(discord::sender_user(sender).unwrap_or(sender))
                .or_insert(ago);
        }
        let mut people = people;
        people.sort_by_cached_key(|person| {
            let id = match person.mention.strip_prefix("<@") {
                Some(id) => id.trim_end_matches('>'),
                None => person.username.as_deref().unwrap_or_default(),
            };
            wrote.get(id).copied().unwrap_or(usize::MAX)
        });
        let people = mention::matching(&people, query, MENTION_SUGGESTIONS);
        let groups = mention::matching(&groups, query, MENTION_GROUPS);
        people.into_iter().chain(groups).cloned().collect()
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
    fn voice_busy(&self) -> bool {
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
    /// Discord answers nothing to a join it refuses.
    pub fn voice_full(&self, id: &str) -> bool {
        self.rooms.iter().any(|room| {
            room.id == id
                && room.voice
                && !room.direct
                && room.voice_limit > 0
                && !room.voice_moves
                && room.people.len() >= room.voice_limit as usize
        })
    }

    pub fn can_join_voice(&self, id: &str) -> bool {
        !self.voice_busy()
            && self.rooms.iter().any(|room| {
                room.id == id
                    // A Discord DM or group DM has a call; a request waits for an answer.
                    && (room.voice
                        || (room.direct && room.capabilities.dm_calls && !room.request))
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

/// What Auto Voice Status keeps a voice channel's status at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AutoVoiceStatus {
    /// The status, custom emoji in Discord's form or by their `:name:`.
    pub status: String,
    /// The one for a channel where other servers' emoji may not be used;
    /// empty for none.
    pub plain: String,
    /// Learn Mode: rather than setting it, copies the status set in the
    /// voice channel.
    pub learn: bool,
    /// The voice channels left alone, by their ids.
    pub excluded: Vec<String>,
}

impl AutoVoiceStatus {
    /// Trimmed, or none with nothing to set or learn.
    fn tidy(mut self) -> Option<Self> {
        self.status = self.status.trim().into();
        self.plain = self.plain.trim().into();
        (self.learn || !self.status.is_empty() || !self.plain.is_empty()).then_some(self)
    }

    /// The channels named in `text`, ids apart by commas or spaces.
    pub fn channels(text: &str) -> Vec<String> {
        text.split(|c: char| !c.is_ascii_digit())
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

pub enum Action {
    /// A server pointed at on the rail: Discord is told to send its calls'
    /// comings and goings live, so its voice card shows who's there now.
    PeekServer(String),
    /// The servers with a chat window open: Discord is told to send their
    /// messages live, as the main window deletes the timed ones sent there.
    HearServers(Vec<String>),
    /// The member list is scrolled to this row, its first in view: a big
    /// server's rows about it are asked of Discord.
    ScrollMembers(usize),
    UseButton {
        item: String,
        custom_id: String,
    },
    OpenSelect {
        item: String,
        custom_id: String,
    },
    OpenModalSelect(usize),
    ToggleSelect(usize),
    SearchSelect(String),
    SubmitSelect,
    /// Closes the open menu: a menu of several options sends what changed,
    /// as Discord's does when its dropdown closes.
    CloseSelect,
    /// The form's field at `index` takes `value`: a text input's text, the
    /// option a radio group picks, the option a checkbox group checks or
    /// unchecks; a checkbox is checked or unchecked whatever it is.
    SetModalField {
        index: usize,
        value: String,
    },
    /// Files for the form's file upload at `index`, after those it has.
    AddModalFiles {
        index: usize,
        files: Vec<PathBuf>,
    },
    /// The form's file upload at `index` leaves out its `file`th file.
    RemoveModalFile {
        index: usize,
        file: usize,
    },
    SubmitModal,
    CloseModal,
    /// The draft is `/` and what follows it, to find an app command by.
    /// See application/slash.rs.
    SlashQuery(String),
    /// One of the commands the picker offers, by its place.
    PickCommand(usize),
    /// A command chosen in the App Launcher: it's written in the open
    /// room's composer, its options as pills, as if picked after `/`.
    LaunchCommand(SlashCommand),
    /// What the person entered for an option of the command being written.
    SetCommandOption {
        index: usize,
        value: String,
    },
    /// Runs the command `command` (its id in the index), on `target`, the
    /// message item or user a context-menu command acts on, or as written
    /// in the composer with none.
    RunAppCommand {
        command: String,
        target: Option<String>,
    },
    /// A message's or a person's menu opened: asks for the open room's
    /// command index, unless it's kept, for the menu's "Apps".
    AskAppCommands,
    /// The composer writes this option of the command, as Tab or a click on
    /// its pill moves to it.
    FocusCommandOption(usize),
    /// Escape closes the list over the composer, then the command being
    /// written; with `true`, Backspace in an empty first option puts the
    /// command's name back to pick another.
    CloseCommand(bool),
    /// Hides an ephemeral message, the item, as Discord's "Dismiss message"
    /// does: only here, with no request. Phase 1d; application/ephemeral.rs.
    DismissEphemeral(String),
    /// Message Logger: takes every deleted message the room on screen
    /// still shows out of its chat, only here. application/ephemeral.rs.
    DismissDeleted(String),
    /// Encrypted Messages: sets a room's chat password and whether what's
    /// sent there goes encrypted; no password forgets them.
    SecretChat {
        room: String,
        password: Option<String>,
        send: bool,
    },
    /// Download these pictures into the cache on disk, without showing
    /// them, so they show at once when asked for: View Icons' large ones.
    PrefetchPictures(Vec<String>),
    /// View Icons' Save: a picture's address into a file.
    SaveUrl {
        url: String,
        path: PathBuf,
    },
    Navigate(Navigation),
    SelectRoom(String),
    /// Mark a listed conversation read, or every conversation of a listed
    /// server, as their menus do.
    MarkRead(String),
    /// Mark every unread conversation of every server and DM read.
    MarkAllRead,
    /// Go to wherever a conversation is listed and open it.
    Open(String),
    /// [`Action::Open`], showing the conversation's messages: a voice
    /// channel's chat rather than its call, as a notification from it does.
    OpenChat(String),
    /// Show the selected voice channel's chat, or with `false` its call.
    ShowVoiceChat(bool),
    /// Go to the call this account is in, from the voice panel's link to it:
    /// its server and channel, or its DM; nothing while it already shows.
    GoToCall,
    /// Show a Discord thread beside the open channel, as its link in a
    /// message does; anything else opens as [`Action::Open`] does.
    OpenAside(String),
    CloseAside,
    /// Show the thread beside the open channel in place of it.
    ExpandAside,
    /// Load the thread beside's earlier messages.
    AsideEarlier,
    SetAsideDraft(String),
    SendAside,
    /// Leave reply or edit mode in the thread beside.
    CancelAsideCompose,
    /// Add files to the thread beside's next message.
    StageAside(Vec<PathBuf>),
    /// Take the file at this index out of the thread beside's next message.
    UnstageAside(usize),
    /// Mark the file at this index of the thread beside's next message as a
    /// spoiler, or not.
    ToggleAsideSpoiler(usize),
    SetDraft(String),
    /// Text written elsewhere (External Editor) is this room's draft,
    /// whichever shows now.
    KeepDraft {
        room: String,
        body: String,
    },
    /// The `@` or `#` word being typed in the composer changed, or there's
    /// none now: its sigil and what follows it.
    MentionQuery(Option<(char, String)>),
    /// Open the dialog for starting a DM, look for people in it, start one, or close it.
    OpenNewDm,
    /// Edit this account's newest message that can be edited, as Up in an empty
    /// composer does.
    EditLast,
    NewDmQuery(String),
    StartDm(Contact),
    /// New message: tick a friend for a group DM, or untick them; then
    /// message those ticked, one in their DM, more in a new group.
    TickNewDm(Contact),
    StartTicked,
    CloseNewDm,
    Send,
    /// [`Action::Send`] held back until then by Send Queue: written during
    /// a slowmode, it goes when the slowmode ends.
    SendHeld(std::time::SystemTime),
    /// Undo Send, in Plugins: a message held, taken back or let go
    /// (`application/sendguard_hold.rs`).
    Sendguard(SendguardAct),
    Reply(String),
    /// Open this message of this account's for editing in place.
    Edit(String),
    /// Silent Edit: opens it the same way, to save it as a new message in
    /// its place (`Editing::silent`).
    SilentEdit(String),
    /// The text of the open edit's field changed.
    SetEditText(String),
    /// Takes one of the edited message's own files off, by its place among
    /// its attachments, or puts it back if taken.
    ToggleEditFile(usize),
    /// Add Attachments: files go with the open edit of a Discord message,
    /// or one of those added comes off again, by its place among them.
    AddEditFiles(Vec<PathBuf>),
    RemoveEditAdded(usize),
    /// Silent Message Toggle's bell: lit, the composer's Discord messages
    /// notify nobody.
    SilentSend(bool),
    /// Scheduled Messages: see [`ScheduleAction`].
    Schedule(ScheduleAction),
    /// Save the open edit; an empty one asks whether to delete the message.
    SaveEdit,
    /// Close the open edit, dropping what was typed in it.
    CancelEdit,
    CancelCompose,
    React {
        item: String,
        key: String,
    },
    /// Sends `text` in the conversation open, as a reply to `reply` with
    /// one; the composer keeps its text, files and reply.
    SendBeside {
        text: String,
        reply: Option<String>,
    },
    /// Repeat Message, in Plugins: the message's text sent again, with
    /// `reply` as a reply to it.
    RepeatMessage {
        item: String,
        reply: bool,
    },
    /// A super reaction in place of an ordinary one; with Nitro.
    SuperReact {
        item: String,
        key: String,
    },
    RequestDelete(String),
    /// Several messages, picked together: one question deletes those this
    /// account may delete.
    RequestDeleteMany(Vec<String>),
    /// Delete a message without asking first, as Shift and a click on its
    /// Delete do in Discord's client.
    DeleteNow(String),
    /// Delete several messages picked together without asking first, as
    /// Shift does: those this account may delete, paced.
    DeleteManyNow(Vec<String>),
    /// Stop the paced bulk actions going on and waiting.
    StopPaced,
    /// Vote for these answers of a Discord message's poll, by item, in
    /// place of this account's vote; none takes it back.
    Vote {
        item: String,
        answers: Vec<u64>,
    },
    /// Open the "Create a Poll" dialog for the open Discord conversation.
    OpenPollDraft,
    EditPoll(PollEdit),
    PostPoll,
    ClosePollDraft,
    /// Ask to make sure before closing this account's poll, by item.
    AskEndPoll(String),
    CancelEndPoll,
    /// Close the poll asked about now.
    EndPoll,
    /// Ask before removing a message's reactions or embeds for everyone,
    /// by item; the answer; and doing it without asking (Shift).
    AskAboutMessage {
        item: String,
        ask: MessageAsk,
    },
    /// Show a text file attachment's first lines in its card, or hide them.
    PreviewFile {
        item: String,
        index: usize,
    },
    AnswerAboutMessage(bool),
    /// An Activity asks to be authorized with the account; and takes the
    /// question of this id back, or with none whichever shows.
    AskActivity(ActivityConsent),
    WithdrawActivity(Option<u64>),
    ActOnMessage {
        item: String,
        ask: MessageAsk,
    },
    /// Publish a Discord announcement channel's message, asking first.
    Publish(PublishAction),
    /// Follow a Discord announcement channel into a channel of a server.
    Follow(FollowAction),
    /// Open the Reactions window on who voted in a message's poll, by
    /// item: for one answer, or the first.
    ShowVoters {
        item: String,
        answer: Option<u64>,
    },
    /// Pin a message of the selected room to its pinned messages, or
    /// unpin it if it's there.
    PinMessage(String),
    /// Mark a Discord message's channel unread from that message on, as
    /// Mark Unread in its menu, or Alt+Enter on it, does.
    MarkUnread(String),
    /// Open the forward dialog for a message of the selected room.
    StartForward(String),
    /// Opens Forward To for several messages of one room at once, those
    /// that can be forwarded, in the timeline's order.
    StartForwardMany(Vec<String>),
    /// Choose a conversation to forward that message to, or leave it out.
    ChooseForward(String),
    /// Search the conversations it may go to.
    SearchForward(String),
    /// Forward it to those chosen, with this message added.
    Forward(String),
    CloseForward,
    /// Open the quick switcher as Find or start a conversation above
    /// Friends does; one open stays.
    FindConversation,
    /// Open the quick switcher, or close it if it's open.
    ToggleSwitcher,
    /// Search the places it goes to.
    SearchSwitcher(String),
    /// Go to a conversation or server it found, and close it.
    SwitchTo(String),
    CloseSwitcher,
    ConfirmDelete,
    CancelDelete,
    Retry(String),
    CancelSend(String),
    /// A message not sent, by its item, back in its room's composer to be
    /// changed, in place of being sent.
    TakeBack(String),
    /// Retry (`retry`) or Cancel of one in [`AppState::unsent`], whose room
    /// may not show.
    Unsent {
        room: String,
        item: String,
        retry: bool,
    },
    /// Add files to the selected room's next message.
    Stage(Vec<PathBuf>),
    /// Add files to this room's next message, whichever shows now: files
    /// chosen there that took a while to make ready (compressed, split).
    StageIn {
        room: String,
        paths: Vec<PathBuf>,
    },
    /// Take the file at this index out of the next message.
    Unstage(usize),
    /// Reorder Attachments: the file at `index` of the next message
    /// (`aside`: the thread beside's) swaps with the one after it
    /// (`later`) or before it.
    MoveStaged {
        aside: bool,
        index: usize,
        later: bool,
    },
    /// Mark the file at this index of the next message as a spoiler, or not.
    ToggleSpoiler(usize),
    /// Animated Messages, in Plugins: a message of this account's says
    /// `text` instead, as an edit that opens no field.
    EditBody {
        item: String,
        text: String,
    },
    /// Modify Attachment's Save, for the file at `index` of the next
    /// message (`aside`: the thread beside's): the name it goes under, its
    /// description (alt text) and whether it's a spoiler.
    ModifyStaged {
        aside: bool,
        index: usize,
        name: String,
        description: String,
        spoiler: bool,
    },
    /// Encrypted Archives: the file at `index` of the next message is being
    /// packed in a ZIP encrypted with AES-256, the window's packing `job`,
    /// and the message waits for it.
    ZipStaged {
        aside: bool,
        index: usize,
        job: u64,
    },
    /// The ZIP of `job`, which goes in its file's place, or why there's
    /// none.
    StagedZipped {
        job: u64,
        made: Result<PathBuf, String>,
    },
    /// Save the attachment at `index` of an item.
    SaveAttachment {
        item: String,
        index: usize,
        path: PathBuf,
    },
    /// Copy the picture of the attachment at `index` of an item.
    CopyAttachment {
        item: String,
        index: usize,
    },
    /// Show an item's image attachment large.
    ViewImage {
        item: String,
        index: usize,
    },
    /// The pointer came onto an image: fetch it at viewing size ahead of a
    /// click.
    ImageAhead {
        item: String,
        index: usize,
    },
    /// Play an item's video attachment where it shows, at most `width` by
    /// `height` pixels.
    PlayVideo {
        item: String,
        index: usize,
        width: u32,
        height: u32,
    },
    /// Ready an item's video, voice message or sound file the pointer is on,
    /// so it plays at once if pressed.
    WarmVideo {
        item: String,
        index: usize,
    },
    /// Control the video playing.
    Video(chat::VideoCommand),
    /// Play an item's voice message, or the sound file that's its
    /// attachment at this index (0 for a voice message), or pause it while
    /// it plays.
    ToggleVoiceMessage(String, usize),
    /// Send a voice message in a Discord room: the Ogg Opus recording at
    /// `path`, named voice-message.ogg, as a reply when the composer holds
    /// one.
    SendVoiceMessage {
        room: String,
        path: std::path::PathBuf,
        clip: chat::VoiceClip,
    },
    /// Play the recording at `path` before it's sent, or pause it while it
    /// plays; it shows as the voice message playing, by
    /// [`chat::recorded_item`].
    PlayRecording {
        room: String,
        path: std::path::PathBuf,
    },
    /// Stop playing a recording that was sent or thrown away.
    StopRecording,
    /// Play voice messages at the next speed: 1, 1.5, then 2 times as fast.
    CycleVoiceMessageSpeed,
    /// Play voice messages this loud, from 0 to 1 as the slider stands,
    /// unmuting them; 0 mutes them.
    VoiceMessageVolume(f32),
    /// Mute voice messages, or unmute them at the volume they had.
    MuteVoiceMessages(bool),
    /// Move an item's voice message, or its sound file at this index, this
    /// far through it, from 0 to 1.
    MoveVoiceMessage(String, usize, f32),
    /// Show the message's next image, or with -1 its previous one, wrapping around.
    StepImage(isize),
    CloseImage,
    DismissNotice,
    /// Load the page of history before the selected room's oldest loaded
    /// message, as the timeline does when scrolled near its top, unless one
    /// is on its way or the first message is loaded.
    Earlier,
    /// Items in or near the selected timeline's viewport, in timeline order,
    /// and whether it follows the newest message.
    VisibleMessages {
        room: String,
        items: Vec<String>,
        at_end: bool,
    },
    /// Show the selected room's message with this item; see
    /// [`AppState::jump`]. When the timeline doesn't have it, the messages
    /// around it load in its place; see [`AppState::detached`].
    Jump(String),
    /// Open a room, unless it's open, and show its message with this item,
    /// as [`Action::Jump`] does.
    JumpInRoom {
        room: String,
        item: String,
    },
    /// Show the selected room's first unread message; see
    /// [`AppState::first_unread`].
    JumpToUnread,
    /// Show the selected room's first message sent from this Unix time on
    /// (a day's start), else its last before it: loaded, or with the
    /// messages around the time's Discord snowflake loaded in its place, as
    /// [`Action::Jump`] does; see [`AppState::may_jump_to_date`].
    JumpToDate(u64),
    /// Block Keywords' words changed: the timeline shows again without the
    /// messages they now hide.
    RefilterHidden,
    /// A plugin's switch changed what the messages shown are drawn with
    /// (mentions' colours, local names): see
    /// [`DiscordCommand::RenderAgain`].
    RenderAgain,
    /// Fast PFP: a message's picture as this account's avatar or banner,
    /// in the profile editor, to save there.
    SetPictureFrom {
        item: String,
        index: usize,
        kind: chat::ProfilePicture,
    },
    /// Whether the newest message of the selected room is in view, with the
    /// window in front and no jump settling; see [`AppState::reading`].
    Reading(bool),
    /// Load the page after the newest message of a window of older ones,
    /// as the timeline does when scrolled near its end, unless one is on
    /// its way.
    Later,
    /// Show the selected room's newest messages again in place of a window
    /// of older ones.
    JumpToPresent,
    /// Download pictures that show outside the state, such as the emoji
    /// picker's; see [`DiscordCommand::Pictures`].
    LoadPictures(Vec<String>),
    /// Download pictures the emoji picker shows or is about to, nearest
    /// first, ahead of those it asked for before: one already on its way moves
    /// up rather than going twice. Nothing on screen changes until they come.
    LoadPicturesFirst(Vec<String>),
    /// The emoji picker closed: lets go of the custom emoji pictures in memory
    /// but those the messages on screen show, since the disk cache holds them
    /// and the next look reads them again.
    UnloadEmojiPictures,
    /// The emoji picker scrolled on: lets go of the custom emoji pictures
    /// but these, which are near what it shows, and those shown elsewhere.
    KeepEmojiPictures(Vec<String>),
    /// The emoji picker opened: every custom emoji's picture not yet in the
    /// disk cache is fetched to it, once a session, after whatever shows.
    CacheEmojiPictures,
    Login {
        homeserver: String,
        username: String,
        password: String,
    },
    Restore,
    Recover(String),
    RefreshTrust,
    RetrySync,
    /// Uses an attachment's link, signed anew first when it ran out.
    AttachmentLink(String, chat::LinkUse),
    /// Signs out, and deletes what's kept of the account on this computer.
    Logout,
    /// Signs out, and keeps it for when the account signs in again: the
    /// sign-in screen offers it, without its login.
    LogoutKeeping,
    Preview,
    RequestJoinVoice(String),
    /// Join a voice channel without the join sound this time: Join
    /// Without Entrance Sound.
    JoinVoiceQuietly(String),
    /// Join a room's call with the camera on, as Discord's video call button does.
    StartVideoCall(String),
    /// Go back to the conversation visited before this one, as Discord's
    /// title bar arrow and Alt+Left do.
    NavigateBack,
    /// Go forward again after going back.
    NavigateForward,
    /// Answer a Discord DM call ringing this account: join it, leaving any
    /// other call, without opening the conversation; or decline it.
    AcceptCall(String),
    /// [`Action::AcceptCall`], turning the camera on once it's joined.
    AcceptVideoCall(String),
    DeclineCall(String),
    /// Send a Discord user a friend request, or accept theirs.
    Befriend(String),
    /// Show a screen of the DM list in place of the conversation.
    OpenDmScreen(DmScreen),
    /// Show Browse Channels for the Discord server navigated to in place
    /// of its conversation.
    BrowseChannels,
    /// Show Server Boosts for the Discord server navigated to in place of
    /// its conversation, or with it open read its boosts again.
    OpenBoosts,
    /// Tick a channel's box in Browse Channels, by its room id, or a
    /// category's switch, or clear it with `follow` false.
    BrowseFollow {
        room: String,
        follow: bool,
    },
    /// Open the DM with someone, by Discord user id or Matrix ID, starting
    /// one with a Discord friend or a Matrix user if there's none.
    MessagePerson(String),
    /// DM by User ID: open the DM with a Discord user by id, whoever they
    /// are to this account, asking Discord for it when none is listed.
    MessageById(String),
    /// Send someone a message from their profile card, in their DM, which
    /// opens, or starts as [`Action::MessagePerson`] starts one.
    MessageFromProfile {
        user: String,
        text: String,
    },
    /// Show or hide the other person's profile beside a one-to-one DM.
    ShowProfilePanel(bool),
    /// Ignore a Discord user's friend request, or cancel this account's.
    RemoveFriendRequest(String),
    /// Send a message in a conversation from its notification's reply
    /// field, without opening it.
    ReplyFromNotification {
        room: String,
        text: String,
    },
    /// A reply from a notification the window didn't send, as Secret
    /// Guard stops one it can't ask about: `why`, said as a reply that
    /// can't go says it.
    ReplyNotSent {
        room: String,
        text: String,
        why: String,
    },
    /// Pin a DM to the top of the DM list, or unpin it.
    Pin {
        room: String,
        pinned: bool,
    },
    /// The DMs pinned on this device, as it remembers them.
    SetPinned(Vec<String>),
    /// The DM list's folders on this device, as it remembers them.
    SetDmFolders(Vec<DmFolder>),
    /// A change to the DM list's folders.
    DmFolder(DmFolderChange),
    /// A change to the Discord account's Favorites.
    Favorite(FavoriteChange),
    /// Close a Discord DM; it comes back when either side writes.
    CloseDm(String),
    /// Show the selected DM's pinned messages, or stop.
    ShowPins(bool),
    /// The pointer went over a message's reaction, by item and key, or left
    /// it.
    HoverReaction(Option<(String, String)>),
    /// Who Reacted: the faces of these messages' reactions, by item, are
    /// wanted.
    WantReactionFaces(Vec<String>),
    /// Open the GIF picker, or close it.
    OpenGifs,
    CloseGifs,
    /// The GIF picker's search field, after a pause in typing.
    SearchGifs(String),
    /// Show one of the GIF picker's views.
    ShowGifs(GifView),
    /// Search for a trending term from the GIF picker's home.
    SearchGifCategory(String),
    /// The pictures of the GIFs on screen or about to be, with the size to
    /// decode each at, and whether the list is scrolled near its end.
    GifsShown {
        shown: Vec<(String, u32, u32)>,
        near_end: bool,
    },
    /// Send a GIF, by its page, or with `insert` put it in the composer.
    PickGif {
        url: String,
        insert: bool,
    },
    /// Add a GIF to the favourites, by its page, or take it out.
    FavoriteGif(String),
    /// The same for a message's GIF, by item and attachment.
    FavoriteMessageGif {
        item: String,
        index: usize,
    },
    /// Load the favourite GIFs, if they haven't, as a star is about to be
    /// used.
    LoadFavoriteGifs,
    /// GIF Transfer: these GIFs, from a file, added to the favourites
    /// that don't have them yet, all in one change on Discord.
    ImportFavoriteGifs(Vec<chat::Gif>),
    /// Open the sticker picker, or close it.
    OpenStickers,
    CloseStickers,
    /// The pictures of the picker's tiles in sight, by their addresses.
    StickersShown(Vec<String>),
    /// The sticker picker's search field: the stickers whose names hold it.
    SearchStickers(String),
    /// Send a sticker, by its id, as a message of its own.
    PickSticker(String),
    /// Star an emoji among the Discord account's favourites, or let it go, by
    /// the name Discord's settings keep it by: a custom emoji's id, or a
    /// Unicode emoji's Discord name.
    FavoriteEmoji(String),
    /// Pictures the picker draws that are not on screen, by address, which it
    /// shows once they come.
    WantedPictures(Vec<String>),
    /// Keep a sticker among the favorites, or let it go, by its id.
    FavoriteSticker(String),
    /// Send a sticker the composer's `:word` suggested, by its id
    /// (`Application::sticker_suggestions`).
    SendSuggestedSticker(String),
    /// Open a message's Reactions window, by item, on the reaction `key`,
    /// or the one most reacted with.
    ShowReactions {
        item: String,
        key: Option<String>,
    },
    CloseReactions,
    /// Show who reacted with another of the window's reactions.
    ShowReactors(String),
    /// Load the window's next page of people.
    MoreReactors,
    /// Remove someone's reaction in the window, by user id: this
    /// account's, or as a moderator anyone's.
    RemoveReactor(String),
    /// Show the open Discord channel's list of its threads, or close it.
    ShowThreads(bool),
    /// Search the list's threads by name; an empty query shows the list.
    SearchThreads(String),
    /// Load the list's next page of archived threads.
    MoreThreads,
    /// Search the forum's posts by title; an empty query shows them all.
    SearchPosts(String),
    /// The forum's list of posts scrolled near its end: load more of them.
    MorePosts,
    /// Sort, lay out or filter the forum's posts, from its header.
    ForumView(ForumViewChange),
    /// Edit Tags for the forum on screen, with Manage Channels.
    ForumTags(ForumTagsInput),
    /// Open the form for a post in the forum on screen.
    NewPost,
    /// Write the form's title or message.
    WriteNewPost {
        title: Option<String>,
        body: Option<String>,
    },
    /// Give the post a tag, by id, or take it away.
    TogglePostTag(String),
    /// Make the post the form describes.
    CreatePost,
    /// Close the form, asking first if something was written; close it
    /// anyway; or go back to it.
    CloseNewPost,
    LeaveNewPost,
    StayInNewPost,
    /// Open the "New Thread" form beside the open channel: from a message,
    /// by item, or from none.
    NewThread {
        message: Option<String>,
        from: ThreadFrom,
    },
    /// Write the form's name or first message, or choose a private thread.
    WriteNewThread {
        name: Option<String>,
        body: Option<String>,
    },
    SetThreadPrivate(bool),
    /// Start the thread the form describes.
    CreateThread,
    /// Close the form, asking first if something was written; close it
    /// anyway; or go back to it.
    CloseNewThread,
    LeaveNewThread,
    StayInNewThread,
    /// Search the selected DM's messages, or a server channel's server;
    /// an empty query ends the search.
    Search(String),
    /// The same in the order the results shown have, as their tabs search.
    SearchTab(String),
    /// Show this page of the search's results, from 0.
    SearchPage(u32),
    /// Search again in this order, from the first page.
    SearchSort(chat::SearchSort),
    /// Show the results from people this account blocked or ignores, or
    /// hide them again.
    ShowHiddenResults(bool),
    /// Open the picker that adds friends to the selected DM, look among
    /// them, choose a friend or unchoose them, add those chosen, or close it.
    OpenAddPeople,
    AddPeopleQuery(String),
    ChoosePerson(String),
    AddPeople,
    /// Make an invite link to the group DM the picker adds to.
    GroupInviteLink,
    CloseAddPeople,
    /// Mute a Discord DM, or unmute it.
    MuteDm {
        room: String,
        muting: chat::Muting,
    },
    /// Change this account's notification settings for a Discord server, by
    /// its server id, or for a channel or category in it, by its room id.
    ChangeNotifications {
        place: String,
        change: chat::NotificationChange,
    },
    /// Pin a Discord server's channel, by its room id, to the top of its
    /// channel list, or unpin it with `pinned` false.
    PinChannel {
        room: String,
        pinned: bool,
    },
    /// Move a Discord server's channel or category, by its room id, where
    /// dropping it in the channel list lands it; see
    /// [`Application::landing`].
    MoveChannel {
        room: String,
        landing: Landing,
    },
    /// Answer whether a channel dragged into a category takes its
    /// permissions: with `Some(sync)` it moves, and with none it stays.
    AnswerMoveSync(Option<bool>),
    /// A channel that can't be dragged was, by room id: ask why, as
    /// Discord's client does; and its answer, true for Unpin Channel or
    /// Take Me There.
    AskReorder(String),
    AnswerReorder(bool),
    /// Open a Discord server's Notification Settings, by its server id, or
    /// close them.
    OpenNotificationSettings(String),
    CloseNotificationSettings,
    /// Stop viewing a Discord server as some of its roles and go back to
    /// Roles in its settings.
    StopViewingAs,
    /// Add a Discord server's channel or category, by its room id, to the
    /// channel list that shows only those this account follows, or remove
    /// it with `follow` false.
    FollowChannel {
        room: String,
        follow: bool,
    },
    /// Show every channel of a Discord server, by its server id, or with
    /// `show` false only those this account follows.
    ShowAllChannels {
        server: String,
        show: bool,
    },
    /// Join a Discord thread, by its room id, or leave it with `join` false,
    /// from the menu Discord's client names `location`.
    JoinThread {
        room: String,
        join: bool,
        location: &'static str,
    },
    /// Close a Discord thread, by its room id, open it again, lock it or
    /// unlock it, as `choice` names: [`MenuChoice::CloseThread`] and the
    /// rest, from its menu or the notice over its composer.
    ChangeThread {
        room: String,
        choice: MenuChoice,
    },
    /// Open the invite dialog of a Discord server, by its server id, or of
    /// a channel, by its room id, which makes a link at once; make another
    /// that lasts `max_age` seconds, 0 for good, and works `max_uses`
    /// times, 0 for any number, `guest` only to a voice channel (Invite a
    /// Guest); or close it.
    OpenInvite(String),
    MakeInvite {
        max_age: u32,
        max_uses: u32,
        temporary: bool,
        guest: bool,
    },
    CloseInvite,
    /// Send a Discord user an invite to a server, by its server id, from
    /// their menu's Invite to server submenu.
    InviteToServer {
        user: String,
        server: String,
    },
    /// Add a friend to a Discord group DM, by its room id, from their menu's
    /// Add to group submenu.
    AddToGroup {
        user: String,
        room: String,
    },
    /// Send someone the invite dialog lists an invite to its channel.
    InviteFromDialog(String),
    /// Open the invite dialog for the Activity of an application, by its
    /// id, going on in a Discord voice channel, by its room id.
    InviteToActivity {
        room: String,
        application: String,
    },
    /// Join the Activity going on in a conversation, by its room id: open
    /// it in Discord in the browser, or say why this account can't.
    JoinActivity(String),
    /// Open Join a Server; look up the invite in what was typed or pasted
    /// into it; open it for a clicked invite link, by its code; join by
    /// the invite it shows, or open the server for a member; open the
    /// captcha Discord asked for again; open the server's form in the
    /// browser; or close it.
    OpenJoinServer,
    FindInvite(String),
    OpenInviteLink(String),
    /// The button on a message's card for the invite with this code: join
    /// its server, or open it for a member.
    JoinFromInviteCard(String),
    JoinServer,
    OpenJoinCaptcha,
    CloseJoin,
    /// Open Explore servers; read more of its servers, or again after an
    /// error; search them; sort them (the same order again turns it
    /// around); join one, or open it, by its Discord id; get one's invite
    /// from DISBOARD in the browser; close it.
    OpenExplore,
    ExploreMore,
    ExploreAgain,
    ExploreSearch(String),
    ExploreSort(ExploreSort),
    /// Show a listed server's whole description, or its start again.
    ExploreExpand(String),
    ExploreJoin(String),
    ExploreInBrowser(String),
    CloseExplore,
    /// Open Channels & Roles of a Discord server, by its id: its rules
    /// and questions for its members.
    OpenMembership(String),
    /// Answer a field of a server's form, by its index.
    AnswerMemberField {
        index: usize,
        answer: crate::chat::MemberAnswer,
    },
    SendMemberForm,
    /// Pick a choice of a question, by the question's index, or take it
    /// back.
    ToggleMemberChoice {
        question: usize,
        option: String,
    },
    /// Go to a question, by its index.
    MemberQuestion(usize),
    FinishOnboarding,
    OpenMembershipInBrowser,
    CloseMembership,
    /// Withdraw, on an application waiting for review: ask (true), or go
    /// back (false); then take the application back.
    AskWithdraw(bool),
    WithdrawApplication,
    /// Open a Discord server's Server Guide, by the server's id; open one
    /// of its channels, by Discord id; close it.
    OpenServerGuide(String),
    GuideChannel(String),
    CloseServerGuide,
    /// Open a clicked authorization link, by its query; pick the
    /// server it installs to, by its Discord id; authorize it; or
    /// close its dialog.
    OpenOAuthLink(String),
    ChooseOAuthGuild(String),
    AuthorizeOAuth,
    CloseOAuth,
    /// Open a clicked scheduled-event link, by its server and event
    /// ids; mark this account interested in the event it shows, or no
    /// longer interested; or close its dialog.
    OpenEventLink {
        guild: String,
        event: String,
    },
    ToggleEventInterest,
    CloseEvent,
    /// Interested on a message's card for the scheduled event with this
    /// id, or no longer.
    ToggleEventCard(String),
    /// What's done in a server's Events dialog.
    Events(EventsAction),
    /// What's done in Create a server.
    NewServer(NewServerAction),
    /// Open a clicked `discord.new` link's template, by its code.
    OpenTemplateLink(String),
    /// Open a clicked gift link, by its code; redeem the gift it
    /// shows, when asked; open it in the browser, for a gift only Discord
    /// can redeem; or close its dialog.
    OpenGiftLink(String),
    /// Open a gift code typed on Gift Inventory, as a link's dialog.
    OpenGiftCode(String),
    RedeemGift,
    OpenGiftInBrowser,
    CloseGift,
    /// Open the dialog that makes a channel of this kind, from a Discord
    /// server's menu, by its server id, or one like a channel in its
    /// category, from the channel's menu, by its room id.
    NewChannel {
        place: String,
        kind: chat::ChannelKind,
    },
    /// Open a Discord channel's or category's dialog from its menu, which
    /// copies or deletes it; carry it out with what was written, making one
    /// of `kind` where the dialog chooses; or close it.
    AskChannel(ChannelAsk),
    /// Open a Discord channel's or category's settings, by its room id;
    /// what they were given.
    OpenChannelSettings(String),
    ChannelSettings(ChannelInput),
    SaveChannel {
        kind: chat::ChannelKind,
        settings: chat::ChannelSettings,
    },
    CloseChannelDialog,
    /// Who sees the channel or category being made.
    ChannelAccess(AccessInput),
    /// The file chosen as a group's new icon in its dialog.
    GroupIcon(Option<String>),
    /// The inbox's messages for its tab: those that mention this account,
    /// as Discord's filters say, or the unread ones. Without
    /// `all_servers`, only the mentions of the open room's server.
    LoadInbox {
        mentions: bool,
        everyone: bool,
        roles: bool,
        all_servers: bool,
    },
    /// The inbox's Mentions marks a message, by its Discord id, read: it
    /// leaves the list, here and on Discord.
    MarkMentionRead(String),
    /// Something of the inbox's For You.
    ForYou(ForYouInput),
    /// Empty the inbox's Friend Alerts.
    ClearRelationshipAlerts,
    /// Empty the inbox's Keywords, Keyword Notify's messages.
    ClearKeywordHits,
    /// Ask Discord for the bookmarks, as the inbox's Bookmarks opens.
    LoadBookmarks,
    /// Remind Me and what follows it: a message's reminder set, moved or
    /// completed, Set Custom Reminder's dialog, or a reminder come due.
    Reminder(ReminderAction),
    /// Bookmark a message, by its item, or take its bookmark away.
    Bookmark {
        item: String,
        saved: bool,
    },
    /// Ask before leaving a Discord server, by its server id, or a group
    /// DM, by its room id; tick or untick leaving the group without telling
    /// its other members; leave the one asked about; or stay.
    AskLeaveServer(String),
    AskLeaveGroup(String),
    ToggleSilentLeave,
    Leave,
    CloseLeave,
    /// As a Discord group DM's owner, ask before taking someone out of it
    /// (`remove`) or making them its owner, by its room id and their user
    /// id; do what was asked; or don't.
    AskGroupMember {
        room: String,
        user: String,
        remove: bool,
    },
    AnswerGroupMember,
    CloseGroupMember,
    /// Cancella tutto in a Discord DM, by its room id, or server, by its
    /// server id: ask first; delete where it asked; close the dialog; or
    /// stop the one going on.
    AskDeleteAll(String),
    DeleteAll,
    CloseDeleteAll,
    StopDeleteAll(String),
    /// Backy Scanner's selective purge: delete these of this account's
    /// messages, by channel and message id, one at a time; or stop it.
    PurgeSent(Vec<(String, String)>),
    StopPurgeSent,
    /// Solo media and Solo testo (`application/auto_purge.rs`).
    AutoPurge(AutoPurgeInput),
    /// Something done in Clean Up Inactive Group DMs.
    CleanUp(CleanUpInput),
    /// Something done in Bulk Actions.
    MassActions(MassInput),
    /// Delete all DMs, in Bulk Actions: start it, or stop it.
    WipeDms(WipeInput),
    /// Something done in Copy Emoji & Stickers.
    CopyExpressions(CopyInput),
    /// Fake Typing's beat: "typing…" shows again in the open Discord channel.
    FakeTyping,
    /// A notice of the window's own to show, in English.
    Notice(String),
    /// Export Chat in a Discord channel, DM or group, by its room id: open
    /// its dialog; choose the format, how much (with the number or the
    /// first day typed) and whether files go in as links; start it to the
    /// file chosen; stop the one going on; or close the dialog, which
    /// leaves it going.
    AskExportChat(String),
    ExportFormat(crate::chat_export::ExportFormat),
    ExportSpan(ExportSpan),
    ExportCount(String),
    ExportSince(String),
    ToggleExportAttachments,
    /// Export Chat downloads the chat's files and pictures too, or not.
    ToggleExportFiles,
    StartExportChat(std::path::PathBuf),
    StopExportChat,
    CloseExportChat,
    /// Open the editor of this account's main Discord profile, or of its
    /// profile in a Discord server, by its server id or one of its
    /// channels' room ids; change a text in it; read a picture chosen for
    /// its avatar or banner; go back to the fallback's; save what changed;
    /// open Discord's Nitro page, which some fields take; or close it.
    EditProfile,
    EditServerProfile(String),
    WriteProfile {
        field: ProfileText,
        text: String,
    },
    PickProfilePicture {
        kind: chat::ProfilePicture,
        path: PathBuf,
    },
    ResetProfilePicture(chat::ProfilePicture),
    /// Undo every change in the profile editor, as its bar's Reset does.
    UndoProfileEdits,
    SaveProfile,
    UnlockNitro,
    CloseProfileEditor,
    /// Open a Discord server's settings, by its server id or one of its
    /// channels' room ids; go to another page; change a text of the page,
    /// read a picture chosen for the server or remove one; undo or save
    /// what changed, as the bar's Reset and Save Changes do; or close
    /// them. Leaving a page with unsaved changes shakes the bar instead.
    OpenServerSettings(String),
    ServerSettingsSection(chat::SettingsSection),
    WriteServerSetting {
        field: SettingsText,
        text: String,
    },
    ToggleServerSetting(SettingsToggle),
    ChooseServerSetting(SettingsChoice),
    PickServerPicture {
        kind: chat::ServerPicture,
        path: PathBuf,
    },
    RemoveServerPicture(chat::ServerPicture),
    UndoServerSettings,
    SaveServerSettings,
    CloseServerSettings,
    /// Something done on Roles in a server's settings.
    Roles(RoleInput),
    /// Something done on Emoji in a server's settings.
    Emoji(EmojiInput),
    /// Something done on Stickers in a server's settings.
    Stickers(StickerInput),
    /// Something done on Members in a server's settings.
    Members(MemberInput),
    /// Something done in Delete Server's or Transfer Ownership's dialog.
    Ownership(OwnershipInput),
    /// Something done on Invites in a server's settings.
    Invites(InviteInput),
    /// Something done on Webhooks in a server's settings.
    Webhooks(WebhookInput),
    /// Something done on a Community page or Server Template in a
    /// server's settings.
    Community(CommunityInput),
    /// Something done on Access in a server's settings.
    ServerAccess(ServerAccessInput),
    /// Something done on Soundboard in a server's settings.
    Sounds(SoundInput),
    /// Something done in the call soundboard's Upload a Sound or Edit Sound.
    CallSound(CallSoundInput),
    /// Something done on Review Applications in a server's settings.
    Applications(ApplicationInput),
    /// Something done on Server Insights in a server's settings.
    Insights(InsightsInput),
    /// Something done on Bans in a server's settings.
    Bans(BanInput),
    /// Something done on AutoMod in a server's settings.
    Automod(AutomodInput),
    /// Something done on Audit Log in a server's settings.
    AuditLog(AuditInput),
    /// Answer the two-factor prompt: use another method, or with none
    /// list them; write the code; have Discord text it again; confirm; or
    /// cancel, which fails the request waiting on it.
    ChooseMfa(Option<chat::MfaMethod>),
    WriteMfa(String),
    ResendMfa,
    ConfirmMfa,
    CancelMfa,
    /// Something done on My Account's security or on Devices.
    Security(SecurityInput),
    /// Something done on Privacy & Safety's data section or the email
    /// settings.
    Data(DataInput),
    /// Report a Discord message to Discord, by its item; opens the dialog.
    AskReportMessage(String),
    /// Report a Discord user, from their menu (`profile` false) or their
    /// profile; opens the dialog.
    AskReportUser {
        user: String,
        profile: bool,
    },
    /// Something done in the report dialog.
    Report(ReportInput),
    /// Something done on Connections or Authorized Apps.
    Linked(LinkedInput),
    /// Something done on Family Center.
    Family(FamilyInput),
    /// Something done on Server Boost or Gift Inventory.
    Inventory(InventoryInput),
    /// Something done on Nitro, Subscriptions or Billing.
    Billing(BillingInput),
    /// Something done in Discord's Shop.
    Shop(ShopInput),
    /// Something done in the App Directory.
    AppDirectory(DirectoryInput),
    /// Something done in an app's store's purchase dialog.
    AppPurchase(AppPurchaseInput),
    /// Something done on the Quests page.
    Quests(QuestInput),
    /// Something done in BadgeFarmer's dialog.
    BadgeFarm(FarmInput),
    /// Summon Henchmen's button.
    Henchmen(HenchInput),
    /// Something done in Identity's dialog.
    Identity(IdentityInput),
    /// Something done on the Discord stage the call is on.
    StageChannel(StageInput),
    /// Change how the Discord account stands with someone, from `location`
    /// in Discord's client, such as "ContextMenu". Unfriending and blocking
    /// ask first, through [`Action::AskPerson`].
    ChangeRelationship {
        user: String,
        change: chat::RelationshipChange,
        location: &'static str,
    },
    /// Open a dialog about a Discord user, from their DM's menu or
    /// `location` in Discord's client; carry out what it asks for, with the
    /// note or nickname written; or close it.
    AskPerson {
        user: String,
        ask: PersonAsk,
        location: &'static str,
    },
    AnswerPerson(String),
    /// Save this account's note on a Discord user, as the full profile's
    /// note field does; empty removes it.
    SaveNote {
        user: String,
        note: String,
    },
    /// Ask again for this account's note on a Discord user, which didn't
    /// come with their profile.
    LoadNote(String),
    ClosePersonDialog,
    // A server member's menu; see `members.rs`.
    /// Put a mention of someone in the open channel's composer.
    MentionPerson(String),
    /// Open the DM with someone and start its call, starting the DM first
    /// with a friend BACKCORD has none with.
    CallPerson(String),
    /// Open a dialog about a member of a Discord server, by its server id
    /// or one of its channels' room ids, when this account may. With
    /// [`PersonAsk::ServerNickname`] and this account's own id it changes
    /// its own nickname there.
    AskMember {
        place: String,
        user: String,
        ask: PersonAsk,
    },
    /// Choose a timeout's length or how much a ban deletes, by its index in
    /// [`TIMEOUT_TIMES`] or [`BAN_HISTORY`].
    ChoosePersonOption(usize),
    /// Write a timeout's own length, which chooses it over
    /// [`TIMEOUT_TIMES`].
    PersonLength(String),
    /// Pick someone along with those picked already, or let them go: in
    /// the voice channel `place` lists them in, or the channel whose
    /// member list shows them. Someone from another server starts anew.
    Pick {
        place: String,
        user: String,
    },
    ClearPicks,
    /// Open the dialog of a timeout, a kick, a ban, an unfriending or a
    /// block for everyone picked whom this account may.
    AskPicked(PersonAsk),
    /// Give a member a role or take it away, or end their timeout, when this
    /// account may; the rest of [`chat::MemberChange`] goes through
    /// [`Action::AskMember`].
    ChangeMember {
        place: String,
        user: String,
        change: chat::MemberChange,
    },
    /// Open the dialog that adds a friend by Discord username, send the
    /// request, or close it.
    OpenAddFriend,
    AddFriend(String),
    CloseAddFriend,
    /// Ask again whom Discord suggests as friends, after a failure; send one
    /// a friend request, or dismiss them.
    LoadFriendSuggestions,
    AnswerSuggestion {
        user: String,
        add: bool,
    },
    /// Link a Discord account by QR code, or start again with a new code;
    /// link one with a pasted token; open the captcha Discord asked for
    /// again; stop linking; or forget the linked account on this device.
    LinkDiscord,
    LinkDiscordToken(String),
    /// Sign in to Discord with an email or phone number and a password, then
    /// send the two-factor code it asked for.
    LinkDiscordPassword {
        login: String,
        password: String,
    },
    /// Make a Discord account from the register form, then link it; ask
    /// whether a username for it can still be had.
    RegisterDiscord(NewAccount),
    CheckUsername(String),
    LinkDiscordMfa(String),
    /// Have Discord text the two-factor code, on the two-factor step of an
    /// account that can get it so.
    LinkDiscordMfaSms,
    /// Back from a texted code to the authenticator app's or a backup
    /// code, as Discord's "Verify with something else" offers.
    LinkDiscordMfaApp,
    /// Restore the account the sign-in found disabled or scheduled for
    /// deletion, signing in with it.
    RestoreDiscordAccount,
    /// Agree again to Discord's Terms of Service and Privacy Policy, as the
    /// account's `AGREEMENTS` required action asks.
    AcceptDiscordAgreements,
    /// Sign in to Discord with a passkey: on the two-factor step, as its
    /// second factor; on the sign-in form, with no password.
    LinkDiscordPasskey,
    /// Open the forgotten-password screen (true), or the one that takes a
    /// link from one of Discord's emails: a login link, an account recovery
    /// link, a report's review link.
    OpenDiscordRecover(bool),
    /// Send what the open sign-in phase asks for: the email or phone
    /// number, the link or code Discord sent, and a new password where it
    /// takes one.
    DiscordStep {
        text: String,
        password: String,
    },
    /// Text the login location's, or password reset's, code again.
    DiscordResend,
    /// Use another of a password reset's two-factor methods.
    ResetMfaMethod(chat::MfaMethod),
    /// List a password reset's two-factor methods, as "Verify with
    /// something else" does.
    ResetMfaMethods,
    /// Ask Discord to review a violation of the suspended account: the
    /// appeal signal (0 to 3) and a note.
    DiscordReview {
        violation: String,
        signal: u8,
        note: String,
    },
    OpenDiscordCaptcha,
    CancelDiscordLink,
    /// The QR code's linking: a new code in place of the one showing, as
    /// "Not you? Start over" asks; or stopped, as the sign-in goes.
    RestartDiscordQr,
    StopDiscordQr,
    /// The register form opened or left: the last form's mistakes and
    /// username check go.
    ResetRegistration,
    /// A linking's task ended: the QR code's, or the form's. One that
    /// ended while its card still waited on it failed on the way.
    DiscordLinkEnded {
        qr: bool,
    },
    UnlinkDiscord,
    /// The accounts kept to switch to, for the account's popover, or for
    /// the sign-in screen while no account is linked.
    LoadAccounts,
    /// Signs in from the sign-in screen with a saved account's login, by
    /// its id, as linking with a token does.
    UseSavedAccount(String),
    /// Keeps the linked account's login and switches to the saved account
    /// by its id, or to the sign-in, to add another.
    SwitchAccount(Option<String>),
    /// Forgets a saved account's login, by its id.
    ForgetAccount(String),
    /// Open the custom status dialog, set the status, clear it, or close it.
    /// The emoji is a Unicode one or a custom one's `:name:`, which needs Nitro.
    OpenStatusEditor,
    SetCustomStatus {
        emoji: Option<String>,
        text: String,
        clear_after: ClearAfter,
    },
    ClearCustomStatus,
    CloseStatusEditor,
    /// Status Cycler's next status: this text as the custom status, its
    /// emoji none, staying until the next.
    CycleStatus(String),
    /// Spotify Lyrics Status gives back the status there was before it, as it
    /// was, or none, also when it has cleared itself since.
    RestoreStatus(Option<chat::CustomStatus>),
    /// Set the Discord status: `online`, `idle`, `dnd` or `invisible`.
    SetStatus(String),
    /// Set the Discord status for a number of minutes, as Discord's "For 1
    /// Hour" and the like, after which it goes back to online.
    SetStatusFor(String, u64),
    /// Change the Discord account's privacy and safety settings. Allowing
    /// or not DMs in new servers with `existing` set applies to every
    /// server joined already.
    Privacy(chat::PrivacyChange),
    /// Share the game the Discord account plays, or stop.
    ShowGame(bool),
    /// Ask the linked Spotify's player to play, pause, skip or like.
    Spotify(chat::SpotifyControl),
    /// Set how loud the Discord account's soundboard plays, on its slider
    /// from 0 to 100.
    SoundboardVolume(f32),
    /// Download the soundboard sound `id`, called `name`, to `path`.
    SaveSound {
        id: String,
        name: String,
        path: std::path::PathBuf,
    },
    /// Hide the Discord account's stream previews, or show them again.
    HideStreamPreviews(bool),
    /// Allow the account's voice in Clips, or not (Discord's Allow my voice
    /// to be recorded in Clips): kept in its settings, and used by this
    /// device's own clips too.
    ClipsVoice(bool),
    /// Set which reactions to this account's messages notify it: 0 for
    /// all, 1 for those in DMs, 2 for none, as Discord's settings keep it.
    ReactionNotifications(u8),
    /// Change HypeSquad: join the house (1 Bravery, 2 Brilliance, 3
    /// Balance) with the Discord account, or leave HypeSquad for none.
    SetHypesquad(Option<u8>),
    /// Game Mentions: ask Discord's games, with the Discord account; the
    /// window takes the answer ([`chat::Event::Games`]) as it comes.
    Games(chat::GameAsk),
    /// A request of Developer Portal (`developer_tools`) with the Discord account:
    /// `method` on `path` with `body`, its answer kept in
    /// [`AppState::developer_tools_dev`] under `key`.
    DeveloperToolsDev {
        key: String,
        method: String,
        path: String,
        body: Option<serde_json::Value>,
    },
    /// Forget Developer Portal's answer under this key, such as a bot's new
    /// token once the window has taken it.
    DeveloperToolsDevForget(String),
    /// A read for the "channel_extras" plug-ins (Summaries, Server Hub): `path`'s
    /// JSON, kept in [`AppState::channel_extras_reads`] under `key`. A key asked
    /// already is asked again.
    ChannelExtrasRead {
        key: String,
        path: String,
    },
    /// List the sounds the Discord account may join calls with.
    LoadSoundCatalog,
    /// Set the Discord account's join sound for `server`, or for every
    /// server, to the sound with this id, or take it away.
    SetJoinSound {
        server: Option<String>,
        sound: Option<String>,
    },
    /// Nobody has used BACKCORD since then, in Unix milliseconds, or someone is
    /// using it again; and whether that may show Discord idle.
    Inactive {
        since: Option<u64>,
        show_idle: bool,
    },
    ConfirmVoiceSwitch,
    CancelVoiceSwitch,
    /// Someone in a voice channel was clicked in the channel list, by
    /// user id: watch their stream, joining the call first, which asks if
    /// it isn't joined yet; or, with only a camera on, show the call.
    ShowVoicePerson {
        room: String,
        user: String,
    },
    DismissVoiceError,
    Voice(voice::Command),
    /// A stream's preview picture in the call, for its tile until it's
    /// watched; [`Event::StreamPreview`] follows.
    StreamPreview {
        room: String,
        user: String,
    },
    /// Turn the microphone on as a call connects, as a preference asks; quietly,
    /// since joining already made a sound.
    UnmuteOnJoin,
    /// Deafen as a call connects, as a preference asks; quietly too.
    /// `unmuted` is the preference to join unmuted, which undeafening
    /// then follows.
    DeafenOnJoin {
        unmuted: bool,
    },
    /// List Discord channels this account can't see, locked.
    ShowHiddenChannels(bool),
    /// Whether new replies notify the person they reply to.
    ReplyPing(bool),
    /// Switch whether the reply being written notifies its author: in the
    /// thread beside's composer, or the selected room's.
    ToggleReplyPing {
        aside: bool,
    },
    /// Take tracking parameters out of links in sent messages.
    StripTracking(bool),
    /// The status a game played sets, or none to turn that off.
    StatusWhilePlaying(Option<String>),
    /// Turns nameplates off, or on again.
    HideNameplates(bool),
    /// Settings' Message Link Previews is off: links to Discord messages
    /// show no card of the message under theirs.
    HideMessageLinks(bool),
    /// Settings' Badge Spoofer changed: this account's own profile shows
    /// the badges it chose, here alone, and Discord is told nothing.
    SpoofBadges(crate::badge_spoofer::BadgeSpoofer),
    /// Leave out messages from people this account blocked, rather than
    /// collapsing them.
    HideBlocked(bool),
    /// Whether a call from someone's menu starts without asking first.
    SkipCallPrompt(bool),
    /// Switching voice channels no longer asks, or asks again.
    SkipSwitchPrompt(bool),
    /// Anti-Disconnect: a call someone ends joins its channel again at
    /// once, while it's there and this account may join it.
    AntiDisconnect(bool),
    /// Auto Unmute: a server mute or deafen of this account, in a Discord
    /// voice channel where it may mute or deafen members, is undone at once.
    AutoUnmute(bool),
    /// Auto Voice Status: the status of the Discord voice channel this
    /// account is in, where it may set it, is set to this one whenever it's
    /// found empty or changed; none turns it off.
    AutoVoiceStatus(Option<AutoVoiceStatus>),
    /// Someone's Rich Presence button was pressed, whose link Discord is
    /// asked for.
    ActivityButton {
        user: String,
        session: String,
        application: String,
        at: usize,
    },
    /// Join on a Rich Presence invite's card: its game, running here, gets
    /// the invite's join secret.
    JoinGame(Arc<crate::chat::GameInvite>),
    /// Listen Along on someone's Spotify activity, or on an invite's card
    /// (`message`): the linked Spotify plays their song at their place.
    ListenAlong {
        user: String,
        message: Option<String>,
    },
    /// Invite to Listen Along, from the composer's + menu: the open
    /// conversation is invited to listen along with this account's Spotify.
    InviteToListenAlong,
    /// Ask to Join on someone's joinable game: a request in their DM.
    AskToJoin {
        user: String,
        application: String,
        party: Option<String>,
    },
    /// Anti Group Call: a Discord group DM's calls don't ring, and a call
    /// going on in one leaves it, and the group with it, silently.
    AntiGroupCall(bool),
    /// Wait for a spot in a full Discord voice channel: told of with a
    /// notification and its sound once one frees up, and joined then if
    /// asked; none stops waiting. One channel is waited on at a time.
    WaitForSpot(Option<SpotWait>),
    /// Follow: joins the voice channels this Discord user goes to, in
    /// servers this account shares with them, until it's none.
    FollowVoice(Option<String>),
    /// Mark User: marks this Discord user, holding the name they show by
    /// now, or unmarks them.
    MarkUser {
        user: String,
        on: bool,
    },
    /// The window's tick for the risky voice automations, while in voice:
    /// Exit Sounds' leave and Auto Mute's silence.
    VoiceAutomationsTick,
    /// A server or folder on the rail, by its id, dropped before another,
    /// or after the last.
    MoveServer {
        moved: String,
        before: Option<String>,
        /// Dropped onto this server or folder instead: into a folder.
        into: Option<String>,
    },
    /// A rail folder, by its id, named and coloured from its menu's Folder
    /// colour: no name, or no colour for Discord's default.
    SetServerFolder {
        folder: String,
        name: Option<String>,
        color: Option<u32>,
    },
    /// The window gained or lost focus.
    WindowFocused(bool),
    /// Hides or shows the cards in the member list's Activity panel.
    ActivityCardsHidden(bool),
    /// A tab of the full profile opened.
    OpenProfileTab(ProfileTab),
    /// The account's card opened: ask for its own profile, which it draws from.
    LoadOwnProfile,
    /// Pick the server whose tag to wear in the profile editor; empty for none.
    ChooseServerTag(String),
    /// Set the name style from its window; colours are hex, joined by commas.
    ChooseNameStyle {
        font: u8,
        effect: u8,
        colours: String,
    },
    /// Set the custom typing indicator from its window, in the main
    /// profile's editor; none for Discord's own line.
    ChooseTypingStyle(Option<crate::chat::typing_style::TypingStyle>),
    /// The profile editor's wishlist tab opened.
    OpenWishlist,
    /// The profile editor's choice of collectibles opened: what this
    /// account owns and the shop's are asked for once.
    OpenWardrobe,
    /// The avatar's menu in the profile editor opened: the last avatars are
    /// asked for once; choose one to wear again, or take one off the list,
    /// by its id.
    OpenRecentAvatars,
    ChooseRecentAvatar(String),
    DeleteRecentAvatar(String),
    /// Look for games to put on the board, by name, or with none ask for
    /// Discord's suggestions; or change one of its lists, which is saved
    /// with the profile.
    FindBoardGames(String),
    EditBoard(BoardEdit),
    /// Put a game at another place, counted without it, in a list of this
    /// account's own board, on its full profile.
    MoveBoardGame {
        list: crate::chat::BoardList,
        game: String,
        to: usize,
    },
    /// The profile editor's badges opened: they're asked for each time.
    OpenBadges,
    /// Show the main profile's badges in `order`, with `hidden` hidden.
    ArrangeBadges {
        order: Vec<u32>,
        hidden: Vec<u32>,
    },
    /// Choose a collectible for the editor's preview: its kind and SKU,
    /// or none to take that kind off; with none at all, forget the choice.
    ChooseCollectible(Option<(crate::chat::CollectibleKind, Option<String>)>),
    /// Wear the collectible `sku` of `kind` on the main profile, or with
    /// none take that kind off.
    Wear {
        kind: crate::chat::CollectibleKind,
        sku: Option<String>,
    },
    /// Which cosmetics show, from Settings → Appearance → Profiles. What's
    /// shown loses what's turned off at once; what's turned on shows as its
    /// pictures arrive, and a profile's effect once the profile is fetched
    /// again.
    SetCosmetics(Cosmetics),
    /// Mark Discord channels read on Discord when reading them in BACKCORD.
    SyncDiscordReads(bool),
    /// Accept the selected Discord message request, or ignore it.
    AnswerRequest(bool),
    /// Show the profile of a member of the selected room, as a card beside
    /// the member list or large.
    ShowProfile {
        user: String,
        large: bool,
    },
    /// Backy Scanner's Mutual Scanner: a match's Load profile, or a click
    /// on their name: their profile opens large and is fetched, as a click
    /// on a name does, in the server scanned (`guild`, by id) or outside
    /// any. One request, made by the click.
    ShowScannedProfile {
        guild: Option<String>,
        user: String,
    },
    /// Ask Discord what a server's card shows, for the card an emoji of it
    /// opens: how many of its members are online, and whether Discover lists
    /// it. Nothing is asked twice for the same server.
    PreviewServer(String),
    /// A server tag's card opened, by the id of the server the tag is from:
    /// ask Discord for the server's profile, which it gives again from what
    /// it fetched in the last few minutes.
    OpenServerTag(String),
    /// Show the profile of the other person in a one-to-one DM, large.
    ShowDmProfile(String),
    /// Show the profile of a friend a profile lists as mutual, by Discord
    /// user id: as a card, or large.
    ShowFriendProfile {
        user: String,
        large: bool,
    },
    /// Show the open profile card large.
    EnlargeProfile,
    /// Ask again for the profile whose rest Discord didn't share: the one
    /// beside a DM, or the one open.
    RetryProfile {
        panel: bool,
    },
    CloseProfile,
    /// Show the members of a role mentioned in a message, or stop.
    ShowRole(String),
    CloseRole,
    /// Permissions Viewer: show who may do what, and why, or stop.
    ShowPermissions(PermissionsOf),
    ClosePermissions,
    /// Mod View: Discord's panel on a member of the server a place is in,
    /// for its moderators, or stop.
    OpenModView {
        place: String,
        user: String,
    },
    CloseModView,
    /// Mod View's Try Again, once something in it didn't come.
    RetryModView,
    /// Mod View closes for the server's Audit Log, with only what was done
    /// to its member.
    ModViewAuditLog,
    /// A badge on a profile clicked: Discord's badge directory opens at it.
    ShowBadgeDirectory(BadgesOpen),
    /// Another badge chosen in the directory, by its place in its list.
    PickBadge(usize),
    /// "View Your Badges", or back to theirs.
    ViewOwnBadges(bool),
    CloseBadgeDirectory,
}

/// An adapter executes these effects with the shared backend, then applies its events.
pub enum Effect {
    Start(chat::Start),
    Backend(Command),
    /// Notify the person of a new message, if they aren't looking at BACKCORD.
    Notify(chat::Alert),
    /// Play one of BACKCORD's sounds, as the person set them.
    Sound(crate::sounds::Sound),
    /// List the system's audio devices for the preview, then report them
    /// through [`Application::preview_devices`].
    ListDevices,
    /// Link a Discord account by QR code, with `crate::discord_link::run`,
    /// reporting through `Application::linking_qr`, beside any other
    /// linking; this replaces a QR code's linking under way. With a pasted
    /// token, reporting through `Application::linking`, which replaces the
    /// linking under way. Stop linking.
    LinkDiscord,
    LinkDiscordToken(String),
    /// With `undelete`, restoring an account its owner disabled.
    LinkDiscordPassword {
        login: String,
        password: String,
        undelete: bool,
    },
    /// Make a Discord account, its progress arriving as the others' (and
    /// Discord's mistakes in the form with it); ask whether a username is
    /// free, the answer arriving the same way.
    RegisterDiscord(NewAccount),
    CheckUsername(String),
    /// The two-factor step's answer: the code (the texted one with `sms`),
    /// or with none the passkey whose request `passkey` is.
    LinkDiscordMfa {
        ticket: String,
        passkey: Option<String>,
        code: Option<String>,
        sms: bool,
        texted: Option<String>,
        totp: bool,
        instance: Option<String>,
    },
    /// Has Discord text the two-factor step's code; the step comes back
    /// saying where it went.
    LinkDiscordMfaSms {
        ticket: String,
        passkey: Option<String>,
        totp: bool,
        instance: Option<String>,
    },
    /// Sign in with a passkey alone, its progress arriving as the others'.
    LinkDiscordPasskey,
    /// Send a step of the sign-in phases that ask for a link, code or new
    /// password; its progress arrives as the others'.
    LinkDiscordStep(LinkStep),
    /// Link the saved account with this id again, with its kept login.
    LinkDiscordSaved(String),
    /// List the saved accounts, with no account linked, for the sign-in
    /// screen; they go in `AppState::saved_accounts`.
    ListSavedAccounts,
    StopDiscordLink,
    /// Stop the QR code's linking.
    StopDiscordQr,
    /// Open an attachment's link in the browser, copy it, or search its
    /// picture.
    AttachmentLink(String, chat::LinkUse),
    /// Open this web page in the browser.
    OpenPage(String),
    /// Bring the window forward, for an RPC program's ask, and open this
    /// Discord link in it, as a link handed to a later start.
    ShowWindow(Option<String>),
    /// Put this picture, a file as it was downloaded, on the clipboard.
    CopyPicture(Vec<u8>),
    /// Film for a preview call with the camera with this id, or the first,
    /// into this feed; or stop filming.
    PreviewCamera(Option<(Option<String>, crate::picture::Feed)>),
}

/// A timeline as the app state holds it, sharing its messages.
type TimelineArc = Arc<Vec<Arc<ChatMessage>>>;

/// The Discord account's emoji, as the picker lists them: custom emoji's ids
/// and Unicode emoji's Discord names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiscordEmojiLists {
    /// In the order the account favourited them.
    pub favorites: Vec<String>,
    /// Discord said what the favourites are: until then none are known, and a
    /// star, which writes the whole list, would put its emoji in place of
    /// them all.
    pub favorites_came: bool,
    /// Those it uses in messages and those it reacts with, as its clients rank
    /// them when they came, the most used lately first.
    pub frequent: Vec<String>,
    pub reactions: Vec<String>,
}

/// A channel asked for while nothing of it showed, timed to its messages:
/// what the log says of how long a channel takes to open.
struct Opening {
    room: String,
    asked: std::time::Instant,
    /// How many timelines came for it since: the disk's, then Discord's.
    came: u8,
}

#[derive(Default)]
pub struct Application {
    pub state: AppState,
    /// The channel being opened, timed until its messages come.
    opening: Option<Opening>,
    /// Where each account was left, to switch back to.
    account_places: account_places::AccountPlaces,
    feed_asks: activity_panel::FeedAsks,
    /// This account's own profile, for its card, once it changed.
    own_profile_asks: profiles::OwnAsks,
    /// This account's board put in another order, while it's saved.
    board_move: Option<own_people::BoardMove>,
    /// The lists from Matrix; `state` shows them with Discord's.
    matrix_rooms: Vec<Arc<ChatRoom>>,
    matrix_servers: Vec<Arc<ChatServer>>,
    #[cfg(feature = "discord")]
    discord: Option<Arc<backcord_discord::service::Snapshot>>,
    /// Discord's latest snapshot as it came, before `AppState::view_as`
    /// changed what `discord` holds.
    #[cfg(feature = "discord")]
    discord_real: Option<Arc<backcord_discord::service::Snapshot>>,
    /// Discord's lists, made from `discord`.
    #[cfg(feature = "discord")]
    discord_index: discord::Index,
    /// Where status while playing stands.
    game_status: game_status::GameStatus,
    /// New Channel Alerts: the server channels already listed, once the
    /// first list filled it.
    known_channels: Option<std::collections::HashSet<String>>,
    /// Voice Watch: where everyone was in voice at the last list.
    voice_seen: Option<std::collections::HashMap<String, voice_watch::Seen>>,
    last_selected: HashMap<Navigation, String>,
    samples: HashMap<String, Vec<Arc<ChatMessage>>>,
    /// How often this device added each reaction.
    reaction_uses: HashMap<String, u32>,
    /// Pictures asked for once; they aren't asked for again.
    requested_pictures: HashSet<String>,
    /// Custom emoji pictures the picker asked for and let go of before they
    /// came: their downloads were called off, and one that comes all the same
    /// isn't kept.
    let_go_emoji: HashSet<String>,
    /// The authors' pictures notifications wait for, the notifications that
    /// do, and the pictures that didn't come in time, which none waits for
    /// again.
    notice_pictures: Vec<String>,
    held_notices: Vec<chat::Notification>,
    late_pictures: HashSet<String>,
    /// The profile cards' own large pictures in `AppState::pictures`: their
    /// effects', frames' and moving banners'.
    effect_pictures: Vec<String>,
    /// The pictures the window said it shows ([`Self::window_shows`]), which
    /// stay when those off screen go.
    window_pictures: HashSet<String>,
    /// The Shop was shown when pictures were last asked for: its pictures
    /// are let go of once it isn't ([`Application::let_go_of_shop_pictures`]).
    shop_pictured: bool,
    /// Forwards sent, until each conversation they went to answers.
    forwards: Vec<ForwardSent>,
    /// The selected room's timeline with the blocked messages
    /// [`AppState::hide_blocked`] left out, to show them again.
    /// Kept with the timeline shown from it, so it's used only while that
    /// still shows.
    with_blocked: Option<(TimelineArc, TimelineArc)>,
    /// The same for the thread beside, whole and as shown.
    aside_with_hidden: Option<(TimelineArc, TimelineArc)>,
    /// The timeline whose pictures were asked for, so an unchanged one isn't
    /// gone through again.
    pictured_timeline: Arc<Vec<Arc<ChatMessage>>>,
    /// The timeline and the thread beside whose links' cards were looked
    /// up, so unchanged ones aren't gone through again.
    carded_timeline: TimelineArc,
    carded_aside: TimelineArc,
    visible_messages: Vec<String>,
    /// How many pictures other than custom emoji were kept the last time
    /// those off screen went.
    pictures_kept: usize,
    /// How many of the pictures kept are custom emoji, which stay.
    emoji_pictures: usize,
    /// The bytes of the other pictures that arrived since those off screen
    /// last went.
    picture_bytes: usize,
    /// The bytes of the custom emoji's pictures, and what they came to the
    /// last time those nothing shows went.
    emoji_bytes: usize,
    emoji_bytes_kept: usize,
    /// Custom emoji pictures queued for the disk cache this session. Shared by
    /// startup and the picker, so neither repeats the other's work, and emoji
    /// added by a later snapshot are fetched too.
    #[cfg(feature = "discord")]
    emoji_prefetched: HashSet<String>,
    /// The profile frames were asked for, once a Discord account connected.
    #[cfg(feature = "discord")]
    frames_asked: bool,
    /// The connected account as its login was last kept to switch back to.
    #[cfg(feature = "discord")]
    remembered: Option<chat::SavedAccount>,
    /// The server icons fetched ahead, so each is fetched once.
    #[cfg(feature = "discord")]
    server_icons_prefetched: HashSet<String>,
    /// Names searched for in the selected room, lowercased.
    searched: HashSet<String>,
    /// Message Burst: where and when this account last sent a message.
    burst_from: Option<(String, std::time::Instant)>,
    /// Undo Send: the messages it holds.
    sendguard: sendguard_hold::Sendguard,
    /// Scheduled Messages: what keeps the account's queue this window's.
    scheduled_hold: scheduled::Hold,
    /// A conversation to open once it's listed, such as a DM just started.
    pending_open: Option<String>,
    /// The message to show in it then, by its room and item.
    pending_jump: Option<(String, String)>,
    /// The server an invite joined, and the invite's channel, which
    /// `pending_open` waits for: a channel this account can't see never
    /// lists, and the server opens instead.
    pending_join: Option<(String, String)>,
    /// The number of the last link the invite dialog asked for, and of the
    /// last report sent: an earlier one's answer isn't for the dialog open.
    invite_asks: u64,
    report_asks: u64,
    /// The server whose tag's card opened last: only its answer is kept.
    tag_asked: Option<String>,
    /// What Relationship Notifier compares each snapshot with.
    relationships: relationships::Watch,
    /// When Anti-Disconnect last joined again, in ms.
    rejoined_at: u64,
    /// When Auto Unmute last undid a server mute or deafen, in ms: while
    /// one stays, it's undone again every [`calls::RETRY_MS`].
    unmuted_at: u64,
    /// The voice channel, server mute and server deafen Auto Unmute last
    /// saw this account with, so it acts once on each change.
    unmute_seen: Option<(String, bool, bool)>,
    /// When Auto Voice Status set a channel's status lately, in ms: it stops
    /// after a few in a minute, as someone keeps changing it back.
    status_sets: Vec<u64>,
    /// The voice channel and status Auto Voice Status last saw, so it acts
    /// once on each change.
    status_seen: Option<(String, Option<Arc<str>>)>,
    /// The group DMs Anti Group Call left, so it leaves each once.
    groups_left: HashSet<String>,
    /// The call this account is in got connected: one that ends with an
    /// error after that was dropped, not one that failed to join.
    voice_was_connected: bool,
    /// Whether this account was muted, and deafened, by a command while its
    /// call connected: how that call then starts.
    silenced_joining: (bool, bool),
    /// The voice channel the person followed was last seen in.
    follow_seen: Option<String>,
    /// What the risky voice automations remember.
    voice_auto: voice_automations::VoiceAutoState,
    /// A thread to show beside the selected channel once it's listed.
    pending_aside: Option<String>,
    /// A thread just started, whose first message, its draft, goes once
    /// it shows beside its channel.
    first_message: Option<String>,
    /// The items in or near the thread beside's view, as last reported.
    aside_visible: Vec<String>,
    /// The thread beside's timeline as its pictures were last asked for.
    pictured_aside: Arc<Vec<Arc<ChatMessage>>>,
    /// [`AppState::list_changes`], the navigation and the selected room
    /// when the pictures of the rooms in scope were last asked for: those
    /// rooms are the same until one of them changes.
    pictured_rooms: Option<(u64, Navigation, Option<String>)>,
    /// The account whose Delete all DMs run left was looked for, since it
    /// connected.
    wipe_asked: Option<String>,
    /// How many Delete all DMs runs started, the last one's number.
    wipe_run: u64,
    /// A DM with a friend is starting, to open once it has.
    starting_dm: bool,
    /// Who [`Action::CallPerson`] asks to call, by id, once their DM opens:
    /// another DM opening first rings nobody.
    pending_call: Option<String>,
    /// What [`Action::MessageFromProfile`] sends once its DM opens.
    pending_message: Option<PendingMessage>,
    /// The composer text of the message being sent, which `Event::SendResult` clears
    /// once sent; the backend has it with its mentions in the network's form.
    sent_draft: Option<String>,
    /// The reply the composer held, which the message being sent answers:
    /// it leaves the composer as the message goes, as Discord's does, so
    /// the next one isn't a reply unless chosen again; `Event::SendResult`
    /// puts it back if the message couldn't be sent. None for a message
    /// sent beside the composer, which leaves the composer's be.
    sent_reply: Option<(String, Compose)>,
    /// Until when [`Action::SendHeld`] holds back the message it sends.
    send_hold: Option<std::time::SystemTime>,
    /// How many parts of it are still to be answered for: more than one
    /// when Split Long Messages sent it in parts, and the composer clears
    /// as the last is sent.
    sent_parts: usize,
    /// The files sent with it, which leave the composer once sent.
    sent_files: Vec<PathBuf>,
    /// The message being sent is a Silent Edit's, whose field closes once
    /// it's taken.
    silent_edit_sent: bool,
    /// The message [`Action::Jump`] or [`Action::JumpToUnread`] brings into
    /// view once the timeline has it.
    seeking: Option<Seeking>,
    /// The last one sought was let go of for the newest messages.
    seek_left: bool,
    /// Fast PFP: the picture a message's menu set as avatar or banner, by
    /// the file it's downloading to, and whether it came.
    fast_picture: Option<(chat::ProfilePicture, PathBuf, bool)>,
    /// The messages around one were asked for. Until they come, the
    /// selected room's timelines are of what showed before, and are left.
    focusing: bool,
    /// The conversation on screen as the backend's actor stopped, to open
    /// again on the one that starts: see [`Self::reopen_after_restart`].
    reopen: Option<String>,
    /// The last message read in the selected room when it was opened, while
    /// the first message after it is still to be found, and whether the
    /// messages around it were asked for.
    read_marker: Option<(String, bool)>,
    /// What shows is what was kept, with the newest page on its way, so the
    /// "New" divider isn't placed yet: see [`chat::Direction::Kept`].
    divider_waits: bool,
    /// The Discord channel or thread on screen that Mark Unread marked
    /// unread: it isn't read again until it's left, as in Discord's client.
    held_unread: Option<String>,
    /// [`AppState::seen`] is still to be checked against the selected room's
    /// timeline, once it comes.
    placing_seen: bool,
    /// Discord channels shown lately, newest last: their timeline and
    /// member list as they were left, shown again at once on going back
    /// while the backend sends them afresh.
    shown: Vec<Shown>,
}

/// A message to someone, held until their DM is open and ready to send.
struct PendingMessage {
    user: String,
    text: String,
    /// Their DM showed; the message is dropped if something else shows
    /// before it sends.
    shown: bool,
}

struct Seeking {
    item: String,
    /// Bring it in view as the first unread message, without highlighting it.
    unread: bool,
    /// Jump to Date: `item` stands for this Unix time, and the message
    /// shown is the first from it on, else the last.
    since: Option<u64>,
}

struct Shown {
    room: String,
    messages: Arc<Vec<Arc<ChatMessage>>>,
    members: Option<Result<Arc<Vec<ChatMember>>, &'static str>>,
}

/// Discord channels whose last view is kept, as many as the Discord side
/// keeps loaded.
const SHOWN: usize = discord::KEPT_CHANNELS;
/// How long after a call ended its threads and videos have gone, and the
/// memory they left goes back to the system.
const CALL_SETTLES: std::time::Duration = std::time::Duration::from_secs(5);
/// DM pictures downloaded for the list. An account can have hundreds of
/// DMs, and the ones further down keep their initials.
const LISTED_PICTURES: usize = 150;
/// Server icons and avatars kept beyond those on screen. One is 64 KB
/// decoded, and the window keeps a copy of each it shows. The rail, the DMs
/// listed, a member list and a timeline show a few hundred at most.
const KEPT_PICTURES: usize = 400;
/// The bytes of pictures that arrive before those off screen go, however few
/// they are: a card's banner or a Shop picture takes as much as ten avatars.
/// More than [`KEPT_PICTURES`] avatars take, so these go by their number.
const KEPT_PICTURE_BYTES: usize = 32 * 1024 * 1024;
/// The bytes of custom emoji's pictures from which those nothing shows go,
/// about 500 of them: scrolling through chats full of emoji kept each one
/// until an emoji picker closed.
const KEPT_EMOJI_BYTES: usize = 8 * 1024 * 1024;
/// Timeline rows either side of those on screen whose avatars stay when
/// pictures go.
const PICTURED_AROUND: usize = 30;

/// Where the messages on screen are in `timeline`: from the first to the
/// last of `visible`, the items the timeline said show; none before it said,
/// or once they've gone.
fn visible_range(
    timeline: &[Arc<ChatMessage>],
    visible: &[String],
) -> Option<std::ops::RangeInclusive<usize>> {
    let (first, last) = visible.first().zip(visible.last())?;
    let first = timeline.iter().position(|message| &message.item == first)?;
    let last = timeline.iter().position(|message| &message.item == last)?;
    (first <= last).then_some(first..=last)
}

/// Of a timeline, the rows on screen and those [`PICTURED_AROUND`] either
/// side; with none known on screen, all of it when `all_if_unknown`, else
/// none.
fn nearby_timeline<'a>(
    timeline: &'a [Arc<ChatMessage>],
    visible: &[String],
    all_if_unknown: bool,
) -> &'a [Arc<ChatMessage>] {
    match visible_range(timeline, visible) {
        Some(range) => {
            let start = range.start().saturating_sub(PICTURED_AROUND);
            &timeline[start..(range.end() + 1 + PICTURED_AROUND).min(timeline.len())]
        }
        None if all_if_unknown => timeline,
        None => &timeline[..0],
    }
}

/// The Discord server call `call` is connected to, as its server and
/// channel ids; see [`AppState::connected_server_call`].
fn server_call(call: &voice::State) -> Option<(String, String)> {
    call.room
        .as_deref()
        .filter(|_| call.phase == voice::Phase::Connected)
        .and_then(crate::discord::parse_room)
        .map(|(guild, channel)| (guild.to_owned(), channel.to_owned()))
}

/// The open server's banner, and its moving one, which top its channel list.
fn open_server_banners(state: &AppState) -> Vec<String> {
    let Navigation::Server(open) = &state.navigation else {
        return Vec::new();
    };
    state
        .servers
        .iter()
        .filter(|server| &server.id == open)
        .filter_map(|server| server.banner.as_deref())
        .flat_map(|banner| [Some(banner.to_owned()), chat::moving_banner(banner)])
        .flatten()
        .collect()
}

/// The server icons and avatars on screen: the rail, the first DMs listed,
/// the people in the listed voice channels, the call, `timeline` (with the
/// servers on its invites' cards) and the member list, profiles and people to start a DM with, with the server tags
/// and role icons by their names. Without `list_avatars`, it leaves out
/// those the UI's virtualized rows ask for; without `rooms`, the people in
/// the rooms in scope, which take going through every room.
fn pictures_on_screen<'a>(
    state: &'a AppState,
    timeline: &'a [Arc<ChatMessage>],
    list_avatars: bool,
    rooms: bool,
) -> impl Iterator<Item = &'a str> {
    let cosmetics = state.cosmetics;
    state
        .servers
        .iter()
        .filter(move |_| list_avatars)
        .filter_map(|server| server.icon.as_deref())
        .chain(state.account_avatar.as_deref())
        // Switch Accounts' list: each saved account's avatar, which nothing
        // else on screen may ask for.
        .chain(
            state
                .saved_accounts
                .iter()
                .filter_map(|saved| saved.avatar.as_deref()),
        )
        .chain(cosmetics.decoration(state.account_decoration.as_deref()))
        .chain(
            state
                .account_profile
                .iter()
                .filter_map(|profile| profile.banner.as_deref()),
        )
        .chain(
            state
                .account_nameplate
                .as_ref()
                .filter(|_| !state.hide_nameplates)
                .map(|plate| &*plate.picture),
        )
        .chain(
            list_avatars
                .then(|| state.scoped_rooms())
                .into_iter()
                .flatten()
                .flat_map(move |room| {
                    [
                        room.avatar.as_deref(),
                        cosmetics.decoration(room.decoration.as_deref()),
                        tag_badge(cosmetics, &room.tag),
                    ]
                    .into_iter()
                    .chain(
                        room.people
                            .iter()
                            .map(move |person| tag_badge(cosmetics, &person.tag)),
                    )
                })
                .flatten()
                .take(LISTED_PICTURES),
        )
        .chain(
            state
                .selected_room()
                .and_then(|room| room.avatar.as_deref()),
        )
        // The other DMs' nameplates are the rows' in view, which the window
        // names.
        .chain(
            state
                .selected_room()
                .filter(|_| !state.hide_nameplates)
                .and_then(|room| room.nameplate.as_ref())
                .map(|plate| &*plate.picture),
        )
        .chain(
            state
                .friend_requests
                .iter()
                .filter(move |_| list_avatars)
                .filter(|_| state.navigation == Navigation::DirectMessages)
                .filter_map(|request| request.avatar.as_deref()),
        )
        .chain(
            state
                .friends
                .iter()
                .filter(move |_| list_avatars)
                .filter(|_| state.dm_screen == Some(DmScreen::Friends))
                .flat_map(move |friend| {
                    [
                        friend.avatar.as_deref(),
                        cosmetics.decoration(friend.decoration.as_deref()),
                    ]
                })
                .flatten(),
        )
        // The friends Select Friends lists, and who calls: both show
        // whatever else is on screen.
        .chain(
            state
                .add_people
                .iter()
                .flat_map(move |_| state.friends.iter())
                .filter_map(|friend| friend.avatar.as_deref()),
        )
        .chain(
            state
                .rooms
                .iter()
                .filter(|room| room.incoming)
                .filter_map(|room| room.avatar.as_deref()),
        )
        // The server dialogs': the people Invite lists, the server Join a
        // Server would join, Explore servers' icons and a joining server's
        // question emoji. Without them the pictures they show would go as
        // others came, and be asked for again: they'd blink.
        .chain(state.invite.iter().flat_map(|invite| {
            invite
                .people
                .iter()
                .filter_map(|person| person.avatar.as_deref())
        }))
        .chain(
            state
                .join
                .iter()
                .filter_map(|join| join.preview.as_ref()?.icon.as_deref()),
        )
        .chain(state.explore.iter().flat_map(|explore| {
            explore
                .servers
                .iter()
                .filter_map(|server| server.icon.as_deref())
        }))
        .chain(state.quests.pictures())
        // The Shop's cards in view and a screen away, and what they play:
        // without them they'd go as others came, be asked for again and
        // blink.
        .chain(state.shop.pictures(state.shop_shown()))
        .chain(
            state
                .membership
                .iter()
                .filter_map(|dialog| dialog.gate.as_ref())
                .flat_map(|gate| &gate.questions)
                .flat_map(|question| &question.options)
                .filter_map(|option| option.emoji_picture.as_deref()),
        )
        .chain(state.server_settings.iter().flat_map(|settings| {
            let (first, second) = match &settings.page {
                Some(server_settings::Page::Profile(page)) => (page.original.icon.as_deref(), None),
                Some(server_settings::Page::ServerTag(page)) => {
                    (page.original.badge_url.as_deref(), None)
                }
                Some(server_settings::Page::BoostPerks(page)) => (
                    page.original.banner.as_deref(),
                    page.original.splash.as_deref(),
                ),
                Some(
                    server_settings::Page::Engagement(_)
                    | server_settings::Page::Emoji(_)
                    | server_settings::Page::Stickers(_)
                    | server_settings::Page::Members(_)
                    | server_settings::Page::Roles(_)
                    | server_settings::Page::Invites(_)
                    | server_settings::Page::Access(_)
                    | server_settings::Page::Safety(_)
                    | server_settings::Page::AutoMod(_)
                    | server_settings::Page::AuditLog(_)
                    | server_settings::Page::Webhooks(_)
                    | server_settings::Page::Soundboard(_)
                    | server_settings::Page::Applications(_)
                    | server_settings::Page::Community(_)
                    | server_settings::Page::WelcomeScreen(_)
                    | server_settings::Page::Onboarding(_)
                    | server_settings::Page::Template(_)
                    | server_settings::Page::Official(_)
                    | server_settings::Page::Insights(_)
                    | server_settings::Page::Bans(_),
                )
                | None => (None, None),
            };
            // The page of Bans shown.
            let banned = match &settings.page {
                Some(server_settings::Page::Bans(page)) => page.on_page(),
                _ => vec![],
            }
            .into_iter()
            .map(|ban| ban.user.avatar.as_str());
            // The page of Members shown, and Invites' inviters.
            let listed = match &settings.page {
                Some(server_settings::Page::Members(page)) => page.on_page(),
                _ => &[],
            }
            .iter()
            .map(|member| member.person.avatar.as_str());
            let inviters = match &settings.page {
                Some(server_settings::Page::Invites(page)) => page.invites.as_slice(),
                _ => &[],
            }
            .iter()
            .filter_map(|invite| invite.inviter.as_ref())
            .map(|inviter| inviter.avatar.as_str());
            // Audit Log's moderators, beside its rows and in its user
            // filter.
            let logged = match &settings.page {
                Some(server_settings::Page::AuditLog(page)) => Some(page),
                _ => None,
            };
            let moderators = logged
                .into_iter()
                .flat_map(|page| page.actors.iter().map(|(_, user)| user.avatar.as_str()))
                .filter(|avatar| !avatar.is_empty());
            // Emoji and their uploaders; stickers and theirs.
            let emojis = match &settings.page {
                Some(server_settings::Page::Emoji(page)) => page.emojis.as_slice(),
                _ => &[],
            }
            .iter()
            .flat_map(|emoji| {
                let uploader = emoji.user.as_ref().map(|user| user.avatar.as_str());
                [Some(emoji.picture.as_str()), uploader]
            })
            .flatten()
            .filter(|url| !url.is_empty());
            let stickers = match &settings.page {
                Some(server_settings::Page::Stickers(page)) => page.stickers.as_slice(),
                _ => &[],
            }
            .iter()
            .flat_map(|sticker| {
                let uploader = sticker.user.as_ref().map(|user| user.avatar.as_str());
                [sticker.picture.as_deref(), uploader]
            })
            .flatten()
            .filter(|url| !url.is_empty());
            // Roles' icons, the open role's members and Add Members' finds.
            let roles = match &settings.page {
                Some(server_settings::Page::Roles(page)) => Some(page),
                _ => None,
            };
            let icons = roles
                .into_iter()
                .flat_map(|page| page.original.roles.iter())
                .filter_map(|role| role.icon.as_deref());
            let members = roles
                .into_iter()
                .flat_map(|page| page.shown_members())
                .map(|member| member.avatar.as_str());
            let found = roles
                .into_iter()
                .flat_map(|page| page.adding.iter())
                .flat_map(|adding| adding.found.iter().chain(&adding.chosen))
                .map(|member| member.avatar.as_str());
            first
                .into_iter()
                .chain(second)
                .chain(icons)
                .chain(emojis)
                .chain(stickers)
                .chain(members)
                .chain(found)
                .chain(banned)
                .chain(listed)
                .chain(inviters)
                .chain(moderators)
        }))
        .chain(state.profile_editor.iter().flat_map(|editor| {
            // The profile's pictures and its fallback's, which show where
            // the profile's are reset.
            editor.profile.iter().flat_map(|profile| {
                [
                    &profile.avatar,
                    &profile.banner,
                    &profile.fallback.avatar,
                    &profile.fallback.banner,
                ]
                .into_iter()
                .filter_map(Option::as_deref)
            })
        }))
        .chain(
            state
                .profile
                .iter()
                .chain(&state.panel_profile)
                .flat_map(move |view| {
                    let profile = &view.profile;
                    let effect = cosmetics.effect(profile.effect.as_deref()).and_then(|sku| {
                        state
                            .profile_effects
                            .iter()
                            .find(|effect| effect.sku == sku)
                    });
                    [&profile.avatar, &profile.banner]
                        .into_iter()
                        .chain(
                            profile
                                .servers
                                .iter()
                                .flat_map(|server| [&server.icon, &server.banner]),
                        )
                        .chain(profile.friends.iter().map(|friend| &friend.avatar))
                        .filter_map(Option::as_deref)
                        .chain(cosmetics.decoration(profile.decoration.as_deref()))
                        .chain(tag_badge(cosmetics, &profile.tag))
                        .chain(
                            cosmetics
                                .frame(Some(&profile.frame))
                                .into_iter()
                                .flat_map(|frame| frame.iter().map(|layer| layer.src.as_str())),
                        )
                        .chain(profile.bio_emoji.iter().map(|emoji| emoji.picture.as_str()))
                        // Its layers are asked for when it first plays.
                        .chain(effect.into_iter().flat_map(move |effect| {
                            effect.still.as_deref().into_iter().chain(
                                effect
                                    .layers
                                    .iter()
                                    .filter(move |_| list_avatars)
                                    .map(|layer| layer.src.as_str()),
                            )
                        }))
                        .chain(profile.badges.iter().flat_map(|badge| {
                            std::iter::once(badge.icon.as_str())
                                .chain(badge.level.iter().map(|level| level.picture.as_str()))
                        }))
                }),
        )
        .chain(
            rooms
                .then(|| state.scoped_rooms())
                .into_iter()
                .flatten()
                .flat_map(|room| &room.people)
                .filter_map(|person| person.avatar.as_deref()),
        )
        .chain(
            state
                .voice
                .participants
                .iter()
                .filter_map(|person| person.avatar.as_deref()),
        )
        .chain(
            timeline
                .iter()
                .filter(move |_| list_avatars)
                .flat_map(move |message| {
                    let reply = message
                        .reply
                        .as_ref()
                        .and_then(|reply| reply.avatar.as_deref());
                    let used = message
                        .used
                        .as_ref()
                        .and_then(|used| used.avatar.as_deref());
                    message
                        .avatar
                        .as_deref()
                        .into_iter()
                        .chain(cosmetics.decoration(message.decoration.as_deref()))
                        .chain(reply)
                        .chain(used)
                        .chain(tag_badge(cosmetics, &message.tag))
                })
                .chain(
                    timeline.iter().flat_map(|message| {
                        message.all_emoji().map(|emoji| emoji.picture.as_str())
                    }),
                )
                // The servers' icons on the cards of the invites linked to.
                .chain(
                    timeline
                        .iter()
                        .filter(|message| message.notice.is_none())
                        .flat_map(|message| discord::invite_codes(&message.body))
                        .filter_map(move |code| match state.invite_cards.get(&code)? {
                            InviteCard::Found(preview) | InviteCard::Full(preview) => {
                                preview.icon.as_deref()
                            }
                            InviteCard::Loading | InviteCard::Invalid => None,
                        }),
                )
                // The games' tiles on the cards of the quests linked to.
                .chain(
                    timeline
                        .iter()
                        .filter(|message| message.notice.is_none())
                        .flat_map(|message| discord::quest_links(&message.body))
                        .filter_map(move |quest| state.linked_quest(&quest)?.tile.as_deref()),
                ),
        )
        .chain(
            state
                .members
                .iter()
                .filter(move |_| list_avatars)
                .flatten()
                .flat_map(|members| members.iter())
                .chain(&state.found_members)
                .chain(
                    state
                        .role
                        .iter()
                        .filter(move |_| list_avatars)
                        .flat_map(|role| role.members.iter().flatten()),
                )
                .flat_map(move |member| {
                    [
                        member.avatar.as_deref(),
                        cosmetics.decoration(member.decoration.as_deref()),
                        member
                            .nameplate
                            .as_ref()
                            .filter(|_| !state.hide_nameplates)
                            .map(|plate| &*plate.picture),
                        member.group_icon.as_deref(),
                        member.role_icon.as_deref(),
                        tag_badge(cosmetics, &member.tag),
                    ]
                    .into_iter()
                    .flatten()
                }),
        )
        .chain(
            state
                .new_dm
                .iter()
                .flat_map(|new_dm| new_dm.chosen.iter().chain(new_dm.people()))
                .filter_map(|person| person.avatar.as_deref()),
        )
}

/// The address of the picture of a server tag's badge.
fn tag_badge(cosmetics: Cosmetics, tag: &Option<chat::ServerTag>) -> Option<&str> {
    cosmetics.tag(tag.as_ref())?.badge.as_deref()
}

/// Discord's CDN keeps custom emoji under /emojis/.
fn is_custom_emoji(url: &str) -> bool {
    url.contains("/emojis/")
}

/// A closed channel's recent message metadata, ready to show on reopening.
/// Preview ownership stays in the backend's shared byte-bounded cache.
/// Rows without previews stay shared with the timeline.
fn shelved(messages: &[Arc<ChatMessage>]) -> Vec<Arc<ChatMessage>> {
    let mut kept = messages[messages.len().saturating_sub(discord::KEPT_MESSAGES)..].to_vec();
    for message in &mut kept {
        if message
            .attachments
            .iter()
            .any(|file| file.preview.is_some())
        {
            for attachment in &mut Arc::make_mut(message).attachments {
                attachment.preview = None;
            }
        }
    }
    kept
}

/// Leaves the views of all but the channels closed last with their newest
/// [`discord::AGED_MESSAGES`], as many as the Discord side keeps of them.
fn age(shown: &mut [Shown]) {
    let aged = shown.len().saturating_sub(discord::FULL_CHANNELS);
    for view in &mut shown[..aged] {
        let over = view.messages.len().saturating_sub(discord::AGED_MESSAGES);
        if over > 0 {
            view.messages = Arc::new(view.messages[over..].to_vec());
        }
    }
}

/// The still a moving avatar, icon, decoration or nameplate plays over,
/// by its address: the moving one stays while that does, rather than
/// stopping to be fetched again.
fn still_of(url: &str) -> Option<String> {
    if let Some(base) = url.strip_suffix("/animated") {
        return url
            .contains("/collectibles-shop/")
            .then(|| format!("{base}/static"));
    }
    url.contains("&animated=true")
        .then(|| url.replace("&animated=true", ""))
}

impl Application {
    /// What the window's side of the core holds, for DevTools' memory table
    /// ([`crate::held`]): cheap enough for the window's thread, as it reads
    /// no text of a message.
    pub fn held(&self) -> Vec<crate::held::Row> {
        use crate::held::{Row, text};
        let (mut stills, mut moving, mut emoji) = ((0, 0), (0, 0), (0, 0));
        // Files of moving pictures that aren't on the disk.
        let mut files = (0, 0);
        for (url, picture) in &self.state.pictures {
            let pixels = picture.rgba.len();
            let kind = if is_custom_emoji(url) {
                &mut emoji
            } else if picture.animation.is_some() {
                &mut moving
            } else {
                &mut stills
            };
            kind.0 += pixels as u64;
            kind.1 += 1;
            let file = picture.bytes() - pixels;
            if file > 0 {
                files.0 += file as u64;
                files.1 += 1;
            }
        }
        let viewed: Vec<usize> = self
            .state
            .viewer
            .iter()
            .flat_map(|viewer| viewer.pictures.values())
            .filter_map(|picture| match picture {
                Some(Ok(picture)) => Some(picture.rgba.len()),
                _ => None,
            })
            .collect();
        let rooms: u64 = self
            .state
            .rooms
            .iter()
            .map(|room| size_of::<ChatRoom>() as u64 + text(&room.id) + text(&room.name))
            .sum();
        // Each list once: the open room's is among those kept too.
        let mut lists = HashSet::new();
        let (mut members, mut people) = (0, 0);
        for list in std::iter::once(&self.state.members)
            .chain(self.shown.iter().map(|shown| &shown.members))
        {
            if let Some(Ok(list)) = list
                && lists.insert(Arc::as_ptr(list))
            {
                people += list.len();
                members += list
                    .iter()
                    .map(|member| {
                        size_of::<ChatMember>() as u64 + text(&member.id) + text(&member.name)
                    })
                    .sum::<u64>();
            }
        }
        vec![
            Row::new("Pictures", "Avatars and icons", stills.0, stills.1).part(),
            Row::new("Pictures", "Moving pictures' stills", moving.0, moving.1).part(),
            Row::new("Pictures", "Custom emoji", emoji.0, emoji.1).part(),
            Row::new(
                "Pictures",
                "Picture viewer",
                viewed.iter().sum::<usize>() as u64,
                viewed.len(),
            )
            .part(),
            Row::new("Pictures", "Moving pictures' files", files.0, files.1),
            Row::new(
                "Chat",
                "Conversations listed",
                rooms,
                self.state.rooms.len(),
            ),
            Row::new("Chat", "Members listed", members, people),
        ]
    }

    /// The timelines kept, the open one's among them, shared: what they take
    /// ([`crate::held::messages`]) is worked out off the window's thread.
    pub fn timelines_kept(&self) -> Vec<Arc<Vec<Arc<ChatMessage>>>> {
        std::iter::once(&self.state.messages)
            .chain(self.state.aside.iter().map(|aside| &aside.messages))
            .chain(self.shown.iter().map(|shown| &shown.messages))
            .cloned()
            .collect()
    }

    /// Whether the picture at `url` was asked for and hasn't been let go
    /// of: a UI asks only for what this says no to, and what came and went
    /// since is asked for again as it shows.
    pub fn picture_requested(&self, url: &str) -> bool {
        self.requested_pictures.contains(url)
    }

    /// Whether, with `coming` more, the pictures kept are so many that those
    /// off screen go: a window then says first what it shows
    /// ([`Self::window_shows`]).
    pub fn pictures_crowded(&self, coming: usize) -> bool {
        self.state.pictures.len() - self.emoji_pictures + coming
            > KEPT_PICTURES.max(2 * self.pictures_kept)
            // Said a little ahead, as how large the coming ones are isn't
            // known.
            || self.picture_bytes > KEPT_PICTURE_BYTES / 4 * 3
    }

    /// Whether the custom emoji's pictures take so much that those nothing
    /// shows should go, as they do when the emoji picker closes
    /// ([`Action::KeepEmojiPictures`]). While one is open it says itself
    /// which stay.
    pub fn emoji_crowded(&self) -> bool {
        self.emoji_bytes > KEPT_EMOJI_BYTES.max(2 * self.emoji_bytes_kept)
    }

    /// The window shows `pictures`, whatever the state says of them: its
    /// dialogs, pickers and pages know theirs best. Let go of while on
    /// screen, a picture was asked for again: it blinked, and a moving one
    /// started over.
    pub fn window_shows(&mut self, pictures: Vec<String>) {
        self.window_pictures = pictures.into_iter().collect();
    }

    /// The window went out of sight, to the tray or minimized, showing
    /// `pictures`: those off screen go now, rather than wait there for as
    /// long as no others come. What it showed stays, so it comes back whole.
    pub fn window_went(&mut self, pictures: Vec<String>) {
        self.window_shows(pictures);
        let before = self.state.pictures.len();
        self.let_go_off_screen();
        if self.state.pictures.len() != before {
            self.state.picture_changes += 1;
        }
    }

    /// Whether a message jumped to is still on its way into view.
    pub fn seeks(&self) -> bool {
        self.seeking.is_some()
    }

    /// Whether the last message jumped to was let go of on its way, for the
    /// newest messages: by [`Action::JumpToPresent`] or a message sent.
    pub fn seek_left(&self) -> bool {
        self.seek_left
    }

    pub fn dispatch(&mut self, action: Action) -> Vec<Effect> {
        // A keystroke in the composer shows no picture that wasn't on screen.
        let composing = matches!(
            action,
            Action::SetDraft(_) | Action::SetEditText(_) | Action::MentionQuery(_)
        );
        let mut effects = self.dispatch_action(action);
        effects.extend(self.send_pending_message());
        effects.extend(self.show_panel_profile());
        if !composing {
            effects.extend(self.request_pictures());
            effects.extend(self.request_link_cards());
        }
        self.note_own_removals(&effects);
        self.sendguard_keep(&mut effects);
        effects
    }

    pub fn apply(&mut self, event: Event) -> Vec<Effect> {
        let mut effects = self.apply_event(event);
        self.sendguard_keep(&mut effects);
        // A server just made opens once it lists.
        effects.extend(self.open_made_server());
        // A DM just started, or a thread asked for, opens once the lists
        // have it.
        if let Some(room) = self
            .pending_open
            .take_if(|room| self.state.rooms.iter().any(|listed| &listed.id == room))
        {
            let jump = self.pending_jump.take().filter(|(to, _)| *to == room);
            effects.extend(self.dispatch(match jump {
                Some((room, item)) => Action::JumpInRoom { room, item },
                None => Action::Open(room.clone()),
            }));
            let calls = self
                .pending_call
                .as_deref()
                .is_some_and(|user| self.state.dm_with(user).is_some_and(|dm| dm.id == room));
            if calls {
                self.pending_call = None;
                effects.extend(self.dispatch(Action::RequestJoinVoice(room)));
            }
        }
        if let Some((server, room)) = self.pending_join.take_if(|(server, _)| {
            self.state
                .servers
                .iter()
                .any(|listed| listed.id == *server && !listed.unavailable)
        }) && self
            .pending_open
            .take_if(|pending| *pending == room)
            .is_some()
        {
            effects.extend(self.dispatch(Action::Navigate(Navigation::Server(server))));
        }
        if let Some(room) = self
            .pending_aside
            .take_if(|room| self.state.rooms.iter().any(|listed| &listed.id == room))
        {
            effects.extend(self.dispatch(Action::OpenAside(room)));
        }
        effects.extend(self.send_pending_message());
        effects.extend(self.show_panel_profile());
        effects.extend(self.refresh_profiles(profiles::REFRESH_AFTER));
        effects.extend(self.request_pictures());
        effects.extend(self.request_link_cards());
        effects.extend(self.ask_call_profiles());
        self.note_own_removals(&effects);
        effects
    }

    /// Lets a profile effect's, frame's or moving banner's pictures go with
    /// its card, rather than with the next trim: each is about the size of
    /// the card, as much as a few hundred avatars.
    fn let_go_of_effect_pictures(&mut self) {
        if self.effect_pictures.is_empty() {
            return;
        }
        let state = &self.state;
        let views = || state.profile.iter().chain(&state.panel_profile);
        let mut shown: Vec<&str> = views()
            .filter_map(|view| view.profile.effect.as_deref())
            .filter_map(|sku| {
                state
                    .profile_effects
                    .iter()
                    .find(|effect| effect.sku == sku)
            })
            .flat_map(|effect| effect.pictures())
            .collect();
        shown.extend(
            views().flat_map(|view| view.profile.frame.iter().map(|layer| layer.src.as_str())),
        );
        let mut banners: Vec<String> = views()
            .filter_map(|view| view.profile.banner.as_deref())
            .filter_map(chat::moving_banner)
            .collect();
        // The account's own card, in its popover, plays its effect and
        // shows its frame and moving banner.
        let account = state.account_profile.as_deref();
        shown.extend(
            account
                .and_then(|profile| profile.effect.as_deref())
                .and_then(|sku| {
                    state
                        .profile_effects
                        .iter()
                        .find(|effect| effect.sku == sku)
                })
                .into_iter()
                .flat_map(|effect| effect.pictures()),
        );
        shown.extend(
            account
                .into_iter()
                .flat_map(|profile| profile.frame.iter().map(|layer| layer.src.as_str())),
        );
        banners.extend(
            account
                .and_then(|profile| profile.banner.as_deref())
                .and_then(chat::moving_banner),
        );
        // The profile editor's preview, and its tile, wear the profile's
        // frame and effect, and show its moving banner: a server's own, or
        // the main profile's.
        let own = state
            .profile_editor
            .as_ref()
            .and_then(|editor| editor.profile.as_ref());
        banners.extend(
            own.and_then(|own| own.banner.as_deref())
                .and_then(chat::moving_banner),
        );
        let editing = own.map(|own| &own.fallback);
        shown.extend(
            editing
                .and_then(|profile| profile.effect.as_deref())
                .and_then(|sku| {
                    state
                        .profile_effects
                        .iter()
                        .find(|effect| effect.sku == sku)
                })
                .into_iter()
                .flat_map(|effect| effect.pictures()),
        );
        shown.extend(
            editing
                .into_iter()
                .flat_map(|profile| profile.frame.iter().map(|layer| layer.src.as_str())),
        );
        banners.extend(
            editing
                .and_then(|profile| profile.banner.as_deref())
                .and_then(chat::moving_banner),
        );
        // The effect chosen for the editor's preview plays there.
        shown.extend(
            state
                .profile_editor
                .as_ref()
                .and_then(|editor| match &editor.chosen {
                    Some((crate::chat::CollectibleKind::Effect, Some(sku))) => Some(sku),
                    _ => None,
                })
                .and_then(|sku| {
                    state
                        .profile_effects
                        .iter()
                        .find(|effect| &effect.sku == sku)
                })
                .into_iter()
                .flat_map(|effect| effect.pictures()),
        );
        // The editor's choice of collectibles draws its frames whole: those
        // it asked for stay while it's loaded.
        if let Some(crate::chat::Wardrobe::Loaded { owned, shop }) =
            state.profile_editor.as_ref().map(|editor| &editor.wardrobe)
        {
            shown.extend(owned.iter().chain(shop).flat_map(|item| {
                let still = item.effect.iter().filter_map(|it| it.still.as_deref());
                item.frame
                    .iter()
                    .map(|layer| layer.src.as_str())
                    .chain(still)
            }));
        }
        // A profile frame's picture on the Shop's card is one of its layers.
        shown.extend(state.shop.pictures(state.shop_shown()));
        // The open server's moving banner tops its channel list, not a card:
        // let go of, it was asked for again at once, and downloaded again,
        // every few seconds.
        banners.extend(open_server_banners(state));
        let (kept, gone): (Vec<String>, Vec<String>) = std::mem::take(&mut self.effect_pictures)
            .into_iter()
            .partition(|url| shown.contains(&url.as_str()) || banners.contains(url));
        self.effect_pictures = kept;
        for url in &gone {
            self.state.pictures.remove(url);
            self.requested_pictures.remove(url);
        }
        if !gone.is_empty() {
            self.state.picture_changes += 1;
        }
    }

    /// Lets go of the Shop's pictures, but those shown elsewhere, as soon as
    /// the Shop and its dialogs close, rather than with the next trim: a
    /// catalog holds hundreds, and each may have been scrolled past.
    fn let_go_of_shop_pictures(&mut self) {
        let shown = self.state.shop_shown();
        let was = std::mem::replace(&mut self.shop_pictured, shown);
        if shown || !was {
            return;
        }
        let gone = self.state.shop.every_picture().collect();
        self.let_go_unless_shown(gone);
    }

    /// Lets go of the pictures at `urls` now, but those on screen.
    fn let_go_unless_shown(&mut self, urls: Vec<String>) {
        if urls.is_empty() {
            return;
        }
        let timeline = nearby_timeline(&self.state.messages, &self.visible_messages, false);
        let elsewhere: HashSet<&str> = pictures_on_screen(&self.state, timeline, true, true)
            .chain(self.effect_pictures.iter().map(String::as_str))
            .collect();
        let gone: Vec<String> = urls
            .into_iter()
            .filter(|url| !elsewhere.contains(url.as_str()))
            .collect();
        let mut went = false;
        for url in &gone {
            went |= self.state.pictures.remove(url).is_some();
            self.requested_pictures.remove(url);
        }
        if went {
            self.state.picture_changes += 1;
        }
    }

    /// The pictures asked for that never came are asked for again: one asked
    /// of a backend that was ending, or before Discord was linked, was lost,
    /// and the account's own avatar stayed missing after a switch.
    pub(super) fn ask_pictures_again(&mut self) {
        let pictures = &self.state.pictures;
        self.requested_pictures
            .retain(|url| pictures.contains_key(url));
        self.pictured_timeline = Arc::default();
        self.pictured_aside = Arc::default();
        self.pictured_rooms = None;
    }

    /// Asks for the server icons and avatars on screen that weren't asked
    /// for before; see [`pictures_on_screen`]. The timeline, which can hold
    /// thousands of messages, and the rooms in scope, which can be thousands
    /// of channels, are gone through only when they changed: this runs on
    /// every event.
    fn request_pictures(&mut self) -> Option<Effect> {
        self.let_go_of_effect_pictures();
        self.let_go_of_shop_pictures();
        let state = &self.state;
        let rooms_changed =
            !self
                .pictured_rooms
                .as_ref()
                .is_some_and(|(changes, navigation, selected)| {
                    *changes == state.list_changes
                        && *navigation == state.navigation
                        && *selected == state.selected
                });
        let timeline = if Arc::ptr_eq(&self.pictured_timeline, &state.messages) {
            &[][..]
        } else {
            visible_range(&state.messages, &self.visible_messages)
                .map_or(&[][..], |range| &state.messages[range])
        };
        let mut wanted = Vec::new();
        // Each asked for once, and no longer let go of.
        let (requested, let_go_emoji) = (&mut self.requested_pictures, &mut self.let_go_emoji);
        let mut ask = |url: &str| {
            if !requested.contains(url) {
                requested.insert(url.to_owned());
                let_go_emoji.remove(url);
                wanted.push(url.to_owned());
            }
        };
        // Virtualized UI rows request their own avatars; this covers profiles,
        // calls and the custom emoji in nearby messages.
        pictures_on_screen(state, timeline, false, rooms_changed).for_each(&mut ask);
        self.pictured_timeline = self.state.messages.clone();
        if rooms_changed {
            self.pictured_rooms = Some((
                self.state.list_changes,
                self.state.navigation.clone(),
                self.state.selected.clone(),
            ));
        }
        // The thread beside is short, and shows its custom emoji whole.
        if let Some(aside) = &self.state.aside
            && !Arc::ptr_eq(&self.pictured_aside, &aside.messages)
        {
            pictures_on_screen(state, &aside.messages, false, false).for_each(&mut ask);
            self.pictured_aside = aside.messages.clone();
        }
        (!wanted.is_empty()).then_some(Effect::Backend(Command::Discord(DiscordCommand::Pictures(
            wanted,
        ))))
    }

    /// Lets go of the custom emoji pictures in memory, but those the messages
    /// on screen and a short scroll away show, the thread beside and the
    /// topic: the picker that asked for the rest closed, the disk cache keeps
    /// them all, and its next look reads them from there. So an account's
    /// emoji cost memory only while they are looked at. The pictures asked for
    /// are forgotten with them, so a look asks again rather than showing
    /// nothing. One is 16 KB decoded.
    fn unload_emoji_pictures(&mut self) -> Vec<Effect> {
        let (went, called_off) = self.unload_emoji_pictures_but(&HashSet::new());
        if went {
            self.state.picture_changes += 1;
        }
        Self::call_off_pictures(called_off)
    }

    /// The custom emoji pictures the open picker holds that aren't among
    /// `keep`, the ones near what it shows, nor shown elsewhere, let go of
    /// as it scrolls: an account's emoji cost memory only as far as the picker
    /// asks for ahead, however far it scrolled. Nothing on screen changes, so
    /// nothing is laid out again.
    fn keep_emoji_pictures(&mut self, keep: Vec<String>) -> Vec<Effect> {
        let keep: HashSet<String> = keep.into_iter().collect();
        let (_, called_off) = self.unload_emoji_pictures_but(&keep);
        Self::call_off_pictures(called_off)
    }

    /// Fetches custom emoji pictures to disk once per URL this session, at
    /// startup and when the picker opens. The fetcher leaves out those the
    /// disk already has, which it asks off the window's thread; a partially
    /// populated cache must not prevent the rest of the account's emoji from
    /// being fetched.
    #[cfg_attr(
        not(feature = "discord"),
        allow(
            clippy::needless_pass_by_ref_mut,
            reason = "builds with Discord change it"
        )
    )]
    fn cache_emoji_pictures(&mut self) -> Vec<Effect> {
        #[cfg(feature = "discord")]
        {
            let urls: Vec<String> = self
                .likely_emoji_pictures()
                .into_iter()
                .filter(|url| !url.is_empty() && self.emoji_prefetched.insert(url.clone()))
                .collect();
            if !urls.is_empty() {
                tracing::info!(pictures = urls.len(), "prefetching custom emoji pictures");
                return vec![Effect::Backend(Command::Discord(
                    DiscordCommand::PrefetchPictures(urls),
                ))];
            }
        }
        Vec::new()
    }

    /// Logs how long the channel being opened took to show messages, the
    /// first timeline (often the disk's) and the next (Discord's).
    fn time_opening(&mut self, room: &str, messages: usize) {
        self.time_switching(messages);
        #[cfg(feature = "discord")]
        if messages > 0 {
            backcord_discord::startup::chat_shown();
        }
        let Some(opening) = self.opening.as_mut().filter(|opening| opening.room == room) else {
            return;
        };
        opening.came += 1;
        let ms = opening.asked.elapsed().as_millis() as u64;
        let came = opening.came;
        crate::tool_track::fetched(room, ms, came);
        tracing::debug!(
            room,
            ms,
            messages,
            timeline = came,
            "a channel's messages came"
        );
        if came >= 2 {
            self.opening = None;
        }
    }

    /// The custom emoji pictures likely to show soon: the account's
    /// favourites and those it uses most, and the open server's own. Every
    /// server's at once came to thousands, more than the picture cache
    /// holds, so they pushed out the avatars and icons the window shows,
    /// which then downloaded again; the rest come as a picker or a message
    /// shows them.
    #[cfg(feature = "discord")]
    fn likely_emoji_pictures(&self) -> Vec<String> {
        /// Of those used most, how many are fetched ahead.
        const MOST_USED: usize = 64;
        let lists = &self.state.discord_emojis;
        let ids: HashSet<&str> = lists
            .favorites
            .iter()
            .chain(lists.frequent.iter().take(MOST_USED))
            .chain(lists.reactions.iter().take(MOST_USED))
            .map(|key| key.rsplit_once(':').map_or(key.as_str(), |(_, id)| id))
            .filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
            .collect();
        let mut urls: Vec<String> = self
            .emoji_by_id(&ids)
            .into_iter()
            .map(|emoji| emoji.picture)
            .collect();
        let here = self
            .state
            .selected
            .as_deref()
            .and_then(discord::parse_room)
            .map(|(guild, _)| guild);
        if let Some(server) = self
            .discord
            .as_ref()
            .zip(here)
            .and_then(|(snapshot, here)| snapshot.servers.iter().find(|server| server.id == here))
        {
            urls.extend(
                server
                    .emojis
                    .iter()
                    .filter(|emoji| emoji.available)
                    .map(|emoji| {
                        backcord_discord::ready::custom_emoji(
                            &emoji.id,
                            emoji.animated,
                            chat::EMOJI_PICTURE_SIZE,
                        )
                    }),
            );
        }
        urls
    }

    /// Lets go of the custom emoji pictures but `keep` and those shown
    /// elsewhere; see [`Application::unload_emoji_pictures`]. Says whether
    /// any went, and gives the ones asked for that hadn't come.
    fn unload_emoji_pictures_but(&mut self, keep: &HashSet<String>) -> (bool, Vec<String>) {
        let timeline = nearby_timeline(&self.state.messages, &self.visible_messages, true);
        let aside = self
            .state
            .aside
            .as_ref()
            .map_or(&[][..], |aside| aside.messages.as_slice());
        // The reactions a message's hover bar and menu offer, which draw
        // their pictures too.
        let frequent = self.frequent_reactions(4);
        let frequent: Vec<String> = self
            .emoji_by_id(
                &frequent
                    .iter()
                    .filter_map(|key| key.rsplit_once(':').map(|(_, id)| id))
                    .collect(),
            )
            .into_iter()
            .map(|emoji| emoji.picture)
            .collect();
        let shown: HashSet<&str> = timeline
            .iter()
            .chain(aside)
            .flat_map(|message| message.all_emoji())
            .chain(self.state.topic.iter().flat_map(|topic| &topic.emoji))
            .map(|emoji| emoji.picture.as_str())
            .chain(frequent.iter().map(String::as_str))
            .collect();
        let kept = |url: &String| {
            !is_custom_emoji(url) || shown.contains(url.as_str()) || keep.contains(url)
        };
        let before = self.state.pictures.len();
        self.state.pictures.retain(|url, _| kept(url));
        // Those asked for and not come are called off, and not kept if they
        // come all the same: nothing will show them.
        let pictures = &self.state.pictures;
        let called_off: Vec<String> = self
            .requested_pictures
            .iter()
            .filter(|url| !kept(url) && !pictures.contains_key(*url))
            .cloned()
            .collect();
        self.requested_pictures.retain(|url| kept(url));
        self.let_go_emoji.extend(called_off.iter().cloned());
        self.emoji_pictures = self
            .state
            .pictures
            .keys()
            .filter(|url| is_custom_emoji(url))
            .count();
        self.emoji_bytes = self
            .state
            .pictures
            .iter()
            .filter(|(url, _)| is_custom_emoji(url))
            .map(|(_, picture)| picture.bytes())
            .sum();
        self.emoji_bytes_kept = self.emoji_bytes;
        (self.state.pictures.len() != before, called_off)
    }

    /// Calls off the downloads of `urls`, which nothing will show.
    fn call_off_pictures(urls: Vec<String>) -> Vec<Effect> {
        if urls.is_empty() {
            return Vec::new();
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::CancelPictures(urls),
        ))]
    }

    /// Keeps a picture that arrived, and once more than [`KEPT_PICTURES`]
    /// have, or [`KEPT_PICTURE_BYTES`] of them, forgets those off screen,
    /// which are asked for again when they show. So that pictures on screen don't make it go through them each
    /// time one arrives, it waits for twice as many as it kept last. Custom
    /// emoji stay: the emoji picker asks for hundreds at once, and they're
    /// small. They don't count towards when the others go, or the emoji of a
    /// few servers would let thousands of avatars pile up.
    fn keep_picture(&mut self, url: String, picture: Arc<Picture>) {
        // A custom emoji the picker let go of before it came shows nowhere.
        if self.let_go_emoji.remove(&url) {
            return;
        }
        let emoji = is_custom_emoji(&url);
        // A card's own large pictures go with it.
        if url.ends_with(chat::EFFECT_PICTURE)
            || url.ends_with(chat::PREVIEW_EFFECT_PICTURE)
            || chat::is_frame_layer(&url)
            || (url.contains("/banners/")
                && (url.contains(".gif?") || url.contains("animated=true")))
        {
            self.effect_pictures.push(url.clone());
        }
        // With those before this one, which the window had time to say what
        // it shows since.
        let heavy = self.picture_bytes > KEPT_PICTURE_BYTES;
        let bytes = picture.bytes();
        if emoji {
            self.emoji_bytes += bytes;
        } else {
            self.picture_bytes += bytes;
        }
        // One that takes another's place counts for it.
        match self.state.pictures.insert(url, picture) {
            Some(before) => {
                let counted = if emoji {
                    &mut self.emoji_bytes
                } else {
                    &mut self.picture_bytes
                };
                *counted = counted.saturating_sub(before.bytes());
            }
            None if emoji => self.emoji_pictures += 1,
            None => {}
        }
        self.state.picture_changes += 1;
        let others = self.state.pictures.len() - self.emoji_pictures;
        if others <= KEPT_PICTURES.max(2 * self.pictures_kept) && !heavy {
            return;
        }
        self.let_go_off_screen();
    }

    /// Forgets the pictures nothing on screen shows, but custom emoji's.
    fn let_go_off_screen(&mut self) {
        self.picture_bytes = 0;
        let aside = self
            .state
            .aside
            .as_ref()
            .map(|aside| aside.messages.as_slice());
        // Of a timeline, the rows on screen and those a short scroll away:
        // one that follows a busy channel can hold thousands, each with
        // someone else's avatar.
        let timeline = nearby_timeline(&self.state.messages, &self.visible_messages, true);
        // The open server's roles' pictures, which its roles menu shows.
        let roles = self
            .state
            .selected
            .as_deref()
            .map(|place| self.server_roles(place))
            .unwrap_or_default();
        let shown: HashSet<String> = pictures_on_screen(&self.state, timeline, true, true)
            .chain(
                aside
                    .into_iter()
                    .flat_map(|aside| pictures_on_screen(&self.state, aside, true, false)),
            )
            .chain(roles.iter().filter_map(|role| role.icon.as_deref()))
            .map(str::to_owned)
            .collect();
        // A card's or the open server's large pictures go with them; see
        // [`Application::let_go_of_effect_pictures`].
        let large = &self.effect_pictures;
        let window = &self.window_pictures;
        let kept = |url: &String| {
            shown.contains(url)
                || window.contains(url)
                || is_custom_emoji(url)
                || large.contains(url)
                || still_of(url).is_some_and(|still| shown.contains(&still))
        };
        self.state.pictures.retain(|url, _| kept(url));
        self.requested_pictures.retain(|url| kept(url));
        self.pictures_kept = self.state.pictures.len() - self.emoji_pictures;
    }

    fn dispatch_action(&mut self, action: Action) -> Vec<Effect> {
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
            | Action::PickCommand(_)
            | Action::SetCommandOption { .. }
            | Action::RunAppCommand { .. }
            | Action::AskAppCommands
            | Action::FocusCommandOption(_)
            | Action::CloseCommand(_) => self.command_action(action),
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
            Action::CloseAside => self.close_aside(),
            Action::ExpandAside => self.expand_aside(),
            Action::AsideEarlier => self.aside_earlier(),
            Action::SetAsideDraft(body) => match self.state.aside.as_ref() {
                Some(aside) => self.set_draft_in(aside.room.clone(), body),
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
            Action::RepeatMessage { item, reply } => self.repeat_message(item, reply),
            Action::SuperReact { item, key } => self.super_react(item, key),
            Action::RequestDelete(item) => self.request_delete(item),
            Action::RequestDeleteMany(items) => self.request_delete_many(items),
            Action::DeleteNow(item) => self.delete_now(item),
            Action::DeleteManyNow(items) => self.delete_many_now(items),
            Action::StopPaced => self.stop_paced(),
            Action::Vote { item, answers } => self.vote(item, answers),
            Action::OpenPollDraft => self.open_poll_draft(),
            Action::EditPoll(edit) => self.edit_poll(edit),
            Action::PostPoll => self.post_poll(),
            Action::ClosePollDraft => {
                self.state.poll_draft = None;
                vec![]
            }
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
            Action::ZipStaged { aside, index, job } => {
                if let Some(file) = self
                    .state
                    .composer_room(aside)
                    .and_then(|room| self.state.staged.get_mut(&room))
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
                self.state.viewer = None;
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
            Action::JoinVoiceQuietly(id) => {
                #[cfg(feature = "discord")]
                if let Some((_, channel)) = discord::parse_room(&id) {
                    crate::soundboard::join_quietly(channel);
                }
                self.request_join_voice(id)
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
            Action::WantedPictures(urls) => self.wanted_pictures(urls),
            Action::CloseGifs => self.close_gifs(),
            Action::SearchGifs(query) => self.search_gifs(query),
            Action::ShowGifs(view) => self.show_gifs(view),
            Action::SearchGifCategory(name) => self.search_gif_category(name),
            Action::GifsShown { shown, near_end } => self.gifs_shown(shown, near_end),
            Action::PickGif { url, insert } => self.pick_gif(url, insert),
            Action::FavoriteGif(url) => self.favorite_gif(url),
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
            Action::ShowHiddenResults(shown) => {
                if let Some(search) = &mut self.state.search {
                    search.show_hidden = shown;
                }
                vec![]
            }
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
            } => self.change_member(place, user, change),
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
                self.status_sets.clear();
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
            Action::Voice(command) => self.voice_command(command),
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

    /// The timeline shown filtered again, from the whole one kept aside
    /// while it's the one shown.
    fn refilter_blocked(&mut self) {
        let all = match self.with_blocked.take() {
            Some((all, shown)) if Arc::ptr_eq(&shown, &self.state.messages) => all,
            _ => self.state.messages.clone(),
        };
        self.state.messages = self.without_blocked(all);
        // The thread beside is filtered again the same way.
        let Some(aside) = &self.state.aside else {
            return;
        };
        let all = match self.aside_with_hidden.take() {
            Some((all, shown)) if Arc::ptr_eq(&shown, &aside.messages) => all,
            _ => aside.messages.clone(),
        };
        let shown = self.without_hidden_beside(all);
        if let Some(aside) = &mut self.state.aside {
            aside.messages = shown;
        }
    }

    /// `messages` as the thread beside shows them: without what
    /// [`Self::hidden_messages`] leaves out. The whole timeline is kept
    /// then, sharing its messages, to show them again.
    fn without_hidden_beside(&mut self, messages: TimelineArc) -> TimelineArc {
        let shown: Option<TimelineArc> = self
            .hidden_messages()
            .filter(|hidden| messages.iter().any(|message| hidden(message)))
            .map(|hidden| {
                let shown = messages.iter().filter(|message| !hidden(message));
                Arc::new(shown.cloned().collect())
            });
        let Some(shown) = shown else {
            self.aside_with_hidden = None;
            return messages;
        };
        self.aside_with_hidden = Some((messages, shown.clone()));
        shown
    }

    /// Which messages a timeline, or the thread beside, leaves out: those
    /// from people this account blocked while they're hidden, those Hide
    /// Messages hid until BACKCORD closes, and others' that Block Keywords
    /// or Client Side Block hides. None while nothing is hidden.
    fn hidden_messages(&self) -> Option<impl Fn(&ChatMessage) -> bool + use<>> {
        let words = crate::extras::blocks_any() || crate::extras::hides_anyone();
        let hide_blocked = self.state.hide_blocked;
        let items = crate::extras::hidden_items() > 0;
        (hide_blocked || items || words).then_some(move |message: &ChatMessage| {
            (hide_blocked && message.blocked)
                || (items && crate::extras::hides_item(&message.item))
                || (words
                    && !message.own
                    && (crate::extras::blocks_text(&message.body)
                        || crate::extras::hides_person(&message.sender)))
        })
    }

    /// `messages` as the timeline shows them: without those from people
    /// this account blocked when they're hidden. The whole timeline is kept
    /// aside then, sharing its messages, to show them again.
    fn without_blocked(&mut self, messages: TimelineArc) -> TimelineArc {
        // Fake Messages, in Plugins: what shows only here, among them.
        let room = self.state.selected.clone();
        // Each message checked once: its words are lowercased to look.
        let hides: Vec<bool> = self.hidden_messages().map_or_else(Vec::new, |hidden| {
            messages.iter().map(|message| hidden(message)).collect()
        });
        if !hides.contains(&true) {
            return match crate::image_extras::with_fakes(room.as_deref(), &messages) {
                Some(faked) => {
                    self.with_blocked = Some((messages, faked.clone()));
                    faked
                }
                None => {
                    self.with_blocked = None;
                    messages
                }
            };
        }
        let shown: TimelineArc = Arc::new(
            messages
                .iter()
                .zip(&hides)
                .filter(|(_, hides)| !**hides)
                .map(|(message, _)| message.clone())
                .collect(),
        );
        let shown = crate::image_extras::with_fakes(room.as_deref(), &shown).unwrap_or(shown);
        self.with_blocked = Some((messages, shown.clone()));
        shown
    }

    /// A notification titled with who wrote where: the person alone in a DM, else with
    /// the group, the Matrix room, or the Discord channel and its server.
    /// Lists a message Keyword Notify found a word in, first in the inbox's
    /// Keywords, as its notification `alert` tells of it; the oldest go
    /// past [`KEYWORD_HITS`].
    fn keep_keyword_hit(&mut self, alert: &chat::Alert, item: String, avatar: Option<String>) {
        let hits = &mut self.state.keyword_hits;
        if hits.iter().any(|hit| hit.item == item) {
            return;
        }
        hits.truncate(KEYWORD_HITS - 1);
        hits.insert(
            0,
            chat::KeywordHit {
                room: alert.room.clone(),
                item,
                title: alert.title.clone(),
                body: alert.body.clone(),
                avatar,
                at: crate::clock::now_ms(),
            },
        );
    }

    fn alert(&self, notification: chat::Notification) -> chat::Alert {
        let chat::Notification {
            room,
            author,
            body,
            avatar,
            mention,
            english_body,
            told: _,
        } = notification;
        let place = self.state.rooms.iter().find(|known| known.id == room);
        let server = self
            .state
            .servers
            .iter()
            .find(|server| server.channels.contains(&room));
        let title = match (place, server) {
            (Some(place), _) if place.direct && place.person.is_some() => author,
            (Some(place), Some(server)) if server.discord => {
                format!("{author} in #{} ({})", place.name, server.name)
            }
            (Some(place), _) => format!("{author} in {}", place.name),
            (None, _) => author,
        };
        let picture = avatar.and_then(|avatar| self.state.pictures.get(&avatar).cloned());
        chat::Alert {
            room,
            title,
            body,
            picture,
            call: false,
            mention,
            relationship: false,
            friend: None,
            event: false,
            notice: None,
            english_body,
        }
    }

    /// Do Not Disturb holds back message notifications, as in Discord, but
    /// those Bypass Do Not Disturb lets through. Keyword Notify's go to its
    /// list first, those only for it too.
    fn notify(&mut self, notification: chat::Notification) -> Vec<Effect> {
        let chat::Told {
            bypass,
            keyword,
            quiet,
        } = notification.told.clone();
        if quiet && keyword.is_none() {
            return vec![];
        }
        let avatar = keyword.as_ref().and(notification.avatar.clone());
        let alert = self.alert(notification);
        if let Some(item) = keyword {
            self.keep_keyword_hit(&alert, item, avatar);
        }
        if !quiet && (bypass || !self.state.do_not_disturb()) {
            return vec![Effect::Notify(alert)];
        }
        vec![]
    }

    /// A notification with the picture at `avatar` comes next: one BACKCORD
    /// hasn't got is asked for, and the notification waits for it, unless it
    /// didn't come in time before.
    fn notice_picture(&mut self, avatar: String) -> Vec<Effect> {
        if self.state.preview
            || self.state.do_not_disturb()
            || self.state.pictures.contains_key(&avatar)
        {
            return vec![];
        }
        if !self.late_pictures.contains(&avatar) && !self.notice_pictures.contains(&avatar) {
            self.notice_pictures.push(avatar.clone());
        }
        self.wanted_pictures(vec![avatar])
    }

    /// The picture at `avatar` came, or its time is up: the notifications
    /// that waited for it go.
    fn release_notices(&mut self, avatar: &str) -> Vec<Effect> {
        self.notice_pictures.retain(|waited| waited != avatar);
        let (due, held) = std::mem::take(&mut self.held_notices)
            .into_iter()
            .partition::<Vec<_>, _>(|notice| notice.avatar.as_deref() == Some(avatar));
        self.held_notices = held;
        due.into_iter()
            .flat_map(|notice| self.notify(notice))
            .collect()
    }

    fn apply_event(&mut self, event: Event) -> Vec<Effect> {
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
                let sounds = call_sounds(&self.state.voice, &state);
                if self.state.voice.active() && !state.active() {
                    // The call's buffers, pictures and people went with it.
                    crate::memory::free_unused(CALL_SETTLES);
                }
                if crate::extras::voice_narrator() {
                    // Quieter while anyone in the call is speaking.
                    let talked_over = state
                        .participants
                        .iter()
                        .any(|person| person.speaking.now() && person.connected);
                    for sentence in calls::narration(&self.state.voice, &state) {
                        crate::narrator::say(sentence, talked_over);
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
                }
                let was_connected = self.voice_was_connected;
                if !state.active() {
                    self.voice_was_connected = false;
                }
                let dropped = (was_connected && !state.active() && state.error.is_some())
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
                self.state.voice = state;
                self.end_stage_asks();
                // BadgeFarmer's blank stream: forgotten as soon as it ends,
                // so a share started after it is never taken for it.
                self.blank_still_live();
                let mut effects = sounds;
                effects.extend(self.watch_when_connected());
                effects.extend(self.film_when_connected());
                // Back in a call, or left by hand: Anti-Disconnect is done.
                if self.state.voice.phase == voice::Phase::Connected
                    || (!self.state.voice.active() && self.state.voice.error.is_none())
                {
                    self.state.rejoining = None;
                }
                if let Some(room) = dropped {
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
            Event::SendEnded { report, sent } => self.scheduled_ended(report, sent),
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
                effects.extend(self.resume_wipe());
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
                self.load_scheduled();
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
            Event::Members { room, members } => {
                // A list that came stays when a later check finds none came.
                let listed = members.is_err() && matches!(self.state.members, Some(Ok(_)));
                if self.state.selected.as_ref() == Some(&room) && !listed {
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
            Event::GifCategories(result) => self.gif_categories_came(result),
            Event::Gifs { query, result } => self.gifs_came(query, result),
            Event::GifSuggestions { query, terms } => self.gif_suggestions_came(query, terms),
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
            Event::LinkedMessage { id, result } => self.linked_message(&id, result),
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
            Event::OverwritesChanged { room, result } => self.overwrites_changed(room, result),
            Event::OverwriteNames { room, members } => self.overwrite_names(room, members),
            Event::Removed { place, result } => self.removed(&place, result),
            Event::Left { place, result } => self.left(place, result),
            Event::GroupsLeft(result) => self.groups_left(result),
            Event::MassDone { done, failed } => self.mass_done(done, failed),
            Event::WipedDms(report) => self.wiped_dms(report),
            Event::PacedProgress {
                kind,
                done,
                failed,
                total,
            } => self.paced_progress(kind, done, failed, total),
            Event::PacedDone {
                kind,
                done,
                total,
                failures,
                stopped,
            } => self.paced_done(kind, done, total, &failures, stopped),
            Event::ClosedFound { hits, ended } => self.closed_found(hits, ended),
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
            Event::StageChanged { change, result } => self.stage_changed(change, result),
            Event::ServerSettingsLoaded {
                server,
                section,
                result,
            } => return self.server_settings_loaded(server, section, result),
            Event::ServerPicture { kind, path, result } => {
                self.server_picture_read(kind, path, result);
            }
            Event::ServerSettingsChanged { server, settings } => {
                self.server_settings_changed(server, *settings);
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
            Event::BansLoaded {
                server,
                searched,
                result,
            } => return self.bans_loaded(server, searched, result),
            Event::Unbanned {
                server,
                user,
                result,
            } => self.unbanned(server, user, result),
            Event::AutomodDone {
                server,
                did,
                result,
            } => self.automod_done(server, did, result),
            Event::AuditLogLoaded {
                server,
                query,
                result,
            } => self.audit_log_loaded(server, query, result),
            Event::MembersFound {
                server,
                query,
                result,
            } => return self.members_found(server, query, result),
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
            } => return self.members_bulk_done(server, action, succeeded, &failed, why),
            Event::MembersListed {
                server,
                entries,
                result,
            } => self.members_listed(server, &entries, result),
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
            } => self.emojis_changed(server, upload, result, emojis),
            Event::StickersChanged {
                server,
                form,
                result,
                stickers,
            } => self.stickers_changed(server, form, result, stickers),
            Event::ServerStickers { server, stickers } => self.server_stickers(server, stickers),
            Event::ServerBan {
                server,
                ban,
                banned,
            } => self.server_ban(server, *ban, banned),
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
            Event::MemberLeft { server, user } => self.member_left(&server, &user),
            Event::RoleHolders {
                server,
                role,
                result,
                count,
            } => self.role_holders(server, role, result, count),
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
            Event::PersonSaved(result) => {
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
                    if let Err(error) = result {
                        dialog.error = Some(error);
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
            }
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
                    self.pending_message = None;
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
                self.scheduled_edited(&room, &item, result.is_ok());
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
            Event::PollPosted { room, result } => self.poll_posted(room, result),
            Event::Draft { room, body } => {
                // Text typed since opening the room wins over the saved draft.
                // What Undo Send holds is in the saved one too.
                if self.state.drafts.get(&room).is_none_or(String::is_empty)
                    && !self.state.compose.contains_key(&room)
                    && !self.sendguard_holds(&room)
                {
                    self.state.drafts.insert(room, body);
                    // The quick switcher lists it under Drafts.
                    if self.state.switcher.is_some() {
                        self.state.switcher_found += 1;
                    }
                }
            }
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
                    self.state.notice = Some(match result {
                        Ok(()) => format!("Saved {name}."),
                        Err(error) => error.into(),
                    });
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
                self.state.notice = Some(error);
                self.sign_in_usable();
            }
            Event::Restarting(why) => return self.restarting(why),
            Event::LoggedOut => self.reset(),
        }
        vec![]
    }

    fn start(&mut self, start: chat::Start) -> Vec<Effect> {
        self.ask_pictures_again();
        self.state.busy = true;
        self.state.notice = Some(if cfg!(feature = "matrix") {
            "Connecting to Matrix...".into()
        } else {
            "Connecting to Discord...".into()
        });
        vec![Effect::Start(start)]
    }

    /// Whether the Discord account has Nitro, which join sounds need.
    pub fn discord_nitro(&self) -> bool {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord {
            return snapshot
                .account
                .as_ref()
                .is_some_and(|account| account.premium_type > 0);
        }
        false
    }

    /// The server whose emoji this is, by its server id, when it is one's this
    /// account is in; an emoji's card names it.
    pub fn emoji_server(&self, id: &str) -> Option<String> {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord {
            return snapshot
                .servers
                .iter()
                .find(|server| server.emojis.iter().any(|emoji| emoji.id == id))
                .map(|server| discord::server_id(&server.id));
        }
        #[cfg(not(feature = "discord"))]
        let _ = id;
        None
    }

    /// Every custom emoji of every server the account is in, by server, the
    /// room's own server first, each saying whether this account may use it in
    /// the room it is looking at. The picker shows all of them, the ones it may
    /// not use greyed as Discord's does; everything else uses
    /// [`Application::usable_emoji`]. While Fake Nitro is on, every one is
    /// usable: those this account may not use go as links to their pictures.
    pub fn emoji_sets(&self) -> Vec<chat::EmojiSet> {
        self.emoji_sets_as(crate::extras::fake_nitro().on)
    }

    /// [`Application::emoji_sets`], each usable with `fake` (Fake Nitro), or
    /// usable only when this account may really use it.
    pub(super) fn emoji_sets_as(&self, fake: bool) -> Vec<chat::EmojiSet> {
        self.emoji_sets_in(self.state.selected.as_deref(), fake)
    }

    /// [`Application::emoji_sets_as`] for a message going to `room`, the
    /// selected one or another: whether each emoji is usable there.
    pub(super) fn emoji_sets_in(&self, room: Option<&str>, fake: bool) -> Vec<chat::EmojiSet> {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord {
            let here = room.and_then(discord::parse_room).map(|(guild, _)| guild);
            let nitro = snapshot
                .account
                .as_ref()
                .is_some_and(|account| account.premium_type > 0);
            // Another server's emoji need Nitro, and in a server's channel
            // Use External Emojis too, as Discord's client has them.
            let external =
                nitro && self.may_use_external_in(room, chat::Permission::UseExternalEmojis);
            let mut servers: Vec<_> = snapshot.servers.iter().collect();
            servers.sort_by_key(|server| Some(server.id.as_str()) != here);
            return servers
                .into_iter()
                .map(|server| {
                    let ours = Some(server.id.as_str()) == here;
                    chat::EmojiSet {
                        id: server.id.clone(),
                        server: server.name.clone(),
                        icon: server.icon.clone(),
                        emoji: server
                            .emojis
                            .iter()
                            .filter(|emoji| emoji.available)
                            .map(|emoji| chat::CustomEmoji {
                                text: format!(":{}:", emoji.name),
                                id: emoji.id.clone(),
                                animated: emoji.animated,
                                usable: fake
                                    || if ours {
                                        nitro || !emoji.animated
                                    } else {
                                        external
                                    },
                                picture: backcord_discord::ready::custom_emoji(
                                    &emoji.id,
                                    emoji.animated,
                                    chat::EMOJI_PICTURE_SIZE,
                                ),
                            })
                            .collect(),
                    }
                })
                .filter(|set| !set.emoji.is_empty())
                .collect();
        }
        #[cfg(not(feature = "discord"))]
        let _ = (room, fake);
        vec![]
    }

    /// Emoji in the timeline and thread rows reported by the UI's viewports.
    /// Those reports already include their short scroll margins. Animation
    /// pins must not cover the entire loaded history: picker downloads could
    /// otherwise make off-screen message animations unevictable.
    pub fn visible_message_emoji(&self) -> impl Iterator<Item = &chat::CustomEmoji> {
        fn shown<'a>(messages: &'a [Arc<ChatMessage>], ids: &[String]) -> &'a [Arc<ChatMessage>] {
            visible_range(messages, ids).map_or(&[], |range| &messages[range])
        }
        let timeline = shown(&self.state.messages, &self.visible_messages);
        let aside = self
            .state
            .aside
            .as_ref()
            .map_or(&[][..], |aside| shown(&aside.messages, &self.aside_visible));
        timeline
            .iter()
            .chain(aside)
            .flat_map(|message| message.all_emoji())
    }

    /// The custom emoji among `ids`, as [`Application::emoji_sets`] has them,
    /// each saying whether this account may use it in the selected room, made
    /// for those alone: the picker asks for the ones near what it shows each
    /// time a row scrolls in, and making every server's emoji for that cost
    /// more than the scroll did.
    pub fn emoji_by_id(&self, ids: &HashSet<&str>) -> Vec<chat::CustomEmoji> {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord {
            if ids.is_empty() {
                return Vec::new();
            }
            let here = self
                .state
                .selected
                .as_deref()
                .and_then(discord::parse_room)
                .map(|(guild, _)| guild);
            let nitro = snapshot
                .account
                .as_ref()
                .is_some_and(|account| account.premium_type > 0);
            let fake = crate::extras::fake_nitro().on;
            return snapshot
                .servers
                .iter()
                .flat_map(|server| {
                    let ours = Some(server.id.as_str()) == here;
                    server
                        .emojis
                        .iter()
                        .filter(|emoji| emoji.available && ids.contains(emoji.id.as_str()))
                        .map(move |emoji| (emoji, fake || nitro || (ours && !emoji.animated)))
                })
                .map(|(emoji, usable)| chat::CustomEmoji {
                    text: format!(":{}:", emoji.name),
                    id: emoji.id.clone(),
                    animated: emoji.animated,
                    usable,
                    picture: backcord_discord::ready::custom_emoji(
                        &emoji.id,
                        emoji.animated,
                        chat::EMOJI_PICTURE_SIZE,
                    ),
                })
                .collect();
        }
        #[cfg(not(feature = "discord"))]
        let _ = ids;
        Vec::new()
    }

    /// The custom emoji this account may use in the selected room, by server, the
    /// room's own server first: with Nitro every server's, and without it only
    /// that server's, none animated; with Fake Nitro every one.
    pub fn usable_emoji(&self) -> Vec<chat::EmojiSet> {
        self.emoji_sets()
            .into_iter()
            .map(|set| chat::EmojiSet {
                emoji: set.emoji.into_iter().filter(|emoji| emoji.usable).collect(),
                ..set
            })
            .filter(|set| !set.emoji.is_empty())
            .collect()
    }

    /// Whether this account may react here with the custom emoji `id`: one
    /// a server it's in still has, the open room's own unless it moves, any
    /// other with Nitro where external emoji are allowed. Fake Nitro's links
    /// can't be reactions. Without Nitro only the open server's few are
    /// looked through, as this is asked on each draw.
    fn may_react_with(&self, id: &str) -> bool {
        #[cfg(feature = "discord")]
        if let Some(snapshot) = &self.discord {
            let room = self.state.selected.as_deref();
            let here = room.and_then(discord::parse_room).map(|(guild, _)| guild);
            let nitro = self.discord_nitro();
            return snapshot
                .servers
                .iter()
                .filter(|server| nitro || Some(server.id.as_str()) == here)
                .find_map(|server| {
                    let emoji = server.emojis.iter().find(|emoji| emoji.id == id)?;
                    let ours = Some(server.id.as_str()) == here;
                    Some(
                        emoji.available
                            && if ours {
                                nitro || !emoji.animated
                            } else {
                                self.may_use_external_in(room, chat::Permission::UseExternalEmojis)
                            },
                    )
                })
                .unwrap_or(false);
        }
        #[cfg(not(feature = "discord"))]
        let _ = id;
        false
    }

    /// The `count` reactions this device adds most, then the defaults;
    /// without the custom emoji this account can't react with here.
    pub fn frequent_reactions(&self, count: usize) -> Vec<String> {
        // A custom emoji's key is its name and id, `name:id`.
        let usable = |key: &str| match key.rsplit_once(':') {
            Some((_, id)) if !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()) => {
                self.may_react_with(id)
            }
            _ => true,
        };
        let mut used: Vec<_> = self.reaction_uses.iter().collect();
        used.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        let mut frequent: Vec<String> = Vec::with_capacity(count);
        for key in used
            .into_iter()
            .map(|(key, _)| key.as_str())
            .chain(DEFAULT_REACTIONS)
        {
            if frequent.len() == count {
                break;
            }
            if !frequent.iter().any(|known| known == key) && usable(key) {
                frequent.push(key.to_owned());
            }
        }
        frequent
    }

    /// Asks for the pictures a picker draws that are not on screen.
    fn wanted_pictures(&self, urls: Vec<String>) -> Vec<Effect> {
        // What the window has needs no asking; one that failed is asked for
        // again the next time a picker lays its rail out, rather than staying
        // missing for the session.
        let urls: Vec<String> = urls
            .into_iter()
            .filter(|url| !url.is_empty() && !self.state.pictures.contains_key(url))
            .collect();
        if urls.is_empty() {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::Pictures(
            urls,
        )))]
    }

    /// An emoji's star: puts it among the Discord account's favourites, last,
    /// or takes it out, as Discord's client does, which keeps at most
    /// [`backcord_discord::frecency::MOST_FAVORITE_EMOJIS`]; every client of the
    /// account shares them. Before Discord's list came, or after it failed to,
    /// nothing is written: the list is asked for again.
    #[cfg(feature = "discord")]
    pub(super) fn favorite_emoji(&mut self, name: String) -> Vec<Effect> {
        if name.is_empty() || self.state.preview {
            return vec![];
        }
        if !self.state.discord_emojis.favorites_came {
            self.state.notice =
                Some("Your favourite emoji are still loading. Try again in a moment.".into());
            return self.load_favorite_emojis();
        }
        let favorites = &mut self.state.discord_emojis.favorites;
        match favorites.iter().position(|known| *known == name) {
            Some(index) => {
                favorites.remove(index);
            }
            None if favorites.len() >= backcord_discord::frecency::MOST_FAVORITE_EMOJIS => {
                self.state.notice = Some(format!(
                    "You can have up to {} favourite emoji.",
                    backcord_discord::frecency::MOST_FAVORITE_EMOJIS
                ));
                return vec![];
            }
            None => favorites.push(name),
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SetFavoriteEmojis(favorites.clone()),
        ))]
    }

    #[cfg(not(feature = "discord"))]
    #[cfg_attr(
        not(feature = "discord"),
        allow(
            clippy::needless_pass_by_ref_mut,
            reason = "builds with Discord change it"
        )
    )]
    pub(super) fn favorite_emoji(&mut self, _name: String) -> Vec<Effect> {
        vec![]
    }

    /// How often this device added each reaction, for an adapter to keep across runs.
    pub fn reaction_uses(&self) -> &HashMap<String, u32> {
        &self.reaction_uses
    }

    /// Restore counts kept from [`Self::reaction_uses`], keeping any higher count.
    pub fn remember_reaction_uses(&mut self, uses: HashMap<String, u32>) {
        for (key, count) in uses {
            let known = self.reaction_uses.entry(key).or_default();
            *known = (*known).max(count);
        }
    }

    /// Keeps the Discord channel on screen as it is, to show again at once.
    fn remember_view(&mut self) {
        let Some(room) = self.state.selected.clone() else {
            return;
        };
        if !self.state.shows_text()
            || !self.state.room_ready
            || self.state.preview
            || Network::of(&room) != Network::Discord
        {
            return;
        }
        self.shown.retain(|shown| shown.room != room);
        // A window of older messages goes; the room shows its newest again.
        if self.state.detached || self.focusing {
            return;
        }
        self.shown.push(Shown {
            room,
            messages: Arc::new(shelved(&self.state.messages)),
            members: self.state.members.clone(),
        });
        if self.shown.len() > SHOWN {
            self.shown.remove(0);
        }
        age(&mut self.shown);
    }

    /// Each server's last selected channel, by server ID, for an adapter to keep
    /// across runs.
    pub fn last_channels(&self) -> HashMap<String, String> {
        self.last_selected
            .iter()
            .filter_map(|(navigation, room)| match navigation {
                Navigation::Server(server) => Some((server.clone(), room.clone())),
                Navigation::DirectMessages | Navigation::Favorites => None,
            })
            .collect()
    }

    /// Restore channels kept from [`Self::last_channels`]. A channel selected
    /// during this run wins, and a channel no longer joined is skipped on navigation.
    pub fn remember_channels(&mut self, channels: HashMap<String, String>) {
        for (server, room) in channels {
            self.last_selected
                .entry(Navigation::Server(server))
                .or_insert(room);
        }
    }
}

#[cfg(test)]
mod tests;
