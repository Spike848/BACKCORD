//! Matrix in the chat actor: the signed-in session, its rooms and timelines.
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
    time::Duration,
};

use futures_util::{FutureExt, Stream, StreamExt};
use matrix_sdk::{
    Client, ComposerDraft, ComposerDraftType, Room, RoomDisplayName, RoomMemberships, RoomState,
    SessionChange,
    attachment::{AttachmentConfig, AttachmentInfo, BaseFileInfo, BaseImageInfo},
    event_handler::EventHandlerHandle,
    room::{
        MessagesOptions,
        edit::EditedContent,
        reply::{EnforceThread, Reply as ReplyTo},
    },
    ruma::{
        OwnedEventId, OwnedRoomId, OwnedTransactionId, OwnedUserId, UInt, UserId,
        api::{
            client::{membership::leave_room, receipt::create_receipt::v3::ReceiptType},
            error::ErrorKind,
        },
        events::{
            Mentions, SyncStateEvent,
            receipt::ReceiptThread,
            room::{
                MediaSource,
                member::RoomMemberEventContent,
                message::{
                    AddMentions, FormattedBody, MessageType, ReplyWithinThread,
                    RoomMessageEventContent, RoomMessageEventContentWithoutRelation,
                },
                power_levels::UserPowerLevel,
            },
            space::child::SpaceChildEventContent,
        },
        serde::Raw,
    },
    send_queue::SendQueueRoomError,
};
use matrix_sdk_ui::{
    sync_service::State,
    timeline::{
        EventSendState, EventTimelineItem, MsgLikeKind, SendTarget, Timeline, TimelineBuilder,
        TimelineDetails, TimelineEventFocusThreadMode, TimelineEventItemId, TimelineFocus,
        TimelineItemContent,
    },
};
use tokio::{
    sync::{
        Mutex, Notify, broadcast,
        mpsc::{UnboundedReceiver, UnboundedSender},
    },
    task::{AbortHandle, JoinSet},
    time::Instant,
};

use crate::{
    chat::{
        Attachment, ChatMember, ChatMessage, ChatRoom, ChatServer, Command, Contact, Delivery,
        Direction, Event, ForwardFailure, History, MAX_MESSAGE_BYTES, MAX_PREVIEW_DOWNLOAD_BYTES,
        Notice, NoticeKind, Notification, OutgoingFile, Picture, Placement, Reaction, Reactor,
        Reacts, Reply, RequestPreview, Role, RoomIndex, Start, decode_preview, decode_view,
        notification_text, plain_snippet, sort_members,
    },
    discord::REQUESTS,
    matrix_media,
    network::Network,
    session::Session,
    voice,
};

/// Synapse's default upload limit; the send queue holds the whole file in memory.
const MAX_ATTACHMENT_BYTES: u64 = 50 * 1024 * 1024;
/// How long a recoverable send failure pauses a room's queue before BACKCORD retries.
const QUEUE_RETRY: Duration = Duration::from_secs(10);
/// How many events a page of earlier history asks the homeserver for.
const HISTORY_PAGE: u16 = 30;
/// How long after a membership change the open room's members are read again:
/// what changes meanwhile goes in the same reading.
const MEMBERS_SETTLE: Duration = Duration::from_secs(1);
/// A sync that ends sooner than this after it started didn't get to work.
const SYNC_SETTLES: Duration = Duration::from_secs(10);
/// How many such syncs in a row pause it.
const SHORT_SYNCS: u32 = 3;
/// How long the first pause lasts; each one after it is twice as long, up to
/// 16 times this.
const SYNC_PAUSE: Duration = Duration::from_secs(30);
/// Said when the homeserver no longer takes the session. Signing out then
/// needs no answer from it; see [`Session::logout`].
const SESSION_ENDED: &str = "Your Matrix session was ended, from another device or by the homeserver. Sign out, then sign in again.";

type Updates = Pin<Box<dyn Stream<Item = ()> + Send>>;

/// The open conversation and the background work that belongs to it.
struct OpenRoom {
    timeline: Arc<Timeline>,
    /// The timeline is a window of older messages around one jumped to,
    /// which live messages don't go in.
    focused: bool,
    /// The room's first message is in the timeline.
    start: bool,
    pictures: HashMap<String, Option<Arc<Picture>>>,
    requested: HashSet<String>,
    visible: HashSet<String>,
    rows: RowIds,
    // Dropping the set when the room closes cancels its downloads and requests.
    tasks: JoinSet<()>,
    /// Told of the room's membership changes, to read its members again.
    members: Arc<Notify>,
    /// Held while a page of messages loads, so they load in turn.
    paging: Arc<Mutex<()>>,
    /// Held while a reaction is changed, so what's clicked twice is undone.
    reacting: Arc<Mutex<()>>,
    /// The window's move on its way, by its turn; see [`move_window`].
    moving: Option<(Arc<()>, AbortOnDrop)>,
}

impl OpenRoom {
    fn new(timeline: Timeline) -> Self {
        Self {
            timeline: Arc::new(timeline),
            focused: false,
            start: false,
            pictures: HashMap::new(),
            requested: HashSet::new(),
            visible: HashSet::new(),
            rows: RowIds::default(),
            tasks: JoinSet::new(),
            members: Arc::new(Notify::new()),
            paging: Arc::new(Mutex::new(())),
            reacting: Arc::new(Mutex::new(())),
            moving: None,
        }
    }

    fn id(&self) -> &str {
        self.timeline.room().room_id().as_str()
    }

    /// How the timeline reaches the room's ends, for [`Event::HistoryLoaded`].
    fn history(&self) -> History {
        History::Loaded {
            start: self.start,
            present: !self.focused,
        }
    }

    /// Shows `window` in place of the timeline.
    async fn show(&mut self, window: Window, updates: &mut Updates) {
        let (_, stream) = window.timeline.subscribe().await;
        *updates = Box::pin(stream.map(|_| ()));
        self.timeline = window.timeline;
        // This timeline has none of the replied-to messages the one before
        // it fetched: they're asked for anew, or would load for ever.
        self.requested.retain(|key| !key.starts_with('$'));
        self.rows.timeline_replaced();
        self.focused = window.focused;
        self.start = window.start || window.whole && self.start;
    }
}

/// A timeline made to show in place of the open room's.
pub(crate) struct Window {
    timeline: Arc<Timeline>,
    /// See [`OpenRoom::focused`].
    focused: bool,
    /// It goes back at least to the first message of the one it replaces.
    whole: bool,
    /// The room's first message is in it.
    start: bool,
}

impl Window {
    /// The messages around `event`, or with none the room's newest, which
    /// follow live ones; an error when the homeserver couldn't give them.
    /// The SDK keeps the newest messages in its event cache, so going back
    /// to them doesn't load them again.
    async fn of(room: &Room, event: Option<OwnedEventId>) -> Result<Self, ()> {
        let focused = event.is_some();
        let builder = match event {
            Some(target) => TimelineBuilder::new(room).with_focus(TimelineFocus::Event {
                target,
                num_context_events: HISTORY_PAGE,
                thread_mode: TimelineEventFocusThreadMode::Automatic {
                    hide_threaded_events: false,
                },
            }),
            None => TimelineBuilder::new(room),
        };
        let timeline = builder.build().await.map_err(|_| ())?;
        Ok(Self {
            timeline: Arc::new(timeline),
            focused,
            whole: false,
            start: false,
        })
    }
}

/// Where the open room's window goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Move {
    Around,
    Later,
    Present,
}

/// How a move of the open room's window ended.
pub(crate) struct Moved {
    room: String,
    turn: Arc<()>,
    to: Move,
    /// What shows from now on; none while the timeline shown stays.
    result: Result<Option<Window>, ()>,
}

/// Moves the open room's window as `made` says, away from the actor, which
/// carries out Discord's commands too; [`Wake::Moved`] takes it in. It takes
/// the place of a move on its way, which isn't answered then.
fn move_window(
    open: &mut OpenRoom,
    to: Move,
    moves: &UnboundedSender<Moved>,
    made: impl Future<Output = Result<Option<Window>, ()>> + Send + 'static,
) {
    let (room, moves, turn) = (open.id().to_owned(), moves.clone(), Arc::new(()));
    let ends = turn.clone();
    let task = open.tasks.spawn(async move {
        let result = made.await;
        let _ = moves.send(Moved {
            room,
            turn: ends,
            to,
            result,
        });
    });
    open.moving = Some((turn, AbortOnDrop(task)));
}

/// Loads the page after a window's newest message, in its turn. A window
/// doesn't follow live messages, so at the newest one the live timeline takes
/// its place. It starts from the newest the SDK keeps, and earlier pages load
/// until it has the window's first message again: rows going from above the
/// screen would move it.
async fn later(timeline: Arc<Timeline>, turn: Arc<Mutex<()>>) -> Result<Option<Window>, ()> {
    let _turn = turn.lock().await;
    let end = timeline
        .paginate_forwards(HISTORY_PAGE)
        .await
        .map_err(|_| ())?;
    if !end {
        return Ok(None);
    }
    let first = timeline
        .items()
        .await
        .iter()
        .find_map(|item| item.as_event()?.event_id().map(ToOwned::to_owned));
    let pages = timeline.items().await.len() / usize::from(HISTORY_PAGE) + 1;
    let Ok(mut live) = Window::of(timeline.room(), None).await else {
        return Ok(None);
    };
    for _ in 0..pages {
        live.whole =
            match &first {
                Some(first) => live.timeline.items().await.iter().any(|item| {
                    item.as_event().and_then(|event| event.event_id()) == Some(&**first)
                }),
                None => true,
            };
        if live.whole {
            break;
        }
        match live.timeline.paginate_backwards(HISTORY_PAGE).await {
            Ok(false) => {}
            Ok(true) => {
                live.start = true;
                break;
            }
            Err(_) => break,
        }
    }
    Ok(Some(live))
}

/// The ids of the open room's rows, which the window keeps their place, their
/// height and what was revealed in them by. The SDK numbers each timeline's
/// items from zero, so another room's messages, or a window of older ones,
/// would take the ids of those that showed before. An event's is its own id,
/// and one sent from here keeps the id it had while it was being sent.
#[derive(Default)]
struct RowIds {
    /// By the SDK's number, this timeline's messages still being sent.
    sending: HashMap<String, String>,
    /// By event id, those that were.
    sent: HashMap<String, String>,
}

impl RowIds {
    /// The id of the row the SDK numbers `number`, which shows `item`.
    fn id(&mut self, number: &str, item: &str) -> String {
        if let Some(own) = item.strip_prefix("t:") {
            self.sending
                .entry(number.to_owned())
                .or_insert_with(|| own.to_owned());
            return own.to_owned();
        }
        let event = item.strip_prefix("e:").unwrap_or(item);
        if let Some(own) = self.sending.remove(number) {
            self.sent.insert(event.to_owned(), own);
        }
        self.sent
            .get(event)
            .cloned()
            .unwrap_or_else(|| event.to_owned())
    }

    /// Another timeline shows, with numbers of its own.
    fn timeline_replaced(&mut self) {
        self.sending.clear();
    }
}

/// Tells a sync that works from one that ends as soon as it starts. The SDK
/// starts it again once the homeserver answers at all, without waiting: one
/// that answers but refuses to sync would be asked over and over.
#[derive(Default)]
struct SyncPace {
    /// Since when sync runs.
    running: Option<Instant>,
    /// How many syncs in a row ended within [`SYNC_SETTLES`].
    short: u32,
    /// How many pauses there were since one lasted.
    pauses: u32,
}

impl SyncPace {
    /// Takes in that sync runs now, or doesn't; gives how long to pause it,
    /// once it keeps ending.
    fn changed(&mut self, running: bool, now: Instant) -> Option<Duration> {
        if let Some(since) = self.running.take() {
            if now.duration_since(since) < SYNC_SETTLES {
                self.short += 1;
            } else {
                self.short = 0;
                self.pauses = 0;
            }
        }
        if self.short >= SHORT_SYNCS {
            self.short = 0;
            let pause = SYNC_PAUSE * 2u32.pow(self.pauses.min(4));
            self.pauses = self.pauses.saturating_add(1);
            return Some(pause);
        }
        self.running = running.then_some(now);
        None
    }
}

/// Restore the saved session or sign in.
pub(crate) async fn open(root: PathBuf, start: Start) -> anyhow::Result<Session> {
    match start {
        Start::Restore => Session::restore(root).await,
        Start::Login {
            homeserver,
            username,
            password,
        } => Session::login(root, &homeserver, &username, &password).await,
    }
}

/// Cancels a task when dropped.
struct AbortOnDrop(AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// How loading a page of earlier messages ended.
pub(crate) struct Page {
    room: String,
    /// The timeline it's in, which another may have replaced meanwhile.
    timeline: Arc<Timeline>,
    /// The window asked for it, and waits for an answer.
    asked: bool,
    /// Whether it reached the room's first message.
    start: Result<bool, ()>,
}

/// Why the homeserver was asked about this account's identity, once it
/// answered or couldn't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrustCheck {
    /// Sync is back: the window hears of it only when something changed.
    Sync,
    /// The person asked, and waits for an answer.
    Asked,
    /// They entered their recovery key, and wait too.
    Recovered { failed: bool },
}

/// What the list of rooms keeps from one reading to the next.
#[derive(Default)]
struct Lists {
    /// The rooms in each joined Space, by id, read again only once it
    /// changed: every message, receipt and name makes a new list.
    children: HashMap<String, Vec<String>>,
    /// Invitations declined, until sync takes them away.
    declined: HashSet<String>,
    /// DMs whose invitation was accepted here, until sync says they're DMs:
    /// the one on screen would close, listed nowhere meanwhile.
    accepted: HashSet<String>,
}

/// What woke the Matrix side of the chat actor.
pub(crate) enum Wake {
    Rooms,
    /// The rooms in a Space changed.
    Space(String),
    Members(String),
    Timeline,
    Page(Page),
    Moved(Moved),
    /// This account accepted a room's invitation, or declined it.
    Answered {
        room: String,
        accepted: bool,
    },
    Picture(String, String, Option<Arc<Picture>>),
    QueueError(Result<SendQueueRoomError, broadcast::error::RecvError>),
    RetryQueue,
    Sync(State),
    /// A paused sync is due to start again.
    RetrySync,
    /// The homeserver was asked about this account's identity.
    Trust(TrustCheck),
    /// The homeserver no longer takes the session.
    SessionEnded,
}

/// The signed-in Matrix account: sync, the room list, the open room and the
/// send queue. The chat actor owns it beside Discord and voice.
pub(crate) struct Matrix {
    session: Session,
    client: Client,
    trusted: bool,
    queue_errors: broadcast::Receiver<SendQueueRoomError>,
    queue_retry: Option<Instant>,
    // The SDK's room list stream borrows the client, so a task forwards it.
    rooms_changes: UnboundedReceiver<()>,
    _rooms_task: AbortOnDrop,
    room_info: Updates,
    space_changes: UnboundedReceiver<String>,
    lists: Lists,
    member_changes: UnboundedReceiver<String>,
    space_handler: EventHandlerHandle,
    member_handler: EventHandlerHandle,
    media_sender: UnboundedSender<(String, String, Option<Arc<Picture>>)>,
    media: UnboundedReceiver<(String, String, Option<Arc<Picture>>)>,
    page_sender: UnboundedSender<Page>,
    pages: UnboundedReceiver<Page>,
    move_sender: UnboundedSender<Moved>,
    moves: UnboundedReceiver<Moved>,
    answer_sender: UnboundedSender<(String, bool)>,
    answers: UnboundedReceiver<(String, bool)>,
    trust_sender: UnboundedSender<TrustCheck>,
    trust_checked: UnboundedReceiver<TrustCheck>,
    /// Asks the homeserver for this account's identity, as sync is back.
    _trust_check: Option<AbortOnDrop>,
    /// The same, for the person.
    _asked_trust: Option<AbortOnDrop>,
    /// Recovers this device; sync waits until it ends.
    recovering: Option<AbortOnDrop>,
    session_changes: broadcast::Receiver<SessionChange>,
    sync: Option<crate::session::SessionSync>,
    sync_pace: SyncPace,
    /// When a sync that kept ending, or didn't start, is tried again.
    sync_retry: Option<Instant>,
    sync_states: Pin<Box<dyn Stream<Item = State> + Send>>,
    open: Option<OpenRoom>,
    /// The invitation on screen, which has no timeline to open yet.
    invitation: Option<String>,
    updates: Updates,
    online: bool,
    restart_sync: bool,
    stale_voice_checked: bool,
    half_sent: Option<HalfSent>,
}

/// A message whose sending failed after some of its files were queued: sent
/// again as it was, those don't go twice.
struct HalfSent {
    room: String,
    files: Vec<PathBuf>,
    /// How many of them, from the first, were queued.
    queued: usize,
}

impl Matrix {
    pub(crate) async fn connect(session: Session, events: &UnboundedSender<Event>) -> Self {
        let client = session.client.clone();
        let trusted = session.device_is_trusted().await.unwrap_or(false);
        let _ = events.send(Event::Connected {
            user: client
                .user_id()
                .map(ToString::to_string)
                .unwrap_or_default(),
            trusted,
            storage: session.storage_notice(),
        });
        // Messages queued before BACKCORD closed are sent again from the encrypted store.
        client.send_queue().set_enabled(true).await;
        client
            .send_queue()
            .respawn_tasks_for_rooms_with_unsent_requests()
            .await;
        let queue_errors = client.send_queue().subscribe_errors();
        let (rooms_changed, rooms_changes) = tokio::sync::mpsc::unbounded_channel();
        let rooms_client = client.clone();
        let rooms_task = tokio::spawn(async move {
            let (_, rooms) = rooms_client.rooms_stream();
            tokio::pin!(rooms);
            while rooms.next().await.is_some() && rooms_changed.send(()).is_ok() {}
        });
        // A missed update still changed something, so it refreshes too.
        let room_info = futures_util::stream::unfold(
            client.room_info_notable_update_receiver(),
            |mut receiver| async move {
                match receiver.recv().await {
                    Err(broadcast::error::RecvError::Closed) => None,
                    _ => Some(((), receiver)),
                }
            },
        );
        let (space_changed, space_changes) = tokio::sync::mpsc::unbounded_channel();
        let space_handler =
            // Raw: taking a room off a Space leaves an event without the
            // fields the content must have, which nothing else would tell of.
            client.add_event_handler(
                move |_: Raw<SyncStateEvent<SpaceChildEventContent>>, room: Room| {
                    let changed = space_changed.clone();
                    async move {
                        let _ = changed.send(room.room_id().to_string());
                    }
                },
            );
        let (member_changed, member_changes) = tokio::sync::mpsc::unbounded_channel();
        let member_handler = client.add_event_handler(
            move |_: SyncStateEvent<RoomMemberEventContent>, room: Room| {
                let changed = member_changed.clone();
                async move {
                    let _ = changed.send(room.room_id().to_string());
                }
            },
        );
        // New messages the account's push rules say should notify. The first sync also
        // brings messages from before BACKCORD started, which don't.
        let started = matrix_sdk::ruma::MilliSecondsSinceUnixEpoch::now();
        let notify = events.clone();
        client
            .register_notification_handler(move |notification, room: Room, client: Client| {
                let events = notify.clone();
                async move {
                    if let Some(notification) =
                        notification_of(notification, &room, &client, started).await
                    {
                        let _ = events.send(Event::Notify(notification));
                    }
                }
            })
            .await;
        let (media_sender, media) = tokio::sync::mpsc::unbounded_channel();
        let (page_sender, pages) = tokio::sync::mpsc::unbounded_channel();
        let (move_sender, moves) = tokio::sync::mpsc::unbounded_channel();
        let (answer_sender, answers) = tokio::sync::mpsc::unbounded_channel();
        let (trust_sender, trust_checked) = tokio::sync::mpsc::unbounded_channel();
        let session_changes = client.subscribe_to_session_changes();
        let mut lists = Lists::default();
        let _ = events.send(Event::Rooms(room_index(&client, &mut lists).await));
        Self {
            session,
            client,
            trusted,
            queue_errors,
            queue_retry: None,
            rooms_changes,
            _rooms_task: AbortOnDrop(rooms_task.abort_handle()),
            room_info: Box::pin(room_info),
            space_changes,
            lists,
            member_changes,
            space_handler,
            member_handler,
            media_sender,
            media,
            page_sender,
            pages,
            move_sender,
            moves,
            answer_sender,
            answers,
            trust_sender,
            trust_checked,
            _trust_check: None,
            _asked_trust: None,
            recovering: None,
            session_changes,
            sync: None,
            sync_pace: SyncPace::default(),
            sync_retry: None,
            sync_states: Box::pin(futures_util::stream::pending()),
            open: None,
            invitation: None,
            updates: Box::pin(futures_util::stream::pending()),
            online: false,
            restart_sync: true,
            stale_voice_checked: false,
            half_sent: None,
        }
    }

