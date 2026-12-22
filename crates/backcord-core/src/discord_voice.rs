//! Discord voice: a call over BACKCORD's voice connection with its own audio, from asking
//! Discord to join until leaving.
use backcord_discord::devtools::Kind;
use std::{future::Future, path::Path, pin::Pin, sync::Arc, time::Duration};

use anyhow::{Result, bail, ensure};
use backcord_discord::{
    ready::PRIVATE,
    service::{Discord, Live, Snapshot, Status, VoiceServer},
    stream::{self, StreamServer},
    voice::{Call as DiscordCall, MOVE_GRACE, live_microphone},
};
use tokio::sync::{mpsc, watch};

use crate::{
    camera::{self, Opening},
    discord_audio::{self, Capture, Hearing, Speakers},
    discord_video::{Filming, Watching as Cameras},
    ring::{Ringer, Tone},
    soundboard::Soundboard,
    stream_worker::{self, Report, Worker},
    voice::{
        CameraPhase, Chosen, ClipNote, Command, Link, LinkStats, Participant, Phase, Quality,
        SharePhase, Sharing, State, StreamQuality, StreamStats, Watching, devices,
    },
};

/// How long the call's details show a shared screen's last report: the
/// worker sends one each second while the stream is live.
/// How often Custom Stream Preview's picture goes again while live, as
/// Discord's client sends a stream's preview.
const CUSTOM_PREVIEW_EVERY: std::time::Duration = std::time::Duration::from_secs(5 * 60);

const SENDING_STALE: Duration = Duration::from_secs(3);

/// The clips asked for in this run, which number each one's note.
static CLIPS_ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Asks the stream watched last, else this account's own, to save a clip
/// (or a screenshot, at a `.png` path) at `path`, and notes it.
fn ask_clip(
    state: &mut State,
    watches: &mut [Watch],
    share: &mut Option<Share>,
    path: std::path::PathBuf,
) {
    let number = CLIPS_ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let watched = watches
        .iter_mut()
        .rev()
        .find_map(|watch| watch.worker.as_mut().map(|(worker, _)| worker));
    let worker = match watched {
        Some(worker) => Some(worker),
        None => share.as_mut().map(|going| &mut going.worker),
    };
    state.clip = Some(if crate::clips::length() == 0 {
        ClipNote::Failed(number, "Clipping is disabled".into(), path)
    } else {
        match worker.map(|worker| worker.clip(path.clone())) {
            Some(Ok(())) => ClipNote::Saving(number, path),
            Some(Err(error)) => ClipNote::Failed(number, format!("{error:#}"), path),
            None => ClipNote::Failed(number, "Stream to Start Clipping".into(), path),
        }
    });
}

/// A stream worker saved the clip asked for last, or couldn't.
fn clipped(state: &mut State, path: Option<std::path::PathBuf>, error: Option<String>) {
    let number = state.clip.as_ref().map_or(0, ClipNote::number);
    let asked = state
        .clip
        .as_ref()
        .map(|note| note.path().to_path_buf())
        .unwrap_or_default();
    state.clip = Some(match path {
        Some(path) => ClipNote::Saved(number, path),
        None => ClipNote::Failed(number, error.unwrap_or_default(), asked),
    });
}

/// Going live: the worker capturing the screen, then the stream Discord
/// started for it.
struct Share {
    worker: Worker,
    reports: mpsc::UnboundedReceiver<Report>,
    /// The stream's key once Discord was asked to start it, so stopping ends
    /// it even before Discord answers.
    key: Option<String>,
    /// Uploading the stream's latest preview.
    preview: Option<tokio::task::JoinHandle<()>>,
    /// Tell the account's friends in the server once it's live.
    notify: bool,
}

impl Share {
    /// Starts the worker; Discord hears of the stream once there's something
    /// to show, so a cancelled dialog shares nothing.
    fn start(state: &mut State, quality: StreamQuality, notify: bool, blank: bool) -> Result<Self> {
        // Tests and screenshots share colour bars instead of a screen.
        let source = if blank {
            stream_worker::Source::Blank
        } else if std::env::var_os("BACKCORD_STREAM_TEST_PATTERN").is_some() {
            stream_worker::Source::TestPattern
        } else {
            stream_worker::Source::Screen
        };
        let (worker, frames, reports) = Worker::share(source, quality)?;
        state.sharing = Some(Sharing {
            phase: SharePhase::Choosing,
            frames: Arc::new(frames),
            viewers: vec![],
            blurred: false,
        });
        Ok(Self {
            worker,
            reports,
            key: None,
            preview: None,
            notify,
        })
    }

    /// Uploads a preview of the stream, in place of one still uploading.
    /// A failed upload is tried again a minute later, as Discord's client
    /// does, up to three times.
    fn show_preview(&mut self, discord: &Discord, thumbnail: String) {
        let Some(key) = self.key.clone() else { return };
        if let Some(older) = self.preview.take() {
            older.abort();
        }
        let discord = discord.clone();
        self.preview = Some(tokio::spawn(async move {
            for attempt in 1..=3 {
                if attempt > 1 {
                    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                }
                match discord.stream_preview(&key, &thumbnail).await {
                    Ok(()) => {
                        tracing::debug!("uploaded the stream's preview");
                        return;
                    }
                    Err(error) => {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            attempt,
                            "could not upload the stream's preview"
                        );
                    }
                }
            }
        }));
    }

    /// Ends the stream on Discord, and the worker with it.
    fn stop(self, discord: &Discord, state: &mut State) {
        if let Some(preview) = &self.preview {
            preview.abort();
        }
        if let Some(key) = &self.key {
            discord.end_stream(key);
        }
        drop(self.worker);
        if state.sharing.is_some() {
            backcord_discord::devtools::event(
                backcord_discord::devtools::Kind::Event,
                "video_stream_stopped",
                "Voice",
                &[],
            );
        }
        state.sharing = None;
    }
}

/// The next report from the share's worker, or never without a share.
async fn next_report(share: &mut Option<Share>) -> Option<Report> {
    match share {
        Some(share) => share.reports.recv().await,
        None => std::future::pending().await,
    }
}

/// Asking Discord to start the stream, once frames flow.
type Starting = Option<Pin<Box<dyn Future<Output = Result<StreamServer>>>>>;

/// Discord's answer to going live, or never while it isn't asked.
async fn started(starting: &mut Starting) -> Result<StreamServer> {
    match starting {
        Some(starting) => starting.await,
        None => std::future::pending().await,
    }
}

/// How long the join sound may wait for the sounds to come.
const JOIN_SOUND_WAIT: Duration = Duration::from_secs(10);

/// The sounds this account played, by id, and how often.
type Played = Vec<(String, backcord_discord::frecency::Uses)>;

/// What the soundboard's requests came to.
enum SoundEvent {
    /// Discord's own sounds.
    Defaults(Result<Arc<[backcord_discord::soundboard::Sound]>>),
    /// The account's favourite sounds, and those it played and how often.
    Favorites(Result<(Vec<String>, Played)>),
    /// The call's server's most played sounds.
    Top(Result<Vec<String>>),
    /// Discord didn't play a sound for the others.
    Refused(String),
    /// Discord refused to play a sound with Soundboard Everywhere on: it
    /// goes through the microphone instead, already heard here.
    ThroughMic(backcord_discord::soundboard::Sound),
    /// Where a server's sounds come from, as its preview said.
    Origin(String, crate::voice::Origin),
}

/// Joining the call: Discord's voice server, then connecting to it.
type Joining<'a> =
    Pin<Box<dyn Future<Output = Result<(VoiceServer, DiscordCall), (Step, anyhow::Error)>> + 'a>>;

/// Where joining a call failed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// Asking Discord's gateway to join, until it names a voice server.
    Asking,
    /// Connecting to that voice server.
    Connecting,
}

/// Logs why joining failed, and gives the error the call ends with, which
/// the UI shows: the gateway's own sentence, or the voice server's step.
fn join_failed(guild: &str, step: Step, error: anyhow::Error) -> anyhow::Error {
    tracing::warn!(
        error = format!("{error:#}"),
        kind = kind(guild),
        ?step,
        "could not join the Discord call"
    );
    match step {
        Step::Asking => error,
        Step::Connecting => {
            let shown = format!("Couldn't connect to Discord voice: {error}.");
            error.context(shown)
        }
    }
}

/// A server's voice channel or a DM's call, for the log.
fn kind(guild: &str) -> &'static str {
    if guild == PRIVATE { "DM" } else { "server" }
}

/// Connects to the voice server Discord assigned for `channel`.
fn connect<'a>(
    server: VoiceServer,
    guild: &'a str,
    channel: String,
    hearing: Arc<Hearing>,
) -> Joining<'a> {
    Box::pin(async move {
        match DiscordCall::connect(&server, guild, &channel, hearing).await {
            Ok(call) => Ok((server, call)),
            Err(error) => Err((Step::Connecting, error)),
        }
    })
}

/// Ringing the others for a DM call this account started: whether Discord
/// let it ring them.
type Ringing = Option<Pin<Box<dyn Future<Output = Result<bool>> + Send>>>;

/// Whether ringing worked, or never while nothing is being rung.
async fn rung(ringing: &mut Ringing) -> Result<bool> {
    match ringing {
        Some(ringing) => ringing.await,
        None => std::future::pending().await,
    }
}

/// The most streams watched at once; another takes the oldest's place.
const MAX_WATCHED: usize = 4;

