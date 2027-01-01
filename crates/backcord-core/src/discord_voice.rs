//! Discord voice: a call over BACKCORD's voice connection with its own audio, from asking
//! Discord to join until leaving.
use backcord_discord::devtools::Kind;
use std::{collections::HashMap, future::Future, path::Path, pin::Pin, sync::Arc, time::Duration};

use anyhow::{Result, anyhow, bail, ensure};
use backcord_discord::{
    call_stats::Alarm,
    ready::PRIVATE,
    service::{Discord, Live, Snapshot, Status, VoiceServer},
    stream::{self, StreamServer},
    voice::{Call as DiscordCall, MOVE_GRACE, Mover, live_microphone},
};
use tokio::sync::{mpsc, oneshot, watch};

use crate::{
    camera::{self, Opening},
    clock::{Look, look, slept_through},
    discord_audio::{self, Capture, Hearing, Speakers},
    discord_video::{Filming, Watching as Cameras},
    ring::{Ringer, Tone},
    soundboard::Soundboard,
    stream_worker::{self, Report, Worker},
    voice::{
        CameraPhase, Chosen, ClipNote, Command, Light, Link, LinkStats, Participant, Phase,
        Quality, SharePhase, Sharing, State, StreamQuality, StreamStats, Watching, devices,
        light_of,
    },
};

/// How often Custom Stream Preview's picture goes again while live, as
/// Discord's client sends a stream's preview.
const CUSTOM_PREVIEW_EVERY: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// How long the call's details show a shared screen's last report: the
/// worker sends one each second while the stream is live.
const SENDING_STALE: Duration = Duration::from_secs(3);

/// How long the encryption's group may be unsettled before the call says so:
/// someone joining or leaving remakes it in about a second.
const ALARM_AFTER: Duration = Duration::from_secs(5);

/// How long the call may be without its connection before it says it's
/// reconnecting: a blip that passes unheard isn't worth a flicker.
const RECONNECTING_AFTER: Duration = Duration::from_secs(1);

/// How long the call goes on while Discord's gateway is away: the voices go
/// over a connection of their own, which outlives the gateway's drops.
const GATEWAY_GRACE: Duration = Duration::from_secs(60);

/// What the call says of itself, `trouble` being since when it lacks a
/// connection.
fn connected_phase(trouble: Option<std::time::Instant>) -> Phase {
    match trouble {
        Some(since) if since.elapsed() >= RECONNECTING_AFTER => Phase::Reconnecting,
        _ => Phase::Connected,
    }
}

/// Whether Discord counts this session of the account in the call: not once
/// a new gateway session replaced the one that joined it.
fn in_call(snapshot: &Snapshot, channel: &str, me: &str) -> bool {
    snapshot
        .voice
        .get(channel)
        .into_iter()
        .flatten()
        .any(|member| member.user_id == me && !member.elsewhere)
}

/// Whether another client of this account has it in a call, seen from a new
/// session: one this client's own `before` left behind isn't.
fn taken_over(snapshot: &Snapshot, me: &str, before: &str) -> bool {
    snapshot.voice.values().flatten().any(|member| {
        member.user_id == me && member.elsewhere && member.session.as_deref() != Some(before)
    })
}

/// Whether the computer slept through the call since `looked`.
fn slept_since(looked: Look) -> bool {
    slept_through(looked, look())
}

/// The next event, and whether it's one of the `old` that were waiting when
/// the call came back after a sleep: they tell of the call before it.
async fn next_live<T: Clone>(
    live: &mut tokio::sync::broadcast::Receiver<T>,
    old: &mut usize,
) -> Option<(T, bool)> {
    use tokio::sync::broadcast::error::RecvError;
    match live.recv().await {
        Ok(event) => {
            let before = *old > 0;
            *old = old.saturating_sub(1);
            Some((event, before))
        }
        Err(RecvError::Lagged(missed)) => {
            *old = old.saturating_sub(usize::try_from(missed).unwrap_or(usize::MAX));
            None
        }
        Err(RecvError::Closed) => None,
    }
}

/// How long a call the computer slept through has to come back: less than its
/// connection waits to be told where to go (`call_connection.rs`).
const WAKE_GRACE: Duration = Duration::from_secs(80);
/// How long a gateway that dropped nothing is given to notice that its
/// connection died asleep: its probe takes five seconds.
const WAKE_PROBE: Duration = Duration::from_secs(8);
/// How long Discord may take to tell a new session of a DM's call.
const WAKE_CALL: Duration = Duration::from_secs(10);
/// How long after a failed try to come back the next one is.
const WAKE_RETRY: Duration = Duration::from_secs(5);
/// How long the call says it's back muted, unless unmuted sooner.
const WAKE_SAID: Duration = crate::clock::BACK_MUTED_SAID;
/// What it says.
const BACK_MUTED: &str = crate::clock::BACK_MUTED;

/// A call the computer slept through, until it's back.
struct Waking {
    at: std::time::Instant,
    /// Since when Discord is known to answer, and who is in voice with it.
    answers: Option<std::time::Instant>,
    /// Not before then, after a try that failed.
    next: Option<std::time::Instant>,
}

/// Whether the gateway is known to answer, `since` after waking: it came
/// back meanwhile, or noticed nothing wrong. What it said last may be from
/// before the sleep.
fn answers(since: Duration, health: &backcord_discord::gateway_stats::Health) -> bool {
    let recent = |ago: &Duration| *ago < since;
    let back = [health.resumed, health.began]
        .into_iter()
        .flatten()
        .filter(recent)
        .min();
    let dropped = health.dropped.map(|(ago, _)| ago).filter(recent);
    match (back, dropped) {
        (Some(back), Some(dropped)) => back < dropped,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => since >= WAKE_PROBE,
    }
}

/// What becomes of a call the computer slept through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AfterSleep {
    Waits,
    Returns,
    Over,
}

/// What becomes of it, Discord answering for `answered`, or not yet. It
/// returns, but where another client took it over, or to a DM's with nobody
/// left in it: that would start another one.
fn after_sleep(
    snapshot: &Snapshot,
    guild: &str,
    channel: &str,
    me: &str,
    before_session: &str,
    answered: Option<Duration>,
) -> AfterSleep {
    let Some(answered) = answered else {
        return AfterSleep::Waits;
    };
    if taken_over(snapshot, me, before_session) {
        AfterSleep::Over
    } else if guild != PRIVATE || !alone(snapshot, channel, me) {
        AfterSleep::Returns
    } else if answered < WAKE_CALL {
        AfterSleep::Waits
    } else {
        AfterSleep::Over
    }
}

/// What the call says about its end-to-end encryption.
fn alarm_words(alarm: Alarm) -> &'static str {
    match alarm {
        Alarm::Stranger => {
            "Someone who isn't shown in this call can hear it: they're in its end-to-end encryption. Leave and join again."
        }
        Alarm::Stopped => {
            "End-to-end encryption stopped: someone may be using an app without it. Discord's servers can hear this call now."
        }
        Alarm::Holding => {
            "End-to-end encryption is starting again. Nobody hears you until it's back, so nothing goes out unprotected."
        }
    }
}