    /// Starts sync, or restarts it after recovery or a retry. A recovery on
    /// its way syncs by itself: this waits for its end.
    pub(crate) async fn restart_sync(&mut self, events: &UnboundedSender<Event>) {
        if self.recovering.is_some() || !std::mem::take(&mut self.restart_sync) {
            return;
        }
        self.sync_retry = None;
        // Ended to start again, not by itself.
        self.sync_pace.running = None;
        if let Some(previous) = self.sync.take() {
            previous.stop().await;
        }
        match self.session.start_sync().await {
            Ok(service) => {
                self.sync_states = Box::pin(service.states());
                self.sync = Some(service);
            }
            Err(_) => {
                let _ = events.send(Event::Sync(false));
                self.sync_retry = Some(Instant::now() + SYNC_PAUSE);
            }
        }
    }

    /// Stops sync until it's started again.
    async fn pause_sync(&mut self, events: &UnboundedSender<Event>) {
        self.sync_states = Box::pin(futures_util::stream::pending());
        if let Some(service) = self.sync.take() {
            service.stop().await;
        }
        self.sync_pace.running = None;
        self.online = false;
        let _ = events.send(Event::Sync(false));
    }

    /// The homeserver refused the session's token: asking again gets nothing
    /// else, so sync stops, and the person is told. What's kept of the
    /// account stays until they sign out.
    async fn session_ended(&mut self, events: &UnboundedSender<Event>) {
        // Every request on its way then says so; one is enough.
        if self.sync.is_none() && self.sync_retry.is_none() {
            return;
        }
        tracing::warn!("the homeserver ended the Matrix session");
        self.pause_sync(events).await;
        self.sync_retry = None;
        let _ = events.send(Event::Error(SESSION_ENDED.into()));
    }

    /// Waits for the SDK. Cancel safe: the chat actor handles what it returns.
    pub(crate) async fn wait(&mut self) -> Wake {
        let retry_at = self.queue_retry;
        let sync_at = self.sync_retry;
        tokio::select! {
            Some(_) = self.rooms_changes.recv() => Wake::Rooms,
            Some(_) = self.room_info.next() => Wake::Rooms,
            Some(space) = self.space_changes.recv() => Wake::Space(space),
            Some(room) = self.member_changes.recv() => Wake::Members(room),
            Some(_) = self.updates.next() => Wake::Timeline,
            Some((room, key, picture)) = self.media.recv() => Wake::Picture(room, key, picture),
            Some(page) = self.pages.recv() => Wake::Page(page),
            Some(moved) = self.moves.recv() => Wake::Moved(moved),
            Some((room, accepted)) = self.answers.recv() => Wake::Answered { room, accepted },
            Some(check) = self.trust_checked.recv() => Wake::Trust(check),
            Ok(SessionChange::UnknownToken(_)) = self.session_changes.recv() => Wake::SessionEnded,
            error = self.queue_errors.recv() => Wake::QueueError(error),
            _ = tokio::time::sleep_until(retry_at.unwrap_or_else(Instant::now)), if retry_at.is_some() => Wake::RetryQueue,
            _ = tokio::time::sleep_until(sync_at.unwrap_or_else(Instant::now)), if sync_at.is_some() => Wake::RetrySync,
            Some(state) = self.sync_states.next() => Wake::Sync(state),
            else => std::future::pending().await,
        }
    }

    pub(crate) async fn handle(
        &mut self,
        wake: Wake,
        voice: &voice::Controller,
        events: &UnboundedSender<Event>,
    ) {
        let client = &self.client;
        match wake {
            Wake::Rooms => self.list_rooms(events).await,
            Wake::Space(space) => {
                self.lists.children.remove(&space);
                self.list_rooms(events).await;
            }
            Wake::Members(room) => {
                if let Some(active) = &self.open
                    && active.id() == room
                {
                    active.members.notify_one();
                }
            }
            Wake::Timeline => {
                if let Some(active) = &mut self.open {
                    publish_timeline(active, client, &self.media_sender, events).await;
                }
            }
            Wake::Page(page) => {
                let Some(active) = self.open.as_mut().filter(|open| open.id() == page.room) else {
                    return;
                };
                // One of a timeline replaced meanwhile says nothing of what
                // shows now.
                let shows = Arc::ptr_eq(&active.timeline, &page.timeline);
                let failed = shows && page.start.is_err();
                if shows && let Ok(start) = page.start {
                    active.start = start;
                    publish_timeline(active, client, &self.media_sender, events).await;
                }
                if !page.asked {
                    return;
                }
                if failed {
                    let _ = events.send(Event::RoomError {
                        room: page.room.clone(),
                        message:
                            "Could not load older messages. Check your connection and try again."
                                .into(),
                    });
                }
                let _ = events.send(Event::HistoryLoaded {
                    room: page.room,
                    direction: Direction::Earlier,
                    history: if failed {
                        History::Failed
                    } else {
                        active.history()
                    },
                });
            }
            Wake::Moved(moved) => self.moved(moved, events).await,
            Wake::Answered { room, accepted } => {
                if !accepted {
                    self.lists.declined.insert(room);
                }
                self.list_rooms(events).await;
            }
            Wake::Picture(room, key, picture) => {
                if let Some(active) = &mut self.open
                    && active.id() == room
                    && active.requested.contains(&key)
                {
                    active.pictures.insert(key, picture);
                    publish_timeline(active, client, &self.media_sender, events).await;
                }
            }
            Wake::QueueError(error) => match error {
                Ok(error) if error.is_recoverable => {
                    tracing::info!(room = %error.room_id, "send queue paused after a recoverable error");
                    self.queue_retry
                        .get_or_insert_with(|| Instant::now() + QUEUE_RETRY);
                }
                Ok(error) => {
                    tracing::warn!(room = %error.room_id, "the server refused a queued message");
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    self.queue_retry
                        .get_or_insert_with(|| Instant::now() + QUEUE_RETRY);
                }
                Err(broadcast::error::RecvError::Closed) => {
                    self.queue_errors = client.send_queue().subscribe_errors();
                }
            },
            Wake::RetryQueue => {
                self.queue_retry = None;
                if self.online {
                    client.send_queue().set_enabled(true).await;
                } else {
                    self.queue_retry = Some(Instant::now() + QUEUE_RETRY);
                }
            }
            Wake::Sync(state) => {
                self.online = matches!(state, State::Running);
                if let Some(pause) = self.sync_pace.changed(self.online, Instant::now()) {
                    tracing::warn!(?pause, "Matrix sync keeps ending; pausing it");
                    self.pause_sync(events).await;
                    self.sync_retry = Some(Instant::now() + pause);
                    return;
                }
                let _ = events.send(Event::Sync(self.online));
                if self.online {
                    // Sync is back, so messages paused by a connection problem can go out.
                    client.send_queue().set_enabled(true).await;
                }
                if self.online && !self.stale_voice_checked {
                    // Synced sticky memberships now show whether BACKCORD was
                    // killed during a call; remove what this device left.
                    self.stale_voice_checked = true;
                    voice.command(voice::Command::LeaveStale);
                }
                if self.online {
                    // The actor carries out Discord's commands too: it
                    // doesn't wait for the homeserver.
                    self._trust_check =
                        Some(check_trust(client, TrustCheck::Sync, &self.trust_sender));
                }
            }
            Wake::RetrySync => {
                self.sync_retry = None;
                self.restart_sync = true;
            }
            Wake::Trust(check) => {
                let result = self.session.device_is_trusted().await;
                let error = match check {
                    TrustCheck::Asked if result.is_err() => Some(
                        "Could not check device verification. Check your connection and retry.",
                    ),
                    TrustCheck::Recovered { failed: true } => {
                        Some("Recovery failed. Check your recovery key and connection, then retry.")
                    }
                    _ => None,
                };
                if matches!(check, TrustCheck::Recovered { .. }) {
                    self.recovering = None;
                    self.restart_sync = true;
                }
                let trusted = result.unwrap_or(false);
                if trusted == self.trusted && check == TrustCheck::Sync {
                    return;
                }
                if !trusted {
                    voice.command(voice::Command::Leave);
                }
                self.trusted = trusted;
                let _ = events.send(Event::Trust { trusted, error });
            }
            Wake::SessionEnded => self.session_ended(events).await,
        }
    }

    /// Sends the list of rooms. A sync changes many rooms at once: one list
    /// says it all.
    async fn list_rooms(&mut self, events: &UnboundedSender<Event>) {
        while self.rooms_changes.try_recv().is_ok() {}
        while let Ok(space) = self.space_changes.try_recv() {
            self.lists.children.remove(&space);
        }
        while let Some(Some(())) = self.room_info.next().now_or_never() {}
        let index = room_index(&self.client, &mut self.lists).await;
        let _ = events.send(Event::Rooms(index));
        // The invitation on screen was accepted, here or elsewhere: the
        // room's messages show where it did. A Space has none.
        if let Some(id) = &self.invitation
            && OwnedRoomId::try_from(id.as_str())
                .ok()
                .and_then(|id| self.client.get_room(&id))
                .is_some_and(|room| room.state() == RoomState::Joined && !room.is_space())
        {
            let id = id.clone();
            self.open_room(id, events).await;
        }
    }

    /// Shows what a move of the open room's window came to, and answers it.
    async fn moved(&mut self, moved: Moved, events: &UnboundedSender<Event>) {
        let Some(active) = self.open.as_mut().filter(|open| open.id() == moved.room) else {
            return;
        };
        // Another took its place meanwhile, and answers for both.
        if active
            .moving
            .take_if(|(turn, _)| Arc::ptr_eq(turn, &moved.turn))
            .is_none()
        {
            return;
        }
        let failed = moved.result.is_err();
        if let Ok(Some(window)) = moved.result {
            active.show(window, &mut self.updates).await;
        }
        let room = moved.room;
        if failed {
            let _ = events.send(Event::RoomError {
                room: room.clone(),
                message: match moved.to {
                    Move::Around => "BACKCORD couldn't find that message.",
                    Move::Later => {
                        "Could not load newer messages. Check your connection and try again."
                    }
                    Move::Present => {
                        "Could not go back to the newest messages. Check your connection and try again."
                    }
                }
                .into(),
            });
        }
        let answer = Event::HistoryLoaded {
            room,
            direction: match moved.to {
                Move::Around => Direction::Around,
                // The window took itself for the newest messages as it
                // asked for them: this says whether it is.
                Move::Later | Move::Present => Direction::Later,
            },
            history: if failed && moved.to != Move::Present {
                History::Failed
            } else {
                active.history()
            },
        };
        if moved.to == Move::Around {
            // Said before the window is published; see Command::Around.
            let _ = events.send(answer);
            publish_timeline(active, &self.client, &self.media_sender, events).await;
        } else {
            publish_timeline(active, &self.client, &self.media_sender, events).await;
            let _ = events.send(answer);
        }
    }

    /// Opens a room of this account's in place of the one open. An
    /// invitation shows nothing of its room yet.
    async fn open_room(&mut self, id: String, events: &UnboundedSender<Event>) {
        self.open = None;
        self.invitation = None;
        self.updates = Box::pin(futures_util::stream::pending());
        let room = self
            .client
            .get_room(&match OwnedRoomId::try_from(id.clone()) {
                Ok(id) => id,
                Err(_) => return,
            });
        let Some(room) = room else {
            let _ = events.send(Event::RoomError {
                room: id,
                message: "This room is no longer joined. Select another conversation.".into(),
            });
            return;
        };
        if room.state() == RoomState::Invited {
            let _ = events.send(Event::Timeline {
                room: id.clone(),
                messages: vec![],
            });
            let _ = events.send(Event::HistoryLoaded {
                room: id.clone(),
                direction: Direction::Earlier,
                history: History::Loaded {
                    start: true,
                    present: true,
                },
            });
            let _ = events.send(Event::Members {
                room: id.clone(),
                readers: None,
                members: Ok(vec![]),
            });
            self.invitation = Some(id);
            return;
        }
        if let Ok(Some(draft)) = room.load_composer_draft(None).await
            && matches!(draft.draft_type, ComposerDraftType::NewMessage)
            && !draft.plain_text.trim().is_empty()
        {
            let _ = events.send(Event::Draft {
                room: id.clone(),
                body: draft.plain_text,
            });
        }
        match TimelineBuilder::new(&room).build().await {
            Ok(active) => {
                let (_, stream) = active.subscribe().await;
                self.updates = Box::pin(stream.map(|_| ()));
                let mut active = OpenRoom::new(active);
                watch_members(&mut active, events);
                watch_typing(&mut active, &room, events);
                publish_timeline(&mut active, &self.client, &self.media_sender, events).await;
                // Sync often delivers only the latest event; fill the first screen.
                if active.timeline.items().await.len() < usize::from(HISTORY_PAGE) {
                    load_earlier(&mut active, false, &self.page_sender);
                }
                self.open = Some(active);
            }
            Err(_) => {
                let _ = events.send(Event::RoomError {
                    room: id,
                    message: "Could not open this conversation. Select it again to retry.".into(),
                });
            }
        }
    }

    /// Carries out a command for a Matrix room or the account. Returns false
    /// once signed out, which ends the chat actor.
    pub(crate) async fn command(
        &mut self,
        command: Command,
        voice: &mut voice::Controller,
        events: &UnboundedSender<Event>,
    ) -> bool {
        let session = &self.session;
        let client = &self.client;
        let open = &mut self.open;
        match command {
            Command::CloseRoom => {
                *open = None;
                self.invitation = None;
                self.updates = Box::pin(futures_util::stream::pending());
            }
            Command::Open(id) => {
                // Another network's room opening closes this one, and that's all.
                if Network::of(&id) == Network::Discord {
                    *open = None;
                    self.invitation = None;
                    self.updates = Box::pin(futures_util::stream::pending());
                    return true;
                }
                self.open_room(id, events).await;
            }
            Command::Typing { room, typing } => typing_notice(client, &room, typing),
            Command::MarkRead { room, .. } => mark_read(client, &room),
            Command::FindPeople { query } => find_people(client, query, events),
            Command::StartDm { id, .. } => start_dm(client, id, events),
            Command::Send {
                room,
                body,
                reply,
                options,
                files,
            } => {
                typing_notice(client, &room, false);
                // A Matrix message carries one file, so each goes on its own,
                // then the text. What it replies to goes with the text, or
                // with the first file when there's none. Matrix has no
                // spoiler for a file.
                let mut result = sendable(&body, reply.as_deref(), &files).await;
                let paths: Vec<PathBuf> = files.iter().map(|file| file.path.clone()).collect();
                let without_text = body.trim().is_empty();
                let mut queued = self
                    .half_sent
                    .take_if(|half| half.room == room)
                    .filter(|half| half.files == paths)
                    .map_or(0, |half| half.queued);
                for (at, file) in files.iter().enumerate().skip(queued) {
                    if result.is_err() {
                        break;
                    }
                    let reply = reply
                        .as_deref()
                        .filter(|_| at == 0 && without_text)
                        .map(|item| (item, !options.quiet_reply));
                    result = attach(session, open.as_ref(), &room, file, reply).await;
                    if result.is_ok() {
                        queued += 1;
                    }
                }
                if result.is_ok() && (files.is_empty() || !without_text) {
                    let reply = reply.as_deref().map(|item| (item, !options.quiet_reply));
                    result = send(session, open.as_ref(), &room, &body, reply).await;
                }
                if result.is_err() && queued > 0 {
                    self.half_sent = Some(HalfSent {
                        room: room.clone(),
                        files: paths,
                        queued,
                    });
                }
                let _ = events.send(Event::SendResult { room, body, result });
            }
            // Matrix offers no files to take off or add: `removed` and
            // `added` stay empty.
            Command::Edit {
                room, item, body, ..
            } => {
                let result = edit(session, open.as_ref(), &room, &item, &body)
                    .await
                    .map_err(Into::into);
                let _ = events.send(Event::EditResult { room, item, result });
            }
            Command::Forward {
                room,
                items,
                target,
                note,
                ..
            } => {
                let result = forward(session, open.as_ref(), &room, &items, &target, note).await;
                let _ = events.send(Event::Forwarded {
                    room: target,
                    result,
                });
            }
            Command::React { room, item, key } => {
                let open = open
                    .as_ref()
                    .filter(|open| open.id() == room)
                    .map(|open| (open.timeline.clone(), open.reacting.clone()));
                let events = events.clone();
                // Taking one off waits for the homeserver, also once its
                // room closes.
                tokio::spawn(async move {
                    let result = match (open, parse_item(&item)) {
                        (Some((timeline, turn)), Some(id))
                            if !key.is_empty() && key.len() <= 64 =>
                        {
                            let _turn = turn.lock().await;
                            timeline
                                .toggle_reaction(&id, &key)
                                .await
                                .map(|_| ())
                                .map_err(|_| ())
                        }
                        _ => Err(()),
                    };
                    if result.is_err() {
                        let _ = events.send(Event::RoomError {
                            room,
                            message:
                                "Could not change the reaction. Check your connection and try again."
                                    .into(),
                        });
                    }
                });
            }
            Command::Reactors {
                room,
                item,
                key,
                after,
                limit,
            } => {
                let result = match active_timeline(open.as_ref(), &room) {
                    Some(timeline) => {
                        Ok(reactors(timeline, &item, &key, after.as_deref(), limit).await)
                    }
                    None => Err("Open this conversation again, then retry.".into()),
                };
                let _ = events.send(Event::Reactors {
                    room,
                    item,
                    key,
                    after,
                    limit,
                    result,
                });
            }
            // BACKCORD removes others' Matrix reactions only as Discord's.
            Command::RemoveReactor { .. }
            | Command::RemoveReactions { .. }
            | Command::SuppressEmbeds { .. } => {}
            // BACKCORD shows only Discord's polls.
            Command::Vote { .. }
            | Command::SendPoll { .. }
            | Command::EndPoll { .. }
            | Command::UsedOptions { .. }
            | Command::Voters { .. } => {}
            // BACKCORD pins only Discord's messages.
            Command::Pin { .. } => {}
            // Super reactions are Discord's.
            Command::SuperReact { .. } => {}
            // Matrix's attachments have no address, which copying asks for.
            Command::CopyAttachment { .. } | Command::PreviewFile { .. } => {}
            Command::Delete { room, item, .. } => {
                let timeline = open
                    .as_ref()
                    .filter(|open| open.id() == room)
                    .map(|open| open.timeline.clone());
                let events = events.clone();
                // It waits for the homeserver, also once its room closes.
                tokio::spawn(async move {
                    let result = match (timeline, parse_item(&item)) {
                        (Some(timeline), Some(id)) => {
                            timeline.redact(&id, None).await.map_err(|_| ())
                        }
                        _ => Err(()),
                    };
                    if result.is_err() {
                        let _ = events.send(Event::RoomError {
                            room,
                            message:
                                "Could not delete the message. Check your connection and try again."
                                    .into(),
                        });
                    }
                });
            }
            Command::Retry { room, item } => {
                if let (Some(timeline), Some(id)) =
                    (active_timeline(open.as_ref(), &room), parse_item(&item))
                {
                    // A recoverable failure paused the whole room; resume it too.
                    timeline.room().send_queue().set_enabled(true);
                    let _ = timeline.retry_send(&id, SendTarget::Event).await;
                }
            }
            Command::Cancel { room, item } => {
                let result = match (active_timeline(open.as_ref(), &room), parse_item(&item)) {
                    (Some(timeline), Some(id)) => timeline
                        .abort_send(&id, SendTarget::Event)
                        .await
                        .map_err(|_| ()),
                    _ => Err(()),
                };
                if !matches!(result, Ok(true)) {
                    let _ = events.send(Event::RoomError {
                        room,
                        message: "That message was already sent, so it could not be cancelled."
                            .into(),
                    });
                }
            }
            // Matrix messages carry one attachment.
            Command::SaveAttachment {
                room, item, path, ..
            } => {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                match saved_source(open.as_ref(), &room, &item).await {
                    // It can be gigabytes, and the actor carries out one
                    // command at a time, Discord's too: it saves on its own,
                    // also once its room closes.
                    Ok(source) => {
                        let (client, events) = (client.clone(), events.clone());
                        tokio::spawn(async move {
                            let result = save_attachment(&client, &source, &path).await;
                            let _ = events.send(Event::Saved { room, name, result });
                        });
                    }
                    Err(why) => {
                        let _ = events.send(Event::Saved {
                            room,
                            name,
                            result: Err(why),
                        });
                    }
                }
            }
            // Matrix's images download as they open.
            Command::ViewImage { ahead: true, .. } => {}
            Command::ViewImage {
                room, item, index, ..
            } => {
                view_image(client, open, room, item, index, events).await;
            }
            Command::SaveDraft { room, body } => {
                if let Ok(id) = OwnedRoomId::try_from(room)
                    && let Some(room) = client.get_room(&id)
                {
                    let _ = if body.trim().is_empty() {
                        room.clear_composer_draft(None).await
                    } else {
                        room.save_composer_draft(
                            ComposerDraft {
                                plain_text: body,
                                html_text: None,
                                draft_type: ComposerDraftType::NewMessage,
                                attachments: vec![],
                            },
                            None,
                        )
                        .await
                    };
                }
            }
            Command::Earlier(id) => {
                // Answered as it comes, by `Wake::Page`.
                match open.as_mut().filter(|active| active.id() == id) {
                    Some(active) => load_earlier(active, true, &self.page_sender),
                    None => {
                        let _ = events.send(Event::HistoryLoaded {
                            room: id,
                            direction: Direction::Earlier,
                            history: History::Failed,
                        });
                    }
                }
            }
            Command::Later(id) => match open.as_mut().filter(|active| active.id() == id) {
                // The move on its way answers.
                Some(active) if active.moving.is_some() => {}
                Some(active) if active.focused => {
                    let made = later(active.timeline.clone(), active.paging.clone());
                    move_window(active, Move::Later, &self.move_sender, made);
                }
                active => {
                    let _ = events.send(Event::HistoryLoaded {
                        room: id,
                        direction: Direction::Later,
                        history: active.map_or(History::Failed, |active| active.history()),
                    });
                }
            },
            Command::Around { room, item } => {
                let Some(active) = open.as_mut().filter(|active| active.id() == room) else {
                    let _ = events.send(Event::HistoryLoaded {
                        room,
                        direction: Direction::Around,
                        history: History::Failed,
                    });
                    return true;
                };
                let shown = active.timeline.room().clone();
                move_window(active, Move::Around, &self.move_sender, async move {
                    match parse_item(&item) {
                        Some(TimelineEventItemId::EventId(event)) => {
                            Window::of(&shown, Some(event)).await.map(Some)
                        }
                        _ => Err(()),
                    }
                });
            }
            Command::Present(room) => {
                if let Some(active) = open.as_mut().filter(|active| active.id() == room) {
                    if active.focused {
                        let shown = active.timeline.room().clone();
                        move_window(active, Move::Present, &self.move_sender, async move {
                            Window::of(&shown, None).await.map(Some)
                        });
                    } else if active.moving.take().is_some() {
                        // The window was on its way: what shows stays.
                        publish_timeline(active, client, &self.media_sender, events).await;
                    }
                }
            }
            Command::VisibleMessages { room, items, .. } => {
                if let Some(active) = open.as_mut().filter(|active| active.id() == room) {
                    let visible = items.into_iter().collect();
                    if active.visible != visible {
                        active.visible = visible;
                        publish_timeline(active, client, &self.media_sender, events).await;
                    }
                }
            }
            Command::Recover(key) => {
                if voice.states.borrow().active() {
                    let _ = events.send(Event::Error(
                        "Leave voice before recovering this device.".into(),
                    ));
                    return true;
                }
                // One at a time; the one on its way answers.
                if self.recovering.is_some() {
                    return true;
                }
                // It syncs by itself, for as long as the homeserver takes.
                let (session, checked) = (session.clone(), self.trust_sender.clone());
                self.pause_sync(events).await;
                let task = tokio::spawn(async move {
                    let failed = session.recover(&key).await.is_err();
                    // Before the window hears of it, which may sign out.
                    drop(session);
                    let _ = checked.send(TrustCheck::Recovered { failed });
                });
                self.recovering = Some(AbortOnDrop(task.abort_handle()));
            }
            Command::RefreshTrust => {
                self._asked_trust =
                    Some(check_trust(client, TrustCheck::Asked, &self.trust_sender));
            }
            Command::AnswerInvitation { room, accept } => {
                if accept
                    && let Ok(id) = OwnedRoomId::try_from(room.as_str())
                    && let Some(invited) = client.get_room(&id)
                    && invited.is_direct().await.unwrap_or(false)
                {
                    self.lists.accepted.insert(room.clone());
                }
                answer_invitation(client, room, accept, &self.answer_sender, events);
            }
            Command::RetrySync => self.restart_sync = true,
            Command::Logout => {
                self.recovering = None;
                voice.stop().await;
                if let Some(previous) = self.sync.take() {
                    previous.stop().await;
                }
                match session.logout().await {
                    Ok(()) => {
                        let _ = events.send(Event::LoggedOut);
                        return false;
                    }
                    Err(_) => {
                        voice.restart(session.lease());
                        let _ = events.send(Event::Voice(voice::State::default()));
                        let _ = events.send(Event::Error("Sign-out failed. Your session is kept. Check the connection and try again.".into()));
                        self.restart_sync = true;
                    }
                }
            }
            // `Command::route` sends these elsewhere.
            // Matrix videos and voice messages are files to save for now.
            Command::Voice(_)
            | Command::Discord(_)
            | Command::Aside(_)
            | Command::PlayVideo { .. }
            | Command::WarmVideo { .. }
            | Command::Video(_)
            | Command::PlayVoiceMessage { .. }
            | Command::MoveVoiceMessage { .. }
            | Command::PauseVoiceMessage
            | Command::StopVoiceMessage
            | Command::TuneVoiceMessage(_)
            | Command::PlayOn(_) => {}
        }
        true
    }