/// Watching someone's stream: Discord's answer, then a worker showing it.
struct Watch {
    key: String,
    /// Whose stream it is, by Discord user id.
    user: String,
    opening: Starting,
    worker: Option<(Worker, mpsc::UnboundedReceiver<Report>)>,
}

impl Watch {
    /// Shows the streams within `limit` from now on.
    fn limit(watches: &mut [Self], limit: crate::voice::ReceiveLimit) {
        for watch in watches {
            if let Some((worker, _)) = watch.worker.as_mut()
                && let Err(error) = worker.limit(limit)
            {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "could not tell the stream worker"
                );
            }
        }
    }

    /// Plays the stream's sound at the volume chosen for it, times the
    /// speakers'.
    fn volume(watches: &mut [Self]) {
        for watching in watches {
            if let Some((worker, _)) = watching.worker.as_mut()
                && let Err(error) = worker.volume(crate::volume::heard(
                    crate::volume::Kind::Stream,
                    &watching.user,
                ))
            {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "could not tell the stream worker"
                );
            }
        }
    }

    fn start(discord: &Discord, guild: &str, channel: &str, user: &str, state: &mut State) -> Self {
        let key = stream::key(guild, channel, user);
        let name = state
            .participants
            .iter()
            .find(|person| person.id == user)
            .map_or_else(|| "Someone".into(), |person| person.user.clone());
        state.watching.push(Watching {
            user: user.to_owned(),
            name,
            opening: true,
            frames: None,
            viewers: vec![],
            quality: None,
            paused: false,
        });
        let (discord, asked) = (discord.clone(), key.clone());
        Self {
            key,
            user: user.to_owned(),
            opening: Some(Box::pin(async move { discord.watch(&asked).await })),
            worker: None,
        }
    }

    /// Shows the stream from `server`, in place of a worker showing it from
    /// the server it was on before.
    fn open(&mut self, server: &StreamServer, state: &mut State) -> Result<()> {
        self.opening = None;
        let volume = crate::volume::heard(crate::volume::Kind::Stream, &self.user);
        let (worker, frames, reports) = Worker::watch(server, state.speaker.clone(), volume)?;
        let mut worker = worker;
        let limit = crate::voice::receive_limit();
        if !limit.is_none()
            && let Err(error) = worker.limit(limit)
        {
            tracing::warn!(
                error = format!("{error:#}"),
                "could not tell the stream worker"
            );
        }
        self.worker = Some((worker, reports));
        if let Some(shown) = state
            .watching
            .iter_mut()
            .find(|shown| shown.user == self.user)
        {
            shown.frames = Some(Arc::new(frames));
        }
        Ok(())
    }

    /// Stops watching on Discord, and the worker with it.
    fn stop(self, discord: &Discord, state: &mut State) {
        discord.end_stream(&self.key);
        drop(self.worker);
        state.watching.retain(|shown| shown.user != self.user);
    }
}

/// Stops watching `user`'s stream, or every one.
fn stop_watches(
    watches: &mut Vec<Watch>,
    user: Option<&str>,
    discord: &Discord,
    state: &mut State,
) {
    let mut index = 0;
    while index < watches.len() {
        if user.is_none_or(|user| watches[index].user == user) {
            watches.remove(index).stop(discord, state);
        } else {
            index += 1;
        }
    }
}

enum WatchEvent {
    Opened(Result<StreamServer>),
    Report(Option<Report>),
}

/// The next of the watched streams' events, with which stream it's of by
/// its place; never without a watch.
async fn watch_event(watches: &mut [Watch]) -> (usize, WatchEvent) {
    if watches.is_empty() {
        return std::future::pending().await;
    }
    let events = watches
        .iter_mut()
        .enumerate()
        .map(|(index, watch)| Box::pin(async move { (index, one_watch_event(watch).await) }));
    futures_util::future::select_all(events).await.0
}

/// Discord's answer, then the worker's reports.
async fn one_watch_event(watch: &mut Watch) -> WatchEvent {
    if let Some(opening) = watch.opening.as_mut() {
        return WatchEvent::Opened(opening.await);
    }
    match watch.worker.as_mut() {
        Some((_, reports)) => WatchEvent::Report(reports.recv().await),
        None => std::future::pending().await,
    }
}

