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
mod all_events;
mod announcements;
mod arrange;
mod aside;
mod auto_purge;
mod backy;
mod badge_directory;
mod billing;
mod birthdays;
mod bookmark_shelf;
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
mod crowd;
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
pub use game_status::{GameBefore, STATUSES_WHILE_PLAYING};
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
mod media_wall;
mod members;
mod membership;
mod message_asks;
mod messages;
mod mfa;
mod mod_undo;
mod mod_view;
mod new_post;
mod notification_settings;
mod oauth;
mod paced;
mod permissions_viewer;
mod person_wall;
mod picks;
mod place_search;
mod put_aside;
mod questify;
mod questify_auto;
mod quests;
mod quiet_dms;
mod scheduled;
mod sendguard_hold;
#[cfg(feature = "discord")]
pub use scheduled::on_not_kept;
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
pub use crowd::{
    BringBack, CrowdRoom, Fate, LATER_MINUTES, Seat, Seating, Teams, bring_back_wait, shuffle,
};
pub use picks::{GroupMove, Picked, Picks};
pub use reaction_faces::{FACE_PEOPLE, ReactionFaces};
pub use server::{KeptRoles, ServerInfo};
pub use server_lists::Boosters;
pub use server_voice::AskedVoice;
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
mod reply_chain;
mod reporting;
mod room_template;
mod rooms;
mod saved_reply;
mod scheduled_event;
mod security;
mod server;
mod server_events;
mod server_lists;
mod server_settings;
mod server_voice;
mod server_watch;
mod session;
mod slash;
mod staff;
mod stage;
mod stickers;
mod threads;
mod to_do;
mod unfinished;
mod wipe_dms;
mod wipe_servers;

