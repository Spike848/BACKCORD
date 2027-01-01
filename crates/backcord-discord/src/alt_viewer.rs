//! BadgeFarmer's stream viewer: a second account of the person's, kept in
//! BACKCORD's saved accounts, signed in on a gateway session of its own. It
//! follows the person into their voice channel, muted and deafened, and
//! watches their Go Live, so Discord counts the stream's hours for the
//! Streaming badge. It never connects to the call's audio, and asks the
//! stream's server for no video at all, so nothing is received, decoded or
//! played: only the gateway and the stream's signalling stay open.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::{
    sync::oneshot,
    task::JoinHandle,
    time::{Duration, Instant},
};

use crate::{
    event::Event,
    gateway::{Dispatch, Gateway, Reconnects},
    ready::PRIVATE,
    stream::{self, Opening},
    voice_batch,
};

/// How the alt stands, for BadgeFarmer's dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Connecting,
    /// Signed in as this name, waiting for the person to join a voice channel.
    WaitingCall(String),
    /// In the person's channel, waiting for their stream.
    WaitingStream(String),
    /// Watching it.
    Watching(String),
    /// In the call, keeping the person company without watching.
    InCall(String),
    /// Joining the person's server by an invite first.
    Joining(String),
    /// Discord asked for a captcha to join the server: the person solves
    /// it on the page at this address (the name, then the page).
    Captcha(String, String),
    /// Asked to join its channel a few times, Discord let it in none of
    /// them: the name, and why as far as the alt can tell. It keeps
    /// asking, more slowly, in case a place frees up.
    Refused(String, Refusal),
    /// Stopped, with why when it wasn't asked to.
    Ended(Option<String>),
}

/// Why Discord doesn't let a henchman into its voice channel. Discord
/// answers a join it refuses with nothing at all: the alt tells why from
/// the server as it sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The channel holds as many as its user limit already.
    Full,
    /// The account may not see the channel, or not connect to it.
    NoPermission,
    /// The account isn't in the channel's server.
    NotInServer,
    /// None of those: Discord didn't say why.
    NoAnswer,
}

/// What a second account does once it's with the person.
#[derive(Clone)]
pub struct Follow {
    /// Watch the person's streams (BadgeFarmer), or only keep them company
    /// (Summon Henchmen).
    pub watch: bool,
    /// Muted and deafened, as others see it, or neither.
    pub quiet: bool,
    /// A henchman stays in its channel once the person leaves voice,
    /// rather than leaving with them; it still follows them to another.
    pub stay: bool,
    /// A henchman's camera, stream and place, changed while it's there.
    pub control: Option<tokio::sync::watch::Receiver<Control>>,
    /// Where an invite to the person's server comes from, for an account
    /// that isn't in it; none leaves it out.
    pub invite: Option<Arc<InviteSource>>,
}

/// An invite to the person's server, made once for every account that
/// needs it: the server's Custom Invite Link where it has one, else an
/// invite to the voice channel made by the person's account.
pub struct InviteSource {
    discord: crate::service::Discord,
    guild: String,
    channel: String,
    made: tokio::sync::Mutex<Option<String>>,
    /// Whose turn it is to show a captcha: one at a time.
    turn: tokio::sync::Mutex<()>,
}

impl InviteSource {
    pub fn new(discord: crate::service::Discord, guild: String, channel: String) -> Self {
        Self {
            discord,
            guild,
            channel,
            made: tokio::sync::Mutex::new(None),
            turn: tokio::sync::Mutex::new(()),
        }
    }

    async fn code(&self) -> Result<String> {
        let mut made = self.made.lock().await;
        if let Some(code) = made.as_ref() {
            return Ok(code.clone());
        }
        // The Custom Invite Link, as any member reads it from the server;
        // or, for one who manages it, from its settings.
        let mut vanity = self.discord.vanity_code(&self.guild).await.ok().flatten();
        if vanity.is_none() {
            vanity = self
                .discord
                .vanity(&self.guild)
                .await
                .ok()
                .and_then(|vanity| vanity.code)
                .filter(|code| !code.is_empty());
        }
        let code = match vanity {
            Some(code) => code,
            // Half an hour, as many uses as needed.
            None => self
                .discord
                .create_invite(&self.channel, 1800, 0, false, false)
                .await
                .context("the server has no Custom Invite Link and your account can't make invites there")?,
        };
        *made = Some(code.clone());
        Ok(code)
    }
}

/// How often the alt looks again at a watch that didn't open or ended.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// How long a watch waits for Discord to say where the stream is served.
const OPEN_FOR: Duration = Duration::from_secs(15);
/// The wait before watching again after the last try failed.
const WATCH_AGAIN: Duration = Duration::from_secs(10);
/// Joins asked with no voice state from Discord before the alt says it's
/// refused; it keeps asking after, every [`join_wait`].
const JOIN_TRIES: u32 = 3;

/// The wait after the `asked`th join asked with no voice state from
/// Discord before asking again: 5 s, then 7, then 10, then every 30 s.
fn join_wait(asked: u32) -> Duration {
    Duration::from_secs(match asked {
        0 | 1 => 5,
        2 => 7,
        3 => 10,
        _ => 30,
    })
}

/// The joins asked since the alt was last in its channel, and when the
/// last one was.
#[derive(Debug, Default)]
struct Asks {
    count: u32,
    last: Option<Instant>,
    /// The channel they're for, and its server.
    into: Option<(String, String)>,
}

impl Asks {
    /// Starts over for another channel than they were for, and says so: one
    /// full says nothing of the next.
    fn aim(&mut self, guild: &str, channel: &str) -> bool {
        let same = self
            .into
            .as_ref()
            .is_some_and(|(at, in_it)| at == guild && in_it == channel);
        if !same {
            *self = Self {
                into: Some((guild.to_owned(), channel.to_owned())),
                ..Self::default()
            };
        }
        !same
    }

    /// Whether to ask to join again: none asked yet, or the wait after the
    /// last one has passed with no answer.
    fn due(&self, now: Instant) -> bool {
        self.last
            .is_none_or(|at| now.saturating_duration_since(at) >= join_wait(self.count))
    }

    /// Whether Discord has been asked enough times, with no answer, for
    /// the alt to say it's refused.
    fn given_up(&self) -> bool {
        self.count >= JOIN_TRIES
    }
}

