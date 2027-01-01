//! Everything the window can ask for: the `Action`s that
//! `Application::dispatch` takes in.

use super::*;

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
    /// What the command a message answers was used with, by its item: see
    /// [`crate::application::AppState::used_options`].
    AskUsedOptions(String),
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
    /// [`Self::PickCommand`], [`Self::SetCommandOption`],
    /// [`Self::FocusCommandOption`] or [`Self::CloseCommand`] for the
    /// composer beside, which writes a command of its own.
    CommandBeside(Box<Action>),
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
    /// Side by Side: keep this conversation beside the open one, where
    /// [`AppState::can_split`] says it may be.
    OpenBeside(String),
    /// The conversation the last start kept beside, as the window opens: it
    /// waits, folded, until the window says there's room.
    KeepSplit(Option<String>),
    /// Whether the window has no room for the conversation kept beside, or
    /// may not show it.
    FoldSplit(bool),
    /// Whether the mention being written is in the composer beside.
    MentionBeside(bool),
    /// Close what shows beside; the conversation kept there is let go of.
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
    /// Sends `text`, which starts with `/`, from the message box, where a
    /// bot's command runs: its files and its reply stay out of it. The
    /// text stays in the box while the channel's commands load.
    SendSlash {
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
    /// Stop the paced bulk actions going on and waiting: people's moves, or
    /// with any other kind all the others.
    StopPaced(crate::chat::PacedKind),
    /// Several people are about to be moved together: the notice of the
    /// moves before goes, and these names, of those who may not go, show.
    GroupMove(Vec<String>),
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
    /// Send again (`retry`), or Delete or Cancel, of one in [`AppState::unsent`], whose room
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
    /// The file at `from` of the next message (`aside`: the thread
    /// beside's) goes to `to`, counted once it's taken out: dragged there.
    PlaceStaged {
        aside: bool,
        from: usize,
        to: usize,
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
    /// As [`Action::ModifyStaged`], for the next message of `room`, which may
    /// no longer be on screen.
    ModifyStagedIn {
        room: String,
        index: usize,
        name: String,
        description: String,
        spoiler: bool,
    },
    /// Where a message of `room` too long for Discord is cut, chosen by hand:
    /// `cuts` are bytes of `text`, what's written now, and count only while
    /// it's sent as it is.
    SplitAt {
        room: String,
        text: String,
        cuts: Vec<usize>,
    },
    /// Encrypted Archives: the file at `index` of `room`'s next message is
    /// being packed in a ZIP encrypted with AES-256, the window's packing
    /// `job`, and the message waits for it. A picture being written again at
    /// another size or format waits the same way.
    ZipStaged {
        room: String,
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
    /// Reply Chain; see [`AppState::reply_chain`].
    ReplyChain(super::ReplyChainInput),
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
    /// Join voice pressed elsewhere than in the channel list: a stage shows
    /// as it's joined, any other call leaves what's on screen.
    JoinAndShow(String),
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
    /// Add this GIF to the favourites, unless it's one: a GIF with a tag is
    /// one too, whatever the picker or the chat shows by now.
    KeepFavoriteGif(chat::Gif),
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
    /// Search on This PC: look for what's searched among the messages kept
    /// on disk of these rooms, the ones that may show.
    SearchKept(Vec<String>),
    /// Show the results from people this account blocked or ignores, or
    /// hide them again.
    ShowHiddenResults(bool),
    /// Open the media wall of a Discord conversation, by its room id, or
    /// close it.
    OpenMediaWall(String),
    /// Open it on what one person sent in a DM, a server or a channel's
    /// server, by its id.
    OpenPersonWall {
        place: String,
        person: WallPerson,
    },
    CloseMediaWall,
    /// Show one kind of file alone on it.
    MediaWallKind(WallKind),
    /// Load the wall's next page, or the one that failed again.
    MoreMediaWall,
    /// The tiles near its view, by their small copies' addresses, the
    /// nearest first: the others' pictures go.
    MediaWallNear(Vec<String>),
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
    /// The inbox's Unreads no longer show: the rooms not asked about yet
    /// aren't.
    LeaveUnreads,
    /// Channel Peek looks into a room, which stays closed and unread, or
    /// with none lets go of it.
    Peek(Option<String>),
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
    /// The bookmarks' folders and Pin for Me, kept on this computer.
    Shelf(ShelfInput),
    /// The saved searches and the inbox's To do, kept on this computer.
    ToDo(ToDoInput),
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
    /// Something done in Delete my messages in servers, in Bulk Actions.
    WipeServers(ServerWipeInput),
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
    /// Something done on Moderator Board in a server's settings.
    ModBoard(BoardInput),
    /// Something done with Channel Templates.
    RoomTemplate(super::RoomTemplateInput),
    /// Something done on Server Backup in a server's settings.
    ServerBackup(BackupInput),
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
    /// Pick these people and nobody else, as a box over them does.
    PickThese(Vec<Picked>),
    /// Move those of these people Discord moves, wherever each is now, to
    /// the voice channel `to`.
    MovePeople {
        people: Vec<Picked>,
        to: String,
    },
    /// The same, each to the voice channel beside them (`crowd.rs`).
    MoveEach(Vec<(Picked, String)>),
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
    /// already is asked again. One of [`crate::discord::NEWEST_MESSAGES`] and a
    /// server's id asks Discord nothing.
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
    /// A leave nobody pressed, as Call Sleep Timer's: the call is left without
    /// asking whether to end the event under way in it, which goes on, as
    /// there may be nobody to answer.
    LeaveCallByItself,
    Voice(voice::Command),
    /// The microphone muted, or not, as [`voice::Command::Mute`] does but with
    /// no sound: Pause Camera, Mic and Stream.
    MuteQuietly(bool),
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
    /// The status kept from before a game, as the last run left it.
    GameBefore(Option<GameBefore>),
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
    /// Undo Moderation Actions, turned on or off, or one of them undone
    /// (`mod_undo.rs`).
    ModUndo(ModUndoInput),
    /// Join Rush Warning, from this many joins in a minute, or off
    /// (`server_watch.rs`).
    JoinRush(Option<usize>),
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
    /// Accept the selected Discord message request, or ignore it; a Matrix
    /// invitation, or decline it.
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