/// A Discord voice call, from asking Discord to join until leaving. Commands
/// stay responsive throughout, as in a Matrix call.
pub(crate) async fn call(
    discord: &Discord,
    guild: &str,
    channel: &str,
    state: &mut State,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    snapshots: &watch::Sender<State>,
    remembered: Option<&Path>,
) -> Result<()> {
    ensure!(
        discord_audio::AVAILABLE,
        "Discord voice has no sound on this system yet."
    );
    let mut discord_states = discord.snapshots();
    let me = discord_states.borrow().user_id.clone().unwrap_or_default();
    call_name(&discord_states.borrow(), guild, channel)
        .unwrap_or(if guild == PRIVATE {
            "Discord call"
        } else {
            "Discord voice"
        })
        .clone_into(&mut state.name);
    snapshots.send_replace(state.clone());

    backcord_discord::devtools::event(
        backcord_discord::devtools::Kind::Event,
        "join_voice_channel",
        "Voice",
        &[
            ("kind", kind(guild).to_owned()),
            ("channel_id", channel.to_owned()),
        ],
    );
    backcord_discord::devtools::event(
        backcord_discord::devtools::Kind::Network,
        "voice_connection_connecting",
        "Voice",
        &[("channel_id", channel.to_owned())],
    );
    // A SoundPad sound played outside a call isn't for this one.
    backcord_discord::soundpad::stop();
    let (ended, mut endings) = mpsc::unbounded_channel();
    let hearing = Arc::new(Hearing::new(ended));
    // From before joining, so that a move while connecting is heard.
    let mut live = discord.live();
    let mut joining: Joining<'_> = Box::pin(async {
        let server = discord
            .join(guild, channel)
            .await
            .map_err(|error| (Step::Asking, error))?;
        connect(server, guild, channel.to_owned(), hearing.clone()).await
    });
    // Where this account is, which someone such as a bot may move it from.
    let mut channel = channel.to_owned();
    let deadline = tokio::time::sleep(Duration::from_secs(35));
    tokio::pin!(deadline);
    let joined = loop {
        tokio::select! {
            biased;
            command = commands.recv() => match command {
                None | Some(Command::Leave) => {
                    noted(Kind::Event, "leave_voice_channel", &[("while", "connecting".to_owned())]);
                    discord.leave(guild);
                    return Ok(());
                }
                // Used once the call connects.
                Some(Command::Microphone(id)) => state.microphone = Some(id),
                Some(Command::Speaker(id)) => state.speaker = Some(id),
                Some(Command::Camera(id)) => state.camera = Some(id),
                Some(Command::CameraQuality(quality)) => state.camera_quality = quality,
                Some(Command::Devices) => { let _ = devices(state); }
                _ => {}
            },
            () = &mut deadline => {
                tracing::warn!(kind = kind(guild), "Discord voice took too long to connect");
                discord.leave(guild);
                bail!("Discord voice took too long to connect. Try again.");
            }
            result = &mut joining => break result,
            Ok(event) = live.recv() => match event {
                // Joined on another client meanwhile, which has the call now.
                Live::VoiceElsewhere { .. } => {
                    tracing::info!("joined voice on another client while the call connected");
                    return Ok(());
                }
                Live::VoiceChannel { guild: moved, channel: to } if moved == guild && to != channel => {
                    channel = to;
                    moved_to(state, &discord_states.borrow(), guild, &channel);
                    snapshots.send_replace(state.clone());
                }
                // Someone moved this account while it connected, as a bot
                // does from a channel that makes rooms. The connection under
                // way would end in Discord's "session is no longer valid".
                Live::VoiceMoved { guild: moved, server } if moved == guild => {
                    tracing::info!("Discord moved the call while it connected");
                    joining = connect(server, guild, channel.clone(), hearing.clone());
                }
                _ => {}
            },
        }
    };
    let (mut server, mut call) = match joined {
        Ok(joined) => joined,
        Err((step, error)) => {
            discord.leave(guild);
            return Err(join_failed(guild, step, error));
        }
    };
    // The call goes on at full speed with BACKCORD's window minimized or
    // hidden, behind a game or a shared screen.
    let _full_speed = crate::audio_io::FullSpeed::hold();
    let (played, reverse) = std::sync::mpsc::sync_channel(8);
    let reverse = std::sync::Arc::new(std::sync::Mutex::new(reverse));
    let (microphone, input) = live_microphone();
    let track = call.play(input);
    let _ = track.pause();
    let mut capture: Option<Capture> = None;
    let microphone_thread = discord_audio::MicrophoneThread::default();
    let mut filming: Option<Filming> = None;
    let mut opening: Opening = None;
    let mut cameras = Cameras::start(call.video_frames());
    let mut share: Option<Share> = None;
    let mut starting: Starting = None;
    // Custom Stream Preview: when its picture last went to Discord.
    let mut custom_shown: Option<std::time::Instant> = None;
    let mut watches: Vec<Watch> = Vec::new();
    // Ringing the others while they haven't come, with the ringback heard meanwhile.
    let mut ringing: Ringing = None;
    let mut ringback: Option<Ringer> = None;
    // Discord wouldn't ring them, which the call says until someone comes.
    let mut unrung = false;
    // How the shared screen last said it goes out, and when.
    let sending: Arc<std::sync::Mutex<Option<(std::time::Instant, StreamStats)>>> = Arc::default();
    let mut soundboard = Soundboard::start(discord, guild);
    // Discord refused a sound in this call: with Soundboard Everywhere on,
    // the rest go through the microphone at once.
    let mut refused_natively = false;
    let (sound_events, mut sounds) = mpsc::unbounded_channel();
    {
        let (discord, events) = (discord.clone(), sound_events.clone());
        let server = (guild != PRIVATE).then(|| guild.to_owned());
        tokio::spawn(async move {
            let _ = events.send(SoundEvent::Defaults(discord.default_sounds().await));
            let _ = events.send(SoundEvent::Favorites(discord.sound_frecency().await));
            // A server's call lists its most played sounds, as Discord's.
            if let Some(server) = server {
                let _ = events.send(SoundEvent::Top(discord.top_sounds(&server).await));
            }
        });
    }
    // The join sound plays once its sound has come, as the call connects,
    // with Nitro, outside stage channels, as Discord's client does; it gives
    // up after a while.
    let mut join_sound = {
        let snapshot = discord_states.borrow();
        let stage = snapshot
            .servers
            .iter()
            .filter(|server| server.id == guild)
            .flat_map(|server| server.voice_channels.iter())
            .any(|found| found.id == channel && found.stage);
        // Join Without Entrance Sound asked for none this time.
        let quiet = crate::soundboard::joined_quietly(&channel);
        (crate::soundboard::nitro(&snapshot) && !stage && !quiet)
            .then(|| std::time::Instant::now() + JOIN_SOUND_WAIT)
    };
    // Where the servers of the sounds played come from, once looked up.
    let mut origins: std::collections::HashMap<String, crate::voice::Origin> =
        std::collections::HashMap::new();

    let on_server = Arc::new(std::sync::Mutex::new(server.endpoint.clone()));
    tracing::info!(server = %server.endpoint, "the call's voice server");
    backcord_discord::devtools::event(
        backcord_discord::devtools::Kind::Event,
        "voice_region_chosen",
        "Voice",
        &[("endpoint", server.endpoint.clone())],
    );
    let result = async {
        let mut speakers = Some(open_discord_speakers(state, &played, &hearing)?);
        Chosen::write(remembered, state);
        state.can_film = cfg!(any(target_os = "linux", windows));
        state.phase = Phase::Connected;
        noted(Kind::Network, "voice_connection_success", &[("endpoint", server.endpoint.clone())]);
        // The system's UDP failures since joining, where it counts them.
        let udp_since = |joined: Option<(u64, u64)>| {
            let (now, joined) = (crate::udp_health::udp_errors()?, joined?);
            Some((now.0.saturating_sub(joined.0), now.1.saturating_sub(joined.1)))
        };
        let link = call.stats();
        state.link = Some(Link::new({
            let (link, sending, on_server) = (link.clone(), sending.clone(), on_server.clone());
            let meter = std::sync::Mutex::new(backcord_discord::traffic::Meter::default());
            // What this process had sent and received as the call joined.
            let joined = backcord_discord::traffic::totals();
            let udp_joined = crate::udp_health::udp_errors();
            move || {
                let read = link.read();
                let sending = sending.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                // This process's calls, and the streams' workers.
                let totals = backcord_discord::traffic::totals();
                let own = meter
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .rate(std::time::Instant::now(), totals);
                let (workers_sent, workers_received) = crate::video_in::workers_traffic();
                let mut timings: Vec<crate::voice::Timing> =
                    backcord_discord::timing::read().into_iter().map(Into::into).collect();
                timings.extend(crate::video_in::workers_timings());
                LinkStats {
                    sent_kbps: own.map(|rates| rates.sent_kbps + workers_sent),
                    received_kbps: own.map(|rates| rates.received_kbps + workers_received),
                    sections: crate::call_details::sections(&read, totals.since(&joined), own, (crate::audio_io::glitches(), udp_since(udp_joined)))
                        .into_iter()
                        .chain(crate::call_details::device_health(&crate::audio_io::health()))
                        .collect(),
                    timings,
                    camera: read.camera.map(Into::into),
                    speakers: read.speakers.iter().map(Into::into).collect(),
                    pings: read.pings.into(),
                    loss: read.loss,
                    privacy_code: read.privacy_code,
                    peers: read
                        .group
                        .peers
                        .iter()
                        .map(|peer| crate::voice::PeerCode {
                            user: peer.user.to_string(),
                            key: peer.key.clone(),
                            code: peer.code.clone(),
                        })
                        .collect(),
                    // The worker says each second while the stream is live.
                    stream: sending
                        .as_ref()
                        .filter(|(said, _)| said.elapsed() < SENDING_STALE)
                        .map(|(_, stats)| stats.clone()),
                    incoming: crate::video_in::read_with(&read.cameras_in),
                    server: Some(on_server.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()),
                }
            }
        }).with_codes({
            let link = link.clone();
            move || link.make_codes()
        }));
        // Silent Calls, in Extra Features: nobody is rung.
        if guild == PRIVATE
            && !crate::extras::silent_calls()
            && alone(&discord_states.borrow(), &channel, &me)
        {
            // Starting a DM call, rather than joining one, rings the others,
            // once Discord has the call: it rings only in one.
            let (discord, channel) = (discord.clone(), channel.clone());
            ringing = Some(Box::pin(async move {
                let mut states = discord.snapshots();
                let started = states.wait_for(|snapshot| {
                    snapshot.conversations.iter().any(|found| found.id == channel && found.call)
                });
                if tokio::time::timeout(Duration::from_secs(5), started).await.is_err() {
                    tracing::warn!("Discord hasn't reported the DM call; ringing anyway");
                }
                discord.ring(&channel).await
            }));
        }
        let mut ticks = tokio::time::interval(Duration::from_millis(150));
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut lively = crate::clips::Lively::default();
        let mut volumes = crate::volume::changes();
        // The voice connection dropped, and the call ends when `lost` comes
        // unless Discord says it moved the call meanwhile.
        let mut dropped = false;
        // Moved to another channel since the connection last opened, and
        // the server Discord named for it while the connection held.
        let mut was_moved = false;
        // In a stage's audience when last looked: its microphone sent nothing.
        let mut was_silenced = false;
        let mut pending_move: Option<backcord_discord::service::VoiceServer> = None;
        let lost = tokio::time::sleep(MOVE_GRACE);
        tokio::pin!(lost);
        let _required = crate::push_to_talk::Required;
        loop {
            crate::push_to_talk::set_required(push_required(
                &discord_states.borrow(),
                &me,
                guild,
                &channel,
            ));
            backcord_discord::priority::set_allowed(priority_allowed(
                &discord_states.borrow(),
                &me,
                guild,
                &channel,
            ));
            // On a stage, the audience's microphone sends nothing, nor that
            // of one invited to speak until they say yes; it opens again as
            // they become a speaker, unless they muted it themselves.
            let silent = silenced(&discord_states.borrow(), &channel, &me);
            if silent && capture.take().is_some() {
                tracing::info!("in a stage's audience: the microphone sends nothing");
            } else if !silent && was_silenced && !state.muted && capture.is_none() {
                match open_discord_microphone(state, &reverse, &microphone, &track, &microphone_thread) {
                    Ok(opened) => capture = Some(opened),
                    Err(error) => {
                        state.muted = true;
                        state.error = Some(error.to_string());
                    }
                }
            }
            was_silenced = silent;
            // The account's say on its voice in clips, from its settings.
            crate::clips::set_voice(discord_states.borrow().clips_voice_allowed);
            let talking = capture.as_ref().is_some_and(Capture::talking);
            let speaking = hearing.speaking();
            // Auto Clips: a lively moment of the call, while a stream is up.
            if let Some(folder) = crate::clips::auto_folder()
                && lively.voices(
                    std::time::Instant::now(),
                    // This account counts once, talking or playing a sound.
                    speaking
                        .iter()
                        .filter(|id| !talking || me.parse::<u64>().ok() != Some(**id))
                        .count()
                        + usize::from(talking),
                    crate::clips::length(),
                )
                && (share.is_some() || watches.iter().any(|watch| watch.worker.is_some()))
            {
                let path = folder.join(crate::clips::auto_name(chrono::Local::now()));
                ask_clip(state, &mut watches, &mut share, path);
                snapshots.send_replace(state.clone());
            }
            let participants = discord_participants(
                &discord_states.borrow(),
                &channel,
                &me,
                state,
                &speaking,
                talking,
                filming.as_ref().map(|filming| &filming.feed),
                &cameras,
                &call.stats().cameras(),
            );
            cameras.ask(&mut call);
            if participants != state.participants {
                state.participants = participants;
                snapshots.send_replace(state.clone());
            }
            if let Some(groups) = soundboard.groups(&discord_states.borrow(), &me, guild, &channel) {
                state.soundboard = groups;
                state.played_sounds = soundboard.suggested(crate::clock::now_ms());
                snapshots.send_replace(state.clone());
            }
            // A sound's combo ends a while after it last played.
            if state.forget_echoes(std::time::Instant::now()) {
                snapshots.send_replace(state.clone());
            }
            // An emoji rises for a while.
            if state.forget_reactions(std::time::Instant::now()) {
                snapshots.send_replace(state.clone());
            }
            if let Some(until) = join_sound {
                let snapshot = discord_states.borrow().clone();
                let server_muted = server_muted(state);
                let found = crate::soundboard::join_sound(&snapshot, guild).map(|join| {
                    soundboard
                        .find(&snapshot, &me, guild, &channel, &join.sound)
                        .filter(|sound| sound.guild == join.guild)
                });
                match found {
                    // None chosen, or not to be played here.
                    None => join_sound = None,
                    Some(Some(sound)) => {
                        join_sound = None;
                        if !state.deafened && !server_muted {
                            soundboard.play(discord, &hearing, &sound.id, sound.volume * crate::soundboard::gain(&snapshot), me.parse().ok());
                            // Its emoji rises over this account's tile, as
                            // the others see its animation.
                            if let Some(choice) = soundboard.describe(&sound.id) {
                                state.react(crate::voice::Reaction {
                                    user: me.clone(),
                                    emoji: choice.emoji,
                                    picture: choice.picture,
                                    at: std::time::Instant::now(),
                                });
                                snapshots.send_replace(state.clone());
                            }
                            let (discord, channel) = (discord.clone(), channel.clone());
                            tokio::spawn(async move {
                                if let Err(error) = discord.play_join_sound(&channel).await {
                                    tracing::warn!(error = format!("{error:#}"), "Discord didn't play the join sound");
                                }
                            });
                        }
                    }
                    Some(None) if std::time::Instant::now() > until => {
                        tracing::info!("the join sound's sound didn't come; not playing it");
                        join_sound = None;
                    }
                    Some(None) => {}
                }
            }
            // The signal icon and the encryption it says change seldom; the
            // pings themselves the UI reads only while it shows them.
            let (ping, loss, end_to_end) = link.summary();
            let quality = Quality::of(ping, loss);
            if (quality, end_to_end) != (state.link_quality, state.end_to_end) {
                state.link_quality = quality;
                state.end_to_end = end_to_end;
                snapshots.send_replace(state.clone());
            }
            if unrung && !alone(&discord_states.borrow(), &channel, &me) {
                unrung = false;
                state.warning = None;
                snapshots.send_replace(state.clone());
            }
            let calling = guild == PRIVATE
                && !state.deafened
                && alone(&discord_states.borrow(), &channel, &me)
                && state.participants.iter().any(|person| !person.connected);
            if calling != ringback.is_some() {
                ringback = calling
                    .then(|| Ringer::start(Tone::Outgoing, state.speaker.as_deref()))
                    .and_then(|started| started.inspect_err(|error| tracing::warn!(%error, "could not play the ringback")).ok());
            }
            tokio::select! {
                command = commands.recv() => {
                    match command {
                        None | Some(Command::Leave) => {
                            noted(Kind::Event, "leave_voice_channel", &[("while", "connected".to_owned())]);
                            break;
                        }
                        Some(Command::Join(_)) => state.error = Some("Leave your current voice channel before joining another.".into()),
                        Some(Command::Mute(true)) => {
                            capture = None;
                            // Parla con Loquendo's speech stops going out too.
                            backcord_discord::soundpad::stop_speaking();
                            state.muted = true;
                            state.unmute_on_undeafen = false;
                        }
                        Some(command @ (Command::Mute(false) | Command::Deafen(false))) => {
                            // Unmuting while deafened means wanting to talk, which needs hearing too.
                            // Undeafening unmutes only one who wasn't muted when deafening.
                            let unmute = std::mem::take(&mut state.unmute_on_undeafen)
                                || matches!(command, Command::Mute(false));
                            if state.deafened {
                                state.deafened = false;
                                hearing.set_deafened(false);
                            }
                            // Unmuted, it opens once this account may speak. Already open,
                            // it stays: another would queue behind the live capture and
                            // time out.
                            if unmute && (capture.is_some() || silenced(&discord_states.borrow(), &channel, &me)) {
                                state.muted = false;
                                state.error = None;
                            } else if unmute {
                                match open_discord_microphone(state, &reverse, &microphone, &track, &microphone_thread) {
                                    Ok(opened) => {
                                        capture = Some(opened);
                                        state.muted = false;
                                        state.error = None;
                                    }
                                    Err(error) => {
                                        state.muted = true;
                                        state.error = Some(error.to_string());
                                    }
                                }
                            }
                        }
                        Some(command @ (Command::Deafen(true) | Command::DeafenUnmuted)) => {
                            // The user's own mute stays as it was beneath the deafening, as in Discord's client.
                            state.unmute_on_undeafen |= !state.muted || matches!(command, Command::DeafenUnmuted);
                            capture = None;
                            backcord_discord::soundpad::stop_speaking();
                            state.muted = true;
                            state.deafened = true;
                            // Watched streams play on: deafening silences the call's voices only.
                            hearing.set_deafened(true);
                        }
                        Some(Command::Devices) => { let _ = devices(state); }
                        Some(Command::Microphone(id)) => {
                            state.microphone = Some(id);
                            Chosen::write(remembered, state);
                            if capture.take().is_some() {
                                match open_discord_microphone(state, &reverse, &microphone, &track, &microphone_thread) {
                                    Ok(opened) => capture = Some(opened),
                                    Err(_) => {
                                        state.muted = true;
                                        state.error = Some("Could not switch microphone. Refresh devices and choose another.".into());
                                    }
                                }
                            }
                        }
                        Some(Command::Speaker(id)) => {
                            state.speaker = Some(id);
                            Chosen::write(remembered, state);
                            speakers = None;
                            match open_discord_speakers(state, &played, &hearing) {
                                Ok(opened) => speakers = Some(opened),
                                Err(_) => {
                                    // The old speakers are gone: the mix stops sending to them.
                                    hearing.set_output(None);
                                    state.error = Some("Could not switch speakers. Refresh devices and choose another.".into());
                                }
                            }
                        }
                        Some(Command::Camera(id)) => {
                            if let Some(filming) = &mut filming {
                                opening = Some(Box::pin(filming.open(Some(&id))));
                            }
                            state.camera = Some(id);
                            Chosen::write(remembered, state);
                        }
                        Some(Command::Video(true)) => {
                            noted(Kind::Event, "camera_toggled", &[("on", "true".to_owned())]);
                            if filming.is_none() {
                                let started = filming.insert(Filming::start(&mut call, state.camera_quality));
                                opening = Some(Box::pin(started.open(state.camera.as_deref())));
                                state.camera_phase = CameraPhase::Starting;
                                state.error = None;
                            }
                        }
                        // Filming, the camera opens again at the new size.
                        Some(Command::CameraQuality(quality)) => {
                            state.camera_quality = quality;
                            Chosen::write(remembered, state);
                            if let Some(going) = &mut filming {
                                opening = Some(Box::pin(going.requality(&mut call, quality, state.camera.as_deref())));
                            }
                        }
                        Some(Command::Video(false)) => {
                            noted(Kind::Event, "camera_toggled", &[("on", "false".to_owned())]);
                            opening = None;
                            if let Some(stopped) = filming.take() {
                                stopped.stop(&mut call);
                                crate::voice::trim_after_call();
                            }
                            state.camera_phase = CameraPhase::Off;
                        }
                        Some(Command::GoLive(quality, notify)) => {
                            if share.is_none() {
                                state.quality = quality;
                                Chosen::write(remembered, state);
                                match Share::start(state, quality, notify, false) {
                                    Ok(started) => {
                                        share = Some(started);
                                        state.error = None;
                                    }
                                    Err(error) => state.error = Some(format!("{error:#}")),
                                }
                            }
                        }
                        // The quality chosen for real streams stays as it was.
                        Some(Command::GoLiveBlank) => {
                            if share.is_none() {
                                match Share::start(state, state.quality, false, true) {
                                    Ok(started) => {
                                        share = Some(started);
                                        state.error = None;
                                    }
                                    Err(error) => state.error = Some(format!("{error:#}")),
                                }
                            }
                        }
                        // Not while the first dialog is open, which would open another.
                        Some(Command::SwitchLive) => {
                            let choosing = state.sharing.as_ref().is_none_or(|sharing| sharing.phase == SharePhase::Choosing);
                            if let Some(going) = share.as_mut()
                                && !choosing
                                && let Err(error) = going.worker.switch(stream_worker::Source::Screen)
                            {
                                tracing::warn!(error = format!("{error:#}"), "could not switch what's shared");
                            }
                        }
                        Some(Command::StreamQuality(quality)) => {
                            state.quality = quality;
                            Chosen::write(remembered, state);
                            if let Some(going) = share.as_mut()
                                && let Err(error) = going.worker.quality(quality)
                            {
                                tracing::warn!(error = format!("{error:#}"), "could not change the stream's quality");
                            }
                        }
                        Some(Command::StopLive) => {
                            if let Some(stopped) = share.take() {
                                stopped.stop(discord, state);
                            }
                            starting = None;
                        }
                        Some(Command::BlurStream(on)) => {
                            if let Some(going) = share.as_mut()
                                && let Some(sharing) = state.sharing.as_mut()
                            {
                                match going.worker.blur(on) {
                                    Ok(()) => sharing.blurred = on,
                                    Err(error) => tracing::warn!(error = format!("{error:#}"), "could not blur the stream"),
                                }
                            }
                        }
                        Some(Command::ReceiveLimit(limit)) => {
                            crate::voice::set_receive_limit(limit);
                            Watch::limit(&mut watches, limit);
                        }
                        Some(Command::Watch(user)) => {
                            let watching = watches.iter().any(|watch| watch.user == user);
                            if user != me && !watching {
                                // Beside the others, as Discord's client
                                // watches; the oldest makes room.
                                if watches.len() >= MAX_WATCHED {
                                    watches.remove(0).stop(discord, state);
                                }
                                state.error = None;
                                watches.push(Watch::start(discord, guild, &channel, &user, state));
                            }
                        }
                        Some(Command::StopWatching(user)) => {
                            stop_watches(&mut watches, user.as_deref(), discord, state);
                        }
                        // Played here at once, as Discord's client does,
                        // which leaves out the effect Discord sends back.
                        Some(Command::Soundboard(id)) => {
                            let server_muted = server_muted(state);
                            let found = soundboard.find(&discord_states.borrow(), &me, guild, &channel, &id);
                            let through_mic = found.as_ref().is_some_and(|sound| {
                                (refused_natively && crate::extras::soundboard_everywhere())
                                    || crate::soundboard::Soundboard::through_mic(&discord_states.borrow(), &me, guild, &channel, sound)
                            });
                            if let Some(sound) = found.as_ref().filter(|_| through_mic && !server_muted) {
                                // Discord wouldn't play it: it goes as if spoken.
                                let gain = crate::soundboard::gain(&discord_states.borrow());
                                soundboard.play_through_mic(discord, &hearing, &sound.id, sound.volume * gain, true);
                                soundboard.counted(&sound.id, crate::clock::now_ms());
                                continue;
                            }
                            if let Some(sound) = found.filter(|_| !state.deafened && !server_muted) {
                                let gain = crate::soundboard::gain(&discord_states.borrow());
                                soundboard.play(discord, &hearing, &sound.id, sound.volume * gain, me.parse().ok());
                                if let Some(choice) = soundboard.describe(&sound.id) {
                                    let origin = crate::soundboard::origin(&discord_states.borrow(), choice.guild.as_deref());
                                    state.echo(choice, origin, &me, std::time::Instant::now());
                                    snapshots.send_replace(state.clone());
                                }
                                // It counts for the suggestions here at once,
                                // and in Discord's settings once it played.
                                soundboard.counted(&sound.id, crate::clock::now_ms());
                                let (discord, channel, events) = (discord.clone(), channel.clone(), sound_events.clone());
                                tokio::spawn(async move {
                                    if let Err(error) = discord.send_sound(&channel, &sound).await {
                                        tracing::warn!(error = format!("{error:#}"), "Discord didn't play a soundboard sound");
                                        // Soundboard Everywhere: what Discord
                                        // won't play goes through the mic.
                                        let _ = events.send(if crate::extras::soundboard_everywhere() {
                                            SoundEvent::ThroughMic(sound)
                                        } else {
                                            SoundEvent::Refused(format!("Discord didn't play {}: {error}", sound.name))
                                        });
                                        return;
                                    }
                                    if let Err(error) = discord.count_sound_play(&sound.id).await {
                                        tracing::warn!(error = format!("{error:#}"), "could not count a sound played");
                                    }
                                });
                            }
                            continue;
                        }
                        // Heard here only; Discord never hears of it.
                        Some(Command::PreviewSound(id)) => {
                            let snapshot = discord_states.borrow().clone();
                            if let Some(sound) = soundboard.find(&snapshot, &me, guild, &channel, &id) {
                                soundboard.play(discord, &hearing, &sound.id, sound.volume * crate::soundboard::gain(&snapshot), None);
                            }
                            continue;
                        }
                        // Sent to everyone, as Discord allows, unmuted by
                        // the server and undeafened; it rises here at once.
                        Some(Command::React(key)) => {
                            let server_muted = server_muted(state);
                            if !state.deafened && !server_muted {
                                let (name, id) = match key.split_once(':') {
                                    Some((name, id)) => (name.to_owned(), Some(id.to_owned())),
                                    None => (key.clone(), None),
                                };
                                let picture = id.as_deref().map(|id| backcord_discord::ready::custom_emoji(id, false, 48));
                                state.react(crate::voice::Reaction {
                                    user: me.clone(),
                                    emoji: if picture.is_some() { String::new() } else { name.clone() },
                                    picture,
                                    at: std::time::Instant::now(),
                                });
                                snapshots.send_replace(state.clone());
                                let nitro = crate::soundboard::nitro(&discord_states.borrow());
                                let (discord, channel, events) = (discord.clone(), channel.clone(), sound_events.clone());
                                tokio::spawn(async move {
                                    if let Err(error) = discord.send_voice_effect(&channel, id.as_deref(), &name, nitro).await {
                                        tracing::warn!(error = format!("{error:#}"), "Discord didn't send an emoji in the call");
                                        let _ = events.send(SoundEvent::Refused(format!("Couldn't send the emoji: {error}")));
                                    }
                                });
                            }
                            continue;
                        }
                        Some(Command::FavoriteSound(id, favorite)) => {
                            if let Some(favorites) = soundboard.favorite(&id, favorite) {
                                let (discord, events) = (discord.clone(), sound_events.clone());
                                tokio::spawn(async move {
                                    if let Err(error) = discord.set_favorite_sounds(&favorites).await {
                                        tracing::warn!(error = format!("{error:#}"), "could not change the favourite sounds");
                                        let _ = events.send(SoundEvent::Refused(format!("Couldn't change your favorite sounds: {error}")));
                                    }
                                });
                            }
                            continue;
                        }
                        Some(Command::LeaveStale | Command::Announce) => {}
                        Some(Command::ClipLength(seconds)) => {
                            crate::clips::set_length(seconds);
                            if let Some(going) = share.as_mut()
                                && let Err(error) = going.worker.clip_length(seconds)
                            {
                                tracing::warn!(error = format!("{error:#}"), "could not tell the stream worker");
                            }
                            for watch in &mut watches {
                                if let Some((worker, _)) = watch.worker.as_mut()
                                    && let Err(error) = worker.clip_length(seconds)
                                {
                                    tracing::warn!(error = format!("{error:#}"), "could not tell the stream worker");
                                }
                            }
                            continue;
                        }
                        // The stream watched last, else this account's own.
                        Some(Command::Clip(path)) => ask_clip(state, &mut watches, &mut share, path),
                    }
                    discord.set_self(guild, &channel, state.muted, state.deafened, state.camera_phase == CameraPhase::On);
                    snapshots.send_replace(state.clone());
                }
                result = camera::opened(&mut opening) => {
                    opening = None;
                    match (result, filming.as_mut()) {
                        (Ok(camera), Some(going)) => {
                            going.opened(camera);
                            state.camera_phase = CameraPhase::On;
                        }
                        (Ok(_), None) => {}
                        (Err(error), _) => {
                            if let Some(stopped) = filming.take() {
                                stopped.stop(&mut call);
                            }
                            state.camera_phase = CameraPhase::Off;
                            state.error = Some(error.to_string());
                        }
                    }
                    discord.set_self(guild, &channel, state.muted, state.deafened, state.camera_phase == CameraPhase::On);
                    snapshots.send_replace(state.clone());
                }
                report = next_report(&mut share) => {
                    match report {
                        Some(Report::Ready) => {
                            if let Some(sharing) = &state.sharing {
                                sharing.frames.unlink();
                            }
                        }
                        Some(Report::Sharing { .. }) => {
                            if let Some(sharing) = state.sharing.as_mut()
                                && sharing.phase == SharePhase::Choosing
                            {
                                sharing.phase = SharePhase::Starting;
                                if let Some(going) = share.as_mut() {
                                    going.key = Some(stream::key(guild, &channel, &me));
                                }
                                let (discord, guild, channel) = (discord.clone(), guild.to_owned(), channel.clone());
                                starting = Some(Box::pin(async move { discord.go_live(&guild, &channel).await }));
                            }
                        }
                        Some(Report::Streaming) => {
                            if let Some(sharing) = state.sharing.as_mut() {
                                sharing.phase = SharePhase::Live;
                            }
                            // Custom Stream Preview's picture goes at once,
                            // whatever the screen shows.
                            custom_shown = None;
                            if let Some(going) = share.as_mut()
                                && let Some(custom) = crate::extras::custom_stream_preview()
                            {
                                going.show_preview(discord, custom);
                                custom_shown = Some(std::time::Instant::now());
                            }
                        }
                        // None while the account hides its stream previews,
                        // or the screen is black; Custom Stream Preview's
                        // picture goes in its place, and goes even then.
                        Some(Report::Preview { thumbnail }) => {
                            if let Some(going) = share.as_mut() {
                                if let Some(custom) = crate::extras::custom_stream_preview() {
                                    going.show_preview(discord, custom);
                                    custom_shown = Some(std::time::Instant::now());
                                } else if !discord_states.borrow().stream_previews_hidden {
                                    going.show_preview(discord, thumbnail);
                                }
                            }
                        }
                        // For the call's details, which read it when they
                        // show; nothing else changed.
                        Some(Report::Sending(stats)) => {
                            // Custom Stream Preview's picture, again every
                            // few minutes as Discord's client sends one,
                            // or as soon as it's set while live.
                            if let Some(going) = share.as_mut()
                                && let Some(custom) = crate::extras::custom_stream_preview()
                                && custom_shown.is_none_or(|at| at.elapsed() >= CUSTOM_PREVIEW_EVERY)
                            {
                                going.show_preview(discord, custom);
                                custom_shown = Some(std::time::Instant::now());
                            }
                            *sending.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) =
                                Some((std::time::Instant::now(), stats));
                            continue;
                        }
                        Some(Report::Traffic { sent_kbps, received_kbps, tasks }) => {
                            crate::video_in::worker_traffic("", sent_kbps, received_kbps, tasks);
                            continue;
                        }
                        // Only a video's worker reports these.
                        Some(
                            Report::Opened { .. }
                            | Report::Needs { .. }
                            | Report::Finished
                            | Report::Quality { .. }
                            | Report::Receiving { .. }
                            | Report::Screen { .. },
                        ) => {}
                        Some(Report::Clipped { path, error }) => clipped(state, path, error),
                        Some(Report::Ended { error }) => {
                            if let Some(stopped) = share.take() {
                                stopped.stop(discord, state);
                            }
                            starting = None;
                            state.error = error;
                        }
                        // The reports end with Ended, so this is a worker gone quietly.
                        None => {
                            if let Some(stopped) = share.take() {
                                stopped.stop(discord, state);
                            }
                            starting = None;
                        }
                    }
                    snapshots.send_replace(state.clone());
                }
                result = started(&mut starting) => {
                    starting = None;
                    match result {
                        // The worker sends the video there, then reports it streaming.
                        Ok(server) => {
                            noted(Kind::Event, "video_stream_started", &[("server", server.endpoint.clone())]);
                            if let Some(going) = share.as_mut()
                                && let Err(error) = going.worker.send(&server)
                                && let Some(stopped) = share.take()
                            {
                                stopped.stop(discord, state);
                                state.error = Some(error.to_string());
                            }
                            // "Notify my friends in the server": Discord tells
                            // only a server's stream.
                            if let Some(going) = share.as_ref()
                                && going.notify
                                && guild != PRIVATE
                                && let Some(key) = going.key.clone()
                            {
                                let discord = discord.clone();
                                tokio::spawn(async move {
                                    if let Err(error) = discord.notify_stream(&key).await {
                                        tracing::warn!(error = format!("{error:#}"), "could not tell friends of the stream");
                                    }
                                });
                            }
                        }
                        Err(error) => {
                            tracing::warn!(error = format!("{error:#}"), kind = kind(guild), "could not start the stream");
                            noted(Kind::Event, "video_stream_failed", &[("error", format!("{error:#}"))]);
                            if let Some(stopped) = share.take() {
                                stopped.stop(discord, state);
                            }
                            state.error = Some(error.to_string());
                        }
                    }
                    snapshots.send_replace(state.clone());
                }
                result = rung(&mut ringing) => {
                    ringing = None;
                    let warning = match result {
                        Ok(true) => None,
                        Ok(false) => Some(format!(
                            "Discord doesn't let you ring {}. They'll see the call when they open the DM.",
                            state.name
                        )),
                        Err(error) => {
                            tracing::warn!(error = format!("{error:#}"), "could not ring the DM call");
                            Some(format!("Discord didn't ring them: {error}"))
                        }
                    };
                    if warning.is_some() && alone(&discord_states.borrow(), &channel, &me) {
                        unrung = true;
                        state.warning = warning;
                        snapshots.send_replace(state.clone());
                    }
                }
                Some(event) = sounds.recv() => {
                    match event {
                        SoundEvent::Defaults(Ok(defaults)) => soundboard.set_defaults(defaults),
                        SoundEvent::Defaults(Err(error)) => {
                            tracing::warn!(error = format!("{error:#}"), "could not list Discord's soundboard sounds");
                        }
                        SoundEvent::Favorites(Ok((favorites, played))) => {
                            soundboard.set_favorites(favorites);
                            soundboard.set_played(played);
                        }
                        SoundEvent::Favorites(Err(error)) => {
                            tracing::warn!(error = format!("{error:#}"), "could not read the favourite sounds");
                        }
                        SoundEvent::Top(Ok(top)) => soundboard.set_top(top),
                        SoundEvent::Top(Err(error)) => {
                            tracing::warn!(error = format!("{error:#}"), "could not list the server's top sounds");
                        }
                        SoundEvent::Origin(guild, origin) => {
                            if state.found_origin(&guild, &origin) {
                                snapshots.send_replace(state.clone());
                            }
                            origins.insert(guild, origin);
                        }
                        SoundEvent::Refused(error) => {
                            state.error = Some(error);
                            snapshots.send_replace(state.clone());
                        }
                        SoundEvent::ThroughMic(sound) => {
                            refused_natively = true;
                            let server_muted = server_muted(state);
                            if !server_muted {
                                let gain = crate::soundboard::gain(&discord_states.borrow());
                                soundboard.play_through_mic(discord, &hearing, &sound.id, sound.volume * gain, false);
                            }
                        }
                    }
                }
                Ok(()) = volumes.changed() => Watch::volume(&mut watches),
                (index, event) = watch_event(&mut watches) => {
                    let mut stop = None;
                    let user = watches[index].user.clone();
                    match event {
                        WatchEvent::Opened(Ok(server)) => {
                            noted(Kind::Event, "stream_watch_started", &[("user_id", user.clone())]);
                            if let Err(error) = watches[index].open(&server, state)
                            {
                                tracing::warn!(error = format!("{error:#}"), "could not watch the stream");
                                stop = Some(Some(format!("{error:#}")));
                            }
                        }
                        WatchEvent::Opened(Err(error)) => {
                            tracing::warn!(error = format!("{error:#}"), kind = kind(guild), "could not watch the stream");
                            stop = Some(Some(error.to_string()));
                        }
                        WatchEvent::Report(Some(Report::Ready)) => {
                            if let Some(frames) = state.watching.iter().find(|watching| watching.user == user).and_then(|watching| watching.frames.as_ref()) {
                                frames.unlink();
                            }
                        }
                        WatchEvent::Report(Some(Report::Streaming)) => {
                            if let Some(watching) = state.watching.iter_mut().find(|watching| watching.user == user) {
                                watching.opening = false;
                            }
                        }
                        WatchEvent::Report(Some(Report::Quality { height, fps })) => {
                            if let Some(watching) = state.watching.iter_mut().find(|watching| watching.user == user) {
                                watching.quality = Some((height, fps));
                            }
                        }
                        WatchEvent::Report(Some(Report::Receiving { width, height, fps, kbps, decoded, inbound })) => {
                            crate::video_in::stream_second(&user, (width, height, fps, kbps), decoded, inbound);
                        }
                        WatchEvent::Report(Some(Report::Traffic { sent_kbps, received_kbps, tasks })) => {
                            crate::video_in::worker_traffic(&user, sent_kbps, received_kbps, tasks);
                        }
                        WatchEvent::Report(Some(Report::Ended { error })) => stop = Some(error),
                        WatchEvent::Report(Some(Report::Clipped { path, error })) => clipped(state, path, error),
                        WatchEvent::Report(Some(
                            Report::Sharing { .. }
                            | Report::Sending(_)
                            | Report::Preview { .. }
                            | Report::Opened { .. }
                            | Report::Needs { .. }
                            | Report::Finished
                            | Report::Screen { .. },
                        )) => {}
                        WatchEvent::Report(None) => stop = Some(None),
                    }
                    if let Some(error) = stop {
                        watches.remove(index).stop(discord, state);
                        state.error = error;
                    }
                    snapshots.send_replace(state.clone());
                }
                Ok(event) = live.recv() => match event {
                    Live::SoundboardSounds { guild, sounds } => soundboard.set_server(guild, sounds),
                    Live::SoundboardSound(sound) => soundboard.changed(sound),
                    Live::SoundboardSoundDeleted { guild, sound } => soundboard.deleted(&guild, &sound),
                    Live::FavoriteSounds(favorites) => soundboard.set_favorites(favorites),
                    Live::PlayedSounds(played) => soundboard.set_played(played),
                    // Someone else played a sound here, unless muted for
                    // the soundboard; this account's own played as it was
                    // sent.
                    Live::SoundPlayed(played) => {
                        let theirs = played.channel == channel
                            && played.user != me
                            && !crate::volume::soundboard_muted(&played.user);
                        if theirs && !state.deafened {
                            let gain = crate::soundboard::gain(&discord_states.borrow());
                            soundboard.play(discord, &hearing, &played.sound, played.volume * gain, played.user.parse().ok());
                        }
                        // Shown for playing again, as Discord's echo; a
                        // sound of a server this account isn't asking for
                        // shows by its id alone.
                        if theirs {
                            let choice = soundboard.describe(&played.sound).unwrap_or_else(|| crate::voice::SoundChoice {
                                id: played.sound.clone(),
                                name: String::new(),
                                emoji: String::new(),
                                picture: None,
                                favorite: false,
                                guild: played.source_guild.clone(),
                                volume: (played.volume * 100.0).round() as u8,
                                added_by: None,
                            });
                            let guild = choice.guild.clone().or_else(|| played.source_guild.clone());
                            let mut origin = crate::soundboard::origin(&discord_states.borrow(), guild.as_deref());
                            // Another server's is looked up once a call.
                            if let crate::voice::Origin::Looking(guild) = &origin {
                                match origins.get(guild) {
                                    Some(known) => origin = known.clone(),
                                    None => {
                                        origins.insert(guild.clone(), origin.clone());
                                        let (discord, guild, events) = (discord.clone(), guild.clone(), sound_events.clone());
                                        tokio::spawn(async move {
                                            let found = crate::soundboard::look_up_origin(&discord, &guild).await;
                                            let _ = events.send(SoundEvent::Origin(guild, found));
                                        });
                                    }
                                }
                            }
                            state.echo(choice, origin, &played.user, std::time::Instant::now());
                            snapshots.send_replace(state.clone());
                        }
                    }
                    // Someone else's emoji, or their join sound's
                    // animation, rises over their tile; this account's own
                    // rose as it was sent.
                    Live::VoiceEffect(reacted) => {
                        if reacted.channel == channel && reacted.user != me {
                            let picture = reacted
                                .emoji_id
                                .as_deref()
                                .map(|id| backcord_discord::ready::custom_emoji(id, false, 48));
                            state.react(crate::voice::Reaction {
                                user: reacted.user,
                                emoji: if picture.is_some() { String::new() } else { reacted.emoji_name.unwrap_or_default() },
                                picture,
                                at: std::time::Instant::now(),
                            });
                            snapshots.send_replace(state.clone());
                        }
                    }
                    // Joined on another client, which takes the call over, as
                    // in Discord. Leaving below sends nothing then.
                    Live::VoiceElsewhere { .. } => {
                        tracing::info!("joined voice on another client; ending the call here");
                        break;
                    }
                    // Someone such as a moderator disconnected this account:
                    // the call ends now, not once the connection drops.
                    Live::VoiceLeft { guild: left } if left == guild => {
                        tracing::info!("Discord disconnected this account from the voice channel");
                        bail!("You were disconnected from the voice channel.");
                    }
                    // Who watches this account's stream, or the one it watches.
                    Live::StreamUpdated { stream_key, viewers, paused } => {
                        // A watched stream paused, as its streamer's app
                        // minimised; the tile says so.
                        if let Some(user) = watches.iter().find(|watch| watch.key == stream_key).map(|watch| watch.user.clone())
                            && let Some(watching) = state.watching.iter_mut().find(|watching| watching.user == user)
                            && watching.paused != paused
                        {
                            watching.paused = paused;
                            snapshots.send_replace(state.clone());
                        }
                        let shown = if share.as_ref().is_some_and(|share| share.key.as_ref() == Some(&stream_key)) {
                            state.sharing.as_mut().map(|sharing| &mut sharing.viewers)
                        } else if let Some(user) = watches.iter().find(|watch| watch.key == stream_key).map(|watch| watch.user.clone()) {
                            state.watching.iter_mut().find(|watching| watching.user == user).map(|watching| &mut watching.viewers)
                        } else {
                            None
                        };
                        if let Some(shown) = shown
                            && *shown != viewers
                        {
                            *shown = viewers;
                            snapshots.send_replace(state.clone());
                        }
                    }
                    Live::StreamEnded { stream_key, reason } => {
                        // The streamer stopped, or Discord ended watching.
                        if let Some(index) = watches.iter().position(|watch| watch.key == stream_key) {
                            watches.remove(index).stop(discord, state);
                            snapshots.send_replace(state.clone());
                        }
                        if share.as_ref().is_some_and(|share| share.key.as_ref() == Some(&stream_key))
                            && let Some(stopped) = share.take()
                        {
                            stopped.stop(discord, state);
                            if reason.as_deref() != Some("user_requested") {
                                state.error = Some("Discord ended your stream.".into());
                            }
                            snapshots.send_replace(state.clone());
                        }
                    }
                    // Someone moved this account to another channel of the
                    // server; Discord names its voice server next.
                    Live::VoiceChannel { guild: moved, channel: to } if moved == guild && to != channel => {
                        channel = to;
                        moved_to(state, &discord_states.borrow(), guild, &channel);
                        snapshots.send_replace(state.clone());
                        was_moved = true;
                    }
                    // Discord moved the call to another voice server: the
                    // call carries on there.
                    Live::VoiceMoved { guild: moved, server: next } if moved == guild => {
                        if dropped || next.endpoint != server.endpoint || next.token != server.token {
                            tracing::info!("Discord moved the call to another voice server");
                            noted(Kind::Network, "reconnect_attempt", &[("reason", "moved to another voice server".to_owned()), ("endpoint", next.endpoint.clone())]);
                            pending_move = None;
                            match tokio::time::timeout(MOVE_TIMEOUT, call.move_to(&next, &channel)).await {
                                Ok(Ok(())) => {
                                    server = next;
on_server.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone_from(&server.endpoint);
                                    dropped = false;
                                    was_moved = false;
                                }
                                // Moved by someone, the server Discord named may
                                // have gone stale as the move ended the old call:
                                // asked where the call is now, Discord names a
                                // fresh one, as its client asks.
                                Ok(Err(error)) if was_moved => {
                                    tracing::info!(error = format!("{error:#}"), "the moved call's server refused it; asking Discord where it is");
                                    let again = async {
                                        let next = discord.join(guild, &channel).await?;
                                        call.move_to(&next, &channel).await?;
                                        anyhow::Ok(next)
                                    };
                                    match tokio::time::timeout(MOVE_TIMEOUT, again).await {
                                        Ok(Ok(next)) => {
                                            server = next;
on_server.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone_from(&server.endpoint);
                                            dropped = false;
                                            was_moved = false;
                                            // Asking joins muted, as every join does.
                                            discord.set_self(guild, &channel, state.muted, state.deafened, state.camera_phase == CameraPhase::On);
                                        }
                                        Ok(Err(error)) => {
                                            tracing::warn!(error = format!("{error:#}"), "could not follow the call to its new voice server");
                                            bail!("Discord moved the call to another voice server, and BACKCORD couldn't connect to it. Join again.");
                                        }
                                        Err(_) => bail!("Discord moved the call to another voice server, which took too long to answer. Join again."),
                                    }
                                }
                                Ok(Err(error)) => {
                                    tracing::warn!(error = format!("{error:#}"), "could not follow the call to its new voice server");
                                    bail!("Discord moved the call to another voice server, and BACKCORD couldn't connect to it. Join again.");
                                }
                                Err(_) => bail!("Discord moved the call to another voice server, which took too long to answer. Join again."),
                            }
                        } else {
                            // The same server as now: kept, should Discord
                            // end the connection for the move next.
                            pending_move = Some(next);
                        }
                    }
                    // Or a stream this account shares or watches.
                    Live::StreamMoved(next) => {
                        if starting.is_none()
                            && let Some(going) = share.as_mut().filter(|going| going.key.as_ref() == Some(&next.stream_key))
                            && let Err(error) = going.worker.send(&next)
                            && let Some(stopped) = share.take()
                        {
                            stopped.stop(discord, state);
                            state.error = Some(error.to_string());
                        }
                        if let Some(index) = watches.iter().position(|watching| watching.key == next.stream_key && watching.opening.is_none()) {
                            let user = watches[index].user.clone();
                            if let Some(shown) = state.watching.iter_mut().find(|shown| shown.user == user) {
                                shown.opening = true;
                            }
                            if let Err(error) = watches[index].open(&next, state) {
                                watches.remove(index).stop(discord, state);
                                state.error = Some(format!("{error:#}"));
                            }
                        }
                        snapshots.send_replace(state.clone());
                    }
                    _ => {}
                },
                Some(reason) = endings.recv() => {
                    // Discord ends the connection when it moves the call,
                    // perhaps before it says where to.
                    tracing::warn!(%reason, "Discord voice disconnected");
                    noted(Kind::Network, "voice_connection_disconnected", &[("reason", reason.clone())]);
                    dropped = true;
                    lost.as_mut().reset(tokio::time::Instant::now() + MOVE_GRACE);
                    // Moved by someone such as a bot that makes rooms:
                    // Discord ended the connection to the old channel, with
                    // the server named before, or names it when asked where
                    // this account is now, as its client asks.
                    if was_moved {
                        let next = match pending_move.take() {
                            Some(next) => Some(next),
                            None => match tokio::time::timeout(MOVE_TIMEOUT, discord.join(guild, &channel)).await {
                                Ok(Ok(next)) => Some(next),
                                Ok(Err(error)) => {
                                    tracing::warn!(error = format!("{error:#}"), "Discord didn't say where the call moved");
                                    None
                                }
                                Err(_) => None,
                            },
                        };
                        if let Some(next) = next {
                            tracing::info!("following the call to the channel it was moved to");
                            match tokio::time::timeout(MOVE_TIMEOUT, call.move_to(&next, &channel)).await {
                                Ok(Ok(())) => {
                                    server = next;
on_server.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone_from(&server.endpoint);
                                    dropped = false;
                                    was_moved = false;
                                    // Asking where the call is joins muted, as
                                    // every join does: others would hear this
                                    // account as muted in the new channel.
                                    discord.set_self(guild, &channel, state.muted, state.deafened, state.camera_phase == CameraPhase::On);
                                }
                                Ok(Err(error)) => {
                                    tracing::warn!(error = format!("{error:#}"), "could not follow the call to its new channel");
                                }
                                Err(_) => tracing::warn!("following the call to its new channel took too long"),
                            }
                        }
                    }
                }
                () = &mut lost, if dropped => {
                    bail!("Discord voice disconnected. Join again to reconnect.");
                }
                changed = discord_states.changed() => {
                    if changed.is_err() || discord_states.borrow().status != Status::Online {
                        bail!("Lost the connection to Discord. Join again when it's back.");
                    }
                    // A channel made for the call may be named only now.
                    if let Some(name) = call_name(&discord_states.borrow(), guild, &channel)
                        && name != state.name
                    {
                        name.clone_into(&mut state.name);
                        snapshots.send_replace(state.clone());
                    }
                }
                () = cameras.shown.notified() => {}
                _ = ticks.tick() => {}
            }
        }
        drop(speakers);
        Ok(())
    }
    .await;
    if let Some(stopped) = share.take() {
        stopped.stop(discord, state);
    }
    stop_watches(&mut watches, None, discord, state);
    state.phase = Phase::Leaving;
    snapshots.send_replace(state.clone());
    drop(ringback);
    drop(capture);
    drop(opening);
    if let Some(stopped) = filming.take() {
        stopped.stop(&mut call);
    }
    drop(cameras);
    hearing.set_output(None);
    call.leave();
    // What's left of a SoundPad sound would play into the next call.
    backcord_discord::soundpad::stop();
    discord.leave(guild);
    result
}