/// Why `me`, holding `roles` (when known), isn't let into `channel` of
/// `server` (none: the alt isn't in it), where `there` others are in voice.
/// A full channel still takes one who may move members, as in Discord.
fn refusal(
    server: Option<&crate::ready::Server>,
    me: &str,
    roles: Option<&[String]>,
    channel: &str,
    there: usize,
) -> Refusal {
    use crate::ready::{Access, permission::MOVE_MEMBERS};
    let Some(server) = server else {
        return Refusal::NotInServer;
    };
    let Some(found) = server.channel(channel) else {
        return Refusal::NoPermission;
    };
    if found.obfuscated
        || roles.is_some_and(|roles| server.access(found, me, roles) != Access::Join)
    {
        return Refusal::NoPermission;
    }
    let limit = usize::try_from(found.user_limit).unwrap_or(usize::MAX);
    let moves =
        roles.is_some_and(|roles| server.channel_permissions(found, me, roles) & MOVE_MEMBERS != 0);
    if limit > 0 && there >= limit && !moves {
        Refusal::Full
    } else {
        Refusal::NoAnswer
    }
}

/// Who is in which voice channel, by user id, as (server, channel): from
/// the voice states of `guild`, a guild object of READY, READY_SUPPLEMENTAL
/// or GUILD_CREATE.
fn learn_voices(voices: &mut HashMap<String, (String, String)>, guild: &Value) {
    let Some(id) = guild["id"].as_str() else {
        return;
    };
    for state in guild["voice_states"].as_array().into_iter().flatten() {
        if let (Some(user), Some(channel)) =
            (state["user_id"].as_str(), state["channel_id"].as_str())
        {
            voices.insert(user.to_owned(), (id.to_owned(), channel.to_owned()));
        }
    }
}

/// The alt's roles in each of its servers, from READY's `merged_members`,
/// which lists the members of each guild in the order of `guilds`.
fn roles_at_ready(ready: &Value, me: &str) -> HashMap<String, Vec<String>> {
    let guilds = ready["guilds"].as_array().into_iter().flatten();
    let members = ready["merged_members"].as_array().into_iter().flatten();
    guilds
        .zip(members)
        .filter_map(|(guild, members)| {
            let member = members
                .as_array()?
                .iter()
                .find(|member| member["user_id"].as_str() == Some(me))?;
            let roles = member["roles"]
                .as_array()?
                .iter()
                .filter_map(|role| role.as_str().map(str::to_owned))
                .collect();
            Some((guild["id"].as_str()?.to_owned(), roles))
        })
        .collect()
}

/// What the alt knows of its servers, to tell why it isn't let in.
#[derive(Default)]
struct Seen {
    servers: HashMap<String, crate::ready::Server>,
    roles: HashMap<String, Vec<String>>,
    voices: HashMap<String, (String, String)>,
}

impl Seen {
    fn at_ready(ready: &Value, me: &str) -> Self {
        let mut seen = Self {
            servers: crate::ready::servers(ready)
                .into_iter()
                .map(|server| (server.id.clone(), server))
                .collect(),
            roles: roles_at_ready(ready, me),
            voices: HashMap::new(),
        };
        seen.learn_guilds(ready);
        seen
    }

    /// The voice states of READY's or READY_SUPPLEMENTAL's guilds.
    fn learn_guilds(&mut self, data: &Value) {
        for guild in data["guilds"].as_array().into_iter().flatten() {
            learn_voices(&mut self.voices, guild);
        }
    }

    /// Why `me` isn't let into `channel` of `guild`.
    fn refusal(&self, me: &str, guild: &str, channel: &str) -> (Refusal, u32, usize) {
        let there = self
            .voices
            .iter()
            .filter(|(user, (in_guild, in_channel))| {
                user.as_str() != me && in_guild == guild && in_channel == channel
            })
            .count();
        let server = self.servers.get(guild);
        let limit = server
            .and_then(|server| server.channel(channel))
            .map_or(0, |found| found.user_limit);
        let roles = self.roles.get(guild).map(Vec::as_slice);
        (refusal(server, me, roles, channel, there), limit, there)
    }
}

/// Where the person is in voice, as the alt sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Spot {
    guild: String,
    channel: String,
    streaming: bool,
}

impl Spot {
    fn key(&self, streamer: &str) -> String {
        stream::key(&self.guild, &self.channel, streamer)
    }
}

/// A stream the alt watches, or asked to.
struct Watch {
    key: String,
    opening: Opening,
    asked: Instant,
    viewer: Option<(oneshot::Sender<()>, JoinHandle<Result<()>>)>,
}

impl Watch {
    fn stop(self) {
        if let Some((stop, _)) = self.viewer {
            let _ = stop.send(());
        }
    }
}

/// What a henchman is told while it's there, without leaving and coming
/// again: its camera, its stream, and a voice channel it's moved to.
#[derive(Clone, Debug, Default)]
pub struct Control {
    /// Its camera shows on, as its voice state says, while it films
    /// nothing.
    pub camera: bool,
    /// It goes live in its channel: these H264 access units (Annex B), each
    /// a keyframe of a 2 by 2 black picture, sent in turn at one a second
    /// ([`LIVE_SIZE`]).
    pub live: Option<Arc<Vec<Vec<u8>>>>,
    /// The voice channel it was moved to, by server and channel: it stays
    /// there, rather than following the person, until it's called back.
    pub parked: Option<(String, String)>,
    /// Auto Voice Status, as the person set it: kept in a channel it's in
    /// apart from them.
    pub status: Option<ChannelStatus>,
}

/// The voice channel status a henchman keeps in a channel of its own, as
/// the person's Auto Voice Status: `status` may hold custom emoji in
/// Discord's form (`<:name:id>`), `plain` is the one without.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelStatus {
    pub status: String,
    pub plain: String,
    /// The voice channels left alone, by id.
    pub excluded: Vec<String>,
}

impl ChannelStatus {
    /// The statuses to try in turn: with its custom emoji first when the
    /// account has Nitro, which other servers' emoji need, else the plain
    /// one, or the status with its custom emoji left out.
    fn tries(&self, nitro: bool) -> Vec<String> {
        let stripped = without_custom_emoji(&self.status);
        let custom = stripped != self.status.trim();
        let order = if nitro || !custom {
            [self.status.trim().to_owned(), self.plain.trim().to_owned()]
        } else {
            [self.plain.trim().to_owned(), stripped]
        };
        let mut tries: Vec<String> = Vec::new();
        for status in order {
            if !status.is_empty() && !tries.contains(&status) {
                tries.push(status);
            }
        }
        tries
    }