    pub(crate) async fn stop(mut self) {
        if let Some(service) = self.sync.take() {
            service.stop().await;
        }
        self.client.remove_event_handler(self.space_handler);
        self.client.remove_event_handler(self.member_handler);
    }
}

/// Says who else is typing in the open room until it closes.
fn watch_typing(active: &mut OpenRoom, room: &Room, events: &UnboundedSender<Event>) {
    let (room, events) = (room.clone(), events.clone());
    active.tasks.spawn(async move {
        let (_guard, mut typing) = room.subscribe_to_typing_notifications();
        let id = room.room_id().to_string();
        loop {
            let users = match typing.recv().await {
                Ok(users) => users,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            };
            let mut names = Vec::new();
            for user in users {
                let name = match room.get_member_no_sync(&user).await {
                    Ok(Some(member)) => member.name().to_owned(),
                    _ => user.localpart().to_owned(),
                };
                names.push(name);
            }
            names.sort();
            let _ = events.send(Event::Typing {
                room: id.clone(),
                names,
                style: None,
            });
        }
    });
}

/// Looks for people to start a DM with in the homeserver's user directory; a full
/// Matrix id is offered even when the directory doesn't list it.
fn find_people(client: &Client, query: String, events: &UnboundedSender<Event>) {
    let query = query.trim().to_owned();
    if query.is_empty() {
        let _ = events.send(Event::People {
            query,
            discord: false,
            people: vec![],
        });
        return;
    }
    let (client, events) = (client.clone(), events.clone());
    tokio::spawn(async move {
        let me = client.user_id().map(ToOwned::to_owned);
        let mut people: Vec<Contact> = match client.search_users(&query, 10).await {
            Ok(found) => found
                .results
                .into_iter()
                .filter(|user| Some(&user.user_id) != me.as_ref())
                .map(|user| Contact {
                    name: user
                        .display_name
                        .unwrap_or_else(|| user.user_id.localpart().to_owned()),
                    detail: user.user_id.to_string(),
                    id: user.user_id.to_string(),
                    avatar: None,
                    discord: false,
                })
                .collect(),
            Err(error) => {
                tracing::debug!(%error, "could not search the Matrix user directory");
                vec![]
            }
        };
        if let Ok(user) = UserId::parse(&query)
            && Some(&user) != me.as_ref()
            && !people.iter().any(|person| person.id == user.as_str())
        {
            people.insert(
                0,
                Contact {
                    name: user.localpart().to_owned(),
                    detail: user.to_string(),
                    id: user.to_string(),
                    avatar: None,
                    discord: false,
                },
            );
        }
        let _ = events.send(Event::People {
            query,
            discord: false,
            people,
        });
    });
}

/// Opens the DM with someone, starting an encrypted one if there's none yet.
fn start_dm(client: &Client, id: String, events: &UnboundedSender<Event>) {
    let (client, events) = (client.clone(), events.clone());
    tokio::spawn(async move {
        let result = match UserId::parse(&id) {
            Ok(user) => match client.get_dm_room(&user) {
                Some(room) => Ok(room.room_id().to_string()),
                None => client
                    .create_dm(&user)
                    .await
                    .map(|room| room.room_id().to_string())
                    .map_err(|error| {
                        tracing::warn!(%error, "could not start a Matrix DM");
                        "Could not start the DM. Check the Matrix id and your connection.".into()
                    }),
            },
            Err(_) => Err("That isn't a Matrix id, such as @name:example.org.".into()),
        };
        let _ = events.send(Event::DmStarted(result));
    });
}

/// Marks a room read with a receipt on its newest event, which the
/// homeserver names, as the room may not be open. The receipt also clears
/// the room's unread flag.
fn mark_read(client: &Client, room: &str) {
    let Some(room) = OwnedRoomId::try_from(room)
        .ok()
        .and_then(|id| client.get_room(&id))
    else {
        return;
    };
    tokio::spawn(async move {
        let mut options = MessagesOptions::backward();
        options.limit = UInt::from(1u32);
        let newest = match room.messages(options).await {
            Ok(messages) => messages
                .chunk
                .iter()
                .find_map(|event| event.event_id().map(ToOwned::to_owned)),
            Err(error) => {
                tracing::debug!(%error, "could not find a room's newest event to mark it read");
                None
            }
        };
        if let Some(event) = newest
            && let Err(error) = room
                .send_single_receipt(ReceiptType::Read, ReceiptThread::Unthreaded, event)
                .await
        {
            tracing::debug!(%error, "could not mark a room read");
        }
    });
}

/// Asks the homeserver for this account's identity, away from the actor;
/// [`Wake::Trust`] then reads whether it trusts this device.
fn check_trust(
    client: &Client,
    check: TrustCheck,
    checked: &UnboundedSender<TrustCheck>,
) -> AbortOnDrop {
    let (client, checked) = (client.clone(), checked.clone());
    let task = tokio::spawn(async move {
        if let Some(user) = client.user_id() {
            let _ = client.encryption().request_user_identity(user).await;
        }
        let _ = checked.send(check);
    });
    AbortOnDrop(task.abort_handle())
}

/// Joins a room this account is invited to, or declines, which whoever is in
/// it sees. An invitation answered already, here or elsewhere, is no fault.
fn answer_invitation(
    client: &Client,
    id: String,
    accept: bool,
    answers: &UnboundedSender<(String, bool)>,
    events: &UnboundedSender<Event>,
) {
    let room = OwnedRoomId::try_from(id.as_str())
        .ok()
        .and_then(|id| client.get_room(&id));
    let (client, answers, events) = (client.clone(), answers.clone(), events.clone());
    tokio::spawn(async move {
        let done = match room {
            Some(room) if room.state() != RoomState::Invited => true,
            // An error may come after joining, as when the DM couldn't be
            // noted as one.
            Some(room) if accept => room.join().await.is_ok() || room.state() == RoomState::Joined,
            Some(room) => decline(&client, &room).await,
            None => false,
        };
        if done {
            let _ = answers.send((id, accept));
        } else {
            let _ = events.send(Event::RoomError {
                room: id,
                message: if accept {
                    "Could not accept the invitation. Check your connection and try again."
                } else {
                    "Could not decline the invitation. Check your connection and try again."
                }
                .into(),
            });
        }
    });
}

/// Declines an invitation. The SDK leaves with a room those it says it
/// replaces: whoever invites could name any room this account is in, so then
/// this one alone is left.
async fn decline(client: &Client, room: &Room) -> bool {
    if room.predecessor_room().is_none() {
        return room.leave().await.is_ok();
    }
    match client
        .send(leave_room::v3::Request::new(room.room_id().to_owned()))
        .await
    {
        Ok(_) => true,
        // Withdrawn already.
        Err(error) => matches!(error.client_api_error_kind(), Some(ErrorKind::Forbidden)),
    }
}

/// Tells the room this account is typing, or stopped; matrix-sdk sends it only
/// when the room needs to hear it again.
fn typing_notice(client: &Client, room: &str, typing: bool) {
    let Some(room) = OwnedRoomId::try_from(room)
        .ok()
        .and_then(|id| client.get_room(&id))
    else {
        return;
    };
    tokio::spawn(async move {
        if let Err(error) = room.typing_notice(typing).await {
            tracing::debug!(%error, "could not send a typing notice");
        }
    });
}

/// Loads the page before the open room's first message, away from the actor,
/// which carries out Discord's commands too; [`Wake::Page`] takes it in. The
/// room's tasks end with it, so one closed meanwhile isn't answered.
fn load_earlier(open: &mut OpenRoom, asked: bool, pages: &UnboundedSender<Page>) {
    let (timeline, turn) = (open.timeline.clone(), open.paging.clone());
    let (room, pages) = (open.id().to_owned(), pages.clone());
    open.tasks.spawn(async move {
        let _turn = turn.lock().await;
        let start = timeline
            .paginate_backwards(HISTORY_PAGE)
            .await
            .map_err(|_| ());
        let _ = pages.send(Page {
            room,
            timeline,
            asked,
            start,
        });
    });
}

/// Reads the open room's joined members in the background, and again as they
/// change, until it closes.
fn watch_members(open: &mut OpenRoom, events: &UnboundedSender<Event>) {
    let (room, changed) = (open.timeline.room().clone(), open.members.clone());
    let events = events.clone();
    open.tasks.spawn(async move {
        after_each_change(&changed, MEMBERS_SETTLE, || {
            read_members(room.clone(), events.clone())
        })
        .await;
    });
}

/// Runs `read` now, then once more `settle` after `changed` is told of
/// something. A reading under way isn't given up for a change: in a large
/// room they come faster than its members do.
async fn after_each_change<F: Future<Output = ()>>(
    changed: &Notify,
    settle: Duration,
    mut read: impl FnMut() -> F,
) {
    loop {
        read().await;
        changed.notified().await;
        tokio::time::sleep(settle).await;
    }
}

/// Reads a room's joined members. The first read fetches the full list from
/// the homeserver, because sync loads members lazily.
async fn read_members(room: Room, events: UnboundedSender<Event>) {
    let members = room
        .members(RoomMemberships::JOIN)
        .await
        .map(|members| {
            let mut members: Vec<_> = members
                .iter()
                .map(|member| ChatMember {
                    bot: false,
                    id: member.user_id().to_string(),
                    name: member
                        .display_name()
                        .map_or_else(|| member.user_id().to_string(), ToOwned::to_owned),
                    username: None,
                    role: match member.power_level() {
                        UserPowerLevel::Int(level) => match i64::from(level) {
                            100.. => Role::Admin,
                            50.. => Role::Moderator,
                            _ => Role::Member,
                        },
                        // A room creator's level is infinite.
                        _ => Role::Admin,
                    },
                    avatar: None,
                    group: None,
                    group_icon: None,
                    role_icon: None,
                    presence: None,
                    color: None,
                    activity: None,
                    activities: Default::default(),
                    roles: Default::default(),
                    timed_out_until: None,
                    tag: None,
                    decoration: None,
                    nameplate: None,
                    style: None,
                    boosting_since: None,
                })
                .collect();
            sort_members(&mut members);
            members
        })
        .map_err(|_| "Could not load the member list. Open the channel again to retry.");
    let _ = events.send(Event::Members {
        room: room.room_id().to_string(),
        readers: None,
        members,
    });
}

/// A room this account is invited to, as the window lists Discord's message
/// requests.
async fn invitation(room: &Room) -> ChatRoom {
    let details = room.invite_details().await.ok();
    let inviter = details.as_ref().map(|invite| invite.inviter_id.to_string());
    let listed = chat_room(room).await;
    // A DM may have no name but who invites.
    let name = match (room.cached_display_name(), details) {
        (None | Some(RoomDisplayName::Empty), Some(invite)) => invite
            .inviter
            .as_ref()
            .and_then(|member| member.display_name())
            .map_or_else(|| invite.inviter_id.to_string(), ToOwned::to_owned),
        _ => listed.name.clone(),
    };
    ChatRoom {
        name,
        request: true,
        category: REQUESTS.into(),
        read_only: true,
        reacts: Reacts::None,
        // What the requests are listed by, a DM's or not.
        direct: true,
        voice: false,
        person: inviter.clone().filter(|_| listed.direct),
        preview: inviter.map(|text| {
            Box::new(RequestPreview {
                text,
                ..Default::default()
            })
        }),
        ..listed
    }
}

async fn chat_room(room: &Room) -> ChatRoom {
    let direct = room.is_direct().await.unwrap_or(false);
    // A DM's other person, when it's with exactly one Matrix user.
    let targets = room.direct_targets();
    let person = match (direct, targets.len()) {
        (true, 1) => targets
            .iter()
            .map(ToString::to_string)
            .find(|target| target.starts_with('@')),
        _ => None,
    };
    ChatRoom {
        id: room.room_id().to_string(),
        network: Network::Matrix,
        capabilities: Network::Matrix.capabilities(),
        name: room
            .cached_display_name()
            .map(|name| name.to_string())
            .unwrap_or_else(|| room.room_id().to_string()),
        direct,
        voice: room.is_call(),
        encrypted: room.encryption_state().is_encrypted(),
        members: room.joined_members_count(),
        online: None,
        // Counted on this device from read receipts. For a room that isn't open,
        // sync often delivers only the newest event, so this shows that something
        // is unread rather than how much; encrypted mentions are found the same way.
        unread: room.num_unread_messages(),
        unread_count: None,
        mentions: room.num_unread_mentions(),
        muted: false,
        behind: false,
        last_read: room
            .read_receipts()
            .latest_active
            .map(|receipt| format!("e:{}", receipt.event_id)),
        locked: false,
        join_locked: false,
        read_only: false,
        reacts: Reacts::Any,
        slowed: false,
        slowmode: 0,
        timed_out_until: None,
        category: String::new(),
        category_id: None,
        request: false,
        person,
        people: vec![],
        ringing: vec![],
        incoming: false,
        avatar: None,
        upload_limit: MAX_ATTACHMENT_BYTES,
        voice_messages: false,
        presence: None,
        activity: None,
        activities: Default::default(),
        parent: None,
        forum: false,
        mark: Default::default(),
        unlisted: false,
        tag: None,
        decoration: None,
        nameplate: None,
        style: None,
        official: false,
        empty: false,
        preview: None,
        voice_started: None,
        voice_limit: 0,
        voice_moves: false,
        voice_status: None,
        voice_status_emoji: Vec::new(),
        voice_activities: Vec::new(),
    }
}