pub use all_events::{EventsShown, ListedEvent, all_events};
pub use announcements::{FollowAction, FollowDialog, FollowTarget, PublishAction, PublishDialog};
pub use app_directory::{AppDirectory, DirectoryInput};
pub use app_purchase::{AppPurchase, AppPurchaseInput};
pub use arrange::{Landing, MoveSync, ReorderAsk, ReorderRefusal};
pub use auto_purge::AutoPurgeInput;
pub use badge_directory::{BadgeDirectory, BadgesOpen};
pub use badge_farm::{BadgeFarmState, FarmInput};
pub use billing::{Billing, BillingInput, BillingNotice, BillingQuestion, OrderDialog, OrderStage};
pub use birthdays::{AHEAD as BIRTHDAY_AHEAD, Birthday, DueBirthday, noon as noon_of_day};
pub use bookmark_shelf::{FOLDER_NAME, Shelf, ShelfInput};
pub use bookmarks::{Bookmarks, CustomReminder, ReminderAction, ReminderChoice, reminder_near};
pub use boosts::BoostsPage;
pub use browse::{BrowseChannels, BrowsedChannel, BrowsedKind};
pub use bulk::{ClosedHit, MassActions, MassInput, MassKind, MassStep, user_ids_in};
pub use call_sound::{CallSound, CallSoundInput};
pub use calls::{FULL_VOICE_NOTICE, SpotWait};
pub use channel_settings::{
    BITRATE_FLOOR, ChannelInput, ChannelSection, ChannelSettingsScreen, CopyBlock, CopyGroup,
    CopyRights, CopyRightsInput, CopyTarget, OverwriteConfirm, OverwriteRules, OverwriteState,
    Overwrites, REQUIRE_TAG, SPOILER_CHANNEL, USER_LIMIT_MOST, channel_groups, channel_permission,
    copied_rights, same_rights,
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
    CalendarSite, EventCalendar, Occurrence, calendar_link, event_ics, events_ics, occurrences,
};
pub use explore::{Explore, ExploreJoin, ExploreSort};
pub use family::{Family, FamilyInput};
pub use favorites::{FAVORITE_CATEGORY, FAVORITE_CATEGORY_NAME, FAVORITES, FavoriteChange};
pub use for_you::ForYouInput;
pub use forum::{
    FORUM_TAG_NAME, FORUM_TAGS, ForumInfo, ForumPost, ForumPosts, ForumSeen, ForumSort,
    ForumTagsEditor, ForumTagsInput, ForumView, ForumViewChange, ShownForum,
};
pub use gifs::{
    AskedPicture, GifPicker, GifPicture, GifView, favorite_gifs_file, gif_key,
    read_favorite_gifs_file,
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
pub use linked::{Adding, Linked, LinkedInput, Unlink};
pub use media_wall::{MediaWall, WallKind};
pub use members::{BAN_HISTORY, LONGEST_TIMEOUT, RoleChoice, TIMEOUT_TIMES, timeout_length};
#[cfg(all(feature = "discord", any(test, feature = "test-fixtures")))]
pub use members::{member_server, with_clubs};
pub use membership::{GuideDialog, MembershipDialog, MembershipStep};
pub use message_asks::{ActivityConsent, Asked, FilePreview, MessageAsk, file_preview_key};
pub use mfa::MfaPrompt;
pub use mod_undo::{ModDone, ModUndoInput, ModWhat};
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
pub use person_wall::WallPerson;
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
pub use reply_chain::{ChainTop, ReplyChain, ReplyChainInput};
pub use reporting::{
    Button as ReportButton, Choice as ReportChoice, Element as ReportElement,
    ElementKind as ReportElementKind, FreeText as ReportFreeText, Menu as ReportMenu,
    Node as ReportNode, Offer as ReportOffer, Preview as ReportPreview, Remedy as ReportRemedy,
    ReportDialog, ReportInput, ReportProblem, ReportStage, ReportTarget, Step as ReportStep,
    Walk as ReportWalk,
};
pub use room_template::{
    CATEGORY_ROOMS_MOST, RoomPlan, RoomRun, RoomTemplateInput, SERVER_ROOMS_MOST, TemplateProblem,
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
    EVENT_STEPS, EVENT_UPCOMING, EVENT_VOICE, EndEventAsk, EventField, EventForm, EventSent,
    EventsAction, EventsDialog, EventsPage, RsvpAsk, SERIES_SHOWN, local_date_time,
};
pub use server_settings::RoleCheckPanel;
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
    BackupInput, BackupPage, BackupSaved, BackupSeen, BoardInput, BoardKind, BoardPerson, BoardRow,
    ComparedChannel, ComparedPermission, ModBoardPage, RoleCompare,
};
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
pub use server_settings::{
    KeptReport, ManyDone, ManyInput, ManyMembers, RoleFinding, RoleFindings, RoleReport, RoleWhy,
};
pub use server_watch::{RUSH_JOINS, RUSH_LEAST, RUSH_MOST};
pub use shop::{
    BILLING_PAGE, Checkout, CheckoutStage, Shop, ShopFilter, ShopInput, ShopPay, ShopSection,
    ShopSort,
};
pub use slash::{
    BUILT_IN_SECTION, CommandDraft, CommandRow, FREQUENT_SECTION, OptionDraft, SAVED_SECTION,
};
pub use staff::{AuthorFacts, Staff};
pub use stage::{
    CallStage, LiveStage, NamedEvent, STAGE_TOPIC_LIMIT, StageInput, StagePerson, StageRole,
    StageState, Standing, TopicEditor,
};
pub use steal::{CopyDialog, CopyInput, Copyable};
pub use stickers::{FREQUENT_STICKERS, ServerStickers, StickerPicker, StickerPicture, StickerUse};
pub use threads::{
    NewThread, THREAD_NAME_LIMIT, ThreadFrom, ThreadList, ThreadSearch, ThreadSections,
    default_thread_name,
};
#[cfg(all(feature = "discord", any(test, feature = "test-fixtures")))]
pub use to_do::refuse_changes;
pub use to_do::{
    Later, SEARCH_NAME, SavedSearch, TASK_TEXT, ToDo, ToDoInput, ToDoTask, keep_reached,
};
pub use view_as::ViewAs;
pub use voice_watch::{VoiceChange, VoiceLogEntry};
pub use wipe_dms::{WIPE_ELSEWHERE, WipeDms, WipeInput, WipeQueue, WipeReport, WipeTarget};
pub use wipe_servers::{
    CountedServer, MissedWhy, ServerCounts, ServerFilter, ServerMiss, ServerPlan, ServerQueue,
    ServerReport, ServerWipeInput, ServersRun, ServersWipe,
};
#[cfg(feature = "discord")]
pub(crate) use {
    bookmark_shelf::kept_shelf, bookmarks::kept_privately, scheduled::kept_scheduled,
    to_do::kept_to_do,
};