    /// Whether `seen`, a channel's status, is one it would set itself, so
    /// henchmen with and without Nitro don't undo each other.
    fn holds(&self, seen: &str) -> bool {
        let seen = seen.trim();
        [
            self.status.trim().to_owned(),
            self.plain.trim().to_owned(),
            without_custom_emoji(&self.status),
        ]
        .iter()
        .any(|status| !status.is_empty() && status == seen)
    }
}

/// `text` without its custom emoji (`<:name:id>`, `<a:name:id>`), spaces
/// tidied.
fn without_custom_emoji(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let emoji = tail.find('>').filter(|end| {
            let inner = &tail[1..*end];
            let inner = inner.strip_prefix('a').unwrap_or(inner);
            let mut parts = inner.split(':');
            matches!(
                (parts.next(), parts.next(), parts.next(), parts.next()),
                (Some(""), Some(name), Some(id), None)
                    if !name.is_empty() && !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
            )
        });
        match emoji {
            Some(end) => rest = &tail[end + 1..],
            None => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Sets the voice channel `channel`'s status to the first of `tries`
/// Discord takes; the one set, if any.
async fn set_channel_status(token: &str, channel: &str, tries: &[String]) -> Option<String> {
    let api = crate::api::Api::new(token.to_owned()).ok()?;
    for status in tries {
        match api.set_voice_status(channel, Some(status)).await {
            Ok(()) => {
                tracing::info!("a henchman set its channel's status");
                return Some(status.clone());
            }
            Err(error) => {
                tracing::info!(
                    error = format!("{error:#}"),
                    "a henchman couldn't set its channel's status that way"
                );
            }
        }
    }
    None
}

/// A henchman's own stream's width and height, the smallest H264 takes.
pub const LIVE_SIZE: u32 = 2;

/// A henchman's own stream, asked for or going.
struct Live {
    key: String,
    opening: Opening,
    asked: Instant,
    sender: Option<(oneshot::Sender<()>, JoinHandle<Result<()>>)>,
}

impl Live {
    fn stop(self) {
        if let Some((stop, _)) = self.sender {
            let _ = stop.send(());
        }
    }
}

/// Sends a henchman's stream to `server`: `frames` in turn, one a second,
/// until stopped.
async fn go_live(
    server: crate::stream::StreamServer,
    frames: Arc<Vec<Vec<u8>>>,
    mut stop: oneshot::Receiver<()>,
) -> Result<()> {
    use crate::{
        rtp::Codec,
        stream_connection::{Frame, Link, StreamSender},
    };
    if frames.is_empty() {
        bail!("no picture to stream");
    }
    let sender = StreamSender::start(server, LIVE_SIZE, LIVE_SIZE, 1, vec![Codec::H264])?;
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut sent: u32 = 0;
    loop {
        tokio::select! {
            _ = &mut stop => break,
            _ = tick.tick() => {
                // The connection runs on its own thread: one that dropped
                // ends the stream here, for the watch to try it again.
                if let Link::Ended(reason) = sender.link() {
                    bail!("the stream's connection ended: {reason}");
                }
                sender.send(Frame {
                    data: frames[sent as usize % frames.len()].clone(),
                    codec: Codec::H264,
                    timestamp: sent.wrapping_mul(90_000),
                    keyframe: true,
                    captured: Some(std::time::Instant::now()),
                });
                sent = sent.wrapping_add(1);
            }
        }
    }
    Ok(())
}

/// The server a voice state update names, none for a DM call.
fn server(guild: &str) -> Option<&str> {
    (guild != PRIVATE).then_some(guild)
}

/// Where `streamer` is in voice, from a server's voice states.
fn spot_in(guild: &Value, streamer: &str) -> Option<Spot> {
    let id = guild["id"].as_str()?;
    guild["voice_states"]
        .as_array()?
        .iter()
        .find(|state| state["user_id"].as_str() == Some(streamer))
        .and_then(|state| {
            Some(Spot {
                guild: id.to_owned(),
                channel: state["channel_id"].as_str()?.to_owned(),
                streaming: state["self_stream"].as_bool().unwrap_or(false),
            })
        })
}

/// Where `streamer` is in voice, as READY says.
fn spot_at_ready(ready: &Value, streamer: &str) -> Option<Spot> {
    ready["guilds"]
        .as_array()?
        .iter()
        .find_map(|guild| spot_in(guild, streamer))
}

/// Where the person is once READY_SUPPLEMENTAL came, which says who is in
/// voice. A place from before this session, `old`, goes when their server
/// lists them nowhere in it.
fn spot_after(spot: Option<Spot>, old: bool, supplemental: &Value, streamer: &str) -> Option<Spot> {
    if !old {
        return spot.or_else(|| spot_at_ready(supplemental, streamer));
    }
    spot_at_ready(supplemental, streamer)
        .or_else(|| spot.filter(|spot| !guilds_at_ready(supplemental).contains(&spot.guild)))
}

/// The servers READY says the account is in.
fn guilds_at_ready(ready: &Value) -> HashSet<String> {
    ready["guilds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|guild| guild["id"].as_str().map(str::to_owned))
        .collect()
}

/// Joins `guild` by `invite`'s code as the account with `token`, from its
/// gateway `session`. A captcha Discord asks for is shown to the person,
/// one account's at a time, and the join goes on once they solve it. The
/// server's rules are accepted and its onboarding answered at random; more
/// than that (questions for its moderators) is left to the person.
async fn join_server(
    token: &str,
    session: &str,
    guild: &str,
    channel: &str,
    invite: &InviteSource,
    name: &str,
    report: &impl Fn(Status),
) -> Result<()> {
    let code = invite.code().await?;
    let api = crate::api::Api::new(token.to_owned())?;
    let context = json!({
        "location": "Join Guild",
        "location_guild_id": guild,
        "location_channel_id": channel,
        "location_channel_type": 2,
    });
    let first = api.accept_invite(&code, session, &context, None).await;
    let joined = match first {
        Ok(joined) => joined,
        Err(error) => {
            let Some(mut captcha) = error.downcast_ref::<crate::captcha::Captcha>().cloned() else {
                return Err(error.context(format!("{name} couldn't join the server")));
            };
            // One captcha on screen at a time: the others wait their turn.
            let _turn = invite.turn.lock().await;
            let mut tries = 0;
            loop {
                tries += 1;
                let page = crate::captcha::Page::serve(&captcha).await?;
                report(Status::Captcha(name.to_owned(), page.url.clone()));
                let solution = page.solution().await?;
                report(Status::Joining(name.to_owned()));
                match api
                    .accept_invite(&code, session, &context, Some((&captcha, &solution)))
                    .await
                {
                    Ok(joined) => break joined,
                    Err(error) => match error.downcast_ref::<crate::captcha::Captcha>() {
                        Some(again) if tries < crate::captcha::TRIES => captcha = again.clone(),
                        Some(_) => bail!("Discord didn't take {name}'s captcha"),
                        None => {
                            return Err(error.context(format!("{name} couldn't join the server")));
                        }
                    },
                }
            }
        }
    };
    if joined["show_verification_form"].as_bool() == Some(true) {
        accept_rules(&api, guild, name).await?;
    }
    // Onboarding's questions: answered at random. What goes wrong here
    // doesn't keep the henchman out of the call.
    if let Err(error) = onboard(&api, guild, channel).await {
        tracing::info!(
            error = format!("{error:#}"),
            "a henchman's onboarding wasn't answered"
        );
    }
    Ok(())
}

/// Logs the account's other sessions, as READY's `sessions` or
/// SESSIONS_REPLACE list them: where each runs, its status and what it
/// shows as played. A henchman's own session shows nothing; another one is
/// what puts a status or a game on it.
fn log_sessions(name: &str, own: &str, sessions: &Value) {
    let others: Vec<String> = sessions
        .as_array()
        .into_iter()
        .flatten()
        .filter(|session| session["session_id"].as_str() != Some(own))
        .map(|session| {
            let client = &session["client_info"];
            let games: Vec<&str> = session["activities"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|activity| activity["name"].as_str())
                .collect();
            format!(
                "{}/{} {} [{}]",
                client["client"].as_str().unwrap_or("?"),
                client["os"].as_str().unwrap_or("?"),
                session["status"].as_str().unwrap_or("?"),
                games.join(", ")
            )
        })
        .collect();
    if others.is_empty() {
        tracing::info!(henchman = name, "no other session");
    } else {
        tracing::warn!(
            henchman = name,
            sessions = others.join("; "),
            "other sessions show on this account"
        );
    }
}

/// Discord's answer to rules accepted again: "This user is already a
/// member, join request is already closed".
const ALREADY_ACCEPTED: u64 = 150_009;

/// The gateway's next event. A batch's voice states wait in `batched` and
/// come after it, each as a VOICE_STATE_UPDATE.
async fn next_event(
    gateway: &mut Gateway,
    batched: &mut VecDeque<Value>,
    me: &str,
) -> Result<Dispatch> {
    if let Some(data) = batched.pop_front() {
        let event = Event::VoiceStateUpdate;
        return Ok(Dispatch { event, data });
    }
    let dispatch = gateway.next().await?;
    if dispatch.event == Event::VoiceStateUpdateBatch {
        batched.extend(voice_batch::expand(&dispatch.data, me));
    }
    Ok(dispatch)
}

/// Agrees to a server's rules for the account behind `api`, as its form for
/// new members asks. A form asking more (answers the server's moderators
/// read, or their approval) is left to the person.
async fn accept_rules(api: &crate::api::Api, guild: &str, name: &str) -> Result<()> {
    use crate::membership::{Answer, FieldKind};
    let asked = api
        .member_verification(guild)
        .await
        .context("couldn't read the server's rules")?;
    let Some(form) = crate::membership::form(&asked) else {
        return Ok(());
    };
    let mut answers = Vec::with_capacity(form.fields.len());
    for field in &form.fields {
        answers.push(match field.kind {
            FieldKind::Terms => Answer::Agreed,
            FieldKind::Verification => Answer::Nothing,
            _ if !field.required => Answer::Nothing,
            _ => bail!(
                "the server asks new members questions for its moderators: answer them once by hand with {name}"
            ),
        });
    }
    let sent = match api
        .join_request(guild, &crate::membership::filled(&asked, &answers))
        .await
    {
        Ok(sent) => sent,
        // Already a member, its rules accepted before (Discord still
        // showing it pending): nothing more to do.
        Err(error) if crate::api::code(&error) == Some(ALREADY_ACCEPTED) => {
            tracing::info!("a henchman had accepted the server's rules already");
            return Ok(());
        }
        Err(error) => return Err(error.context("couldn't accept the server's rules")),
    };
    if !crate::membership::approved(&sent) {
        bail!("{name} waits for the server's moderators to let it in");
    }
    tracing::info!("a henchman accepted a server's rules");
    Ok(())
}

/// Answers a server's onboarding questions at random for the account behind
/// `api`, unless it answered them before: one choice for a question that
/// takes one, one to three for the others, and a question not required
/// answered only half the time. A choice that opens the voice channel
/// `channel` is always taken, from any question, in onboarding or not.
async fn onboard(api: &crate::api::Api, guild: &str, channel: &str) -> Result<()> {
    use rand::seq::{IndexedRandom, SliceRandom};
    let onboarding = crate::membership::onboarding(&api.onboarding(guild).await?);
    if !onboarding.enabled || onboarding.questions.is_empty() || !onboarding.chosen.is_empty() {
        return Ok(());
    }
    let chosen: Vec<String> = {
        let mut rng = rand::rng();
        let mut chosen: Vec<String> = Vec::new();
        for question in &onboarding.questions {
            // The choice that opens the call's channel, wherever it is.
            let opens = question
                .options
                .iter()
                .find(|option| option.channels.iter().any(|id| id == channel));
            if let Some(option) = opens {
                chosen.push(option.id.clone());
                if question.single {
                    continue;
                }
            }
            if !question.in_onboarding || (!question.required && rand::random_bool(0.5)) {
                continue;
            }
            if question.single {
                chosen.extend(
                    question
                        .options
                        .choose(&mut rng)
                        .map(|option| option.id.clone()),
                );
            } else {
                let most = question.options.len().min(3);
                let count = rand::random_range(1..=most);
                let mut options: Vec<&crate::membership::Choice> =
                    question.options.iter().collect();
                options.shuffle(&mut rng);
                for option in options.into_iter().take(count) {
                    if !chosen.contains(&option.id) {
                        chosen.push(option.id.clone());
                    }
                }
            }
        }
        chosen
    };
    let now = crate::service::now_ms();
    api.onboarding_responses(
        guild,
        &crate::membership::responses(&onboarding, &chosen, now),
    )
    .await?;
    tracing::info!(
        choices = chosen.len(),
        "a henchman answered a server's onboarding"
    );
    Ok(())
}

/// Signs in as the alt with `token`, joins `streamer` in `call` (a server and
/// voice channel) or wherever Discord says they are, and watches their streams until
/// `stop` fires or something ends it, telling `report` how it stands.
pub async fn run(
    token: String,
    streamer: String,
    call: Option<(String, String)>,
    with: Follow,
    mut stop: oneshot::Receiver<()>,
    report: impl Fn(Status) + Send + 'static,
) {
    report(Status::Connecting);
    let ended = follow(&token, &streamer, call, &with, &mut stop, &report)
        .await
        .err()
        .map(|error| format!("{error:#}"));
    if let Some(error) = &ended {
        if with.watch {
            tracing::warn!(%error, "BadgeFarmer's stream viewer stopped");
        } else {
            tracing::warn!(%error, "a henchman stopped");
        }
    }
    report(Status::Ended(ended));
}

async fn follow(
    token: &str,
    streamer: &str,
    call: Option<(String, String)>,
    with: &Follow,
    stop: &mut oneshot::Receiver<()>,
    report: &impl Fn(Status),
) -> Result<()> {
    // Invisible and away: the alt takes no notifications and shows nowhere.
    let presence = json!({"status": "invisible", "since": 0, "activities": [], "afk": true});
    // Dismissed while it signs in: it goes before it's there at all.
    let mut reconnects = Reconnects::default();
    let (mut gateway, ready) = tokio::select! {
        connected = Gateway::connect(
            token,
            presence.clone(),
            json!({"guild_versions": {}}),
            &mut reconnects,
        ) => connected.context("the second account couldn't connect to Discord")?,
        _ = &mut *stop => return Ok(()),
    };
    let mut me = ready["user"]["id"].as_str().unwrap_or_default().to_owned();
    if me == streamer {
        gateway.close().await;
        bail!("pick another account than the one signed in");
    }
    let name = ready["user"]["global_name"]
        .as_str()
        .or(ready["user"]["username"].as_str())
        .unwrap_or("?")
        .to_owned();
    let mut session = ready["session_id"].as_str().unwrap_or_default().to_owned();
    // Other servers' emoji in a channel's status take Nitro.
    let nitro = ready["user"]["premium_type"].as_u64().unwrap_or(0) > 0;
    // Where the person said they are, else where READY says: Discord puts a
    // person's servers' voice states in READY_SUPPLEMENTAL, which follows.
    // Their stream is taken to be starting; watching it tries again until
    // it's there.
    let mut spot = call
        .map(|(guild, channel)| Spot {
            guild,
            channel,
            streaming: true,
        })
        .or_else(|| spot_at_ready(&ready, streamer));
    // Whether it's from a session before, until this one's voice is known.
    let mut spot_old = false;
    let mut guilds = guilds_at_ready(&ready);
    let mut seen = Seen::at_ready(&ready, &me);
    log_sessions(&name, &session, &ready["sessions"]);
    drop(ready);
    // Invisible and without any activity, said again now the session is up.
    gateway.update_presence(presence.clone()).await?;
    tracing::info!(watch = with.watch, "a second account connected");

    // The channel the alt is in, as Discord said, and the last join asked.
    let mut here: Option<(String, String)> = None;
    // The joins asked with no answer, and why Discord seems to refuse them
    // once it's been asked enough.
    let mut asks = Asks::default();
    let mut refused: Option<Refusal> = None;
    let mut watch: Option<Watch> = None;
    let mut next_watch = Instant::now();
    // A henchman's own stream, and when it may be asked for again.
    let mut live: Option<Live> = None;
    let mut next_live = Instant::now();
    let mut said: Option<Status> = None;
    let mut look = tokio::time::interval(LOOK_EVERY);

    // A batch's voice states not taken in yet.
    let mut batched = VecDeque::new();
    let mut halted = false;
    // Whether the server's rules were seen to this run.
    let mut checked = false;
    // What it's told while there, and the camera its voice state last said.
    let mut control = with.control.clone();
    let mut told = control
        .as_mut()
        .map(|control| control.borrow_and_update().clone())
        .unwrap_or_default();
    let mut camera_said: Option<bool> = None;
    // Auto Voice Status: the channel it keeps it in, whether it's to be
    // set there, and when it was set this past minute.
    let mut status_channel: Option<String> = None;
    let mut status_due = false;
    let mut status_sets: Vec<Instant> = Vec::new();
    let result: Result<()> = loop {
        // Dismissed since it last looked (or before its first join): it
        // leaves rather than joining voice once more.
        if !matches!(stop.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
            break Ok(());
        }
        // Where it goes: the channel it was moved to, else the person's.
        let aim: Option<Spot> = told
            .parked
            .clone()
            .map(|(guild, channel)| Spot {
                guild,
                channel,
                streaming: false,
            })
            .or_else(|| spot.clone());
        // Bring the alt in line with where the person is.
        let settled: Result<()> = async {
            match &aim {
                None => {
                    if let Some(old) = watch.take() {
                        let key = old.key.clone();
                        old.stop();
                        gateway.delete_stream(&key).await?;
                    }
                    // A henchman told to stay keeps its place, and its stream.
                    if !with.watch && with.stay {
                        return Ok(());
                    }
                    if let Some(old) = live.take() {
                        let key = old.key.clone();
                        old.stop();
                        gateway.delete_stream(&key).await?;
                    }
                    if let Some((guild, _)) = here.take() {
                        gateway
                            .update_voice_state(server(&guild), None, true, true, false)
                            .await?;
                    }
                    camera_said = None;
                    // A henchman goes once the person leaves voice.
                    if !with.watch {
                        halted = true;
                    }
                }
                Some(spot) => {
                    let key = spot.key(streamer);
                    let in_place = here.as_ref().is_some_and(|(guild, channel)| {
                        *guild == spot.guild && *channel == spot.channel
                    });
                    // An account not in the server joins it first.
                    if spot.guild != PRIVATE && !guilds.contains(&spot.guild) {
                        let Some(invite) = &with.invite else {
                            bail!("{name} isn't in this server");
                        };
                        report(Status::Joining(name.clone()));
                        // Dismissed while it waits for a captcha: it stops.
                        tokio::select! {
                            joined = join_server(token, &session, &spot.guild, &spot.channel, invite, &name, report) => joined?,
                            _ = &mut *stop => {
                                halted = true;
                                return Ok(());
                            }
                        }
                        guilds.insert(spot.guild.clone());
                        checked = true;
                    }
                    // Already in the server, but stopped at its rules on a
                    // join before, or without its onboarding's roles: both
                    // are done now, once a run.
                    if !checked && spot.guild != PRIVATE && with.invite.is_some() {
                        checked = true;
                        let api = crate::api::Api::new(token.to_owned())?;
                        let waiting = api
                            .own_member(&spot.guild)
                            .await
                            .is_ok_and(|member| crate::membership::pending(&member));
                        if waiting {
                            accept_rules(&api, &spot.guild, &name).await?;
                        }
                        // Roles never chosen: onboarding answered now.
                        if let Err(error) = onboard(&api, &spot.guild, &spot.channel).await {
                            tracing::info!(error = format!("{error:#}"), "a henchman's onboarding wasn't answered");
                        }
                    }
                    if asks.aim(&spot.guild, &spot.channel) {
                        refused = None;
                    }
                    // In: what it took is logged, and a refusal said
                    // before is over.
                    if in_place && asks.count > 0 {
                        tracing::info!(
                            henchman = %name,
                            asked = asks.count,
                            "a second account is in its voice channel"
                        );
                        // Its last ask kept: a join again after being
                        // disconnected waits the first wait.
                        asks.count = 0;
                        refused = None;
                    }
                    // Joins, asked again while Discord doesn't answer, or
                    // there says its camera again as it's turned on or off.
                    let camera_changed = in_place && camera_said != Some(told.camera);
                    if camera_changed || (!in_place && asks.due(Instant::now())) {
                        if !in_place {
                            if asks.given_up() && refused.is_none() {
                                let (why, limit, there) =
                                    seen.refusal(&me, &spot.guild, &spot.channel);
                                tracing::warn!(
                                    henchman = %name,
                                    reason = ?why,
                                    asked = asks.count,
                                    limit,
                                    there,
                                    "Discord doesn't let a second account into its voice channel"
                                );
                                refused = Some(why);
                            }
                            asks.count += 1;
                        }
                        asks.last = Some(Instant::now());
                        camera_said = Some(told.camera);
                        gateway
                            .update_voice_state(
                                server(&spot.guild),
                                Some(&spot.channel),
                                with.quiet,
                                with.quiet,
                                told.camera,
                            )
                            .await?;
                    }
                    // Its own stream, in the channel it's in.
                    let own_key = stream::key(&spot.guild, &spot.channel, &me);
                    let stale_live = live
                        .as_ref()
                        .is_some_and(|going| {
                            going.key != own_key || !in_place || told.live.is_none()
                        });
                    if stale_live && let Some(old) = live.take() {
                        let old_key = old.key.clone();
                        old.stop();
                        gateway.delete_stream(&old_key).await?;
                    }
                    if told.live.is_some()
                        && in_place
                        && live.is_none()
                        && Instant::now() >= next_live
                    {
                        gateway
                            .create_stream(server(&spot.guild), &spot.channel)
                            .await?;
                        live = Some(Live {
                            key: own_key,
                            opening: Opening::default(),
                            asked: Instant::now(),
                            sender: None,
                        });
                    }
                    let stale = watch.as_ref().is_some_and(|watching| {
                        watching.key != key || !spot.streaming || !in_place
                    });
                    if stale && let Some(old) = watch.take() {
                        let old_key = old.key.clone();
                        old.stop();
                        gateway.delete_stream(&old_key).await?;
                    }
                    if with.watch
                        && spot.streaming
                        && in_place
                        && watch.is_none()
                        && Instant::now() >= next_watch
                    {
                        gateway.watch_stream(&key).await?;
                        watch = Some(Watch {
                            key,
                            opening: Opening::default(),
                            asked: Instant::now(),
                            viewer: None,
                        });
                    }
                }
            }
            Ok(())
        }
        .await;
        if let Err(error) = settled {
            break Err(error);
        }
        if halted {
            break Ok(());
        }
        // Auto Voice Status, in a channel it's in apart from the person,
        // whose own client keeps theirs: on coming, as it's changed, and
        // when someone sets another; not past five times a minute.
        let apart_in = told.parked.as_ref().filter(|(guild, channel)| {
            here.as_ref().is_some_and(|(here_guild, here_channel)| {
                here_guild == guild && here_channel == channel
            }) && spot
                .as_ref()
                .is_none_or(|person| person.guild != *guild || person.channel != *channel)
        });
        match (apart_in, told.status.as_ref()) {
            (Some((_, channel)), Some(wanted)) if !wanted.excluded.contains(channel) => {
                if status_channel.as_deref() != Some(channel.as_str()) {
                    status_channel = Some(channel.clone());
                    status_due = true;
                }
                status_sets.retain(|at| at.elapsed() < Duration::from_secs(60));
                if status_due && status_sets.len() < 5 {
                    status_due = false;
                    status_sets.push(Instant::now());
                    set_channel_status(token, channel, &wanted.tries(nitro)).await;
                }
            }
            _ => status_channel = None,
        }
        let in_call = matches!(
            (&aim, &here),
            (Some(spot), Some((guild, channel))) if *guild == spot.guild && *channel == spot.channel
        );
        let status = match (&aim, &watch) {
            (None, _) if !with.watch && with.stay && here.is_some() => Status::InCall(name.clone()),
            (None, _) => Status::WaitingCall(name.clone()),
            (Some(_), _) if !with.watch && in_call => Status::InCall(name.clone()),
            (Some(_), _) if !with.watch => match refused {
                Some(why) => Status::Refused(name.clone(), why),
                None => Status::Connecting,
            },
            (Some(_), Some(watching)) if watching.viewer.is_some() => {
                Status::Watching(name.clone())
            }
            (Some(_), _) => Status::WaitingStream(name.clone()),
        };
        if said.as_ref() != Some(&status) {
            report(status.clone());
            said = Some(status);
        }

        tokio::select! {
            _ = &mut *stop => break Ok(()),
            // Told something new while there.
            changed = async {
                match control.as_mut() {
                    Some(control) => control.changed().await,
                    None => std::future::pending().await,
                }
            } => {
                match changed {
                    Ok(()) => {
                        if let Some(control) = control.as_mut() {
                            told = control.borrow_and_update().clone();
                        }
                    }
                    Err(_) => control = None,
                }
                status_due = true;
            }
            _ = look.tick() => {
                // A watch Discord never opened, or whose viewer ended, goes
                // and is tried again a little later.
                let gone = watch.as_ref().is_some_and(|watching| match &watching.viewer {
                    None => watching.asked.elapsed() >= OPEN_FOR,
                    Some((_, viewer)) => viewer.is_finished(),
                });
                if gone && let Some(old) = watch.take() {
                    if let Some((_, viewer)) = old.viewer
                        && let Ok(Err(error)) = viewer.await
                    {
                        tracing::info!(error = format!("{error:#}"), "the stream viewer's connection ended");
                    }
                    let _ = gateway.delete_stream(&old.key).await;
                    next_watch = Instant::now() + WATCH_AGAIN;
                }
                // The same for a henchman's own stream.
                let ended = live.as_ref().is_some_and(|going| match &going.sender {
                    None => going.asked.elapsed() >= OPEN_FOR,
                    Some((_, sender)) => sender.is_finished(),
                });
                if ended && let Some(old) = live.take() {
                    if let Some((_, sender)) = old.sender
                        && let Ok(Err(error)) = sender.await
                    {
                        tracing::info!(error = format!("{error:#}"), "a henchman's stream ended");
                    }
                    let _ = gateway.delete_stream(&old.key).await;
                    next_live = Instant::now() + WATCH_AGAIN;
                }
            }
            dispatch = next_event(&mut gateway, &mut batched, &me) => {
                let dispatch = match dispatch {
                    Ok(dispatch) => dispatch,
                    Err(error) => break Err(error),
                };
                let data = &dispatch.data;
                if dispatch.event == Event::VoiceChannelStatusUpdate
                    && status_channel.as_deref() == data["id"].as_str()
                    && told
                        .status
                        .as_ref()
                        .is_some_and(|wanted| !wanted.holds(data["status"].as_str().unwrap_or_default()))
                {
                    status_due = true;
                }
                match dispatch.event {
                    // A new session: voice starts over.
                    Event::Ready => {
                        // A new session: invisible, no activity, again.
                        if let Err(error) = gateway.update_presence(presence.clone()).await {
                            break Err(error);
                        }
                        me = data["user"]["id"].as_str().unwrap_or(&me).to_owned();
                        session = data["session_id"].as_str().unwrap_or(&session).to_owned();
                        let now = spot_at_ready(data, streamer);
                        spot_old = now.is_none();
                        spot = now.or(spot.take());
                        guilds = guilds_at_ready(data);
                        seen = Seen::at_ready(data, &me);
                        here = None;
                        asks = Asks::default();
                        refused = None;
                        camera_said = None;
                        if let Some(old) = watch.take() {
                            old.stop();
                        }
                        if let Some(old) = live.take() {
                            old.stop();
                        }
                    }
                    Event::SessionsReplace => log_sessions(&name, &session, data),
                    Event::ReadySupplemental => {
                        seen.learn_guilds(data);
                        let old = std::mem::take(&mut spot_old);
                        spot = spot_after(spot.take(), old, data, streamer);
                    }
                    Event::GuildCreate => {
                        if let Some(id) = data["id"].as_str() {
                            guilds.insert(id.to_owned());
                        }
                        if let Some(server) = crate::ready::server(data) {
                            seen.servers.insert(server.id.clone(), server);
                        }
                        learn_voices(&mut seen.voices, data);
                        if spot.is_none() {
                            spot = spot_in(data, streamer);
                        }
                    }
                    Event::VoiceStateUpdate => {
                        let user = data["user_id"].as_str().unwrap_or_default();
                        let guild = data["guild_id"].as_str().unwrap_or(PRIVATE).to_owned();
                        let channel = data["channel_id"].as_str().map(str::to_owned);
                        match &channel {
                            Some(channel) => {
                                seen.voices.insert(user.to_owned(), (guild.clone(), channel.clone()));
                            }
                            None => {
                                seen.voices.remove(user);
                            }
                        }
                        if user == streamer {
                            spot = channel.map(|channel| Spot {
                                guild,
                                channel,
                                streaming: data["self_stream"].as_bool().unwrap_or(false),
                            });
                        } else if user == me {
                            tracing::info!(
                                henchman = %name,
                                self_video = data["self_video"].as_bool().unwrap_or(false),
                                self_stream = data["self_stream"].as_bool().unwrap_or(false),
                                in_voice = channel.is_some(),
                                "Discord says how this second account stands in voice"
                            );
                            here = channel.map(|channel| (guild, channel));
                        }
                    }
                    Event::StreamCreate | Event::StreamServerUpdate => {
                        if let Some(watching) = watch.as_mut() {
                            watching.opening.apply(&watching.key, &dispatch.event, data);
                            if watching.viewer.is_none()
                                && let Some(server) = watching.opening.server(&watching.key, &me, &session)
                            {
                                let (stop_viewer, stopped) = oneshot::channel();
                                let viewer = tokio::spawn(crate::stream_connection::idle_view(server, stopped));
                                watching.viewer = Some((stop_viewer, viewer));
                            }
                        }
                        if let Some(going) = live.as_mut() {
                            going.opening.apply(&going.key, &dispatch.event, data);
                            if going.sender.is_none()
                                && let Some(frames) = &told.live
                                && let Some(server) = going.opening.server(&going.key, &me, &session)
                            {
                                tracing::info!("a henchman goes live");
                                let (stop_sender, stopped) = oneshot::channel();
                                let sender = tokio::spawn(go_live(server, frames.clone(), stopped));
                                going.sender = Some((stop_sender, sender));
                            }
                        }
                    }
                    Event::StreamDelete => {
                        if watch.as_ref().is_some_and(|watching| data["stream_key"] == watching.key.as_str())
                            && let Some(old) = watch.take()
                        {
                            old.stop();
                            next_watch = Instant::now() + WATCH_AGAIN;
                        }
                        if live.as_ref().is_some_and(|going| data["stream_key"] == going.key.as_str())
                            && let Some(old) = live.take()
                        {
                            old.stop();
                            next_live = Instant::now() + WATCH_AGAIN;
                        }
                    }
                    _ => {}
                }
            }
        }
    };

    // Leaves as it came: stops watching and streaming, leaves the channel,
    // signs out.
    if let Some(old) = watch.take() {
        let key = old.key.clone();
        old.stop();
        let _ = gateway.delete_stream(&key).await;
    }
    if let Some(old) = live.take() {
        let key = old.key.clone();
        old.stop();
        let _ = gateway.delete_stream(&key).await;
    }
    if let Some((guild, _)) = here.take() {
        let _ = gateway
            .update_voice_state(server(&guild), None, true, true, false)
            .await;
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    gateway.close().await;
    result
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_henchmans_channel_status_keeps_its_emoji_where_it_may() {
        assert_eq!(without_custom_emoji("<:wave:12> ciao <a:x:3>!"), "ciao !");
        assert_eq!(without_custom_emoji("a < b 😀"), "a < b 😀");
        let wanted = ChannelStatus {
            status: "<:wave:12> ciao 😀".into(),
            plain: "ciao".into(),
            excluded: vec![],
        };
        assert_eq!(wanted.tries(true), ["<:wave:12> ciao 😀", "ciao"]);
        assert_eq!(wanted.tries(false), ["ciao", "ciao 😀"]);
        let unicode = ChannelStatus {
            status: "😀 ciao".into(),
            ..ChannelStatus::default()
        };
        assert_eq!(unicode.tries(false), ["😀 ciao"]);
        assert!(wanted.holds("ciao") && wanted.holds("ciao 😀") && !wanted.holds("altro"));
    }

    #[test]
    fn joins_are_asked_again_with_backoff_then_refused() {
        let start = Instant::now();
        let mut asks = Asks::default();
        // The first join goes at once.
        assert!(asks.due(start));
        let mut at = start;
        let mut sent = vec![];
        for second in 0..60 {
            let now = start + Duration::from_secs(second);
            if asks.due(now) {
                if asks.given_up() {
                    break;
                }
                asks.count += 1;
                asks.last = Some(now);
                at = now;
                sent.push(second);
            }
        }
        // Asked at once, then after 5 s and 7 s more; refused 10 s after.
        assert_eq!(sent, [0, 5, 12]);
        assert!(asks.given_up());
        assert!(!asks.due(at + Duration::from_secs(9)));
        assert!(asks.due(at + Duration::from_secs(10)));
        // Refused, it keeps asking every 30 s.
        assert_eq!(join_wait(JOIN_TRIES + 1), Duration::from_secs(30));
        assert_eq!(join_wait(50), Duration::from_secs(30));
    }

    fn guild() -> Value {
        json!({
            "id": "1",
            "name": "server",
            "owner_id": "99",
            "roles": [
                {"id": "1", "permissions": (crate::ready::permission::VIEW_CHANNEL
                    | crate::ready::permission::CONNECT).to_string()},
                {"id": "5", "permissions": crate::ready::permission::MOVE_MEMBERS.to_string()},
            ],
            "channels": [
                {"id": "2", "type": 2, "name": "small", "user_limit": 2},
                {"id": "3", "type": 2, "name": "closed", "permission_overwrites": [
                    {"id": "1", "type": 0, "allow": "0",
                     "deny": crate::ready::permission::CONNECT.to_string()},
                ]},
                {"id": "4", "type": 2, "name": "open"},
            ],
        })
    }

    #[test]
    fn tells_why_a_join_is_refused() {
        let server = crate::ready::server(&guild()).unwrap();
        let none: &[String] = &[];
        // Not in the server at all.
        assert_eq!(refusal(None, "7", Some(none), "2", 0), Refusal::NotInServer);
        // A channel it can't see, or may not connect to.
        assert_eq!(
            refusal(Some(&server), "7", Some(none), "9", 0),
            Refusal::NoPermission
        );
        assert_eq!(
            refusal(Some(&server), "7", Some(none), "3", 0),
            Refusal::NoPermission
        );
        // At its user limit, unless it may move members.
        assert_eq!(
            refusal(Some(&server), "7", Some(none), "2", 2),
            Refusal::Full
        );
        assert_eq!(refusal(Some(&server), "7", None, "2", 3), Refusal::Full);
        let mover = ["5".to_owned()];
        assert_eq!(
            refusal(Some(&server), "7", Some(&mover), "2", 2),
            Refusal::NoAnswer
        );
        // Room left, and allowed: Discord just didn't answer.
        assert_eq!(
            refusal(Some(&server), "7", Some(none), "2", 1),
            Refusal::NoAnswer
        );
        assert_eq!(
            refusal(Some(&server), "7", Some(none), "4", 40),
            Refusal::NoAnswer
        );
    }

    #[test]
    fn counts_who_is_in_the_channel_from_ready_and_updates() {
        let mut ready = json!({
            "guilds": [guild()],
            "merged_members": [[{"user_id": "7", "roles": []}]],
        });
        ready["guilds"][0]["voice_states"] = json!([
            {"user_id": "8", "channel_id": "2"},
            {"user_id": "7", "channel_id": "2"},
        ]);
        let mut seen = Seen::at_ready(&ready, "7");
        assert_eq!(seen.roles.get("1"), Some(&vec![]));
        // Itself not counted: one other there, of two.
        assert_eq!(seen.refusal("7", "1", "2"), (Refusal::NoAnswer, 2, 1));
        learn_voices(
            &mut seen.voices,
            &json!({"id": "1", "voice_states": [{"user_id": "6", "channel_id": "2"}]}),
        );
        assert_eq!(seen.refusal("7", "1", "2"), (Refusal::Full, 2, 2));
        assert_eq!(seen.refusal("7", "5", "2").0, Refusal::NotInServer);
    }

    #[test]
    fn finds_the_person_in_ready_voice_states() {
        let ready = json!({"guilds": [
            {"id": "1", "voice_states": [{"user_id": "9", "channel_id": "2"}]},
            {"id": "3", "voice_states": [{"user_id": "7", "channel_id": "4", "self_stream": true}]},
        ]});
        assert_eq!(
            spot_at_ready(&ready, "7"),
            Some(Spot {
                guild: "3".into(),
                channel: "4".into(),
                streaming: true
            })
        );
        assert_eq!(spot_at_ready(&ready, "8"), None);
        assert_eq!(spot_at_ready(&ready, "7").unwrap().key("7"), "guild:3:4:7");
    }

    #[test]
    fn a_new_session_looks_for_the_person_again() {
        let spot = |guild: &str, channel: &str| {
            Some(Spot {
                guild: guild.into(),
                channel: channel.into(),
                streaming: false,
            })
        };
        let moved = json!({"guilds": [
            {"id": "1", "voice_states": [{"user_id": "7", "channel_id": "3"}]},
        ]});
        let left = json!({"guilds": [{"id": "1", "voice_states": []}]});
        let after = |old: bool, data: &Value| spot_after(spot("1", "2"), old, data, "7");
        assert_eq!(after(true, &moved).unwrap().channel, "3");
        assert_eq!(after(true, &left), None);
        assert_eq!(after(true, &json!({"guilds": []})), spot("1", "2"));
        assert_eq!(after(false, &moved), spot("1", "2"), "told of its place");
        assert_eq!(spot_after(None, false, &moved, "7").unwrap().channel, "3");
    }

    #[test]
    fn a_channel_that_refuses_says_nothing_of_the_next() {
        let mut asks = Asks::default();
        assert!(asks.aim("1", "2"));
        asks.count = JOIN_TRIES;
        asks.last = Some(Instant::now());
        assert!(!asks.aim("1", "2") && asks.given_up());
        assert!(asks.aim("1", "3"));
        assert!(!asks.given_up() && asks.due(Instant::now()));
    }
}