async fn room_index(client: &Client, lists: &mut Lists) -> RoomIndex {
    let mut result = Vec::new();
    let mut servers = Vec::new();
    let spaces: Vec<_> = client
        .joined_rooms()
        .into_iter()
        .filter(|room| room.is_space())
        .collect();
    let children = &mut lists.children;
    children.retain(|id, _| spaces.iter().any(|space| space.room_id() == id.as_str()));
    for space in spaces {
        // One that can't be read now is read with the next list.
        if !children.contains_key(space.room_id().as_str())
            && let Ok(links) = space
                .get_state_events_static::<SpaceChildEventContent>()
                .await
        {
            let links = links
                .into_iter()
                .filter_map(|raw| {
                    let event = raw.deserialize().ok()?;
                    if event.as_sync()?.as_original()?.content.via.is_empty() {
                        return None;
                    }
                    Some(event.state_key().to_string())
                })
                .collect();
            children.insert(space.room_id().to_string(), links);
        }
        servers.push(ChatServer {
            id: space.room_id().to_string(),
            name: space
                .cached_display_name()
                .map(|name| name.to_string())
                .unwrap_or_else(|| space.room_id().to_string()),
            channels: Vec::new(),
            discord: false,
            muted: false,
            unavailable: false,
            icon: None,
            folder: None,
            hide_muted: false,
            community: false,
            pinned: Vec::new(),
            ..Default::default()
        });
    }
    for room in client
        .joined_rooms()
        .into_iter()
        .filter(|room| !room.is_space())
    {
        let mut listed = chat_room(&room).await;
        if listed.direct {
            lists.accepted.remove(&listed.id);
        } else {
            listed.direct = lists.accepted.contains(&listed.id);
        }
        result.push(listed);
    }
    // One to a room outside every joined Space isn't listed: once accepted,
    // the window would have no place for it.
    let invited = client.invited_rooms();
    lists
        .declined
        .retain(|id| invited.iter().any(|room| room.room_id() == id.as_str()));
    for room in invited {
        let id = room.room_id().as_str();
        let shown = !lists.declined.contains(id)
            && (room.is_space()
                || room.is_direct().await.unwrap_or(false)
                || children.values().flatten().any(|child| child == id));
        if shown {
            result.push(invitation(&room).await);
        }
    }
    result.sort_by(|a, b| {
        b.direct
            .cmp(&a.direct)
            .then_with(|| a.voice.cmp(&b.voice))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    let joined: HashSet<_> = result
        .iter()
        .filter(|room| !room.request)
        .map(|room| room.id.as_str())
        .collect();
    for server in &mut servers {
        let mut visited = HashSet::new();
        let mut pending = vec![server.id.clone()];
        while let Some(id) = pending.pop() {
            if !visited.insert(id.clone()) {
                continue;
            }
            if let Some(links) = children.get(&id) {
                pending.extend(links.iter().cloned());
            } else if joined.contains(id.as_str()) {
                server.channels.push(id);
            }
        }
        server.channels.sort();
    }
    servers.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    RoomIndex {
        rooms: result,
        servers,
    }
}

pub fn item_key(id: &TimelineEventItemId) -> String {
    match id {
        TimelineEventItemId::EventId(id) => format!("e:{id}"),
        TimelineEventItemId::TransactionId(id) => format!("t:{id}"),
    }
}

fn parse_item(key: &str) -> Option<TimelineEventItemId> {
    if let Some(id) = key.strip_prefix("e:") {
        OwnedEventId::try_from(id)
            .ok()
            .map(TimelineEventItemId::EventId)
    } else {
        key.strip_prefix("t:")
            .filter(|id| !id.is_empty())
            .map(|id| TimelineEventItemId::TransactionId(OwnedTransactionId::from(id)))
    }
}

/// Who reacted to `item` with `key`, in the order they reacted: up to
/// `limit` of them, after the one with id `after`. The timeline holds them
/// all, so only their names are looked up.
async fn reactors(
    timeline: &Timeline,
    item: &str,
    key: &str,
    after: Option<&str>,
    limit: u32,
) -> Vec<Reactor> {
    let senders: Vec<OwnedUserId> = {
        let items = timeline.items().await;
        let Some(event) = items
            .iter()
            .filter_map(|item| item.as_event())
            .find(|event| item_key(&event.identifier()) == item)
        else {
            return Vec::new();
        };
        let Some(senders) = event.reactions().get(key) else {
            return Vec::new();
        };
        let start = after
            .and_then(|after| senders.keys().position(|sender| sender.as_str() == after))
            .map_or(0, |at| at + 1);
        senders
            .keys()
            .skip(start)
            .take(limit as usize)
            .cloned()
            .collect()
    };
    let own = timeline.room().own_user_id().to_owned();
    let own = Some(&*own);
    let mut people = Vec::with_capacity(senders.len());
    for sender in senders {
        let name = match timeline.room().get_member_no_sync(&sender).await {
            Ok(Some(member)) => member.name().to_owned(),
            _ => sender.localpart().to_owned(),
        };
        people.push(Reactor {
            id: sender.to_string(),
            name,
            username: sender.to_string(),
            avatar: String::new(),
            me: own == Some(&*sender),
        });
    }
    people
}

fn active_timeline<'a>(open: Option<&'a OpenRoom>, room: &str) -> Option<&'a Timeline> {
    open.filter(|open| open.id() == room)
        .map(|open| open.timeline.as_ref())
}

/// BACKCORD sends only from a cross-signed device, into joined encrypted rooms.
async fn writable<'a>(
    session: &Session,
    open: Option<&'a OpenRoom>,
    room: &str,
) -> Result<&'a Timeline, &'static str> {
    if !session.device_is_trusted().await.unwrap_or(false) {
        return Err(
            "Verify this device before sending. Use your recovery key or another Matrix client.",
        );
    }
    let timeline =
        active_timeline(open, room).ok_or("Open this conversation again, then retry.")?;
    let room: &Room = timeline.room();
    if room.state() != matrix_sdk::RoomState::Joined || !room.encryption_state().is_encrypted() {
        return Err("Sending is available only in joined, encrypted rooms.");
    }
    Ok(timeline)
}

fn check_text(body: &str) -> Result<(), &'static str> {
    if body.trim().is_empty() || body.len() > MAX_MESSAGE_BYTES {
        Err("Messages must contain text and be under 16 KB.")
    } else {
        Ok(())
    }
}

/// Whether all of a message can go, looked at before any of it does: its
/// text, what it replies to and each of its files.
async fn sendable(
    body: &str,
    reply: Option<&str>,
    files: &[OutgoingFile],
) -> Result<(), &'static str> {
    if files.is_empty() || !body.trim().is_empty() {
        check_text(body)?;
    }
    if let Some(item) = reply {
        reply_to(item, false, false)?;
    }
    for file in files {
        check_file(&file.path).await?;
    }
    Ok(())
}

/// The size of the file at `path`, when it can be sent.
async fn check_file(path: &Path) -> Result<u64, &'static str> {
    const UNREAD: &str = "BACKCORD could not read that file.";
    let metadata = tokio::fs::metadata(path).await.map_err(|_| UNREAD)?;
    if !metadata.is_file() {
        return Err("Choose a file to send.");
    }
    if metadata.len() > MAX_ATTACHMENT_BYTES {
        return Err("Files must be 50 MB or smaller.");
    }
    tokio::fs::File::open(path).await.map_err(|_| UNREAD)?;
    Ok(metadata.len())
}

/// What a reply to `item` says it answers, mentioning who wrote it when it
/// should `ping` them.
fn reply_to(item: &str, threaded: bool, ping: bool) -> Result<ReplyTo, &'static str> {
    let Some(TimelineEventItemId::EventId(event_id)) = parse_item(item) else {
        return Err("You can reply once that message has been sent.");
    };
    Ok(ReplyTo {
        event_id,
        enforce_thread: if threaded {
            EnforceThread::Threaded(ReplyWithinThread::Yes)
        } else {
            EnforceThread::MaybeThreaded
        },
        add_mentions: if ping {
            AddMentions::Yes
        } else {
            AddMentions::No
        },
    })
}

async fn send(
    session: &Session,
    open: Option<&OpenRoom>,
    room: &str,
    body: &str,
    reply: Option<(&str, bool)>,
) -> Result<(), &'static str> {
    check_text(body)?;
    let timeline = writable(session, open, room).await?;
    let mut content = RoomMessageEventContentWithoutRelation::text_markdown(body);
    content.mentions = Some(mentioned(body));
    let queued = match reply {
        Some((item, ping)) => {
            let reply = reply_to(item, timeline.is_threaded(), ping)?;
            if ping {
                timeline.send_reply(content, reply.event_id).await
            } else {
                // As send_reply does, without mentioning who's replied to.
                let content = timeline
                    .room()
                    .make_reply_event(content, reply)
                    .await
                    .map_err(|_| "BACKCORD could not find the message to reply to.")?;
                timeline.send(content.into()).await
            }
        }
        None => timeline.send(content.with_relation(None).into()).await,
    };
    queued.map_err(|_| "BACKCORD could not queue this message. Your draft is kept.")?;
    // The queue owns the message now, including across restarts.
    let _ = timeline.room().clear_composer_draft(None).await;
    Ok(())
}

async fn edit(
    session: &Session,
    open: Option<&OpenRoom>,
    room: &str,
    item: &str,
    body: &str,
) -> Result<(), &'static str> {
    let timeline = writable(session, open, room).await?;
    let id = parse_item(item).ok_or("This message can no longer be edited.")?;
    let items = timeline.items().await;
    let event = items
        .iter()
        .filter_map(|item| item.as_event())
        .find(|event| item_key(&event.identifier()) == item);
    let edited = match event.and_then(|event| Some((event, message_type(event)?))) {
        Some((event, MessageType::Emote(_))) => {
            edited_emote(&display_name(event.sender(), event.sender_profile()), body)?
        }
        Some((_, kind)) => edited_content(is_media(kind), body)?,
        None => edited_content(false, body)?,
    };
    timeline
        .edit(&id, edited)
        .await
        .map_err(|_| "This message can no longer be edited.")
}

/// Whether a message is a file, whose text is its caption.
fn is_media(kind: &MessageType) -> bool {
    matches!(
        kind,
        MessageType::Image(_)
            | MessageType::File(_)
            | MessageType::Video(_)
            | MessageType::Audio(_)
    )
}

/// What an edit to `body` sends. A file's changes only its caption, which
/// may go: a text in its place would take the file from everyone.
fn edited_content(media: bool, body: &str) -> Result<EditedContent, &'static str> {
    let uncaptioned = media && body.trim().is_empty();
    if !uncaptioned {
        check_text(body)?;
    }
    let mentions = Some(mentioned(body));
    if media {
        let caption = (!uncaptioned).then(|| body.to_owned());
        return Ok(EditedContent::MediaCaption {
            formatted_caption: caption.as_deref().and_then(FormattedBody::markdown),
            caption,
            mentions,
        });
    }
    let mut content = RoomMessageEventContentWithoutRelation::text_markdown(body);
    content.mentions = mentions;
    Ok(EditedContent::RoomMessage(content))
}

/// What an edit of an action, as Element's `/me` sends, to `body` sends: an
/// action still, without the name BACKCORD shows before it.
fn edited_emote(author: &str, body: &str) -> Result<EditedContent, &'static str> {
    let action = body
        .strip_prefix(author)
        .and_then(|rest| rest.strip_prefix(' '))
        .unwrap_or(body);
    check_text(action)?;
    let mut content = RoomMessageEventContentWithoutRelation::emote_markdown(action);
    content.mentions = Some(mentioned(action));
    Ok(EditedContent::RoomMessage(content))
}

/// The people a message's Markdown links to, as the composer's mentions do, so
/// they're mentioned on purpose and notified.
fn mentioned(body: &str) -> Mentions {
    const LINK: &str = "](https://matrix.to/#/";
    let users = body.match_indices(LINK).filter_map(|(at, _)| {
        let rest = &body[at + LINK.len()..];
        UserId::parse(&rest[..rest.find(')')?]).ok()
    });
    Mentions::with_user_ids(users)
}

/// Forward a message's current content, without its reply or edit relations,
/// into another joined encrypted room, then `note` as a message of its own.
/// An attachment keeps its encrypted file, whose key travels inside the new,
/// encrypted event.
async fn forward(
    session: &Session,
    open: Option<&OpenRoom>,
    room: &str,
    items: &[String],
    target: &str,
    note: Option<String>,
) -> Result<(), ForwardFailure> {
    let mut forwarded = None;
    for item in items {
        forwarded = Some(
            forward_message(session, open, room, item, target)
                .await
                .map_err(|why| ForwardFailure::Forward(why.into()))?,
        );
    }
    let Some(target) = forwarded else {
        return Err(ForwardFailure::Forward(
            "This message can't be forwarded.".into(),
        ));
    };
    let Some(note) = note else {
        return Ok(());
    };
    check_text(&note).map_err(|why| ForwardFailure::Note(why.into()))?;
    let mut content = RoomMessageEventContent::text_markdown(&note);
    content.mentions = Some(mentioned(&note));
    target
        .send_queue()
        .send(content.into())
        .await
        .map(|_| ())
        .map_err(|_| {
            ForwardFailure::Note(
                "BACKCORD could not queue the message you added. Check your connection.".into(),
            )
        })
}

/// Queues a copy of a message's current content in `target`, which it
/// gives back.
async fn forward_message(
    session: &Session,
    open: Option<&OpenRoom>,
    room: &str,
    item: &str,
    target: &str,
) -> Result<matrix_sdk::Room, &'static str> {
    if !session.device_is_trusted().await.unwrap_or(false) {
        return Err(
            "Verify this device before forwarding. Use your recovery key or another Matrix client.",
        );
    }
    let timeline =
        active_timeline(open, room).ok_or("Open this conversation again, then retry.")?;
    let id = parse_item(item).ok_or("This message can't be forwarded.")?;
    let content = timeline
        .items()
        .await
        .iter()
        .filter_map(|item| item.as_event())
        .find(|event| event.identifier() == id)
        .and_then(|event| match event.content() {
            TimelineItemContent::MsgLike(content) => match &content.kind {
                MsgLikeKind::Message(message) => Some(message.msgtype().clone()),
                _ => None,
            },
            _ => None,
        })
        .ok_or("This message can't be forwarded.")?;
    let target = OwnedRoomId::try_from(target)
        .ok()
        .and_then(|id| timeline.room().client().get_room(&id))
        .ok_or("That conversation is no longer joined.")?;
    if target.state() != matrix_sdk::RoomState::Joined || !target.encryption_state().is_encrypted()
    {
        return Err("Forwarding is available only into joined, encrypted rooms.");
    }
    target
        .send_queue()
        .send(RoomMessageEventContent::new(content).into())
        .await
        .map_err(
            |_| "BACKCORD could not queue the forwarded message. Check your connection and retry.",
        )?;
    Ok(target)
}

fn mime_for(path: &Path) -> mime::Mime {
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "png" => mime::IMAGE_PNG,
        "jpg" | "jpeg" => mime::IMAGE_JPEG,
        "gif" => mime::IMAGE_GIF,
        "webp" => "image/webp"
            .parse()
            .unwrap_or(mime::APPLICATION_OCTET_STREAM),
        "txt" | "log" | "md" => mime::TEXT_PLAIN_UTF_8,
        "pdf" => mime::APPLICATION_PDF,
        "json" => mime::APPLICATION_JSON,
        "mp3" => "audio/mpeg"
            .parse()
            .unwrap_or(mime::APPLICATION_OCTET_STREAM),
        "ogg" | "opus" => "audio/ogg"
            .parse()
            .unwrap_or(mime::APPLICATION_OCTET_STREAM),
        "mp4" => "video/mp4"
            .parse()
            .unwrap_or(mime::APPLICATION_OCTET_STREAM),
        "webm" => "video/webm"
            .parse()
            .unwrap_or(mime::APPLICATION_OCTET_STREAM),
        "zip" => "application/zip"
            .parse()
            .unwrap_or(mime::APPLICATION_OCTET_STREAM),
        _ => mime::APPLICATION_OCTET_STREAM,
    }
}

/// The name a file goes under: the one it was given, else its own.
fn sent_name(file: &OutgoingFile) -> Option<String> {
    match &file.name {
        Some(name) => Some(name.clone()),
        None => Some(file.path.file_name()?.to_str()?.to_owned()),
    }
}

async fn attach(
    session: &Session,
    open: Option<&OpenRoom>,
    room: &str,
    file: &OutgoingFile,
    reply: Option<(&str, bool)>,
) -> Result<(), &'static str> {
    let timeline = writable(session, open, room).await?;
    let path = file.path.as_path();
    let reply = match reply {
        Some((item, ping)) => Some(reply_to(item, timeline.is_threaded(), ping)?),
        None => None,
    };
    let name = sent_name(file).ok_or("BACKCORD could not read that file.")?;
    let size = UInt::new(check_file(path).await?);
    let mime = mime_for(path);
    let info = if mime.type_() == mime::IMAGE {
        let file = path.to_owned();
        let dimensions = tokio::task::spawn_blocking(move || {
            image::ImageReader::open(file)
                .ok()?
                .with_guessed_format()
                .ok()?
                .into_dimensions()
                .ok()
        })
        .await
        .ok()
        .flatten();
        AttachmentInfo::Image(BaseImageInfo {
            width: dimensions.and_then(|(width, _)| UInt::new(width.into())),
            height: dimensions.and_then(|(_, height)| UInt::new(height.into())),
            size,
            blurhash: None,
            is_animated: None,
        })
    } else {
        AttachmentInfo::File(BaseFileInfo { size })
    };
    // The send queue encrypts and uploads the file, survives restarts, and
    // shows a local echo until the server confirms it.
    let data = tokio::fs::read(path)
        .await
        .map_err(|_| "BACKCORD could not read that file.")?;
    timeline
        .room()
        .send_queue()
        .send_attachment(
            name,
            mime,
            data,
            AttachmentConfig::new().info(info).reply(reply),
        )
        .await
        .map(|_| ())
        .map_err(|_| "BACKCORD could not queue that file. Check that it is readable and retry.")
}

/// The media source and display name of an item's attachment.
fn attachment_source(item: &EventTimelineItem) -> Option<(MediaSource, String)> {
    match message_type(item)? {
        MessageType::Image(content) => Some((content.source.clone(), content.filename().into())),
        MessageType::File(content) => Some((content.source.clone(), content.filename().into())),
        MessageType::Video(content) => Some((content.source.clone(), content.filename().into())),
        MessageType::Audio(content) => Some((content.source.clone(), content.filename().into())),
        _ => None,
    }
}

/// The full-size source of an item's image.
fn image_source(item: &EventTimelineItem) -> Option<MediaSource> {
    match message_type(item)? {
        MessageType::Image(content) => Some(content.source.clone()),
        _ => None,
    }
}

/// A file, video or recording's caption, file name and size in bytes.
fn file_parts(kind: &MessageType) -> Option<(Option<&str>, &str, Option<UInt>)> {
    Some(match kind {
        MessageType::File(content) => (
            content.caption(),
            content.filename(),
            content.info.as_ref().and_then(|info| info.size),
        ),
        MessageType::Video(content) => (
            content.caption(),
            content.filename(),
            content.info.as_ref().and_then(|info| info.size),
        ),
        MessageType::Audio(content) => (
            content.caption(),
            content.filename(),
            content.info.as_ref().and_then(|info| info.size),
        ),
        _ => return None,
    })
}

/// What kind of message an item is, when it's a message.
fn message_type(item: &EventTimelineItem) -> Option<&MessageType> {
    let TimelineItemContent::MsgLike(content) = item.content() else {
        return None;
    };
    let MsgLikeKind::Message(message) = &content.kind else {
        return None;
    };
    Some(message.msgtype())
}

/// Downloads an item's image and decodes it for the viewer, in the open
/// room's tasks, so closing the room cancels it.
async fn view_image(
    client: &Client,
    open: &mut Option<OpenRoom>,
    room: String,
    item: String,
    index: usize,
    events: &UnboundedSender<Event>,
) {
    let source = match (active_timeline(open.as_ref(), &room), parse_item(&item)) {
        (Some(timeline), Some(id)) if index == 0 => timeline
            .items()
            .await
            .iter()
            .filter_map(|item| item.as_event())
            .find(|event| event.identifier() == id)
            .and_then(image_source),
        _ => None,
    };
    let (Some(open), Some(source)) = (open.as_mut(), source) else {
        let _ = events.send(Event::Image {
            room,
            item,
            index,
            picture: Err("This image is no longer available."),
        });
        return;
    };
    let (client, events) = (client.clone(), events.clone());
    open.tasks.spawn(async move {
        let picture =
            match matrix_media::content(&client, &source, MAX_PREVIEW_DOWNLOAD_BYTES).await {
                Ok(data) => tokio::task::spawn_blocking(move || decode_view(&data))
                    .await
                    .ok()
                    .flatten()
                    .map(Arc::new)
                    .ok_or("BACKCORD can't show this image. Save it to open it elsewhere."),
                Err(matrix_media::Failed::TooLarge) => {
                    Err("This image is too large to show here. Save it to open it elsewhere.")
                }
                Err(_) => Err(
                    "BACKCORD couldn't download this image. Check your connection and try again.",
                ),
            };
        let _ = events.send(Event::Image {
            room,
            item,
            index,
            picture,
        });
    });
}

/// The attachment of an item in the open room, to save.
async fn saved_source(
    open: Option<&OpenRoom>,
    room: &str,
    item: &str,
) -> Result<MediaSource, &'static str> {
    let timeline =
        active_timeline(open, room).ok_or("Open this conversation again, then retry.")?;
    let id = parse_item(item).ok_or("This file is no longer available.")?;
    timeline
        .items()
        .await
        .iter()
        .filter_map(|item| item.as_event())
        .find(|event| event.identifier() == id)
        .and_then(attachment_source)
        .map(|(source, _)| source)
        .ok_or("This file is no longer available.")
}

async fn save_attachment(
    client: &Client,
    source: &MediaSource,
    path: &Path,
) -> Result<(), &'static str> {
    matrix_media::save(client, source, MAX_SAVE_BYTES, path)
        .await
        .map_err(|failed| match failed {
            matrix_media::Failed::TooLarge => "This file is larger than BACKCORD saves.",
            matrix_media::Failed::Write => {
                "BACKCORD could not write the file there. Choose another folder."
            }
            matrix_media::Failed::Download | matrix_media::Failed::Decrypt => {
                "BACKCORD could not download or decrypt this file. Check your connection and retry."
            }
        })
}

/// The largest attachment BACKCORD saves. It goes to disk as it arrives; a
/// sender can't make it larger by saying it's small.
const MAX_SAVE_BYTES: u64 = 4 << 30;

fn media_key(source: &MediaSource) -> String {
    match source {
        MediaSource::Plain(uri) => uri.to_string(),
        MediaSource::Encrypted(file) => file.url.to_string(),
    }
}

