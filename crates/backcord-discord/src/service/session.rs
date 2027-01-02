//! The gateway session: connecting, then answering BACKCORD's requests and
//! taking in Discord's events until the connection ends, and reconnecting.

use std::{
    pin::Pin,
    sync::{Arc, RwLock},
};

use anyhow::{Result, anyhow};
use serde_json::Value;
use tokio::{
    sync::{broadcast, mpsc, oneshot, watch},
    time::{Duration, Instant, Sleep},
};

use super::{
    ClientState, Live, Request, Snapshot, Status, VoiceMap, client_state,
    live::live_events,
    member_lists::MemberLists,
    member_search::MemberSearches,
    now_ms,
    publisher::Publisher,
    read_acks::{ReadAcks, UnsentReads},
    server,
    stream_openings::StreamOpenings,
    tracker::Tracker,
    voice_join::{Said, Voice, VoiceJoin},
};
use crate::{
    api::Api,
    cache,
    event::Event,
    gateway::{Closed, Dispatch, Early, Gateway, Invalidated, Reconnects, TooManyIdentifies},
    member_list::Presence,
    message::{self, Names},
    ready,
    settings::{self, Away},
    token, voice_batch,
};

/// What outlasts a session: the handle's channels and what BACKCORD has on screen.
pub(super) struct Shared {
    pub(super) snapshots: watch::Sender<Arc<Snapshot>>,
    pub(super) live: broadcast::Sender<Live>,
    pub(super) names: Arc<RwLock<Names>>,
    /// The notes this account has read: USER_NOTE_UPDATE changes them, and a
    /// new session, which may have missed some, forgets them.
    pub(super) notes: super::Notes,
    pub(super) api: Arc<Api>,
    pub(super) lists: MemberLists,
    /// The presence this session last sent, which it identifies with again.
    pub(super) presence: Value,
    /// The game this account plays, as Rich Presence or detection says.
    pub(super) activity: watch::Receiver<Option<Arc<Value>>>,
    /// Whether a game plays, Custom Activity or not.
    pub(super) game_running: watch::Receiver<bool>,
    /// Whether the account shares it, which runs or stops what finds it.
    pub(super) show_game: watch::Sender<bool>,
    /// The song this account plays, from what follows its linked Spotify,
    /// and those links, which READY and USER_CONNECTIONS_UPDATE give.
    pub(super) music: watch::Receiver<Option<Arc<Value>>>,
    pub(super) spotify: watch::Sender<crate::spotify::Accounts>,
    /// Nobody has used BACKCORD since then, in Unix milliseconds, and whether
    /// it may show idle; see [`settings::Away`].
    pub(super) inactive: Option<(u64, bool)>,
    /// The server and channel or thread on screen, and a thread beside it,
    /// kept through reconnecting.
    pub(super) viewing: Option<(String, String)>,
    pub(super) beside: Option<(String, String)>,
    /// What the next IDENTIFY tells Discord BACKCORD has, beside the
    /// snapshot's servers: from the cache at first, then from the session
    /// that ended. A session takes it at READY.
    pub(super) kept: Option<ClientState>,
    /// The reads made while disconnected that Discord hasn't taken.
    pub(super) unsent_reads: UnsentReads,
    /// The cache's asks for the connected session's, as it saves.
    pub(super) asked: mpsc::UnboundedReceiver<oneshot::Sender<ClientState>>,
    /// Takes the session's as every handle is dropped, for the last save.
    pub(super) last: Option<oneshot::Sender<ClientState>>,
}

/// What the status says while BACKCORD connects again.
pub(super) const RECONNECTING: &str = "Can't reach Discord. Reconnecting...";
/// How long a lost connection may take to resume before the window says so:
/// most take a moment, and nothing need blink for it.
const UNSAID: Duration = Duration::from_secs(3);
/// How long before the wait Discord asks for after it ended a session runs
/// out the next connection opens: enough for most to have Discord's HELLO by
/// then, and short enough that its first heartbeat is seldom due before.
const OPENS_AHEAD: Duration = Duration::from_secs(1);

/// How long a session is up before a stream it may not watch is taken for the
/// session's fault. Discord refuses a server's streams to some sessions up for
/// hours, whatever the account may do there and even once it joins the call
/// again, and gives them to a new session. One refused to a newer session is
/// refused for good, which also keeps IDENTIFYs far from their limit.
const STALE_AFTER: Duration = Duration::from_secs(30 * 60);

/// [`STALE_AFTER`], which no test waits for.
pub fn stale_after() -> Duration {
    if cfg!(test) {
        Duration::ZERO
    } else if crate::client::test_server().is_some() {
        Duration::from_secs(3)
    } else {
        STALE_AFTER
    }
}

/// BACKCORD gave up a session Discord refuses streams to, for a new one.
#[derive(Debug)]
struct StaleSession;

impl std::fmt::Display for StaleSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Discord refused a stream to an old session; starting a new one")
    }
}

impl std::error::Error for StaleSession {}

/// When, within the `wait` before connecting again after `error`, the next
/// connection opens ahead: only after Discord ended the session, as what it
/// asks to wait for is the new IDENTIFY. After any other failure it may be
/// the connecting itself that fails, and the wait holds that back.
fn opens_ahead(error: &anyhow::Error, wait: Duration) -> Option<Duration> {
    error
        .downcast_ref::<Invalidated>()
        .map(|_| wait.saturating_sub(OPENS_AHEAD))
}

pub(super) async fn run(
    mut token: String,
    mut requests: mpsc::UnboundedReceiver<Request>,
    mut shared: Shared,
    own: crate::gateway_stats::Own,
    // The first connection, opened while the saved account was read.
    mut early: Option<Early>,
) {
    tracing::info!(
        login = %crate::token::fingerprint(&token),
        "the Discord session starts"
    );
    let snapshots = shared.snapshots.clone();
    let mut reconnects = Reconnects::telling(own.clone());
    crate::network::watch();
    let mut network = crate::network::changes();
    // Auto Delete's deleter, for as long as the service runs.
    let _deleter = AbortOnDrop(tokio::spawn(super::auto_delete::run(shared.api.clone())));
    let _automations = AbortOnDrop(tokio::spawn(super::automate::run(shared.api.clone())));
    let _automation_extras = AbortOnDrop(tokio::spawn(super::automations::run(shared.api.clone())));
    crate::voice_regions::refresh();
    let _ = tokio::task::spawn_blocking(crate::local_names::load).await;
    // With the build number kept from the last start (`Discord::start` read
    // it), the web client's page loads beside connecting, rather than before
    // it.
    if crate::client::has_build_number() {
        let api = shared.api.clone();
        tokio::spawn(async move { api.learn_build_number().await });
    }
    loop {
        // A login changed while connected, such as by a new password, is the
        // one to connect with.
        let current = shared.api.login();
        if !current.is_empty() && current != token {
            token = current;
        }
        // What changes from here on may be why this try fails.
        network.mark_unchanged();
        // Said to have no internet, and still without: it goes on saying so
        // while BACKCORD tries, rather than blinking with each try.
        let without = crate::network::words().is_some()
            && matches!(snapshots.borrow().status, Status::Offline(_));
        if !without {
            snapshots.send_modify(|snapshot| Arc::make_mut(snapshot).status = Status::Connecting);
        }
        let state = client_state::identify(&snapshots.borrow(), shared.kept.as_ref());
        let connect = async {
            // Without one kept, the page goes first, so the first identify
            // says the current build.
            if !crate::client::has_build_number() && !crate::botlogin::is_bot(&token) {
                shared.api.learn_build_number().await;
            }
            let playing = *shared.show_game.borrow();
            let music = shared.music.borrow().clone();
            let music = music.filter(|_| shared.presence["status"] != "invisible");
            crate::own_activity::merge(
                &mut shared.presence,
                shared.activity.borrow().as_deref().filter(|_| playing),
                music.as_deref(),
            );
            Gateway::connect_early(
                &token,
                shared.presence.clone(),
                state,
                &mut reconnects,
                early.take(),
            )
            .await
        };
        let connected = tokio::select! {
            connected = connect => connected,
            () = snapshots.closed() => return,
        };
        let (error, up) = match connected {
            Ok((gateway, ready)) => {
                if let Some(refreshed) = ready::auth_token(&ready) {
                    token = refreshed.to_owned();
                    relogin(&shared.api, &token).await;
                }
                note_sign_in_name(&ready, &token);
                let started = tokio::time::Instant::now();
                let ended = connected_session(gateway, ready, &mut requests, &mut shared).await;
                shared.lists.disconnected();
                match ended {
                    Ended::Dropped => return,
                    Ended::Failed(error) => (error, Some(started.elapsed())),
                }
            }
            Err(error) => {
                own.dropped(&error);
                (error, None)
            }
        };
        tracing::warn!(
            %error,
            login = %crate::token::fingerprint(&token),
            lasted_s = up.map(|up| up.as_secs()),
            "Discord connection ended"
        );
        // Nothing is wrong with the connection: the new session starts at once.
        // Nobody is known to be in voice until it says.
        if error.is::<StaleSession>() {
            snapshots.send_modify(|snapshot| {
                let snapshot = Arc::make_mut(snapshot);
                snapshot.status = Status::Connecting;
                snapshot.voice = VoiceMap::default();
                snapshot.voice_unknown = true;
            });
            continue;
        }
        // Bot Accounts: a bot refused for its privileged intents identifies
        // again without those its application lacks.
        if crate::botlogin::without_refused_intents(&shared.api, &token, &error).await {
            continue;
        }
        // Discord may end the session of a login it replaced, such as the
        // one a new password replaced; the new one connects again.
        let replaced = {
            let current = shared.api.login();
            !current.is_empty() && current != token
        };
        let closed = error.downcast_ref::<Closed>();
        let stopped = if replaced {
            None
        } else if closed.is_some_and(Closed::refuses_login) {
            // Believed only once Discord refuses the account itself too: a
            // 4004 alone (a network in the way, a hiccup on Discord's side)
            // connects again, and the login stays.
            if shared.api.login_refused().await {
                Some(super::REFUSED_LOGIN.to_owned())
            } else {
                tracing::warn!(
                    "Discord's gateway said the login failed, but the account still answers; connecting again"
                );
                None
            }
        } else {
            // How BACKCORD connected, not the login: it stays, signed in.
            closed.filter(|closed| closed.is_final()).map(|closed| {
                format!(
                    "Discord didn't take BACKCORD's connection (code {}). Your login is kept: update or restart BACKCORD.",
                    closed.code
                )
            })
        };
        if let Some(reason) = stopped {
            snapshots.send_modify(|snapshot| {
                let snapshot = Arc::make_mut(snapshot);
                snapshot.status = Status::Offline(reason);
                snapshot.voice = VoiceMap::default();
                snapshot.voice_unknown = true;
            });
            // Keep answering until BACKCORD drops the handles.
            while let Some(request) = requests.recv().await {
                refuse(request, &mut shared);
            }
            return;
        }
        // Too many sessions started within the hour: BACKCORD waits until
        // another may start, rather than stopping for good (a network that
        // keeps dropping would otherwise leave it offline until restarted).
        let held = if error.downcast_ref::<TooManyIdentifies>().is_some() {
            reconnects.identify_wait(tokio::time::Instant::now())
        } else {
            None
        };
        // A network found again, or Reconnect, connects now: not past
        // Discord's hourly limit, nor sooner than it asks after it ended a
        // session.
        let hurries = held.is_none() && error.downcast_ref::<Invalidated>().is_none();
        let (status, wait) = match held {
            Some(wait) => (
                format!(
                    "Discord keeps ending the connection. BACKCORD connects again in {} min.",
                    wait.as_secs().div_ceil(60)
                ),
                wait,
            ),
            None => (
                crate::network::words().unwrap_or(RECONNECTING).to_owned(),
                reconnects.wait(&error, up),
            ),
        };
        snapshots.send_modify(|snapshot| {
            let snapshot = Arc::make_mut(snapshot);
            snapshot.status = Status::Offline(status);
            snapshot.voice = VoiceMap::default();
            snapshot.voice_unknown = true;
        });
        crate::gateway_stats::tries_after(wait);
        let ahead = opens_ahead(&error, wait);
        let opens = tokio::time::sleep(ahead.unwrap_or_default());
        tokio::pin!(opens);
        let wait = tokio::time::sleep(wait);
        tokio::pin!(wait);
        if up.is_some() {
            // The session heard of those that came while it ran.
            network.mark_unchanged();
        }
        loop {
            tokio::select! {
                () = &mut wait => break,
                () = &mut opens, if ahead.is_some() && early.is_none() => {
                    early = Some(Early::open(&token));
                }
                () = crate::network::changed(&mut network), if hurries => {
                    reconnects.start_over();
                    // A moment for the network's names to resolve.
                    let soon = Instant::now()
                        + Duration::from_millis(rand::random_range(300..1_000));
                    if soon < wait.deadline() {
                        crate::gateway_stats::tries_after(soon - Instant::now());
                        wait.as_mut().reset(soon);
                    }
                }
                request = requests.recv() => match request {
                    Some(request) => refuse(request, &mut shared),
                    None => return,
                },
            }
        }
    }
}