/// The clips asked for in this run, which number each one's note.
static CLIPS_ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Asks the stream watched last, else this account's own, to save a clip
/// (or a screenshot, at a `.png` path) at `path`, and notes it.
fn ask_clip(
    state: &mut State,
    watches: &mut [Watch],
    share: &mut Option<Share>,
    path: std::path::PathBuf,
    own: bool,
) {
    let number = CLIPS_ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let watched = watches
        .iter_mut()
        .rev()
        .find_map(|watch| watch.worker.as_mut().map(|(worker, _)| worker));
    let worker = match watched.filter(|_| !own) {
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

/// Asks `user`'s stream, watched, to save the picture it shows at `path`,
/// and notes it as a clip: with clipping off too, as it keeps nothing.
fn ask_still(state: &mut State, watches: &mut [Watch], user: &str, path: std::path::PathBuf) {
    let number = CLIPS_ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let worker = watches
        .iter_mut()
        .find(|watch| watch.user == user)
        .and_then(|watch| watch.worker.as_mut());
    state.clip = Some(match worker.map(|(worker, _)| worker.clip(path.clone())) {
        Some(Ok(())) => ClipNote::Saving(number, path),
        Some(Err(error)) => ClipNote::Failed(number, format!("{error:#}"), path),
        None => ClipNote::Failed(number, "The stream isn't shown any more".into(), path),
    });
}

/// A stream worker saved the clip asked for last, or couldn't.
fn clipped(state: &mut State, path: Option<std::path::PathBuf>, error: Option<String>) {
    // An earlier clip, saved after another was asked for: the note stays the
    // last one's.
    if let (Some(path), Some(ClipNote::Saving(_, asked))) = (&path, &state.clip)
        && path != asked
    {
        return;
    }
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
    /// The choice of sound its worker last heard ([`sound_choice`]).
    sound: (bool, u32),
    /// Hide My Eyes as its worker last heard it.
    eyes: crate::hide_eyes::Eyes,
    /// The camera over it as its worker last heard: the frames it comes
    /// through, none where they couldn't be made, and its place.
    camera: Option<(Option<crate::stream_camera::Tap>, stream_worker::Inset)>,
    /// It shows nothing, for a second account to watch: no camera either.
    blank: bool,
    /// Discord couldn't be asked to start it, the gateway being away: it's
    /// asked once the gateway is back.
    interrupted: bool,
    /// How many times its worker was asked to share something else, and how
    /// many of them it's over with.
    asked: u32,
    done: u32,
    /// The whiteboard was asked for last.
    board: bool,
    /// What was asked for last is [`stream_worker::Source::apart`].
    apart: bool,
}

/// Whether a stream shares sound, and the choice of the application it's of,
/// as a number that changes with it.
fn sound_choice() -> (bool, u32) {
    (
        crate::volume::share_stream_sound(),
        crate::volume::stream_app_turn(),
    )
}

/// Where a clip was saved, or why it wasn't.
type LateClip = (Option<std::path::PathBuf>, Option<String>);

/// What became of the clips whose stream stopped while they were saved,
/// until the call's loop notes it.
static LATE_CLIPS: std::sync::Mutex<Vec<LateClip>> = std::sync::Mutex::new(Vec::new());

fn late_clips() -> std::sync::MutexGuard<'static, Vec<LateClip>> {
    LATE_CLIPS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Stops `worker`; a clip it's still saving goes on, and `reports` is
/// heard until it says what became of it.
fn stop_worker(worker: Worker, mut reports: mpsc::UnboundedReceiver<Report>) {
    let saving = worker.saving();
    let mut said = false;
    // One just saved may not have been read yet.
    while let Ok(report) = reports.try_recv() {
        if let Report::Clipped { path, error } = report {
            said = true;
            late_clips().push((path, error));
        }
    }
    if saving {
        tokio::spawn(async move {
            let mut why = None;
            while let Some(report) = reports.recv().await {
                match report {
                    Report::Clipped { path, error } => {
                        said = true;
                        late_clips().push((path, error));
                    }
                    Report::Ended { error } => why = error,
                    _ => {}
                }
            }
            if !said {
                let why = why.unwrap_or_else(|| "Screen sharing stopped unexpectedly.".into());
                late_clips().push((None, Some(why)));
            }
        });
    }
    drop(worker);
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
        let board = source == stream_worker::Source::Screen && stream_worker::picked_board();
        let apart = source == stream_worker::Source::Screen && stream_worker::picked_apart();
        let (sound, eyes) = (sound_choice(), crate::hide_eyes::Eyes::now());
        let (worker, frames, reports) = Worker::share(source, quality)?;
        state.sharing = Some(Sharing {
            phase: SharePhase::Choosing,
            frames: Arc::new(frames),
            viewers: vec![],
            blurred: false,
            showing: crate::voice::StreamShowing {
                board,
                apart,
                ..Default::default()
            },
        });
        Ok(Self {
            worker,
            reports,
            key: None,
            preview: None,
            notify,
            sound,
            eyes,
            camera: None,
            blank,
            interrupted: false,
            asked: 0,
            done: 0,
            board,
            apart,
        })
    }

    /// Asks Discord for the stream again, the screen captured meanwhile:
    /// in a new gateway session (`renewed`) Discord has forgotten it, and
    /// one asked for while the gateway was away never began. None when
    /// neither holds, or before the screen is chosen.
    fn again(
        &mut self,
        discord: &Discord,
        guild: &str,
        channel: &str,
        me: &str,
        renewed: bool,
    ) -> Starting {
        if !std::mem::take(&mut self.interrupted) && !renewed {
            return None;
        }
        self.key.as_ref()?;
        self.key = Some(stream::key(guild, channel, me));
        let (discord, guild, channel) = (discord.clone(), guild.to_owned(), channel.to_owned());
        Some(Box::pin(
            async move { discord.go_live(&guild, &channel).await },
        ))
    }

    /// Tells the worker when the stream's sound was turned on or off, or
    /// another application chosen for it: it's another process.
    fn follow_sound(&mut self) {
        let chosen = sound_choice();
        if chosen == self.sound {
            return;
        }
        self.sound = chosen;
        if let Err(error) = self.worker.sound() {
            tracing::warn!(
                error = format!("{error:#}"),
                "could not change the stream's sound"
            );
        }
    }

    /// Tells the worker when Hide My Eyes was turned on or off, or its
    /// picture changed: the camera it may share is filmed there.
    fn follow_eyes(&mut self) {
        let chosen = crate::hide_eyes::Eyes::now();
        if chosen == self.eyes {
            return;
        }
        if let Err(error) = self.worker.eyes(&chosen) {
            tracing::warn!(
                error = format!("{error:#}"),
                "could not tell the stream worker of Hide My Eyes"
            );
        }
        self.eyes = chosen;
    }

    /// Has the camera show over the stream while the call films (`filming`)
    /// and that's chosen, and takes it away once either ends.
    fn follow_camera(&mut self, filming: bool) {
        let shows = filming && !self.blank;
        let chosen = shows.then(crate::stream_camera::chosen).flatten();
        if chosen == self.camera.as_ref().map(|(_, inset)| *inset) {
            return;
        }
        let kept = self.camera.take().and_then(|(tap, _)| tap);
        let mut told = None;
        if let Some(inset) = chosen {
            let tap = kept.map_or_else(crate::stream_camera::Tap::open, Ok);
            let tap = tap.inspect_err(|error| {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "the camera can't show over the stream"
                );
            });
            let tap = tap.ok();
            let path = tap.as_ref().and_then(crate::stream_camera::Tap::path);
            told = path.map(|path| (path, inset));
            self.camera = Some((tap, inset));
        }
        if let Err(error) = self.worker.camera(told) {
            tracing::warn!(
                error = format!("{error:#}"),
                "could not tell the stream worker of the camera"
            );
        }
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

    /// Something else asked for hasn't taken over yet.
    fn switching(&self) -> bool {
        self.asked != self.done
    }

    /// The stream is paused, or shares something else: a preview still
    /// uploading, or waiting to be tried again, was of what's hidden now. The person's own picture isn't.
    fn drop_preview(&mut self) {
        if crate::extras::custom_stream_preview().is_none()
            && let Some(preview) = self.preview.take()
        {
            preview.abort();
        }
    }

    /// Ends the stream on Discord, and the worker with it.
    fn stop(self, discord: &Discord, state: &mut State) {
        if let Some(preview) = &self.preview {
            preview.abort();
        }
        if let Some(key) = &self.key {
            discord.end_stream(key);
        }
        stop_worker(self.worker, self.reports);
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

/// Whether a preview the worker made goes to Discord, as the stream is
/// `paused` or not now: only one of the `still` picture while it is.
fn preview_goes(paused: bool, still: bool) -> bool {
    still || !paused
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

/// How long after a call connected Discord is told how it really started,
/// where that isn't as it joined.
const STARTS_WAIT: Duration = Duration::from_secs(1);

/// Following a call Discord or someone moved: the voice server it's on now,
/// and whether to say again that this account isn't muted. Failed, why the
/// call ends, or nothing where it may still be told where it moved.
type Following =
    Option<Pin<Box<dyn Future<Output = Result<(VoiceServer, bool), Option<&'static str>>>>>>;

/// How following the call went, or never while it isn't moving.
async fn followed(following: &mut Following) -> Result<(VoiceServer, bool), Option<&'static str>> {
    match following {
        Some(following) => following.await,
        None => std::future::pending().await,
    }
}

/// Someone moving this account to another channel of the server, until the
/// call follows there.
#[derive(Default)]
struct Moving {
    moved: bool,
    /// The call went there, or asked Discord where it is.
    tried: bool,
    /// The server Discord named, the same as before, while the connection
    /// held.
    named: Option<VoiceServer>,
    /// The call, not moved, goes back to the server it had, or was refused
    /// there: Discord is asked next.
    went_back: bool,
}

impl Moving {
    /// Moved to another channel: a server named before was the old one's.
    fn to_channel() -> Self {
        Self {
            moved: true,
            ..Self::default()
        }
    }

    /// The connection ended: where a call that was moved goes now, by the
    /// server named, if one was; nowhere for one that wasn't moved. Without
    /// one it asks Discord, which counts as its try.
    fn ended(&mut self) -> Option<Option<VoiceServer>> {
        self.moved.then(|| {
            let named = self.named.take();
            self.tried = named.is_none();
            named
        })
    }

    /// The call goes back to the server it had; refused there, it asks.
    fn goes_back(&mut self) {
        self.went_back = true;
        self.tried = false;
    }

    /// Whether the call has no server of its own to go back to.
    fn has_none(&self) -> bool {
        self.moved || self.went_back
    }

    /// Whether a call without a connection asks for one. One moved, or
    /// refused by the server it had, asks once: Discord may end the old
    /// connection before it says of the move.
    fn asks(&mut self) -> bool {
        !self.has_none() || !std::mem::replace(&mut self.tried, true)
    }
}

const MOVE_REFUSED: &str = "Discord moved the call to another voice server, and BACKCORD couldn't connect to it. Join again.";
const MOVE_SLOW: &str =
    "Discord moved the call to another voice server, which took too long to answer. Join again.";

/// Connects the call to `next`, the voice server Discord moved it to. That
/// may have gone stale, as when the move ended the old call after it was
/// named, or Discord named another since: refused, the call goes on to the
/// newest it named, or asks where it is, as Discord's client does.
async fn follow_server(
    mover: Mover,
    channel: String,
    next: VoiceServer,
) -> Result<(VoiceServer, bool), Option<&'static str>> {
    match tokio::time::timeout(MOVE_TIMEOUT, mover.move_to(&next, &channel)).await {
        Ok(Ok(())) => Ok((next, false)),
        Ok(Err(error)) => {
            tracing::warn!(
                error = format!("{error:#}"),
                "could not follow the call to its new voice server"
            );
            Err(Some(MOVE_REFUSED))
        }
        Err(_) => Err(Some(MOVE_SLOW)),
    }
}

/// Connects the call, whose old connection Discord ended, in the channel
/// someone moved it to: on the server `named` before, or the one Discord
/// names when asked where this account is now, as its client asks: muted and
/// deafened as `silent` says, for the others to see nothing else there.
async fn follow_channel(
    mover: Mover,
    discord: Discord,
    guild: String,
    channel: String,
    named: Option<VoiceServer>,
    silent: (bool, bool),
) -> Result<(VoiceServer, bool), Option<&'static str>> {
    let next = match named {
        Some(next) => next,
        None => match tokio::time::timeout(MOVE_TIMEOUT, discord.join_as(&guild, &channel, silent))
            .await
        {
            Ok(Ok(next)) => next,
            Ok(Err(error)) => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "Discord didn't say where the call moved"
                );
                return Err(None);
            }
            Err(_) => return Err(None),
        },
    };
    tracing::info!("following the call to the channel it was moved to");
    match tokio::time::timeout(MOVE_TIMEOUT, mover.move_to(&next, &channel)).await {
        // Muted, deafened or filming since it asked, the others are shown it.
        Ok(Ok(())) => Ok((next, true)),
        Ok(Err(error)) => {
            tracing::warn!(
                error = format!("{error:#}"),
                "could not follow the call to its new channel"
            );
            Err(None)
        }
        Err(_) => {
            tracing::warn!("following the call to its new channel took too long");
            Err(None)
        }
    }
}

/// Connects the call again after its connection was lost, as in an outage
/// of the network longer than its own tries: on `server`, where it was, while
/// that has it still, as Discord names no server for a call that hasn't
/// moved. Refused there, the call asks Discord for one, but only once it has
/// read what Discord said meanwhile: it may have been moved or disconnected.
async fn return_to(
    mover: Mover,
    channel: String,
    server: VoiceServer,
) -> Result<(VoiceServer, bool), Option<&'static str>> {
    match tokio::time::timeout(MOVE_TIMEOUT, mover.move_to(&server, &channel)).await {
        // Muted or deafened meanwhile, Discord may not have heard of it.
        Ok(Ok(())) => Ok((server, true)),
        Ok(Err(error)) => {
            tracing::info!(
                error = format!("{error:#}"),
                "the call's voice server doesn't take it back; asking Discord for one"
            );
            Err(None)
        }
        Err(_) => {
            tracing::info!("the call's voice server doesn't answer; asking Discord for one");
            Err(None)
        }
    }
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

/// How long Discord has to say that a stream stopped watching ended.
const STOP_ANSWER: Duration = Duration::from_secs(1);
/// How long after that an end it says is still the stopped one's.
const STOP_LATE: Duration = Duration::from_secs(4);

/// The streams just stopped watching, by key, and until when Discord may
/// still say they ended. Watched again before it does, a stream's last end
/// would read as the new watching's, and stop it.
#[derive(Default)]
struct Stopping(Vec<(String, tokio::time::Instant)>);