/// How long connecting to the voice server a call moved to may take.
const MOVE_TIMEOUT: Duration = Duration::from_secs(15);

/// Whether a server has muted this account in the call.
fn server_muted(state: &State) -> bool {
    state
        .participants
        .iter()
        .any(|person| person.local && person.server_muted)
}

/// Opens the chosen speakers, or the system default if they're gone.
fn open_discord_speakers(
    state: &State,
    played: &std::sync::mpsc::SyncSender<Vec<i16>>,
    hearing: &Hearing,
) -> Result<Speakers> {
    let (speakers, output) = match discord_audio::speakers(state.speaker.as_deref(), played.clone())
    {
        Ok(opened) => opened,
        Err(error) if state.speaker.is_some() => {
            tracing::warn!(%error, "using the default speakers");
            discord_audio::speakers(None, played.clone())?
        }
        Err(error) => return Err(error),
    };
    hearing.set_output(Some(output));
    backcord_discord::devtools::event(
        backcord_discord::devtools::Kind::Event,
        "audio_output_initialized",
        "Voice",
        &[(
            "device",
            state
                .speaker
                .clone()
                .unwrap_or_else(|| "system default".to_owned()),
        )],
    );
    Ok(speakers)
}

/// Whether this account may not speak in `channel`: in a stage's audience,
/// or invited to speak and not yet said yes, as its voice state says.
fn silenced(snapshot: &backcord_discord::service::Snapshot, channel: &str, me: &str) -> bool {
    snapshot
        .voice
        .get(channel)
        .and_then(|members| members.iter().find(|member| member.user_id == me))
        .is_some_and(|member| member.suppressed || member.requested_to_speak.is_some())
}