/// Stops a task when it goes out of scope.
struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Keeps what the account signs in with, its email address or else its
/// phone number, as READY gives it: once Discord signs it out, the sign-in
/// screen offers it with that already typed. A bot has neither.
fn note_sign_in_name(ready: &serde_json::Value, token: &str) {
    let user = &ready["user"];
    let (Some(id), Some(name)) = (
        user["id"].as_str(),
        user["email"].as_str().or_else(|| user["phone"].as_str()),
    ) else {
        return;
    };
    if name.is_empty() || crate::botlogin::is_bot(token) {
        return;
    }
    let (id, name) = (id.to_owned(), name.to_owned());
    tokio::task::spawn_blocking(move || {
        if let Err(error) = token::note_sign_in_name(&id, &name) {
            tracing::warn!(%error, "could not keep what the account signs in with");
        }
    });
}

/// Discord refreshed the login in READY, or gave a new one for a new
/// password or two-factor authentication, and the one BACKCORD identified
/// with is to go: requests, identifying again, the credential store and the
/// files kept all take the new one. The gateway takes it from READY itself,
/// or connects again with it.
pub(super) async fn relogin(api: &Api, token: &str) {
    tracing::info!("Discord refreshed the login");
    let old = api.login();
    api.relogin(token);
    let token = token.to_owned();
    // The next start signs in with what is saved: a refreshed login that
    // didn't reach the credential store would start with the one Discord
    // replaced. Tried again a few times, a while apart, on a task of its
    // own: awaited here, a failing credential store held the session at
    // "Connecting" for half a minute.
    tokio::task::spawn_blocking(move || {
        let mut tries = 0;
        loop {
            match token::refreshed(&old, &token) {
                // The files after the login: closed in between, the next start
                // has the login they're noted under and gives them over
                // (`token::claim`). The other way round, it would start with
                // the login before, and none of the files.
                Ok(()) => {
                    token::login_changed();
                    cache::relogin(&old, &token);
                    return;
                }
                Err(error) if tries < 3 => {
                    tries += 1;
                    tracing::warn!(%error, tries, "could not save Discord's refreshed login yet");
                    std::thread::sleep(std::time::Duration::from_secs(5 * tries));
                }
                Err(error) => {
                    tracing::warn!(%error, "could not save Discord's refreshed login");
                    return;
                }
            }
        }
    });
}

/// Answers a request while disconnected. Viewing a channel, being idle,
/// and sharing the game played are remembered.
fn refuse(request: Request, shared: &mut Shared) {
    match request {
        Request::Join { reply, .. } => {
            let _ = reply.send(Err(anyhow!(
                "Discord isn't connected right now. Try again in a moment."
            )));
        }
        Request::View { guild, channel } => {
            shared.viewing = channel.clone().map(|channel| (guild.clone(), channel));
            shared.lists.view_offline(&shared.snapshots, guild, channel);
        }
        // Unread in what's kept too. Discord is told now, or once the next
        // session connects.
        Request::MarkUnread {
            channel,
            last,
            mentions,
            sync,
        } => {
            if let Some(kept) = shared.kept.as_mut() {
                kept.unreads.mark_unread(&channel, last, mentions);
            }
            shared.unsent_reads.forget(&channel);
            if sync {
                let account = shared.snapshots.borrow().user_id.clone();
                let (api, unsent) = (shared.api.clone(), shared.unsent_reads.clone());
                unsent.hold_unread(&account.unwrap_or_default(), &channel, last, mentions);
                tokio::spawn(async move { unsent.send_unread(&api, &channel).await });
            }
        }
        // Read in what's kept, which the next session starts from; it tells
        // Discord too, if Discord can't be told now.
        Request::MarkRead {
            guild,
            channel,
            sync,
        } => {
            let read = shared
                .kept
                .as_mut()
                .and_then(|kept| kept.unreads.mark_read(&guild, &channel));
            if let Some(message) = read.filter(|_| sync) {
                let (api, unsent) = (shared.api.clone(), shared.unsent_reads.clone());
                if let Some(account) = &shared.snapshots.borrow().user_id {
                    unsent.hold(account, &guild, &channel, &message);
                }
                tokio::spawn(async move {
                    if let Err(error) = unsent.send(&api, &channel, &message).await {
                        tracing::warn!(%error, "could not mark a Discord channel read");
                    }
                });
            }
        }
        // Pointed at again once connected.
        Request::Peek { .. } => {}
        // The next session subscribes to them.
        Request::Hear { guilds } => {
            shared.lists.note_windows(guilds);
        }
        Request::Beside { guild, thread } => {
            shared.beside = thread.map(|thread| (guild, thread));
        }
        // The next session shows it once it connects.
        Request::Inactive(since, show_idle) => {
            shared.inactive = since.map(|since| (since, show_idle));
        }
        // The settings changed already; what finds the game stops or
        // runs now, and the next READY says the same.
        Request::ShowGame(shown) => {
            shared.show_game.send_replace(shown);
            shared.snapshots.send_modify(|snapshot| {
                let snapshot = Arc::make_mut(snapshot);
                snapshot.show_game = shown;
                snapshot.playing = None;
            });
        }
        // Shown at once here too, so the next change starts from it; the
        // settings take it once Discord can be reached.
        Request::ServerList { change, saves } => {
            let list = {
                let snapshot = shared.snapshots.borrow();
                change.apply(&settings::server_entries(
                    snapshot
                        .servers
                        .iter()
                        .map(|server| server.server.id.as_str()),
                    &snapshot.folders,
                ))
            };
            if let Some(list) = list {
                shared.snapshots.send_modify(|snapshot| {
                    let snapshot = Arc::make_mut(snapshot);
                    snapshot.servers.sort_by_key(|server| {
                        list.iter()
                            .flat_map(|entry| &entry.servers)
                            .position(|id| *id == server.server.id)
                    });
                    snapshot.folders = list
                        .iter()
                        .filter(|entry| !entry.id.is_empty())
                        .cloned()
                        .collect();
                });
                saves.send_replace(Some(list));
            }
        }
        _ => {}
    }
}

enum Ended {
    /// Every handle was dropped.
    Dropped,
    Failed(anyhow::Error),
}

async fn connected_session(
    gateway: Gateway,
    ready: Value,
    requests: &mut mpsc::UnboundedReceiver<Request>,
    shared: &mut Shared,
) -> Ended {
    let Some(me) = ready::user_id(&ready).map(str::to_owned) else {
        return Ended::Failed(anyhow!("Discord's READY had no user"));
    };
    // The servers as BACKCORD had them, which partial ones in READY change.
    let earlier = shared.snapshots.borrow().servers.clone();
    let built = Tracker::from_ready_kept(
        me,
        &ready,
        shared.names.clone(),
        &earlier,
        shared.kept.take(),
    );
    drop(earlier);
    let (mut tracker, merged) = match built {
        Ok(built) => built,
        // The next IDENTIFY asks for everything.
        Err(error) => return Ended::Failed(error),
    };
    crate::startup::servers(merged.partial, merged.servers);
    // Whoever went offline while this was disconnected isn't told of.
    crate::platforms::start_over(&tracker.me);
    // READY_SUPPLEMENTAL, still to come, names every Activity going on.
    crate::activity::forget_instances();
    crate::dave_keys::signed_in(&tracker.me, ready["static_client_session_id"].as_str());
    shared
        .spotify
        .send_if_modified(|accounts| accounts.keep(&tracker.me, &ready["connected_accounts"]));
    shared
        .notes
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
    // READY can contain tens of megabytes of JSON. Only the parsed account
    // state is needed while connected; release the payload before waiting.
    drop(ready);
    // Off the async threads: it walks every arena, and the worker it runs
    // on holds the gateway's heartbeats meanwhile.
    tokio::task::spawn_blocking(trim_startup_heap);
    tracker.keep_unavailable(&shared.snapshots.borrow().servers);
    // Only what's kept of the earlier servers stays: held to the end of
    // this function, they would last as long as the session.
    let earlier = shared.snapshots.borrow().servers.clone();
    for (guild, channel) in shared.viewing.iter().chain(&shared.beside) {
        tracker.keep_thread(&earlier, guild, channel);
    }
    let same = tracker.keep_same(&earlier);
    tracing::debug!(
        same,
        of = tracker.servers.len(),
        "servers READY left as they were"
    );
    drop(earlier);
    if let Some((guild, channel)) = &shared.viewing {
        tracker.view(guild, Some(channel));
    }
    tracker.beside(shared.beside.as_ref().map(|(_, thread)| thread.as_str()));
    let mut snapshot = tracker.snapshot();
    snapshot.keep_spotify(&shared.snapshots.borrow());
    // Before it's published: an index asked for right as it is, is new.
    let begun = std::time::Instant::now();
    shared.snapshots.send_replace(Arc::new(snapshot));
    crate::startup::published();
    trim_once_settled();
    // Discord's client counts every command index out of date in a new
    // session.
    let _ = shared
        .live
        .send(Live::CommandIndexStale(crate::commands::Stale::Before(
            begun,
        )));
    let quiet = tracker.next_quiet(now_ms());
    let mut session = Session {
        stale_from: Instant::now() + stale_after(),
        losing: gateway.losing(),
        lost: None,
        network: crate::network::changes(),
        gateway,
        publisher: Publisher::new(shared.snapshots.clone()),
        acks: ReadAcks::new(shared.api.clone(), shared.unsent_reads.clone()),
        list_presences: None,
        member_rows: None,
        member_rows_due: Box::pin(tokio::time::sleep(MEMBER_ROWS_STILL)),
        status_ends: Box::pin(tokio::time::sleep(status_left(&tracker))),
        status_lapses: Box::pin(tokio::time::sleep(until(tracker.status_until))),
        mute_end: tracker.unreads.next_mute_end(),
        mutes_end: Box::pin(tokio::time::sleep(until(tracker.unreads.next_mute_end()))),
        quiet,
        quiets: Box::pin(tokio::time::sleep(until(quiet))),
        away_change: None,
        away_changes: Box::pin(tokio::time::sleep(until(None))),
        tracker,
        shared,
        join: VoiceJoin::new(),
        said: Said::default(),
        streams: StreamOpenings::new(),
        searches: MemberSearches::default(),
        previews: mpsc::unbounded_channel(),
        bot_members: Default::default(),
        bot_chunks: mpsc::unbounded_channel(),
        asked_in_call: std::collections::HashSet::new(),
        heard: Default::default(),
        // Discord asks for a wait of up to two seconds first.
        deletes_due: Box::pin(tokio::time::sleep(Duration::from_millis(
            rand::random_range(1..=2000),
        ))),
        unsynced: merged.unsynced,
    };
    if let Err(error) = session.connect().await {
        session.shared.kept = Some(session.tracker.take_kept());
        return Ended::Failed(error);
    }
    session.resend_reads();
    session.run(requests).await
}

/// glibc otherwise holds freed READY allocations for the entire session.
/// Trim once after parsing, before the session starts handling requests.
fn trim_startup_heap() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> std::ffi::c_int;
        }
        // SAFETY: malloc_trim only returns unused allocator pages to the OS.
        unsafe { malloc_trim(0) };
    }
}

/// How long after the first snapshot [`trim_once_settled`] trims.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const SETTLED: std::time::Duration = std::time::Duration::from_secs(15);

/// How long presences for the member list on screen gather before it shows
/// them.
const LIST_PRESENCES_TOGETHER: Duration = Duration::from_millis(150);
/// How long the member list is still before its rows are asked for: a
/// scrollbar dragged through them would fill the gateway's queue.
const MEMBER_ROWS_STILL: Duration = Duration::from_millis(150);

/// Trims again once the start has settled: what the window, the open
/// channel's history, its pictures and the member list freed while they
/// came in stays with glibc otherwise. With 100 servers, 200 DMs and 1,000
/// members on the fake Discord, this handed back 7.6 MB of the 49.5 MB of
/// private memory. Off the async threads, as malloc_trim walks every
/// arena.
fn trim_once_settled() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    tokio::spawn(async {
        tokio::time::sleep(SETTLED).await;
        let _ = tokio::task::spawn_blocking(trim_startup_heap).await;
    });
}