impl Stopping {
    /// Notes that the stream of `key` was stopped.
    fn stopped(&mut self, key: &str) {
        let now = tokio::time::Instant::now();
        self.0
            .retain(|(stopped, until)| stopped != key && *until + STOP_LATE > now);
        self.0.push((key.to_owned(), now + STOP_ANSWER));
    }

    /// Discord said the stream of `key` ended: whether that's the end of the
    /// one stopped, rather than of one watched since.
    fn ended(&mut self, key: &str) -> bool {
        let now = tokio::time::Instant::now();
        let last = self
            .0
            .iter()
            .any(|(stopped, until)| stopped == key && *until + STOP_LATE > now);
        self.0.retain(|(stopped, _)| stopped != key);
        last
    }

    /// Until when Discord may still say the last one of `key` ended.
    fn until(&self, key: &str) -> Option<tokio::time::Instant> {
        self.0
            .iter()
            .find(|(stopped, until)| stopped == key && *until > tokio::time::Instant::now())
            .map(|&(_, until)| until)
    }
}

/// Waits for Discord to say the stream of `key` ended, at most until `until`.
async fn stream_ended(
    mut live: tokio::sync::broadcast::Receiver<Live>,
    key: &str,
    until: tokio::time::Instant,
) {
    use tokio::sync::broadcast::error::RecvError;
    let ended = async {
        loop {
            match live.recv().await {
                Ok(Live::StreamEnded { stream_key, .. }) if stream_key == key => return,
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    };
    let _ = tokio::time::timeout_at(until, ended).await;
}

/// How long a watched stream's person may be live no more, as their voice
/// state says, before it ends here: Discord's own word that it ended comes
/// first, but is lost when it's said while the gateway is away.
const STREAM_OVER: Duration = Duration::from_secs(5);

/// Whether a watched stream's person went live no more, by their voice
/// state in the call's channel.
#[derive(Debug, Default)]
struct Liveness {
    /// They were live there since it was watched, so not being so means
    /// something.
    seen: bool,
    /// Since when they aren't.
    since: Option<std::time::Instant>,
}

impl Liveness {
    /// Takes in whether they're live at `now`; returns whether they have
    /// been no more for [`STREAM_OVER`].
    fn over(&mut self, live: bool, now: std::time::Instant) -> bool {
        if live {
            *self = Self {
                seen: true,
                since: None,
            };
            return false;
        }
        self.seen && now.saturating_duration_since(*self.since.get_or_insert(now)) >= STREAM_OVER
    }
}

/// Whether `user` shares their screen in `channel`.
fn is_live(snapshot: &Snapshot, channel: &str, user: &str) -> bool {
    snapshot
        .voice
        .get(channel)
        .into_iter()
        .flatten()
        .any(|member| member.user_id == user && member.streaming)
}

/// Watching someone's stream: Discord's answer, then a worker showing it.
struct Watch {
    key: String,
    /// Whose stream it is, by Discord user id.
    user: String,
    opening: Starting,
    worker: Option<(Worker, mpsc::UnboundedReceiver<Report>)>,
    /// How many percent quieter its worker was last told to play.
    lowered: u8,
    liveness: Liveness,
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

    /// Attenuation: tells the workers, whose processes hear none of the
    /// call, how far down their streams play now, as it changes.
    fn lower(watches: &mut [Self], by: u8) {
        for watching in watches {
            let Some((worker, _)) = watching.worker.as_mut() else {
                continue;
            };
            if std::mem::replace(&mut watching.lowered, by) != by
                && let Err(error) = worker.lower(by)
            {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "could not tell the stream worker"
                );
            }
        }
    }

    /// Plays the streams' sound on the speakers chosen for the call.
    fn speakers(watches: &mut [Self], speaker: Option<&str>) {
        for watching in watches {
            if let Some((worker, _)) = watching.worker.as_mut()
                && let Err(error) = worker.speakers(speaker.map(str::to_owned))
            {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "could not tell the stream worker"
                );
            }
        }
    }

    /// Asks Discord for `user`'s stream; one of `stopping` once Discord has
    /// said its last watching ended.
    fn start(
        discord: &Discord,
        guild: &str,
        channel: &str,
        user: &str,
        stopping: &Stopping,
        state: &mut State,
    ) -> Self {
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
            frozen: false,
        });
        // Its worker starts while Discord answers. A stream refused leaves it
        // to go unused.
        tokio::task::spawn_blocking(Worker::warm);
        let (discord, asked) = (discord.clone(), key.clone());
        let last = stopping.until(&key).map(|until| (discord.live(), until));
        Self {
            key,
            user: user.to_owned(),
            opening: Some(Box::pin(async move {
                if let Some((live, until)) = last {
                    stream_ended(live, &asked, until).await;
                }
                discord.watch(&asked).await
            })),
            worker: None,
            lowered: 0,
            liveness: Liveness::default(),
        }
    }

    /// Whether Discord is asked for the stream again with the gateway back:
    /// always in a new session (`renewed`), which watches nothing, and
    /// otherwise one that's neither being asked for nor shown.
    fn asks_again(renewed: bool, asking: bool, shown: bool) -> bool {
        renewed || !(asking || shown)
    }

    /// Asks Discord again for the streams that need it
    /// ([`Self::asks_again`]). A worker still showing one goes on until the
    /// new one takes its place.
    fn again(watches: &mut [Self], discord: &Discord, renewed: bool, state: &mut State) {
        for watch in watches {
            if !Self::asks_again(renewed, watch.opening.is_some(), watch.worker.is_some()) {
                continue;
            }
            let (discord, key) = (discord.clone(), watch.key.clone());
            watch.opening = Some(Box::pin(async move { discord.watch(&key).await }));
            watch.loading(state);
        }
    }

    /// The stream's connection ended, or couldn't be asked for, while the
    /// gateway is away: its tile waits, and [`Self::again`] asks for it.
    fn interrupted(&mut self, state: &mut State) {
        self.opening = None;
        if let Some((worker, reports)) = self.worker.take() {
            stop_worker(worker, reports);
        }
        self.loading(state);
    }

    /// Its tile shows it's opening, until its worker streams.
    fn loading(&self, state: &mut State) {
        if let Some(shown) = state
            .watching
            .iter_mut()
            .find(|shown| shown.user == self.user)
        {
            shown.opening = true;
            shown.frozen = false;
        }
    }

    /// Freezes `user`'s stream on the picture it shows, or shows it live
    /// again. One that shows no picture yet isn't frozen.
    fn freeze(watches: &mut [Self], user: &str, on: bool, state: &mut State) {
        let watch = watches.iter_mut().find(|watch| watch.user == user);
        let shown = state.watching.iter_mut().find(|shown| shown.user == user);
        let (Some(watch), Some(shown)) = (watch, shown) else {
            return;
        };
        let Some((worker, _)) = watch.worker.as_mut() else {
            return;
        };
        if shown.frozen == on || (on && shown.opening) {
            return;
        }
        match worker.freeze(on) {
            Ok(()) => shown.frozen = on,
            Err(error) => tracing::warn!(
                error = format!("{error:#}"),
                "could not tell the stream worker"
            ),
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
        // A new one plays as loud as ever until told.
        self.lowered = 0;
        if let Some((before, reports)) = self.worker.replace((worker, reports)) {
            stop_worker(before, reports);
        }
        if let Some(shown) = state
            .watching
            .iter_mut()
            .find(|shown| shown.user == self.user)
        {
            shown.frames = Some(Arc::new(frames));
            // A new worker shows it live.
            shown.frozen = false;
        }
        Ok(())
    }

    /// Stops watching on Discord, and the worker with it.
    fn stop(self, discord: &Discord, state: &mut State) {
        discord.end_stream(&self.key);
        if let Some((worker, reports)) = self.worker {
            stop_worker(worker, reports);
        }
        state.stop_watching(&self.user);
    }
}

/// Stops watching `user`'s stream, or every one, noting each in `stopping`.
fn stop_watches(
    watches: &mut Vec<Watch>,
    stopping: &mut Stopping,
    user: Option<&str>,
    discord: &Discord,
    state: &mut State,
) {
    let mut index = 0;
    while index < watches.len() {
        if user.is_none_or(|user| watches[index].user == user) {
            let watch = watches.remove(index);
            stopping.stopped(&watch.key);
            watch.stop(discord, state);
        } else {
            index += 1;
        }
    }
}

enum WatchEvent {
    Opened(Result<StreamServer>),
    Report(Option<Report>),
}