/// A Matrix notification as BACKCORD shows it: a new message the push rules say should
/// notify, sent by someone else since BACKCORD started.
async fn notification_of(
    notification: matrix_sdk::sync::Notification,
    room: &Room,
    client: &Client,
    started: matrix_sdk::ruma::MilliSecondsSinceUnixEpoch,
) -> Option<Notification> {
    use matrix_sdk::{
        deserialized_responses::RawAnySyncOrStrippedTimelineEvent,
        ruma::events::{AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent},
    };
    if !notification
        .actions
        .iter()
        .any(|action| action.should_notify())
    {
        return None;
    }
    let RawAnySyncOrStrippedTimelineEvent::Sync(raw) = &notification.event else {
        return None;
    };
    let event = raw.deserialize().ok()?;
    if event.origin_server_ts() < started || client.user_id() == Some(event.sender()) {
        return None;
    }
    let AnySyncTimelineEvent::MessageLike(event) = event else {
        return None;
    };
    let body = match &event {
        AnySyncMessageLikeEvent::RoomMessage(SyncMessageLikeEvent::Original(message)) => {
            match &message.content.msgtype {
                MessageType::Image(_) => "Sent a picture".into(),
                MessageType::File(_) | MessageType::Video(_) | MessageType::Audio(_) => {
                    "Sent a file".into()
                }
                other => notification_text(other.body()),
            }
        }
        AnySyncMessageLikeEvent::RoomEncrypted(_) => "Encrypted message".into(),
        _ => return None,
    };
    let author = match room.get_member_no_sync(event.sender()).await {
        Ok(Some(member)) => member.name().to_owned(),
        _ => event.sender().to_string(),
    };
    Some(Notification {
        room: room.room_id().to_string(),
        author,
        body,
        avatar: None,
        mention: notification
            .actions
            .iter()
            .any(|action| action.is_highlight()),
        english_body: false,
        told: Default::default(),
    })
}

fn display_name(
    sender: &UserId,
    profile: &TimelineDetails<matrix_sdk_ui::timeline::Profile>,
) -> String {
    match profile {
        TimelineDetails::Ready(profile) => profile
            .display_name
            .clone()
            .unwrap_or_else(|| sender.to_string()),
        _ => sender.to_string(),
    }
}

/// Whether a message calls on `own` other than by replying: with @room,
/// or by its user ID in the text or a link to it in the formatted text, as
/// a mention pill is. A reply lists whom it answers in its mentions, so
/// those alone don't tell.
fn calls_by_name(text: &matrix_sdk_ui::timeline::Message, own: &UserId) -> bool {
    let formatted = match text.msgtype() {
        MessageType::Text(content) => content.formatted.as_ref(),
        MessageType::Notice(content) => content.formatted.as_ref(),
        MessageType::Emote(content) => content.formatted.as_ref(),
        _ => None,
    };
    let own = own.as_str();
    // A matrix.to link may escape the ID's `@` and `:`.
    let escaped = own.replace('@', "%40").replace(':', "%3A");
    text.mentions().is_some_and(|mentions| mentions.room)
        || text.body().contains(own)
        || formatted.is_some_and(|formatted| {
            formatted.body.contains(own) || formatted.body.contains(&escaped)
        })
}

fn summary(content: &TimelineItemContent) -> String {
    match content {
        TimelineItemContent::MsgLike(content) => match &content.kind {
            MsgLikeKind::Message(message) => match message.msgtype() {
                MessageType::Image(_) => "Image".into(),
                MessageType::File(content) => content.filename().into(),
                _ => plain_snippet(message.body()),
            },
            MsgLikeKind::Redacted => "Message deleted".into(),
            MsgLikeKind::UnableToDecrypt(_) => "Encrypted message".into(),
            MsgLikeKind::Sticker(_) => "Sticker".into(),
            MsgLikeKind::Poll(_) => "Poll".into(),
            _ => "Message".into(),
        },
        _ => "Message".into(),
    }
}

/// Makes `message` a line that says its author sent a sticker or a poll,
/// which BACKCORD doesn't show on Matrix; `about` is what it says in words.
fn unshown(message: &mut ChatMessage, kind: NoticeKind, about: &str) {
    // A notice's `{}` is where a name goes.
    let about = plain_snippet(about).replace("{}", "{ }");
    let what = match kind {
        NoticeKind::Poll => "poll",
        _ => "sticker",
    };
    let text = if about.trim().is_empty() {
        format!("sent a {what}.")
    } else {
        format!("sent a {what}: {about}")
    };
    message.body = format!("{} {text}", message.author);
    message.notice = Some(Notice { kind, text });
}