/// A connected session, and what it waits on.
struct Session<'a> {
    /// When it stops counting as new, for [`STALE_AFTER`].
    stale_from: Instant,
    /// Tells as the connection is lost, and as its session resumed.
    losing: watch::Receiver<bool>,
    /// The connection is lost: the wait before the window says so.
    lost: Option<Pin<Box<Sleep>>>,
    /// The network's changes, which change what's said meanwhile.
    network: watch::Receiver<u64>,
    gateway: Gateway,
    tracker: Tracker,
    shared: &'a mut Shared,
    publisher: Publisher,
    join: VoiceJoin,
    /// What of this account's voice is said again once resumed.
    said: Said,
    streams: StreamOpenings,
    searches: MemberSearches,
    acks: ReadAcks,
    /// Presences the member list on screen took in, shown together once
    /// [`LIST_PRESENCES_TOGETHER`] has passed.
    list_presences: Option<Pin<Box<Sleep>>>,
    /// Where the member list was last scrolled to, by its server and first
    /// row, asked for once it's still for [`MEMBER_ROWS_STILL`].
    member_rows: Option<(String, usize)>,
    member_rows_due: Pin<Box<Sleep>>,
    /// When the custom status ends by itself.
    status_ends: Pin<Box<Sleep>>,
    /// When the status set for a while ends, and goes back to online.
    status_lapses: Pin<Box<Sleep>>,
    /// When the soonest mute in force ends, in Unix milliseconds, and the
    /// wait for it, after which what shows muted changes by itself.
    mute_end: Option<u64>,
    mutes_end: Pin<Box<Sleep>>,
    /// When the next thread this account is in goes quiet, or its next
    /// timeout ends, in Unix milliseconds, and the wait for it, after which
    /// the thread stops listing or the timeout's limits lift.
    quiet: Option<u64>,
    quiets: Pin<Box<Sleep>>,
    /// When being away next changes the presence, in Unix milliseconds,
    /// and the wait for it.
    away_change: Option<u64>,
    away_changes: Pin<Box<Sleep>>,
    /// Discord's answers when asked for message requests' latest messages.
    previews: (mpsc::UnboundedSender<Value>, mpsc::UnboundedReceiver<Value>),
    /// Bot Accounts: the members a bot's member list is laid out from, and
    /// those asked over HTTP as they come.
    bot_members: super::botlogin_members::BotMembers,
    bot_chunks: (mpsc::UnboundedSender<Value>, mpsc::UnboundedReceiver<Value>),
    /// Those in this account's call whose server profile it asked for, by
    /// server and user, to tell bots: each asked once a session.
    asked_in_call: std::collections::HashSet<(String, String)>,
    /// Each person's last voice state, as they come alone and in batches.
    heard: voice_batch::Heard,
    /// READY's partial servers whose deletes Discord couldn't say, and the
    /// wait before asking with op 30.
    unsynced: Vec<String>,
    deletes_due: Pin<Box<Sleep>>,
}

/// Takes in what a chat window on this folder wrote of the account's own
/// notes, names, tags and Local Edits: looked for off this thread every few
/// seconds at most, as the account is published, and published again with
/// what's found.
fn follow_own_files() {
    static LOOKED: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    const EVERY: Duration = Duration::from_secs(2);
    // The tests share these, and run together.
    if cfg!(test) {
        return;
    }
    {
        let mut looked = LOOKED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if looked.is_some_and(|at| at.elapsed() < EVERY) {
            return;
        }
        *looked = Some(Instant::now());
    }
    tokio::task::spawn_blocking(|| {
        crate::local_notes::follow();
        let names = crate::local_names::follow();
        let people = crate::people_plus::follow();
        if crate::localedit::follow() || names || people {
            crate::localedit::touched();
        }
    });
}