/// Notes what a watched stream's worker measures each second, which the
/// call's details read when they show and which changes nothing of the
/// call's state: none is left of such a report, so nothing is published.
fn beyond_measures(user: &str, report: Report) -> Option<Report> {
    match report {
        Report::Receiving {
            width,
            height,
            fps,
            kbps,
            decoded,
            inbound,
        } => {
            crate::video_in::stream_second(user, (width, height, fps, kbps), decoded, inbound);
            None
        }
        Report::Traffic {
            sent_kbps,
            received_kbps,
            tasks,
            straight,
        } => {
            crate::video_in::worker_traffic(user, sent_kbps, received_kbps, tasks);
            // The first one says so to the window, which tells of it.
            let news = straight && backcord_discord::voice_relay::stream_went_straight();
            news.then(|| Report::Traffic {
                sent_kbps,
                received_kbps,
                tasks: Vec::new(),
                straight,
            })
        }
        report => Some(report),
    }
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
    hearing.set_sound_speaker(state.soundboard_apart());
    // From before joining, so that a move while connecting is heard.
    let mut live = discord.live();
    let asked = std::time::Instant::now();
    let asked_look = look();
    // Muted and deafened as the window will ask once it connects: said only
    // then, it would name this channel to Discord again, which takes the
    // account back out of one a bot that makes rooms just moved it to.
    let starts = discord_audio::joins_silent();
    let mut joining: Joining<'_> = Box::pin(async {
        // The key this account shows in end-to-end encryption is ready
        // before the voice server asks for it.
        let (server, ()) = tokio::join!(
            discord.join_as(guild, channel, starts),
            discord.prepare_dave_key()
        );
        let server = server.map_err(|error| (Step::Asking, error))?;
        tracing::info!(
            ms = asked.elapsed().as_millis() as u64,
            "Discord named the call's voice server"
        );
        connect(server, guild, channel.to_owned(), hearing.clone()).await
    });
    // Meanwhile the speakers open and the noise suppressor loads, which
    // the first words heard and said would wait for otherwise.
    let (played, reverse) = std::sync::mpsc::sync_channel(8);
    let reverse = std::sync::Arc::new(std::sync::Mutex::new(reverse));
    let mut speakers_opening = open_discord_speakers(state, &played);
    let microphone_thread = Arc::new(discord_audio::MicrophoneThread::default());
    if discord_audio::joins_talking() {
        microphone_thread.warm();
    }
    // Where this account is, which someone such as a bot may move it from.
    let mut channel = channel.to_owned();
    let deadline = tokio::time::sleep(Duration::from_secs(35));
    tokio::pin!(deadline);
    // Cut off while it connected, and waiting to hear where it was moved.
    let mut cut_off = false;
    let joined = loop {
        tokio::select! {
            biased;
            command = commands.recv() => match command {
                None | Some(Command::Leave) => {
                    noted(Kind::Event, "leave_voice_channel", &[("while", "connecting".to_owned())]);
                    discord.leave(guild);
                    return Ok(());
                }
                Some(Command::Devices) => {
                    let _ = devices(state);
                    snapshots.send_replace(state.clone());
                }
                // As the call then starts.
                Some(command @ (Command::Mute(_) | Command::Deafen(_) | Command::DeafenUnmuted)) => {
                    silence_joining(state, &command);
                    hearing.set_deafened(state.deafened);
                    snapshots.send_replace(state.clone());
                }
                // A device or a quality is used once the call connects,
                // which the speakers open for already.
                Some(command) => {
                    let speaker = matches!(command, Command::Speaker(_));
                    Chosen::choose(remembered, state, command);
                    hearing.set_sound_speaker(state.soundboard_apart());
                    if speaker {
                        speakers_opening = open_discord_speakers(state, &played);
                    }
                    snapshots.send_replace(state.clone());
                }
            },
            () = &mut deadline => {
                tracing::warn!(kind = kind(guild), "Discord voice took too long to connect");
                discord.leave(guild);
                bail!("Discord voice took too long to connect. Try again.");
            }
            result = &mut joining => match result {
                // As a bot moves this account the old voice server ends the
                // connection first, and Discord names the new one some 40 ms
                // later: leaving now would take it out of the new channel.
                Err((Step::Connecting, error))
                    if !cut_off && backcord_discord::voice::cut_off(&error) =>
                {
                    tracing::info!(
                        error = format!("{error:#}"),
                        "cut off while the call connected; waiting to hear where it was moved"
                    );
                    cut_off = true;
                    joining = Box::pin(async move {
                        tokio::time::sleep(MOVE_GRACE).await;
                        Err((Step::Connecting, error))
                    });
                }
                result => break result,
            },
            Ok(event) = live.recv() => match event {
                // Not moved, then, but disconnected. Joining says so of the
                // channel before too, but no connection was cut off then.
                Live::VoiceLeft { guild: left } if left == guild && cut_off => {
                    tracing::info!("disconnected from the voice channel while the call connected");
                    bail!("You were disconnected from the voice channel.");
                }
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
                    // This server may be a stale one, which cuts it off too.
                    cut_off = false;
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
    backcord_discord::soundpad::set_calling(true);
    tracing::info!(
        ms = asked.elapsed().as_millis() as u64,
        "the call's voice server is ready"
    );
    let (microphone, input) = live_microphone();
    let track = call.play(input);
    let _ = track.pause();
    let mut capture: Option<Capture> = None;
    // The microphone opening, and whether it's for another one chosen.
    let mut microphone_opening: DeviceOpening<Capture> = None;
    let mut switching_microphone = false;
    // Unmuted before a sleep, which it connected after: muted, as a call
    // slept through comes back.
    if slept_since(asked_look) {
        state.muted = true;
        state.unmute_on_undeafen = false;
        snapshots.send_replace(state.clone());
    }
    // Unmuted or deafened while it connected, which Discord may not have
    // been told as it joined.
    if (state.muted, state.deafened) != (true, false) {
        discord.set_self(guild, &channel, state.muted, state.deafened, false);
    }
    // The window mutes and deafens it as it starts in a moment; should it
    // start any other way, Discord hears of that then.
    let mut starts_said = Some(tokio::time::Instant::now() + STARTS_WAIT);
    // On a stage nobody speaks before Discord says they're a speaker.
    let mut was_audience = {
        let now = discord_states.borrow();
        is_stage(&now, &channel) && (silenced(&now, &channel, &me) || !in_call(&now, &channel, &me))
    };
    if !state.muted && !was_audience && !silenced(&discord_states.borrow(), &channel, &me) {
        microphone_opening =
            open_discord_microphone(state, &reverse, &microphone, &track, &microphone_thread);
    }
    let mut filming: Option<Filming> = None;
    let mut opening: Opening = None;
    let mut cameras = Cameras::start(call.video_frames());
    let mut share: Option<Share> = None;
    let mut starting: Starting = None;
    // Custom Stream Preview: when its picture last went to Discord.
    let mut custom_shown: Option<std::time::Instant> = None;
    let mut watches: Vec<Watch> = Vec::new();
    let mut stopping = Stopping::default();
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
    let (sound_events, mut sounds) = mpsc::unbounded_channel();
    {
        let (discord, events) = (discord.clone(), sound_events.clone());
        let server = (guild != PRIVATE).then(|| guild.to_owned());
        // Asked for together, each told as it comes, whichever is first.
        tokio::spawn(async move {
            let defaults = async {
                let _ = events.send(SoundEvent::Defaults(discord.default_sounds().await));
            };
            let favorites = async {
                let _ = events.send(SoundEvent::Favorites(discord.sound_frecency().await));
            };
            // A server's call lists its most played sounds, as Discord's.
            let top = async {
                if let Some(server) = &server {
                    let _ = events.send(SoundEvent::Top(discord.top_sounds(server).await));
                }
            };
            tokio::join!(defaults, favorites, top);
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
        let mut speakers: Option<Speakers> = None;
        let mut switching_speakers = false;
        // When to try speakers that wouldn't open again.
        let mut speakers_retry: Option<tokio::time::Instant> = None;
        // Said once, not at each try.
        let mut no_speakers_said = false;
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
        // Heard at once, for a camera shared: no picture waits for a tick.
        let mut eyes = crate::hide_eyes::changes();
        // The voice connection dropped, and the call ends when `lost` comes
        // unless Discord says it moved the call meanwhile.
        let mut dropped = false;
        // Why the server Discord last moved the call to didn't take it, said
        // if the call ends for it.
        let mut refused: Option<&'static str> = None;
        // A try to follow failed since the call last connected: it may have
        // asked for the channel, which joins muted.
        let mut tried_in_vain = false;
        // Moved to another channel since the connection last opened.
        let mut moving = Moving::default();
        // Without leave to speak when last looked: its microphone sent
        // nothing.
        let mut was_silenced = false;
        // The call's end-to-end encryption was on; what's wrong with it, and
        // since when; and the warning said for it.
        let mut sealed = false;
        let mut alarm: Option<(Alarm, std::time::Instant)> = None;
        let mut alarm_said: Option<&'static str> = None;
        // Connecting where the call moved. Discord's events, and the old
        // connection's end, wait until it's done.
        let mut following: Following = None;
        let lost = tokio::time::sleep(MOVE_GRACE);
        tokio::pin!(lost);
        // How lately the call asked for a voice server because it had none.
        let mut asking = Asking::default();
        // The gateway's connection dropped: the call ends once `gateway_lost`
        // comes, unless the gateway is back meanwhile.
        let mut gateway_away = false;
        let gateway_lost = tokio::time::sleep(GATEWAY_GRACE);
        tokio::pin!(gateway_lost);
        // The gateway is back, and whether its session has the call is to
        // be seen, once the call isn't already connecting elsewhere.
        let mut rejoin = false;
        // It's a new session: once the call is joined again, so are its
        // streams.
        let mut renewing = false;
        // Since when the call lacks one of its connections.
        let mut trouble: Option<std::time::Instant> = None;
        // Each person's, which shows whether they speak.
        let mut lights = HashMap::new();
        let _required = crate::push_to_talk::Required;
        // Discord's state as it last had this account in the call: with the
        // gateway away it knows nobody in it, until the call is joined again.
        let mut known = discord_states.borrow().clone();
        // When the call last looked, with and without the computer's sleep.
        let mut looked = look();
        // The computer slept through the call, which isn't back yet.
        let mut woke: Option<Waking> = None;
        // Events from before the call came back after that, still unread.
        let mut old_events = 0;
        // Since when the call says it's back muted.
        let mut back_said: Option<std::time::Instant> = None;
        loop {
            // A call slept through comes back, but muted: nobody may be at
            // the microphone any more, nor know it's open again.
            if slept_since(looked) {
                tracing::info!("the computer slept through the call; it comes back muted");
                capture = None;
                microphone_opening = None;
                silence_played();
                state.muted = true;
                state.unmute_on_undeafen = false;
                // Nor is the camera or the screen shared again on its own.
                opening = None;
                if let Some(stopped) = filming.take() {
                    stopped.stop(&mut call);
                    crate::voice::trim_after_call();
                }
                state.camera_phase = CameraPhase::Off;
                if let Some(stopped) = share.take() {
                    stopped.stop(discord, state);
                }
                starting = None;
                ringing = None;
                join_sound = None;
                if std::mem::take(&mut unrung) {
                    state.warning = None;
                }
                following = None;
                moving.went_back = false;
                rejoin = false;
                // The streams watched are asked for again with the call.
                renewing = true;
                dropped = true;
                gateway_lost
                    .as_mut()
                    .reset(tokio::time::Instant::now() + WAKE_GRACE);
                woke = Some(Waking {
                    at: std::time::Instant::now(),
                    answers: None,
                    next: None,
                });
                // The gateway looks at once whether its connection lives.
                backcord_discord::network::nudge();
                snapshots.send_replace(state.clone());
            }
            looked = look();
            if let Some(waking) = woke.as_mut()
                && following.is_none()
            {
                let now = discord_states.borrow().clone();
                let since = waking.at.elapsed();
                if gateway_away
                    || now.status != Status::Online
                    || now.voice_unknown
                    || !answers(since, &discord.gateway_health())
                {
                    waking.answers = None;
                } else if waking.answers.is_none() {
                    waking.answers = Some(std::time::Instant::now());
                }
                let answered = waking.answers.map(|at| at.elapsed());
                let due = waking
                    .next
                    .is_none_or(|next| next <= std::time::Instant::now());
                match after_sleep(&now, guild, &channel, &me, &server.session_id, answered) {
                    // Quietly: no error, which Anti-Disconnect would join
                    // again after.
                    AfterSleep::Over => {
                        tracing::info!("the call slept through is over, or on another client");
                        break;
                    }
                    _ if since >= WAKE_GRACE => {
                        tracing::warn!("the call slept through didn't come back");
                        if guild == PRIVATE {
                            break;
                        }
                        bail!(VOICE_LOST);
                    }
                    // Not before it has read where it was moved meanwhile.
                    AfterSleep::Returns if due && live.is_empty() => {
                        tracing::info!("awake again; connecting the call");
                        rejoin = false;
                        let (mover, discord) = (call.mover(), discord.clone());
                        let (to, room) = (guild.to_owned(), channel.clone());
                        let silent = (state.muted, state.deafened);
                        following = Some(if in_call(&now, &channel, &me) && !moving.has_none() {
                            moving.goes_back();
                            Box::pin(return_to(mover, room, server.clone()))
                        } else {
                            // Should this fail, its server is tried again.
                            moving.went_back = false;
                            // Moved since: on the server Discord named, or
                            // asking for one once that's refused, as asking
                            // may get no answer where it named one already.
                            let named = moving.named.take();
                            Box::pin(follow_channel(mover, discord, to, room, named, silent))
                        });
                    }
                    AfterSleep::Returns | AfterSleep::Waits => {}
                }
            }
            // A new session says who is in voice a little after it's online.
            // Nor before the call has read where it was moved meanwhile.
            if rejoin
                && woke.is_none()
                && following.is_none()
                && !gateway_away
                && live.is_empty()
                && !discord_states.borrow().voice_unknown
            {
                rejoin = false;
                if taken_over(&discord_states.borrow(), &me, &server.session_id) {
                    // As `Live::VoiceElsewhere`, which a new session doesn't
                    // tell of what happened before it.
                    tracing::info!("in voice on another client; ending the call here");
                    break;
                }
                let joined = in_call(&discord_states.borrow(), &channel, &me);
                if dropped && joined {
                    // Resumed, and still in the call as Discord has it: only
                    // the voice connection is missing.
                    tracing::info!("back on the gateway session; connecting the call again");
                    following = Some(if let Some(named) = moving.ended() {
                        // Moved, its old channel's server is no place for it.
                        Box::pin(follow_channel(
                            call.mover(),
                            discord.clone(),
                            guild.to_owned(),
                            channel.clone(),
                            named,
                            (state.muted, state.deafened),
                        ))
                    } else {
                        moving.goes_back();
                        Box::pin(return_to(call.mover(), channel.clone(), server.clone()))
                    });
                } else if !joined {
                    // Back in a new session, which isn't in the call: it
                    // joins again without leaving, as Discord's client.
                    tracing::info!("back on a new gateway session; asking for the call again");
                    renewing = true;
                    following = Some(Box::pin(follow_channel(
                        call.mover(),
                        discord.clone(),
                        guild.to_owned(),
                        channel.clone(),
                        None,
                        (state.muted, state.deafened),
                    )));
                } else {
                    // Resumed: what was muted, deafened or filmed on the
                    // dead connection may never have reached Discord, and
                    // the streams that asked in vain meanwhile ask again.
                    discord.set_self(
                        guild,
                        &channel,
                        state.muted,
                        state.deafened,
                        state.camera_phase == CameraPhase::On,
                    );
                    if let Some(asked) = share
                        .as_mut()
                        .and_then(|going| going.again(discord, guild, &channel, &me, false))
                    {
                        starting = Some(asked);
                    }
                    Watch::again(&mut watches, discord, false, state);
                    snapshots.send_replace(state.clone());
                }
            }
            // A camera unplugged opens again, or the first one still there
            // in its place; with none, filming stops and says so.
            if opening.is_none()
                && let Some(going) = filming.as_mut()
                && going.stalled()
            {
                tracing::warn!("the camera stopped giving pictures; opening it again");
                opening = Some(Box::pin(going.open(state.camera.as_deref())));
            }
            {
                let now = discord_states.borrow();
                if in_call(&now, &channel, &me)
                    || (now.status == Status::Online && !gateway_away && following.is_none())
                {
                    known = now.clone();
                }
            }
            // Someone who left or stopped sharing while the gateway was
            // away: their stream's end was never said, and its tile would
            // load for ever.
            if !gateway_away && !rejoin && woke.is_none() && following.is_none() {
                let now = std::time::Instant::now();
                let mut index = 0;
                while index < watches.len() {
                    let live = is_live(&known, &channel, &watches[index].user);
                    if watches[index].liveness.over(live, now) {
                        tracing::info!("a watched stream's person is live no more; it ends");
                        watches.remove(index).stop(discord, state);
                        snapshots.send_replace(state.clone());
                    } else {
                        index += 1;
                    }
                }
            }
            backcord_discord::soundpad::set_muted(
                state.muted || state.deafened || server_muted(state),
            );
            // Looked at every tick, so the streams come back up once nobody
            // has talked for a moment, which no event says.
            Watch::lower(&mut watches, crate::attenuation::streams_down());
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
            if let Some(going) = share.as_mut() {
                going.follow_sound();
                going.follow_eyes();
                going.follow_camera(filming.is_some());
            }
            let late = std::mem::take(&mut *late_clips());
            if !late.is_empty() {
                for (path, error) in late {
                    // Not one from a call before.
                    if matches!(state.clip, Some(ClipNote::Saving(..))) {
                        clipped(state, path, error);
                    }
                }
                snapshots.send_replace(state.clone());
            }
            // On a stage, the audience's microphone sends nothing, nor that
            // of one invited to speak until they say yes. Out of it, a
            // speaker now or moved to another channel, this account is
            // muted: only its own unmuting opens the microphone. In a voice
            // channel one let speak again is heard again, unless muted.
            let silent = silenced(&known, &channel, &me);
            let audience = silent && is_stage(&known, &channel);
            if was_audience && !audience {
                capture = None;
                microphone_opening = None;
                if stay_muted(state) {
                    tracing::info!("out of a stage's audience: muted until unmuted here");
                    if woke.is_none() {
                        discord.set_self(guild, &channel, state.muted, state.deafened, state.camera_phase == CameraPhase::On);
                    }
                    snapshots.send_replace(state.clone());
                }
            }
            was_audience = audience;
            // Only speakers film or stream: back in the audience, both end.
            if audience && (filming.is_some() || share.is_some() || starting.is_some()) {
                tracing::info!("in a stage's audience: the camera and the stream end");
                opening = None;
                if let Some(stopped) = filming.take() {
                    stopped.stop(&mut call);
                    crate::voice::trim_after_call();
                }
                state.camera_phase = CameraPhase::Off;
                if let Some(stopped) = share.take() {
                    stopped.stop(discord, state);
                }
                starting = None;
                if woke.is_none() {
                    discord.set_self(guild, &channel, state.muted, state.deafened, false);
                }
                snapshots.send_replace(state.clone());
            }
            if silent {
                microphone_opening = None;
                if capture.take().is_some() {
                    tracing::info!("in a stage's audience: the microphone sends nothing");
                }
            } else if was_silenced
                && !state.muted
                && capture.is_none()
                && microphone_opening.is_none()
            {
                switching_microphone = false;
                microphone_opening =
                    open_discord_microphone(state, &reverse, &microphone, &track, &microphone_thread);
            }
            was_silenced = silent;
            // The account's say on its voice in clips, from its settings.
            crate::clips::set_voice(discord_states.borrow().clips_voice_allowed);
            let talking = capture.as_ref().is_some_and(Capture::talking);
            // What's wrong with the microphone, for the dock to say.
            let silence = capture.as_ref().and_then(Capture::silence);
            let struggling = capture.as_ref().is_some_and(Capture::struggling);
            let clipping = capture.as_ref().is_some_and(Capture::clipping);
            // Or with the devices chosen, which others stand in for.
            let away = (
                capture.as_ref().is_some_and(Capture::away),
                speakers.as_ref().is_some_and(Speakers::away),
            );
            if (silence, struggling, clipping, away)
                != (
                    state.silence,
                    state.struggling,
                    state.clipping,
                    (state.microphone_away, state.speakers_away),
                )
            {
                state.silence = silence;
                state.struggling = struggling;
                state.clipping = clipping;
                (state.microphone_away, state.speakers_away) = away;
                snapshots.send_replace(state.clone());
            }
            if speakers_opening.is_none()
                && speakers_retry.is_some_and(|at| at <= tokio::time::Instant::now())
            {
                speakers_retry = None;
                speakers_opening = open_discord_speakers(state, &played);
            }
            if starts_said.is_some_and(|at| at <= tokio::time::Instant::now()) {
                starts_said = None;
                if woke.is_none() {
                    discord.set_self(
                        guild,
                        &channel,
                        state.muted,
                        state.deafened,
                        state.camera_phase == CameraPhase::On,
                    );
                }
            }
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
                let path = crate::clips::unused(
                    folder.join(crate::clips::auto_name(chrono::Local::now())),
                );
                ask_clip(state, &mut watches, &mut share, path, false);
                snapshots.send_replace(state.clone());
            }
            let participants = discord_participants(
                &known,
                &channel,
                &me,
                state,
                &mut lights,
                filming.as_ref().map(|filming| &filming.feed),
                &cameras,
                &call.stats().cameras(),
            );
            cameras.ask(&mut call);
            // With the gateway away nobody may be known to be in the call: its
            // people stay as they were rather than vanish.
            let unknown = gateway_away || woke.is_some();
            if participants != state.participants && !(unknown && participants.is_empty()) {
                state.participants = participants;
                snapshots.send_replace(state.clone());
            }
            // Who speaks changes many times a second: their lights turn, and
            // the call's state isn't said again.
            crate::voice::turn(state.participants.iter().map(|person| {
                let heard = |id: u64| speaking.binary_search(&id).is_ok();
                let on = person.connected
                    && ((person.local && talking && !state.muted)
                        || person.id.parse().is_ok_and(heard));
                (&person.speaking, on)
            }));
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
            trouble = (gateway_away || dropped || following.is_some() || link.reconnecting())
                .then(|| trouble.unwrap_or_else(std::time::Instant::now));
            let phase = connected_phase(trouble);
            if phase != state.phase {
                state.phase = phase;
                snapshots.send_replace(state.clone());
            }
            // A stage, where a move may lead, has none of its own.
            sealed = (sealed || end_to_end) && following.is_none();
            alarm = link.alarm(sealed).map(|now| match alarm {
                Some((before, since)) if before == now => (now, since),
                _ => (now, std::time::Instant::now()),
            });
            let words = alarm
                .filter(|(alarm, since)| {
                    *alarm == Alarm::Stopped || since.elapsed() >= ALARM_AFTER
                })
                .map(|(alarm, _)| alarm_words(alarm));
            if words != alarm_said {
                if let Some(words) = words {
                    tracing::warn!(words, "the call's end-to-end encryption");
                    unrung = false;
                    state.warning = Some(words.to_owned());
                } else if state.warning.as_deref() == alarm_said {
                    state.warning = None;
                }
                alarm_said = words;
                snapshots.send_replace(state.clone());
            }
            if unrung && !alone(&discord_states.borrow(), &channel, &me) {
                unrung = false;
                state.warning = None;
                snapshots.send_replace(state.clone());
            }
            if back_said.is_some_and(|at| !state.muted || at.elapsed() >= WAKE_SAID) {
                back_said = None;
                if state.warning.as_deref() == Some(BACK_MUTED) {
                    state.warning = None;
                    snapshots.send_replace(state.clone());
                }
            }
            let calling = guild == PRIVATE
                && woke.is_none()
                && !state.deafened
                && alone(&known, &channel, &me)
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
                            microphone_opening = None;
                            silence_played();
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
                            if unmute {
                                state.muted = false;
                                state.error = None;
                                if capture.is_none()
                                    && microphone_opening.is_none()
                                    && !silenced(&discord_states.borrow(), &channel, &me)
                                {
                                    switching_microphone = false;
                                    microphone_opening = open_discord_microphone(state, &reverse, &microphone, &track, &microphone_thread);
                                }
                            }
                        }
                        Some(command @ (Command::Deafen(true) | Command::DeafenUnmuted)) => {
                            // The user's own mute stays as it was beneath the deafening, as in Discord's client.
                            state.unmute_on_undeafen |= !state.muted || matches!(command, Command::DeafenUnmuted);
                            capture = None;
                            microphone_opening = None;
                            silence_played();
                            state.muted = true;
                            state.deafened = true;
                            // Watched streams play on: deafening silences the call's voices only.
                            hearing.set_deafened(true);
                        }
                        Some(Command::Devices) => { let _ = devices(state); }
                        Some(Command::Microphone(id)) => {
                            state.microphone = Some(id.clone());
                            Chosen::change(remembered, |kept| kept.microphone = Some(id));
                            if capture.take().is_some() || microphone_opening.is_some() {
                                switching_microphone = true;
                                microphone_opening = open_discord_microphone(state, &reverse, &microphone, &track, &microphone_thread);
                            }
                        }
                        Some(Command::Speaker(id)) => {
                            state.speaker = Some(id.clone());
                            Chosen::change(remembered, |kept| kept.speaker = Some(id));
                            // The old speakers are gone: the mix stops sending to them.
                            speakers = None;
                            hearing.set_output(None);
                            switching_speakers = true;
                            speakers_retry = None;
                            no_speakers_said = false;
                            speakers_opening = open_discord_speakers(state, &played);
                            Watch::speakers(&mut watches, state.speaker.as_deref());
                            hearing.set_sound_speaker(state.soundboard_apart());
                            // Started again on the new ones, if it still rings.
                            ringback = None;
                        }
                        Some(command @ Command::SoundboardSpeaker(_)) => {
                            Chosen::choose(remembered, state, command);
                            hearing.set_sound_speaker(state.soundboard_apart());
                        }
                        Some(Command::Camera(id)) => {
                            if let Some(filming) = &mut filming {
                                opening = Some(Box::pin(filming.open(Some(&id))));
                            }
                            state.camera = Some(id.clone());
                            Chosen::change(remembered, |kept| kept.camera = Some(id));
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
                            Chosen::change(remembered, |kept| kept.camera_quality = quality);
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
                                Chosen::keep_quality(remembered, quality);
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
                            {
                                match going.worker.switch(stream_worker::Source::Screen) {
                                    // Its worker says what took over, and when.
                                    Ok(()) => {
                                        going.asked = going.asked.saturating_add(1);
                                        going.board = stream_worker::picked_board();
                                        going.apart = stream_worker::picked_apart();
                                        going.drop_preview();
                                        // A screen may show from now on.
                                        if let Some(sharing) = state.sharing.as_mut() {
                                            sharing.showing.apart &= going.apart;
                                        }
                                    }
                                    Err(error) => tracing::warn!(error = format!("{error:#}"), "could not switch what's shared"),
                                }
                            }
                        }
                        Some(Command::StreamQuality(quality)) => {
                            state.quality = quality;
                            Chosen::keep_quality(remembered, quality);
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
                        Some(Command::PauseStream(still)) => {
                            if let Some(going) = share.as_mut()
                                && let Some(sharing) = state.sharing.as_mut()
                            {
                                let paused = still.is_some();
                                match going.worker.hold(still) {
                                    Ok(()) => {
                                        sharing.showing.paused = paused;
                                        if paused {
                                            going.drop_preview();
                                        }
                                    }
                                    Err(error) => tracing::warn!(error = format!("{error:#}"), "could not pause the stream"),
                                }
                            }
                        }
                        Some(Command::StreamView(view)) => {
                            if let Some(going) = share.as_mut()
                                && let Some(sharing) = state.sharing.as_mut()
                            {
                                match going.worker.view(view) {
                                    Ok(()) => sharing.showing.view = view,
                                    Err(error) => tracing::warn!(error = format!("{error:#}"), "could not move what viewers see"),
                                }
                            }
                        }
                        Some(Command::StreamAreas(areas)) => {
                            if let Some(going) = share.as_mut() {
                                // One uploading may show what's hidden now.
                                going.drop_preview();
                                if let Err(error) = going.worker.areas(areas) {
                                    tracing::warn!(error = format!("{error:#}"), "could not hide a part of the stream");
                                }
                            }
                        }
                        Some(Command::Board(edit)) => {
                            let shared = state.sharing.as_ref().is_some_and(|sharing| sharing.showing.board);
                            if let Some(going) = share.as_mut()
                                && (shared || (going.switching() && going.board))
                                && let Err(error) = going.worker.board(edit)
                            {
                                tracing::warn!(error = format!("{error:#}"), "could not draw on the whiteboard");
                            }
                            // As below.
                            continue;
                        }
                        Some(Command::StreamInk(ink)) => {
                            if let Some(going) = share.as_mut()
                                && let Err(error) = going.worker.ink(ink)
                            {
                                tracing::warn!(error = format!("{error:#}"), "could not draw on the stream");
                            }
                            // Many a second, and nothing the call says changed.
                            continue;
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
                                    let oldest = watches.remove(0);
                                    stopping.stopped(&oldest.key);
                                    oldest.stop(discord, state);
                                }
                                state.error = None;
                                watches.push(Watch::start(discord, guild, &channel, &user, &stopping, state));
                            }
                        }
                        Some(Command::StopWatching(user)) => {
                            stop_watches(&mut watches, &mut stopping, user.as_deref(), discord, state);
                        }
                        // Played here at once, as Discord's client does,
                        // which leaves out the effect Discord sends back.
                        Some(Command::Soundboard(id)) => {
                            let found = soundboard.find(&discord_states.borrow(), &me, guild, &channel, &id);
                            let through_mic = found.as_ref().is_some_and(|sound| {
                                soundboard.through_mic(&discord_states.borrow(), &me, guild, &channel, sound)
                            });
                            if let Some(sound) = found.as_ref().filter(|_| through_mic && plays_sounds(state)) {
                                // Discord wouldn't play it: it goes as if spoken.
                                let gain = crate::soundboard::gain(&discord_states.borrow());
                                soundboard.play_through_mic(discord, &hearing, &sound.id, sound.volume * gain, true);
                                continue;
                            }
                            if let Some(sound) = found.filter(|_| plays_sounds(state)) {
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
                        Some(Command::LoadSound(id)) => {
                            let found = soundboard.find(&discord_states.borrow(), &me, guild, &channel, &id);
                            if let Some(sound) = found.filter(|_| plays_sounds(state)) {
                                soundboard.fetch(discord, &sound.id);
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
                                let picture = id.as_deref().map(|id| {
                                    let moves = discord_states
                                        .borrow()
                                        .servers
                                        .iter()
                                        .flat_map(|server| server.emojis.iter())
                                        .any(|emoji| emoji.animated && emoji.id == id);
                                    backcord_discord::ready::custom_emoji(id, moves, 48)
                                });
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
                            } else if !soundboard.favorites_came() {
                                // Not come yet, or failed to: asked for again.
                                let _ = sound_events.send(SoundEvent::Refused("Your favorite sounds are still loading. Try again in a moment.".into()));
                                let (discord, events) = (discord.clone(), sound_events.clone());
                                tokio::spawn(async move {
                                    let _ = events.send(SoundEvent::Favorites(discord.sound_frecency().await));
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
                        Some(Command::Clip(path)) => ask_clip(state, &mut watches, &mut share, path, false),
                        Some(Command::ClipOwn(path)) => ask_clip(state, &mut watches, &mut share, path, true),
                        // Nothing of either is told to Discord.
                        Some(Command::Still(user, path)) => {
                            ask_still(state, &mut watches, &user, path);
                            snapshots.send_replace(state.clone());
                            continue;
                        }
                        Some(Command::Freeze(user, on)) => {
                            Watch::freeze(&mut watches, &user, on, state);
                            snapshots.send_replace(state.clone());
                            continue;
                        }
                    }
                    // Not before a call slept through is back, which says it
                    // then: Discord would take this for joining it.
                    if woke.is_none() {
                        discord.set_self(guild, &channel, state.muted, state.deafened, state.camera_phase == CameraPhase::On);
                    }
                    snapshots.send_replace(state.clone());
                }
                opened = device_opened(&mut speakers_opening, "The speakers didn't open in time.") => {
                    speakers_opening = None;
                    match opened {
                        Ok((opened, output)) => {
                            hearing.set_output(Some(output));
                            speakers = Some(opened);
                            speakers_retry = None;
                            no_speakers_said = false;
                            if state.error.as_deref().is_some_and(|error| {
                                error == NO_SPEAKERS || error == SPEAKERS_NOT_SWITCHED
                            }) {
                                state.error = None;
                                snapshots.send_replace(state.clone());
                            }
                            tracing::info!(
                                ms = asked.elapsed().as_millis() as u64,
                                "the call's speakers play, counted from asking to join"
                            );
                        }
                        // Nothing to hear the call with: it goes on, for
                        // the others hear this account, and they're tried
                        // again until some open.
                        Err(error) => {
                            tracing::warn!(error = format!("{error:#}"), "no speakers open for the call");
                            speakers_retry = Some(tokio::time::Instant::now() + SPEAKERS_RETRY);
                            let said = if switching_speakers {
                                SPEAKERS_NOT_SWITCHED
                            } else {
                                NO_SPEAKERS
                            };
                            if !no_speakers_said {
                                no_speakers_said = true;
                                state.error = Some(said.into());
                                snapshots.send_replace(state.clone());
                            }
                        }
                    }
                }
                opened = device_opened(&mut microphone_opening, "The microphone didn't open in time.") => {
                    microphone_opening = None;
                    match opened {
                        Ok(opened) => capture = Some(opened),
                        Err(error) => {
                            state.muted = true;
                            state.error = Some(if switching_microphone {
                                "Could not switch microphone. Refresh devices and choose another.".into()
                            } else {
                                error.to_string()
                            });
                            if woke.is_none() {
                                discord.set_self(guild, &channel, state.muted, state.deafened, state.camera_phase == CameraPhase::On);
                            }
                            snapshots.send_replace(state.clone());
                        }
                    }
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
                    if woke.is_none() {
                        discord.set_self(guild, &channel, state.muted, state.deafened, state.camera_phase == CameraPhase::On);
                    }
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
                        Some(Report::Shares { board, apart, another, done }) => {
                            let mut next = true;
                            if let Some(going) = share.as_mut() {
                                going.done = done;
                                next = !going.switching() || going.apart;
                                if another {
                                    going.drop_preview();
                                }
                            }
                            if let Some(sharing) = state.sharing.as_mut() {
                                sharing.showing.board = board;
                                sharing.showing.apart = apart && next;
                                sharing.showing.changes += u32::from(another);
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
                        // Paused since, or as something else takes over, one of
                        // what was filmed goes nowhere.
                        Some(Report::Preview { thumbnail, still }) => {
                            let paused = state.sharing.as_ref().is_some_and(|sharing| sharing.showing.paused);
                            if let Some(going) = share.as_mut()
                                && preview_goes(paused || going.switching(), still)
                            {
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
                        Some(Report::Traffic { sent_kbps, received_kbps, tasks, straight }) => {
                            crate::video_in::worker_traffic("", sent_kbps, received_kbps, tasks);
                            // The first one says so to the window, which
                            // tells of it.
                            if !(straight && backcord_discord::voice_relay::stream_went_straight()) {
                                continue;
                            }
                        }
                        // Only a video's worker reports these.
                        Some(
                            Report::Opened { .. }
                            | Report::Needs { .. }
                            | Report::Finished
                            | Report::Quality { .. }
                            | Report::Receiving { .. }
                            | Report::Screen { .. }
                            | Report::Rehearsed(_),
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
                            if let Some(going) = share.as_mut()
                                && going.notify
                                && guild != PRIVATE
                                && let Some(key) = going.key.clone()
                            {
                                // Once, however often the stream moves.
                                going.notify = false;
                                let discord = discord.clone();
                                tokio::spawn(async move {
                                    if let Err(error) = discord.notify_stream(&key).await {
                                        tracing::warn!(error = format!("{error:#}"), "could not tell friends of the stream");
                                    }
                                });
                            }
                        }
                        // Asked for again once the gateway is back.
                        Err(error) if (gateway_away || renewing || following.is_some() || error.is::<stream::SessionRenewed>()) && share.is_some() => {
                            tracing::info!(error = format!("{error:#}"), "the stream waits for the gateway");
                            if let Some(going) = share.as_mut() {
                                going.interrupted = true;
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
                            soundboard.refused_natively();
                            // Deafened or muted by the server since the click.
                            if plays_sounds(state) {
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
                    let event = match event {
                        WatchEvent::Report(Some(report)) => match beyond_measures(&user, report) {
                            Some(report) => WatchEvent::Report(Some(report)),
                            None => continue,
                        },
                        event => event,
                    };
                    match event {
                        WatchEvent::Opened(Ok(server)) => {
                            noted(Kind::Event, "stream_watch_started", &[("user_id", user.clone())]);
                            if let Err(error) = watches[index].open(&server, state)
                            {
                                tracing::warn!(error = format!("{error:#}"), "could not watch the stream");
                                stop = Some(Some(format!("{error:#}")));
                            }
                        }
                        // Refused to an old gateway session: it's asked for
                        // again once the call is in the new one.
                        WatchEvent::Opened(Err(error)) if error.is::<stream::SessionRenewed>() => {
                            tracing::info!("a watched stream waits for a new gateway session");
                            watches[index].interrupted(state);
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
                        WatchEvent::Report(Some(Report::Ended { error })) => stop = Some(error),
                        WatchEvent::Report(Some(Report::Clipped { path, error })) => clipped(state, path, error),
                        WatchEvent::Report(Some(
                            Report::Sharing { .. }
                            | Report::Shares { .. }
                            | Report::Sending(_)
                            | Report::Receiving { .. }
                            | Report::Traffic { .. }
                            | Report::Preview { .. }
                            | Report::Opened { .. }
                            | Report::Needs { .. }
                            | Report::Finished
                            | Report::Screen { .. }
                            | Report::Rehearsed(_),
                        )) => {}
                        WatchEvent::Report(None) => stop = Some(None),
                    }
                    if let Some(error) = stop {
                        if gateway_away || renewing || following.is_some() {
                            tracing::info!(?error, "a watched stream waits for the gateway");
                            watches[index].interrupted(state);
                        } else {
                            watches.remove(index).stop(discord, state);
                            state.error = error;
                        }
                    }
                    snapshots.send_replace(state.clone());
                }
                Some((event, old)) = next_live(&mut live, &mut old_events), if following.is_none() => match event {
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
                                .map(|id| backcord_discord::ready::custom_emoji(id, reacted.animated, 48));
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
                    // the call ends now, not once the connection drops. After a
                    // sleep it's Discord giving up on the sleeper instead,
                    // which may be read only once the call is back.
                    Live::VoiceLeft { guild: left } if left == guild && woke.is_none() && !old => {
                        // Said before the loop saw to the sleep.
                        if slept_since(looked) {
                            continue;
                        }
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
                        // The streamer stopped, or Discord ended watching;
                        // not one stopped here and watched again since.
                        if !stopping.ended(&stream_key)
                            && let Some(index) = watches.iter().position(|watch| watch.key == stream_key)
                        {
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
                        // What was shared was for the people of the channel
                        // left: it ends here, whether or not Discord says
                        // so. One still being chosen goes live where this
                        // account is now.
                        if let Some(stopped) = share.take_if(|going| going.key.is_some()) {
                            stopped.stop(discord, state);
                            starting = None;
                            state.error = Some(MOVED_WHILE_LIVE.into());
                        }
                        snapshots.send_replace(state.clone());
                        moving = Moving::to_channel();
                    }
                    // Moved while the computer slept: it comes back there.
                    Live::VoiceMoved { guild: moved, server: next } if moved == guild && woke.is_some() => {
                        moving.named = moving.moved.then(|| next.clone());
                        moving.went_back = false;
                        server = next;
                    }
                    // Discord moved the call to another voice server: the
                    // call carries on there.
                    Live::VoiceMoved { guild: moved, server: next } if moved == guild => {
                        if dropped || next.endpoint != server.endpoint || next.token != server.token {
                            tracing::info!("Discord moved the call to another voice server");
                            noted(Kind::Network, "reconnect_attempt", &[("reason", "moved to another voice server".to_owned()), ("endpoint", next.endpoint.clone())]);
                            moving.named = None;
                            // Its place from now on, refused or not: the old
                            // server may still take the call, alone there.
                            server = next.clone();
                            following = Some(Box::pin(follow_server(
                                call.mover(),
                                channel.clone(),
                                next,
                            )));
                        } else {
                            // The same server as now: kept, should Discord
                            // end the connection for the move next.
                            moving.named = Some(next);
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
                // After what Discord said before it: moved on or back since,
                // asking for the channel read last would move the account.
                Some(reason) = endings.recv(), if following.is_none() && live.is_empty() => {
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
                    if woke.is_none() && let Some(named) = moving.ended() {
                        following = Some(Box::pin(follow_channel(
                            call.mover(),
                            discord.clone(),
                            guild.to_owned(),
                            channel.clone(),
                            named,
                            (state.muted, state.deafened),
                        )));
                    }
                }
                result = followed(&mut following) => {
                    following = None;
                    // Cut off by a sleep, which is seen to first.
                    if slept_since(looked) {
                        continue;
                    }
                    if let (Err(why), Some(waking)) = (&result, woke.as_mut()) {
                        tracing::info!(?why, "the call slept through isn't back yet; trying again");
                        // Refused by the server it had, it asks at once.
                        let wait = if moving.went_back { Duration::ZERO } else { WAKE_RETRY };
                        waking.next = Some(std::time::Instant::now() + wait);
                        continue;
                    }
                    match result {
                        Ok((next, unmute)) => {
                            // Why the old connection ended, said meanwhile:
                            // the call has already moved on from it.
                            while endings.try_recv().is_ok() {}
                            server = next;
                            refused = None;
                            on_server.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone_from(&server.endpoint);
                            dropped = false;
                            moving = Moving::default();
                            let slept = woke.take().is_some();
                            if slept {
                                old_events = live.len();
                            }
                            if slept && state.muted && alarm_said.is_none() {
                                state.warning = Some(BACK_MUTED.to_owned());
                                back_said = Some(std::time::Instant::now());
                            }
                            if std::mem::take(&mut tried_in_vain) || unmute {
                                discord.set_self(guild, &channel, state.muted, state.deafened, state.camera_phase == CameraPhase::On);
                            }
                            // A new session knows none of the call's streams;
                            // otherwise only those cut off meanwhile ask.
                            let renewed = std::mem::take(&mut renewing);
                            if let Some(asked) = share.as_mut().and_then(|going| going.again(discord, guild, &channel, &me, renewed)) {
                                starting = Some(asked);
                            }
                            Watch::again(&mut watches, discord, renewed, state);
                            snapshots.send_replace(state.clone());
                        }
                        // The call asks for its place or ends when `lost`
                        // comes, unless Discord says meanwhile, or said
                        // already, where it is. One moved, or refused by the
                        // server it had, asks at once.
                        Err(why) => {
                            dropped = true;
                            refused = why.or(refused);
                            tried_in_vain = true;
                            let asks_now = moving.has_none() && !moving.tried;
                            let wait = if asks_now { Duration::ZERO } else { MOVE_GRACE };
                            lost.as_mut().reset(tokio::time::Instant::now() + wait);
                        }
                    }
                }
                () = &mut lost, if dropped && woke.is_none() && following.is_none() && !gateway_away && !rejoin && live.is_empty() => {
                    if slept_since(looked) {
                        continue;
                    }
                    // Discord still counts this account in the call, so its
                    // voice server gave the session up (4006), or the network
                    // was away: the call goes back to its server, or asks for
                    // one again, as Discord's client does. Not after being
                    // disconnected, which takes the account out of the call.
                    // Moved, its events say where it is, before the snapshot.
                    let there = moving.moved || in_call(&discord_states.borrow(), &channel, &me);
                    // Lost again soon after it came back, it waits longer
                    // each time, reconnecting, rather than hammer Discord.
                    if there && !moving.has_none() && let Some(until) = asking.waits_until(tokio::time::Instant::now()) {
                        lost.as_mut().reset(until);
                        continue;
                    }
                    if !there || !moving.asks() {
                        bail!(refused.unwrap_or(VOICE_LOST));
                    }
                    tracing::info!("the voice connection is lost; asking for the call again");
                    // Refused by the server it had, it's the same loss still.
                    if !moving.has_none() {
                        asking.asks(tokio::time::Instant::now());
                    }
                    let (mover, discord) = (call.mover(), discord.clone());
                    let (guild, channel) = (guild.to_owned(), channel.clone());
                    let silent = (state.muted, state.deafened);
                    // Moved, its old channel's server is no place for it.
                    following = Some(if moving.has_none() {
                        Box::pin(follow_channel(mover, discord, guild, channel, None, silent))
                    } else {
                        moving.goes_back();
                        Box::pin(return_to(mover, channel, server.clone()))
                    });
                }
                () = &mut gateway_lost, if gateway_away => {
                    if slept_since(looked) {
                        continue;
                    }
                    if woke.is_some() && guild == PRIVATE {
                        break;
                    }
                    bail!(GATEWAY_LOST);
                }
                changed = discord_states.changed() => {
                    if changed.is_err() {
                        bail!(GATEWAY_LOST);
                    }
                    let online = discord_states.borrow().status == Status::Online;
                    if !online && !gateway_away {
                        tracing::info!("Discord's gateway is away; the call goes on meanwhile");
                        gateway_away = true;
                        gateway_lost.as_mut().reset(tokio::time::Instant::now() + GATEWAY_GRACE);
                    } else if online && std::mem::take(&mut gateway_away) {
                        rejoin = true;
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
                Ok(()) = eyes.changed() => {}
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
    stop_watches(&mut watches, &mut stopping, None, discord, state);
    // It's still saved, but nothing is left to note it.
    if matches!(state.clip, Some(ClipNote::Saving(..))) {
        state.clip = None;
    }
    // Said as it leaves, so its sound tells a lost call from one left.
    // One left keeps nothing that went wrong in it (a stream ended, a camera
    // that didn't open), which would read as why it ended.
    state.error = result.as_ref().err().map(ToString::to_string);
    state.phase = Phase::Leaving;
    snapshots.send_replace(state.clone());
    drop(ringback);
    drop(capture);
    drop(microphone_opening);
    drop(opening);
    if let Some(stopped) = filming.take() {
        stopped.stop(&mut call);
    }
    drop(cameras);
    hearing.set_output(None);
    call.leave();
    // What's left of a SoundPad sound, or of the sentences waiting for
    // Loquendo, would play into the next call.
    silence_played();
    backcord_discord::soundpad::set_muted(false);
    backcord_discord::soundpad::set_calling(false);
    discord.leave(guild);
    result
}

/// How long after no speakers opened they're tried again.
const SPEAKERS_RETRY: Duration = Duration::from_secs(5);
const GATEWAY_LOST: &str = "Lost the connection to Discord. Join again when it's back.";
const VOICE_LOST: &str = "Discord voice disconnected. Join again to reconnect.";
const MOVED_WHILE_LIVE: &str = "You were moved to another channel, so your stream ended.";
const NO_SPEAKERS: &str =
    "BACKCORD can't open any speakers, so you can't hear the call yet. It keeps trying.";
const SPEAKERS_NOT_SWITCHED: &str =
    "Could not switch speakers. Refresh devices and choose another.";

/// How long after a call that lost its voice server asked for one it may ask
/// again, doubling with each ask up to [`ASK_LONGEST`].
const ASK_AGAIN: Duration = Duration::from_secs(8);
/// The longest wait between two asks, shorter than a call without a
/// connection waits for its next (`call_connection.rs`, 90 s). After twice
/// this without one, the waits start over.
const ASK_LONGEST: Duration = Duration::from_secs(60);

/// How a call that keeps losing its voice server spaces out its asks for one.
#[derive(Default)]
struct Asking {
    last: Option<tokio::time::Instant>,
    in_a_row: u32,
}

impl Asking {
    /// When the call may ask again; none when it may now.
    fn waits_until(&self, now: tokio::time::Instant) -> Option<tokio::time::Instant> {
        let doubled = 1 << self.in_a_row.saturating_sub(1).min(8);
        let until = self.last? + ASK_AGAIN.saturating_mul(doubled).min(ASK_LONGEST);
        (until > now).then_some(until)
    }

    /// Counts an ask, made now.
    fn asks(&mut self, now: tokio::time::Instant) {
        if self.last.is_some_and(|at| now - at >= ASK_LONGEST * 2) {
            self.in_a_row = 0;
        }
        self.in_a_row += 1;
        self.last = Some(now);
    }
}

/// How long connecting to the voice server a call moved to may take.
const MOVE_TIMEOUT: Duration = Duration::from_secs(15);

/// What's played through the microphone ends: SoundPad's sound, and Parla con
/// Loquendo's speech with the sentences still waiting to go into the call,
/// each of which would at its turn, muted or not. Those only heard here go
/// on.
pub(crate) fn silence_played() {
    crate::tts_mic::stop_call();
    backcord_discord::soundpad::stop();
}

/// Whether the soundboard's sounds play into the call: not while deafened,
/// nor muted by the server, as in Discord's client.
fn plays_sounds(state: &State) -> bool {
    !state.deafened && !server_muted(state)
}

/// Whether a server has muted this account in the call.
fn server_muted(state: &State) -> bool {
    state
        .participants
        .iter()
        .any(|person| person.local && person.server_muted)
}

/// A microphone or speakers opening on a thread of their own, as a device
/// may take seconds, a Bluetooth headset's say, and the call's commands, its
/// Leave among them, would wait. Let go of, what opens after all closes at
/// once.
type DeviceOpening<T> = Option<oneshot::Receiver<Result<T>>>;

/// The call's speakers, and where its mix goes to play on them.
type OpenedSpeakers = (Speakers, std::sync::mpsc::SyncSender<Vec<i16>>);

/// Runs `open` on a thread of its own rather than on Tokio's blocking ones,
/// which the call's runtime would wait for as it ends.
fn open_aside<T: Send + 'static>(
    open: impl FnOnce() -> Result<T> + Send + 'static,
) -> DeviceOpening<T> {
    let (done, opened) = oneshot::channel();
    let started = std::thread::Builder::new()
        .name("backcord-device-opening".into())
        .spawn(move || {
            let _ = done.send(open());
        });
    if let Err(error) = started {
        tracing::warn!(%error, "could not start opening a sound device");
    }
    Some(opened)
}

/// The device opened, or never while none is opening; `late` when its
/// thread ended without a word.
async fn device_opened<T>(opening: &mut DeviceOpening<T>, late: &'static str) -> Result<T> {
    match opening {
        Some(opening) => opening.await.unwrap_or_else(|_| Err(anyhow!(late))),
        None => std::future::pending().await,
    }
}

/// Starts opening the chosen speakers, or the system default if they're
/// gone.
fn open_discord_speakers(
    state: &State,
    played: &std::sync::mpsc::SyncSender<Vec<i16>>,
) -> DeviceOpening<OpenedSpeakers> {
    let (speaker, played) = (state.speaker.clone(), played.clone());
    open_aside(move || open_speakers(speaker, &played))
}

fn open_speakers(
    speaker: Option<String>,
    played: &std::sync::mpsc::SyncSender<Vec<i16>>,
) -> Result<OpenedSpeakers> {
    let opened = match discord_audio::speakers(speaker.as_deref(), played.clone()) {
        Ok(opened) => opened,
        Err(error) if speaker.is_some() => {
            tracing::warn!(%error, "using the default speakers");
            discord_audio::speakers(None, played.clone())?
        }
        Err(error) => return Err(error),
    };
    backcord_discord::devtools::event(
        backcord_discord::devtools::Kind::Event,
        "audio_output_initialized",
        "Voice",
        &[(
            "device",
            speaker.unwrap_or_else(|| "system default".to_owned()),
        )],
    );
    Ok(opened)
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

/// Whether `channel` is a stage.
fn is_stage(snapshot: &Snapshot, channel: &str) -> bool {
    snapshot.servers.iter().any(|server| {
        server
            .voice_channels
            .iter()
            .any(|found| found.id == channel && found.stage)
    })
}

/// Mutes one who comes out of a stage's audience, whatever they had chosen
/// before, undeafening later included; whether that changed anything.
fn stay_muted(state: &mut State) -> bool {
    let unmutes = std::mem::take(&mut state.unmute_on_undeafen);
    !std::mem::replace(&mut state.muted, true) || unmutes
}

/// Muting or deafening asked while the call connects, with no microphone
/// open yet: how it starts, by the rules of one that's connected.
fn silence_joining(state: &mut State, command: &Command) {
    match command {
        Command::Mute(true) => {
            state.muted = true;
            state.unmute_on_undeafen = false;
        }
        // Unmuting while deafened means wanting to talk, which needs
        // hearing too; undeafening unmutes only one who wasn't muted when
        // deafening.
        Command::Mute(false) | Command::Deafen(false) => {
            let unmute = std::mem::take(&mut state.unmute_on_undeafen)
                || matches!(command, Command::Mute(false));
            state.deafened = false;
            if unmute {
                state.muted = false;
            }
        }
        Command::Deafen(true) | Command::DeafenUnmuted => {
            state.unmute_on_undeafen |= !state.muted || matches!(command, Command::DeafenUnmuted);
            state.muted = true;
            state.deafened = true;
        }
        _ => {}
    }
}

/// Starts opening the chosen microphone, or the system default if it's gone.
fn open_discord_microphone(
    state: &State,
    reverse: &discord_audio::Reverse,
    microphone: &backcord_discord::voice::Microphone,
    track: &backcord_discord::voice::Track,
    thread: &Arc<discord_audio::MicrophoneThread>,
) -> DeviceOpening<Capture> {
    // Hardening's Allow microphone: refused, the call goes on without it.
    let refused = crate::hardening::refusal(crate::hardening::Device::Microphone);
    let chosen = state.microphone.clone();
    let (reverse, microphone) = (reverse.clone(), microphone.clone());
    let (track, thread) = (track.clone(), thread.clone());
    open_aside(move || match refused {
        Some(why) => Err(anyhow!(why)),
        None => open_microphone(chosen, &reverse, &microphone, &track, &thread),
    })
}

fn open_microphone(
    chosen: Option<String>,
    reverse: &discord_audio::Reverse,
    microphone: &backcord_discord::voice::Microphone,
    track: &backcord_discord::voice::Track,
    thread: &discord_audio::MicrophoneThread,
) -> Result<Capture> {
    let open = |id: Option<&str>| {
        discord_audio::capture(
            thread,
            id,
            reverse.clone(),
            microphone.clone(),
            track.clone(),
        )
    };
    let opened = match open(chosen.as_deref()) {
        Ok(capture) => Ok((capture, chosen)),
        Err(error) if chosen.is_some() => {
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
/// `cameras`, which keeps one for each who films. Each keeps their light of
/// `lights` for as long as they're there.
#[allow(
    clippy::too_many_arguments,
    reason = "each says something about a different person"
)]
fn discord_participants(
    snapshot: &backcord_discord::service::Snapshot,
    channel: &str,
    me: &str,
    state: &State,
    lights: &mut HashMap<String, Light>,
    own: Option<&crate::picture::Feed>,
    cameras: &Cameras,
    announced: &[u64],
) -> Vec<Participant> {
    let members = snapshot.voice.get(channel).into_iter().flatten();
    let stage = is_stage(snapshot, channel);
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
                speaking: light_of(lights, &member.user_id),
                connected: true,
                problem: None,
                avatar: Some(member.avatar.clone()),
                decoration: member.decoration.clone(),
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
    // A stage's speakers first, then who listens, each in Discord's order.
    if stage {
        participants.sort_by_key(Participant::listens);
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
                speaking: light_of(lights, &member.user_id),
                connected: false,
                problem: Some("Calling...".into()),
                avatar: Some(member.avatar.clone()),
                decoration: member.decoration.clone(),
                streaming: false,
                video: None,
                audience: false,
                requested_to_speak: None,
            });
        }
    }
    participants.sort_by_key(|person| std::cmp::Reverse(person.local));
    if lights.len() > participants.len() {
        lights.retain(|id, _| participants.iter().any(|person| person.id == *id));
    }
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