/// Opens the chosen microphone, or the system default if it's gone.
fn open_discord_microphone(
    state: &State,
    reverse: &discord_audio::Reverse,
    microphone: &backcord_discord::voice::Microphone,
    track: &backcord_discord::voice::Track,
    thread: &discord_audio::MicrophoneThread,
) -> Result<Capture> {
    // Hardening's Allow microphone: refused, the call goes on without it.
    if let Some(why) = crate::hardening::refusal(crate::hardening::Device::Microphone) {
        anyhow::bail!(why);
    }
    let open = |id: Option<&str>| {
        discord_audio::capture(
            thread,
            id,
            reverse.clone(),
            microphone.clone(),
            track.clone(),
        )
    };
    let opened = match open(state.microphone.as_deref()) {
        Ok(capture) => Ok((capture, state.microphone.clone())),
        Err(error) if state.microphone.is_some() => {
            tracing::warn!(%error, "using the default microphone");
            open(None).map(|capture| (capture, None))
        }
        Err(error) => Err(error),
    };
    let (capture, device) = opened?;
    backcord_discord::devtools::event(
        backcord_discord::devtools::Kind::Event,
        "audio_input_initialized",
        "Voice",
        &[
            (
                "device",
                device.unwrap_or_else(|| "system default".to_owned()),
            ),
            ("rate", backcord_discord::voice::SAMPLE_RATE.to_string()),
        ],
    );
    Ok(capture)
}