mod action;
mod alerts;
mod apply_event;
mod blocked;
mod dialogs;
mod dispatch;
mod emoji;
mod picture_wants;
mod pictures;
mod state;

pub use action::Action;
pub use dialogs::{
    AddFriend, AddPeople, ClearAfter, Compose, DiscordLink, DmScreen, Editing, FIELD_REQUIRED,
    FORWARD_LIMIT, Forwarding, GROUP_INVITE_AGE, GROUP_LIMIT, HistoryPlace, INVALID_LOGIN, Inbox,
    KEYWORD_HITS, KeptSearch, LINK_BROKE, Navigation, NewDm, NoteLoad, Peek, PersonAsk,
    PersonDialog, Pins, ProfileTab, ProfileView, QrLink, REQUIRED_AGREEMENTS, REQUIRED_PASSWORD,
    RoleView, SEARCH_PAGE, SEARCH_PAGES, Saving, Search, StatusEditor, Viewer,
};
use picture_wants::{
    KEPT_EMOJI_BYTES, KEPT_PICTURE_BYTES, KEPT_PICTURES, is_custom_emoji, nearby_timeline,
    open_server_banners, pictures_on_screen, server_call, visible_range,
};
pub use state::Relation;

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
    /// The messages still to forward where only some of several went.
    left: HashMap<String, Vec<String>>,
    /// Where the message added to it wasn't sent, and why.
    notes_unsent: Vec<(String, String)>,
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
    /// Ids that name no room, while the list stays as it is: a category's,
    /// asked for with each of its headings.
    none: HashSet<String>,
    /// Those whose call rings, once looked for in this list.
    ringing: Option<Vec<usize>>,
}

