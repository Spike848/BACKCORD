//! What a network tells the window: the `Event`s that
//! `Application::apply` takes in.

use super::*;

pub enum Event {
    /// Auto-bump's status changed; see [`AutoBumpStatus`].
    AutoBump(AutoBumpStatus),
    /// A bot answered an interaction with a form, as Discord sent it, with
    /// the interaction's `nonce`.
    InteractionModal(serde_json::Value),
    /// Discord or the bot refused the interaction with this nonce, and why,
    /// in words to show.
    InteractionFailed {
        nonce: String,
        reason: String,
    },
    /// The bot answered the interaction with this nonce.
    InteractionSucceeded(String),
    /// Discord took the interaction with this nonce but said nothing more of
    /// it in time, as across a reconnect.
    InteractionSettled(String),
    /// Discord passed the interaction with this nonce to its app, which gave
    /// it `id`: the answer's message names it in `interaction_metadata`
    /// ([`ChatMessage::interaction`]), which ends a command's "Sending
    /// command…" row.
    InteractionCreated {
        nonce: String,
        id: String,
    },
    /// The commands of `room`'s indexes, its server's or DM's merged with
    /// the account's own, or why they couldn't be fetched. Which of them
    /// the person may use there is `Application::slash_commands`'s to say.
    CommandIndex {
        room: String,
        index: Result<Arc<CommandIndex>, String>,
    },
    /// A server's command index is out of date, and those of the DMs with
    /// its bots, or with none every index: the next use asks again.
    CommandIndexChanged {
        guild: Option<String>,
    },
    /// An app's choices for the option being typed, for the autocomplete
    /// with this nonce, the newest, as Discord sent them: `{name, value}`
    /// each.
    AutocompleteChoices {
        nonce: String,
        choices: serde_json::Value,
    },
    /// The GIF picker's home, or why it couldn't load; like the next two,
    /// with GIF Provider's choice it was asked of, none for Discord's.
    GifCategories {
        provider: Option<crate::image_extras::GifProvider>,
        result: Result<(Vec<GifCategory>, Option<Gif>), String>,
    },
    /// GIFs for a search, or with `None` those trending, or why not.
    Gifs {
        provider: Option<crate::image_extras::GifProvider>,
        query: Option<String>,
        result: Result<Vec<Gif>, String>,
    },
    GifSuggestions {
        provider: Option<crate::image_extras::GifProvider>,
        query: String,
        terms: Vec<String>,
    },
    /// The account's favourite GIFs, all of them, as fetched or as another
    /// client changed them; or why they couldn't be fetched.
    FavoriteGifs(Result<Vec<FavoriteGif>, String>),
    /// The favourite GIFs as BACKCORD last saw them, to show until Discord's
    /// come.
    KeptFavoriteGifs(Vec<FavoriteGif>),
    /// The Discord servers and channels the account used, by id, as fetched
    /// or as another client counted them; or why they couldn't be fetched.
    PlacesUsed(Result<Vec<(String, PlaceUses)>, String>),
    /// The app commands the account used, by Discord's key for each, as
    /// fetched or as another client counted them; or why they couldn't be
    /// fetched.
    CommandsUsed(Result<Vec<(String, PlaceUses)>, String>),
    /// The account's favourite emoji and the emoji it uses, as fetched or as
    /// another client changed them.
    DiscordEmojis(DiscordEmojis),
    /// A GIF's picture, or none when it failed.
    GifPicture {
        url: String,
        picture: Option<Arc<Picture>>,
    },
    /// Discord's default sticker packs, or why they couldn't be fetched.
    StickerPacks(Result<Vec<StickerCollection>, String>),
    /// The default sticker packs BACKCORD kept, to show until Discord's come.
    KeptStickerPacks(Vec<StickerCollection>),
    /// A sticker's picture for the picker's tile, or none when it failed.
    StickerPicture {
        url: String,
        picture: Option<Arc<Picture>>,
    },
    /// A sticker was sent, or why it couldn't be.
    StickerSent {
        room: String,
        result: Result<(), String>,
    },
    Voice(voice::State),
    /// A profile [`DiscordCommand::Profile`] asked for, or why Discord didn't
    /// give it; with the room it was asked for in, whose server's profile it
    /// is. None for this account's main one, which its editor read.
    Profile {
        room: Option<String>,
        user: String,
        result: Result<Profile, String>,
    },
    /// The badges of a profile [`Event::Profile`] brought, now with the levels
    /// their tooltips show, which Discord answers after the profile.
    BadgeLevels {
        user: String,
        badges: Vec<ProfileBadge>,
    },
    /// The layers of a profile effect a [`Profile::effect`] names.
    ProfileEffect(Arc<ProfileEffect>),
    /// The layers of the frame of `user`'s profile, which the shop
    /// described after [`Event::Profile`] came.
    ProfileFrame {
        user: String,
        frame: Arc<[ProfileFrameLayer]>,
    },
    /// The Activity panel's feed, in Discord's order; empty if it can't be had.
    ActivityFeed(Arc<[FeedEntry]>),
    /// It's time to ask for the Activity panel's feed again.
    ActivityFeedDue,
    /// The link [`DiscordCommand::ActivityButton`] asked for.
    ActivityButton(String),
    /// How joining an invite's game went, by the invite's message.
    GameJoined {
        invite: Arc<GameInvite>,
        result: Result<GameJoin, String>,
    },
    /// Asking to join didn't go.
    AskedToJoin(String),
    /// How a Listen Along went, by the invite's message when it came from
    /// a card.
    ListenedAlong {
        message: Option<String>,
        result: Result<ListenAlong, String>,
    },
    /// Inviting to listen along didn't go.
    ListenInviteFailed(String),
    /// What Discord answered [`DiscordCommand::DeveloperToolsDev`], under its key.
    DeveloperToolsDev {
        key: String,
        body: Result<serde_json::Value, String>,
    },
    /// What [`DiscordCommand::ChannelExtrasRead`] read, under its key.
    ChannelExtrasRead {
        key: String,
        body: Result<serde_json::Value, String>,
    },
    /// How [`DiscordCommand::Hypesquad`] went: the house asked for, and
    /// what Discord said when it refused.
    HypesquadSet {
        house: Option<u8>,
        error: Option<String>,
    },
    /// What Discord answered a [`DiscordCommand::Games`]: the games found
    /// or named, without those it doesn't know, or why not.
    Games {
        ask: GameAsk,
        games: Result<Vec<GameInfo>, String>,
    },
    /// The answer to [`DiscordCommand::ActivityPeople`].
    ActivityPeople {
        room: String,
        people: Arc<[FeedPerson]>,
    },
    /// The wishlist [`DiscordCommand::Wishlist`] asked for, as it turned out.
    Wishlist {
        id: String,
        wishlist: Wishlist,
    },
    /// How [`DiscordCommand::Wardrobe`] went, when nothing came of it.
    Wardrobe(Wardrobe),
    /// What [`DiscordCommand::Wardrobe`] found: what the account owns, then,
    /// once its far larger answer comes, what the shop sells.
    WardrobeOwned(Vec<Collectible>),
    WardrobeShop(Vec<Collectible>),
    /// What [`DiscordCommand::OwnBadges`] found.
    OwnBadges(OwnBadges),
    /// What [`DiscordCommand::RecentAvatars`] found.
    RecentAvatars(RecentAvatars),
    /// How [`DiscordCommand::DeleteRecentAvatar`] went.
    RecentAvatarDeleted {
        id: String,
        result: Result<(), String>,
    },
    /// What [`DiscordCommand::BoardGames`] found for `query`.
    BoardGames {
        query: String,
        games: Result<Vec<ProfileGame>, String>,
    },
    /// What [`DiscordCommand::FriendSuggestions`] found.
    FriendSuggestions(Result<Vec<FriendSuggestion>, String>),
    /// FRIEND_SUGGESTION_CREATE: Discord suggests someone else as a friend.
    FriendSuggested(FriendSuggestion),
    /// FRIEND_SUGGESTION_DELETE: it no longer suggests them, by user id.
    FriendSuggestionGone(String),
    /// How [`DiscordCommand::AnswerSuggestion`] went.
    SuggestionAnswered {
        user: String,
        add: bool,
        result: Result<(), String>,
    },
    /// What [`DiscordCommand::Badges`] found.
    Badges {
        user: Option<String>,
        result: BadgesAnswer,
    },
    /// How [`DiscordCommand::ArrangeBadges`] went.
    BadgesArranged(Result<(), String>),
    /// What [`DiscordCommand::ExplorePage`] found.
    /// `saved`: DISBOARD didn't answer, and these are the servers kept
    /// from before.
    ExplorePage {
        source: usize,
        result: Result<Vec<ExploreServer>, String>,
        saved: bool,
    },
    /// What [`DiscordCommand::ExploreInvite`] found: an invite's code, or
    /// none when the server offers no public one.
    ExploreInvite {
        guild: String,
        result: Result<Option<String>, String>,
    },
    /// What [`DiscordCommand::Membership`] found.
    Membership {
        server: String,
        result: Result<Membership, String>,
    },
    /// How [`DiscordCommand::SendMemberForm`] went: whether the account is
    /// in now, rather than waiting for the server's moderators.
    MemberFormSent {
        server: String,
        result: Result<bool, String>,
    },
    /// How [`DiscordCommand::AnswerOnboarding`] went.
    OnboardingAnswered {
        server: String,
        result: Result<(), String>,
    },
    /// How [`DiscordCommand::WithdrawApplication`] went.
    ApplicationWithdrawn {
        server: String,
        result: Result<(), String>,
    },
    /// A server's boosts, or why they didn't come.
    ServerBoosts {
        server: String,
        result: Result<ServerBoosts, String>,
    },
    /// This account's boosts changed, or with a server's id what that
    /// server's boosts are spent on.
    BoostsChanged(Option<String>),
    /// A server's Server Guide, none when it has none.
    ServerGuide {
        server: String,
        result: Result<Option<ServerGuide>, String>,
    },
    /// How [`DiscordCommand::Wear`] went.
    Worn {
        kind: CollectibleKind,
        result: Result<(), String>,
    },
    /// The address of `user`'s live stream's preview, or none yet.
    StreamPreview {
        user: String,
        url: Option<String>,
    },
    /// The board [`DiscordCommand::ProfileBoard`] named, with what Discord
    /// didn't say left as it was.
    ProfileBoard {
        user: String,
        widgets: Vec<ProfileWidget>,
    },
    /// What [`DiscordCommand::ProfileRecent`] found; nothing if Discord didn't say.
    ProfileRecent {
        user: String,
        recent: Vec<RecentActivity>,
    },
    /// The profile BACKCORD kept of someone [`DiscordCommand::Profile`] asked
    /// for, to show until [`Event::Profile`] comes.
    KeptProfile {
        user: String,
        profile: Profile,
    },
    /// Someone whose profile was fetched lately changed how they show, or
    /// this account anything of its own: what's open of it is out of date.
    ProfileChanged {
        user: String,
    },
    /// The colours of someone's profile [`DiscordCommand::CallProfiles`]
    /// fetched: its theme's two, or its own one.
    ProfileColours {
        user: String,
        theme: Option<[u32; 2]>,
        accent: Option<u32>,
    },
    /// Discord's servers, voice channels and who is in them.
    #[cfg(feature = "discord")]
    Discord(Arc<backcord_discord::service::Snapshot>),
    /// The video [`Command::PlayVideo`] plays, as it changes; none once it stops.
    Video(Option<Video>),
    /// The voice message [`Command::PlayVoiceMessage`] plays, as it
    /// changes; none once it stops.
    VoiceMessage(Option<VoicePlayback>),
    /// An image [`Command::ViewImage`] asked for, or why it can't show.
    Image {
        room: String,
        item: String,
        index: usize,
        picture: Result<Arc<Picture>, &'static str>,
    },
    /// A new message to notify the person of.
    Notify(Notification),
    /// The author's picture of the [`Event::Notify`] that comes next, which
    /// it waits for; and the end of that wait.
    NotifyPicture(String),
    NotifyDue(String),
    /// Every message of this account's that Discord doesn't have yet, as
    /// that changes.
    Unsent(Arc<Vec<UnsentMessage>>),
    /// A message this account sent in `room` failed to send: what it said.
    SendFailed {
        room: String,
        body: String,
    },
    /// The attachment's link [`DiscordCommand::AttachmentLink`] asked for,
    /// and what for.
    AttachmentLink(String, LinkUse),
    /// A message sent with [`SendOptions::report`] reached Discord, or
    /// didn't.
    SendEnded {
        report: u64,
        sent: bool,
        /// It failed, but Discord may have it: a try of it had no answer.
        unsure: bool,
    },
    /// A role's name, colour and the members known to have it.
    RoleMembers {
        room: String,
        role: String,
        name: String,
        color: Option<u32>,
        members: Vec<ChatMember>,
    },
    /// People to start a DM with, from Discord or from Matrix.
    People {
        query: String,
        discord: bool,
        people: Vec<Contact>,
    },
    /// The DM [`Command::StartDm`] asked for, by room id, or why it couldn't start.
    DmStarted(Result<String, String>),
    /// Whether [`DiscordCommand::OpenThread`] learned of the thread, which
    /// lists once the next snapshot comes, or why not.
    ThreadOpened {
        room: String,
        result: Result<(), String>,
    },
    /// Whether [`DiscordCommand::AddFriend`]'s request went: to whom, or why not.
    FriendAdded(Result<String, String>),
    /// [`DiscordCommand::Note`]'s note, empty for none, or why it didn't come.
    Note {
        user: String,
        result: Result<String, String>,
    },
    /// [`DiscordCommand::Inbox`]'s messages, or why they didn't come.
    Inbox {
        mentions: bool,
        filter: MentionFilter,
        result: Result<Vec<InboxMessage>, String>,
    },
    /// One of [`DiscordCommand::Inbox`]'s rooms answered, before the rest: its
    /// newest unread messages, the oldest first.
    InboxRoom {
        room: String,
        messages: Vec<InboxMessage>,
    },
    /// [`DiscordCommand::Peek`]'s messages, the oldest first, or why they
    /// didn't come.
    Peeked {
        room: String,
        result: Result<Vec<InboxMessage>, String>,
    },
    /// [`DiscordCommand::ForYou`]'s items, the newest first, or why they
    /// didn't come.
    ForYou(Result<Vec<ForYou>, String>),
    /// [`DiscordCommand::Bookmarks`]'s bookmarks, the newest first, or why
    /// they didn't come.
    Bookmarks(Result<Vec<Bookmark>, String>),
    /// [`DiscordCommand::KeptBookmarks`]'s messages; none when they can't be
    /// read now.
    #[cfg(feature = "discord")]
    KeptBookmarks {
        number: u64,
        kept: Option<Vec<Bookmark>>,
    },
    /// [`DiscordCommand::KeptShelf`]'s folders and pins; none when they can't
    /// be read now.
    #[cfg(feature = "discord")]
    KeptShelf {
        number: u64,
        kept: Option<crate::application::Shelf>,
    },
    /// [`DiscordCommand::KeptToDo`]'s searches and lists; none when they
    /// can't be read now.
    #[cfg(feature = "discord")]
    KeptToDo {
        number: u64,
        kept: Option<crate::application::ToDo>,
    },
    /// [`DiscordCommand::KeptScheduled`]'s queue; none when it can't be read
    /// now.
    #[cfg(feature = "discord")]
    KeptScheduled {
        number: u64,
        kept: Option<Vec<crate::application::ScheduledMessage>>,
    },
    /// Whether [`DiscordCommand::Bookmark`] bookmarked `item` (or took its
    /// bookmark away, as `saved` says), or why not.
    Bookmarked {
        item: String,
        saved: bool,
        due_at: Option<u64>,
        result: Result<(), String>,
    },
    /// SAVED_MESSAGE_CREATE or SAVED_MESSAGE_DELETE: the message `item` was
    /// bookmarked or given a reminder (`saved`), or that was taken away,
    /// here or on another of the account's devices.
    SavedMessage {
        item: String,
        saved: Option<Bookmark>,
    },
    /// Whether [`DiscordCommand::SetNote`] or [`DiscordCommand::SetNickname`]
    /// saved it, or why not.
    PersonSaved(Result<(), String>),
    /// As [`Event::PersonSaved`], for the member `user` a dialog changed.
    MemberSaved {
        user: String,
        result: Result<(), String>,
    },
    /// Whether [`DiscordCommand::SetCustomStatus`] changed it, or why not,
    /// for what asked for it.
    CustomStatusSet(StatusFrom, Result<(), String>),
    /// Whether [`DiscordCommand::SetStatus`] changed it, or why not.
    StatusSet(Result<(), String>),
    /// Whether [`DiscordCommand::ShowGame`] changed it, or why not.
    ShowGameSet {
        /// What it was to change to.
        shown: bool,
        result: Result<(), String>,
    },
    /// Whether [`DiscordCommand::Privacy`] changed them, or why not.
    PrivacySet(Result<(), String>),
    /// Whether [`DiscordCommand::SoundboardVolume`] changed it, or why not.
    SoundboardVolumeSet(Result<(), String>),
    /// Whether [`DiscordCommand::SaveSound`] saved the sound, by its name.
    SoundSaved {
        name: String,
        result: Result<(), String>,
    },
    /// Whether [`DiscordCommand::HideStreamPreviews`] changed it, or why not.
    StreamPreviewsSet(Result<(), String>),
    /// Whether [`DiscordCommand::ClipsVoice`] changed it, or why not.
    ClipsVoiceSet(Result<(), String>),
    /// [`DiscordCommand::SoundCatalog`]'s sounds, in groups as the
    /// soundboard shows them, or why they didn't come.
    SoundCatalog(Result<Arc<[crate::voice::SoundGroup]>, String>),
    /// Whether [`DiscordCommand::SetJoinSound`] changed it, or why not.
    JoinSoundSet(Result<(), String>),
    /// [`DiscordCommand::Unlink`] forgot the account.
    DiscordUnlinked,
    /// The Discord accounts kept to switch to.
    SavedAccounts(Vec<SavedAccount>),
    /// The Discord accounts Discord signed out of this device, for the
    /// sign-in screen to offer again.
    SignedOutAccounts(Vec<SignedOutAccount>),
    /// [`DiscordCommand::Switch`] put another account in place, which
    /// connects when `restart`; else the sign-in shows.
    AccountSwitched {
        restart: bool,
        /// Why the switch didn't happen, in English, to say once the
        /// account it stayed on is back.
        failed: Option<String>,
    },
    /// [`DiscordCommand::Pins`]'s messages, the latest pinned first, or why
    /// they didn't come.
    Pins {
        room: String,
        result: Result<Vec<ChatMessage>, String>,
    },
    /// Discord didn't unpin `item`, as an [`Event::RoomError`] says: it's
    /// still pinned.
    UnpinRefused {
        room: String,
        item: String,
    },
    /// [`DiscordCommand::StartThread`]'s thread, by room id, in the channel
    /// `room`, or why it didn't start.
    ThreadStarted {
        room: String,
        result: Result<String, String>,
    },
    /// [`DiscordCommand::PostInForum`]'s post, by room id, in the forum
    /// `room`, or why it wasn't made.
    ForumPosted {
        room: String,
        result: Result<String, String>,
    },
    /// [`DiscordCommand::Threads`]'s page, and whether Discord has more
    /// after it, or why it didn't come.
    Threads {
        room: String,
        query: Option<String>,
        offset: u32,
        result: Result<(Vec<ListedThread>, bool), String>,
        /// In a forum, its posts' first messages.
        starters: PostStarters,
    },
    /// [`DiscordCommand::Posts`]'s first messages in the forum `room`, or
    /// why they didn't come, with the `posts` it asked for.
    Posts {
        room: String,
        posts: Vec<String>,
        result: Result<PostStarters, String>,
    },
    /// What [`DiscordCommand::Search`] came to, or why it couldn't search.
    Found {
        place: String,
        query: String,
        sort: SearchSort,
        offset: u32,
        result: Result<Searched, String>,
    },
    /// What [`DiscordCommand::MediaWall`] came to, or why it couldn't look.
    MediaWall {
        place: String,
        query: String,
        offset: u32,
        result: Result<WallFound, String>,
    },
    /// What [`DiscordCommand::SearchKept`] found on this computer: how many
    /// in all, the first of them, their files by name alone, the words
    /// looked for, and what only the text of files has.
    FoundKept {
        place: String,
        query: String,
        sort: SearchSort,
        total: u32,
        hits: Vec<SearchHit>,
        words: String,
        files: FilesFound,
    },
    /// The open Discord channel's topic, when it opens and when it changes;
    /// none when it has none.
    Topic {
        room: String,
        topic: Option<Arc<Topic>>,
    },
    /// The group [`DiscordCommand::AddToGroup`] made or added to, by room id,
    /// or why it couldn't.
    GroupChanged(Result<String, String>),
    /// A Discord channel's settings [`DiscordCommand::ChannelSettings`]
    /// asked for, by its room id, or why they didn't come.
    ChannelLoaded {
        room: String,
        result: Result<ChannelSettings, String>,
    },
    /// Whether Discord made, changed or deleted the channel a dialog asked
    /// it to: the room id of one it made, or why it didn't.
    ChannelSaved(Result<Option<String>, String>),
    /// Whether Discord published the message [`DiscordCommand::Publish`]
    /// asked it to, or why not.
    Published(Result<(), String>),
    /// Whether Discord followed the announcement channel
    /// [`DiscordCommand::FollowAnnouncements`] asked it to, or why not.
    FollowedAnnouncements(Result<(), String>),
    /// The voice regions [`DiscordCommand::VoiceRegions`] asked for, by
    /// server id; none when Discord didn't say.
    VoiceRegions {
        server: String,
        regions: Vec<VoiceRegion>,
    },
    /// Whether Discord took a forum's tags, by the forum's room id, or why
    /// not.
    ForumTagsSaved {
        room: String,
        result: Result<(), String>,
    },
    /// Whether Discord took a [`DiscordCommand::ChangeOverwrites`], or why
    /// not.
    OverwritesChanged {
        room: String,
        result: Result<(), String>,
    },
    /// The members [`DiscordCommand::OverwriteNames`] asked about, named.
    OverwriteNames {
        room: String,
        members: Vec<RoleMember>,
    },
    /// This account's profile in a Discord server, by its server id, or
    /// its main profile, as [`DiscordCommand::OwnProfile`] asked, or why
    /// Discord didn't give it.
    OwnProfile {
        server: Option<String>,
        result: Result<OwnProfile, String>,
    },
    /// The picture [`DiscordCommand::ProfilePicture`] read, from `path`, or
    /// why it can't be one.
    ProfilePicture {
        kind: ProfilePicture,
        path: PathBuf,
        result: Result<PickedPicture, String>,
    },
    /// Whether Discord took the change to this account's profile in a
    /// server, or its main one, or why not.
    ProfileSaved {
        server: Option<String>,
        result: Result<(), String>,
    },
    /// Discord holds a request back until this account confirms with
    /// two-factor authentication, by one of `methods` in Discord's order;
    /// [`DiscordCommand::FinishMfa`] or [`DiscordCommand::CancelMfa`]
    /// answers it by `id`.
    MfaRequired {
        id: u64,
        methods: Vec<MfaMethod>,
    },
    /// Whether Discord took a confirmation, or why not; the prompt stays
    /// open for another try when it didn't.
    MfaFinished {
        id: u64,
        result: Result<(), String>,
    },
    /// Where Discord texted a code for a prompt, or why it didn't.
    MfaTexted {
        id: u64,
        result: Result<String, String>,
    },
    /// Whether Discord made the change [`DiscordCommand::Stage`] asked on
    /// the stage `room`.
    StageChanged {
        room: String,
        change: StageChange,
        result: Result<(), String>,
    },
    /// The devices signed in to this account, as
    /// [`DiscordCommand::Devices`] asked, or why Discord didn't list them.
    Devices(Result<Vec<Device>, String>),
    /// Whether Discord signed out the devices
    /// [`DiscordCommand::LogOutDevices`] named.
    DevicesLoggedOut {
        hashes: Vec<String>,
        result: Result<(), String>,
    },
    /// Whether another account has `username`.
    UsernameChecked {
        username: String,
        taken: Result<bool, String>,
    },
    /// What Discord answered [`DiscordCommand::ChangeAccount`] with.
    AccountChanged(Result<AccountAnswer, String>),
    /// What Discord answered [`AccountChange::AcceptAgreements`] with, which
    /// no dialog of My Account sent.
    AgreementsAccepted(Result<(), String>),
    /// The account as [`DiscordCommand::AccountInfo`] read it.
    AccountInfo(Result<AccountInfo, String>),
    /// The account's standing, as [`DiscordCommand::Standing`] read it.
    Standing(Result<Standing, String>),
    /// What Discord answered a [`DiscordCommand::Data`] with.
    Data(DataAnswer),
    /// What Discord answered a [`DiscordCommand::Report`] with.
    Report(ReportAnswer),
    /// What Discord answered a [`DiscordCommand::Linked`] with.
    Linked(LinkedAnswer),
    /// What Discord answered a [`DiscordCommand::Family`] with, or that a
    /// link of Family Center's may have changed.
    Family(FamilyAnswer),
    /// What Discord answered a [`DiscordCommand::Inventory`] with.
    Inventory(InventoryAnswer),
    /// What Discord answered a [`DiscordCommand::Billing`] with.
    Billing(BillingAnswer),
    /// What Discord answered a [`DiscordCommand::Shop`] with.
    Shop(ShopAnswer),
    /// What Discord answered a [`DiscordCommand::AppDirectory`] with.
    AppDirectory(DirectoryAnswer),
    /// What Discord answered a [`DiscordCommand::AppPurchase`] with.
    AppPurchase(AppPurchaseAnswer),
    /// What Discord answered a [`DiscordCommand::Quests`] with, or told of
    /// quests itself.
    Quests(crate::quests::QuestAnswer),
    /// What came of a [`DiscordCommand::BadgeFarm`].
    BadgeFarm(crate::badge_farm::FarmAnswer),
    /// How a henchman of [`DiscordCommand::Henchmen`] stands.
    Henchmen(crate::henchmen::HenchAnswer),
    /// What came of a [`DiscordCommand::Identity`].
    Identity(crate::identity::IdentityAnswer),
    /// A page of a Discord server's settings, by its server id, as
    /// [`DiscordCommand::ServerSettings`] asked, or why Discord didn't give
    /// it.
    ServerSettingsLoaded {
        server: String,
        section: SettingsSection,
        result: Result<ServerSettingsPage, String>,
    },
    /// The picture [`DiscordCommand::ServerPicture`] read, from `path`, or
    /// why it can't be one.
    ServerPicture {
        kind: ServerPicture,
        path: PathBuf,
        result: Result<PickedPicture, String>,
    },
    /// A Discord server's settings changed, by its server id, as
    /// GUILD_UPDATE gives them, for its open settings to follow.
    ServerSettingsChanged {
        server: String,
        settings: Box<GuildSettings>,
    },
    /// What a page of a server's settings lists changed elsewhere, without
    /// what it now has: an open one asks again
    /// ([`DiscordCommand::FollowServerSettings`]).
    ServerSettingsStale {
        server: String,
        section: SettingsSection,
    },
    /// The page Discord took the change to a server's settings on, as it
    /// now stands, or why Discord didn't take it.
    ServerSettingsSaved {
        server: String,
        result: Result<ServerSettingsPage, String>,
    },
    /// A role was made or changed elsewhere, or by this account, as
    /// GUILD_ROLE_CREATE and GUILD_ROLE_UPDATE give it, for an open Roles
    /// to follow; its member count isn't known.
    ServerRoleChanged {
        server: String,
        role: Box<RoleDetail>,
    },
    ServerRoleDeleted {
        server: String,
        role: String,
    },
    /// A sound was added to a server or changed, here or elsewhere, for an
    /// open Soundboard to follow; who added it is known by id alone.
    ServerSoundChanged {
        server: String,
        sound: Box<ServerSound>,
    },
    ServerSoundDeleted {
        server: String,
        sound: String,
    },
    /// Every sound a server has, as several changed at once or a call asked
    /// for them, for an open Soundboard to follow.
    ServerSounds {
        server: String,
        sounds: Vec<ServerSound>,
    },
    /// A thread was deleted, for a list of threads or a forum that holds it
    /// among the archived ones, which the snapshot may never have had.
    ThreadDeleted {
        room: String,
    },
    /// Bans Discord sent for [`BansAction::More`] or [`BansAction::Search`],
    /// or why not.
    BansLoaded {
        server: String,
        searched: bool,
        result: Result<Vec<Ban>, String>,
    },
    /// The audit log page [`DiscordCommand::AuditLog`] asked for, or why
    /// Discord didn't send it.
    AuditLogLoaded {
        server: String,
        query: AuditQuery,
        result: Result<AuditLog, String>,
    },
    /// The members [`DiscordCommand::Members`] asked for, and how many
    /// match in all, or why Discord didn't send them.
    MembersFound {
        server: String,
        query: MembersQuery,
        result: Result<(Vec<ListedMember>, Option<u64>), String>,
    },
    /// Discord is indexing the server before it can search its members.
    MembersIndexing {
        server: String,
        query: MembersQuery,
    },
    /// What [`DiscordCommand::ModView`] found of a member: them as the
    /// member search lists them (none when it doesn't find them), and their
    /// newest messages in the server; or why not.
    ModViewLoaded {
        server: String,
        user: String,
        member: Result<Option<ListedMember>, String>,
        messages: Result<ModViewMessages, String>,
    },
    /// How many of [`DiscordCommand::MembersBulk`]'s members Discord took
    /// it for, those it refused, by id, and why, for the first of them.
    MembersBulkDone {
        server: String,
        action: BulkAction,
        succeeded: usize,
        failed: Vec<String>,
        why: Option<String>,
    },
    /// How many [`DiscordCommand::Prune`] counted, or kicked, or why not.
    Pruned {
        server: String,
        days: u8,
        roles: Vec<String>,
        prune: bool,
        result: Result<Option<u64>, String>,
    },
    /// What [`DiscordCommand::MembersByList`] found for its entries, or why
    /// not.
    MembersListed {
        server: String,
        entries: Vec<String>,
        result: Result<MemberLookup, String>,
    },
    /// A server's webhooks after a change, or why it failed.
    WebhooksLoaded {
        server: String,
        result: Result<Vec<Webhook>, String>,
    },
    /// A server's apps, for Bots and Apps, or why they couldn't be listed
    /// or one removed.
    ServerAppsLoaded {
        server: String,
        result: Result<Vec<ServerApp>, String>,
    },
    /// An app's commands and their permissions, by the application's id,
    /// or why they couldn't be had or saved.
    AppCommandsLoaded {
        server: String,
        app: String,
        result: Result<AppCommands, String>,
    },
    /// A channel's invites and webhooks, by its room id, or why they
    /// couldn't be listed or changed.
    ChannelInvitesLoaded {
        room: String,
        result: Result<Vec<ServerInvite>, String>,
    },
    ChannelWebhooksLoaded {
        room: String,
        result: Result<Vec<Webhook>, String>,
    },
    /// A tab of a server's Server Insights, or why it couldn't be read.
    InsightsLoaded {
        server: String,
        tab: InsightsTab,
        result: Result<Box<Insights>, String>,
    },
    /// A tab of a server's applications to join, with how many it has,
    /// or why it failed.
    ApplicationsLoaded {
        server: String,
        status: ApplicationStatus,
        result: Result<(Vec<JoinRequest>, u64), String>,
    },
    /// A server's soundboard sounds after a change, or why it failed.
    SoundsLoaded {
        server: String,
        result: Result<Vec<ServerSound>, String>,
    },
    /// What Discord made, when it wouldn't list the rest after: the page
    /// that asked, by its server or a channel's room id, adds it.
    Made {
        place: String,
        made: Box<Made>,
    },
    /// A server's invites again, or why not.
    InvitesLoaded {
        server: String,
        result: Result<Vec<ServerInvite>, String>,
    },
    /// Whether Discord revoked an invite.
    InviteRevoked {
        server: String,
        code: String,
        result: Result<(), String>,
    },
    /// When a server's paused invites and DMs now resume, or why Discord
    /// didn't pause or resume them.
    ServerPaused {
        server: String,
        result: Result<(Option<u64>, Option<u64>), String>,
    },
    /// How many of a server's members are online, and whether Discover lists
    /// it, as [`DiscordCommand::ServerPreview`] asked for the card of one of
    /// its emoji; or why Discord didn't answer.
    ServerPreview {
        server: String,
        result: Result<ServerPreview, String>,
    },
    /// What a server tag's card shows of the server it's from, as
    /// [`DiscordCommand::TagServer`] asked.
    TagServer {
        server: String,
        result: TagServerAnswer,
    },
    /// Whether what Emoji asked of Discord went, uploading or not, and the
    /// server's emoji after it, when Discord sent them.
    EmojisChanged {
        server: String,
        upload: bool,
        result: Result<(), String>,
        emojis: Option<Vec<ServerEmoji>>,
    },
    /// The same for Stickers: `form` for an upload or an edit.
    StickersChanged {
        server: String,
        form: bool,
        result: Result<(), String>,
        stickers: Option<Vec<ServerSticker>>,
    },
    /// A server's stickers changed, as GUILD_STICKERS_UPDATE gives them,
    /// for an open Stickers.
    ServerStickers {
        server: String,
        stickers: Vec<ServerSticker>,
    },
    /// What [`DiscordCommand::Automod`] did: the rule as Discord now has
    /// it (none once deleted), or why Discord refused.
    AutomodDone {
        server: String,
        did: AutomodDid,
        result: Result<Option<Box<AutomodRule>>, String>,
    },
    /// Whether Discord lifted a user's ban, or why not.
    Unbanned {
        server: String,
        user: String,
        result: Result<(), String>,
    },
    /// Someone left a server, was kicked or was banned, as
    /// GUILD_MEMBER_REMOVE says: Members in its settings and the people
    /// found by name leave them out.
    MemberLeft {
        server: String,
        user: String,
    },
    /// Someone but this account joined a server, as GUILD_MEMBER_ADD says:
    /// their name, and when, in Unix milliseconds.
    MemberJoined {
        server: String,
        user: String,
        name: String,
        joined: u64,
    },
    /// A kick, a ban, a timeout or something AutoMod did was just written
    /// in a server's audit log.
    Moderated {
        server: String,
        log: Box<AuditLog>,
    },
    /// How far [`DiscordCommand::MakeRooms`] is: how many channels were
    /// made, those that weren't, and whether it ended, stopped or not.
    RoomsMade {
        server: String,
        done: usize,
        failed: Vec<RoomNotMade>,
        ended: bool,
    },
    /// How [`DiscordCommand::ServerBackup`] went, or why it didn't.
    ServerBackupDone {
        server: String,
        work: BackupWork,
        result: Result<BackupDone, String>,
    },
    /// An application to join a server was made, reviewed or taken back
    /// anywhere, as GUILD_JOIN_REQUEST_* say, for an open Member
    /// Applications to follow: the tab it's on now, none once it's gone,
    /// and itself when Discord gave it.
    ApplicationChanged {
        server: String,
        id: String,
        status: Option<ApplicationStatus>,
        request: Option<Box<JoinRequest>>,
        /// It was just made.
        created: bool,
    },
    /// Someone was banned elsewhere, or unbanned, as GUILD_BAN_ADD and
    /// GUILD_BAN_REMOVE say, for an open Bans to follow.
    ServerBan {
        server: String,
        ban: Box<Ban>,
        banned: bool,
    },
    /// The members [`RoleAction::Members`] found holding a role, or why
    /// not.
    RoleHolders {
        server: String,
        role: String,
        result: Result<Vec<RoleMember>, String>,
        /// How many hold it, after a change to them.
        count: Option<u64>,
    },
    /// Discord refused to give a role to members (`added`), or to take it
    /// from one, and why.
    RoleMembersRefused {
        server: String,
        role: String,
        members: Vec<String>,
        added: bool,
        why: String,
    },
    /// What [`RoleAction::Check`] found, or why it didn't.
    RoleChecked {
        server: String,
        ask: super::RoleCheckAsk,
        result: Result<Box<super::RoleCheck>, String>,
    },
    /// A role's Linked Roles requirements, in their groups (a member meets
    /// any one group in full), or why not.
    RoleLinks {
        server: String,
        role: String,
        result: Result<Vec<Vec<RoleLink>>, String>,
    },
    /// The members [`RoleAction::FindMembers`] found for a text.
    RoleCandidates {
        server: String,
        query: String,
        members: Vec<RoleMember>,
    },
    /// Why [`RoleAction::FindMembers`] found nobody: it wasn't answered.
    RoleFindFailed {
        server: String,
        query: String,
        why: String,
    },
    /// The members [`RoleAction::FindHolders`] found holding a role, or why
    /// not.
    RoleSearched {
        server: String,
        role: String,
        query: String,
        result: Result<Vec<RoleMember>, String>,
    },
    /// Whether Discord unfriended or blocked someone or took a friend request
    /// off, by their user id, or closed a DM, by its room id, or why not.
    Removed {
        place: String,
        result: Result<(), String>,
    },
    /// Whether this account left a Discord server or group DM, by its
    /// server or room id, or why not.
    Left {
        place: String,
        result: Result<(), String>,
    },
    /// How many Discord group DMs [`DiscordCommand::LeaveGroups`] left, or
    /// why it didn't.
    GroupsLeft(Result<usize, String>),
    /// How many of Bulk Actions' steps Discord took, and how many it
    /// didn't.
    /// How many emoji and stickers [`DiscordCommand::CopyExpressions`]
    /// added, and why each other wasn't.
    ExpressionsCopied {
        added: usize,
        failed: Vec<String>,
    },
    /// How Delete all DMs goes.
    WipedDms(crate::application::WipeReport),
    /// How a count of this account's messages in servers goes.
    CountedInServers(crate::application::ServerCounts),
    /// How Delete my messages in servers goes.
    WipedServers(crate::application::ServerReport),
    MassDone {
        done: usize,
        failed: usize,
    },
    ClosedFound {
        hits: Vec<crate::application::ClosedHit>,
        /// How many of the DMs couldn't be looked in.
        missed: usize,
        ended: bool,
    },
    /// Whether Discord took a [`DiscordCommand::RemoveFromGroup`] or
    /// [`DiscordCommand::MakeGroupOwner`], by the group's room id and the
    /// user's id, or why not.
    GroupMemberChanged {
        room: String,
        user: String,
        result: Result<(), String>,
    },
    /// How Cancella tutto goes in a DM or server: how many of this
    /// account's messages it deleted so far, and once it `ended`, why it
    /// stopped early, if it did.
    DeletedAll {
        place: String,
        deleted: u32,
        ended: bool,
        error: Option<String>,
    },
    /// How a run of Solo media or Solo testo goes in the chat `room`: how
    /// many messages it deleted so far, and once it `ended`, the newest
    /// message it read, whether it read all it was to read, and why it
    /// stopped early, if it did.
    AutoPurged {
        room: String,
        mode: crate::auto_purge::PurgeMode,
        deleted: u32,
        ended: bool,
        newest: Option<String>,
        whole: bool,
        error: Option<String>,
    },
    /// How Backy Scanner's selective purge goes: how many of the messages
    /// listed it deleted and skipped so far, and once it `ended`, why it
    /// stopped early, if it did.
    PurgedSent {
        deleted: u32,
        skipped: u32,
        ended: bool,
        error: Option<String>,
    },
    /// How a paced bulk action ([`DiscordCommand::Paced`]) goes: of its
    /// `total` steps, how many went and how many failed so far, and about
    /// how many seconds the rest take, once that can be told.
    PacedProgress {
        kind: PacedKind,
        done: usize,
        failed: usize,
        total: usize,
        left: Option<u64>,
    },
    /// A paced bulk action ended: how many of its `total` steps went, why
    /// each that failed did, and whether Stop ended it early. People moved
    /// while others were join them: it ends `jobs` asked for.
    PacedDone {
        kind: PacedKind,
        done: usize,
        total: usize,
        failures: Vec<String>,
        stopped: bool,
        jobs: usize,
    },
    /// Discord answered changes to members or to channels' permissions: those
    /// it took and those it refused, which Undo Moderation Actions waits for.
    /// A paced job's come together just before [`Event::PacedDone`]. Bulk
    /// actions and Channel Permissions have events of their own.
    ChangesMade {
        went: Vec<super::PacedStep>,
        failed: Vec<super::PacedStep>,
    },
    /// How Export Chat goes in a room: how many messages came so far, and
    /// once it ended, how.
    ChatExported {
        room: String,
        messages: u32,
        end: Option<crate::chat_export::ExportEnd>,
    },
    /// Whether Discord deleted a server, or why not.
    ServerDeleted {
        server: String,
        result: Result<(), String>,
    },
    /// Whether Discord gave a server away, or why not.
    ServerTransferred {
        server: String,
        result: Result<(), String>,
    },
    /// Whether Discord emailed the code to give a server away, or why not.
    ServerPincodeSent {
        server: String,
        result: Result<(), String>,
    },
    /// The code of the invite [`DiscordCommand::CreateInvite`] made to a
    /// channel, by its room id, or why Discord made none; with the number of
    /// what asked.
    InviteMade {
        room: String,
        ask: u64,
        result: Result<String, String>,
    },
    /// Whether [`DiscordCommand::SendInvite`] sent a Discord user an
    /// invite to the channel by its room id, or why not.
    InviteSent {
        user: String,
        room: String,
        result: Result<(), String>,
    },
    /// What the invite [`DiscordCommand::ResolveInvite`] looked up by its
    /// code shows, or why Discord showed nothing.
    /// Its error starts with [`PASSING`] when asking again later may
    /// answer otherwise.
    InviteResolved {
        code: String,
        result: Result<InvitePreview, String>,
    },
    /// The message [`DiscordCommand::LinkedMessage`] looked up by its id,
    /// none when it's gone, or why Discord didn't show it (as for a channel
    /// this account can't read). It comes again once its pictures came.
    LinkedMessage {
        id: String,
        result: Result<Option<Box<ChatMessage>>, String>,
    },
    /// The address of the page with a captcha Discord asked for before
    /// joining by the invite with this code.
    JoinCaptcha {
        code: String,
        page: String,
    },
    /// The server [`DiscordCommand::JoinServer`] joined by the invite with
    /// this code, or why it didn't.
    ServerJoined {
        code: String,
        result: Result<JoinedServer, String>,
    },
    /// What the scheduled event [`DiscordCommand::ResolveEvent`] looked
    /// up by its id shows, or why Discord showed nothing.
    EventResolved {
        event: String,
        result: Result<EventPreview, String>,
    },
    /// Whether [`DiscordCommand::SetEventInterest`] marked this account
    /// `interested` in the event with this id, or why it didn't.
    EventInterestSet {
        event: String,
        interested: bool,
        result: Result<(), String>,
    },
    /// What Discord answered [`DiscordCommand::Events`].
    Events(EventsAnswer),
    /// What Discord answered [`DiscordCommand::NewServer`].
    NewServer(NewServerAnswer),
    /// What the gift [`DiscordCommand::ResolveGift`] looked up by its
    /// code shows, or why Discord showed nothing.
    GiftResolved {
        code: String,
        result: Result<GiftPreview, String>,
    },
    /// Whether [`DiscordCommand::RedeemGift`] redeemed the gift with
    /// this code, or why it didn't.
    GiftRedeemed {
        code: String,
        result: Result<(), String>,
    },
    /// What the authorization [`DiscordCommand::ResolveOAuth`] looked
    /// up by its link's query shows, or why Discord showed nothing.
    OAuthResolved {
        query: String,
        result: Result<OAuthPreview, String>,
    },
    /// The address [`DiscordCommand::AuthorizeOAuth`] sends the person
    /// to next, for the link with this query, or why it didn't.
    OAuthAuthorized {
        query: String,
        result: Result<String, String>,
    },
    /// A program on this computer asks something through Discord's local
    /// RPC server.
    Rpc(RpcAsk),
    /// The roles and groups a message in a room may mention.
    MentionGroups {
        room: String,
        groups: Vec<MentionGroup>,
    },
    /// Members whose names start with `query`, for mentioning.
    MemberMatches {
        room: String,
        query: String,
        members: Vec<ChatMember>,
    },
    /// The people found for the quick switcher's search.
    SwitcherPeople {
        query: String,
        people: Vec<SwitcherPerson>,
    },
    /// Who else is typing in a room now, by name, and the custom typing
    /// indicator of the one who does when only one does.
    Typing {
        room: String,
        names: Vec<String>,
        style: Option<TypingStyle>,
    },
    /// A picture [`DiscordCommand::Pictures`] asked for, decoded.
    Picture {
        url: String,
        picture: Arc<Picture>,
    },
    Connected {
        user: String,
        trusted: bool,
        storage: &'static str,
    },
    Rooms(RoomIndex),
    Timeline {
        room: String,
        /// Shared, so a backend can send rows that didn't change again
        /// without copying them.
        messages: Vec<Arc<ChatMessage>>,
    },
    RoomError {
        room: String,
        message: String,
    },
    /// A page of history [`Command::Earlier`], [`Command::Later`] or
    /// [`Command::Around`] asked for, or a Discord channel's newest, is in
    /// the room's timeline, or why there's none.
    HistoryLoaded {
        room: String,
        direction: Direction,
        history: History,
    },
    /// The open room's joined members, by role and then name.
    Members {
        room: String,
        /// For a Discord server's channel, the server and Discord's id for
        /// who can read it: channels with the same have the same list.
        readers: Option<(String, String)>,
        members: Result<Vec<ChatMember>, &'static str>,
    },
    /// The send queue accepted or refused a message; delivery shows on its timeline item.
    SendResult {
        room: String,
        body: String,
        result: Result<(), &'static str>,
    },
    EditResult {
        room: String,
        item: String,
        result: Result<(), String>,
    },
    /// [`Command::Reactors`]'s page, or [`Command::Voters`]', or why it
    /// didn't come.
    Reactors {
        room: String,
        item: String,
        key: String,
        after: Option<String>,
        limit: u32,
        result: Result<Vec<Reactor>, String>,
    },
    /// [`Command::UsedOptions`]' names and values, or why they didn't come.
    UsedOptions {
        item: String,
        result: Result<Vec<(String, String)>, String>,
    },
    /// [`Command::SendPoll`]'s poll went up in `room`, or why it didn't.
    PollPosted {
        room: String,
        result: Result<(), String>,
    },
    /// A message was forwarded to `room`, with the message added to it, or
    /// what fell short.
    Forwarded {
        room: String,
        result: Result<(), ForwardFailure>,
    },
    /// A draft saved by an earlier run.
    Draft {
        room: String,
        body: String,
    },
    /// What an earlier run left in a room's composer beside its draft, after
    /// the draft itself; `gone` when files of it aren't there any more, or
    /// changed.
    Unfinished {
        room: String,
        what: Box<Unfinished>,
        gone: bool,
    },
    /// The key of the login's files came after they were asked for: what
    /// was read without it is read again.
    FilesKeyCame,
    /// Another BACKCORD on this login changed the draft this one knew as
    /// `was`, or with an empty `body` sent or cleared it.
    DraftElsewhere {
        room: String,
        was: String,
        body: String,
    },
    Saved {
        room: String,
        name: String,
        result: Result<(), &'static str>,
    },
    /// The picture [`Command::CopyAttachment`] downloaded: the file as it
    /// came, for the clipboard; or why it couldn't.
    Copied(Result<Vec<u8>, &'static str>),
    /// The start of the file [`Command::PreviewFile`] downloaded, as
    /// [`file_preview_text`] keeps it, or why there's none.
    FilePreview {
        item: String,
        index: usize,
        text: Result<(String, bool), &'static str>,
    },
    /// PDF Preview's pages of the file [`Command::PreviewFile`] downloaded,
    /// and how many it has, or why there are none.
    FilePages {
        item: String,
        index: usize,
        pages: Result<(Vec<Arc<Picture>>, usize), &'static str>,
    },
    Trust {
        trusted: bool,
        error: Option<&'static str>,
    },
    Sync(bool),
    Error(String),
    /// The backend's actor stopped though a login is kept (it panicked, or
    /// Discord couldn't start yet) and starts again by itself shortly:
    /// why, and when, in words to show. What waited on the actor that
    /// stopped gets no answer; the account stays signed in.
    Restarting(String),
    LoggedOut,
}