/// Everyone in the Discord voice channel, this account first, with a feed
/// for each camera on: this account's `own`, and the others' from
/// `cameras`, which keeps one for each who films.
#[allow(
    clippy::too_many_arguments,
    reason = "each says something about a different person"
)]
fn discord_participants(
    snapshot: &backcord_discord::service::Snapshot,
    channel: &str,
    me: &str,
    state: &State,
    speaking: &[u64],
    talking: bool,
    own: Option<&crate::picture::Feed>,
    cameras: &Cameras,
    announced: &[u64],
) -> Vec<Participant> {
    let members = snapshot.voice.get(channel).into_iter().flatten();
    let stage = snapshot.servers.iter().any(|server| {
        server
            .voice_channels
            .iter()
            .any(|found| found.id == channel && found.stage)
    });
    // Their voice state says they film, or the voice server does: it can
    // say so first, and a camera it announced while the gateway's state
    // didn't showed nothing.
    let filming: Vec<u64> = members
        .clone()
        .filter(|member| member.user_id != me)
        .filter_map(|member| member.user_id.parse().ok().map(|id: u64| (member, id)))
        .filter(|(member, id)| member.video || announced.contains(id))
        .map(|(_, id)| id)
        .collect();
    cameras.film(&filming);
    let mut participants: Vec<Participant> = members
        .map(|member| {
            let local = member.user_id == me;
            let video = if local {
                own.cloned()
            } else {
                member
                    .user_id
                    .parse()
                    .ok()
                    .and_then(|user| cameras.feed(user))
            };
            Participant {
                id: member.user_id.clone(),
                user: member.name.clone(),
                person: member.user_id.clone(),
                local,
                muted: if local {
                    state.muted
                        || member.server_muted
                        || member.suppressed
                        || member.requested_to_speak.is_some()
                } else {
                    member.muted
                },
                deafened: if local {
                    state.deafened || member.server_deafened
                } else {
                    member.deafened
                },
                server_muted: member.server_muted,
                server_deafened: member.server_deafened,
                speaking: (local && talking && !state.muted)
                    || member
                        .user_id
                        .parse()
                        .is_ok_and(|user: u64| speaking.contains(&user)),
                connected: true,
                problem: None,
                avatar: Some(member.avatar.clone()),
                streaming: member.streaming,
                video,
                audience: stage && member.suppressed,
                requested_to_speak: if stage {
                    member.requested_to_speak
                } else {
                    None
                },
            }
        })
        .collect();
    // A stage's speakers first, then its audience, each in Discord's order.
    if stage {
        participants.sort_by_key(|person| person.audience);
    }
    // Those a DM call rings, until they answer or it stops ringing them.
    let ringing = snapshot
        .conversations
        .iter()
        .find(|conversation| conversation.id == channel)
        .map_or(&[][..], |conversation| conversation.ringing.as_slice());
    for member in ringing {
        if member.user_id != me
            && !participants
                .iter()
                .any(|person| person.id == member.user_id)
        {
            participants.push(Participant {
                id: member.user_id.clone(),
                user: member.name.clone(),
                person: member.user_id.clone(),
                local: false,
                muted: false,
                deafened: false,
                server_muted: false,
                server_deafened: false,
                speaking: false,
                connected: false,
                problem: Some("Calling...".into()),
                avatar: Some(member.avatar.clone()),
                streaming: false,
                video: None,
                audience: false,
                requested_to_speak: None,
            });
        }
    }
    participants.sort_by_key(|person| std::cmp::Reverse(person.local));
    participants
}