#[derive(Default)]
pub struct AppState {
    /// Server mutes and deafens waiting for someone to join voice, by
    /// server and user, as Discord takes them only in voice.
    pub pending_server_voice: Vec<(String, String, crate::chat::MemberChange)>,
    /// Server mutes and deafens sent and not yet said back by Discord, which
    /// show at once.
    pub asked_voice: AskedVoice,
    /// The inbox's messages, for its tab, as Discord last gave them.
    pub inbox: Inbox,
    /// The room Channel Peek shows, or showed last.
    pub peek: Option<Peek>,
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
    pub picked: Picks,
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
    /// Reply Chain's, while one shows beside the conversation.
    pub reply_chain: Option<ReplyChain>,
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
    /// The events sent from it, the oldest first, until Discord takes them.
    pub event_sent: Vec<EventSent>,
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
    /// Delete my messages in servers: its form, count and run.
    pub wipe_servers: ServersWipe,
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
    /// The event, and which start of it, that a prompt asked Discord to
    /// start, until Discord refuses.
    pub event_starting: Option<(String, i64)>,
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
    /// The times set to bring people back to a voice channel
    /// (`crowd.rs`), one for each server; kept nowhere else.
    bring_back: Vec<BringBack>,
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
    /// The sign-out under way was asked for, and to delete what's kept of
    /// the account: not one that keeps it, nor a login that was lost.
    pub sign_out_deletes: bool,
    pub trusted: bool,
    pub online: bool,
    pub storage: Option<&'static str>,
    pub notice: Option<String>,
    /// The paced bulk action going on, for its banner, and how many are
    /// going on or waiting; people's moves, which go beside them, have a
    /// banner of their own.
    pub paced: Option<PacedRun>,
    pub paced_jobs: usize,
    pub paced_moves: Option<PacedRun>,
    /// A template's channels being made, or how that went until it's read.
    pub room_run: Option<RoomRun>,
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
    /// A Discord thread shown beside the selected channel, or the
    /// conversation of [`Self::split`].
    pub aside: Option<aside::Aside>,
    /// Side by Side: the conversation kept beside the open one, by its room
    /// id, whether or not it shows now (application/aside.rs).
    pub split: Option<String>,
    /// The window has no room for it, or may not show it: it waits.
    pub split_folded: bool,
    /// The word a mention is suggested for is in the composer beside.
    pub mention_beside: bool,
    pub room_ready: bool,
    /// The selected Discord channel's newest page came since it opened:
    /// until then what's kept of it shows, and what comes may be old. See
    /// [`Self::follows_newest`].
    pub newest_loaded: bool,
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
    /// A conversation's pictures, videos and files over the window, while
    /// its media wall is open.
    pub media_wall: Option<MediaWall>,
    /// The open Discord channel's list of its threads.
    pub threads: Option<ThreadList>,
    /// The Discord forum on screen.
    pub forum: Option<ShownForum>,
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
    /// The message whose edit an earlier run left and that opened again:
    /// see [`Self::edit_come_back`].
    edit_back: Option<String>,
    /// Files waiting in each room's composer for the next message.
    staged: HashMap<String, Vec<chat::Staged>>,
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
    /// Where `discord` holds the custom emoji asked for on each draw.
    #[cfg(feature = "discord")]
    emoji_at: std::sync::Mutex<emoji::EmojiAt>,
    /// Where status while playing stands.
    game_status: game_status::GameStatus,
    /// The saves of a server's settings still on their way as its settings
    /// were closed, by server: as many answers belong to no open page.
    saves_left: HashMap<String, usize>,
    /// The status to give back to an account that isn't on now.
    game_kept: Option<GameBefore>,
    /// New Channel Alerts: the server channels already listed, once the
    /// first list filled it.
    known_channels: Option<std::collections::HashSet<String>>,
    /// Voice Watch: where everyone was in voice at the last list.
    voice_seen: Option<std::collections::HashMap<String, voice_watch::Seen>>,
    last_selected: HashMap<Navigation, String>,
    /// A conversation showed since the start or the account came, so a chat
    /// window holds back no other ([`Self::open_window_room`]).
    window_room_shown: bool,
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
    /// The invitation to speak told of last: its stage, and the time its
    /// request has. None once it's answered or taken back.
    speak_invited: Option<(String, u64)>,
    /// The event of the stage this account ended, which Discord ends with
    /// it, until its update comes: leaving meanwhile doesn't ask about it.
    ended_event: Option<String>,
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
    /// What the last [`Action::MentionQuery`] worked out to know whether to
    /// search, for the window to show rather than work it out again.
    mentions_found: Option<Vec<Candidate>>,
    /// Message Burst: where and when this account last sent a message.
    burst_from: Option<(String, std::time::Instant)>,
    /// Undo Send: the messages it holds.
    sendguard: sendguard_hold::Sendguard,
    /// Undo Moderation Actions: what can be undone.
    mod_undo: mod_undo::ModUndo,
    /// Who joins and leaves the servers this account moderates.
    server_watch: server_watch::ServerWatch,
    /// What the composers hold beside their drafts, as it's kept on disk.
    unfinished: unfinished::Kept,
    /// Scheduled Messages: what keeps the account's queue this window's.
    scheduled_hold: scheduled::Hold,
    /// A conversation to open once it's listed, such as a DM just started.
    pending_open: Option<String>,
    /// What closed a moment ago, to show at once if it opens again.
    put_aside: put_aside::PutAside,
    /// Held while the inbox's messages asked for are wanted: the backend
    /// asks for no more chats once it's let go of ([`chat::Wanted`]).
    inbox_wait: Option<chat::Wait>,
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
    /// The number of the last change to an event sent, and of Start Event's
    /// in the channel list: an answer is for what sent it alone.
    event_asks: u64,
    event_start_ask: u64,
    /// The server whose tag's card opened last: only its answer is kept.
    tag_asked: Option<String>,
    /// What Relationship Notifier compares each snapshot with.
    relationships: relationships::Watch,
    /// When Anti-Disconnect last joined again, in ms.
    rejoined_at: u64,
    /// Since when Anti-Disconnect waits for Discord's own connection before
    /// it joins again, in ms; none while it doesn't.
    rejoin_waits: Option<u64>,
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
    /// The call going on was asked to be left, so however it ends it isn't
    /// joined again; until the next one connects.
    left_on_purpose: bool,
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
    /// The paced jobs that move people, going on and waiting: the names of
    /// those left out of each, as they may not go there.
    move_jobs: std::collections::VecDeque<Vec<String>>,
    /// The names of those left out of the group being moved now.
    move_refused: Vec<String>,
    /// The notice the last moves gave.
    move_notice: Option<String>,
    /// How many Delete all DMs runs started, the last one's number.
    wipe_run: u64,
    /// The same for Delete my messages in servers: the account whose run
    /// left was looked for, and the last count's or run's number.
    servers_asked: Option<String>,
    servers_run: u64,
    /// A DM with a friend is starting, to open once it has.
    starting_dm: bool,
    /// Who [`Action::CallPerson`] asks to call, by id, once their DM opens:
    /// another DM opening first rings nobody.
    pending_call: Option<String>,
    /// What [`Action::MessageFromProfile`] sends once its DM opens.
    pending_message: Option<PendingMessage>,
    /// Those that couldn't go, by person, until their DM's composer has them.
    unsent_messages: Vec<(String, String)>,
    /// Programs' questions taken away unanswered, which still hear no.
    invites_unanswered: Vec<u64>,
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
    /// Where the person chose a long message is cut: its room, its text as
    /// it was then, and the cuts, which go for no other text.
    chosen_cuts: Option<(String, String, Vec<usize>)>,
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
    /// Why a file wasn't saved, since one was last asked for: the notice
    /// saying so stays as others of Save All Attachments come.
    save_error: Option<String>,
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
    /// The server and readers of the member list on screen, as it came: see
    /// [`Shown::readers`].
    readers: Option<(String, String)>,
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
    /// The server and Discord's id for who can read the channel, which go
    /// with `members`: Discord has one list for all the channels with the
    /// same, and so do these, the last that came.
    readers: Option<(String, String)>,
}