impl Session<'_> {
    /// Asks which of each unsynced server's channels, roles, emoji and
    /// stickers exist; DELETED_ENTITY_IDS answers.
    async fn sync_deletes(&mut self) -> Result<()> {
        let mut unsynced = std::mem::take(&mut self.unsynced);
        // The server on screen first: with many, the last wait a minute.
        if let Some((shown, _)) = &self.shared.viewing {
            unsynced.sort_by_key(|guild| guild != shown);
        }
        for guild in unsynced {
            let hashes = self
                .tracker
                .servers
                .iter()
                .find(|server| server.id == guild)
                .map(|server| server.entity_hashes());
            if let Some(hashes) = hashes {
                self.gateway.request_deleted_entities(hashes).await?;
            }
        }
        Ok(())
    }

    async fn connect(&mut self) -> Result<()> {
        // This session shows the status the settings hold, as Discord's own apps do.
        self.show_presence().await?;
        self.shared.lists.publish_group(&self.tracker);
        self.ask_previews();
        self.shared
            .lists
            .connect(&self.tracker, &mut self.gateway)
            .await?;
        self.show_bot_members().await?;
        // Every server with a call going, so its statuses show as it opens.
        self.shared
            .lists
            .ask_all_busy(&self.tracker, &mut self.gateway)
            .await
    }

    /// Bot Accounts: the member list on screen, which a bot lays out from
    /// the server's members; whether its counts changed.
    async fn show_bot_members(&mut self) -> Result<bool> {
        if !self.gateway.bot() {
            return Ok(false);
        }
        self.bot_members
            .show(
                &self.tracker,
                &mut self.shared.lists,
                &mut self.gateway,
                &self.shared.api,
                &self.bot_chunks.0,
            )
            .await
    }

    async fn run(mut self, requests: &mut mpsc::UnboundedReceiver<Request>) -> Ended {
        loop {
            let done = tokio::select! {
                // Local Edits changed: the servers publish again with them.
                () = crate::localedit::changed() => {
                    self.publisher.changed();
                    Ok(())
                }
                () = changed(&mut self.losing) => {
                    if !*self.losing.borrow_and_update() {
                        self.lost = None;
                        if std::mem::take(&mut self.publisher.offline) {
                            self.publisher.changed();
                        }
                    } else if self.lost.is_none() && !self.publisher.offline {
                        self.lost = Some(Box::pin(tokio::time::sleep(UNSAID)));
                    }
                    Ok(())
                }
                () = async { if let Some(lost) = self.lost.as_mut() { lost.as_mut().await } }, if self.lost.is_some() => {
                    self.lost = None;
                    self.publisher.offline = true;
                    self.publisher.changed();
                    Ok(())
                }
                () = crate::network::changed(&mut self.network), if self.publisher.offline => {
                    self.publisher.changed();
                    Ok(())
                }
                () = self.publisher.due(), if self.publisher.stale() => {
                    self.publisher.publish(&mut self.tracker, &self.shared.lists);
                    self.quiets_changed();
                    follow_own_files();
                    Ok(())
                }
                request = requests.recv() => match request {
                    Some(request) => self.request(request).await,
                    None => {
                        // Before the gateway closes, which the last save
                        // needn't wait for.
                        if let Some(last) = self.shared.last.take() {
                            last.send(self.tracker.take_kept()).ok();
                        }
                        self.gateway.close().await;
                        return Ended::Dropped;
                    }
                },
                () = self.status_ends.as_mut(), if self.tracker.custom_status.as_ref().is_some_and(|custom| custom.expires_at_ms.is_some()) => {
                    self.tracker.custom_status = None;
                    self.publisher.changed();
                    self.show_presence().await
                }
                () = self.status_lapses.as_mut(), if self.tracker.status_until.is_some() => {
                    self.status_lapsed().await
                }
                () = changed(&mut self.shared.activity) => self.show_presence().await,
                () = changed(&mut self.shared.music) => self.show_presence().await,
                () = changed(&mut self.shared.game_running) => {
                    self.show_game_running();
                    Ok(())
                }
                () = self.away_changes.as_mut(), if self.away_change.is_some() => {
                    self.show_presence().await
                }
                () = self.quiets.as_mut(), if self.quiet.is_some() => {
                    // Published again, it waits for the next.
                    self.quiet = None;
                    self.publisher.changed();
                    Ok(())
                }
                () = self.mutes_end.as_mut(), if self.mute_end.is_some() => {
                    self.publisher.changed();
                    self.mutes_changed();
                    Ok(())
                }
                () = self.shared.lists.went_stale(), if self.shared.lists.unsent() => {
                    // The list on screen went stale without Discord sending it.
                    self.shared.lists.refresh(&mut self.gateway).await
                }
                Some(found) = self.previews.1.recv() => {
                    if self.tracker.put_previews(&found) {
                        self.publisher.changed();
                    }
                    Ok(())
                }
                Some(chunk) = self.bot_chunks.1.recv() => {
                    // Learned as a chunk off the gateway is.
                    self.tracker.apply(&Event::GuildMembersChunk, &chunk);
                    let counted = self.bot_members.chunk(&self.tracker, &mut self.shared.lists, &chunk);
                    if counted == Some(true) {
                        self.publisher.changed();
                    }
                    Ok(())
                }
                () = self.acks.send_when_due(), if self.acks.waiting() => Ok(()),
                () = async { if let Some(due) = self.list_presences.as_mut() { due.as_mut().await } }, if self.list_presences.is_some() => {
                    self.list_presences = None;
                    self.shared.lists.show_presences(&self.tracker);
                    Ok(())
                }
                () = self.member_rows_due.as_mut(), if self.member_rows.is_some() => {
                    match self.member_rows.take() {
                        Some((guild, first)) => {
                            self.shared.lists.scrolled(&mut self.gateway, &guild, first).await
                        }
                        None => Ok(()),
                    }
                }
                Some(reply) = self.shared.asked.recv() => {
                    let _ = reply.send(self.tracker.kept_state());
                    Ok(())
                }
                () = self.deletes_due.as_mut(), if !self.unsynced.is_empty() => {
                    self.sync_deletes().await
                }
                () = self.streams.timed_out(), if self.streams.waiting() => Ok(()),
                () = self.join.timed_out(), if self.join.waiting() => Ok(()),
                event = self.gateway.next() => match event {
                    Ok(event) => self.event(event).await,
                    Err(error) => {
                        self.join.fail("Discord disconnected while joining voice.");
                        self.streams.fail("Discord disconnected while opening the stream.");
                        Err(error)
                    }
                },
            };
            if let Err(error) = done {
                // What the next IDENTIFY tells Discord.
                self.shared.kept = Some(self.tracker.take_kept());
                return Ended::Failed(error);
            }
        }
    }

    /// Acts on a request from the handle; an error ends the session.
    async fn request(&mut self, request: Request) -> Result<()> {
        let gateway = &mut self.gateway;
        match request {
            Request::Join {
                guild,
                channel,
                mute,
                deaf,
                reply,
            } => {
                // Asked now, it would join once the session resumes, long
                // after whoever asked was told it failed.
                if gateway.is_lost() {
                    let _ = reply.send(Err(anyhow!(
                        "Discord isn't connected right now. Try again in a moment."
                    )));
                    return Ok(());
                }
                crate::voice_regions::refresh();
                let (mute, deaf) = crate::client::shown_voice(mute, deaf);
                let sent = gateway
                    .update_voice_state(server(&guild), Some(&channel), mute, deaf, false)
                    .await;
                self.said.voice(Voice {
                    guild: guild.clone(),
                    channel: Some(channel.clone()),
                    mute,
                    deaf,
                    video: false,
                });
                self.join.start(guild, channel, reply);
                sent
            }
            Request::Leave { guild } => {
                // A call there on another client stays: no channel would
                // take it out of that one too.
                if !self.join.leave(&guild) && !self.tracker.in_voice_here(&guild) {
                    self.said.left(guild);
                    return Ok(());
                }
                self.said.voice(Voice {
                    guild: guild.clone(),
                    channel: None,
                    mute: false,
                    deaf: false,
                    video: false,
                });
                gateway
                    .update_voice_state(server(&guild), None, false, false, false)
                    .await
            }
            Request::SelfState {
                guild,
                channel,
                mute,
                deaf,
                video,
            } => {
                let (mute, deaf) = crate::client::shown_voice(mute, deaf);
                let video = crate::client::shown_video(video);
                let Some(channel) = self.join.place(&self.tracker, &guild, channel) else {
                    return Ok(());
                };
                let voice = Voice {
                    guild: guild.clone(),
                    channel: Some(channel.clone()),
                    mute,
                    deaf,
                    video,
                };
                // Said already: once more changes nothing, but names a
                // channel a bot may be moving this account out of right now.
                if self
                    .said
                    .already(&voice, &self.tracker, self.join.asks_in(&guild))
                {
                    return Ok(());
                }
                self.said.voice(voice);
                gateway
                    .update_voice_state(server(&guild), Some(&channel), mute, deaf, video)
                    .await
            }
            // It opens once it lists, so it lists as on screen already.
            Request::OpenThread {
                guild,
                id,
                thread,
                beside,
            } => {
                if let Some(thread) = &thread {
                    self.tracker.put_thread(&guild, thread);
                }
                if beside {
                    self.tracker.beside(Some(&id));
                    self.shared.beside = Some((guild, id));
                } else {
                    self.tracker.view(&guild, Some(&id));
                    self.shared.viewing = Some((guild, id));
                }
                self.publisher.changed();
                Ok(())
            }
            Request::PutDm { channel } => {
                if self.tracker.apply(&Event::ChannelCreate, &channel) {
                    self.publisher.changed();
                }
                Ok(())
            }
            Request::Events { guild, events } => {
                if self.tracker.put_events(&guild, events) {
                    self.publisher.changed();
                }
                Ok(())
            }
            Request::Beside { guild, thread } => {
                if self.tracker.beside(thread.as_deref()) {
                    self.publisher.changed();
                }
                self.shared.beside = thread.map(|thread| (guild, thread));
                Ok(())
            }
            Request::Peek { guild } => self.shared.lists.peek(gateway, guild).await,
            Request::Hear { guilds } => self.shared.lists.hear(gateway, guilds).await,
            Request::ScrollMembers { guild, first } => {
                self.member_rows = Some((guild, first));
                self.member_rows_due
                    .as_mut()
                    .reset(tokio::time::Instant::now() + MEMBER_ROWS_STILL);
                Ok(())
            }
            Request::View { guild, channel } => {
                self.shared.viewing = channel.clone().map(|channel| (guild.clone(), channel));
                let threads = self.tracker.view(&guild, channel.as_deref());
                let channel = channel.map(|channel| self.tracker.listed_channel(&guild, channel));
                let listed = self
                    .shared
                    .lists
                    .view(&self.tracker, gateway, guild, channel)
                    .await?;
                let listed = self.show_bot_members().await? || listed;
                if listed || threads {
                    self.publisher.changed();
                }
                Ok(())
            }
            Request::MarkRead {
                guild,
                channel,
                sync,
            } => {
                if let Some(message) = self.tracker.unreads.mark_read(&guild, &channel) {
                    self.tracker.marks_changed();
                    self.publisher.changed();
                    if sync {
                        // Held until Discord answers: the connection may be
                        // lost for longer than its tries.
                        self.shared
                            .unsent_reads
                            .hold(&self.tracker.me, &guild, &channel, &message);
                        self.acks.read(channel, message);
                    }
                }
                Ok(())
            }
            Request::MarkUnread {
                channel,
                last,
                mentions,
                sync,
            } => {
                self.tracker.unreads.mark_unread(&channel, last, mentions);
                self.tracker.marks_changed();
                self.publisher.changed();
                // A read on its way would read it again.
                self.acks.forget(&channel);
                self.shared.unsent_reads.forget(&channel);
                if sync {
                    let unsent = self.shared.unsent_reads.clone();
                    unsent.hold_unread(&self.tracker.me, &channel, last, mentions);
                    let api = self.shared.api.clone();
                    tokio::spawn(async move { unsent.send_unread(&api, &channel).await });
                }
                Ok(())
            }
            Request::GoLive {
                guild,
                channel,
                reply,
            } => {
                self.said.stream(None);
                self.streams
                    .go_live(gateway, &self.tracker, guild, channel, reply)
                    .await
            }
            Request::Watch { stream_key, reply } => {
                self.streams
                    .watch(gateway, &self.tracker, stream_key, reply)
                    .await
            }
            Request::EndStream { stream_key } => {
                let own = crate::stream::parse(&stream_key)
                    .is_some_and(|(.., user)| user == self.tracker.me);
                if own {
                    self.said.stream(Some(&stream_key));
                }
                self.streams.end(gateway, &stream_key).await
            }
            Request::PauseStream { stream_key, paused } => {
                gateway.pause_stream(&stream_key, paused).await
            }
            Request::CustomStatus(custom) => {
                // The settings update that follows says the same; this
                // shows it without waiting.
                self.tracker.custom_status = custom;
                self.publisher.changed();
                self.custom_status_changed();
                self.show_presence().await
            }
            Request::Place {
                guild,
                placements,
                reply,
            } => {
                let was = self.tracker.place(&guild, &placements);
                if let Some(reply) = reply {
                    let _ = reply.send(was);
                }
                self.publisher.changed();
                Ok(())
            }
            Request::Status(status, ends) => {
                self.tracker.status = status;
                self.tracker.status_until = ends;
                self.custom_status_changed();
                self.publisher.changed();
                self.show_presence().await
            }
            Request::Inactive(since, show_idle) => {
                self.shared.inactive = since.map(|since| (since, show_idle));
                self.show_presence().await
            }
            Request::ShowGame(shown) => {
                // As with the status, the settings update that follows agrees.
                self.tracker.show_game = shown;
                self.publisher.changed();
                self.show_presence().await
            }
            Request::ServerList { change, saves } => {
                if let Some(list) = self.tracker.change_server_list(&change) {
                    self.publisher.changed();
                    saves.send_replace(Some(list));
                }
                Ok(())
            }
            Request::Favorites(favorites) => {
                self.tracker.set_favorites(favorites);
                self.publisher.changed();
                Ok(())
            }
            Request::UnlistedReads(reply) => {
                let _ = reply.send(self.tracker.unlisted_reads());
                Ok(())
            }
            Request::NewestMessages { guild, reply } => {
                let _ = reply.send(self.tracker.newest_messages(&guild));
                Ok(())
            }
            Request::Session(reply) => {
                let _ = reply.send(self.tracker.session.clone());
                Ok(())
            }
            Request::Soundboard { guilds } => gateway.request_soundboard_sounds(&guilds).await,
            Request::Search {
                guild,
                query,
                reply,
            } => self.searches.start(gateway, &guild, &query, reply).await,
            Request::Harvest {
                guild,
                query,
                reply,
            } => self.searches.harvest(gateway, &guild, &query, reply).await,
            Request::ListRows {
                guild,
                channel,
                from,
                reply,
            } => {
                self.searches
                    .rows(gateway, &guild, &channel, from, reply)
                    .await
            }
            Request::SearchPeople { query, reply } => {
                let guilds: Vec<String> = self
                    .tracker
                    .servers
                    .iter()
                    .map(|server| server.id.clone())
                    .filter(|guild| !gateway.members_held(guild))
                    .collect();
                self.searches.people(gateway, &guilds, &query, reply).await
            }
            Request::Members {
                guild,
                users,
                reply,
            } => {
                // Discord answers at most 100 users per request; a reply
                // waits for the first hundred. Without one, the first hundred
                // go with the rest.
                let mut chunks = users.chunks(100);
                if let Some(reply) = reply
                    && let Some(users) = chunks.next()
                {
                    self.searches.members(gateway, &guild, users, reply).await?;
                }
                for users in chunks {
                    gateway.request_members(&guild, users, None).await?;
                }
                Ok(())
            }
        }
    }

    /// Gives an answer only this account sees the server of its channel,
    /// which Discord may leave off it, so it isn't taken for a DM's.
    fn place_ephemeral(&self, dispatch: &mut Dispatch) {
        let data = &mut dispatch.data;
        if !matches!(dispatch.event, Event::MessageCreate | Event::MessageUpdate)
            || !data["guild_id"].is_null()
            || data["flags"].as_u64().unwrap_or_default() & message::EPHEMERAL == 0
        {
            return;
        }
        let channel = data["channel_id"].as_str().unwrap_or_default();
        let guild = self
            .tracker
            .servers
            .iter()
            .find(|server| server.channel(channel).is_some())
            .map(|server| Value::from(server.id.as_str()));
        if let (Some(guild), Some(data)) = (guild, data.as_object_mut()) {
            data.insert("guild_id".into(), guild);
        }
    }

    /// This account's nickname in a server whose GUILD_MEMBER_UPDATE for it
    /// this is, before the update takes it in.
    fn nick_before(&self, event: &Event, data: &Value) -> Option<Option<String>> {
        let me = self.tracker.me.as_str();
        if *event != Event::GuildMemberUpdate
            || me.is_empty()
            || data["user"]["id"].as_str() != Some(me)
        {
            return None;
        }
        let guild = data["guild_id"].as_str()?;
        let names = self
            .shared
            .names
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Some(names.nickname(guild, me).map(str::to_owned))
    }

    /// A custom typing indicator's emojis in a server, as Discord's client
    /// shows them: one from elsewhere shows only where its owner may use
    /// external emojis in the channel (a thread's, its parent's); without,
    /// the line keeps its word and drops the emojis.
    fn external_typing_emojis(
        &self,
        guild: &str,
        channel: &str,
        user: &str,
        style: &mut crate::typing_style::TypingStyle,
        data: &Value,
    ) {
        let Some(server) = self
            .tracker
            .servers
            .iter()
            .find(|server| server.id == guild)
        else {
            return;
        };
        let Some(channel) = server.channel(channel) else {
            return;
        };
        let roles: Vec<String> = data["member"]["roles"]
            .as_array()
            .map(|roles| {
                roles
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        server.hide_external_typing_emojis(style, channel, user, &roles);
    }

    /// Anti Nickname Change: sets this account's nickname back to `before`
    /// when someone else changed it, where it may change its own.
    fn keep_nickname(&self, data: &Value, before: Option<String>) {
        let Some(guild) = data["guild_id"].as_str() else {
            return;
        };
        let roles: Vec<String> = data["roles"]
            .as_array()
            .map(|roles| {
                roles
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let wanted = ready::permission::CHANGE_NICKNAME | ready::permission::MANAGE_NICKNAMES;
        let may = self
            .tracker
            .servers
            .iter()
            .find(|server| server.id == guild)
            .is_some_and(|server| {
                server.server_permissions(&self.tracker.me, &roles) & wanted != 0
            });
        let after = data["nick"].as_str();
        let Some(nick) = super::keep_nick::restore(guild, before.as_deref(), after, may) else {
            return;
        };
        tracing::info!("Anti Nickname Change: setting this account's nickname back");
        let (api, guild) = (self.shared.api.clone(), guild.to_owned());
        tokio::spawn(async move {
            let nick = nick.unwrap_or_default();
            if let Err(error) = api.set_member_nick(&guild, None, &nick).await {
                super::keep_nick::forget(&guild);
                tracing::warn!(%error, "Anti Nickname Change: could not set the nickname back");
            }
        });
    }

    /// Says again what of this account's voice was lost with the connection
    /// that died, the session resumed: see [`Said`].
    async fn voice_again(&mut self) -> Result<()> {
        if let Some(voice) = self.said.voice_missed(&self.tracker, self.join.waiting()) {
            tracing::info!("telling Discord again of this account's voice");
            self.gateway
                .update_voice_state(
                    server(&voice.guild),
                    voice.channel.as_deref(),
                    voice.mute,
                    voice.deaf,
                    voice.video,
                )
                .await?;
        }
        if let Some(key) = self.said.stream_missed(&self.tracker) {
            tracing::info!("telling Discord again that this account's stream ended");
            self.gateway.delete_stream(&key).await?;
        }
        Ok(())
    }

    /// New Server Settings: sets those chosen in a server just joined.
    fn new_server_settings(&self, guild: String, body: Value) {
        tracing::info!("New Server Settings: setting a joined server's notifications");
        let api = self.shared.api.clone();
        tokio::spawn(async move {
            if let Err(error) = api.guild_settings(&guild, &body).await {
                tracing::warn!(%error, "New Server Settings: could not set them");
            }
        });
    }

    /// Takes in a dispatched event; an error ends the session. A batch of
    /// voice states is taken in one by one, before a snapshot shows any.
    async fn event(&mut self, dispatch: Dispatch) -> Result<()> {
        if dispatch.event != Event::VoiceStateUpdateBatch {
            return self.one_event(dispatch, false).await;
        }
        // Custom plug-ins that hear all of the gateway get it as it came too.
        crate::plugin_feed::set_me(&self.tracker.me);
        crate::plugin_feed::push(dispatch.event.name(), &dispatch.data);
        for data in voice_batch::expand(&dispatch.data, &self.tracker.me) {
            let event = Event::VoiceStateUpdate;
            self.one_event(Dispatch { event, data }, true).await?;
        }
        Ok(())
    }

    /// Takes in one event, a voice state perhaps `batched` with others.
    async fn one_event(&mut self, mut dispatch: Dispatch, batched: bool) -> Result<()> {
        self.place_ephemeral(&mut dispatch);
        let (event, data) = (&dispatch.event, &dispatch.data);
        // A server update that no join or stream waits for moves one
        // under way.
        let awaited = match event {
            Event::VoiceServerUpdate => self.join.awaits(data),
            Event::StreamServerUpdate => self.streams.awaits(data),
            _ => true,
        };
        self.join.apply(&self.tracker, &dispatch);
        // Anti Nickname Change: this account's nickname in the server before
        // a change to its member takes it in.
        let nick_before = self.nick_before(event, data);
        // Risky automations: the voice channel a voice state's person was in
        // before it, so who was already there isn't taken for a join.
        let voice_before = (*event == Event::VoiceStateUpdate)
            .then(|| {
                let guild = data["guild_id"].as_str()?;
                let user = data["user_id"].as_str()?;
                self.tracker
                    .voice_channel_of(guild, user)
                    .map(str::to_owned)
            })
            .flatten();
        // A voice state that came both alone and in a batch, and is still
        // so: who tells of voice states, or counts them, had it.
        let told = *event == Event::VoiceStateUpdate
            && self.heard.again(data, batched)
            && data["user_id"].as_str().is_some_and(|user| {
                let guild = data["guild_id"].as_str().unwrap_or(ready::PRIVATE);
                self.tracker.voice_channel_of(guild, user) == data["channel_id"].as_str()
            });
        // New Server Settings: a server just joined, before the tracker
        // knows it.
        let new_server = (*event == Event::GuildCreate)
            .then(|| {
                let id = data["id"].as_str()?;
                let known = self.tracker.servers.iter().any(|server| server.id == id);
                let body = super::new_servers::body_for(data, known, &self.tracker.me, now_ms())?;
                Some((id.to_owned(), body))
            })
            .flatten();
        // Whether the tracker already took this event in, and changed.
        let mut applied = None;
        match event {
            Event::UserNoteUpdate => {
                if let Some(user) = data["id"].as_str() {
                    super::keep_note(
                        &self.shared.notes,
                        user,
                        data["note"].as_str().unwrap_or_default(),
                    );
                }
            }
            // Marked unread on another device: a read still held here
            // would read it again.
            Event::MessageAck if data["manual"] == true => {
                if let Some(channel) = data["channel_id"].as_str() {
                    self.shared.unsent_reads.forget(channel);
                }
            }
            Event::ContentInventoryInboxStale => {
                let _ = self.shared.live.send(Live::ActivityFeedStale {
                    refresh_after_ms: data["refresh_after_ms"].as_u64(),
                });
            }
            Event::PresenceUpdate => {
                if self.tracker.learn_presence_user(&data["user"]) {
                    self.shared.lists.user_changed(&self.tracker, &data["user"]);
                    let _ = self.shared.live.send(Live::Names);
                    self.publisher.changed();
                }
                if self.shared.lists.presence(data) && self.list_presences.is_none() {
                    // Presences gather a moment, so a busy server's stream of
                    // them rebuilds the list a few times a second at most.
                    self.list_presences =
                        Some(Box::pin(tokio::time::sleep(LIST_PRESENCES_TOGETHER)));
                }
                self.bot_members.note(event, data);
            }
            Event::GuildMemberAdd | Event::GuildMemberUpdate | Event::GuildMemberRemove => {
                self.bot_members.note(event, data);
            }
            Event::GuildMemberListUpdate => {
                self.searches.list_update(data);
                if self.shared.lists.update(&self.tracker, data) {
                    self.publisher.counted();
                }
            }
            Event::GuildMembersChunk | Event::RateLimited => {
                applied = self.searches.answer(&mut self.tracker, &dispatch);
                if *event == Event::RateLimited {
                    self.bot_members
                        .rate_limited(data, &self.shared.api, &self.bot_chunks.0);
                }
                // Bot Accounts: the members a bot's list asked for, once
                // the tracker learned them.
                if *event == Event::GuildMembersChunk
                    && data["nonce"]
                        .as_str()
                        .is_some_and(|nonce| nonce.starts_with(super::botlogin_members::NONCE))
                {
                    let changed = applied.unwrap_or_else(|| self.tracker.apply(event, data));
                    applied = Some(changed);
                    if self
                        .bot_members
                        .chunk(&self.tracker, &mut self.shared.lists, data)
                        == Some(true)
                    {
                        self.publisher.changed();
                    }
                }
            }
            _ => {}
        }
        // Parsed once, for the timeline and for a notification.
        let message = matches!(event, Event::MessageCreate | Event::MessageUpdate)
            .then(|| message::parse(data))
            .flatten()
            .map(Arc::new);
        // A stream refused as it's opened never began: whoever asked for it
        // gets the reason, and hears of no stream's end, which would take
        // its tile away first.
        let told = told || self.streams.refuses(&dispatch);
        let (me, session) = (&self.tracker.me, self.tracker.session.as_deref());
        for live in live_events(
            me,
            session,
            &self.shared.names,
            event,
            data,
            message.as_ref(),
        ) {
            if told {
                break;
            }
            let mut live = live;
            if let Live::Typing {
                guild: Some(guild),
                channel,
                user,
                style: Some(style),
                ..
            } = &mut live
            {
                self.external_typing_emojis(guild, channel, user, style, data);
            }
            let _ = self.shared.live.send(live);
        }
        // A message request shows its latest message.
        let previewed = match (event, &message) {
            (Event::MessageCreate, Some(message)) => self.tracker.preview(message),
            (Event::MessageUpdate, Some(message)) => self.tracker.preview_edited(message),
            (Event::MessageDelete, _) => self.tracker.unpreview(
                data["channel_id"].as_str().unwrap_or_default(),
                data["id"].as_str().unwrap_or_default(),
            ),
            _ => false,
        };
        if previewed {
            self.publisher.changed();
            // The one before the latest deleted is asked for now, not once
            // something else happens.
            if *event == Event::MessageDelete {
                self.ask_previews();
            }
        }
        // A server's message that tells of nothing only moves its unread
        // marks.
        let mut only_counts = *event == Event::GuildMemberListUpdate;
        if *event == Event::MessageCreate
            && let Some(message) = message
        {
            let verdict = self.tracker.verdict(data);
            only_counts = data["guild_id"].is_string() && !verdict.notify && !verdict.keyword;
            if verdict.notify || verdict.keyword {
                let guild = data["guild_id"].as_str().map(str::to_owned);
                let _ = self.shared.live.send(Live::Notify {
                    guild,
                    message,
                    verdict,
                });
            }
        }
        if *event == Event::MessageReactionAdd {
            crate::chat_marks::saw_reaction(data, &self.tracker.me);
            if self.tracker.notifies_reaction(data)
                && let Some((key, _)) = message::emoji(&data["emoji"])
            {
                let member = &data["member"];
                let _ = self.shared.live.send(Live::ReactionNotify {
                    guild: data["guild_id"].as_str().map(str::to_owned),
                    channel: data["channel_id"].as_str().unwrap_or_default().to_owned(),
                    user: data["user_id"].as_str().unwrap_or_default().to_owned(),
                    name: ready::member_name(member, &member["user"]).map(str::to_owned),
                    emoji: key,
                });
            }
        }
        if applied.unwrap_or_else(|| self.tracker.apply(event, data)) {
            if only_counts {
                self.publisher.counted();
            } else if only_perhaps(event, data, &self.tracker.me) {
                self.publisher.perhaps();
            } else {
                self.publisher.changed();
            }
            // The busiest events, which never change a DM or its latest
            // message, don't look for previews to ask.
            if !matches!(
                event,
                Event::PresenceUpdate
                    | Event::GuildMemberListUpdate
                    | Event::VoiceStateUpdate
                    | Event::TypingStart
                    | Event::GuildMemberUpdate
                    | Event::GuildMembersChunk
                    | Event::MessageReactionAdd
                    | Event::MessageReactionRemove
                    | Event::VoiceChannelStatusUpdate
                    | Event::SessionsReplace
            ) {
                self.ask_previews();
            }
        }
        if *event == Event::VoiceStateUpdate
            && let Some(guild) = self.said.still_in(&self.tracker)
        {
            tracing::info!("in voice after leaving it; leaving again");
            self.gateway
                .update_voice_state(server(&guild), None, false, false, false)
                .await?;
            self.said.voice(Voice {
                guild,
                channel: None,
                mute: false,
                deaf: false,
                video: false,
            });
        }
        // Who can read the channel on screen may have changed, and with it
        // which member list is the channel's.
        if matches!(event, Event::ChannelUpdate | Event::GuildRoleUpdate)
            && let Some(guild) = data["guild_id"].as_str()
            && self
                .shared
                .lists
                .readers_changed(&self.tracker, &mut self.gateway, guild)
                .await?
        {
            self.show_bot_members().await?;
            self.publisher.changed();
        }
        // A server viewed, back from an outage or joined again, is
        // subscribed to again, and says afresh when its busy voice
        // channels' calls started.
        if *event == Event::GuildCreate
            && data["unavailable"].as_bool() != Some(true)
            && let Some(guild) = data["id"].as_str()
        {
            self.shared
                .lists
                .server_back(&mut self.gateway, guild)
                .await?;
            self.shared
                .lists
                .ask_busy(&self.tracker, &mut self.gateway, guild)
                .await?;
        }
        // Those in this account's call not known in its server: their
        // member tells whether they're bots, which the call's voice
        // effects leave alone.
        if *event == Event::VoiceStateUpdate {
            if let Some((guild, users)) = self.tracker.unknown_in_call() {
                let users: Vec<String> = users
                    .into_iter()
                    .filter(|user| self.asked_in_call.insert((guild.clone(), user.clone())))
                    .collect();
                for users in users.chunks(100) {
                    self.gateway.request_members(&guild, users, None).await?;
                }
            }
            // A call starting in a server not asked yet: its statuses ahead.
            if let Some(guild) = data["guild_id"].as_str() {
                self.shared
                    .lists
                    .ask_new_call(&self.tracker, &mut self.gateway, guild)
                    .await?;
            }
        }
        // Who left goes from the member lists at once, and who joined shows
        // as Discord lists them.
        if let (Some(guild), Some(user)) = (data["guild_id"].as_str(), data["user"]["id"].as_str())
        {
            match event {
                Event::GuildMemberRemove => {
                    if self.shared.lists.member_left(&self.tracker, guild, user) {
                        self.publisher.changed();
                    }
                }
                Event::GuildMemberAdd => self.shared.lists.member_joined(guild, user),
                _ => {}
            }
        }
        self.tracker.note_own_change(event, data);
        // Names took the change in, so what shows the member follows; and
        // this account's messages its new display name and avatar.
        if matches!(
            event,
            Event::GuildMemberAdd | Event::GuildMemberUpdate | Event::GuildMemberRemove
        ) {
            self.shared.lists.member_changed(&self.tracker, data);
            let _ = self.shared.live.send(Live::Names);
        }
        // A resumed session's subscriptions go again, so the servers and the
        // member list on screen stay live.
        if *event == Event::Resumed {
            self.shared.lists.resumed(&mut self.gateway).await?;
            // What was missed came before it, the other devices' reads too.
            self.resend_reads();
            self.voice_again().await?;
        }
        if let Some(before) = nick_before {
            self.keep_nickname(data, before);
        }
        if let Some((guild, body)) = new_server {
            self.new_server_settings(guild, body);
        }
        if *event == Event::MessageCreate {
            super::auto_delete::note(data, &self.tracker.me);
        }
        // Risky automations weigh what came.
        if !told {
            super::automate::note(&self.tracker, event, data, voice_before.as_deref());
        }
        // Giveaway Joiner and Channel Bridge too.
        super::automations::note(
            &self.tracker.me,
            self.tracker.session.as_deref(),
            event,
            data,
        );
        // Custom plug-ins hear each event as it came.
        crate::plugin_feed::set_me(&self.tracker.me);
        if !told {
            crate::plugin_feed::push(event.name(), data);
        }
        // The IRC bridge and the folder mirror hear its messages (`outside_window`).
        crate::message_feed::push(event.name(), data);
        // Surveillance and Message Statistics hear it too.
        if !told {
            crate::live_watch::note(event.name(), data, &self.tracker.me);
        }
        if *event == Event::UserUpdate {
            self.shared.lists.user_changed(&self.tracker, data);
            let _ = self.shared.live.send(Live::Names);
            if data["linked_users"].is_array() {
                let _ = self.shared.live.send(Live::FamilyLinks);
            }
        }
        if !awaited && let Some(moved) = self.tracker.moved(event, data) {
            let _ = self.shared.live.send(moved);
        }
        if *event == Event::UserGuildSettingsUpdate {
            self.mutes_changed();
        }
        if *event == Event::UserSettingsProtoUpdate {
            self.custom_status_changed();
            self.show_presence().await?;
        }
        if *event == Event::UserConnectionsUpdate {
            self.ask_connections();
        }
        self.shared.lists.group_event(&self.tracker, &dispatch);
        if self.streams.waiting() {
            if self.streams.refused_watch(&self.tracker.me, &dispatch)
                && Instant::now() >= self.stale_from
            {
                self.streams.renewed();
                return Err(StaleSession.into());
            }
            if event.is_stream() {
                self.streams.apply(&self.tracker, &dispatch);
            } else if *event == Event::VoiceStateUpdate {
                // This account's voice session may be what a stream waited for.
                self.streams.voice_changed(&self.tracker);
            }
        }
        Ok(())
    }

    /// Asks Discord for the latest message of each message request that
    /// shows none, 25 at a time, as its requests list does.
    fn ask_previews(&mut self) {
        self.ask_peeks();
        let wanted = self.tracker.previews_wanted();
        if wanted.is_empty() {
            return;
        }
        let (api, found) = (self.shared.api.clone(), self.previews.0.clone());
        tokio::spawn(async move {
            for channels in wanted.chunks(25) {
                match api.request_previews(channels).await {
                    Ok(answer) => {
                        let _ = found.send(answer);
                    }
                    Err(error) => {
                        tracing::warn!(%error, "could not load message requests' messages");
                    }
                }
            }
        });
    }

    /// Message Peek: asks for the latest message of each of the latest DMs
    /// that shows none, one at a time, in the shape of the requests'
    /// supplemental data.
    fn ask_peeks(&mut self) {
        let wanted = self.tracker.peeks_wanted();
        if wanted.is_empty() {
            return;
        }
        let (api, found) = (self.shared.api.clone(), self.previews.0.clone());
        tokio::spawn(async move {
            for channel in wanted {
                match api.messages_before(&channel, None, 1).await {
                    Ok(messages) => {
                        let latest: Vec<Value> = messages
                            .into_iter()
                            .take(1)
                            .map(|message| serde_json::json!({ "message_preview": message }))
                            .collect();
                        if !latest.is_empty() {
                            let _ = found.send(Value::Array(latest));
                        }
                    }
                    Err(error) => {
                        tracing::debug!(%error, "could not load a DM's latest message");
                    }
                }
            }
        });
    }

    /// Sends the gateway this session's presence when it changed, and
    /// waits for the next time being away changes it.
    async fn show_presence(&mut self) -> Result<()> {
        let (away, next) = Away::after(
            self.shared.inactive.map(|(since, _)| since),
            self.tracker.afk_timeout,
            self.shared.inactive.is_some_and(|(_, show_idle)| show_idle),
            now_ms(),
        );
        self.away_change = next;
        self.away_changes
            .as_mut()
            .reset(Instant::now() + until(next));
        let mut presence = self.tracker.own_presence(away);
        let activity = self.shared.activity.borrow_and_update().clone();
        let activity = activity.filter(|_| self.tracker.show_game);
        self.show_playing(activity.as_deref());
        // An invisible account shares no music, as in Discord's client.
        let music = self.shared.music.borrow_and_update().clone();
        let music = music.filter(|_| self.tracker.status != "invisible");
        crate::own_activity::merge(&mut presence, activity.as_deref(), music.as_deref());
        if self.tracker.shows_here(&presence["activities"]) {
            self.publisher.changed();
        }
        if presence != self.shared.presence {
            self.gateway.update_presence(presence.clone()).await?;
            self.shared
                .lists
                .own_presence(&self.tracker, Presence::parse(&presence));
            self.shared.presence = presence;
        }
        Ok(())
    }

    /// Runs or stops what finds the game as the settings say, and shows the
    /// game played.
    fn show_playing(&mut self, activity: Option<&Value>) {
        let shown = self.tracker.show_game;
        self.shared.show_game.send_if_modified(|old| {
            let changed = *old != shown;
            *old = shown;
            changed
        });
        let playing = activity.and_then(crate::own_activity::Playing::of);
        if self.tracker.playing.as_deref() != playing.as_ref() {
            self.tracker.playing = playing.map(Arc::new);
            self.publisher.changed();
        }
        self.show_game_running();
    }

    /// Publishes whether a game plays, when that changed.
    fn show_game_running(&mut self) {
        let running = *self.shared.game_running.borrow_and_update();
        if self.tracker.game_running != running {
            self.tracker.game_running = running;
            self.publisher.changed();
        }
    }

    /// Asks Discord for the account's linked services, which changed. Until
    /// it answers, or if it can't, the links known stay.
    fn ask_connections(&self) {
        let (api, spotify) = (self.shared.api.clone(), self.shared.spotify.clone());
        let (me, live) = (self.tracker.me.clone(), self.shared.live.clone());
        tokio::spawn(async move {
            match api.connections().await {
                Ok(connections) => {
                    let _ = live.send(Live::Connections(crate::connections::connections(
                        &connections,
                    )));
                    spotify.send_if_modified(|accounts| accounts.keep(&me, &connections));
                }
                Err(error) => tracing::warn!(%error, "could not load the account's connections"),
            }
        });
    }

    /// Waits for the custom status as it is now to end by itself.
    /// Also waits for a status set for a while to end.
    fn custom_status_changed(&mut self) {
        self.status_ends
            .as_mut()
            .reset(Instant::now() + status_left(&self.tracker));
        self.status_lapses
            .as_mut()
            .reset(Instant::now() + until(self.tracker.status_until));
    }

    /// A status set for a while ended: as in Discord's client, it goes back
    /// to online, shown at once and kept in the settings, everywhere the
    /// account is signed in.
    async fn status_lapsed(&mut self) -> Result<()> {
        self.tracker.status_until = None;
        self.tracker.status = "online".into();
        self.publisher.changed();
        if let Some(current) = self.tracker.status_settings.clone() {
            let written = settings::write_status(&current, "online", now_ms());
            let api = self.shared.api.clone();
            tokio::spawn(async move {
                if let Err(error) = api
                    .set_user_settings(&settings::encode_status(&written))
                    .await
                {
                    tracing::warn!(error = format!("{error:#}"), "could not end the status");
                }
            });
        }
        self.show_presence().await
    }
}

/// Waits for `value` to change. A stopped sender, such as an activity
/// bridge's, must not spin the session loop.
async fn changed<T>(value: &mut watch::Receiver<T>) {
    if value.changed().await.is_ok() {
        return;
    }
    std::future::pending::<()>().await;
}

impl Session<'_> {
    /// Waits for the soonest mute in force now to end. The wait is set
    /// again even for the same end, since one that elapsed would otherwise
    /// end at once each time it's polled.
    fn mutes_changed(&mut self) {
        self.mute_end = self.tracker.unreads.next_mute_end();
        self.mutes_end
            .as_mut()
            .reset(Instant::now() + until(self.mute_end));
    }
}

impl Session<'_> {
    /// Tells Discord again of the channels marked unread that it hasn't
    /// answered for. What READY says of them is from before: they're unread
    /// here again, with the mentions that came since.
    fn resend_unread(&mut self) {
        for (channel, last, mentions) in self.shared.unsent_reads.marked_unread(&self.tracker.me) {
            let mentions = match self.tracker.unreads.read_mark(&channel) {
                Some((read, since)) if read > last => mentions.saturating_add(since),
                Some((read, now)) if read == last => now,
                _ => mentions,
            };
            self.tracker.unreads.mark_unread(&channel, last, mentions);
            self.tracker.marks_changed();
            self.publisher.changed();
            let unsent = self.shared.unsent_reads.clone();
            unsent.hold_unread(&self.tracker.me, &channel, last, mentions);
            let api = self.shared.api.clone();
            tokio::spawn(async move { unsent.send_unread(&api, &channel).await });
        }
    }

    /// Acknowledges again the reads Discord hasn't answered, held on until
    /// it does, and what was marked unread.
    fn resend_reads(&mut self) {
        self.resend_unread();
        let unsent = self.shared.unsent_reads.take(&self.tracker.me);
        for (guild, channel, message) in unsent {
            // One read further on another device meanwhile stays there.
            let last = self.tracker.unreads.last_read(&guild, &channel);
            if message.parse().is_ok_and(|read: u64| read >= last) {
                self.shared
                    .unsent_reads
                    .hold(&self.tracker.me, &guild, &channel, &message);
                self.acks.read(channel, message);
            }
        }
    }

    /// Waits for the next thread to go quiet or timeout to end, once a
    /// snapshot is out. The wait is set only when its end moves.
    fn quiets_changed(&mut self) {
        let quiet = self.tracker.next_quiet(now_ms());
        if quiet != self.quiet {
            self.quiet = quiet;
            self.quiets.as_mut().reset(Instant::now() + until(quiet));
        }
    }
}

/// How long until `at`, in Unix milliseconds; long when there's no `at`, or
/// when it's later still: a timer's clock ends before Discord's numbers do.
fn until(at: Option<u64>) -> Duration {
    const LONG: Duration = Duration::from_secs(86_400 * 365);
    at.map_or(LONG, |at| {
        Duration::from_millis(at.saturating_sub(now_ms())).min(LONG)
    })
}

/// How long until the custom status ends by itself; long when it doesn't.
fn status_left(tracker: &Tracker) -> Duration {
    until(
        tracker
            .custom_status
            .as_ref()
            .and_then(|custom| custom.expires_at_ms),
    )
}

/// Whether an event the tracker took in often changes nothing shown: a
/// passive update, a voice state said again, or a member's change of what
/// no list or message shows. This account's own member goes out whatever it
/// was.
fn only_perhaps(event: &Event, data: &Value, me: &str) -> bool {
    match event {
        // Members asked for, most of whom show nowhere or are known already.
        Event::PassiveUpdateV1
        | Event::PassiveUpdateV2
        | Event::VoiceStateUpdate
        | Event::GuildMembersChunk => true,
        Event::GuildMemberUpdate => data["user"]["id"] != me,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use futures_util::{SinkExt, StreamExt};
    use serde_json::json;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
        time::timeout,
    };
    use tokio_tungstenite::{WebSocketStream, accept_async, tungstenite::Message};

    use super::*;
    use crate::spotify::Accounts;

    const WAIT: Duration = Duration::from_secs(10);

    /// The activities of the next presence this session sends Discord.
    async fn sent_activities(peer: &mut WebSocketStream<TcpStream>) -> Value {
        loop {
            let message = timeout(WAIT, peer.next()).await.unwrap().unwrap().unwrap();
            if let Message::Text(text) = message {
                let mut command: Value = serde_json::from_str(text.as_str()).unwrap();
                if command["op"] == 3 {
                    return command["d"]["activities"].take();
                }
            }
        }
    }

    async fn dispatch(
        peer: &mut WebSocketStream<TcpStream>,
        sequence: u64,
        name: &str,
        data: Value,
    ) {
        let dispatch = json!({"op": 0, "s": sequence, "t": name, "d": data});
        peer.send(Message::text(dispatch.to_string()))
            .await
            .unwrap();
    }

    /// Only the wait Discord asks for before a new IDENTIFY has a connection
    /// open within it; the backoff after a failure holds back connecting too.
    #[test]
    fn a_connection_opens_ahead_only_after_discord_ended_the_session() {
        let ended = anyhow::Error::new(Invalidated);
        let wait = Duration::from_millis(4_200);
        assert_eq!(
            opens_ahead(&ended, wait),
            Some(Duration::from_millis(3_200))
        );
        assert_eq!(
            opens_ahead(&ended, Duration::from_millis(400)),
            Some(Duration::ZERO)
        );
        assert_eq!(opens_ahead(&anyhow!("lost"), wait), None);
        assert_eq!(opens_ahead(&TooManyIdentifies.into(), wait), None);
        let closed = Closed {
            code: 4000,
            reason: String::new(),
        };
        assert_eq!(opens_ahead(&closed.into(), wait), None);
    }

    /// A timeout or a status that ends beyond what a timer counts to
    /// panicked, and the session with it.
    #[test]
    fn an_end_too_far_for_a_timer_waits_a_year() {
        let year = Duration::from_secs(86_400 * 365);
        assert_eq!(until(None), year);
        assert_eq!(until(Some(u64::MAX)), year);
        assert_eq!(until(Some(1)), Duration::ZERO, "past");
    }

    /// Waits until this session asks for the member list of channel 11.
    async fn list_asked(peer: &mut WebSocketStream<TcpStream>) {
        loop {
            let message = timeout(WAIT, peer.next()).await.unwrap().unwrap().unwrap();
            if let Message::Text(text) = message {
                let command: Value = serde_json::from_str(text.as_str()).unwrap();
                if command["op"] == 37
                    && command["d"]["subscriptions"]["10"]["channels"]["11"].is_array()
                {
                    return;
                }
            }
        }
    }

    /// Discord's id for a channel's member list follows who can read it: a
    /// channel made private while on screen kept its old list, which took in
    /// no update any more.
    #[tokio::test]
    async fn a_channel_made_private_on_screen_shows_its_new_member_list() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let presence = json!({"status": "online", "since": 0, "activities": [], "afk": false});
        let guild = |channel: &Value| {
            json!({
                "id": "10", "properties": {"name": "Test"},
                "roles": [{"id": "10", "name": "@everyone", "permissions": "1024"}],
                "channels": [channel],
            })
        };
        let open = json!({"id": "11", "guild_id": "10", "name": "general", "type": 0});
        let mut private = open.clone();
        private["permission_overwrites"] = json!([
            {"id": "10", "type": 0, "allow": "0", "deny": "1024"},
            {"id": "7", "type": 1, "allow": "1024", "deny": "0"},
        ]);
        let ready = json!({
            "session_id": "mine",
            "user": {"id": "7", "username": "me"},
            "guilds": [guild(&open)],
        });
        let (connected, mut peer) =
            tokio::join!(Gateway::connect_at(&url, presence.clone()), async {
                let (stream, _) = listener.accept().await.unwrap();
                let mut peer = accept_async(stream).await.unwrap();
                let hello = json!({"op": 10, "d": {"heartbeat_interval": 45_000}});
                peer.send(Message::text(hello.to_string())).await.unwrap();
                // The identify.
                peer.next().await.unwrap().unwrap();
                dispatch(&mut peer, 1, "READY", ready).await;
                peer
            });
        let (gateway, ready) = connected.unwrap();
        let mut api = Api::anonymous().unwrap();
        // Nothing here asks Discord anything; nobody would answer.
        api.base = "http://127.0.0.1:9".into();
        let (live, mut shown) = broadcast::channel(64);
        let names = Arc::new(RwLock::new(Names::default()));
        let (_game, activity) = watch::channel(None);
        let (_music, music) = watch::channel(None);
        let mut shared = Shared {
            snapshots: watch::channel(Arc::new(Snapshot::default())).0,
            live: live.clone(),
            names: names.clone(),
            notes: super::super::Notes::default(),
            api: Arc::new(api),
            lists: MemberLists::new(vec![], live, names, Presence::Online),
            presence,
            activity,
            game_running: watch::channel(false).1,
            show_game: watch::channel(true).0,
            music,
            spotify: watch::channel(Accounts::default()).0,
            inactive: None,
            viewing: None,
            beside: None,
            kept: None,
            unsent_reads: UnsentReads::default(),
            asked: mpsc::unbounded_channel().1,
            last: None,
        };
        let (requests, mut received) = mpsc::unbounded_channel();
        let session = tokio::spawn(async move {
            connected_session(gateway, ready, &mut received, &mut shared).await;
        });
        requests
            .send(Request::View {
                guild: "10".into(),
                channel: Some("11".into()),
            })
            .unwrap();
        list_asked(&mut peer).await;
        let sync = |id: &str, user: &str| {
            json!({"guild_id": "10", "id": id, "member_count": 1, "online_count": 1,
            "groups": [{"id": "online", "count": 1}],
            "ops": [{"op": "SYNC", "range": [0, 99], "items": [
                {"group": {"id": "online", "count": 1}},
                {"member": {"user": {"id": user, "username": user}, "roles": []}},
            ]}]})
        };
        let mut listed = async |user: &str| {
            loop {
                let live = timeout(WAIT, shown.recv()).await.unwrap().unwrap();
                if let Live::Members { members, .. } = live
                    && members.iter().any(|member| member.user_id == user)
                {
                    return members.len();
                }
            }
        };
        dispatch(
            &mut peer,
            2,
            "GUILD_MEMBER_LIST_UPDATE",
            sync("everyone", "2"),
        )
        .await;
        assert_eq!(listed("2").await, 1);

        let readers = ready::server(&guild(&private)).unwrap().readers("11");
        assert_ne!(readers, "everyone");
        dispatch(&mut peer, 3, "CHANNEL_UPDATE", private).await;
        list_asked(&mut peer).await;
        dispatch(
            &mut peer,
            4,
            "GUILD_MEMBER_LIST_UPDATE",
            sync(&readers, "7"),
        )
        .await;
        assert_eq!(listed("7").await, 1, "the new list alone");

        session.abort();
    }

    /// The first line of the next request that comes to `http`, and its
    /// connection.
    async fn asked(http: &TcpListener) -> (TcpStream, String) {
        let (mut socket, _) = timeout(WAIT, http.accept()).await.unwrap().unwrap();
        let mut read = vec![];
        while !read.windows(4).any(|end| end == b"\r\n\r\n") {
            let mut chunk = [0; 4096];
            let got = timeout(WAIT, socket.read(&mut chunk))
                .await
                .unwrap()
                .unwrap();
            assert!(got > 0, "the request was cut short");
            read.extend_from_slice(&chunk[..got]);
        }
        let read = String::from_utf8_lossy(&read);
        (socket, read.lines().next().unwrap_or_default().to_owned())
    }

    /// A channel read with the network gone was acknowledged once, in vain,
    /// and stayed unread on the account's other devices.
    #[tokio::test]
    async fn a_read_made_offline_goes_once_connected() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let presence = json!({"status": "online", "since": 0, "activities": [], "afk": false});
        let ready = json!({
            "session_id": "mine",
            "user": {"id": "7", "username": "me"},
            "guilds": [{
                "id": "10", "properties": {"name": "Test"},
                "roles": [{"id": "10", "name": "@everyone", "permissions": "1024"}],
                "channels": [
                    {"id": "11", "name": "general", "type": 0, "last_message_id": "900"},
                    {"id": "12", "name": "other", "type": 0, "last_message_id": "900"},
                    {"id": "13", "name": "later", "type": 0, "last_message_id": "900"},
                ],
            }],
            "read_state": {"entries": [
                {"id": "11", "last_message_id": "500", "mention_count": 0},
                {"id": "12", "last_message_id": "900", "mention_count": 0},
                {"id": "13", "last_message_id": "900", "mention_count": 0},
            ]},
        });
        let http = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut api = Api::anonymous().unwrap();
        api.base = format!("http://{}", http.local_addr().unwrap());
        let (live, _) = broadcast::channel(16);
        let names = Arc::new(RwLock::new(Names::default()));
        let (_game, activity) = watch::channel(None);
        let (_music, music) = watch::channel(None);
        let mut shared = Shared {
            snapshots: watch::channel(Arc::new(Snapshot {
                user_id: Some("7".into()),
                ..Default::default()
            }))
            .0,
            live: live.clone(),
            names: names.clone(),
            notes: super::super::Notes::default(),
            api: Arc::new(api),
            lists: MemberLists::new(vec![], live, names, Presence::Online),
            presence: presence.clone(),
            activity,
            game_running: watch::channel(false).1,
            show_game: watch::channel(true).0,
            music,
            spotify: watch::channel(Accounts::default()).0,
            inactive: None,
            viewing: None,
            beside: None,
            kept: Some(ClientState {
                unreads: crate::unread::Unreads::from_ready(&ready),
                ..Default::default()
            }),
            unsent_reads: UnsentReads::default(),
            asked: mpsc::unbounded_channel().1,
            last: None,
        };
        // Read further on another device than it was here.
        shared.unsent_reads.hold("7", "10", "12", "600");
        let read = Request::MarkRead {
            guild: "10".into(),
            channel: "11".into(),
            sync: true,
        };
        refuse(read, &mut shared);
        // The network drops it without an answer.
        let (lost, line) = asked(&http).await;
        assert!(line.starts_with("POST /channels/11/messages/900/ack "));
        drop(lost);
        // Nor does it take one marked unread, which READY has read.
        let unread = Request::MarkUnread {
            channel: "13".into(),
            last: 400,
            mentions: 1,
            sync: true,
        };
        refuse(unread, &mut shared);
        let (lost, line) = asked(&http).await;
        assert!(line.starts_with("POST /channels/13/messages/400/ack "));
        drop(lost);
        let mut snapshots = shared.snapshots.subscribe();

        let (connected, _peer) = tokio::join!(Gateway::connect_at(&url, presence), async {
            let (stream, _) = listener.accept().await.unwrap();
            let mut peer = accept_async(stream).await.unwrap();
            let hello = json!({"op": 10, "d": {"heartbeat_interval": 45_000}});
            peer.send(Message::text(hello.to_string())).await.unwrap();
            // The identify.
            peer.next().await.unwrap().unwrap();
            dispatch(&mut peer, 1, "READY", ready).await;
            peer
        });
        let (gateway, ready) = connected.unwrap();
        let (_requests, mut received) = mpsc::unbounded_channel();
        let session = tokio::spawn(async move {
            connected_session(gateway, ready, &mut received, &mut shared).await;
        });
        // Alone, not in bulk with channel 12's older one.
        loop {
            let (_socket, line) = asked(&http).await;
            assert!(!line.contains("ack-bulk"), "{line}");
            if line.starts_with("POST /channels/11/messages/900/ack ") {
                break;
            }
        }

        // Unread again here, over what READY said.
        timeout(
            WAIT,
            snapshots.wait_for(|snapshot| {
                snapshot
                    .servers
                    .first()
                    .and_then(|server| server.channel("13"))
                    .is_some_and(|channel| channel.marks.unread && channel.marks.mentions == 1)
            }),
        )
        .await
        .unwrap()
        .unwrap();

        session.abort();
    }

    /// A read whose two tries fell in an outage the session resumed from
    /// was never acknowledged: no READY follows a resume.
    #[tokio::test]
    async fn a_read_lost_in_an_outage_goes_once_resumed() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let presence = json!({"status": "online", "since": 0, "activities": [], "afk": false});
        // Channels of its own: the tests share the reads on their way.
        let ready = json!({
            "session_id": "mine",
            "resume_gateway_url": url,
            "user": {"id": "7", "username": "me"},
            "guilds": [{
                "id": "10", "properties": {"name": "Test"},
                "roles": [{"id": "10", "name": "@everyone", "permissions": "1024"}],
                "channels": [
                    {"id": "71", "name": "general", "type": 0, "last_message_id": "900"},
                    {"id": "72", "name": "unread", "type": 0, "last_message_id": "900"},
                    {"id": "73", "name": "elsewhere", "type": 0, "last_message_id": "900"},
                ],
            }],
            "read_state": {"entries": [
                {"id": "71", "last_message_id": "500", "mention_count": 0},
                {"id": "72", "last_message_id": "500", "mention_count": 0},
                {"id": "73", "last_message_id": "500", "mention_count": 0},
            ]},
        });
        let hello = json!({"op": 10, "d": {"heartbeat_interval": 45_000}}).to_string();
        let (connected, mut peer) =
            tokio::join!(Gateway::connect_at(&url, presence.clone()), async {
                let (stream, _) = listener.accept().await.unwrap();
                let mut peer = accept_async(stream).await.unwrap();
                peer.send(Message::text(hello.clone())).await.unwrap();
                // The identify.
                peer.next().await.unwrap().unwrap();
                dispatch(&mut peer, 1, "READY", ready).await;
                peer
            });
        let (gateway, ready) = connected.unwrap();
        let http = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut api = Api::anonymous().unwrap();
        api.base = format!("http://{}", http.local_addr().unwrap());
        let (live, _) = broadcast::channel(64);
        let names = Arc::new(RwLock::new(Names::default()));
        let (_game, activity) = watch::channel(None);
        let (_music, music) = watch::channel(None);
        let mut shared = Shared {
            snapshots: watch::channel(Arc::new(Snapshot::default())).0,
            live: live.clone(),
            names: names.clone(),
            notes: super::super::Notes::default(),
            api: Arc::new(api),
            lists: MemberLists::new(vec![], live, names, Presence::Online),
            presence,
            activity,
            game_running: watch::channel(false).1,
            show_game: watch::channel(true).0,
            music,
            spotify: watch::channel(Accounts::default()).0,
            inactive: None,
            viewing: None,
            beside: None,
            kept: None,
            unsent_reads: UnsentReads::default(),
            asked: mpsc::unbounded_channel().1,
            last: None,
        };
        let (requests, mut received) = mpsc::unbounded_channel();
        let session = tokio::spawn(async move {
            connected_session(gateway, ready, &mut received, &mut shared).await;
        });

        // The network drops both tries of each, none answered.
        let mut lost = 0;
        for channel in ["71", "72", "73"] {
            let read = Request::MarkRead {
                guild: "10".into(),
                channel: channel.into(),
                sync: true,
            };
            requests.send(read).unwrap();
            let first = format!("POST /channels/{channel}/messages/900/ack ");
            // Each alone: the next is read once this one went.
            loop {
                let (_, line) = asked(&http).await;
                lost += usize::from(line.contains("/messages/900/ack "));
                if line.starts_with(&first) {
                    break;
                }
            }
        }
        while lost < 6 {
            let (_, line) = asked(&http).await;
            lost += usize::from(line.contains("/messages/900/ack "));
        }
        // One is marked unread here meanwhile, another on another device.
        let unread = Request::MarkUnread {
            channel: "72".into(),
            last: 500,
            mentions: 0,
            sync: true,
        };
        requests.send(unread).unwrap();
        loop {
            let (_, line) = asked(&http).await;
            if line.starts_with("POST /channels/72/messages/500/ack ") {
                break;
            }
        }

        drop(peer);
        let (stream, _) = timeout(WAIT, listener.accept()).await.unwrap().unwrap();
        peer = accept_async(stream).await.unwrap();
        peer.send(Message::text(hello)).await.unwrap();
        // The resume.
        let resume = timeout(WAIT, peer.next()).await.unwrap().unwrap().unwrap();
        let resume: Value = serde_json::from_str(resume.to_text().unwrap()).unwrap();
        assert_eq!(resume["op"], 6);
        let elsewhere = json!({"channel_id": "73", "message_id": "500", "mention_count": 0,
            "manual": true});
        dispatch(&mut peer, 2, "MESSAGE_ACK", elsewhere).await;
        dispatch(&mut peer, 3, "RESUMED", json!({})).await;
        // Alone, not in bulk with those marked unread.
        loop {
            let (_, line) = asked(&http).await;
            assert!(!line.contains("ack-bulk"), "{line}");
            if line.starts_with("POST /channels/71/messages/900/ack ") {
                break;
            }
        }

        session.abort();
    }

    /// The next voice state this session sends Discord.
    async fn sent_voice(peer: &mut WebSocketStream<TcpStream>) -> Value {
        loop {
            let message = timeout(WAIT, peer.next()).await.unwrap().unwrap().unwrap();
            if let Message::Text(text) = message {
                let mut command: Value = serde_json::from_str(text.as_str()).unwrap();
                if command["op"] == 4 {
                    return command["d"].take();
                }
            }
        }
    }

    /// What was muted, or a call left, on a connection already dead never
    /// reached Discord: the others heard a muted account as open, and saw
    /// one that left still there.
    #[tokio::test]
    async fn a_mute_and_a_leave_lost_in_an_outage_go_once_resumed() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let presence = json!({"status": "online", "since": 0, "activities": [], "afk": false});
        let ready = json!({
            "session_id": "mine",
            "resume_gateway_url": url,
            "user": {"id": "7", "username": "me"},
            "guilds": [{
                "id": "10", "properties": {"name": "Test"},
                "roles": [{"id": "10", "name": "@everyone", "permissions": "1024"}],
                "channels": [{"id": "11", "name": "Lounge", "type": 2}],
            }],
        });
        let hello = json!({"op": 10, "d": {"heartbeat_interval": 45_000}}).to_string();
        let (connected, mut peer) =
            tokio::join!(Gateway::connect_at(&url, presence.clone()), async {
                let (stream, _) = listener.accept().await.unwrap();
                let mut peer = accept_async(stream).await.unwrap();
                peer.send(Message::text(hello.clone())).await.unwrap();
                // The identify.
                peer.next().await.unwrap().unwrap();
                dispatch(&mut peer, 1, "READY", ready).await;
                peer
            });
        let (gateway, ready) = connected.unwrap();
        let mut api = Api::anonymous().unwrap();
        // Nothing here asks Discord anything; nobody would answer.
        api.base = "http://127.0.0.1:9".into();
        let (live, mut heard) = broadcast::channel(64);
        let names = Arc::new(RwLock::new(Names::default()));
        let (_game, activity) = watch::channel(None);
        let (_music, music) = watch::channel(None);
        let mut shared = Shared {
            snapshots: watch::channel(Arc::new(Snapshot::default())).0,
            live: live.clone(),
            names: names.clone(),
            notes: super::super::Notes::default(),
            api: Arc::new(api),
            lists: MemberLists::new(vec![], live, names, Presence::Online),
            presence,
            activity,
            game_running: watch::channel(false).1,
            show_game: watch::channel(true).0,
            music,
            spotify: watch::channel(Accounts::default()).0,
            inactive: None,
            viewing: None,
            beside: None,
            kept: None,
            unsent_reads: UnsentReads::default(),
            asked: mpsc::unbounded_channel().1,
            last: None,
        };
        let (requests, mut received) = mpsc::unbounded_channel();
        let session = tokio::spawn(async move {
            connected_session(gateway, ready, &mut received, &mut shared).await;
        });
        let state = |muted: bool| {
            json!({"guild_id": "10", "user_id": "7", "channel_id": "11",
                "session_id": "mine", "self_mute": muted, "self_deaf": false})
        };
        let resumed = async |sequence: u64| {
            let (stream, _) = timeout(WAIT, listener.accept()).await.unwrap().unwrap();
            let mut peer = accept_async(stream).await.unwrap();
            peer.send(Message::text(hello.clone())).await.unwrap();
            let resume = timeout(WAIT, peer.next()).await.unwrap().unwrap().unwrap();
            let resume: Value = serde_json::from_str(resume.to_text().unwrap()).unwrap();
            assert_eq!(resume["op"], 6);
            dispatch(&mut peer, sequence, "RESUMED", json!({})).await;
            peer
        };

        dispatch(&mut peer, 2, "VOICE_STATE_UPDATE", state(false)).await;
        // Said before Discord shows it in the call, a mute goes nowhere.
        let joined =
            async { while !matches!(heard.recv().await.unwrap(), Live::VoiceChannel { .. }) {} };
        timeout(WAIT, joined).await.unwrap();
        requests
            .send(Request::SelfState {
                guild: "10".into(),
                channel: "11".into(),
                mute: true,
                deaf: false,
                video: false,
            })
            .unwrap();
        assert_eq!(sent_voice(&mut peer).await["self_mute"], true);
        // The connection dies with it.
        drop(peer);
        let mut peer = resumed(3).await;
        let again = sent_voice(&mut peer).await;
        assert_eq!(again["channel_id"], "11");
        assert_eq!(again["self_mute"], true);

        dispatch(&mut peer, 4, "VOICE_STATE_UPDATE", state(true)).await;
        requests
            .send(Request::Leave { guild: "10".into() })
            .unwrap();
        assert!(sent_voice(&mut peer).await["channel_id"].is_null());
        drop(peer);
        let mut peer = resumed(5).await;
        assert!(sent_voice(&mut peer).await["channel_id"].is_null());

        // Left where Discord shows it nowhere, then shown there after all, as
        // when a mute crossed a moderator's disconnecting: it leaves again.
        let mut nowhere = state(true);
        nowhere["channel_id"] = Value::Null;
        dispatch(&mut peer, 6, "VOICE_STATE_UPDATE", nowhere).await;
        let left =
            async { while !matches!(heard.recv().await.unwrap(), Live::VoiceLeft { .. }) {} };
        timeout(WAIT, left).await.unwrap();
        requests
            .send(Request::Leave { guild: "10".into() })
            .unwrap();
        dispatch(&mut peer, 7, "VOICE_STATE_UPDATE", state(true)).await;
        assert!(sent_voice(&mut peer).await["channel_id"].is_null());

        // Batches go the same way, the server's id in what holds the state;
        // the same state alone after its batch isn't told again, and one
        // without a channel or a session tells nothing.
        let batch = |state: Value| json!({"guild_id": "10", "voice_states": [state]});
        let left = json!({"user_id": "7", "channel_id": null, "session_id": "mine"});
        let mut alone = left.clone();
        alone["guild_id"] = "10".into();
        let events = [
            ("VOICE_STATE_UPDATE_BATCH", batch(left)),
            ("VOICE_STATE_UPDATE", alone),
            (
                "VOICE_STATE_UPDATE_BATCH",
                batch(json!({"user_id": "7", "session_id": "mine"})),
            ),
            (
                "VOICE_STATE_UPDATE_BATCH",
                batch(json!({"user_id": "7", "channel_id": null})),
            ),
            ("VOICE_STATE_UPDATE_BATCH", batch(state(false))),
        ];
        for (sequence, (name, data)) in (8..).zip(events) {
            dispatch(&mut peer, sequence, name, data).await;
        }
        for wanted in ["in", "left", "in"] {
            let told = async {
                loop {
                    match heard.recv().await.unwrap() {
                        Live::VoiceChannel { .. } => break "in",
                        Live::VoiceLeft { .. } => break "left",
                        _ => {}
                    }
                }
            };
            assert_eq!(timeout(WAIT, told).await.unwrap(), wanted);
        }

        session.abort();
    }

    /// Over sockets, from READY's links and the song to what Discord hears.
    #[tokio::test]
    async fn the_song_joins_the_presence_and_the_links_follow_discord() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let presence = json!({"status": "online", "since": 0, "activities": [], "afk": false});
        let ready = json!({
            "session_id": "mine",
            "user": {"id": "7", "username": "me"},
            "connected_accounts": [{"type": "spotify", "id": "x", "show_activity": true}],
        });
        let (connected, mut peer) =
            tokio::join!(Gateway::connect_at(&url, presence.clone()), async {
                let (stream, _) = listener.accept().await.unwrap();
                let mut peer = accept_async(stream).await.unwrap();
                let hello = json!({"op": 10, "d": {"heartbeat_interval": 45_000}});
                peer.send(Message::text(hello.to_string())).await.unwrap();
                // The identify.
                peer.next().await.unwrap().unwrap();
                dispatch(&mut peer, 1, "READY", ready).await;
                peer
            });
        let (gateway, ready) = connected.unwrap();
        // Where the session asks for the links again.
        let http = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut api = Api::anonymous().unwrap();
        api.base = format!("http://{}", http.local_addr().unwrap());

        let (snapshots, _watcher) = watch::channel(Arc::new(Snapshot::default()));
        let (live, _) = broadcast::channel(16);
        let names = Arc::new(RwLock::new(Names::default()));
        let (_game, activity) = watch::channel(None);
        let (show_game, _shown) = watch::channel(true);
        let (music, music_seen) = watch::channel(None);
        let (spotify, mut accounts) = watch::channel(Accounts::default());
        let mut shared = Shared {
            snapshots,
            live: live.clone(),
            names: names.clone(),
            notes: super::super::Notes::default(),
            api: Arc::new(api),
            lists: MemberLists::new(vec![], live, names, Presence::Online),
            presence,
            activity,
            game_running: watch::channel(false).1,
            show_game,
            music: music_seen,
            spotify,
            inactive: None,
            viewing: None,
            beside: None,
            kept: None,
            unsent_reads: UnsentReads::default(),
            asked: mpsc::unbounded_channel().1,
            last: None,
        };
        let (requests, mut received) = mpsc::unbounded_channel();
        let session = tokio::spawn(async move {
            connected_session(gateway, ready, &mut received, &mut shared).await;
        });
        timeout(WAIT, accounts.changed()).await.unwrap().unwrap();

        let song = json!({"type": 2, "name": "Spotify", "details": "A Song"});
        music.send_replace(Some(Arc::new(song.clone())));
        let mut sent = sent_activities(&mut peer).await;
        while sent != json!([song]) {
            sent = sent_activities(&mut peer).await;
        }
        // Invisible shares none of it, as Discord's client doesn't.
        requests
            .send(Request::Status("invisible".into(), None))
            .unwrap();
        assert_eq!(sent_activities(&mut peer).await, json!([]));
        requests
            .send(Request::Status("online".into(), None))
            .unwrap();
        assert_eq!(sent_activities(&mut peer).await, json!([song]));
        // A pause takes the song out at once.
        music.send_replace(None);
        assert_eq!(sent_activities(&mut peer).await, json!([]));

        // The links changed, so Discord is asked which they are: none now.
        dispatch(&mut peer, 2, "USER_CONNECTIONS_UPDATE", json!({})).await;
        let (mut asked, _) = timeout(WAIT, http.accept()).await.unwrap().unwrap();
        let mut line = [0; 4096];
        let got = asked.read(&mut line).await.unwrap();
        assert!(String::from_utf8_lossy(&line[..got]).starts_with("GET /users/@me/connections "));
        asked
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n[]")
            .await
            .unwrap();
        timeout(WAIT, accounts.changed()).await.unwrap().unwrap();

        session.abort();
    }

    /// A session up for hours was refused a server's streams until BACKCORD
    /// was restarted: it ends, and the stream waits for the next.
    #[tokio::test]
    async fn a_stream_refused_to_an_old_session_ends_it() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let presence = json!({"status": "online", "since": 0, "activities": [], "afk": false});
        let ready = json!({
            "session_id": "mine",
            "user": {"id": "7", "username": "me"},
            "guilds": [{
                "id": "10", "properties": {"name": "Test"},
                "channels": [{"id": "11", "name": "Lounge", "type": 2, "position": 0}],
                "voice_states": [{"user_id": "7", "channel_id": "11", "session_id": "mine"}],
            }],
        });
        let (connected, mut peer) =
            tokio::join!(Gateway::connect_at(&url, presence.clone()), async {
                let (stream, _) = listener.accept().await.unwrap();
                let mut peer = accept_async(stream).await.unwrap();
                let hello = json!({"op": 10, "d": {"heartbeat_interval": 45_000}});
                peer.send(Message::text(hello.to_string())).await.unwrap();
                // The identify.
                peer.next().await.unwrap().unwrap();
                dispatch(&mut peer, 1, "READY", ready).await;
                peer
            });
        let (gateway, ready) = connected.unwrap();
        let mut api = Api::anonymous().unwrap();
        // Nothing here asks Discord anything; nobody would answer.
        api.base = "http://127.0.0.1:9".into();
        let (live, _) = broadcast::channel(64);
        let names = Arc::new(RwLock::new(Names::default()));
        let (_game, activity) = watch::channel(None);
        let (_music, music) = watch::channel(None);
        let mut shared = Shared {
            snapshots: watch::channel(Arc::new(Snapshot::default())).0,
            live: live.clone(),
            names: names.clone(),
            notes: super::super::Notes::default(),
            api: Arc::new(api),
            lists: MemberLists::new(vec![], live, names, Presence::Online),
            presence,
            activity,
            game_running: watch::channel(false).1,
            show_game: watch::channel(true).0,
            music,
            spotify: watch::channel(Accounts::default()).0,
            inactive: None,
            viewing: None,
            beside: None,
            kept: None,
            unsent_reads: UnsentReads::default(),
            asked: mpsc::unbounded_channel().1,
            last: None,
        };
        let (requests, mut received) = mpsc::unbounded_channel();
        let session = tokio::spawn(async move {
            connected_session(gateway, ready, &mut received, &mut shared).await
        });
        dispatch(
            &mut peer,
            2,
            "VOICE_STATE_UPDATE",
            json!({"guild_id": "10", "user_id": "7", "channel_id": "11", "session_id": "mine"}),
        )
        .await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        let key = "guild:10:11:2";
        let (reply, answer) = oneshot::channel();
        requests
            .send(Request::Watch {
                stream_key: key.into(),
                reply,
            })
            .ok()
            .unwrap();
        loop {
            let sent = timeout(WAIT, peer.next()).await.unwrap().unwrap().unwrap();
            let sent: Value = serde_json::from_str(sent.to_text().unwrap()).unwrap();
            if sent["op"] == 20 {
                assert_eq!(sent["d"]["stream_key"], key);
                break;
            }
        }
        dispatch(
            &mut peer,
            3,
            "STREAM_DELETE",
            json!({"stream_key": key, "unavailable": true, "reason": "unauthorized"}),
        )
        .await;
        let error = timeout(WAIT, answer).await.unwrap().unwrap().unwrap_err();
        assert!(error.is::<crate::stream::SessionRenewed>(), "{error:#}");
        let Ended::Failed(error) = timeout(WAIT, session).await.unwrap().unwrap() else {
            panic!("the session goes on");
        };
        assert!(error.is::<StaleSession>(), "{error:#}");
    }
}