/// Shows the call in `channel`, where someone moved this account.
fn moved_to(state: &mut State, snapshot: &Snapshot, guild: &str, channel: &str) {
    tracing::info!("moved to another voice channel");
    state.room = Some(crate::discord::room_id(guild, channel));
    if let Some(name) = call_name(snapshot, guild, channel) {
        name.clone_into(&mut state.name);
    }
}

/// The name of the voice channel or DM call, once Discord said it.
fn call_name<'a>(snapshot: &'a Snapshot, guild: &str, channel: &str) -> Option<&'a str> {
    if guild == PRIVATE {
        snapshot
            .conversations
            .iter()
            .find(|found| found.id == channel)
            .map(|found| found.name.as_str())
    } else {
        snapshot
            .servers
            .iter()
            .flat_map(|server| &server.voice_channels)
            .find(|found| found.id == channel)
            .map(|found| found.name.as_str())
    }
}

/// Whether nobody but this account is in a call.
fn alone(snapshot: &backcord_discord::service::Snapshot, channel: &str, me: &str) -> bool {
    snapshot
        .voice
        .get(channel)
        .into_iter()
        .flatten()
        .all(|member| member.user_id == me)
}

#[cfg(test)]
mod tests;

/// Whether the call's channel denies Use Voice Activity to this account, so
/// Discord's client requires push to talk there; a DM's call never does.
fn push_required(snapshot: &Snapshot, me: &str, guild: &str, channel: &str) -> bool {
    !crate::extras::free_voice_activity()
        && own_permissions(snapshot, me, guild, channel)
            .is_some_and(|allowed| allowed & backcord_discord::ready::permission::USE_VAD == 0)
}

/// Whether the call's channel gives this account Priority Speaker, which
/// the priority keybinds need, as in Discord's client; a DM's call never
/// does.
fn priority_allowed(snapshot: &Snapshot, me: &str, guild: &str, channel: &str) -> bool {
    own_permissions(snapshot, me, guild, channel)
        .is_some_and(|allowed| allowed & backcord_discord::ready::permission::PRIORITY_SPEAKER != 0)
}

/// This account's permissions in a server's voice channel; none in a DM's
/// call, or where the server or channel isn't known.
fn own_permissions(snapshot: &Snapshot, me: &str, guild: &str, channel: &str) -> Option<u64> {
    if guild == PRIVATE {
        return None;
    }
    let server = snapshot.servers.iter().find(|server| server.id == guild)?;
    let found = server
        .voice_channels
        .iter()
        .find(|found| found.id == channel)?;
    Some(server.channel_permissions(found, me, &server.marks.roles))
}

/// One of the call's events, kept for DevTools.
fn noted(kind: Kind, name: &'static str, properties: &[(&'static str, String)]) {
    backcord_discord::devtools::event(kind, name, "Voice", properties);
}