/// Discord channels whose last view is kept, as many as the Discord side
/// keeps loaded.
const SHOWN: usize = discord::KEPT_CHANNELS;
/// How long after a call ended its threads and videos have gone, and the
/// memory they left goes back to the system.
const CALL_SETTLES: std::time::Duration = std::time::Duration::from_secs(5);
/// How long after the picture viewer closed its pictures have gone, and the
/// memory they left goes back to the system.
const VIEWER_SETTLES: std::time::Duration = std::time::Duration::from_secs(5);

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
        let undoable = self.mod_undo_before(&action);
        let mut effects = self.dispatch_action(action);
        if let Some(before) = undoable {
            self.mod_undo_note(&before, &effects);
        }
        effects.extend(self.settle_split());
        effects.extend(self.send_pending_message());
        effects.extend(self.refuse_unanswered());
        effects.extend(self.show_panel_profile());
        if !composing {
            effects.extend(self.request_pictures());
            effects.extend(self.request_link_cards());
        }
        self.note_own_removals(&effects);
        self.settle_behind(&mut effects);
        self.sendguard_keep(&mut effects);
        self.settle_unfinished_edit();
        let unfinished = self.note_unfinished(&effects);
        effects.extend(unfinished);
        effects
    }

    pub fn apply(&mut self, event: Event) -> Vec<Effect> {
        let mut effects = self.apply_event(event);
        self.settle_behind(&mut effects);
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
        effects.extend(self.settle_split());
        effects.extend(self.send_pending_message());
        effects.extend(self.refuse_unanswered());
        effects.extend(self.show_panel_profile());
        effects.extend(self.refresh_profiles(profiles::REFRESH_AFTER));
        effects.extend(self.request_pictures());
        effects.extend(self.request_link_cards());
        effects.extend(self.ask_call_profiles());
        self.note_own_removals(&effects);
        self.settle_unfinished_edit();
        let unfinished = self.note_unfinished(&effects);
        effects.extend(unfinished);
        effects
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
        // The channels with the same readers show this list, the latest,
        // rather than one each: 20 of them held 20 copies of everyone.
        if let (Some(Ok(_)), Some(readers)) = (&self.state.members, &self.readers) {
            for shown in &mut self.shown {
                if shown.readers.as_ref() == Some(readers) {
                    shown.members.clone_from(&self.state.members);
                }
            }
        }
        self.shown.push(Shown {
            room,
            messages: Arc::new(shelved(&self.state.messages)),
            members: self.state.members.clone(),
            readers: self.readers.clone(),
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