async fn publish_timeline(
    open: &mut OpenRoom,
    client: &Client,
    media: &UnboundedSender<(String, String, Option<Arc<Picture>>)>,
    events: &UnboundedSender<Event>,
) {
    let room = open.id().to_owned();
    let own = client.user_id().map(ToOwned::to_owned);
    let items = open.timeline.items().await;
    let mut messages = Vec::new();
    let mut wanted = HashSet::new();
    for item in items.iter() {
        let Some(event) = item.as_event() else {
            continue;
        };
        let TimelineItemContent::MsgLike(content) = event.content() else {
            continue;
        };
        let key = item_key(&event.identifier());
        let mut message = ChatMessage {
            id: open.rows.id(&item.unique_id().0, &key),
            item: key,
            author: display_name(event.sender(), event.sender_profile()),
            sender: event.sender().to_string(),
            own: event.is_own(),
            // Push rules decide what mentions this account in Matrix.
            mentions_me: !event.is_own() && event.is_highlighted(),
            ..Default::default()
        };
        match &content.kind {
            MsgLikeKind::Message(text) => {
                message.edited = text.is_edited();
                match text.msgtype() {
                    MessageType::Text(content) => {
                        message.body.clone_from(&content.body);
                        message.formatted = content.formatted.is_some();
                    }
                    MessageType::Notice(content) => {
                        message.body.clone_from(&content.body);
                        message.formatted = content.formatted.is_some();
                    }
                    MessageType::Emote(content) => {
                        message.body = format!("{} {}", message.author, content.body);
                    }
                    MessageType::Image(content) => {
                        message.body = content.caption().unwrap_or_default().into();
                        let size = content
                            .info
                            .as_ref()
                            .and_then(|info| info.size)
                            .map(u64::from);
                        // Prefer the sender's thumbnail; it is encrypted like the file.
                        let source = content
                            .info
                            .as_ref()
                            .and_then(|info| info.thumbnail_source.clone())
                            .unwrap_or_else(|| content.source.clone());
                        let key = media_key(&source);
                        let visible = open.visible.contains(&message.item);
                        if visible {
                            wanted.insert(key.clone());
                        }
                        let cached = visible.then(|| open.pictures.get(&key).cloned()).flatten();
                        if visible && cached.is_none() && open.requested.insert(key.clone()) {
                            let client = client.clone();
                            let media = media.clone();
                            let room = room.clone();
                            let too_large = size
                                .is_some_and(|size| size > MAX_PREVIEW_DOWNLOAD_BYTES as u64)
                                && key == media_key(&content.source);
                            open.tasks.spawn(async move {
                                let picture = if too_large {
                                    None
                                } else {
                                    match matrix_media::content(
                                        &client,
                                        &source,
                                        MAX_PREVIEW_DOWNLOAD_BYTES,
                                    )
                                    .await
                                    {
                                        Ok(data) => tokio::task::spawn_blocking(move || {
                                            decode_preview(&data)
                                        })
                                        .await
                                        .ok()
                                        .flatten()
                                        .map(Arc::new),
                                        _ => None,
                                    }
                                };
                                let _ = media.send((room, key, picture));
                            });
                        }
                        let dimensions = content.info.as_ref().and_then(|info| {
                            let side = |side: Option<UInt>| u32::try_from(u64::from(side?)).ok();
                            Some((side(info.width)?, side(info.height)?))
                        });
                        message.attachments = vec![Attachment {
                            name: content.filename().into(),
                            size,
                            image: true,
                            dimensions,
                            preview_failed: matches!(cached, Some(None)),
                            placeholder: None,
                            shown_size: None,
                            placement: Placement::Message,
                            gif: None,
                            url: None,
                            spoiler: false,
                            video: false,
                            preview: cached.flatten(),
                            description: None,
                            ..Default::default()
                        }];
                    }
                    MessageType::File(_) | MessageType::Video(_) | MessageType::Audio(_) => {
                        // Files, videos and recordings all show as a file.
                        let (caption, name, size) = file_parts(text.msgtype()).unwrap_or_default();
                        message.body = caption.unwrap_or_default().into();
                        message.attachments = vec![Attachment {
                            name: name.into(),
                            size: size.map(u64::from),
                            image: false,
                            dimensions: None,
                            preview: None,
                            preview_failed: false,
                            placeholder: None,
                            shown_size: None,
                            placement: Placement::Message,
                            gif: None,
                            url: None,
                            spoiler: false,
                            video: false,
                            description: None,
                            ..Default::default()
                        }];
                    }
                    _ => text.body().clone_into(&mut message.body),
                }
            }
            MsgLikeKind::UnableToDecrypt(_) => {
                message.body = "Unable to decrypt. Recover your keys to read this message.".into();
            }
            MsgLikeKind::Redacted => {
                message.body = "Message deleted".into();
                message.deleted = true;
            }
            MsgLikeKind::Sticker(sticker) => {
                unshown(&mut message, NoticeKind::Sticker, &sticker.content().body);
            }
            MsgLikeKind::Poll(poll) => {
                unshown(&mut message, NoticeKind::Poll, &poll.results().question);
            }
            _ => continue,
        }
        if let Some(reply) = &content.in_reply_to {
            let item = Some(format!("e:{}", reply.event_id));
            message.reply = Some(match &reply.event {
                TimelineDetails::Ready(embedded) => {
                    message.replies_to_me =
                        !message.own && own.as_deref() == Some(&*embedded.sender);
                    // A reply names whom it answers in its mentions, which
                    // highlights it; it stays a mention only when its text
                    // names them too.
                    if message.replies_to_me && message.mentions_me {
                        message.mentions_me = matches!(&content.kind,
                            MsgLikeKind::Message(text) if own.as_deref().is_some_and(|own| calls_by_name(text, own)));
                    }
                    Reply {
                        author: display_name(&embedded.sender, &embedded.sender_profile),
                        avatar: None,
                        body: summary(&embedded.content),
                        emoji: Vec::new(),
                        item,
                        color: None,
                        tag: None,
                    }
                }
                TimelineDetails::Error(_) => Reply {
                    author: String::new(),
                    avatar: None,
                    body: "The original message could not be loaded.".into(),
                    emoji: Vec::new(),
                    item,
                    color: None,
                    tag: None,
                },
                _ => {
                    if open.requested.insert(reply.event_id.to_string()) {
                        let timeline = open.timeline.clone();
                        let event = reply.event_id.clone();
                        // The timeline publishes the details as an update when they arrive.
                        open.tasks.spawn(async move {
                            let _ = timeline.fetch_details_for_event(&event).await;
                        });
                    }
                    Reply {
                        author: String::new(),
                        avatar: None,
                        body: "Loading the original message...".into(),
                        emoji: Vec::new(),
                        item,
                        color: None,
                        tag: None,
                    }
                }
            });
        }
        message.reactions = event
            .reactions()
            .iter()
            .map(|(key, senders)| Reaction {
                key: key.clone(),
                count: senders.len(),
                mine: own.as_ref().is_some_and(|own| senders.contains_key(own)),
                ..Default::default()
            })
            .collect();
        message.delivery = match event.send_state() {
            Some(EventSendState::NotSentYet { .. }) => Delivery::Sending,
            Some(EventSendState::SendingFailed {
                is_recoverable: true,
                ..
            }) => Delivery::Waiting,
            Some(EventSendState::SendingFailed { .. }) => Delivery::Failed,
            Some(EventSendState::Sent { .. }) | None => Delivery::Sent,
        };
        let readable = !message.deleted && !matches!(content.kind, MsgLikeKind::UnableToDecrypt(_));
        message.can_reply = readable && event.can_be_replied_to();
        message.can_edit =
            readable && event.is_editable() && matches!(content.kind, MsgLikeKind::Message(_));
        message.can_delete = !message.deleted && message.own;
        message.can_react = readable;
        message.can_forward = readable
            && matches!(content.kind, MsgLikeKind::Message(_))
            && event.event_id().is_some();
        let seconds: u64 = event.timestamp().as_secs().into();
        message.time = crate::clock::time(seconds);
        message.timestamp = seconds;
        messages.push(Arc::new(message));
    }
    // A window of older messages doesn't read the room; the newest do.
    let unread = !open.focused && open.timeline.room().num_unread_messages() > 0;
    open.pictures.retain(|key, _| wanted.contains(key));
    // Reply details use this same set; keep their event ids as well.
    open.requested
        .retain(|key| wanted.contains(key) || key.starts_with('$'));
    while open.tasks.try_join_next().is_some() {}
    let _ = events.send(Event::Timeline { room, messages });
    if unread {
        // Showing a conversation reads it; the receipt stays on this account's devices too.
        // Not one of the room's tasks: left at once, it would stay unread.
        let timeline = open.timeline.clone();
        tokio::spawn(async move {
            let _ = timeline.mark_as_read(ReceiptType::Read).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{PREVIEW_HEIGHT, PREVIEW_WIDTH};
    use matrix_sdk::ruma::{
        api::client::{
            account::register,
            room::{create_room, get_room_event},
            uiaa::{AuthData, Dummy},
        },
        events::room::message::RoomMessageEventContent,
        serde::Raw,
    };

    const HOMESERVER: &str = "http://localhost:18008";

    #[tokio::test]
    async fn nothing_of_a_message_goes_unless_all_of_it_can() {
        let folder = tempfile::tempdir().unwrap();
        let file = |name: &str| OutgoingFile {
            path: folder.path().join(name),
            spoiler: false,
            name: None,
            description: None,
            voice: None,
        };
        std::fs::write(folder.path().join("a.txt"), "a").unwrap();
        let files = [file("a.txt")];
        assert_eq!(sendable("", None, &files).await, Ok(()));
        assert!(sendable("", None, &[]).await.is_err(), "it says nothing");
        let long = "a".repeat(MAX_MESSAGE_BYTES + 1);
        assert!(sendable(&long, None, &files).await.is_err());
        let files = [file("a.txt"), file("gone.txt")];
        assert!(sendable("", None, &files).await.is_err());
        let files = [file("a.txt")];
        assert_eq!(sendable("", Some("e:$sent:test"), &files).await, Ok(()));
        assert!(
            sendable("", Some("t:sending"), &files).await.is_err(),
            "a file alone can't answer a message still being sent"
        );
    }

    #[test]
    fn a_reply_pings_only_when_asked_and_a_file_keeps_its_given_name() {
        let pings = |ping| reply_to("e:$sent:test", false, ping).unwrap().add_mentions;
        assert!(matches!(pings(true), AddMentions::Yes));
        assert!(matches!(pings(false), AddMentions::No));

        let mut file = OutgoingFile::from(PathBuf::from("folder/IMG_1.png"));
        assert_eq!(sent_name(&file).as_deref(), Some("IMG_1.png"));
        file.name = Some("holiday.png".into());
        assert_eq!(sent_name(&file).as_deref(), Some("holiday.png"));
    }

    #[test]
    fn editing_an_action_keeps_it_one() {
        let action = |body: &str| match edited_emote("Ann", body) {
            Ok(EditedContent::RoomMessage(content)) => match content.msgtype {
                MessageType::Emote(emote) => emote.body,
                other => panic!("{other:?}"),
            },
            _ => panic!("not a message"),
        };
        assert_eq!(action("Ann waves twice"), "waves twice");
        assert_eq!(action("waves"), "waves", "the name taken off by hand");
        assert!(edited_emote("Ann", "Ann  ").is_err(), "it says nothing");
    }

    #[test]
    fn rows_of_other_timelines_never_share_an_id() {
        let mut rows = RowIds::default();
        assert_eq!(rows.id("3", "e:$one:test"), "$one:test");
        // Sent from here: the row stays the same once the server has it.
        assert_eq!(rows.id("4", "t:mine"), "mine");
        assert_eq!(rows.id("4", "e:$mine:test"), "mine");
        assert_eq!(rows.id("4", "e:$mine:test"), "mine");
        // A window of older messages numbers its own from zero again.
        rows.id("5", "t:waiting");
        rows.timeline_replaced();
        assert_eq!(rows.id("3", "e:$old:test"), "$old:test");
        assert_eq!(rows.id("5", "e:$older:test"), "$older:test");
        assert_eq!(rows.id("9", "e:$mine:test"), "mine", "back in the present");
    }

    #[test]
    fn a_sync_that_keeps_ending_pauses_longer_each_time() {
        let mut pace = SyncPace::default();
        let mut now = Instant::now();
        let mut refused = |pace: &mut SyncPace| {
            for _ in 0..20 {
                now += Duration::from_millis(50);
                if let Some(pause) = pace
                    .changed(true, now)
                    .or_else(|| pace.changed(false, now + Duration::from_millis(20)))
                {
                    return pause;
                }
            }
            panic!("asked without end");
        };
        assert_eq!(refused(&mut pace), SYNC_PAUSE);
        assert_eq!(refused(&mut pace), SYNC_PAUSE * 2);
        for _ in 0..10 {
            assert!(refused(&mut pace) <= SYNC_PAUSE * 16);
        }

        // One that lasts, however often the network goes, isn't paused.
        let mut pace = SyncPace::default();
        let mut now = Instant::now();
        for _ in 0..20 {
            assert_eq!(pace.changed(true, now), None);
            now += SYNC_SETTLES * 2;
            assert_eq!(pace.changed(false, now), None);
        }
    }

    #[tokio::test]
    async fn changes_while_members_are_read_dont_start_it_over() {
        let changed = Arc::new(Notify::new());
        let (began, finished) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        let done = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let reading = {
            let (changed, began) = (changed.clone(), began.clone());
            let (finished, done) = (finished.clone(), done.clone());
            tokio::spawn(async move {
                after_each_change(&changed, Duration::from_millis(1), || {
                    let (began, finished) = (began.clone(), finished.clone());
                    let done = done.clone();
                    async move {
                        began.notify_one();
                        finished.notified().await;
                        done.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    }
                })
                .await;
            })
        };
        let wait = |notify: Arc<Notify>| async move {
            tokio::time::timeout(Duration::from_secs(5), notify.notified())
                .await
                .expect("the members are read");
        };
        wait(began.clone()).await;
        for _ in 0..50 {
            changed.notify_one();
        }
        assert_eq!(done.load(std::sync::atomic::Ordering::SeqCst), 0);
        finished.notify_one();
        // Read again once, for all of them.
        wait(began.clone()).await;
        assert_eq!(done.load(std::sync::atomic::Ordering::SeqCst), 1);
        finished.notify_one();
        let again = tokio::time::timeout(Duration::from_millis(200), began.notified()).await;
        assert!(again.is_err(), "nothing changed since");
        reading.abort();
    }

    /// A homeserver that gives a request, by its first line, the status and
    /// body `answer` says, or with none leaves it waiting; it says itself
    /// which versions it speaks. Its address.
    async fn homeserver(
        answer: impl Fn(&str) -> Option<(&'static str, String)> + Send + Sync + 'static,
    ) -> String {
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let answer = Arc::new(answer);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let answer = answer.clone();
                tokio::spawn(async move {
                    let mut stream = BufReader::new(stream);
                    let (mut asked, mut length) = (String::new(), 0);
                    let _ = stream.read_line(&mut asked).await;
                    loop {
                        let mut line = String::new();
                        if stream.read_line(&mut line).await.unwrap_or(0) == 0
                            || line.trim().is_empty()
                        {
                            break;
                        }
                        let line = line.to_ascii_lowercase();
                        if let Some(value) = line.strip_prefix("content-length:") {
                            length = value.trim().parse().unwrap_or(0);
                        }
                    }
                    let mut body = vec![0; length];
                    let _ = stream.read_exact(&mut body).await;
                    let answered = if asked.contains("/client/versions") {
                        Some((
                            "200 OK",
                            r#"{"versions":["v1.11"],"unstable_features":{"org.matrix.simplified_msc3575":true}}"#.to_owned(),
                        ))
                    } else {
                        answer(&asked)
                    };
                    let Some((status, answer)) = answered else {
                        return std::future::pending().await;
                    };
                    let answer = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                        answer.len()
                    );
                    let _ = stream.write_all(answer.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        address
    }

    /// A homeserver that is up, but answers all that needs a login with
    /// `refusal`: its address, and how many times it was asked to sync.
    async fn refusing(refusal: &'static str) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
        let syncs = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = syncs.clone();
        let address = homeserver(move |asked| {
            if asked.contains("/sync") {
                counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            Some(("401 Unauthorized", refusal.to_owned()))
        })
        .await;
        (address, syncs)
    }

    /// Alice's account on a homeserver of the test's own.
    struct Account {
        matrix: Matrix,
        voice: voice::Controller,
        events: UnboundedSender<Event>,
        told: UnboundedReceiver<Event>,
        /// What the next sync answers.
        rooms: Arc<std::sync::Mutex<serde_json::Value>>,
        /// The homeserver answers nothing any more.
        stuck: Arc<std::sync::atomic::AtomicBool>,
        /// The first lines of the requests it had.
        asked: Arc<std::sync::Mutex<Vec<String>>>,
        _folder: tempfile::TempDir,
    }

    impl Account {
        /// Signed in, with the `rooms` a sync gives.
        async fn with(rooms: serde_json::Value) -> Self {
            let rooms = Arc::new(std::sync::Mutex::new(rooms));
            let stuck = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
            let address = {
                let (rooms, stuck, asked) = (rooms.clone(), stuck.clone(), asked.clone());
                homeserver(move |line| {
                    asked.lock().unwrap().push(line.to_owned());
                    if stuck.load(std::sync::atomic::Ordering::SeqCst) {
                        return None;
                    }
                    let answer = if line.contains("/sync") {
                        serde_json::json!({
                            "next_batch": "next",
                            "rooms": rooms.lock().unwrap().clone(),
                        })
                    } else if line.contains("/join") {
                        serde_json::json!({ "room_id": "!dm:test" })
                    } else {
                        serde_json::json!({})
                    };
                    Some(("200 OK", answer.to_string()))
                })
                .await
            };
            let folder = tempfile::tempdir().unwrap();
            let session = Session::signed_in_for_tests(folder.path().join("a"), &address).await;
            session.client.sync_once(Default::default()).await.unwrap();
            let voice = voice::Controller::start(session.lease()).unwrap();
            let (events, told) = tokio::sync::mpsc::unbounded_channel();
            let matrix = Matrix::connect(session, &events).await;
            Self {
                matrix,
                voice,
                events,
                told,
                rooms,
                stuck,
                asked,
                _folder: folder,
            }
        }

        async fn sync(&self, rooms: serde_json::Value) {
            *self.rooms.lock().unwrap() = rooms;
            self.matrix
                .client
                .sync_once(Default::default())
                .await
                .unwrap();
        }

        /// Carries out a command, which must not wait for the homeserver.
        async fn command(&mut self, command: Command) {
            let carried = self.matrix.command(command, &mut self.voice, &self.events);
            let goes_on = tokio::time::timeout(Duration::from_secs(3), carried)
                .await
                .expect("Discord's commands wait behind this one");
            assert!(goes_on);
        }

        /// Runs the actor until the window is told what `select` takes.
        async fn told<T>(&mut self, mut select: impl FnMut(Event) -> Option<T>) -> T {
            tokio::time::timeout(Duration::from_secs(20), async {
                loop {
                    while let Ok(event) = self.told.try_recv() {
                        if let Some(value) = select(event) {
                            return value;
                        }
                    }
                    let wake = self.matrix.wait().await;
                    self.matrix.handle(wake, &self.voice, &self.events).await;
                }
            })
            .await
            .expect("the window is told")
        }
    }

    /// A state event of `sender`'s, whole or as an invitation strips it.
    fn state(kind: &str, key: &str, sender: &str, content: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "type": kind,
            "state_key": key,
            "sender": sender,
            "content": content,
            "event_id": format!("${}:test", uuid::Uuid::new_v4().simple()),
            "origin_server_ts": 1_700_000_000_000_u64,
        })
    }

    /// A room Alice is in, with `more` of its state.
    fn joined(space: bool, more: Vec<serde_json::Value>) -> serde_json::Value {
        let create = if space {
            serde_json::json!({ "room_version": "10", "type": "m.space" })
        } else {
            serde_json::json!({ "room_version": "10" })
        };
        let mut events = vec![
            state("m.room.create", "", "@alice:test", create),
            state(
                "m.room.member",
                "@alice:test",
                "@alice:test",
                serde_json::json!({ "membership": "join" }),
            ),
        ];
        events.extend(more);
        serde_json::json!({
            "state": { "events": events },
            "timeline": { "events": [], "limited": false, "prev_batch": "before" },
        })
    }

    /// An invitation of Bea's to Alice.
    fn invited(create: serde_json::Value, direct: bool) -> serde_json::Value {
        serde_json::json!({ "invite_state": { "events": [
            state("m.room.create", "", "@bea:test", create),
            state(
                "m.room.member",
                "@bea:test",
                "@bea:test",
                serde_json::json!({ "membership": "join", "displayname": "Bea" }),
            ),
            state(
                "m.room.member",
                "@alice:test",
                "@bea:test",
                serde_json::json!({ "membership": "invite", "is_direct": direct }),
            ),
        ] } })
    }

    #[tokio::test]
    async fn invitations_wait_among_the_requests_until_answered() {
        let version = serde_json::json!({ "room_version": "10" });
        let mut account = Account::with(serde_json::json!({ "invite": {
            "!dm:test": invited(version.clone(), true),
            "!alone:test": invited(version, false),
            "!club:test": invited(
                serde_json::json!({ "room_version": "10", "type": "m.space" }),
                false,
            ),
        } }))
        .await;
        let index = account
            .told(|event| match event {
                Event::Rooms(index) => Some(index),
                _ => None,
            })
            .await;
        let ids: HashSet<_> = index.rooms.iter().map(|room| room.id.as_str()).collect();
        // The window has no place for a room outside every Space.
        assert_eq!(ids, HashSet::from(["!dm:test", "!club:test"]));
        for room in &index.rooms {
            assert!(room.request && room.direct && room.read_only);
            assert_eq!(room.category, REQUESTS);
            let inviter = room.preview.as_ref().map(|preview| preview.text.as_str());
            assert_eq!(inviter, Some("@bea:test"));
        }
        let dm = index.rooms.iter().find(|room| room.id == "!dm:test");
        assert_eq!(dm.map(|room| room.name.as_str()), Some("Bea"));

        // Open, it shows nothing of the room; accepted, the room.
        account.command(Command::Open("!dm:test".into())).await;
        assert!(account.matrix.open.is_none());
        account
            .command(Command::AnswerInvitation {
                room: "!dm:test".into(),
                accept: true,
            })
            .await;
        account
            .told(|event| match event {
                Event::Rooms(index) => index
                    .rooms
                    .iter()
                    .any(|room| room.id == "!dm:test" && !room.request && room.direct)
                    .then_some(()),
                _ => None,
            })
            .await;
        assert_eq!(
            account.matrix.open.as_ref().map(OpenRoom::id),
            Some("!dm:test")
        );

        account
            .command(Command::AnswerInvitation {
                room: "!club:test".into(),
                accept: false,
            })
            .await;
        account
            .told(|event| match event {
                Event::Rooms(index) => index
                    .rooms
                    .iter()
                    .all(|room| room.id != "!club:test")
                    .then_some(()),
                _ => None,
            })
            .await;
        let asked = account.asked.lock().unwrap();
        assert!(asked.iter().any(|line| line.contains("/leave")));
    }

    #[tokio::test]
    async fn declining_leaves_no_room_the_invitation_names() {
        let account = Account::with(serde_json::json!({
            "join": { "!mine:test": joined(false, vec![]) },
            "invite": { "!trap:test": invited(
                serde_json::json!({
                    "room_version": "10",
                    "predecessor": { "room_id": "!mine:test", "event_id": "$last:test" },
                }),
                true,
            ) },
        }))
        .await;
        let client = &account.matrix.client;
        let room = |id: &str| {
            client
                .get_room(&OwnedRoomId::try_from(id).unwrap())
                .unwrap()
        };
        assert!(room("!trap:test").predecessor_room().is_some());
        assert!(decline(client, &room("!trap:test")).await);
        assert_eq!(room("!mine:test").state(), RoomState::Joined);
        let asked = account.asked.lock().unwrap();
        let left: Vec<_> = asked
            .iter()
            .filter(|line| line.contains("/leave"))
            .collect();
        assert_eq!(left.len(), 1);
        assert!(left[0].contains("trap"));
    }

    #[tokio::test]
    async fn a_spaces_rooms_are_read_again_only_once_they_change() {
        let child = |content| state("m.space.child", "!a:test", "@alice:test", content);
        let mut account = Account::with(serde_json::json!({ "join": {
            "!club:test": joined(true, vec![child(serde_json::json!({ "via": ["test"] }))]),
            "!a:test": joined(false, vec![]),
            "!b:test": joined(false, vec![]),
        } }))
        .await;
        let channels = |event: Event| match event {
            Event::Rooms(index) => Some(index.servers[0].channels.clone()),
            _ => None,
        };
        assert_eq!(account.told(channels).await, ["!a:test"]);

        // What's kept is what's listed, whatever else changes.
        let kept = account.matrix.lists.children.get_mut("!club:test").unwrap();
        kept.push("!b:test".into());
        while account.told.try_recv().is_ok() {}
        account
            .matrix
            .handle(Wake::Rooms, &account.voice, &account.events)
            .await;
        assert_eq!(account.told(channels).await, ["!a:test", "!b:test"]);

        // Taken off as clients do it, with nothing in the event.
        let mut club = joined(true, vec![]);
        club["state"]["events"] = serde_json::json!([child(serde_json::json!({}))]);
        account
            .sync(serde_json::json!({ "join": { "!club:test": club } }))
            .await;
        account
            .told(|event| channels(event).filter(Vec::is_empty))
            .await;
    }

    #[tokio::test]
    async fn a_homeserver_that_doesnt_answer_holds_up_no_other_command() {
        let mut account = Account::with(serde_json::json!({ "join": {
            "!a:test": joined(false, vec![]),
        } }))
        .await;
        account.command(Command::Open("!a:test".into())).await;
        account
            .stuck
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let room = String::from("!a:test");
        let around = Command::Around {
            room: room.clone(),
            item: "e:$old:test".into(),
        };
        account.command(around).await;
        assert!(account.matrix.open.as_ref().unwrap().moving.is_some());
        // Back before it came: nothing moves, and nothing waits on it.
        account.command(Command::Present(room.clone())).await;
        assert!(account.matrix.open.as_ref().unwrap().moving.is_none());
        account.matrix.open.as_mut().unwrap().focused = true;
        account.command(Command::Later(room)).await;
        account.command(Command::RefreshTrust).await;

        // Sync waits for a recovery, which syncs by itself.
        account.command(Command::Recover("a key".into())).await;
        account.matrix.restart_sync = true;
        account.matrix.restart_sync(&account.events).await;
        assert!(account.matrix.sync.is_none());
        while account.told.try_recv().is_ok() {}
        let ended = Wake::Trust(TrustCheck::Recovered { failed: true });
        account
            .matrix
            .handle(ended, &account.voice, &account.events)
            .await;
        assert!(account.matrix.recovering.is_none() && account.matrix.restart_sync);
        let error = account
            .told(|event| match event {
                Event::Trust { error, .. } => Some(error),
                _ => None,
            })
            .await;
        assert!(error.is_some_and(|error| error.starts_with("Recovery failed")));
    }

    #[tokio::test]
    async fn newest_messages_that_dont_come_leave_the_window_marked_older() {
        let mut account = Account::with(serde_json::json!({ "join": {
            "!a:test": joined(false, vec![]),
        } }))
        .await;
        account.command(Command::Open("!a:test".into())).await;
        while account.told.try_recv().is_ok() {}
        let moves = account.matrix.move_sender.clone();
        let open = account.matrix.open.as_mut().unwrap();
        open.focused = true;
        // The later move takes the place of the one on its way.
        move_window(open, Move::Around, &moves, std::future::pending());
        move_window(open, Move::Present, &moves, async { Err(()) });
        let mut said = None;
        let (history, said) = account
            .told(|event| match event {
                Event::RoomError { message, .. } => {
                    said = Some(message);
                    None
                }
                Event::HistoryLoaded {
                    direction: Direction::Later | Direction::Around,
                    history,
                    ..
                } => Some((history, said.take())),
                _ => None,
            })
            .await;
        assert!(matches!(history, History::Loaded { present: false, .. }));
        assert!(said.is_some_and(|said| said.contains("newest messages")));
        assert!(account.matrix.open.as_ref().unwrap().moving.is_none());
    }

    #[tokio::test]
    async fn stickers_and_polls_say_they_were_sent() {
        let mut account = Account::with(serde_json::json!({ "join": {
            "!a:test": joined(false, vec![]),
        } }))
        .await;
        account.command(Command::Open("!a:test".into())).await;
        let sent = |kind: &str, content: serde_json::Value| {
            serde_json::json!({
                "type": kind,
                "sender": "@alice:test",
                "content": content,
                "event_id": format!("${}:test", uuid::Uuid::new_v4().simple()),
                "origin_server_ts": 1_700_000_000_000_u64,
            })
        };
        let events = [
            sent(
                "m.sticker",
                serde_json::json!({ "body": "Cat", "info": {}, "url": "mxc://test/cat" }),
            ),
            sent(
                "org.matrix.msc3381.poll.start",
                serde_json::json!({
                    "org.matrix.msc1767.text": "Lunch?",
                    "org.matrix.msc3381.poll.start": {
                        "question": { "org.matrix.msc1767.text": "Lunch?" },
                        "kind": "org.matrix.msc3381.poll.disclosed",
                        "max_selections": 1,
                        "answers": [
                            { "id": "a", "org.matrix.msc1767.text": "Pizza" },
                            { "id": "b", "org.matrix.msc1767.text": "Soup" },
                        ],
                    },
                }),
            ),
        ];
        account
            .sync(serde_json::json!({ "join": { "!a:test": {
                "timeline": { "events": events, "limited": false, "prev_batch": "before" },
            } } }))
            .await;
        let messages = account
            .told(|event| match event {
                Event::Timeline { messages, .. } if messages.len() == 2 => Some(messages),
                _ => None,
            })
            .await;
        let notices: Vec<_> = messages
            .iter()
            .map(|message| message.notice.as_ref().unwrap())
            .collect();
        assert_eq!(notices[0].kind, NoticeKind::Sticker);
        assert_eq!(notices[0].text, "sent a sticker: Cat");
        assert_eq!(notices[1].kind, NoticeKind::Poll);
        assert_eq!(notices[1].text, "sent a poll: Lunch?");
        assert!(messages.iter().all(|message| !message.can_edit));
    }

    #[tokio::test]
    async fn a_session_ended_elsewhere_stops_asking_and_says_so() {
        let (homeserver, syncs) =
            refusing(r#"{"errcode":"M_UNKNOWN_TOKEN","error":"Unknown token"}"#).await;
        let root = tempfile::tempdir().unwrap();
        let session = Session::signed_in_for_tests(root.path().join("a"), &homeserver).await;
        let (events, mut told) = tokio::sync::mpsc::unbounded_channel();
        let mut matrix = Matrix::connect(session, &events).await;
        matrix.restart_sync(&events).await;
        tokio::time::timeout(Duration::from_secs(20), async {
            while !matches!(matrix.wait().await, Wake::SessionEnded) {}
        })
        .await
        .expect("the refusal is noticed");
        matrix.session_ended(&events).await;
        matrix.session_ended(&events).await;
        assert!(matrix.sync.is_none() && matrix.sync_retry.is_none());

        let asked = syncs.load(std::sync::atomic::Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(syncs.load(std::sync::atomic::Ordering::SeqCst), asked);
        let mut said = 0;
        while let Ok(event) = told.try_recv() {
            said += usize::from(matches!(event, Event::Error(why) if why == SESSION_ENDED));
        }
        assert_eq!(said, 1, "once, however many requests were refused");
        matrix.stop().await;
    }

    #[test]
    fn mentions_are_the_people_linked() {
        let mentions = mentioned(
            "[Sam](https://matrix.to/#/@sam:test) and [Riley](https://matrix.to/#/@riley:test), \
             not [a room](https://matrix.to/#/#games:test)",
        );
        let users: Vec<_> = mentions.user_ids.iter().map(|user| user.as_str()).collect();
        assert_eq!(users, ["@riley:test", "@sam:test"]);
        assert!(!mentions.room);
    }

    #[test]
    fn editing_a_file_changes_its_caption_and_keeps_the_file() {
        use matrix_sdk::ruma::{events::room::message::ImageMessageEventContent, owned_mxc_uri};
        let image = ImageMessageEventContent::plain("a.png".into(), owned_mxc_uri!("mxc://t/a"));
        assert!(is_media(&MessageType::Image(image)));
        assert!(!is_media(
            &RoomMessageEventContent::text_plain("hi").msgtype
        ));

        assert!(matches!(
            edited_content(true, "a **cat**"),
            Ok(EditedContent::MediaCaption {
                caption: Some(caption),
                formatted_caption: Some(_),
                ..
            }) if caption == "a **cat**"
        ));
        assert!(matches!(
            edited_content(true, " "),
            Ok(EditedContent::MediaCaption {
                caption: None,
                formatted_caption: None,
                ..
            })
        ));
        assert!(edited_content(true, &"a".repeat(MAX_MESSAGE_BYTES + 1)).is_err());
        assert!(matches!(
            edited_content(false, "hi"),
            Ok(EditedContent::RoomMessage(_))
        ));
        assert!(edited_content(false, " ").is_err(), "it says nothing");
    }

    async fn receive<T>(
        events: &mut UnboundedReceiver<Event>,
        mut select: impl FnMut(Event) -> Option<T>,
    ) -> T {
        tokio::time::timeout(Duration::from_secs(25), async {
            while let Some(event) = events.recv().await {
                if let Some(value) = select(event) {
                    return value;
                }
            }
            panic!("chat worker stopped before the expected event");
        })
        .await
        .expect("chat event deadline exceeded")
    }

    /// Wait for a timeline publication whose messages satisfy `check`.
    async fn timeline_where(
        events: &mut UnboundedReceiver<Event>,
        mut check: impl FnMut(&[Arc<ChatMessage>]) -> bool,
    ) -> Vec<Arc<ChatMessage>> {
        receive(events, |event| match event {
            Event::Timeline { messages, .. } if check(&messages) => Some(messages),
            Event::RoomError { message, .. } => panic!("{message}"),
            _ => None,
        })
        .await
    }

    async fn register() -> String {
        let account = format!("backcord_chat_{}", uuid::Uuid::new_v4().simple());
        let registration = Client::builder()
            .homeserver_url(HOMESERVER)
            .build()
            .await
            .unwrap();
        let mut request = register::v3::Request::new();
        request.username = Some(account.clone());
        request.password = Some("talk-test-only".into());
        request.inhibit_login = true;
        request.auth = Some(AuthData::Dummy(Dummy::new()));
        registration.send(request).await.unwrap();
        account
    }

    async fn encrypted_room(session: &Session, name: &str) -> OwnedRoomId {
        let mut request = create_room::v3::Request::new();
        request.name = Some(name.into());
        request.initial_state = vec![Raw::from_json_string(serde_json::json!({"type":"m.room.encryption","state_key":"","content":{"algorithm":"m.megolm.v1.aes-sha2"}}).to_string()).unwrap()];
        session
            .client
            .create_room(request)
            .await
            .unwrap()
            .room_id()
            .to_owned()
    }

    async fn opened(session: &Session, id: &OwnedRoomId) -> OpenRoom {
        let room = session.client.get_room(id).unwrap();
        OpenRoom::new(TimelineBuilder::new(&room).build().await.unwrap())
    }

    async fn create_space(session: &Session, name: &str, children: &[&OwnedRoomId]) -> OwnedRoomId {
        let mut request = create_room::v3::Request::new();
        request.name = Some(name.into());
        request.creation_content =
            Some(Raw::from_json_string(serde_json::json!({"type":"m.space"}).to_string()).unwrap());
        request.initial_state = children
            .iter()
            .map(|id| {
                Raw::from_json_string(
                    serde_json::json!({
                        "type":"m.space.child", "state_key":id, "content":{"via":["synapse"]}
                    })
                    .to_string(),
                )
                .unwrap()
            })
            .collect();
        session
            .client
            .create_room(request)
            .await
            .unwrap()
            .room_id()
            .to_owned()
    }

    /// Start the chat actor on a saved session and wait until it syncs.
    async fn start(
        root: &Path,
    ) -> (
        UnboundedSender<Command>,
        UnboundedReceiver<Event>,
        tokio::task::JoinHandle<()>,
    ) {
        let (commands, receiver) = tokio::sync::mpsc::unbounded_channel();
        let (sender, mut events) = tokio::sync::mpsc::unbounded_channel();
        let actor = tokio::spawn(crate::chat::run(
            root.to_owned(),
            Start::Restore,
            receiver,
            sender,
        ));
        let trusted = receive(&mut events, |event| match event {
            Event::Connected { trusted, .. } => Some(trusted),
            Event::Error(error) => panic!("{error}"),
            _ => None,
        })
        .await;
        assert!(trusted);
        (commands, events, actor)
    }

    /// A loopback TCP relay to the local homeserver that tests can take offline.
    struct Relay {
        port: u16,
        task: Option<tokio::task::JoinHandle<()>>,
    }

    impl Relay {
        async fn new() -> Self {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let mut relay = Self { port, task: None };
            relay.serve(listener);
            relay
        }

        fn url(&self) -> String {
            format!("http://127.0.0.1:{}", self.port)
        }

        fn serve(&mut self, listener: tokio::net::TcpListener) {
            self.task = Some(tokio::spawn(async move {
                let mut connections = JoinSet::new();
                loop {
                    let Ok((mut inbound, _)) = listener.accept().await else {
                        break;
                    };
                    connections.spawn(async move {
                        if let Ok(mut outbound) =
                            tokio::net::TcpStream::connect("127.0.0.1:18008").await
                        {
                            let _ =
                                tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
                        }
                    });
                }
            }));
        }

        /// Close the listener and every open connection, as a lost network does.
        fn down(&mut self) {
            if let Some(task) = self.task.take() {
                task.abort();
            }
        }

        async fn up(&mut self) {
            for _ in 0..50 {
                if let Ok(listener) = tokio::net::TcpListener::bind(("127.0.0.1", self.port)).await
                {
                    self.serve(listener);
                    return;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            panic!("could not reopen the relay port");
        }
    }

    #[test]
    #[ignore = "requires scripts/test-stack up; creates disposable accounts"]
    fn encrypted_chat_restore_send_retry_and_security_gates() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        crate::logging::init();
        let runtime = crate::runtime::BackgroundRuntime::new().unwrap();
        runtime.block_on(async {
            let root = tempfile::tempdir().unwrap();
            let account = register().await;
            let session = Session::login(
                root.path().join("first"),
                HOMESERVER,
                &account,
                "talk-test-only",
            )
            .await
            .unwrap();
            session.synchronize().await.unwrap();
            assert!(session.device_is_trusted().await.unwrap());
            let encrypted = encrypted_room(&session, "Chat integration").await;
            let plain = session
                .client
                .create_room(create_room::v3::Request::new())
                .await
                .unwrap()
                .room_id()
                .to_owned();
            let first_server = create_space(&session, "First server", &[&encrypted]).await;
            let second_server = create_space(&session, "Second server", &[&plain]).await;
            // Flatten joined subspaces, tolerate cycles, and list shared channels only once.
            let nested = create_space(&session, "Nested space", &[&first_server, &encrypted]).await;
            session
                .client
                .get_room(&first_server)
                .unwrap()
                .send_state_event_for_key(
                    &nested,
                    SpaceChildEventContent::new(vec![
                        matrix_sdk::ruma::server_name!("synapse").to_owned(),
                    ]),
                )
                .await
                .unwrap();
            session.synchronize().await.unwrap();
            let index = room_index(&session.client, &mut Lists::default()).await;
            assert_eq!(index.servers.len(), 3);
            assert!(index.rooms.iter().all(|room| {
                ![&first_server, &second_server, &nested]
                    .iter()
                    .any(|id| room.id == id.as_str())
            }));
            for server in &index.servers {
                let expected = if server.id == second_server.as_str() {
                    &plain
                } else {
                    &encrypted
                };
                assert_eq!(server.channels, vec![expected.to_string()]);
            }
            let plain_room = opened(&session, &plain).await;
            assert!(
                send(
                    &session,
                    Some(&plain_room),
                    plain.as_str(),
                    "must not send",
                    None
                )
                .await
                .is_err()
            );
            assert!(
                attach(
                    &session,
                    Some(&plain_room),
                    plain.as_str(),
                    &PathBuf::from("Cargo.toml").into(),
                    None
                )
                .await
                .is_err()
            );
            drop(plain_room);
            let unverified = Session::login(
                root.path().join("second"),
                HOMESERVER,
                &account,
                "talk-test-only",
            )
            .await
            .unwrap();
            unverified.synchronize().await.unwrap();
            assert!(!unverified.device_is_trusted().await.unwrap());
            let unverified_room = opened(&unverified, &encrypted).await;
            assert!(
                send(
                    &unverified,
                    Some(&unverified_room),
                    encrypted.as_str(),
                    "must not send",
                    None
                )
                .await
                .is_err()
            );
            drop(unverified_room);
            let client = session.client.clone();
            let user = client.user_id().unwrap().to_string();
            // Keep no Session/Room lease alive while the actor acquires the store.
            drop(session);
            drop(client);
            let (commands, mut events, actor) = start(&root.path().join("first")).await;
            receive(&mut events, |event| match event {
                Event::Rooms(index)
                    if index.rooms.iter().any(|room| room.id == encrypted.as_str()) =>
                {
                    Some(())
                }
                _ => None,
            })
            .await;
            receive(&mut events, |event| match event {
                Event::Sync(true) => Some(()),
                _ => None,
            })
            .await;
            // A relation update from another device must refresh the live server index.
            unverified
                .client
                .get_room(&second_server)
                .unwrap()
                .send_state_event_for_key(&plain, SpaceChildEventContent::new(vec![]))
                .await
                .unwrap();
            receive(&mut events, |event| match event {
                Event::Rooms(index)
                    if index.servers.iter().any(|server| {
                        server.id == second_server.as_str() && server.channels.is_empty()
                    }) =>
                {
                    Some(())
                }
                _ => None,
            })
            .await;
            commands.send(Command::Open(encrypted.to_string())).unwrap();
            // Opening a room publishes its timeline and, separately, its members.
            let (mut opened, mut members) = (false, None);
            while !opened || members.is_none() {
                receive(&mut events, |event| match event {
                    Event::Timeline { room, .. } if room == encrypted.as_str() => {
                        opened = true;
                        Some(())
                    }
                    Event::Members {
                        room,
                        members: list,
                        ..
                    } if room == encrypted.as_str() => {
                        members = Some(list);
                        Some(())
                    }
                    _ => None,
                })
                .await;
            }
            let members = members.unwrap().expect("the member list loads");
            assert_eq!(members.len(), 1);
            assert_eq!(members[0].id, user);
            assert_eq!(
                members[0].role,
                Role::Admin,
                "a room's creator is its admin"
            );
            commands
                .send(Command::Send {
                    room: encrypted.to_string(),
                    body: "encrypted chat round trip".into(),
                    reply: None,
                    options: Default::default(),
                    files: vec![],
                })
                .unwrap();
            receive(&mut events, |event| match event {
                Event::SendResult { result, .. } => {
                    assert!(result.is_ok());
                    Some(())
                }
                _ => None,
            })
            .await;
            let messages = timeline_where(&mut events, |messages| {
                messages.iter().any(|m| {
                    m.body == "encrypted chat round trip"
                        && m.delivery == Delivery::Sent
                        && m.item.starts_with("e:")
                })
            })
            .await;
            assert_eq!(
                messages
                    .iter()
                    .filter(|m| m.body == "encrypted chat round trip")
                    .count(),
                1
            );
            drop(commands);
            tokio::time::timeout(Duration::from_secs(10), actor)
                .await
                .unwrap()
                .unwrap();
            unverified.logout().await.unwrap();
            drop(unverified);
            let restored = Session::restore(root.path().join("first")).await.unwrap();
            restored.synchronize().await.unwrap();
            let room = restored.client.get_room(&encrypted).unwrap();
            let sent = room
                .send(RoomMessageEventContent::text_plain("wire encryption check"))
                .await
                .unwrap();
            let raw = restored
                .client
                .send(get_room_event::v3::Request::new(
                    encrypted.clone(),
                    sent.response.event_id.clone(),
                ))
                .await
                .unwrap();
            assert_eq!(
                raw.event.get_field::<String>("type").unwrap().as_deref(),
                Some("m.room.encrypted")
            );
            let decrypted = room.event(&sent.response.event_id, None).await.unwrap();
            assert_eq!(
                decrypted
                    .raw()
                    .get_field::<String>("type")
                    .unwrap()
                    .as_deref(),
                Some("m.room.message")
            );
            drop(room);
            restored.logout().await.unwrap();
            assert!(!root.path().join("first/active.json").exists());
        });
    }

    #[test]
    #[ignore = "requires scripts/test-stack up; creates disposable accounts"]
    fn opening_a_room_shows_messages_missed_while_it_was_closed() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        crate::logging::init();
        let runtime = crate::runtime::BackgroundRuntime::new().unwrap();
        runtime.block_on(async {
            let root = tempfile::tempdir().unwrap();
            let data = root.path().join("alice");
            let alice = Session::login(
                data.clone(),
                HOMESERVER,
                &register().await,
                "talk-test-only",
            )
            .await
            .unwrap();
            let bob_account = register().await;
            let bob = Session::login(
                root.path().join("bob"),
                HOMESERVER,
                &bob_account,
                "talk-test-only",
            )
            .await
            .unwrap();
            alice.synchronize().await.unwrap();
            bob.synchronize().await.unwrap();
            let encrypted = encrypted_room(&alice, "Missed messages").await;
            alice
                .client
                .get_room(&encrypted)
                .unwrap()
                .invite_user_by_id(bob.client.user_id().unwrap())
                .await
                .unwrap();
            bob.client.join_room_by_id(&encrypted).await.unwrap();
            alice.synchronize().await.unwrap();
            drop(alice);
            let (commands, mut events, actor) = start(&data).await;
            receive(&mut events, |event| match event {
                Event::Sync(true) => Some(()),
                _ => None,
            })
            .await;
            commands.send(Command::Open(encrypted.to_string())).unwrap();
            timeline_where(&mut events, |_| true).await;
            commands
                .send(Command::Send {
                    room: encrypted.to_string(),
                    body: "before closing".into(),
                    reply: None,
                    options: Default::default(),
                    files: vec![],
                })
                .unwrap();
            timeline_where(&mut events, |messages| {
                messages
                    .iter()
                    .any(|m| m.body == "before closing" && m.delivery == Delivery::Sent)
            })
            .await;
            commands.send(Command::CloseRoom).unwrap();
            bob.synchronize().await.unwrap();
            let room = bob.client.get_room(&encrypted).unwrap();
            let missed: Vec<String> = (1..=8).map(|n| format!("missed {n}")).collect();
            for body in &missed {
                room.send(
                    RoomMessageEventContentWithoutRelation::text_plain(body).with_relation(None),
                )
                .await
                .unwrap();
            }
            receive(&mut events, |event| match event {
                Event::Rooms(index)
                    if index
                        .rooms
                        .iter()
                        .any(|r| r.id == encrypted.as_str() && r.unread > 0) =>
                {
                    Some(())
                }
                _ => None,
            })
            .await;
            commands.send(Command::Open(encrypted.to_string())).unwrap();
            let messages = timeline_where(&mut events, |messages| {
                messages.iter().any(|m| m.body == "missed 8")
            })
            .await;
            let bodies: Vec<&str> = messages.iter().map(|m| m.body.as_str()).collect();
            let start = bodies
                .iter()
                .position(|body| *body == "before closing")
                .expect("history before the gap");
            assert_eq!(
                &bodies[start + 1..],
                missed
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .as_slice(),
                "{bodies:?}"
            );
            // Showing the room reads it.
            receive(&mut events, |event| match event {
                Event::Rooms(index)
                    if index
                        .rooms
                        .iter()
                        .any(|r| r.id == encrypted.as_str() && r.unread == 0) =>
                {
                    Some(())
                }
                _ => None,
            })
            .await;
            drop(commands);
            tokio::time::timeout(Duration::from_secs(10), actor)
                .await
                .unwrap()
                .unwrap();
        });
    }

    #[test]
    #[ignore = "requires scripts/test-stack up; creates disposable accounts"]
    fn jumping_shows_the_messages_around_one_until_newer_pages_reach_the_present() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        crate::logging::init();
        let runtime = crate::runtime::BackgroundRuntime::new().unwrap();
        runtime.block_on(async {
            let root = tempfile::tempdir().unwrap();
            let data = root.path().join("alice");
            let alice = Session::login(
                data.clone(),
                HOMESERVER,
                &register().await,
                "talk-test-only",
            )
            .await
            .unwrap();
            alice.synchronize().await.unwrap();
            let encrypted = encrypted_room(&alice, "Deep history").await;
            let room = alice.client.get_room(&encrypted).unwrap();
            let mut sent = Vec::new();
            for n in 1..=80 {
                let response = room
                    .send(RoomMessageEventContent::text_plain(format!("message {n}")))
                    .await
                    .unwrap();
                sent.push(response.response.event_id);
            }
            drop(room);
            drop(alice);
            let (commands, mut events, actor) = start(&data).await;
            receive(&mut events, |event| match event {
                Event::Sync(true) => Some(()),
                _ => None,
            })
            .await;
            commands.send(Command::Open(encrypted.to_string())).unwrap();
            timeline_where(&mut events, |messages| {
                messages.iter().any(|m| m.body == "message 80")
            })
            .await;
            let has = |messages: &[Arc<ChatMessage>], body: &str| {
                messages.iter().any(|message| message.body == body)
            };

            // The messages around an early one show in place of the newest,
            // said before they come.
            let around = |n: usize| Command::Around {
                room: encrypted.to_string(),
                item: format!("e:{}", sent[n - 1]),
            };
            commands.send(around(5)).unwrap();
            let history = receive(&mut events, |event| match event {
                Event::HistoryLoaded {
                    direction: Direction::Around,
                    history,
                    ..
                } => Some(history),
                Event::Timeline { messages, .. } if has(&messages, "message 5") => {
                    panic!("the window came before it was said")
                }
                _ => None,
            })
            .await;
            assert_eq!(
                history,
                History::Loaded {
                    start: false,
                    present: false
                }
            );
            let window = timeline_where(&mut events, |messages| has(messages, "message 5")).await;
            assert!(!has(&window, "message 80"), "the newest aren't in it");

            // Newer pages load until they reach the newest, which then
            // follow live messages again.
            let mut pages = 0;
            loop {
                commands
                    .send(Command::Later(encrypted.to_string()))
                    .unwrap();
                let history = receive(&mut events, |event| match event {
                    Event::HistoryLoaded {
                        direction: Direction::Later,
                        history,
                        ..
                    } => Some(history),
                    _ => None,
                })
                .await;
                pages += 1;
                match history {
                    History::Loaded { present: true, .. } => break,
                    History::Loaded { .. } if pages < 6 => {}
                    history => panic!("{history:?} after {pages} pages"),
                }
            }
            commands
                .send(Command::Send {
                    room: encrypted.to_string(),
                    body: "after the window".into(),
                    reply: None,
                    options: Default::default(),
                    files: vec![],
                })
                .unwrap();
            // The live timeline that took the window's place still has its
            // first messages, so the rows on screen stayed.
            let live = timeline_where(&mut events, |messages| {
                has(messages, "after the window") && has(messages, "message 80")
            })
            .await;
            assert!(has(&window, "message 3"));
            assert!(has(&live, "message 3"), "the window's first messages stay");

            // Back to the present from a window, the newest show again.
            commands.send(around(10)).unwrap();
            timeline_where(&mut events, |messages| {
                has(messages, "message 10") && !has(messages, "message 80")
            })
            .await;
            commands
                .send(Command::Present(encrypted.to_string()))
                .unwrap();
            timeline_where(&mut events, |messages| has(messages, "after the window")).await;

            // One that isn't in the room says so, and what showed stays.
            commands
                .send(Command::Around {
                    room: encrypted.to_string(),
                    item: "e:$missing:localhost".into(),
                })
                .unwrap();
            receive(&mut events, |event| match event {
                Event::RoomError { message, .. } => {
                    assert!(message.contains("couldn't find"), "{message}");
                    Some(())
                }
                _ => None,
            })
            .await;
            drop(commands);
            tokio::time::timeout(Duration::from_secs(10), actor)
                .await
                .unwrap()
                .unwrap();
        });
    }

    /// Opening a Discord channel closes the Matrix room that was open, so
    /// that room's new messages stay unread. Run it with the fake Discord:
    /// `bun testing/fake_discord.ts --port 18400` and
    /// `BACKCORD_DISCORD_TEST_SERVER=http://127.0.0.1:18400`.
    #[cfg(feature = "discord")]
    #[test]
    #[ignore = "requires scripts/test-stack up and testing/fake_discord.ts; creates disposable accounts"]
    fn opening_a_discord_channel_leaves_the_matrix_room_unread() {
        assert!(
            backcord_discord::client::test_server().is_some(),
            "set BACKCORD_DISCORD_TEST_SERVER to the fake Discord"
        );
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        crate::logging::init();
        let runtime = crate::runtime::BackgroundRuntime::new().unwrap();
        runtime.block_on(async {
            let root = tempfile::tempdir().unwrap();
            let data = root.path().join("alice");
            let alice = Session::login(
                data.clone(),
                HOMESERVER,
                &register().await,
                "talk-test-only",
            )
            .await
            .unwrap();
            let bob = Session::login(
                root.path().join("bob"),
                HOMESERVER,
                &register().await,
                "talk-test-only",
            )
            .await
            .unwrap();
            alice.synchronize().await.unwrap();
            bob.synchronize().await.unwrap();
            let encrypted = encrypted_room(&alice, "Left for Discord").await;
            alice
                .client
                .get_room(&encrypted)
                .unwrap()
                .invite_user_by_id(bob.client.user_id().unwrap())
                .await
                .unwrap();
            bob.client.join_room_by_id(&encrypted).await.unwrap();
            alice.synchronize().await.unwrap();
            drop(alice);
            let (commands, mut events, actor) = start(&data).await;
            receive(&mut events, |event| match event {
                Event::Sync(true) => Some(()),
                _ => None,
            })
            .await;
            commands.send(Command::Open(encrypted.to_string())).unwrap();
            timeline_where(&mut events, |_| true).await;
            receive(&mut events, |event| match event {
                Event::Discord(snapshot)
                    if snapshot.status == backcord_discord::service::Status::Online =>
                {
                    Some(())
                }
                _ => None,
            })
            .await;
            // The fake's #general.
            let general = crate::discord::room_id("1400000000000000100", "1400000000000000102");
            commands.send(Command::Open(general.clone())).unwrap();
            receive(&mut events, |event| match event {
                Event::Timeline { room, .. } if room == general => Some(()),
                Event::RoomError { message, .. } => panic!("{message}"),
                _ => None,
            })
            .await;

            bob.synchronize().await.unwrap();
            bob.client
                .get_room(&encrypted)
                .unwrap()
                .send(
                    RoomMessageEventContentWithoutRelation::text_plain("while on Discord")
                        .with_relation(None),
                )
                .await
                .unwrap();
            let unread = |index: &RoomIndex| {
                index
                    .rooms
                    .iter()
                    .find(|room| room.id == encrypted.as_str())
                    .map(|room| room.unread)
            };
            // A room still open would show the message, then read it.
            let shown = "the closed Matrix room showed a new message";
            receive(&mut events, |event| match event {
                Event::Rooms(index) if unread(&index) > Some(0) => Some(()),
                Event::Timeline { room, .. } if room == encrypted.as_str() => panic!("{shown}"),
                _ => None,
            })
            .await;
            let settle = tokio::time::sleep(Duration::from_secs(3));
            tokio::pin!(settle);
            loop {
                tokio::select! {
                    () = &mut settle => break,
                    event = events.recv() => match event.expect("the chat actor stopped") {
                        Event::Timeline { room, .. } if room == encrypted.as_str() => {
                            panic!("{shown}")
                        }
                        Event::Rooms(index) if unread(&index) == Some(0) => {
                            panic!("the closed Matrix room was marked read")
                        }
                        _ => {}
                    },
                }
            }
            drop(commands);
            tokio::time::timeout(Duration::from_secs(10), actor)
                .await
                .unwrap()
                .unwrap();
        });
    }

    #[test]
    #[ignore = "requires scripts/test-stack up; creates disposable accounts"]
    fn markdown_replies_reactions_edits_attachments_and_drafts() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        crate::logging::init();
        let runtime = crate::runtime::BackgroundRuntime::new().unwrap();
        runtime.block_on(async {
            let root = tempfile::tempdir().unwrap();
            let data = root.path().join("alice");
            let account = register().await;
            let session = Session::login(data.clone(), HOMESERVER, &account, "talk-test-only")
                .await
                .unwrap();
            session.synchronize().await.unwrap();
            let encrypted = encrypted_room(&session, "Conversation features").await;
            let other = encrypted_room(&session, "Forward target").await;
            session.synchronize().await.unwrap();
            drop(session);
            let room = encrypted.to_string();
            let (commands, mut events, actor) = start(&data).await;
            receive(&mut events, |event| match event {
                Event::Sync(true) => Some(()),
                _ => None,
            })
            .await;
            commands.send(Command::Open(room.clone())).unwrap();
            timeline_where(&mut events, |_| true).await;

            commands
                .send(Command::Send {
                    room: room.clone(),
                    body: "**bold** and `code`".into(),
                    reply: None,
                    options: Default::default(),
                    files: vec![],
                })
                .unwrap();
            let messages = timeline_where(&mut events, |messages| {
                messages.iter().any(|m| {
                    m.formatted && m.delivery == Delivery::Sent && m.item.starts_with("e:")
                })
            })
            .await;
            let original = messages.iter().find(|m| m.formatted).unwrap().clone();
            assert_eq!(original.body, "**bold** and `code`");
            assert!(
                original.can_reply
                    && original.can_edit
                    && original.can_delete
                    && original.can_react
            );

            commands
                .send(Command::Send {
                    room: room.clone(),
                    body: "plain reply".into(),
                    reply: Some(original.item.clone()),
                    options: Default::default(),
                    files: vec![],
                })
                .unwrap();
            let messages = timeline_where(&mut events, |messages| {
                messages.iter().any(|m| {
                    m.body == "plain reply"
                        && m.reply
                            .as_ref()
                            .is_some_and(|reply| reply.body.contains("bold"))
                })
            })
            .await;
            assert!(
                !messages
                    .iter()
                    .find(|m| m.body == "plain reply")
                    .unwrap()
                    .formatted
            );

            commands
                .send(Command::React {
                    room: room.clone(),
                    item: original.item.clone(),
                    key: "👍".into(),
                })
                .unwrap();
            timeline_where(&mut events, |messages| {
                messages.iter().any(|m| {
                    m.item == original.item
                        && m.reactions
                            == vec![Reaction {
                                key: "👍".into(),
                                count: 1,
                                mine: true,
                                ..Default::default()
                            }]
                })
            })
            .await;
            commands
                .send(Command::React {
                    room: room.clone(),
                    item: original.item.clone(),
                    key: "👍".into(),
                })
                .unwrap();
            timeline_where(&mut events, |messages| {
                messages
                    .iter()
                    .any(|m| m.item == original.item && m.reactions.is_empty())
            })
            .await;

            commands
                .send(Command::Edit {
                    room: room.clone(),
                    item: original.item.clone(),
                    body: "edited *text*".into(),
                    removed: Vec::new(),
                    added: Vec::new(),
                })
                .unwrap();
            receive(&mut events, |event| match event {
                Event::EditResult { result, .. } => {
                    assert!(result.is_ok());
                    Some(())
                }
                _ => None,
            })
            .await;
            timeline_where(&mut events, |messages| {
                messages
                    .iter()
                    .any(|m| m.item == original.item && m.edited && m.body == "edited *text*")
            })
            .await;

            commands
                .send(Command::Delete {
                    room: room.clone(),
                    item: original.item.clone(),
                    scrub: false,
                })
                .unwrap();
            timeline_where(&mut events, |messages| {
                messages
                    .iter()
                    .any(|m| m.item == original.item && m.deleted && !m.can_delete)
            })
            .await;

            // An encrypted image round trip: queued upload, decrypted preview, saved file.
            let picture = root.path().join("square.png");
            image::RgbaImage::from_pixel(640, 480, image::Rgba([200, 40, 40, 255]))
                .save(&picture)
                .unwrap();
            commands
                .send(Command::Send {
                    room: room.clone(),
                    body: String::new(),
                    reply: None,
                    options: Default::default(),
                    files: vec![picture.clone().into()],
                })
                .unwrap();
            receive(&mut events, |event| match event {
                Event::SendResult { result, .. } => {
                    assert!(result.is_ok());
                    Some(())
                }
                _ => None,
            })
            .await;
            let metadata = timeline_where(&mut events, |messages| {
                messages.iter().any(|m| {
                    m.delivery == Delivery::Sent
                        && m.item.starts_with("e:")
                        && m.attachments.first().is_some_and(|a| a.image)
                })
            })
            .await;
            assert!(
                metadata
                    .iter()
                    .flat_map(|m| &m.attachments)
                    .all(|a| a.preview.is_none()),
                "off-screen Matrix images stay as metadata"
            );
            commands
                .send(Command::VisibleMessages {
                    room: room.clone(),
                    items: metadata.iter().map(|m| m.item.clone()).collect(),
                    at_end: false,
                })
                .unwrap();
            let messages = timeline_where(&mut events, |messages| {
                messages.iter().any(|m| {
                    m.delivery == Delivery::Sent
                        && m.item.starts_with("e:")
                        && m.attachments.first().is_some_and(|a| a.preview.is_some())
                })
            })
            .await;
            let sent = messages.iter().find(|m| !m.attachments.is_empty()).unwrap();
            let reply = messages
                .iter()
                .find(|m| m.body == "plain reply")
                .unwrap()
                .item
                .clone();
            assert!(reply.starts_with("e:"));
            let attachment = sent.attachments.first().unwrap();
            let preview = attachment.preview.as_ref().unwrap();
            assert!(attachment.image && attachment.name == "square.png");
            assert!(preview.width <= PREVIEW_WIDTH && preview.height <= PREVIEW_HEIGHT);
            assert_eq!(&preview.rgba[..4], &[200, 40, 40, 255]);
            let saved = root.path().join("saved.png");
            commands
                .send(Command::SaveAttachment {
                    room: room.clone(),
                    item: sent.item.clone(),
                    index: 0,
                    path: saved.clone(),
                })
                .unwrap();
            receive(&mut events, |event| match event {
                Event::Saved { result, .. } => {
                    assert!(result.is_ok());
                    Some(())
                }
                _ => None,
            })
            .await;
            assert_eq!(
                std::fs::read(&saved).unwrap(),
                std::fs::read(&picture).unwrap()
            );
            // Forwarding sends the reply's text, without its quote, and the
            // encrypted image again, with a message added to it, into another
            // room, where both decrypt. The deleted message can't be forwarded.
            commands
                .send(Command::Forward {
                    room: room.clone(),
                    items: vec![original.item.clone()],
                    target: other.to_string(),
                    note: Some("not sent".into()),
                    silent: false,
                })
                .unwrap();
            receive(&mut events, |event| match event {
                Event::Forwarded { result, .. } => {
                    assert_eq!(
                        result,
                        Err(ForwardFailure::Forward(
                            "This message can't be forwarded.".into()
                        ))
                    );
                    Some(())
                }
                _ => None,
            })
            .await;
            for item in [&reply, &sent.item] {
                commands
                    .send(Command::Forward {
                        room: room.clone(),
                        items: vec![item.clone()],
                        target: other.to_string(),
                        note: (item == &sent.item).then(|| "have a look".into()),
                        silent: false,
                    })
                    .unwrap();
                receive(&mut events, |event| match event {
                    Event::Forwarded { room, result } if room == other.as_str() => {
                        assert_eq!(result, Ok(()));
                        Some(())
                    }
                    _ => None,
                })
                .await;
            }
            commands
                .send(Command::VisibleMessages {
                    room: room.clone(),
                    items: vec![],
                    at_end: false,
                })
                .unwrap();
            timeline_where(&mut events, |messages| {
                messages.iter().any(|m| m.item == sent.item)
                    && messages
                        .iter()
                        .flat_map(|m| &m.attachments)
                        .all(|a| a.preview.is_none())
            })
            .await;
            // Editing the image's message gives it a caption and keeps it.
            commands
                .send(Command::Edit {
                    room: room.clone(),
                    item: sent.item.clone(),
                    body: "a **red** square".into(),
                    removed: Vec::new(),
                    added: Vec::new(),
                })
                .unwrap();
            timeline_where(&mut events, |messages| {
                messages.iter().any(|m| {
                    m.item == sent.item
                        && m.body == "a **red** square"
                        && m.attachments.first().is_some_and(|a| a.image)
                })
            })
            .await;
            commands.send(Command::Open(other.to_string())).unwrap();
            let metadata = timeline_where(&mut events, |messages| {
                messages
                    .iter()
                    .any(|m| m.body == "plain reply" && m.delivery == Delivery::Sent)
                    && messages
                        .iter()
                        .any(|m| m.body == "have a look" && m.delivery == Delivery::Sent)
                    && messages.iter().any(|m| {
                        m.delivery == Delivery::Sent
                            && m.item.starts_with("e:")
                            && m.attachments.first().is_some_and(|a| a.image)
                    })
            })
            .await;
            commands
                .send(Command::VisibleMessages {
                    room: other.to_string(),
                    items: metadata.iter().map(|m| m.item.clone()).collect(),
                    at_end: false,
                })
                .unwrap();
            timeline_where(&mut events, |messages| {
                messages.iter().any(|m| {
                    m.body == "plain reply" && m.reply.is_none() && m.delivery == Delivery::Sent
                }) && messages.iter().any(|m| {
                    m.delivery == Delivery::Sent
                        && m.attachments.first().is_some_and(|a| {
                            a.preview
                                .as_ref()
                                .is_some_and(|p| p.rgba[..4] == [200, 40, 40, 255])
                        })
                })
            })
            .await;
            commands.send(Command::Open(room.clone())).unwrap();
            timeline_where(&mut events, |messages| {
                messages.iter().any(|m| m.item == sent.item)
            })
            .await;
            let file = root.path().join("notes.txt");
            std::fs::write(&file, "attachment text").unwrap();
            commands
                .send(Command::Send {
                    room: room.clone(),
                    body: String::new(),
                    reply: None,
                    options: Default::default(),
                    files: vec![file.into()],
                })
                .unwrap();
            timeline_where(&mut events, |messages| {
                messages.iter().any(|m| {
                    m.delivery == Delivery::Sent
                        && m.attachments.first().is_some_and(|a| {
                            !a.image && a.name == "notes.txt" && a.size == Some(15)
                        })
                })
            })
            .await;

            commands
                .send(Command::SaveDraft {
                    room: room.clone(),
                    body: "unfinished thought".into(),
                })
                .unwrap();
            commands.send(Command::CloseRoom).unwrap();
            drop(commands);
            tokio::time::timeout(Duration::from_secs(10), actor)
                .await
                .unwrap()
                .unwrap();

            let (commands, mut events, actor) = start(&data).await;
            commands.send(Command::Open(room.clone())).unwrap();
            let draft = receive(&mut events, |event| match event {
                Event::Draft { body, .. } => Some(body),
                Event::Timeline { .. } => panic!("the draft must arrive before the timeline"),
                _ => None,
            })
            .await;
            assert_eq!(draft, "unfinished thought");
            commands
                .send(Command::SaveDraft {
                    room: room.clone(),
                    body: String::new(),
                })
                .unwrap();
            commands
                .send(Command::Send {
                    room: room.clone(),
                    body: "after the draft".into(),
                    reply: None,
                    options: Default::default(),
                    files: vec![],
                })
                .unwrap();
            receive(&mut events, |event| match event {
                Event::SendResult { result, .. } => {
                    assert!(result.is_ok());
                    Some(())
                }
                _ => None,
            })
            .await;

            // The SDK stores the image encrypted: the server only sees an encrypted event and file.
            // The actor holds the session lock until it stops.
            drop(commands);
            tokio::time::timeout(Duration::from_secs(10), actor)
                .await
                .unwrap()
                .unwrap();
            let restored = Session::restore(data.clone()).await.unwrap();
            restored.synchronize().await.unwrap();
            let id = OwnedEventId::try_from(sent.item.strip_prefix("e:").unwrap()).unwrap();
            let raw = restored
                .client
                .send(get_room_event::v3::Request::new(
                    encrypted.clone(),
                    id.clone(),
                ))
                .await
                .unwrap();
            assert_eq!(
                raw.event.get_field::<String>("type").unwrap().as_deref(),
                Some("m.room.encrypted")
            );
            let event = restored
                .client
                .get_room(&encrypted)
                .unwrap()
                .event(&id, None)
                .await
                .unwrap();
            let content = event
                .raw()
                .get_field::<serde_json::Value>("content")
                .unwrap()
                .unwrap();
            assert!(
                content.get("file").is_some() && content.get("url").is_none(),
                "{content}"
            );
            assert!(
                restored
                    .client
                    .get_room(&encrypted)
                    .unwrap()
                    .load_composer_draft(None)
                    .await
                    .unwrap()
                    .is_none()
            );
        });
    }

    #[test]
    #[ignore = "requires scripts/test-stack up; creates disposable accounts"]
    fn offline_messages_wait_survive_restart_and_send_once() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        crate::logging::init();
        let runtime = crate::runtime::BackgroundRuntime::new().unwrap();
        runtime.block_on(async {
            let root = tempfile::tempdir().unwrap();
            let data = root.path().join("alice");
            let mut relay = Relay::new().await;
            let account = register().await;
            let session = Session::login(data.clone(), &relay.url(), &account, "talk-test-only")
                .await
                .unwrap();
            session.synchronize().await.unwrap();
            let encrypted = encrypted_room(&session, "Offline queue").await;
            session.synchronize().await.unwrap();
            drop(session);
            let room = encrypted.to_string();
            let (commands, mut events, actor) = start(&data).await;
            receive(&mut events, |event| match event {
                Event::Sync(true) => Some(()),
                _ => None,
            })
            .await;
            commands.send(Command::Open(room.clone())).unwrap();
            timeline_where(&mut events, |_| true).await;

            relay.down();
            receive(&mut events, |event| match event {
                Event::Sync(false) => Some(()),
                _ => None,
            })
            .await;
            commands
                .send(Command::Send {
                    room: room.clone(),
                    body: "written offline".into(),
                    reply: None,
                    options: Default::default(),
                    files: vec![],
                })
                .unwrap();
            receive(&mut events, |event| match event {
                Event::SendResult { result, .. } => {
                    assert!(result.is_ok());
                    Some(())
                }
                _ => None,
            })
            .await;
            let messages = timeline_where(&mut events, |messages| {
                messages
                    .iter()
                    .any(|m| m.body == "written offline" && m.delivery == Delivery::Waiting)
            })
            .await;
            assert!(
                messages
                    .iter()
                    .find(|m| m.body == "written offline")
                    .unwrap()
                    .item
                    .starts_with("t:")
            );
            commands
                .send(Command::Send {
                    room: room.clone(),
                    body: "cancel me".into(),
                    reply: None,
                    options: Default::default(),
                    files: vec![],
                })
                .unwrap();
            let messages = timeline_where(&mut events, |messages| {
                messages.iter().any(|m| m.body == "cancel me")
            })
            .await;
            let cancelled = messages
                .iter()
                .find(|m| m.body == "cancel me")
                .unwrap()
                .item
                .clone();
            commands
                .send(Command::Cancel {
                    room: room.clone(),
                    item: cancelled,
                })
                .unwrap();
            timeline_where(&mut events, |messages| {
                !messages.iter().any(|m| m.body == "cancel me")
            })
            .await;

            // Close BACKCORD while offline; the next run sends from the encrypted store.
            commands.send(Command::CloseRoom).unwrap();
            drop(commands);
            tokio::time::timeout(Duration::from_secs(10), actor)
                .await
                .unwrap()
                .unwrap();
            let (commands, mut events, actor) = start(&data).await;
            commands.send(Command::Open(room.clone())).unwrap();
            timeline_where(&mut events, |messages| {
                messages
                    .iter()
                    .any(|m| m.body == "written offline" && m.delivery != Delivery::Sent)
            })
            .await;
            relay.up().await;
            let restored = std::time::Instant::now();
            timeline_where(&mut events, |messages| {
                messages.iter().any(|m| {
                    m.body == "written offline"
                        && m.delivery == Delivery::Sent
                        && m.item.starts_with("e:")
                })
            })
            .await;
            println!(
                "queued message sent {:.1}s after the network returned",
                restored.elapsed().as_secs_f64()
            );
            drop(commands);
            tokio::time::timeout(Duration::from_secs(10), actor)
                .await
                .unwrap()
                .unwrap();

            // Only one copy reached the server, and the cancelled message never did.
            let session = Session::restore(data.clone()).await.unwrap();
            session.synchronize().await.unwrap();
            let open = opened(&session, &encrypted).await;
            let _ = open.timeline.paginate_backwards(50).await;
            let bodies: Vec<_> = open
                .timeline
                .items()
                .await
                .iter()
                .filter_map(|item| item.as_event())
                .filter(|event| event.is_remote_event())
                .filter_map(|event| {
                    event
                        .content()
                        .as_message()
                        .map(|message| message.body().to_owned())
                })
                .collect();
            assert_eq!(
                bodies
                    .iter()
                    .filter(|body| *body == "written offline")
                    .count(),
                1,
                "{bodies:?}"
            );
            assert!(!bodies.iter().any(|body| body == "cancel me"), "{bodies:?}");
        });
    }

    /// Post sample conversation content as the voice demo's Bob, for UI checks.
    #[test]
    #[ignore = "UI fixture helper; needs BACKCORD_TEST_VOICE_ROOT from --voice-demo"]
    fn fixture_conversation() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let root = PathBuf::from(std::env::var("BACKCORD_TEST_VOICE_ROOT").expect("fixture root"));
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join("rooms.json")).unwrap()).unwrap();
        let room = manifest["text"].as_str().unwrap().to_owned();
        let runtime = crate::runtime::BackgroundRuntime::new().unwrap();
        runtime.block_on(async {
            let (commands, mut events, actor) = start(&root.join("bob")).await;
            receive(&mut events, |event| match event {
                Event::Sync(true) => Some(()),
                _ => None,
            })
            .await;
            commands.send(Command::Open(room.clone())).unwrap();
            timeline_where(&mut events, |_| true).await;
            commands
                .send(Command::Send {
                    room: room.clone(),
                    body: "Welcome to **BACKCORD**, with `code` and a [link](https://matrix.org)"
                        .into(),
                    reply: None,
                    options: Default::default(),
                    files: vec![],
                })
                .unwrap();
            let messages = timeline_where(&mut events, |messages| {
                messages
                    .iter()
                    .any(|m| m.formatted && m.item.starts_with("e:"))
            })
            .await;
            let welcome = messages.iter().find(|m| m.formatted).unwrap().item.clone();
            let picture = root.join("sunset.png");
            image::RgbaImage::from_fn(800, 500, |x, y| {
                image::Rgba([(x / 4) as u8, (y / 3) as u8, 160, 255])
            })
            .save(&picture)
            .unwrap();
            commands
                .send(Command::Send {
                    room: room.clone(),
                    body: String::new(),
                    reply: None,
                    options: Default::default(),
                    files: vec![picture.into()],
                })
                .unwrap();
            timeline_where(&mut events, |messages| {
                messages.iter().any(|m| {
                    m.delivery == Delivery::Sent && m.attachments.first().is_some_and(|a| a.image)
                })
            })
            .await;
            let notes = root.join("trip-notes.txt");
            std::fs::write(&notes, "Bring snacks.").unwrap();
            commands
                .send(Command::Send {
                    room: room.clone(),
                    body: String::new(),
                    reply: None,
                    options: Default::default(),
                    files: vec![notes.into()],
                })
                .unwrap();
            timeline_where(&mut events, |messages| {
                messages.iter().any(|m| {
                    m.delivery == Delivery::Sent && m.attachments.first().is_some_and(|a| !a.image)
                })
            })
            .await;
            commands
                .send(Command::Send {
                    room: room.clone(),
                    body: "The welcome has the plan".into(),
                    reply: Some(welcome),
                    options: Default::default(),
                    files: vec![],
                })
                .unwrap();
            timeline_where(&mut events, |messages| {
                messages
                    .iter()
                    .any(|m| m.reply.is_some() && m.delivery == Delivery::Sent)
            })
            .await;
            // BACKCORD_TEST_EXTRA_MESSAGES adds a long history, for scrolling tests.
            let extra = std::env::var("BACKCORD_TEST_EXTRA_MESSAGES")
                .ok()
                .and_then(|count| count.parse::<usize>().ok())
                .unwrap_or(0);
            for index in 0..extra {
                let body = match index % 4 {
                    0 => format!("Message {index}: short one"),
                    1 => format!(
                        "Message {index}: a longer line about the plan for the weekend, so it \
                         wraps across the timeline at ordinary window widths"
                    ),
                    2 => format!("Message {index} with **bold**, `code` and a list:\n- one\n- two"),
                    _ => format!("Message {index}: 👍 sounds good"),
                };
                commands
                    .send(Command::Send {
                        room: room.clone(),
                        body,
                        reply: None,
                        options: Default::default(),
                        files: vec![],
                    })
                    .unwrap();
                // Each wait has its own deadline, so wait for every twentieth message.
                if index % 20 == 19 {
                    let prefixes = [format!("Message {index}:"), format!("Message {index} ")];
                    timeline_where(&mut events, |messages| {
                        messages.iter().any(|m| {
                            m.delivery == Delivery::Sent
                                && prefixes.iter().any(|prefix| m.body.starts_with(prefix))
                        })
                    })
                    .await;
                }
            }
            commands
                .send(Command::Send {
                    room: room.clone(),
                    body: "Last message from **Bob** with `code`".into(),
                    reply: None,
                    options: Default::default(),
                    files: vec![],
                })
                .unwrap();
            timeline_where(&mut events, |messages| {
                messages
                    .iter()
                    .any(|m| m.body.starts_with("Last message") && m.delivery == Delivery::Sent)
            })
            .await;
            drop(commands);
            tokio::time::timeout(Duration::from_secs(10), actor)
                .await
                .unwrap()
                .unwrap();
        });
    }
}
