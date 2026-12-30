//! Discord servers, channels and DMs in BACKCORD's lists. They appear as servers,
//! channels and DMs with ids that can't collide with Matrix ones, so the
//! rail, channel list, DM list, timeline, voice dock and the one-call rule
//! cover them. A DM's id takes `@me` for its server, as in Discord's links.
//! The ids are known in every build; listing needs the `discord` feature.
#[cfg(feature = "discord")]
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[cfg(feature = "discord")]
use backcord_discord::{
    marked::{ChannelMarks, MarkedChannel, MarkedServer},
    ready::{Access, PRIVATE},
    safe_fetch::logged,
    service::{Conversation, Discord, Snapshot, VoiceMember},
};
#[cfg(feature = "discord")]
use futures_util::future::{AbortHandle, AbortRegistration, Abortable};
#[cfg(feature = "discord")]
use tokio::{
    sync::{Notify, mpsc::UnboundedSender},
    task::JoinSet,
};

#[cfg(feature = "discord")]
use crate::{
    chat::{self, ChatRoom, ChatServer, Event, Reacts, VoicePerson},
    network::Network,
};

pub(crate) const PREFIX: &str = "discord:";
/// Discord channels kept after closing, so going back to one shows it at
/// once, and of each, the newest messages kept. Decoded previews use one
/// eight MiB cache across these channels and come back from disk after eviction.
pub const KEPT_CHANNELS: usize = 40;
pub const KEPT_MESSAGES: usize = 200;
/// Of those channels, how many keep all of that: the ones closed last. The
/// rest keep [`AGED_MESSAGES`], as many as the disk does, so an hour of
/// going through channels keeps 4,800 messages at most rather than 8,000.
pub const FULL_CHANNELS: usize = 8;
pub const AGED_MESSAGES: usize = 100;
#[cfg(feature = "discord")]
const _: () = assert!(AGED_MESSAGES == backcord_discord::cache::CHANNEL_MESSAGES);

/// The games this device names itself: an executable, by file name or full
/// path, and the game to show for it. Detection running takes them at once.
/// The proxy and the encrypted DNS server (DNS over HTTPS) connections to
/// Discord go through from now on, as Settings' Security sets them.
pub fn set_network(proxy: Option<String>, dns: Option<String>) {
    #[cfg(any(feature = "discord", feature = "matrix"))]
    {
        backcord_discord::net::set(proxy.clone(), dns.clone());
    }
    *NETWORK
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = (proxy, dns);
}

/// This run connects without the proxy or tunnel that is on
/// (`--connect-directly`), and the next one will.
static DIRECT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static NEXT_DIRECT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Why the network is closed ([`close_network`]).
static CLOSED: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

/// Notes that this run was asked to connect directly.
pub fn set_direct(on: bool) {
    DIRECT.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn direct() -> bool {
    DIRECT.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the restart about to happen connects directly, for that run.
pub fn restart_directly(on: bool) {
    NEXT_DIRECT.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn next_start_direct() -> bool {
    NEXT_DIRECT.load(std::sync::atomic::Ordering::Relaxed)
}

/// Keeps this run from connecting at all, as the proxy or tunnel that is on
/// can't be used: `why`, for the window to say. Going straight instead would
/// show the network what the person hid from it.
pub fn close_network(why: String) {
    tracing::warn!(why, "nothing connects: the proxy or tunnel can't be used");
    #[cfg(feature = "discord")]
    backcord_discord::net::block();
    *CLOSED
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(why);
}

/// Why nothing connects in this run, if so.
pub fn network_closed() -> Option<String> {
    CLOSED
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// Whether this run goes through a proxy or tunnel, or nowhere as it can't
/// be used: the browser and the plug-ins' own requests would go around it.
pub fn proxied() -> bool {
    #[cfg(feature = "discord")]
    {
        backcord_discord::net::proxied()
    }
    #[cfg(not(feature = "discord"))]
    {
        false
    }
}

/// Whether names are looked up over Security's encrypted DNS: a program of the
/// system's, given a name, would ask the network's instead.
pub fn encrypted_dns() -> bool {
    #[cfg(feature = "discord")]
    {
        backcord_discord::net::encrypted_dns()
    }
    #[cfg(not(feature = "discord"))]
    {
        false
    }
}

/// `host`'s addresses, looked up as the rest of BACKCORD does, for a thread
/// that may wait.
pub fn addresses(host: &str) -> std::io::Result<Vec<std::net::IpAddr>> {
    #[cfg(feature = "discord")]
    {
        backcord_discord::net::addresses(host)
    }
    #[cfg(not(feature = "discord"))]
    {
        use std::net::ToSocketAddrs;
        Ok((host, 0)
            .to_socket_addrs()?
            .map(|address| address.ip())
            .collect())
    }
}

/// How this run connects, for the environment of a window or worker of its
/// own; none while it goes straight.
pub fn network_env() -> Option<(&'static str, String)> {
    #[cfg(feature = "discord")]
    {
        backcord_discord::net::for_worker()
            .map(|network| (backcord_discord::net::WORKER_ENV, network))
    }
    #[cfg(not(feature = "discord"))]
    {
        None
    }
}

/// Connects as the BACKCORD that started this one does ([`network_env`]):
/// whether that one's network is open, or none when it said nothing.
pub fn network_from_env() -> Option<bool> {
    #[cfg(feature = "discord")]
    {
        std::env::var_os(backcord_discord::net::WORKER_ENV)?;
        backcord_discord::net::worker_from_env();
        Some(!backcord_discord::net::blocked())
    }
    #[cfg(not(feature = "discord"))]
    {
        None
    }
}

/// What [`set_network`] last set, as it set it.
static NETWORK: std::sync::RwLock<(Option<String>, Option<String>)> =
    std::sync::RwLock::new((None, None));

/// The proxy and the encrypted DNS server set as BACKCORD started.
pub fn network() -> (Option<String>, Option<String>) {
    NETWORK
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// Whether `address` is a proxy BACKCORD can use.
pub fn valid_proxy(address: &str) -> bool {
    #[cfg(any(feature = "discord", feature = "matrix"))]
    {
        backcord_discord::net::valid_proxy(address)
    }
    #[cfg(not(any(feature = "discord", feature = "matrix")))]
    {
        let _ = address;
        false
    }
}

/// Lets discord.com's pages open their links here through the local RPC
/// server, or no longer: Settings' "Allow discord.com to open links in
/// BACKCORD".
pub fn allow_discord_pages(on: bool) {
    #[cfg(feature = "discord")]
    backcord_discord::own_activity::allow_discord_pages(on);
    #[cfg(not(feature = "discord"))]
    let _ = on;
}

/// The applications, by id, whose programs may send game invites from the
/// account, as the settings keep them.
pub fn set_inviters(ids: impl IntoIterator<Item = String>) {
    #[cfg(feature = "discord")]
    backcord_discord::rpc_access::set_inviters(ids);
    #[cfg(not(feature = "discord"))]
    let _ = ids.into_iter();
}

/// The person's answer to an application asking to send game invites; a no
/// lasts until BACKCORD starts again.
pub fn answer_inviter(id: &str, allow: bool) {
    #[cfg(feature = "discord")]
    backcord_discord::rpc_access::answer_inviter(id, allow);
    #[cfg(not(feature = "discord"))]
    let _ = (id, allow);
}

/// The person's answer to an Activity's question by its id, or none when it
/// couldn't be asked.
pub fn answer_activity(id: u64, said: Option<bool>) {
    #[cfg(feature = "discord")]
    crate::activity_host::answer(id, said);
    #[cfg(not(feature = "discord"))]
    let _ = (id, said);
}

/// Ignore Activities: the games and activities kept off the profile by
/// name, or with `only`, the only ones that show; see
/// `backcord_discord::own_activity::Ignored`.
pub fn set_ignored_activities(names: &[String], only: bool) {
    #[cfg(feature = "discord")]
    backcord_discord::own_activity::set_ignored(backcord_discord::own_activity::Ignored {
        names: names.to_vec(),
        only,
    });
    #[cfg(not(feature = "discord"))]
    let _ = (names, only);
}

/// The games and activities seen this run, for Ignore Activities' list.
pub fn seen_activities() -> std::sync::Arc<[String]> {
    #[cfg(feature = "discord")]
    return backcord_discord::own_activity::seen();
    #[cfg(not(feature = "discord"))]
    std::sync::Arc::default()
}

/// Whether two activity names are the same, but for case.
pub fn same_activity(a: &str, b: &str) -> bool {
    a.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .eq(b.trim().chars().flat_map(char::to_lowercase))
}

pub fn set_custom_games(games: &[(String, String)]) {
    #[cfg(feature = "discord")]
    backcord_discord::game_detection::custom_games::set(
        games
            .iter()
            .map(
                |(executable, name)| backcord_discord::game_detection::custom_games::CustomGame {
                    executable: executable.clone(),
                    name: name.clone(),
                },
            )
            .collect(),
    );
    #[cfg(not(feature = "discord"))]
    let _ = games;
}

#[cfg(feature = "discord")]
use crate::chat::is_frame_layer;

/// The categories message requests are listed under in the DM list.
pub const REQUESTS: &str = "Message requests";
pub const SPAM: &str = "Spam";
/// Icons and avatars are small; anything larger isn't one.
#[cfg(feature = "discord")]
const MAX_PICTURE_BYTES: usize = 12 * 1024 * 1024;
/// A picture View Icons shows large ([`chat::VIEW_PICTURE`]): a big
/// moving avatar or banner takes more.
#[cfg(feature = "discord")]
const MAX_VIEW_BYTES: usize = 48 * 1024 * 1024;
/// The most such a picture decodes at: still, the largest size Discord
/// gives; moving, less, as each frame is kept at it.
#[cfg(feature = "discord")]
const VIEW_SIZE: u32 = 4096;
#[cfg(feature = "discord")]
const VIEW_MOVING_SIZE: u32 = 1024;

/// The most a picture at `url` may take to download.
#[cfg(feature = "discord")]
fn most_bytes(url: &str) -> usize {
    if url.ends_with(chat::VIEW_PICTURE) {
        MAX_VIEW_BYTES
    } else {
        MAX_PICTURE_BYTES
    }
}
/// Profile banners, at the full profile's width; Discord's are 5:2.
#[cfg(feature = "discord")]
const BANNER_SIZE: (u32, u32) = (600, 240);
/// The size Discord serves them at; a larger one is shrunk to it.
#[cfg(feature = "discord")]
const PICTURE_SIZE: u32 = 128;
/// Decorations and nameplates. A decoration is 288 pixels square, shrunk to
/// show on the card's 96 pixels as sharply as an avatar on its 80. A nameplate,
/// 448x84 or 672x126, is shrunk to the smaller, twice a row's height.
#[cfg(feature = "discord")]
const COLLECTIBLE_SIZE: (u32, u32) = (448, 160);
/// The most a profile effect's layer is decoded at as the Shop previews
/// it ([`chat::PREVIEW_EFFECT_PICTURE`]): half Discord's 450 by 880, as
/// sharp as the details' 200 pixels tall need, and a quarter of a card's
/// [`EFFECT_SIZE`] to decode and keep.
#[cfg(feature = "discord")]
const PREVIEW_EFFECT_SIZE: (u32, u32) = (230, 450);
/// A bundle's art and its video, 1024 by 512 as Discord makes them: as
/// large as the Shop's details draw them, a little over, and no larger,
/// as the Shop keeps every product's picture while it's open.
#[cfg(feature = "discord")]
const BUNDLE_SIZE: (u32, u32) = (256, 128);
/// A layer of a profile frame, about as wide as a card draws it past its
/// sides; a rail runs the card's height. Shrinking one twice as wide when
/// it's drawn leaves its edges jagged.
#[cfg(feature = "discord")]
const FRAME_SIZE: (u32, u32) = (460, 1600);
/// The most a profile badge's icon is decoded at: twice the 20px it shows at.
#[cfg(feature = "discord")]
const BADGE_SIZE: u32 = 40;
/// The most a profile effect's picture is decoded at: Discord's are 450 by 880
/// pixels, and cover a card of 340 pixels or so.
#[cfg(feature = "discord")]
const EFFECT_SIZE: (u32, u32) = (340, 680);
/// Pictures downloading at once. They have turns of their own, apart from
/// the previews' (see `Api::download`), so neither waits behind the other.
#[cfg(feature = "discord")]
const PARALLEL_DOWNLOADS: usize = 8;
/// Pictures decoding at once, from disk or the network.
#[cfg(feature = "discord")]
const PARALLEL_DECODES: usize = 4;
/// Encoded pictures held while downloading or decoding. Keeping room for
/// both preserves the eight network slots without reading an unbounded
/// number of cached pictures ahead of the four decoders.
#[cfg(feature = "discord")]
const PARALLEL_BUFFERS: usize = PARALLEL_DOWNLOADS + PARALLEL_DECODES;
/// The most of [`PARALLEL_DOWNLOADS`] that moving pictures and those fetched
/// ahead hold together: often a megabyte each, they had all eight for many
/// seconds on a busy line, and the stills on screen had to wait for one to
/// end. The rest are only the stills' that are shown.
#[cfg(feature = "discord")]
const HEAVY_DOWNLOADS: usize = 4;
/// The most of [`HEAVY_DOWNLOADS`] that pictures fetched ahead hold, so the
/// moving ones on screen never wait behind them alone.
#[cfg(feature = "discord")]
const AHEAD_DOWNLOADS: usize = 2;
/// Background cache-fill workers, shared across every prefetch call: more
/// than [`AHEAD_DOWNLOADS`], as most only look whether the disk has theirs.
#[cfg(feature = "discord")]
const PREFETCH_WORKERS: usize = PARALLEL_DOWNLOADS;
/// Tries per picture whose download may work later, before its initial
/// shows until the connection comes back, or [`LAST_WAIT`] passed and more
/// pictures are asked for. One Discord never answered doesn't count: the
/// network was away, not the picture.
#[cfg(feature = "discord")]
const PICTURE_TRIES: u32 = 8;
/// How long downloads wait after a failure, doubling with each one after.
#[cfg(feature = "discord")]
const FIRST_WAIT: Duration = Duration::from_secs(2);
#[cfg(feature = "discord")]
const LAST_WAIT: Duration = Duration::from_secs(5 * 60);
/// The most pictures remembered as failed for good, about 1 MB of addresses.
#[cfg(feature = "discord")]
const FAILED: usize = 4000;

/// The server part of a DM's room id.
pub const DM_GUILD: &str = "@me";

/// A picture decoded from what was downloaded from `url`. When it's an
/// animation and BACKCORD keeps the file on disk, its frames read from there
/// rather than from a copy in memory.
#[cfg(feature = "discord")]
pub(crate) fn read_kept(url: &str, mut picture: chat::Picture) -> chat::Picture {
    if picture.animation.is_some()
        && let Some(file) = backcord_discord::cache::kept_picture(url)
    {
        picture.read_from(file, url);
    }
    picture
}

/// The start of a Discord folder's [`chat::ServerFolder::id`].
pub(crate) const FOLDER_PREFIX: &str = "discord-folder:";

pub fn server_id(guild: &str) -> String {
    format!("{PREFIX}{guild}")
}

pub fn room_id(guild: &str, channel: &str) -> String {
    format!("{PREFIX}{guild}:{channel}")
}

/// The sender of a Discord user's messages in BACKCORD's timeline.
pub fn sender_id(user: &str) -> String {
    format!("{PREFIX}{user}")
}

/// The Discord user a timeline message's sender names; none for Matrix.
pub fn sender_user(sender: &str) -> Option<&str> {
    sender.strip_prefix(PREFIX)
}

/// The Discord server and channel of a channel's room id.
pub fn parse_room(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix(PREFIX)?.split_once(':')
}

/// Before a server's id, the key a read of the newest message of each of its
/// channels comes back under: a JSON object of ids by channel id, from what
/// BACKCORD knows (`Action::ChannelExtrasRead`).
pub const NEWEST_MESSAGES: &str = "newest:";

/// Where Forward To sends to a Discord user with no DM listed: the DM
/// BACKCORD opens with them first, as `@me` and `@` with their id.
pub fn person_target(user: &str) -> String {
    format!("{PREFIX}{DM_GUILD}:@{user}")
}

/// The Discord user a [`person_target`] names.
pub fn target_person(id: &str) -> Option<&str> {
    parse_room(id)?.1.strip_prefix('@')
}

/// A place in Discord named by one of Discord's own links.
#[cfg(feature = "discord")]
pub use backcord_discord::link::Route as DiscordRoute;

/// Emulate Platforms: what BACKCORD says it is as it identifies on Discord's
/// gateway, from its next connection.
#[cfg(feature = "discord")]
pub use backcord_discord::client::{Emulated, fake_voice, set_emulation, set_fake_voice};

/// What's said while the network itself keeps BACKCORD from Discord.
#[cfg(feature = "discord")]
pub use backcord_discord::network::{NO_INTERNET, OFFLINE, SIGN_IN};

/// Whether `url` is an attachment's signed link that ran out by now.
#[cfg(feature = "discord")]
pub fn attachment_ran_out(url: &str) -> bool {
    crate::discord_text::link::has_run_out(url)
}

/// The Discord route a link names, when BACKCORD can open it itself.
#[cfg(feature = "discord")]
pub fn discord_route(link: &str) -> Option<DiscordRoute> {
    backcord_discord::link::parse(link)
}

/// The most invites a message shows a card for, as in Discord.
pub const INVITE_CARDS: usize = 3;

/// The codes of the Discord invites a message's Markdown links to, each
/// once, in order and at most [`INVITE_CARDS`]: those whose cards show
/// under it. Links in code don't count.
pub fn invite_codes(markdown: &str) -> Vec<String> {
    #[cfg(feature = "discord")]
    {
        linked(markdown, INVITE_CARDS, |route| match route {
            DiscordRoute::Invite { code } => Some(code),
            _ => None,
        })
    }
    #[cfg(not(feature = "discord"))]
    {
        let _ = markdown;
        Vec::new()
    }
}

/// The most messages a message shows a card for, as Vencord's
/// MessageLinkEmbeds does.
pub const MESSAGE_CARDS: usize = 2;

/// A Discord message one links to, by its server (`@me` for a DM), its
/// channel and its id.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MessageLink {
    pub guild: String,
    pub channel: String,
    pub message: String,
}

impl MessageLink {
    /// The room it's in.
    pub fn room(&self) -> String {
        room_id(&self.guild, &self.channel)
    }

    /// Discord's link to it, which opens it here as a link in a message does.
    pub fn url(&self) -> String {
        format!(
            "https://discord.com/channels/{}/{}/{}",
            self.guild, self.channel, self.message
        )
    }
}

/// The Discord messages a message's Markdown links to, each once, in order
/// and at most [`MESSAGE_CARDS`]: those whose cards show under it. Links
/// in code don't count.
pub fn message_links(markdown: &str) -> Vec<MessageLink> {
    #[cfg(feature = "discord")]
    {
        linked(markdown, MESSAGE_CARDS, |route| match route {
            DiscordRoute::Message {
                guild,
                channel,
                message,
            } => Some(MessageLink {
                guild,
                channel,
                message,
            }),
            _ => None,
        })
    }
    #[cfg(not(feature = "discord"))]
    {
        let _ = markdown;
        Vec::new()
    }
}

/// The most scheduled events a message shows a card for, as invites.
pub const EVENT_CARDS: usize = 3;

/// A server's scheduled event one links to, by their Discord ids.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EventLink {
    pub guild: String,
    pub event: String,
}

/// The scheduled events a message's Markdown links to, each once, in order
/// and at most [`EVENT_CARDS`]: those whose cards show under it. Links in
/// code don't count.
pub fn event_links(markdown: &str) -> Vec<EventLink> {
    #[cfg(feature = "discord")]
    {
        linked(markdown, EVENT_CARDS, |route| match route {
            DiscordRoute::Event { guild, event } => Some(EventLink { guild, event }),
            _ => None,
        })
    }
    #[cfg(not(feature = "discord"))]
    {
        let _ = markdown;
        Vec::new()
    }
}

/// The most cards for quests one message shows.
pub const QUEST_CARDS: usize = 3;

/// The ids of the quests a message's Markdown links to, each once, in
/// order and at most [`QUEST_CARDS`]: those whose cards show under it.
/// Links in code don't count, and none do while Questify turned Discord's
/// quests off.
pub fn quest_links(markdown: &str) -> Vec<String> {
    #[cfg(feature = "discord")]
    {
        if crate::extras::quests_off() {
            return Vec::new();
        }
        linked(markdown, QUEST_CARDS, |route| match route {
            DiscordRoute::Quest { quest } => Some(quest),
            _ => None,
        })
    }
    #[cfg(not(feature = "discord"))]
    {
        let _ = markdown;
        Vec::new()
    }
}

/// The most cards for gifts one message shows.
pub const GIFT_CARDS: usize = 3;

/// The codes of the gifts a message's Markdown links to, each once, in
/// order and at most [`GIFT_CARDS`]: those whose cards show under it.
/// Links in code don't count.
pub fn gift_codes(markdown: &str) -> Vec<String> {
    #[cfg(feature = "discord")]
    {
        linked(markdown, GIFT_CARDS, |route| match route {
            DiscordRoute::Gift { code } => Some(code),
            _ => None,
        })
    }
    #[cfg(not(feature = "discord"))]
    {
        let _ = markdown;
        Vec::new()
    }
}

/// What `pick` takes of the Discord links a message's Markdown has, each
/// once, in order and at most `most`, but those in code.
#[cfg(feature = "discord")]
fn linked<T: PartialEq>(
    markdown: &str,
    most: usize,
    pick: impl Fn(DiscordRoute) -> Option<T>,
) -> Vec<T> {
    // Most messages name no Discord link at all: they're let go of before
    // any parsing.
    if !markdown
        .as_bytes()
        .windows(7)
        .any(|word| word.eq_ignore_ascii_case(b"discord"))
    {
        return Vec::new();
    }
    let mut found: Vec<T> = Vec::new();
    for link in crate::links::web_addresses(markdown) {
        if let Some(one) = discord_route(link).and_then(&pick)
            && !found.contains(&one)
        {
            found.push(one);
            if found.len() == most {
                break;
            }
        }
    }
    found
}

/// A link BACKCORD can open itself, written as one word, as
/// [`backcord_discord::link::parse_written`] writes it: a place in
/// Discord, or a link from one of Discord's emails
/// ([`discord_email_link`]).
#[cfg(feature = "discord")]
pub fn discord_link(link: &str) -> Option<String> {
    backcord_discord::link::parse_written(link)
        .map(|(_, link)| link)
        .or_else(|| backcord_discord::recovery::handed(link))
}

/// Whether a link is one from Discord's emails about signing in or
/// account recovery, such as `https://discord.com/reset#token=...`, which
/// the sign-in's recovery screens open once the person goes on.
#[cfg(feature = "discord")]
pub fn discord_email_link(link: &str) -> bool {
    backcord_discord::recovery::handed(link).is_some()
}

/// The web page of a link, an app link's on discord.com; none for an app
/// link that names no place ([`backcord_discord::link::page_of`]).
#[cfg(feature = "discord")]
pub fn page_of(link: &str) -> Option<String> {
    backcord_discord::link::page_of(link)
}

/// What going on with a pasted or handed link from one of Discord's emails
/// does, when it acts at once: anyone can send such a link, for their own
/// account. A new password's links ask for it first, so say nothing here.
#[cfg(feature = "discord")]
pub fn email_link_does(link: &str) -> Option<&'static str> {
    use backcord_discord::recovery::{Kind, parse};
    match parse(link)?.kind? {
        Kind::OneTimeLogin => Some(
            "This link logs BACKCORD in to the account it was made for. Go on only if you asked Discord for it: with someone else's link you'd be using their account.",
        ),
        Kind::Authorize => Some(
            "This link lets a login from a new location into the account it was made for. Go on only if you're the one logging in.",
        ),
        Kind::ReportReview => Some(
            "This link asks Discord to look again at a report. Go on only if the report is yours.",
        ),
        Kind::Reset | Kind::Revert => None,
    }
}

/// The Discord server a server id names, as [`server_id`] makes it.
pub fn parse_server(id: &str) -> Option<&str> {
    id.strip_prefix(PREFIX).filter(|guild| !guild.contains(':'))
}

/// A custom status or what someone is doing, as it shows: the address of the
/// picture of the custom emoji it starts with, and its words. See
/// `backcord_discord::member_list::activity`.
pub fn status_parts(status: &str) -> (Option<String>, &str) {
    #[cfg(feature = "discord")]
    if let Some((emoji, words)) = backcord_discord::member_list::status_emoji(status) {
        return (custom_emoji_picture(&emoji.id, emoji.animated), words);
    }
    (None, status)
}

/// The address of a custom emoji's still; none in a build without Discord.
pub fn emoji_picture(id: &str) -> Option<String> {
    custom_emoji_picture(id, false)
}

/// The address of a custom emoji's picture, its moving one when it's
/// `animated`; none in a build without Discord.
pub fn custom_emoji_picture(id: &str, animated: bool) -> Option<String> {
    #[cfg(feature = "discord")]
    return Some(backcord_discord::ready::custom_emoji(
        id,
        animated,
        crate::chat::EMOJI_PICTURE_SIZE,
    ));
    #[cfg(not(feature = "discord"))]
    {
        let _ = (id, animated);
        None
    }
}

/// When the session of a voice channel with people in it started; none
/// once it's empty, though Discord's word that it ended may lag.
#[cfg(feature = "discord")]
fn voice_started(snapshot: &Snapshot, channel: &str) -> Option<u64> {
    // stati-senza-membri
    snapshot.voice_started.get(channel).copied()
}

/// A voice channel's status, while people are in it: Discord clears it as
/// the last one leaves, though its word may lag. Its custom emoji, written
/// `<:name:id>` or `<a:name:id>`, show as `:name:`, and come beside it with
/// their pictures.
/// A voice channel's status text, and its custom emoji as name, id and
/// whether animated.
#[cfg(feature = "discord")]
type VoiceStatus = (Option<std::sync::Arc<str>>, Vec<(String, String, bool)>);

#[cfg(feature = "discord")]
fn voice_status(snapshot: &Snapshot, channel: &str) -> VoiceStatus {
    let raw = snapshot.voice_status.get(channel);
    let Some(raw) = raw else {
        return (None, Vec::new());
    };
    let mut text = raw.to_string();
    let mut emoji: Vec<(String, String, bool)> = Vec::new();
    // Each emoji's own text: two with one name, as servers often have, would
    // otherwise show as the first. Invisible spaces tell them apart.
    let mut named: Vec<(String, String)> = Vec::new();
    for found in backcord_discord::message::custom_emoji(raw) {
        let shown = match named.iter().find(|(id, _)| *id == found.id) {
            Some((_, shown)) => shown.clone(),
            None => {
                let same = named
                    .iter()
                    .filter(|(_, shown)| {
                        shown.trim_matches(|c| c == ':' || c == '\u{200b}') == found.name
                    })
                    .count();
                let shown = format!(":{}{}:", found.name, "\u{200b}".repeat(same));
                named.push((found.id.clone(), shown.clone()));
                shown
            }
        };
        for tag in [
            format!("<a:{}:{}>", found.name, found.id),
            format!("<:{}:{}>", found.name, found.id),
        ] {
            text = text.replace(&tag, &shown);
        }
        if !emoji.iter().any(|(known, ..)| *known == shown) {
            let picture = backcord_discord::ready::custom_emoji(
                &found.id,
                found.animated,
                chat::EMOJI_PICTURE_SIZE,
            );
            emoji.push((shown, picture, found.animated));
        }
    }
    (Some(std::sync::Arc::from(text.trim())), emoji)
}

#[cfg(feature = "discord")]
/// The Activities going on in a channel, as embedded activity instances
/// tell of them.
fn activities_in(snapshot: &Snapshot, channel: &str) -> Vec<chat::VoiceActivity> {
    snapshot
        .voice_activities
        .get(channel)
        .cloned()
        .unwrap_or_default()
}

/// Who is in a voice channel or DM call.
#[cfg(feature = "discord")]
fn in_voice(snapshot: &Snapshot, channel: &str) -> Vec<VoicePerson> {
    snapshot
        .voice
        .get(channel)
        .into_iter()
        .flatten()
        .map(voice_person)
        .collect()
}

#[cfg(feature = "discord")]
/// A server tag as BACKCORD's chat shows it.
pub fn server_tag(tag: Option<backcord_discord::message::Tag>) -> Option<chat::ServerTag> {
    let tag = tag?;
    Some(chat::ServerTag {
        text: tag.text,
        badge: tag.badge,
        guild: tag.guild,
    })
}

#[cfg(feature = "discord")]
/// Discord's presence as BACKCORD's chat names it.
pub fn presence(presence: backcord_discord::member_list::Presence) -> chat::Presence {
    use backcord_discord::member_list::Presence as Discord;
    match presence {
        Discord::Online => chat::Presence::Online,
        Discord::Mobile => chat::Presence::Mobile,
        Discord::Idle => chat::Presence::Idle,
        Discord::DoNotDisturb => chat::Presence::DoNotDisturb,
        Discord::Offline => chat::Presence::Offline,
    }
}

#[cfg(feature = "discord")]
fn voice_person(member: &backcord_discord::service::VoiceMember) -> VoicePerson {
    VoicePerson {
        id: member.user_id.clone(),
        name: member.name.clone(),
        avatar: Some(member.avatar.clone()),
        decoration: member.decoration.clone(),
        muted: member.muted,
        deafened: member.deafened,
        server_muted: member.server_muted,
        server_deafened: member.server_deafened,
        streaming: member.streaming,
        video: member.video,
        elsewhere: member.elsewhere,
        tag: server_tag(member.tag.clone()),
        style: member
            .style
            .map(|style| std::sync::Arc::new(chat::NameStyle::from(style))),
        color: member.color,
    }
}

#[cfg(feature = "discord")]
/// The servers, channels and DMs to list, in Discord's order: by category,
/// text channels before voice channels in each, and the latest DM first.
/// They stay listed while Discord reconnects; joining and sending wait for
/// the connection. Voice channels this account can see but not join are
/// listed locked, as in Discord, though their chat may be read, and
/// channels it can't send in are read-only. Channels hidden from it are
/// listed locked only with `show_hidden`.
pub fn index(snapshot: &Snapshot, show_hidden: bool) -> (Vec<Arc<ChatRoom>>, Vec<Arc<ChatServer>>) {
    let mut index = Index::default();
    index.update(snapshot, show_hidden);
    (
        index.rooms().cloned().collect(),
        index.servers().cloned().collect(),
    )
}

/// [`index`], kept between snapshots: each server's rooms are made again
/// only when the server, this account's marks in it, who is in its voice
/// channels or its listed member count changed, so a large account's
/// thousands of channels aren't remade for every change. Rooms and servers
/// that come out the same as before are kept, so the application's lists go
/// on sharing them.
#[cfg(feature = "discord")]
#[derive(Default)]
pub struct Index {
    /// The DMs, the latest first.
    dms: Vec<Arc<ChatRoom>>,
    /// Each DM's room and what it was made from, by DM id.
    dm_sources: HashMap<String, IndexedDm>,
    /// Who the DMs were listed for: those a call rings leave this account out.
    me: String,
    servers: Vec<Indexed>,
    /// What the last snapshot listed the servers with besides each server
    /// itself; see [`Around`].
    around: Option<Around>,
}

/// What a snapshot's servers are listed with besides themselves and their
/// marks: who is in voice, the voice channels' statuses, start times and
/// Activities, which the tracker shares between snapshots while they stay
/// the same, the member count on screen, the threads on screen and the
/// folders. A snapshot with all of it the same, which is what most are,
/// lets each server that stayed the same skip comparing its channels one
/// by one.
#[cfg(feature = "discord")]
struct Around {
    voice: backcord_discord::service::VoiceMap,
    voice_status: Arc<HashMap<String, Arc<str>>>,
    voice_started: Arc<HashMap<String, u64>>,
    voice_activities: Arc<HashMap<String, Vec<chat::VoiceActivity>>>,
    listed: Option<backcord_discord::service::Listed>,
    viewing: Vec<String>,
    folders: Arc<[backcord_discord::settings::Folder]>,
}

#[cfg(feature = "discord")]
impl Around {
    fn of(snapshot: &Snapshot) -> Self {
        Self {
            voice: snapshot.voice.clone(),
            voice_status: snapshot.voice_status.clone(),
            voice_started: snapshot.voice_started.clone(),
            voice_activities: snapshot.voice_activities.clone(),
            listed: snapshot.listed.clone(),
            viewing: snapshot.viewing.clone(),
            folders: snapshot.folders.clone(),
        }
    }

    /// Whether `snapshot` lists its servers with the same voice channels,
    /// member count and threads on screen: the shared parts compared by
    /// address.
    fn same_channels(&self, snapshot: &Snapshot) -> bool {
        self.voice.same(&snapshot.voice)
            && Arc::ptr_eq(&self.voice_status, &snapshot.voice_status)
            && Arc::ptr_eq(&self.voice_started, &snapshot.voice_started)
            && Arc::ptr_eq(&self.voice_activities, &snapshot.voice_activities)
            && self.listed == snapshot.listed
            && self.viewing == snapshot.viewing
    }
}

/// The folder of the server `id` in `snapshot`'s server list, finding
/// each server's folder once, the first time one is asked for.
#[cfg(feature = "discord")]
fn server_folder<'a>(
    folders: &mut Option<HashMap<&'a str, &'a backcord_discord::settings::Folder>>,
    snapshot: &'a Snapshot,
    id: &str,
) -> Option<chat::ServerFolder> {
    folders
        .get_or_insert_with(|| {
            snapshot
                .folders
                .iter()
                .flat_map(|folder| folder.servers.iter().map(move |id| (id.as_str(), folder)))
                .collect()
        })
        .get(id)
        .map(|folder| chat::ServerFolder {
            id: format!("{FOLDER_PREFIX}{}", folder.id),
            name: folder.name.clone(),
            color: folder.color,
        })
}

/// One DM's room, and what it was made from.
#[cfg(feature = "discord")]
struct IndexedDm {
    /// Compared by address: the tracker shares a DM between snapshots while
    /// it doesn't change.
    source: Arc<Conversation>,
    premium: u8,
    /// Who was in its call.
    voice: Vec<VoiceMember>,
    /// The Activities going on in its call.
    activities: Vec<chat::VoiceActivity>,
    room: Arc<ChatRoom>,
}

/// One server's rooms, and what they were made from.
#[cfg(feature = "discord")]
struct Indexed {
    /// Compared by address: the server and its marks are each shared
    /// between snapshots while they don't change.
    source: MarkedServer,
    show_hidden: bool,
    premium: u8,
    /// Who was in each of its voice channels with anyone in it, by channel
    /// id; when each session started is among `statuses`.
    voice: Vec<(String, Vec<backcord_discord::service::VoiceMember>)>,
    /// The Activities going on in its channels, by channel id.
    activities: Vec<(String, Vec<chat::VoiceActivity>)>,
    /// The member count of its channel whose list was on screen.
    listed: Option<backcord_discord::service::Listed>,
    /// Its threads on screen, which list while they show.
    viewing: Vec<String>,
    /// What each of its voice channels' status said.
    statuses: Vec<(Option<std::sync::Arc<str>>, Option<u64>)>,
    rooms: Vec<Arc<ChatRoom>>,
    server: Arc<ChatServer>,
}

#[cfg(feature = "discord")]
impl Indexed {
    fn voice<'a>(
        snapshot: &'a Snapshot,
        server: &'a backcord_discord::ready::Server,
    ) -> impl Iterator<Item = (&'a String, &'a Vec<backcord_discord::service::VoiceMember>)> {
        server.voice_channels.iter().filter_map(|channel| {
            snapshot
                .voice
                .get_key_value(&channel.id)
                .filter(|(_, members)| !members.is_empty())
        })
    }

    fn activities<'a>(
        snapshot: &'a Snapshot,
        server: &'a backcord_discord::ready::Server,
    ) -> impl Iterator<Item = (&'a String, &'a Vec<chat::VoiceActivity>)> {
        server
            .voice_channels
            .iter()
            .chain(&server.text_channels)
            .filter_map(|channel| snapshot.voice_activities.get_key_value(&channel.id))
    }

    /// Each voice channel's status as Discord wrote it, and when its
    /// session started: compared as they come, never turned into text,
    /// since this runs for every server on every snapshot.
    fn statuses<'a>(
        snapshot: &'a Snapshot,
        server: &'a backcord_discord::ready::Server,
    ) -> impl Iterator<Item = (Option<&'a std::sync::Arc<str>>, Option<u64>)> + 'a {
        server.voice_channels.iter().map(|channel| {
            (
                snapshot.voice_status.get(&channel.id),
                voice_started(snapshot, &channel.id),
            )
        })
    }

    fn listed<'a>(
        snapshot: &'a Snapshot,
        server: &backcord_discord::ready::Server,
    ) -> Option<&'a backcord_discord::service::Listed> {
        snapshot.listed.as_ref().filter(|listed| {
            server
                .text_channels
                .iter()
                .any(|text| text.id == listed.channel)
        })
    }

    fn viewing<'a>(
        snapshot: &'a Snapshot,
        server: &'a backcord_discord::ready::Server,
    ) -> impl Iterator<Item = &'a String> + 'a {
        snapshot
            .viewing
            .iter()
            .filter(|viewing| server.threads.iter().any(|thread| &thread.id == *viewing))
    }

    /// Whether these rooms still show `server` in `snapshot`. With
    /// `same_channels`, the snapshot lists its servers with what the last
    /// did ([`Around::same_channels`]), which these rooms were found
    /// current with or made from, so only the server itself is compared.
    fn current(
        &self,
        snapshot: &Snapshot,
        server: &MarkedServer,
        show_hidden: bool,
        premium: u8,
        same_channels: bool,
    ) -> bool {
        let same_server = Arc::ptr_eq(&self.source.server, &server.server)
            && Arc::ptr_eq(&self.source.marks, &server.marks)
            && self.show_hidden == show_hidden
            && self.premium == premium;
        if !same_server || same_channels {
            return same_server;
        }
        self.listed.as_ref() == Self::listed(snapshot, server)
            && Self::viewing(snapshot, server).eq(self.viewing.iter())
            && Self::statuses(snapshot, server).eq(self
                .statuses
                .iter()
                .map(|(status, started)| (status.as_ref(), *started)))
            && Self::voice(snapshot, server)
                .eq(self.voice.iter().map(|(id, members)| (id, members)))
            && Self::activities(snapshot, server)
                .eq(self.activities.iter().map(|(id, running)| (id, running)))
    }
}

#[cfg(feature = "discord")]
impl Index {
    /// The DMs, then each server's rooms, as listed from the last snapshot.
    pub fn rooms(&self) -> impl Iterator<Item = &Arc<ChatRoom>> {
        self.dms
            .iter()
            .chain(self.servers.iter().flat_map(|indexed| &indexed.rooms))
    }

    /// The servers, as listed from the last snapshot.
    pub fn servers(&self) -> impl Iterator<Item = &Arc<ChatServer>> {
        self.servers.iter().map(|indexed| &indexed.server)
    }

    /// Lists `snapshot`, making again only the servers that changed; see
    /// [`Self::rooms`] and [`Self::servers`].
    pub fn update(&mut self, snapshot: &Snapshot, show_hidden: bool) {
        let premium = snapshot
            .account
            .as_ref()
            .map_or(0, |account| account.premium_type);
        let me = snapshot.user_id.as_deref().unwrap_or_default();
        let (same_channels, same_folders) = match &self.around {
            Some(around) => (
                around.same_channels(snapshot),
                Arc::ptr_eq(&around.folders, &snapshot.folders),
            ),
            None => (false, false),
        };
        if !(same_channels && same_folders) {
            self.around = Some(Around::of(snapshot));
        }
        // Each server is looked for where it was first, which is where it
        // stays unless the list changed; only then are they found by id.
        let mut last: Vec<Option<Indexed>> = std::mem::take(&mut self.servers)
            .into_iter()
            .map(Some)
            .collect();
        let mut by_id: Option<HashMap<String, usize>> = None;
        let mut folders = None;
        for (at, server) in snapshot.servers.iter().enumerate() {
            let found = match last.get_mut(at) {
                Some(slot)
                    if slot
                        .as_ref()
                        .is_some_and(|last| last.source.id == server.id) =>
                {
                    slot.take()
                }
                _ => by_id
                    .get_or_insert_with(|| {
                        last.iter()
                            .enumerate()
                            .filter_map(|(at, slot)| Some((slot.as_ref()?.source.id.clone(), at)))
                            .collect()
                    })
                    .get(&server.id)
                    .and_then(|&at| last[at].take()),
            };
            let current = found.as_ref().is_some_and(|indexed| {
                indexed.current(snapshot, server, show_hidden, premium, same_channels)
            });
            let indexed = match found {
                Some(mut indexed) if current => {
                    // A folder changes without its servers.
                    if !same_folders {
                        let folder = server_folder(&mut folders, snapshot, &server.id);
                        if indexed.server.folder != folder {
                            Arc::make_mut(&mut indexed.server).folder = folder;
                        }
                    }
                    indexed
                }
                last => {
                    let folder = server_folder(&mut folders, snapshot, &server.id);
                    let (made, mut listed) = server_rooms(snapshot, server, show_hidden, premium);
                    listed.folder = folder;
                    let (mut rooms, shown) = match last {
                        Some(last) if *last.server == listed => (last.rooms, last.server),
                        Some(last) => (last.rooms, Arc::new(listed)),
                        None => (vec![], Arc::new(listed)),
                    };
                    chat::share_list(&mut rooms, made);
                    Indexed {
                        source: server.clone(),
                        show_hidden,
                        premium,
                        voice: Indexed::voice(snapshot, server)
                            .map(|(id, members)| (id.clone(), members.clone()))
                            .collect(),
                        activities: Indexed::activities(snapshot, server)
                            .map(|(id, running)| (id.clone(), running.clone()))
                            .collect(),
                        listed: Indexed::listed(snapshot, server).cloned(),
                        viewing: Indexed::viewing(snapshot, server).cloned().collect(),
                        statuses: Indexed::statuses(snapshot, server)
                            .map(|(status, started)| (status.cloned(), started))
                            .collect(),
                        rooms,
                        server: shown,
                    }
                }
            };
            self.servers.push(indexed);
        }
        self.update_dms(snapshot, premium, me);
    }

    /// Lists the DMs of `snapshot`, making again only those that changed.
    fn update_dms(&mut self, snapshot: &Snapshot, premium: u8, me: &str) {
        if self.me != me {
            self.dm_sources.clear();
            me.clone_into(&mut self.me);
        }
        self.dms.clear();
        for dm in &snapshot.conversations {
            let voice = snapshot.voice.get(&dm.id).map_or(&[][..], Vec::as_slice);
            let activities = snapshot
                .voice_activities
                .get(&dm.id)
                .map_or(&[][..], Vec::as_slice);
            let current = |indexed: &IndexedDm| {
                Arc::ptr_eq(&indexed.source, dm)
                    && indexed.premium == premium
                    && indexed.voice == voice
                    && indexed.activities == activities
            };
            let room = match self.dm_sources.get_mut(dm.id.as_str()) {
                Some(indexed) if current(indexed) => indexed.room.clone(),
                Some(indexed) => {
                    // A call starting changes the DM but not its room.
                    let room = dm_room(snapshot, dm, premium, me);
                    if *indexed.room != room {
                        indexed.room = Arc::new(room);
                    }
                    indexed.source = dm.clone();
                    indexed.premium = premium;
                    voice.clone_into(&mut indexed.voice);
                    activities.clone_into(&mut indexed.activities);
                    indexed.room.clone()
                }
                None => {
                    let room = Arc::new(dm_room(snapshot, dm, premium, me));
                    let indexed = IndexedDm {
                        source: dm.clone(),
                        premium,
                        voice: voice.to_vec(),
                        activities: activities.to_vec(),
                        room: room.clone(),
                    };
                    self.dm_sources.insert(dm.id.clone(), indexed);
                    room
                }
            };
            self.dms.push(room);
        }
        // Each DM closed leaves one more indexed than listed.
        if self.dm_sources.len() > self.dms.len() {
            let open: HashSet<&str> = snapshot
                .conversations
                .iter()
                .map(|dm| dm.id.as_str())
                .collect();
            self.dm_sources.retain(|id, _| open.contains(id.as_str()));
        }
    }

    /// [`Self::update`], into lists that change only where they differ.
    #[cfg(test)]
    fn update_into(
        &mut self,
        snapshot: &Snapshot,
        show_hidden: bool,
        rooms: &mut Vec<Arc<ChatRoom>>,
        servers: &mut Vec<Arc<ChatServer>>,
    ) -> bool {
        self.update(snapshot, show_hidden);
        chat::sync_list(rooms, self.rooms()) | chat::sync_list(servers, self.servers())
    }
}

/// Discord's epoch, in Unix milliseconds, from which snowflakes count.
const DISCORD_EPOCH: u64 = 1_420_070_400_000;

/// A thread of `server` with its `marks` as a list of its threads shows
/// it, naming people as `names` knows them; none for a channel that isn't a
/// thread.
#[cfg(feature = "discord")]
pub fn listed_thread(
    server: &backcord_discord::ready::Server,
    names: &backcord_discord::message::Names,
    thread: &backcord_discord::ready::Channel,
    marks: ChannelMarks,
) -> Option<chat::ListedThread> {
    let details = thread.thread.as_deref()?;
    let last = details
        .last_message
        .max(thread.id.parse().unwrap_or_default());
    let person = |user: &str| {
        Some(chat::ThreadPerson {
            name: names.name(&server.id, user)?.to_owned(),
            avatar: names.avatar(Some(&server.id), user),
            color: server.color(names.roles(&server.id, user)),
        })
    };
    let recent = details.recent.as_deref().map(|recent| {
        let (text, emoji) = card_text(server, names, &recent.content);
        chat::RecentMessage {
            author: thread_person(server, names, &recent.author),
            text,
            emoji,
        }
    });
    Some(chat::ListedThread {
        room: room_id(&server.id, &thread.id),
        name: thread.name.clone(),
        private: details.private,
        joined: details.joined,
        archived: details.archived,
        last,
        active_ms: (last >> 22) + DISCORD_EPOCH,
        owner: details.owner.as_deref().and_then(person),
        recent,
        members: details.members,
        member_avatars: details
            .member_preview
            .iter()
            .map(|user| names.avatar(Some(&server.id), user))
            .collect(),
        tags: details.tags.clone(),
        pinned: details.pinned,
        replies: details.messages,
        opened: marks.opened,
        unread: marks.opened && marks.unread,
        created_ms: (thread.id.parse::<u64>().unwrap_or_default() >> 22) + DISCORD_EPOCH,
    })
}

/// Someone a forum's card or a list of threads names, as `names` knows
/// them in `server`; "Unknown" for someone it doesn't.
#[cfg(feature = "discord")]
fn thread_person(
    server: &backcord_discord::ready::Server,
    names: &backcord_discord::message::Names,
    user: &str,
) -> chat::ThreadPerson {
    chat::ThreadPerson {
        name: names.name(&server.id, user).unwrap_or("Unknown").to_owned(),
        avatar: names.avatar(Some(&server.id), user),
        color: server.color(names.roles(&server.id, user)),
    }
}

/// A forum post's first message, as its card shows it.
#[cfg(feature = "discord")]
pub fn post_starter(
    server: &backcord_discord::ready::Server,
    names: &backcord_discord::message::Names,
    starter: &backcord_discord::forum::Starter,
) -> chat::PostStarter {
    let (text, emoji) = card_text(server, names, &starter.content);
    chat::PostStarter {
        author: thread_person(server, names, &starter.author),
        text,
        emoji,
        reaction: starter
            .reaction
            .as_ref()
            .map(|(emoji, count)| (shown_emoji(emoji), *count)),
        picture: starter.picture.clone(),
        spoiler: starter.spoiler,
        sensitive: starter.sensitive,
    }
}

/// A message's text as a thread's or post's card shows it: one line without
/// its Markdown, its spoilers hidden, and the custom emoji in it.
#[cfg(feature = "discord")]
fn card_text(
    server: &backcord_discord::ready::Server,
    names: &backcord_discord::message::Names,
    content: &str,
) -> (String, Vec<chat::CustomEmoji>) {
    let shown = crate::spoiler::hide(&names.render(Some(server), content));
    let text = one_line(&chat::notification_text(&shown));
    let mut emoji = crate::discord_text::emoji_in(content);
    emoji.retain(|each| text.contains(&each.text));
    (text, emoji)
}

/// Text on one line, its runs of space as one.
#[cfg(feature = "discord")]
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A forum's emoji as a tag or a card shows it.
#[cfg(feature = "discord")]
pub fn shown_emoji(emoji: &backcord_discord::forum::Emoji) -> chat::ShownEmoji {
    use backcord_discord::forum::Emoji;
    match emoji {
        Emoji::Unicode(text) => chat::ShownEmoji {
            text: text.clone(),
            picture: None,
        },
        Emoji::Custom { id, name, animated } => chat::ShownEmoji {
            text: format!(":{name}:"),
            picture: Some(backcord_discord::ready::custom_emoji(id, *animated, 48)),
        },
    }
}

/// A forum's emoji as its settings change it.
#[cfg(feature = "discord")]
pub fn picked_emoji(emoji: &backcord_discord::forum::Emoji) -> chat::PickedEmoji {
    use backcord_discord::forum::Emoji;
    let (id, name) = match emoji {
        Emoji::Unicode(text) => (None, text.clone()),
        Emoji::Custom { id, name, .. } => (Some(id.clone()), name.clone()),
    };
    chat::PickedEmoji {
        id,
        name,
        shown: shown_emoji(emoji),
    }
}

/// The tags a forum's posts may take, in its order.
#[cfg(feature = "discord")]
pub fn forum_tags(forum: &backcord_discord::forum::Forum) -> Vec<chat::ForumTag> {
    forum
        .tags
        .iter()
        .map(|tag| chat::ForumTag {
            id: tag.id.clone(),
            name: tag.name.clone(),
            emoji: tag.emoji.as_ref().map(shown_emoji),
            moderated: tag.moderated,
        })
        .collect()
}

/// The item of the last message read in a channel, from its snowflake.
#[cfg(feature = "discord")]
fn read_item(last_read: u64) -> Option<String> {
    (last_read != 0).then(|| format!("d:{last_read}"))
}

/// The item a Discord message sent at this Unix time would have: the
/// smallest snowflake of that time, which the messages around it load by.
pub fn item_at(seconds: u64) -> String {
    let order = seconds.saturating_mul(1000).saturating_sub(DISCORD_EPOCH) << 22;
    format!("d:{order}")
}

/// Where a Discord message's item falls in its channel: its snowflake.
pub fn item_order(item: &str) -> Option<u64> {
    item.strip_prefix("d:")?.parse().ok()
}

/// A Discord channel's unread messages as Unread Count Badge counted
/// them, while it's unread and they were counted.
#[cfg(feature = "discord")]
fn unread_count(marks: &backcord_discord::marked::ChannelMarks) -> Option<(u32, bool)> {
    (marks.unread && marks.count.messages > 0).then_some((marks.count.messages, marks.count.more))
}

/// The custom emoji (name, id and whether it moves) of a DM's latest
/// message that its line `text` shows, each by its text there: another of
/// one's name as `:name~1:`, as `Names::render` writes it.
#[cfg(feature = "discord")]
fn preview_emoji(emoji: &[(String, String, bool)], text: &str) -> Vec<chat::CustomEmoji> {
    emoji
        .iter()
        .enumerate()
        .filter_map(|(index, (name, id, animated))| {
            let alike = emoji[..index].iter().filter(|(known, ..)| known == name);
            Some(chat::CustomEmoji {
                text: match alike.count() {
                    0 => format!(":{name}:"),
                    place => format!(":{name}~{place}:"),
                },
                id: id.clone(),
                animated: *animated,
                usable: true,
                picture: custom_emoji_picture(id, *animated)?,
            })
        })
        // A long message's end isn't kept, nor a spoiler shown.
        .filter(|emoji| text.contains(&emoji.text))
        .collect()
}

/// A DM or group DM as the DM list shows it.
#[cfg(feature = "discord")]
fn dm_room(snapshot: &Snapshot, dm: &Conversation, premium: u8, me: &str) -> ChatRoom {
    ChatRoom {
        id: room_id(PRIVATE, &dm.id),
        network: Network::Discord,
        capabilities: Network::Discord.capabilities(),
        name: dm.name.clone(),
        direct: true,
        voice: false,
        encrypted: false,
        members: dm.people as u64,
        online: None,
        unread: u64::from(dm.unread),
        unread_count: None,
        mentions: dm.mentions,
        muted: dm.muted,
        behind: dm.behind,
        last_read: read_item(dm.last_read),
        locked: false,
        join_locked: false,
        // Replying waits until the request is accepted.
        read_only: dm.request,
        reacts: if dm.request {
            Reacts::None
        } else {
            Reacts::Any
        },
        slowed: false,
        slowmode: 0,
        timed_out_until: None,
        category: match (dm.request, dm.spam) {
            (_, true) => SPAM,
            (true, false) => REQUESTS,
            _ => "",
        }
        .into(),
        category_id: None,
        request: dm.request,
        person: dm.person.clone(),
        people: in_voice(snapshot, &dm.id),
        ringing: dm
            .ringing
            .iter()
            .filter(|person| person.user_id != me)
            .map(voice_person)
            .collect(),
        // Anti Group Call: a group's call never rings; Ignore Calls: nor
        // do those of the people and groups it lists.
        incoming: dm.ringing.iter().any(|person| person.user_id == me)
            && !(dm.person.is_none() && crate::extras::anti_group_call())
            && !crate::extras::ignores_call(&dm.id, dm.person.as_deref()),
        avatar: dm.avatar.clone(),
        decoration: dm.decoration.clone(),
        nameplate: dm.nameplate.clone().map(|plate| Arc::new(plate.into())),
        style: dm.style.map(|style| Arc::new(style.into())),
        upload_limit: backcord_discord::api::upload_limit(premium, None),
        voice_messages: !dm.request,
        presence: dm.presence.map(presence),
        activity: dm.activity.clone(),
        activities: dm.activities.clone(),
        parent: None,
        forum: false,
        mark: Default::default(),
        unlisted: false,
        tag: server_tag(dm.tag.clone()),
        official: dm.official,
        empty: dm.empty,
        preview: dm.preview.as_ref().map(|preview| {
            let text = one_line(&chat::notification_text(&crate::spoiler::hide(
                &preview.text,
            )));
            let emoji = preview_emoji(&preview.emoji, &text);
            Box::new(chat::RequestPreview {
                text,
                emoji,
                files: preview.files,
                at: backcord_discord::message::snowflake_ms(&preview.id),
                own: preview.own,
            })
        }),
        voice_started: None,
        voice_limit: 0,
        voice_moves: false,
        voice_status: None,
        voice_status_emoji: Vec::new(),
        // The Activities started in it, which messages tell of.
        voice_activities: activities_in(snapshot, &dm.id),
    }
}

/// A server's channels to list, in Discord's order, and the server.
#[cfg(feature = "discord")]
fn server_rooms(
    snapshot: &Snapshot,
    server: &MarkedServer,
    show_hidden: bool,
    premium: u8,
) -> (Vec<ChatRoom>, ChatServer) {
    let me = snapshot.user_id.as_deref().unwrap_or_default();
    let text = server.text_channels().map(|channel| (false, channel));
    let voice = server.voice_channels().map(|channel| (true, channel));
    let mut listed: Vec<_> = text
        .chain(voice)
        .filter(|(_, channel)| show_hidden || channel.marks.access != Access::Hidden)
        .collect();
    let mut rooms = Vec::with_capacity(listed.len());
    listed.sort_by_cached_key(|(voice, channel)| {
        (
            server.category_order(channel),
            *voice,
            channel.position,
            channel.id.clone(),
        )
    });
    // Threads list under their channels, as in Discord's client: those this
    // account is in that are still active, while they're new enough, unread
    // and not muted, or mention it; and those on screen.
    let mut threads: std::collections::HashMap<&str, Vec<MarkedChannel<'_>>> =
        std::collections::HashMap::new();
    for thread in server.threads() {
        let Some(details) = thread.thread.as_deref() else {
            continue;
        };
        let marks = thread.marks;
        let relevant = !marks.quiet || marks.unread && !marks.muted || marks.mentions > 0;
        let shown = details.joined && !details.archived && relevant
            || snapshot.viewing.contains(&thread.id);
        if shown
            && marks.access != Access::Hidden
            && let Some(parent) = thread.channel.parent.as_deref()
        {
            threads.entry(parent).or_default().push(thread);
        }
    }
    // Pinned channels list above the rest, as Discord's client lists them:
    // by their own position, voice channels after text ones.
    let mut pinned: Vec<_> = listed
        .iter()
        .filter(|(_, channel)| server.marks.notifications.of(&channel.id).pinned())
        .map(|&(voice, channel)| (voice, channel.position, &channel.channel.id))
        .collect();
    pinned.sort_unstable();
    let pinned = pinned
        .into_iter()
        .map(|(_, _, channel)| room_id(&server.id, channel))
        .collect();
    // With Show All Channels off, the list leaves out the text channels
    // this account doesn't follow, itself or through their category, as
    // Discord's client does; pinned ones show above the rest all the same,
    // and voice channels all show, as Discord's client lists them after
    // the rest.
    let follows_only = server.follows_only();
    let unlisted = |channel: &backcord_discord::ready::Channel| {
        follows_only
            && !server.marks.notifications.of(&channel.id).pinned()
            && !server
                .marks
                .notifications
                .follows(&channel.id, channel.parent.as_deref())
    };
    let mut channels = Vec::new();
    // A category's channels come together, and share its room id.
    let mut shared: Option<(&str, Arc<str>)> = None;
    for (voice, MarkedChannel { channel, marks }) in listed {
        let id = room_id(&server.id, &channel.id);
        let category = server.category(channel);
        let category_id = category
            .and(channel.parent.as_deref())
            .map(|parent| match &shared {
                Some((known, id)) if *known == parent => id.clone(),
                _ => shared
                    .insert((parent, room_id(&server.id, parent).into()))
                    .1
                    .clone(),
            });
        let category = category
            .map(|category| category.name.clone())
            .unwrap_or_default();
        rooms.push(if voice {
            let may_send = server.may_send(channel, me, &server.marks.roles);
            let (status, status_emoji) = voice_status(snapshot, &channel.id);
            ChatRoom {
                id: id.clone(),
                network: Network::Discord,
                capabilities: Network::Discord.capabilities(),
                name: channel.name.clone(),
                direct: false,
                voice: true,
                // Its chat isn't end-to-end encrypted, as no Discord
                // channel's is; its calls are, as `call_encrypted` says.
                encrypted: false,
                members: snapshot
                    .voice
                    .get(&channel.id)
                    .map_or(0, |members| members.len() as u64),
                online: None,
                unread: u64::from(marks.unread),
                unread_count: unread_count(&marks),
                mentions: marks.mentions,
                muted: marks.muted,
                behind: marks.behind,
                last_read: read_item(marks.last_read),
                locked: marks.access == Access::Hidden,
                join_locked: marks.access != Access::Join,
                read_only: !may_send,
                voice_messages: may_send
                    && server.may_send_voice_messages(channel, me, &server.marks.roles),
                reacts: reacts(server, channel, me),
                slowed: server.slowed(channel, me, &server.marks.roles),
                slowmode: slowmode(server, channel, me),
                timed_out_until: server.my_timeout.as_ref().map(|timeout| timeout.until),
                category,
                category_id: category_id.clone(),
                request: false,
                person: None,
                people: in_voice(snapshot, &channel.id),
                voice_started: voice_started(snapshot, &channel.id),
                voice_limit: channel.user_limit,
                voice_moves: server.roles.is_empty()
                    || server.channel_permissions(channel, me, &server.marks.roles)
                        & backcord_discord::ready::permission::MOVE_MEMBERS
                        != 0,
                voice_status: status,
                voice_status_emoji: status_emoji,
                voice_activities: activities_in(snapshot, &channel.id),
                ringing: vec![],
                incoming: false,
                avatar: None,
                decoration: None,
                nameplate: None,
                style: None,
                presence: None,
                activity: None,
                activities: Default::default(),
                upload_limit: backcord_discord::api::upload_limit(
                    premium,
                    Some(server.premium_tier),
                ),
                parent: None,
                forum: false,
                mark: mark(server, channel),
                unlisted: false,
                tag: None,
                official: false,
                empty: false,
                preview: None,
            }
        } else {
            let listed = snapshot
                .listed
                .as_ref()
                .filter(|listed| listed.channel == channel.id);
            ChatRoom {
                id: id.clone(),
                network: Network::Discord,
                capabilities: Network::Discord.capabilities(),
                name: channel.name.clone(),
                direct: false,
                voice: false,
                // Discord messages aren't end-to-end encrypted.
                encrypted: false,
                // Known for the channel whose member list is on screen.
                members: listed.map_or(0, |listed| listed.count),
                online: listed.and_then(|listed| listed.online),
                unread: u64::from(marks.unread),
                unread_count: unread_count(&marks),
                mentions: marks.mentions,
                // Muted itself or through its category.
                muted: marks.muted,
                behind: marks.behind,
                last_read: read_item(marks.last_read),
                locked: marks.access == Access::Hidden,
                join_locked: false,
                read_only: marks.access == Access::Locked,
                voice_messages: marks.access != Access::Locked
                    && server.may_send_voice_messages(channel, me, &server.marks.roles),
                reacts: reacts(server, channel, me),
                slowed: server.slowed(channel, me, &server.marks.roles),
                slowmode: slowmode(server, channel, me),
                timed_out_until: server.my_timeout.as_ref().map(|timeout| timeout.until),
                category,
                category_id: category_id.clone(),
                request: false,
                person: None,
                people: vec![],
                ringing: vec![],
                incoming: false,
                avatar: None,
                decoration: None,
                nameplate: None,
                style: None,
                presence: None,
                activity: None,
                activities: Default::default(),
                upload_limit: backcord_discord::api::upload_limit(
                    premium,
                    Some(server.premium_tier),
                ),
                parent: None,
                forum: channel.forum.is_some(),
                mark: mark(server, channel),
                unlisted: unlisted(channel),
                tag: None,
                official: false,
                empty: false,
                preview: None,
                voice_started: None,
                voice_limit: 0,
                voice_moves: false,
                voice_status: None,
                voice_status_emoji: Vec::new(),
                voice_activities: activities_in(snapshot, &channel.id),
            }
        });
        channels.push(id);
        // Each thread's channel is the room listed before the first of them.
        let parent = rooms.len() - 1;
        for thread in threads.remove(channel.id.as_str()).into_iter().flatten() {
            let room = thread_room(server, thread, &rooms[parent], me, premium);
            channels.push(room.id.clone());
            rooms.push(room);
        }
    }
    let server = ChatServer {
        id: server_id(&server.id),
        name: server.name.clone(),
        channels,
        discord: true,
        muted: server.marks.muted,
        unavailable: server.unavailable,
        icon: server.icon.clone(),
        tag: server_tag(server.tag.clone()),
        // Index::update sets it, since a folder changes without its servers.
        folder: None,
        hide_muted: server.marks.notifications.hide_muted_channels,
        community: server.community,
        afk_channel: server
            .afk_channel
            .as_deref()
            .map(|channel| room_id(&server.id, channel)),
        pinned,
        banner: server.banner.clone(),
        verified: server.verified,
        boosts: server.boost_bar.then_some(server.boosts),
        premium_tier: (server.premium_tier > 0).then_some(server.premium_tier),
        events: server
            .events
            .iter()
            .map(|event| {
                let seconds = |time: &str| {
                    backcord_discord::message::iso_ms(time)
                        .map_or(0, |ms| i64::try_from(ms / 1000).unwrap_or(0))
                };
                chat::ServerEvent {
                    id: event.id.clone(),
                    name: event.name.clone(),
                    start: seconds(&event.start),
                    end: event.end.as_deref().map(seconds),
                    location: event.location.clone(),
                    kind: event.kind,
                    room: event
                        .channel
                        .as_deref()
                        .map(|channel| room_id(&server.id, channel)),
                    active: event.status == 2,
                    interested: event.interested,
                    mine: event.mine,
                    description: event.description.clone(),
                    cover: event.cover.clone(),
                    creator_id: event.creator_id.clone(),
                    creator: event.creator.clone(),
                    repeat: event.repeat.into(),
                    repeat_shift: event.repeat_shift,
                    occurrence: event.occurrence,
                    exceptions: event
                        .exceptions
                        .iter()
                        .map(|exception| chat::EventException {
                            id: exception.id.clone(),
                            canceled: exception.canceled,
                            start: exception.start.as_deref().map(seconds),
                            end: exception.end.as_deref().map(seconds),
                        })
                        .collect(),
                }
            })
            .collect(),
    };
    (rooms, server)
}

/// The seconds `me` waits between messages in `channel`: its slowmode,
/// unless `me` may bypass it; 0 without.
#[cfg(feature = "discord")]
fn slowmode(server: &MarkedServer, channel: &backcord_discord::ready::Channel, me: &str) -> u32 {
    if server.slowed(channel, me, &server.marks.roles) {
        channel.slowmode
    } else {
        0
    }
}

/// What reacting `me` may do in a server's channel or thread, as Discord's
/// client decides apart from sending: nothing while timed out, unless the
/// owner or an administrator, or in an archived thread that's locked or
/// that `me` couldn't open again by sending in it; any reaction with Add
/// Reactions; and else only adding to those already there.
#[cfg(feature = "discord")]
fn reacts(server: &MarkedServer, channel: &backcord_discord::ready::Channel, me: &str) -> Reacts {
    use backcord_discord::ready::permission::{
        ADD_REACTIONS, ALL, SEND_MESSAGES, SEND_MESSAGES_IN_THREADS,
    };
    // Without the server's roles, only the timeout is known.
    let permissions = if server.roles.is_empty() {
        ADD_REACTIONS | SEND_MESSAGES | SEND_MESSAGES_IN_THREADS
    } else {
        server.channel_permissions(channel, me, &server.marks.roles)
    };
    let reopens = SEND_MESSAGES | SEND_MESSAGES_IN_THREADS;
    let shut = channel.thread.as_ref().is_some_and(|thread| {
        thread.archived && (thread.locked || permissions & reopens != reopens)
    });
    if server.my_timeout.is_some() && permissions != ALL || shut {
        Reacts::None
    } else if permissions & ADD_REACTIONS != 0 {
        Reacts::Any
    } else {
        Reacts::Existing
    }
}

/// What a server channel's icon shows besides, as Discord's client marks
/// it: the rules channel above all, then its kind, and whether @everyone is
/// kept out of it or it's age-restricted.
#[cfg(feature = "discord")]
fn mark(server: &MarkedServer, channel: &backcord_discord::ready::Channel) -> chat::ChannelMark {
    use chat::MarkKind;
    chat::ChannelMark {
        kind: if server.rules_channel.as_deref() == Some(channel.id.as_str()) {
            MarkKind::Rules
        } else if channel.announcement {
            MarkKind::Announcement
        } else if channel.media {
            MarkKind::Media
        } else if channel.stage {
            MarkKind::Stage
        } else {
            MarkKind::Plain
        },
        private: server.private(channel),
        age_restricted: channel.nsfw,
        spoiler: channel.spoiler,
    }
}

/// A thread as it lists under `parent`, its channel's room.
#[cfg(feature = "discord")]
fn thread_room(
    server: &MarkedServer,
    thread: MarkedChannel<'_>,
    parent: &ChatRoom,
    me: &str,
    premium: u8,
) -> ChatRoom {
    ChatRoom {
        id: room_id(&server.id, &thread.id),
        network: Network::Discord,
        capabilities: Network::Discord.capabilities(),
        name: thread.name.clone(),
        direct: false,
        voice: false,
        encrypted: false,
        // Its member list is its channel's.
        members: 0,
        online: None,
        unread: u64::from(thread.marks.unread),
        unread_count: unread_count(&thread.marks),
        mentions: thread.marks.mentions,
        muted: thread.marks.muted,
        behind: thread.marks.behind,
        last_read: read_item(thread.marks.last_read),
        locked: false,
        join_locked: false,
        // Locked, or this account may not write in threads here.
        read_only: thread.marks.access == Access::Locked,
        voice_messages: thread.marks.access != Access::Locked
            && server.may_send_voice_messages(&thread, me, &server.marks.roles),
        reacts: reacts(server, &thread, me),
        slowed: server.slowed(&thread, me, &server.marks.roles),
        slowmode: slowmode(server, &thread, me),
        timed_out_until: server.my_timeout.as_ref().map(|timeout| timeout.until),
        category: parent.category.clone(),
        category_id: parent.category_id.clone(),
        request: false,
        person: None,
        people: vec![],
        ringing: vec![],
        incoming: false,
        avatar: None,
        decoration: None,
        nameplate: None,
        style: None,
        presence: None,
        activity: None,
        activities: Default::default(),
        upload_limit: backcord_discord::api::upload_limit(premium, Some(server.premium_tier)),
        parent: Some(parent.id.clone()),
        forum: false,
        mark: Default::default(),
        unlisted: parent.unlisted,
        tag: None,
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

/// Downloads server icons and avatars, and reports each as [`Event::Picture`].
/// Dropping it cancels the downloads.
#[cfg(feature = "discord")]
pub(crate) struct Pictures {
    /// Counts the batches asked for, which take turns newest first.
    batches: u64,
    loads: Arc<PictureLoads>,
    prefetch: Arc<Prefetch>,
    prefetch_started: bool,
    tasks: JoinSet<()>,
}

/// Foreground and background share jobs by URL, as well as all their limits.
#[cfg(feature = "discord")]
struct PictureLoads {
    turns: Arc<Turns>,
    /// Both queues take the newest batch first, before reading any encoded
    /// bytes and before decoding them respectively.
    buffers: Arc<Turns>,
    decodes: Arc<Turns>,
    backoff: Mutex<Backoff>,
    pending: Arc<Mutex<HashMap<String, Waiting>>>,
    /// The pictures that failed for good, which aren't tried again: Discord
    /// said there is none, or what came doesn't decode. One that failed only
    /// while Discord or the network was down is tried again when asked for.
    /// At most [`FAILED`] are remembered.
    failed: Mutex<HashSet<String>>,
    /// The pictures shown that used up their tries, though they may work
    /// later, and when: they go again by themselves, as nothing asks for
    /// one twice.
    gave_up: Mutex<HashMap<String, Instant>>,
}

/// A picture on its way: the batch it goes in, what calls it off, and where
/// to show it. A prefetch promoted to the foreground gains an event sender
/// and a newer batch without starting a second download.
#[cfg(feature = "discord")]
struct Waiting {
    batch: Arc<AtomicU64>,
    cancel: AbortHandle,
    events: Option<UnboundedSender<Event>>,
}

/// Only URLs are queued; a fixed number of workers owns the active jobs.
#[cfg(feature = "discord")]
#[derive(Default)]
struct Prefetch {
    queue: Mutex<PrefetchQueue>,
    ready: Notify,
}

#[cfg(feature = "discord")]
#[derive(Default)]
struct PrefetchQueue {
    urls: VecDeque<Arc<str>>,
    queued: HashSet<Arc<str>>,
}

/// Locks `mutex`, through a poisoning: what it guards stays whole.
#[cfg(feature = "discord")]
fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Turns to download, the newest batch asked for going first, in its own
/// order: rows scrolled past wait behind those on screen now, which go top
/// to bottom.
#[cfg(feature = "discord")]
pub(crate) struct Turns {
    /// The most [`Lane::Moving`] and [`Lane::Ahead`] hold together, and the
    /// most [`Lane::Ahead`] does.
    heavy: usize,
    ahead: usize,
    state: Mutex<TurnState>,
}

/// What a turn is for, which says how many of its like may hold one.
#[cfg(feature = "discord")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lane {
    /// A still someone waits to see: any turn.
    Still,
    Moving,
    /// Fetched ahead (batch 0), for nobody to see yet.
    Ahead,
}

#[cfg(feature = "discord")]
impl Lane {
    fn of(batch: u64, moves: bool) -> Self {
        match (batch, moves) {
            (0, _) => Self::Ahead,
            (_, true) => Self::Moving,
            (_, false) => Self::Still,
        }
    }
}

#[cfg(feature = "discord")]
struct TurnState {
    free: usize,
    /// The turns held in the two lanes that may not hold them all.
    moving: usize,
    ahead: usize,
    /// With their batch, which can move to a newer one while it waits, in
    /// the order they came.
    waiting: Vec<TurnWaiter>,
}

#[cfg(feature = "discord")]
impl TurnState {
    fn may(&self, lane: Lane, turns: &Turns) -> bool {
        let heavy = self.moving + self.ahead < turns.heavy;
        self.free > 0
            && match lane {
                Lane::Still => true,
                Lane::Moving => heavy,
                Lane::Ahead => heavy && self.ahead < turns.ahead,
            }
    }

    fn give(&mut self, lane: Lane) {
        self.free -= 1;
        match lane {
            Lane::Still => {}
            Lane::Moving => self.moving += 1,
            Lane::Ahead => self.ahead += 1,
        }
    }

    fn back(&mut self, lane: Lane) {
        self.free += 1;
        match lane {
            Lane::Still => {}
            Lane::Moving => self.moving -= 1,
            Lane::Ahead => self.ahead -= 1,
        }
    }
}

#[cfg(feature = "discord")]
struct TurnWaiter {
    /// A batch can be shared by several waits; cancellation names this wait
    /// alone, even if another for the same batch has since been registered.
    identity: Arc<()>,
    batch: Arc<AtomicU64>,
    moves: bool,
    ready: tokio::sync::oneshot::Sender<Turn>,
}

/// Removes a queued wait as soon as its future is cancelled.
#[cfg(feature = "discord")]
struct QueuedTurn {
    turns: Arc<Turns>,
    identity: Arc<()>,
}

#[cfg(feature = "discord")]
impl Drop for QueuedTurn {
    fn drop(&mut self) {
        self.turns
            .state()
            .waiting
            .retain(|wait| !Arc::ptr_eq(&wait.identity, &self.identity));
    }
}

/// A turn to download, with the lane it was given in, passed on to the
/// newest waiting that may have one when dropped.
/// An undelivered handoff can be disarmed without forgetting its Arc or
/// recursively returning the turn while its scheduler is locked.
#[cfg(feature = "discord")]
pub(crate) struct Turn(Option<(Arc<Turns>, Lane)>);

#[cfg(feature = "discord")]
impl Turns {
    pub(crate) fn new(turns: usize) -> Arc<Self> {
        Self::shared(turns, turns, turns)
    }

    /// `turns`, of which moving pictures and those fetched ahead hold at
    /// most `heavy` together, and the latter at most `ahead`.
    fn shared(turns: usize, heavy: usize, ahead: usize) -> Arc<Self> {
        Arc::new(Self {
            heavy,
            ahead,
            state: Mutex::new(TurnState {
                free: turns,
                moving: 0,
                ahead: 0,
                waiting: Vec::new(),
            }),
        })
    }

    fn state(&self) -> std::sync::MutexGuard<'_, TurnState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Gives the free turns to those waiting that may have one, the newest
    /// batch first, each in the order they came.
    fn hand_out(self: &Arc<Self>, state: &mut TurnState) {
        while state.free > 0 {
            let next = state
                .waiting
                .iter()
                .enumerate()
                .map(|(at, waiting)| {
                    let batch = waiting.batch.load(Ordering::Relaxed);
                    (at, batch, Lane::of(batch, waiting.moves))
                })
                .filter(|(_, _, lane)| state.may(*lane, self))
                .min_by_key(|(at, batch, _)| (std::cmp::Reverse(*batch), *at));
            let Some((at, _, lane)) = next else { return };
            let waiting = state.waiting.remove(at);
            state.give(lane);
            // Cancellation raced the handoff: disarm the undelivered copy,
            // releasing its Arc, and try the next wait without re-locking
            // the scheduler.
            if let Err(mut turn) = waiting.ready.send(Turn(Some((self.clone(), lane)))) {
                drop(turn.0.take());
                state.back(lane);
            }
        }
    }

    /// A wait may have moved to another batch, and so to another lane: a
    /// turn kept from the old one may be free for it.
    fn moved(self: &Arc<Self>) {
        self.hand_out(&mut self.state());
    }

    pub(crate) async fn take(self: &Arc<Self>, batch: &Arc<AtomicU64>) -> Option<Turn> {
        self.take_for(batch, false).await
    }

    /// [`Self::take`], for a picture that `moves` or a still.
    async fn take_for(self: &Arc<Self>, batch: &Arc<AtomicU64>, moves: bool) -> Option<Turn> {
        let (queued, waiting) = {
            let mut state = self.state();
            // Whoever waits already may not have one of those free.
            let lane = Lane::of(batch.load(Ordering::Relaxed), moves);
            if state.may(lane, self) {
                state.give(lane);
                return Some(Turn(Some((self.clone(), lane))));
            }
            let (ready, waiting) = tokio::sync::oneshot::channel();
            let identity = Arc::new(());
            state.waiting.push(TurnWaiter {
                identity: identity.clone(),
                batch: batch.clone(),
                moves,
                ready,
            });
            (
                QueuedTurn {
                    turns: self.clone(),
                    identity,
                },
                waiting,
            )
        };
        // Keep the registration across the await, including cancellation.
        // If a granted turn has not yet been read, dropping the receiver
        // returns it after this registration releases the state lock.
        let turn = waiting.await.ok();
        drop(queued);
        turn
    }
}

#[cfg(feature = "discord")]
impl Drop for Turn {
    fn drop(&mut self) {
        let Some((turns, lane)) = self.0.take() else {
            return;
        };
        let mut state = turns.state();
        state.back(lane);
        turns.hand_out(&mut state);
    }
}

/// When pictures may next be downloaded, shared by every download. Each
/// failure that may pass doubles the wait, from [`FIRST_WAIT`] to
/// [`LAST_WAIT`], and a download that works ends it, so a CDN in trouble
/// hears from BACKCORD rarely rather than once per picture.
#[cfg(feature = "discord")]
#[derive(Debug, Default)]
struct Backoff {
    wait: Duration,
    until: Option<Instant>,
    /// Counts the times the connection came back, which wakes those waiting.
    back: tokio::sync::watch::Sender<u64>,
}

#[cfg(feature = "discord")]
impl Backoff {
    /// When downloads may go again, if not yet at `now`.
    fn until(&self, now: Instant) -> Option<Instant> {
        self.until.filter(|until| *until > now)
    }

    /// A download begun at `started` failed at `now`, and may work later.
    /// One begun before the wait it would set, alongside the download that
    /// set it, leaves the wait as it is.
    fn failed(&mut self, started: Instant, now: Instant) {
        if self.until.is_some_and(|until| until > started) {
            return;
        }
        self.wait = (self.wait * 2).clamp(FIRST_WAIT, LAST_WAIT);
        // Spread, so BACKCORDs that failed together don't come back together.
        self.until = Some(now + self.wait.mul_f64(rand::random_range(0.5..1.0)));
    }

    fn succeeded(&mut self) {
        self.wait = Duration::ZERO;
        self.until = None;
    }

    /// The connection is back: what waits goes now.
    fn came_back(&mut self) {
        self.succeeded();
        self.back.send_modify(|times| *times += 1);
    }
}

/// Waits until `until`, or until the connection is back when that's sooner.
#[cfg(feature = "discord")]
async fn wait_out(until: Instant, back: &mut tokio::sync::watch::Receiver<u64>) {
    tokio::select! {
        () = tokio::time::sleep_until(until.into()) => {}
        _ = back.changed() => {}
    }
}

#[cfg(feature = "discord")]
impl Pictures {
    pub(crate) fn new() -> Self {
        Self {
            batches: 0,
            loads: PictureLoads::new(),
            prefetch: Arc::default(),
            prefetch_started: false,
            tasks: JoinSet::new(),
        }
    }

    /// Fills the disk cache using a fixed worker pool and a deduplicated URL
    /// queue, without decoding or retaining pictures. Its batch goes behind
    /// everything shown. A foreground request promotes the same active job
    /// rather than downloading that URL twice.
    pub(crate) fn prefetch(&mut self, discord: &Discord, urls: Vec<String>) {
        while self.tasks.try_join_next().is_some() {}
        self.prefetch.enqueue(&self.loads, urls);
        self.start_prefetch(discord);
    }

    /// Cancellation can leave a foreground emoji to warm in the background
    /// even before an explicit prefetch call arrives.
    fn start_prefetch(&mut self, discord: &Discord) {
        if !self.prefetch_started {
            self.prefetch_started = true;
            for _ in 0..PREFETCH_WORKERS {
                let (discord, loads, prefetch) =
                    (discord.clone(), self.loads.clone(), self.prefetch.clone());
                self.tasks.spawn(async move {
                    prefetch.run(&discord, &loads).await;
                });
            }
        }
    }

    /// Shows `urls`: those kept on disk at once, the rest as they download,
    /// a few at a time, the newest batch asked for first, each in the order
    /// given. One already on its way moves into this batch rather than going
    /// twice, so what a picker shows now goes ahead of what it asked for as it
    /// scrolled past. A picture whose download may work later is tried again,
    /// after a wait every download keeps to; one that fails for good is logged
    /// and left out, and its initial shows instead.
    pub(crate) fn fetch(
        &mut self,
        discord: &Discord,
        urls: Vec<String>,
        events: &UnboundedSender<Event>,
    ) {
        while self.tasks.try_join_next().is_some() {}
        // Those given up long enough ago go behind the ones asked for now.
        let again = self.loads.given_up(Some(Instant::now()));
        if !again.is_empty() {
            self.start(discord, again, events);
        }
        self.start(discord, urls, events);
    }

    /// The connection is back: downloads waiting out a failure go now, and
    /// the pictures given up are tried again.
    pub(crate) fn came_back(&mut self, discord: &Discord, events: &UnboundedSender<Event>) {
        locked(&self.loads.backoff).came_back();
        let again = self.loads.given_up(None);
        if !again.is_empty() {
            self.start(discord, again, events);
        }
    }

    /// Starts `urls` as the newest batch.
    fn start(&mut self, discord: &Discord, urls: Vec<String>, events: &UnboundedSender<Event>) {
        self.batches += 1;
        for url in urls {
            if url.contains("/emojis/") {
                self.start_prefetch(discord);
            }
            let Some((pending, registration)) =
                self.loads.register(url, self.batches, Some(events.clone()))
            else {
                continue;
            };
            let (discord, loads) = (discord.clone(), self.loads.clone());
            // The registration is captured before the task's first poll, so
            // even an immediate abort removes it from the pending map.
            self.tasks.spawn(async move {
                let _ = Abortable::new(loads.fetch(&discord, pending), registration).await;
            });
        }
    }

    /// Calls off foreground jobs for `urls`, including promoted prefetches.
    /// Emoji still warm the disk cache through the bounded background queue;
    /// an already cache-only job stays there, even on duplicate cancellation.
    /// A blocking decode finishes with its slots held but its result discarded.
    pub(crate) fn cancel(&mut self, urls: &[String]) {
        // A finished job keeps its place in the set until one is reaped, and
        // the next fetch may be long after a close: reap here, so what the
        // picker's burst ran keeps nothing once it has.
        while self.tasks.try_join_next().is_some() {}
        for url in urls {
            locked(&self.loads.gave_up).remove(url);
            let waiting = {
                let mut pending = locked(&self.loads.pending);
                if pending
                    .get(url)
                    .is_some_and(|waiting| waiting.events.is_some())
                {
                    pending.remove(url)
                } else {
                    None
                }
            };
            if let Some(waiting) = waiting {
                waiting.cancel.abort();
                if url.contains("/emojis/") {
                    // Release pending before enqueue: the queue takes its lock
                    // first. The old Pending can only remove its own identity,
                    // not a worker or foreground replacement for the same URL.
                    self.prefetch.enqueue(&self.loads, vec![url.clone()]);
                }
            }
        }
    }
}

#[cfg(feature = "discord")]
impl PictureLoads {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            turns: Turns::shared(PARALLEL_DOWNLOADS, HEAVY_DOWNLOADS, AHEAD_DOWNLOADS),
            buffers: Turns::new(PARALLEL_BUFFERS),
            decodes: Turns::new(PARALLEL_DECODES),
            backoff: Mutex::default(),
            pending: Arc::default(),
            failed: Mutex::default(),
            gave_up: Mutex::default(),
        })
    }

    /// Remembers that the picture at `url` failed for good. Once [`FAILED`]
    /// have, the others are forgotten: each is tried once more if asked for.
    fn failed_for_good(&self, url: String) {
        let mut failed = locked(&self.failed);
        if failed.len() >= FAILED {
            failed.clear();
        }
        failed.insert(url);
    }

    /// Takes the pictures given up: at `now`, those [`LAST_WAIT`] ago or
    /// longer, or without it, all of them.
    fn given_up(&self, now: Option<Instant>) -> Vec<String> {
        let mut gave_up = locked(&self.gave_up);
        gave_up
            .extract_if(|_, at| {
                now.is_none_or(|now| now.saturating_duration_since(*at) >= LAST_WAIT)
            })
            .map(|(url, _)| url)
            .collect()
    }

    /// Registers a single job or promotes the one already doing this URL.
    /// Its guard is made before spawning, not inside the spawned future.
    fn register(
        &self,
        url: String,
        batch: u64,
        events: Option<UnboundedSender<Event>>,
    ) -> Option<(Pending, AbortRegistration)> {
        let mut pending = locked(&self.pending);
        if let Some(waiting) = pending.get_mut(&url) {
            if events.is_some() {
                waiting.batch.store(batch, Ordering::Relaxed);
                waiting.events = events;
                drop(pending);
                self.turns.moved();
            }
            return None;
        }
        if locked(&self.failed).contains(&url) {
            return None;
        }
        let batch = Arc::new(AtomicU64::new(batch));
        let (cancel, registration) = AbortHandle::new_pair();
        pending.insert(
            url.clone(),
            Waiting {
                batch: batch.clone(),
                cancel,
                events,
            },
        );
        Some((
            Pending {
                url,
                batch,
                pending: self.pending.clone(),
            },
            registration,
        ))
    }

    /// Downloads `pending`'s picture from `url`, in its turn.
    async fn get(&self, discord: &Discord, pending: &Pending, url: &str) -> Result<Vec<u8>, bool> {
        let moves = moves(&pending.url);
        download(
            discord,
            url,
            moves,
            &self.turns,
            &pending.batch,
            &self.backoff,
        )
        .await
    }

    async fn fetch(&self, discord: &Discord, pending: Pending) {
        // Bound encoded data before reading the disk cache, and before
        // decoding what came, so the disk isn't read far ahead of the four
        // decoders. A picture the disk doesn't hold lets its turn go while it
        // downloads, which has turns of its own: downloads waiting out a
        // backoff held every turn, and kept the pictures the disk has from
        // showing until the network came back.
        let asked = std::time::Instant::now();
        let Some(reading) = self.buffers.take(&pending.batch).await else {
            return;
        };
        // One kept whole, from before it was asked for smaller, will do.
        let smaller = smaller(&pending.url);
        let mut kept = None;
        for url in smaller.iter().chain([&pending.url]) {
            kept = discord.kept_picture(url, most_bytes(url)).await;
            if kept.is_some() {
                break;
            }
        }
        let (data, buffer) = match kept {
            Some(kept) => {
                tracing::trace!(url = %logged(&pending.url), bytes = kept.len(), "read a Discord picture from cache");
                (kept, Some(reading))
            }
            None => {
                drop(reading);
                let url = smaller.as_ref().unwrap_or(&pending.url);
                let mut came = self.get(discord, &pending, url).await;
                if matches!(came, Err(true)) && smaller.is_some() {
                    came = self.get(discord, &pending, &pending.url).await;
                }
                // The shop's path has no such decoration: its preset, which
                // its wearers name, shows at the same address.
                if matches!(came, Err(true))
                    && let Some(preset) = backcord_discord::collectibles::preset(&pending.url)
                {
                    came = self.get(discord, &pending, &preset).await;
                }
                match came {
                    Ok(data) => {
                        if pending.events().is_some() {
                            tracing::debug!(
                                url = %logged(&pending.url),
                                bytes = data.len(),
                                ms = asked.elapsed().as_millis() as u64,
                                "downloaded a picture shown"
                            );
                        }
                        (data, None)
                    }
                    Err(for_good) => {
                        // Cache-only failures must not blacklist a picture
                        // before the foreground has ever tried to show it.
                        if pending.events().is_some() {
                            if for_good {
                                self.failed_for_good(pending.url.clone());
                            } else {
                                locked(&self.gave_up).insert(pending.url.clone(), Instant::now());
                            }
                        }
                        return;
                    }
                }
            }
        };
        if pending.events().is_none() {
            tracing::debug!(url = %logged(&pending.url), bytes = data.len(), "prefetched a picture");
            return;
        }
        let buffer = match buffer {
            Some(buffer) => buffer,
            None => match self.buffers.take(&pending.batch).await {
                Some(buffer) => buffer,
                None => return,
            },
        };
        let (width, height) = if pending.url.ends_with(chat::VIEW_PICTURE) {
            if pending.url.contains(".gif") || pending.url.contains("animated=true") {
                (VIEW_MOVING_SIZE, VIEW_MOVING_SIZE)
            } else {
                (VIEW_SIZE, VIEW_SIZE)
            }
        } else if pending.url.ends_with(chat::WALL_PICTURE) {
            (chat::WALL_PICTURE_SIZE, chat::WALL_PICTURE_SIZE)
        } else if pending.url.contains("/banners/") || pending.url.ends_with(crate::quests::ART) {
            BANNER_SIZE
        } else if pending.url.ends_with(chat::EFFECT_PICTURE) {
            EFFECT_SIZE
        } else if pending.url.ends_with(chat::PREVIEW_EFFECT_PICTURE) {
            PREVIEW_EFFECT_SIZE
        } else if is_frame_layer(&pending.url) {
            FRAME_SIZE
        } else if pending.url.contains("/collectibles-shop/bundle-") {
            BUNDLE_SIZE
        } else if pending.url.contains("/collectibles-shop/") {
            COLLECTIBLE_SIZE
        } else if pending.url.contains("/badge-icons/") {
            (BADGE_SIZE, BADGE_SIZE)
        } else {
            (PICTURE_SIZE, PICTURE_SIZE)
        };
        let Some(decoding) = self.decodes.take(&pending.batch).await else {
            return;
        };
        let address = pending.url.clone();
        let data_len = data.len();
        let decoded = tokio::task::spawn_blocking(move || {
            // Blocking work cannot be stopped by aborting the async task.
            // Keep both bounds in force until that work actually finishes.
            let (_buffer, _decoding) = (buffer, decoding);
            let decode = if backcord_discord::ready::is_asset_svg(&address) {
                chat::decode_svg
            } else {
                chat::decode_picture
            };
            decode(&data, width, height).map(|picture| read_kept(&address, picture))
        })
        .await;
        match decoded {
            Ok(Some(picture)) => pending.show(picture),
            _ => {
                tracing::info!(url = %logged(&pending.url), bytes = data_len, "could not decode a Discord picture");
                self.failed_for_good(pending.url.clone());
            }
        }
    }
}

#[cfg(feature = "discord")]
impl Prefetch {
    fn enqueue(&self, loads: &PictureLoads, urls: Vec<String>) {
        {
            // Queue before pending is the only nested lock order here and
            // in `next`; foreground jobs never need the queue lock.
            let mut queue = locked(&self.queue);
            let pending = locked(&loads.pending);
            let failed = locked(&loads.failed);
            for url in urls {
                if !pending.contains_key(&url) && !failed.contains(&url) {
                    // The queue and its membership set share the URL bytes.
                    let url: Arc<str> = url.into();
                    if queue.queued.insert(url.clone()) {
                        // View Icons' large pictures go ahead of the emoji
                        // warming in thousands, to be ready when clicked.
                        if url.ends_with(chat::VIEW_PICTURE) {
                            queue.urls.push_front(url);
                        } else {
                            queue.urls.push_back(url);
                        }
                    }
                }
            }
        }
        self.ready.notify_waiters();
    }

    fn next(&self, loads: &PictureLoads) -> Option<(Pending, AbortRegistration)> {
        let mut queue = locked(&self.queue);
        while let Some(url) = queue.urls.pop_front() {
            queue.queued.remove(&url);
            // Register while still holding the queue lock: overlapping
            // prefetch calls cannot slip this URL between the two maps.
            if let Some(job) = loads.register(url.to_string(), 0, None) {
                return Some(job);
            }
        }
        None
    }

    async fn run(&self, discord: &Discord, loads: &PictureLoads) {
        loop {
            // The queue stays as it is while Data Saver is on.
            crate::data_saver::off().await;
            let ready = self.ready.notified();
            tokio::pin!(ready);
            // Register the wake before checking the queue, so an enqueue
            // between that check and the await cannot strand work.
            ready.as_mut().enable();
            if let Some((pending, registration)) = self.next(loads) {
                // Asked here, off the window's thread: it used to look on
                // disk for every picture a server opened might want, and the
                // rest asked for ahead was read whole only to be let go of.
                let url = pending.url.clone();
                let kept = tokio::task::spawn_blocking(move || {
                    use backcord_discord::cache::picture_is_kept;
                    smaller(&url).is_some_and(|url| picture_is_kept(&url)) || picture_is_kept(&url)
                });
                if pending.ahead_done(kept.await.unwrap_or(false)) {
                    continue;
                }
                let _ = Abortable::new(loads.fetch(discord, pending), registration).await;
            } else {
                ready.await;
            }
        }
    }
}

/// A picture on its way, which [`PictureLoads::pending`] lists until it ends.
#[cfg(feature = "discord")]
struct Pending {
    url: String,
    /// Its own batch, so it ends its own wait rather than a later one for
    /// the same picture, asked for after this one was called off.
    batch: Arc<AtomicU64>,
    pending: Arc<Mutex<HashMap<String, Waiting>>>,
}

#[cfg(feature = "discord")]
impl Pending {
    /// Finishes a cache-only job atomically with checking for promotion.
    /// A foreground request arriving afterwards creates a new cache read;
    /// one arriving before this check uses the bytes already in hand.
    fn events(&self) -> Option<UnboundedSender<Event>> {
        let mut pending = locked(&self.pending);
        let waiting = pending.get(&self.url)?;
        if !Arc::ptr_eq(&waiting.batch, &self.batch) {
            return None;
        }
        let events = waiting.events.clone();
        if events.is_none() {
            pending.remove(&self.url);
        }
        events
    }

    /// Whether nothing is left to do for a picture asked for ahead: the disk
    /// has it (`kept`), and nobody asked to see it meanwhile.
    fn ahead_done(&self, kept: bool) -> bool {
        kept && self.events().is_none()
    }

    /// Cancellation and replacement may happen while a blocking decode runs.
    /// Keep the identity check and send under the same lock as cancellation.
    /// The job ends there too: one asked for again from then on is another,
    /// rather than joining this one, which has nothing more to show.
    fn show(&self, picture: chat::Picture) {
        let mut pending = locked(&self.pending);
        let events = pending
            .get(&self.url)
            .filter(|waiting| Arc::ptr_eq(&waiting.batch, &self.batch))
            .and_then(|waiting| waiting.events.clone());
        if let Some(events) = events {
            let _ = events.send(Event::Picture {
                url: self.url.clone(),
                picture: Arc::new(picture),
            });
            pending.remove(&self.url);
        }
    }
}

#[cfg(feature = "discord")]
impl Drop for Pending {
    fn drop(&mut self) {
        let mut pending = locked(&self.pending);
        if pending
            .get(&self.url)
            .is_some_and(|waiting| Arc::ptr_eq(&waiting.batch, &self.batch))
        {
            pending.remove(&self.url);
        }
    }
}

/// Whether the picture at `url` moves, and so is often large. Not an emoji:
/// those are small, and a picker shows a hundred at once.
#[cfg(feature = "discord")]
fn moves(url: &str) -> bool {
    !url.contains("/emojis/")
        && (url.contains("animated=true")
            || url.contains("passthrough=true")
            || url.contains(".gif")
            || url.ends_with("/animated")
            || url.contains("/collectibles-shop/bundle-fg-video/")
            || url.ends_with(chat::EFFECT_PICTURE)
            || url.ends_with(chat::PREVIEW_EFFECT_PICTURE))
}

/// Where Discord's CDN has the picture at `url` smaller, still lossless: a
/// bundle's art at twice [`BUNDLE_SIZE`], a third of the bytes. Only with
/// both `width` and `height`, which it stretches the picture to, so only
/// where its shape is known: every bundle's is 1024 by 512. Decorations and
/// nameplates are small as they are, and effects' and frames' shapes vary.
/// The picture goes by `url` everywhere but on the way and on the disk.
#[cfg(feature = "discord")]
fn smaller(url: &str) -> Option<String> {
    let (_, name) = url.split_once("/collectibles-shop/")?;
    let (kind, sku) = name.split_once('/')?;
    (matches!(kind, "bundle-fg-static" | "bundle-bg-static")
        && !sku.is_empty()
        && sku.bytes().all(|byte| byte.is_ascii_digit()))
    .then(|| {
        let (width, height) = BUNDLE_SIZE;
        format!("{url}?width={}&height={}", width * 2, height * 2)
    })
}

/// Waits out the shared backoff without holding a network turn. A request
/// may have queued before another download failed, so it must check again
/// after getting its turn, not just before joining the queue.
#[cfg(feature = "discord")]
async fn download_turn(
    moves: bool,
    turns: &Arc<Turns>,
    batch: &Arc<AtomicU64>,
    backoff: &Mutex<Backoff>,
) -> Option<Turn> {
    let mut back = locked(backoff).back.subscribe();
    loop {
        // Before reading the wait, so the connection coming back between
        // the two still ends it.
        back.mark_unchanged();
        let until = locked(backoff).until(Instant::now());
        if let Some(until) = until {
            wait_out(until, &mut back).await;
            continue;
        }
        let turn = turns.take_for(batch, moves).await?;
        back.mark_unchanged();
        let until = locked(backoff).until(Instant::now());
        if let Some(until) = until {
            drop(turn);
            wait_out(until, &mut back).await;
        } else {
            return Some(turn);
        }
    }
}

/// Downloads a picture in its turn, trying again after the wait every
/// download keeps to while it may work later. One Discord's server failed
/// at waits by itself, as the others may be fine. The turn is held only while
/// downloading. A failure says whether it was for good, as an answer that
/// there is no such picture is, rather than one that may work later or a
/// download called off.
#[cfg(feature = "discord")]
async fn download(
    discord: &Discord,
    url: &str,
    moves: bool,
    turns: &Arc<Turns>,
    batch: &Arc<AtomicU64>,
    backoff: &Mutex<Backoff>,
) -> Result<Vec<u8>, bool> {
    let mut tries = 0;
    let mut own = Backoff::default();
    let mut back = locked(backoff).back.subscribe();
    loop {
        if let Some(until) = own.until(Instant::now()) {
            wait_out(until, &mut back).await;
        }
        let turn = download_turn(moves, turns, batch, backoff)
            .await
            .ok_or(false)?;
        let started = Instant::now();
        let result = discord.download_now(url, most_bytes(url)).await;
        match result {
            Ok(data) => {
                locked(backoff).succeeded();
                return Ok(data);
            }
            Err(error) => {
                let retryable = backcord_discord::api::may_work_later(&error);
                if !backcord_discord::api::unanswered(&error) {
                    tries += 1;
                }
                if waits_alone(&error) {
                    own.failed(started, Instant::now());
                } else if retryable {
                    // Publish the wait before handing the turn to a queued
                    // request, including when this URL used its last try.
                    locked(backoff).failed(started, Instant::now());
                }
                if retryable && tries < PICTURE_TRIES {
                    tracing::debug!(%error, url = %logged(url), tries, "will download a Discord picture again");
                } else {
                    tracing::info!(%error, url = %logged(url), "could not download a Discord picture");
                    return Err(!retryable);
                }
            }
        }
        drop(turn);
    }
}

/// Whether a download's failure is about its own address: the server
/// answered that it failed, while it may send the other pictures.
#[cfg(feature = "discord")]
fn waits_alone(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<backcord_discord::api::Refused>()
        .is_some_and(|backcord_discord::api::Refused(status)| status.is_server_error())
}

#[cfg(all(test, feature = "discord"))]
mod tests {
    use backcord_discord::{
        marked::ServerMarks,
        ready::{Channel, Server},
    };

    use super::*;

    #[test]
    fn a_messages_gifts_are_each_carded_once_and_at_most_three() {
        let gift = |code: &str| format!("https://discord.gift/{code}");
        let (a, b, c, d) = (
            "AbCdEfGhIjKlMnOp",
            "BbCdEfGhIjKlMnOp",
            "CbCdEfGhIjKlMnOp",
            "DbCdEfGhIjKlMnOp",
        );
        assert_eq!(
            gift_codes(&format!("{} {} {}", gift(a), gift(b), gift(a))),
            [a, b]
        );
        assert!(gift_codes(&format!("`{}`", gift(a))).is_empty(), "code");
        let all = [a, b, c, d].map(gift).join(" ");
        assert_eq!(gift_codes(&all), [a, b, c]);
    }

    /// The second of two emoji of one name showed as the text ":pog~1:".
    #[test]
    fn a_previews_emoji_of_one_name_are_told_apart() {
        let emoji = ["5", "7", "9"].map(|id| ("pog".to_owned(), id.to_owned(), false));
        let shown = preview_emoji(&emoji, "hi :pog::pog~1:");
        let shown: Vec<(&str, &str)> = shown
            .iter()
            .map(|emoji| (emoji.text.as_str(), emoji.id.as_str()))
            .collect();
        assert_eq!(shown, [(":pog:", "5"), (":pog~1:", "7")]);
    }

    #[test]
    fn a_statuss_animated_emoji_is_asked_for_moving() {
        let (moving, words) = status_parts("<a:party:6> back soon");
        assert_eq!(words, "back soon");
        assert_eq!(moving, custom_emoji_picture("6", true));
        assert!(moving.unwrap().contains("animated=true"));
        assert_eq!(status_parts("<:calm:5>").0, emoji_picture("5"));
        assert_ne!(emoji_picture("6"), custom_emoji_picture("6", true));
    }

    #[test]
    fn a_frames_layers_decode_larger_than_a_decorations_still() {
        let cdn = "https://cdn.discordapp.com/media/v1/collectibles-shop";
        assert!(is_frame_layer(&format!("{cdn}/9/a/static")));
        assert!(!is_frame_layer(&format!("{cdn}/9/static")));
        assert!(!is_frame_layer(
            "https://cdn.discordapp.com/banners/1/a.png"
        ));
    }

    #[tokio::test]
    async fn cancelled_turn_waits_are_removed_independently_in_the_same_batch() {
        let turns = Turns::new(1);
        let batch = Arc::new(AtomicU64::new(1));
        let held = turns.take(&batch).await.unwrap();
        let mut first = Box::pin(turns.take(&batch));
        let mut second = Box::pin(turns.take(&batch));
        assert!(futures_util::poll!(&mut first).is_pending());
        assert!(futures_util::poll!(&mut second).is_pending());
        assert_eq!(turns.state().waiting.len(), 2);

        drop(first);
        assert_eq!(
            turns.state().waiting.len(),
            1,
            "cancellation removes its wait now"
        );
        let mut replacement = Box::pin(turns.take(&batch));
        assert!(futures_util::poll!(&mut replacement).is_pending());
        drop(second);
        assert_eq!(
            turns.state().waiting.len(),
            1,
            "the new wait has its own identity"
        );

        drop(held);
        drop(replacement.await.unwrap());
        assert!(turns.state().waiting.is_empty());
        assert_eq!(turns.state().free, 1);
        assert_eq!(Arc::strong_count(&turns), 1);
    }

    #[tokio::test]
    async fn cancelling_an_unread_granted_turn_returns_it() {
        let turns = Turns::new(1);
        let batch = Arc::new(AtomicU64::new(1));
        let held = turns.take(&batch).await.unwrap();
        let mut waiting = Box::pin(turns.take(&batch));
        assert!(futures_util::poll!(&mut waiting).is_pending());
        drop(held);
        assert!(
            turns.state().waiting.is_empty(),
            "the receiver now owns the turn"
        );
        assert_eq!(turns.state().free, 0);

        drop(waiting);
        assert_eq!(turns.state().free, 1);
        drop(turns.take(&batch).await.unwrap());
        assert_eq!(Arc::strong_count(&turns), 1);
    }

    #[tokio::test]
    async fn failed_turn_handoffs_do_not_leak_the_scheduler() {
        let turns = Turns::new(1);
        let batch = Arc::new(AtomicU64::new(1));
        let held = turns.take(&batch).await.unwrap();
        // Model cancellation racing a handoff, after the sender was chosen
        // but before it can deliver. Normal cancellations remove themselves.
        for _ in 0..256 {
            let (ready, receiver) = tokio::sync::oneshot::channel();
            drop(receiver);
            turns.state().waiting.push(TurnWaiter {
                identity: Arc::new(()),
                batch: batch.clone(),
                moves: false,
                ready,
            });
        }
        let mut live = Box::pin(turns.take(&batch));
        assert!(futures_util::poll!(&mut live).is_pending());
        drop(held);
        drop(live.await.unwrap());
        assert!(turns.state().waiting.is_empty());
        assert_eq!(turns.state().free, 1);
        assert_eq!(Arc::strong_count(&turns), 1, "no forgotten handoff Arcs");
        let weak = Arc::downgrade(&turns);
        drop(turns);
        assert!(weak.upgrade().is_none(), "the scheduler can be destroyed");
    }

    #[tokio::test]
    async fn queued_downloads_recheck_backoff_without_holding_a_turn_asleep() {
        let turns = Turns::new(1);
        let batch = Arc::new(AtomicU64::new(1));
        let backoff = Mutex::new(Backoff::default());
        let held = turns.take(&batch).await.unwrap();
        let mut downloading = Box::pin(download_turn(false, &turns, &batch, &backoff));
        assert!(futures_util::poll!(&mut downloading).is_pending());
        assert_eq!(turns.state().waiting.len(), 1);

        // A sibling fails after this request already passed its first check.
        locked(&backoff).until = Some(Instant::now() + Duration::from_secs(3600));
        drop(held);
        assert!(futures_util::poll!(&mut downloading).is_pending());
        assert!(turns.state().waiting.is_empty());
        assert_eq!(
            turns.state().free,
            1,
            "sleeping must release the network slot"
        );
        drop(turns.take(&batch).await.unwrap());
        drop(downloading);
        assert_eq!(Arc::strong_count(&turns), 1);
    }

    /// Large moving pictures and those fetched ahead held every turn, and
    /// the stills on screen waited until one ended.
    #[tokio::test]
    async fn stills_shown_never_wait_behind_moving_pictures_or_those_ahead() {
        let turns = Turns::shared(4, 2, 1);
        let batch = |batch| Arc::new(AtomicU64::new(batch));
        let (ahead, shown) = (batch(0), batch(1));
        let first = turns.take_for(&ahead, false).await.unwrap();
        let mut second = Box::pin(turns.take_for(&ahead, false));
        assert!(futures_util::poll!(&mut second).is_pending(), "one ahead");
        let moving = turns.take_for(&shown, true).await.unwrap();
        let mut waiting = Box::pin(turns.take_for(&shown, true));
        assert!(futures_util::poll!(&mut waiting).is_pending(), "two heavy");
        // Both others are for stills, whoever waits.
        let still = turns.take_for(&shown, false).await.unwrap();
        let other = turns.take_for(&shown, false).await.unwrap();
        assert_eq!(turns.state().free, 0);
        drop((still, other));
        assert_eq!(turns.state().free, 2, "and stay theirs");
        // The one shown goes before the one ahead, though that came first.
        drop(first);
        let waited = waiting.await.unwrap();
        assert!(futures_util::poll!(&mut second).is_pending());
        drop((moving, waited));
        drop(second.await.unwrap());
        let state = turns.state();
        assert_eq!((state.free, state.moving, state.ahead), (4, 0, 0));
    }

    /// A still fetched ahead that comes into view while it waits takes a
    /// turn free for it at once, not as another ends.
    #[tokio::test]
    async fn a_still_ahead_that_shows_takes_a_turn_at_once() {
        let loads = PictureLoads::new();
        let mut held = Vec::new();
        for _ in 0..AHEAD_DOWNLOADS {
            held.push(loads.turns.take(&Arc::default()).await.unwrap());
        }
        let (pending, _registration) = loads.register("picture".into(), 0, None).unwrap();
        let mut waiting = Box::pin(loads.turns.take(&pending.batch));
        assert!(futures_util::poll!(&mut waiting).is_pending());
        let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
        assert!(loads.register("picture".into(), 1, Some(events)).is_none());
        assert!(futures_util::poll!(&mut waiting).is_ready());
    }

    #[test]
    fn only_a_bundles_art_is_asked_for_smaller() {
        let cdn = "https://cdn.discordapp.com/media/v1/collectibles-shop";
        assert_eq!(
            smaller(&format!("{cdn}/bundle-fg-static/12")),
            Some(format!("{cdn}/bundle-fg-static/12?width=512&height=256"))
        );
        for plain in ["12/static", "12/34/static", "bundle-fg-video/ab", "ab12"] {
            assert_eq!(smaller(&format!("{cdn}/{plain}")), None, "{plain}");
        }
        assert!(moves(&format!("{cdn}/bundle-fg-video/ab")));
        assert!(moves(&format!("{cdn}/12/animated")));
        assert!(!moves(&format!("{cdn}/12/static")));
        assert!(!moves(
            "https://cdn.discordapp.com/emojis/1.webp?size=48&animated=true"
        ));
    }

    /// Downloads waiting out a failure go as soon as the connection is back,
    /// rather than up to five minutes later.
    #[tokio::test]
    async fn the_connection_coming_back_ends_the_wait() {
        let turns = Turns::new(1);
        let batch = Arc::new(AtomicU64::new(1));
        let backoff = Mutex::new(Backoff::default());
        locked(&backoff).until = Some(Instant::now() + Duration::from_secs(3600));
        let mut downloading = Box::pin(download_turn(false, &turns, &batch, &backoff));
        assert!(futures_util::poll!(&mut downloading).is_pending());
        locked(&backoff).came_back();
        let turn = tokio::time::timeout(Duration::from_secs(10), downloading)
            .await
            .expect("it goes at once");
        assert!(turn.is_some());
    }

    /// Their addresses added up for as long as BACKCORD ran.
    #[test]
    fn pictures_failed_for_good_are_remembered_up_to_a_number() {
        let loads = PictureLoads::new();
        for picture in 0..=FAILED * 2 {
            loads.failed_for_good(picture.to_string());
            assert!(locked(&loads.failed).len() <= FAILED);
        }
        let last = (FAILED * 2).to_string();
        assert!(loads.register(last, 1, None).is_none(), "not tried again");
        assert!(loads.register("0".into(), 1, None).is_some(), "once more");
    }

    #[test]
    fn pictures_given_up_go_again() {
        let loads = PictureLoads::new();
        let now = Instant::now();
        locked(&loads.gave_up).insert("early".into(), now);
        locked(&loads.gave_up).insert("late".into(), now + LAST_WAIT);
        assert!(loads.given_up(Some(now)).is_empty(), "too soon");
        assert_eq!(loads.given_up(Some(now + LAST_WAIT)), ["early"]);
        assert_eq!(loads.given_up(None), ["late"], "the connection is back");
        assert!(loads.given_up(None).is_empty());
    }

    /// A server's failure is its own address's; being told to slow down, or
    /// no answer, is everyone's.
    #[test]
    fn a_servers_failure_holds_up_only_its_own_picture() {
        use backcord_discord::api::Refused;
        let refused = |status: u16| anyhow::Error::from(Refused(status.try_into().unwrap()));
        assert!(waits_alone(&refused(500)) && waits_alone(&refused(503)));
        assert!(!waits_alone(&refused(429)) && !waits_alone(&refused(404)));
        assert!(!waits_alone(&anyhow::Error::from(
            backcord_discord::api::Stalled
        )));
    }

    #[test]
    fn dropping_an_unpolled_picture_job_removes_its_registration() {
        let loads = PictureLoads::new();
        let (pending, registration) = loads.register("picture".into(), 1, None).unwrap();
        let job = Abortable::new(
            async move {
                let _pending = pending;
                std::future::pending::<()>().await;
            },
            registration,
        );
        assert_eq!(locked(&loads.pending).len(), 1);
        drop(job);
        assert!(locked(&loads.pending).is_empty());
    }

    #[tokio::test]
    async fn cancelling_before_first_poll_does_not_remove_a_replacement_picture() {
        let mut pictures = Pictures::new();
        let url = "picture".to_owned();
        let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
        let (pending, registration) = pictures
            .loads
            .register(url.clone(), 1, Some(events.clone()))
            .unwrap();
        let old = Abortable::new(
            async move {
                let _pending = pending;
                panic!("a job cancelled before its first poll must not run");
            },
            registration,
        );
        pictures.cancel(std::slice::from_ref(&url));
        assert!(locked(&pictures.prefetch.queue).urls.is_empty());
        let (replacement, _registration) = pictures
            .loads
            .register(url.clone(), 2, Some(events))
            .unwrap();
        assert!(old.await.is_err());
        assert!(Arc::ptr_eq(
            &locked(&pictures.loads.pending)[&url].batch,
            &replacement.batch,
        ));
        drop(replacement);
        assert!(locked(&pictures.loads.pending).is_empty());
    }

    #[test]
    fn prefetch_deduplicates_queued_active_and_foreground_urls() {
        let loads = PictureLoads::new();
        let prefetch = Prefetch::default();
        let urls: Vec<_> = (0..1000).map(|n| format!("picture-{n}")).collect();
        prefetch.enqueue(&loads, urls.clone());
        prefetch.enqueue(&loads, urls.clone());
        assert_eq!(locked(&prefetch.queue).urls.len(), urls.len());
        assert!(
            locked(&loads.pending).is_empty(),
            "queued URLs are not tasks"
        );

        let mut active = Vec::new();
        for _ in 0..PREFETCH_WORKERS {
            active.push(prefetch.next(&loads).unwrap());
        }
        prefetch.enqueue(&loads, urls.clone());
        assert_eq!(locked(&loads.pending).len(), PREFETCH_WORKERS);
        assert_eq!(
            locked(&prefetch.queue).urls.len(),
            urls.len() - PREFETCH_WORKERS
        );
        assert!(
            active
                .iter()
                .all(|(job, _)| job.batch.load(Ordering::Relaxed) == 0)
        );

        let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
        // Foreground work takes over a queued URL before any worker gets it.
        let (foreground, _registration) = loads
            .register(urls[PREFETCH_WORKERS].clone(), 1, Some(events))
            .unwrap();
        let (next, _registration) = prefetch.next(&loads).unwrap();
        assert_eq!(next.url, urls[PREFETCH_WORKERS + 1]);
        assert_eq!(foreground.batch.load(Ordering::Relaxed), 1);
        drop((active, foreground, next));
        assert!(locked(&loads.pending).is_empty());
    }

    #[test]
    fn foreground_promotes_active_prefetch_without_a_second_job() {
        let loads = PictureLoads::new();
        let prefetch = Prefetch::default();
        let url = "picture".to_owned();
        prefetch.enqueue(&loads, vec![url.clone()]);
        let (active, _registration) = prefetch.next(&loads).unwrap();
        let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
        assert!(
            loads
                .register(url.clone(), 7, Some(events.clone()))
                .is_none()
        );
        assert_eq!(active.batch.load(Ordering::Relaxed), 7);
        assert_eq!(locked(&loads.pending).len(), 1);
        assert!(active.events().unwrap().same_channel(&events));

        // More background work must not demote or duplicate this job.
        prefetch.enqueue(&loads, vec![url.clone(), url.clone()]);
        assert!(prefetch.next(&loads).is_none());
        assert!(loads.register(url, 0, None).is_none());
        assert_eq!(active.batch.load(Ordering::Relaxed), 7);
        drop(active);
        assert!(locked(&loads.pending).is_empty());
    }

    #[test]
    fn a_picture_kept_on_disk_is_only_read_for_someone_to_see() {
        let loads = PictureLoads::new();
        let prefetch = Prefetch::default();
        let url = "picture".to_owned();
        prefetch.enqueue(&loads, vec![url.clone()]);
        let (ahead, _registration) = prefetch.next(&loads).unwrap();
        assert!(!ahead.ahead_done(false), "one the disk lacks downloads");
        assert_eq!(locked(&loads.pending).len(), 1);
        assert!(ahead.ahead_done(true), "one it has isn't read");
        assert!(locked(&loads.pending).is_empty());
        drop(ahead);

        // Asked for as the disk was looked at: it's read, and shows.
        prefetch.enqueue(&loads, vec![url.clone()]);
        let (ahead, _registration) = prefetch.next(&loads).unwrap();
        let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
        assert!(loads.register(url, 1, Some(events)).is_none());
        assert!(!ahead.ahead_done(true));
        assert_eq!(locked(&loads.pending).len(), 1);
    }

    #[tokio::test]
    async fn cancelled_promoted_prefetch_requeues_and_can_be_promoted_again() {
        let mut pictures = Pictures::new();
        let url = "https://cdn.discordapp.com/emojis/5.png?size=64".to_owned();
        pictures
            .prefetch
            .enqueue(&pictures.loads, vec![url.clone()]);
        let (obsolete, registration) = pictures.prefetch.next(&pictures.loads).unwrap();
        let (events, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        assert!(
            pictures
                .loads
                .register(url.clone(), 7, Some(events.clone()))
                .is_none()
        );
        assert_eq!(obsolete.batch.load(Ordering::Relaxed), 7);

        pictures.cancel(&[url.clone(), url.clone()]);
        assert!(locked(&pictures.loads.pending).is_empty());
        assert_eq!(locked(&pictures.prefetch.queue).urls.len(), 1);
        assert_eq!(locked(&pictures.prefetch.queue).queued.len(), 1);
        let (warming, _registration) = pictures.prefetch.next(&pictures.loads).unwrap();
        assert_eq!(warming.batch.load(Ordering::Relaxed), 0);
        let warming_cancel = locked(&pictures.loads.pending)[&url].cancel.clone();

        // A repeated cancellation or prefetch intent cannot abort or duplicate
        // the cache-only replacement, even if a worker already picked it up.
        pictures.cancel(&[url.clone(), url.clone()]);
        pictures
            .prefetch
            .enqueue(&pictures.loads, vec![url.clone(), url.clone()]);
        assert!(!warming_cancel.is_aborted());
        assert!(pictures.prefetch.next(&pictures.loads).is_none());
        assert_eq!(locked(&pictures.loads.pending).len(), 1);
        assert!(
            pictures
                .loads
                .register(url.clone(), 8, Some(events.clone()))
                .is_none()
        );
        assert_eq!(warming.batch.load(Ordering::Relaxed), 8);
        assert!(warming.events().unwrap().same_channel(&events));

        // An old decoder or guard finishing after the new promotion must not
        // send an obsolete result or remove the replacement's registration.
        obsolete.show(chat::Picture::default());
        assert!(receiver.try_recv().is_err());
        assert!(obsolete.events().is_none());
        let old = Abortable::new(
            async move {
                let _pending = obsolete;
                panic!("the cancelled job must not run");
            },
            registration,
        );
        assert!(old.await.is_err());
        assert!(Arc::ptr_eq(
            &locked(&pictures.loads.pending)[&url].batch,
            &warming.batch,
        ));
        assert_eq!(locked(&pictures.loads.pending).len(), 1);
        warming.show(chat::Picture::default());
        assert!(
            matches!(receiver.try_recv(), Ok(Event::Picture { url: shown, .. }) if shown == url)
        );
        drop(warming);
        assert!(locked(&pictures.loads.pending).is_empty());
    }

    #[test]
    fn cancelled_foreground_requeues_prefetch_skipped_while_it_owned_the_url() {
        let mut pictures = Pictures::new();
        let url = "https://cdn.discordapp.com/emojis/6.png?size=64".to_owned();
        pictures
            .prefetch
            .enqueue(&pictures.loads, vec![url.clone()]);
        let (events, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let (obsolete, _registration) = pictures
            .loads
            .register(url.clone(), 1, Some(events))
            .unwrap();
        assert!(pictures.prefetch.next(&pictures.loads).is_none());
        assert!(locked(&pictures.prefetch.queue).urls.is_empty());
        assert!(locked(&pictures.prefetch.queue).queued.is_empty());
        pictures
            .prefetch
            .enqueue(&pictures.loads, vec![url.clone(), url.clone()]);
        assert!(locked(&pictures.prefetch.queue).urls.is_empty());

        pictures.cancel(&[url.clone(), url.clone()]);
        assert!(locked(&pictures.loads.pending).is_empty());
        assert_eq!(locked(&pictures.prefetch.queue).urls.len(), 1);
        let (warming, _registration) = pictures.prefetch.next(&pictures.loads).unwrap();
        assert_eq!(warming.batch.load(Ordering::Relaxed), 0);
        assert_eq!(locked(&pictures.loads.pending).len(), 1);
        obsolete.show(chat::Picture::default());
        assert!(receiver.try_recv().is_err());
        drop(obsolete);
        assert!(Arc::ptr_eq(
            &locked(&pictures.loads.pending)[&url].batch,
            &warming.batch,
        ));

        let warming_cancel = locked(&pictures.loads.pending)[&url].cancel.clone();
        pictures.cancel(&[url.clone(), url.clone()]);
        pictures
            .prefetch
            .enqueue(&pictures.loads, vec![url.clone(), url]);
        assert!(!warming_cancel.is_aborted());
        assert!(pictures.prefetch.next(&pictures.loads).is_none());
        assert_eq!(locked(&pictures.loads.pending).len(), 1);
        // A worker can finish cache-only: there is no foreground sender to
        // decode for, and completion removes this job rather than its intent
        // being silently lost when the queue first met the foreground job.
        warming.show(chat::Picture::default());
        assert!(receiver.try_recv().is_err());
        assert!(warming.events().is_none());
        drop(warming);
        assert!(locked(&pictures.loads.pending).is_empty());
        assert!(locked(&pictures.prefetch.queue).urls.is_empty());
    }

    #[test]
    fn foreground_arriving_as_prefetch_finishes_gets_a_new_cache_read() {
        let loads = PictureLoads::new();
        let url = "picture".to_owned();
        let (finished, _registration) = loads.register(url.clone(), 0, None).unwrap();
        assert!(finished.events().is_none());
        assert!(locked(&loads.pending).is_empty());

        let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
        let (foreground, _registration) = loads.register(url.clone(), 1, Some(events)).unwrap();
        drop(finished);
        assert!(Arc::ptr_eq(
            &locked(&loads.pending)[&url].batch,
            &foreground.batch
        ));
        assert!(
            foreground.events().is_some(),
            "foreground was not lost at completion"
        );
        drop(foreground);
        assert!(locked(&loads.pending).is_empty());
    }

    /// A picture let go of and asked for again just as it was shown joined
    /// the job already over, and never came.
    #[test]
    fn a_picture_asked_for_again_as_it_shows_gets_a_job_of_its_own() {
        let loads = PictureLoads::new();
        let url = "picture".to_owned();
        let (events, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let (shown, _registration) = loads
            .register(url.clone(), 1, Some(events.clone()))
            .unwrap();
        shown.show(chat::Picture::default());
        assert!(receiver.try_recv().is_ok());
        let again = loads.register(url, 2, Some(events));
        assert!(again.is_some(), "not lost with the one that ended");
        drop(shown);
        let (again, _registration) = again.unwrap();
        again.show(chat::Picture::default());
        assert!(receiver.try_recv().is_ok());
    }

    #[tokio::test]
    async fn encoded_buffer_budget_is_separate_from_download_and_decode_slots() {
        assert_eq!(PREFETCH_WORKERS, 8);
        assert_eq!(PARALLEL_BUFFERS, 12);
        let loads = PictureLoads::new();
        let batch = Arc::new(AtomicU64::new(1));
        let mut buffers = Vec::new();
        for _ in 0..PARALLEL_BUFFERS {
            buffers.push(loads.buffers.take(&batch).await.unwrap());
        }
        let mut queued = Box::pin(loads.buffers.take(&batch));
        assert!(futures_util::poll!(&mut queued).is_pending());
        assert_eq!(loads.turns.state().free, PARALLEL_DOWNLOADS);
        assert_eq!(loads.decodes.state().free, PARALLEL_DECODES);
        drop(buffers.pop());
        drop(queued.await.unwrap());
        drop(buffers);
        assert_eq!(loads.buffers.state().free, PARALLEL_BUFFERS);
    }

    #[tokio::test]
    async fn download_turns_go_to_the_newest_batch_in_its_order() {
        let turns = Turns::new(1);
        let held = turns
            .take(&Arc::new(AtomicU64::new(0)))
            .await
            .expect("one is free");
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut waits = Vec::new();
        // Two batches: the first of two pictures, the second of three.
        for (n, batch) in [(0, 1), (1, 1), (2, 2), (3, 2), (4, 2)] {
            let (taking, order) = (turns.clone(), order.clone());
            waits.push(tokio::spawn(async move {
                let turn = taking.take(&Arc::new(AtomicU64::new(batch))).await;
                order.lock().unwrap().push(n);
                drop(turn);
            }));
            while turns.state().waiting.len() <= n {
                tokio::task::yield_now().await;
            }
        }
        // One of the newer batch gives up waiting, as a download cancelled does.
        waits[3].abort();
        let _ = (&mut waits[3]).await;
        drop(held);
        for (n, wait) in waits.into_iter().enumerate() {
            if n != 3 {
                wait.await.unwrap();
            }
        }
        assert_eq!(
            *order.lock().unwrap(),
            [2, 4, 0, 1],
            "the newer batch first, each in its order, past the one gone"
        );
        assert_eq!(turns.state().free, 1, "the turn is back");
    }

    #[tokio::test]
    async fn a_wait_moved_to_a_newer_batch_goes_with_it() {
        let turns = Turns::new(1);
        let held = turns
            .take(&Arc::new(AtomicU64::new(0)))
            .await
            .expect("one is free");
        let order = Arc::new(Mutex::new(Vec::new()));
        let batches: Vec<_> = [1, 2, 2]
            .into_iter()
            .map(|batch| Arc::new(AtomicU64::new(batch)))
            .collect();
        let mut waits = Vec::new();
        for (n, batch) in batches.iter().enumerate() {
            let (taking, order, batch) = (turns.clone(), order.clone(), batch.clone());
            waits.push(tokio::spawn(async move {
                let turn = taking.take(&batch).await;
                order.lock().unwrap().push(n);
                drop(turn);
            }));
            while turns.state().waiting.len() <= n {
                tokio::task::yield_now().await;
            }
        }
        // The first, asked for again in a third batch, as a picker that
        // scrolled back to it asks.
        batches[0].store(3, Ordering::Relaxed);
        drop(held);
        for wait in waits {
            wait.await.unwrap();
        }
        assert_eq!(*order.lock().unwrap(), [0, 1, 2]);
    }

    /// `server` with the marks `marks` names for its channels by id, and
    /// the defaults for the rest.
    fn marked(server: Server, marks: &[(&str, ChannelMarks)]) -> MarkedServer {
        MarkedServer::marked(server, ServerMarks::default(), |channel| {
            marks
                .iter()
                .find(|(id, _)| *id == channel.id)
                .map_or_else(ChannelMarks::default, |(_, marks)| *marks)
        })
    }

    /// `server` with `threads` and their marks.
    fn with_threads(mut server: Server, threads: Vec<(Channel, ChannelMarks)>) -> MarkedServer {
        let marks: Vec<(String, ChannelMarks)> = threads
            .iter()
            .map(|(thread, marks)| (thread.id.clone(), *marks))
            .collect();
        server.threads = threads.into_iter().map(|(thread, _)| thread).collect();
        let marks: Vec<(&str, ChannelMarks)> = marks
            .iter()
            .map(|(id, marks)| (id.as_str(), *marks))
            .collect();
        marked(server, &marks)
    }

    #[test]
    fn picture_downloads_back_off_together() {
        let now = Instant::now();
        let mut backoff = Backoff::default();
        assert_eq!(backoff.until(now), None);
        backoff.failed(now, now);
        let first = backoff.until(now).expect("a wait");
        assert!(first >= now + FIRST_WAIT / 2 && first <= now + FIRST_WAIT);
        // Downloads begun alongside the one that failed leave its wait.
        backoff.failed(now, now + Duration::from_secs(1));
        assert_eq!(backoff.until(now), Some(first));
        // One that fails after the wait doubles it, up to the last.
        backoff.failed(first, first);
        assert_eq!(backoff.wait, FIRST_WAIT * 2);
        for _ in 0..10 {
            let until = backoff.until.unwrap();
            backoff.failed(until, until);
        }
        assert_eq!(backoff.wait, LAST_WAIT);
        backoff.succeeded();
        assert_eq!(backoff.until(now), None);
        assert_eq!(backoff.wait, Duration::ZERO);
    }

    #[test]
    fn lists_channels_by_category() {
        let channel = |id: &str, parent: Option<&str>, position| Channel {
            id: id.into(),
            name: id.into(),
            parent: parent.map(Into::into),
            position,
            ..Default::default()
        };
        let server = Server {
            id: "10".into(),
            text_channels: vec![
                channel("21", None, 5),
                channel("22", Some("2"), 0),
                channel("23", Some("1"), 0),
            ],
            voice_channels: vec![channel("31", Some("1"), 0), channel("32", None, 0)],
            categories: [("1", "Talk", 1), ("2", "Games", 2)]
                .map(|(id, name, position)| {
                    let category = backcord_discord::ready::Category {
                        name: name.into(),
                        position,
                        ..Default::default()
                    };
                    (id.to_owned(), category)
                })
                .into_iter()
                .collect::<std::collections::HashMap<_, _>>()
                .into(),
            ..Default::default()
        };
        let snapshot = Snapshot {
            servers: vec![MarkedServer::from(server)],
            ..Default::default()
        };
        let (rooms, _) = index(&snapshot, false);
        let listed: Vec<_> = rooms
            .iter()
            .map(|room| (room.name.as_str(), room.category.as_str()))
            .collect();
        assert_eq!(
            listed,
            [
                ("21", ""),
                ("32", ""),
                ("23", "Talk"),
                ("31", "Talk"),
                ("22", "Games")
            ]
        );
    }

    #[test]
    fn lists_threads_under_their_channel() {
        let thread = |id: &str, parent: &str, joined, archived, access| {
            let thread = Channel {
                id: id.into(),
                name: format!("thread {id}"),
                parent: Some(parent.into()),
                thread: Some(Box::new(backcord_discord::ready::Thread {
                    joined,
                    archived,
                    ..Default::default()
                })),
                ..Default::default()
            };
            let marks = ChannelMarks {
                access,
                unread: true,
                ..Default::default()
            };
            (thread, marks)
        };
        let channel = |id: &str| Channel {
            id: id.into(),
            name: id.into(),
            parent: Some("1".into()),
            ..Default::default()
        };
        let server = Server {
            id: "10".into(),
            text_channels: vec![channel("21"), channel("22")],
            categories: Arc::new(
                [(
                    "1".to_owned(),
                    backcord_discord::ready::Category {
                        name: "Talk".into(),
                        ..Default::default()
                    },
                )]
                .into(),
            ),
            ..Default::default()
        };
        let server = with_threads(
            server,
            vec![
                thread("44", "21", true, false, Access::Join),
                // Archived, not joined, or hidden, it doesn't list.
                thread("43", "21", true, true, Access::Join),
                thread("42", "22", false, false, Access::Join),
                thread("41", "22", true, false, Access::Hidden),
                thread("40", "22", true, false, Access::Locked),
            ],
        );
        let first = Snapshot {
            servers: vec![server],
            ..Default::default()
        };
        let listed = |rooms: &[Arc<ChatRoom>]| -> Vec<(String, Option<String>, bool)> {
            rooms
                .iter()
                .map(|room| (room.name.clone(), room.parent.clone(), room.read_only))
                .collect()
        };
        let parent = |id: &str| Some(room_id("10", id));
        let (rooms, servers) = index(&first, false);
        assert_eq!(
            listed(&rooms),
            [
                ("21".into(), None, false),
                ("thread 44".into(), parent("21"), false),
                ("22".into(), None, false),
                ("thread 40".into(), parent("22"), true),
            ]
        );
        assert_eq!(rooms[1].category, "Talk");
        assert!(rooms[1].unread > 0);
        assert_eq!(servers[0].channels.len(), 4);
        // The thread on screen lists while it shows, joined or not.
        let viewing = Snapshot {
            viewing: vec!["42".into()],
            ..first.clone()
        };
        let mut kept = Index::default();
        let (mut rooms, mut servers) = (Vec::new(), Vec::new());
        kept.update_into(&first, false, &mut rooms, &mut servers);
        kept.update_into(&viewing, false, &mut rooms, &mut servers);
        assert_eq!(rooms[3].name, "thread 42");
        // A channel's second thread is in it too, not in its first.
        assert_eq!(
            (rooms[4].name.as_str(), rooms[4].parent.clone()),
            ("thread 40", parent("22"))
        );
        assert!((rooms, servers) == index(&viewing, false));
    }

    #[test]
    fn a_quiet_thread_lists_only_while_unread_mentioned_or_on_screen() {
        let thread = |id: &str, unread, muted, mentions| {
            let thread = Channel {
                id: id.into(),
                name: format!("thread {id}"),
                parent: Some("21".into()),
                thread: Some(Box::new(backcord_discord::ready::Thread {
                    joined: true,
                    ..Default::default()
                })),
                ..Default::default()
            };
            let marks = ChannelMarks {
                unread,
                muted,
                mentions,
                quiet: id != "45",
                ..Default::default()
            };
            (thread, marks)
        };
        let server = Server {
            id: "10".into(),
            text_channels: vec![Channel {
                id: "21".into(),
                name: "21".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let server = with_threads(
            server,
            vec![
                // Not quiet yet.
                thread("45", false, false, 0),
                // Quiet: unread, or mentioning this account even when muted.
                thread("44", true, false, 0),
                thread("43", true, true, 1),
                // Quiet and read, or unread but muted, it doesn't list.
                thread("42", false, false, 0),
                thread("41", true, true, 0),
            ],
        );
        let snapshot = Snapshot {
            servers: vec![server],
            ..Default::default()
        };
        let names = |snapshot: &Snapshot| -> Vec<String> {
            index(snapshot, false)
                .0
                .into_iter()
                .map(|room| room.name.clone())
                .collect()
        };
        assert_eq!(
            names(&snapshot),
            ["21", "thread 45", "thread 44", "thread 43"]
        );
        // The thread on screen lists while it shows.
        let viewing = Snapshot {
            viewing: vec!["42".into()],
            ..snapshot
        };
        assert_eq!(
            names(&viewing),
            ["21", "thread 45", "thread 44", "thread 43", "thread 42"]
        );
    }

    #[test]
    fn a_kept_index_lists_what_a_new_one_would() {
        let channel = |id: &str| Channel {
            id: id.into(),
            name: id.into(),
            ..Default::default()
        };
        let server = |id: &str, text: &str, voice: &str| {
            MarkedServer::from(Server {
                id: id.into(),
                name: id.into(),
                text_channels: vec![channel(text)],
                voice_channels: vec![channel(voice)],
                ..Default::default()
            })
        };
        let ann = backcord_discord::service::VoiceMember {
            user_id: "2".into(),
            name: "Ann".into(),
            avatar: "ann.png".into(),
            decoration: Some("ring.png".into()),
            muted: false,
            deafened: false,
            streaming: false,
            video: false,
            elsewhere: false,
            session: None,
            tag: None,
            style: None,
            server_muted: false,
            server_deafened: false,
            suppressed: false,
            requested_to_speak: None,
            color: None,
        };
        assert_eq!(voice_person(&ann).decoration.as_deref(), Some("ring.png"));
        let first = Snapshot {
            servers: vec![server("10", "11", "12"), server("20", "21", "22")],
            ..Default::default()
        };
        let unread = marked(
            (*first.servers[1].server).clone(),
            &[(
                "21",
                ChannelMarks {
                    unread: true,
                    ..Default::default()
                },
            )],
        );
        let changes = [
            // Someone joins a voice channel.
            Snapshot {
                voice: [("12".to_owned(), vec![ann.clone()])].into(),
                ..first.clone()
            },
            // The member list on screen counts its readers.
            Snapshot {
                voice: [("12".to_owned(), vec![ann])].into(),
                listed: Some(backcord_discord::service::Listed {
                    channel: "21".into(),
                    count: 7,
                    online: Some(3),
                }),
                ..first.clone()
            },
            // One server changes; another is gone.
            Snapshot {
                servers: vec![unread],
                ..first.clone()
            },
            // The servers go into a folder, unchanged themselves.
            Snapshot {
                folders: [backcord_discord::settings::Folder {
                    id: "7".into(),
                    name: Some("Games".into()),
                    color: Some(0x5865f2),
                    servers: vec!["10".into(), "20".into()],
                }]
                .into(),
                ..first.clone()
            },
            first.clone(),
        ];
        let mut kept = Index::default();
        let (mut rooms, mut servers) = (Vec::new(), Vec::new());
        kept.update_into(&first, false, &mut rooms, &mut servers);
        for snapshot in &changes {
            kept.update_into(snapshot, false, &mut rooms, &mut servers);
            let (new_rooms, new_servers) = index(snapshot, false);
            assert!(rooms == new_rooms && servers == new_servers);
            let folders: Vec<_> = servers
                .iter()
                .map(|server| server.folder.as_ref().map(|folder| folder.id.as_str()))
                .collect();
            let foldered = !snapshot.folders.is_empty();
            assert_eq!(
                folders,
                [foldered.then_some("discord-folder:7"); 2][..servers.len()]
            );
        }
        assert_eq!(rooms.len(), 4);
    }

    #[test]
    fn rooms_that_stay_the_same_stay_shared() {
        let channel = |id: &str| Channel {
            id: id.into(),
            name: id.into(),
            ..Default::default()
        };
        let first = Snapshot {
            servers: vec![MarkedServer::from(Server {
                id: "10".into(),
                text_channels: vec![channel("11"), channel("12")],
                ..Default::default()
            })],
            ..Default::default()
        };
        let mut kept = Index::default();
        let (mut rooms, mut servers) = (Vec::new(), Vec::new());
        assert!(kept.update_into(&first, false, &mut rooms, &mut servers));
        let shared = |rooms: &[Arc<ChatRoom>], servers: &[Arc<ChatServer>], kept: &Index| {
            rooms
                .iter()
                .zip(kept.rooms())
                .all(|(a, b)| Arc::ptr_eq(a, b))
                && servers
                    .iter()
                    .zip(kept.servers())
                    .all(|(a, b)| Arc::ptr_eq(a, b))
        };
        assert!(shared(&rooms, &servers, &kept));
        assert!(!kept.update_into(&first, false, &mut rooms, &mut servers));
        // One channel turns unread: only the server's marks change, its
        // rooms are made again, and only that one is new.
        let before = rooms.clone();
        let mut unread = first.servers[0].clone();
        Arc::make_mut(&mut unread.marks)
            .channel_mut(&unread.server, "11")
            .unwrap()
            .unread = true;
        let next = Snapshot {
            servers: vec![unread],
            ..first.clone()
        };
        assert!(kept.update_into(&next, false, &mut rooms, &mut servers));
        assert_eq!(rooms[0].unread, 1);
        assert!(!Arc::ptr_eq(&rooms[0], &before[0]));
        assert!(Arc::ptr_eq(&rooms[1], &before[1]));
        assert!(shared(&rooms, &servers, &kept));
    }

    /// What the window's list costs after a READY that changed nothing, on
    /// 300 servers of 67 channels: with every server made anew, as it was,
    /// and with the servers and marks of before (`Tracker::keep_same`).
    #[test]
    #[ignore = "measures the list after a READY; run it by name with --ignored --nocapture"]
    fn ready_again_cost() {
        const ROUNDS: usize = 21;
        let channel = |id: usize| Channel {
            id: id.to_string(),
            name: format!("channel-{id}"),
            ..Default::default()
        };
        let servers: Vec<MarkedServer> = (0..300)
            .map(|at| {
                let first = 1_000 + at * 100;
                let server = Server {
                    id: first.to_string(),
                    name: format!("Server {at}"),
                    text_channels: (1..56).map(|n| channel(first + n)).collect(),
                    voice_channels: (56..68).map(|n| channel(first + n)).collect(),
                    ..Default::default()
                };
                marked(server, &[])
            })
            .collect();
        let same = Snapshot {
            servers,
            ..Default::default()
        };
        let median = |next: &dyn Fn() -> Snapshot| {
            let mut kept = Index::default();
            kept.update(&same, false);
            let mut times: Vec<_> = (0..ROUNDS)
                .map(|_| {
                    let next = next();
                    let started = Instant::now();
                    kept.update(&next, false);
                    started.elapsed()
                })
                .collect();
            assert_eq!(kept.rooms().count(), 300 * 67);
            times.sort_unstable();
            times[ROUNDS / 2]
        };
        let anew = median(&|| Snapshot {
            servers: same
                .servers
                .iter()
                .map(|known| MarkedServer {
                    server: Arc::new((*known.server).clone()),
                    marks: Arc::new((*known.marks).clone()),
                })
                .collect(),
            ..Default::default()
        });
        let shared = median(&|| same.clone());
        println!("the list after a READY that changed nothing, median of {ROUNDS}:");
        println!("  every server anew {anew:?}, the ones of before {shared:?}");
    }

    /// An Activity starting or ending in a voice channel or a DM's call
    /// changes nothing else, and still shows in the list.
    #[test]
    fn an_activity_in_a_call_lists_again() {
        let first = Snapshot {
            servers: vec![MarkedServer::from(Server {
                id: "10".into(),
                voice_channels: vec![Channel {
                    id: "11".into(),
                    name: "lounge".into(),
                    ..Default::default()
                }],
                ..Default::default()
            })],
            conversations: vec![Arc::new(Conversation {
                id: "20".into(),
                name: "20".into(),
                people: 2,
                ..Default::default()
            })],
            ..Default::default()
        };
        let mut kept = Index::default();
        let (mut rooms, mut servers) = (Vec::new(), Vec::new());
        kept.update_into(&first, false, &mut rooms, &mut servers);
        let running = chat::VoiceActivity {
            instance: "i".into(),
            id: "i".into(),
            application: "app".into(),
            users: vec![],
        };
        let next = Snapshot {
            voice_activities: Arc::new(HashMap::from([
                ("11".to_owned(), vec![running.clone()]),
                ("20".to_owned(), vec![running.clone()]),
            ])),
            ..first.clone()
        };
        assert!(kept.update_into(&next, false, &mut rooms, &mut servers));
        assert!(
            rooms
                .iter()
                .all(|room| room.voice_activities == [running.clone()]),
            "both the voice channel and the DM"
        );
        assert!(kept.update_into(&first, false, &mut rooms, &mut servers));
        assert!(rooms.iter().all(|room| room.voice_activities.is_empty()));
    }

    #[test]
    fn dms_that_stay_the_same_stay_shared() {
        let dm = |id: &str| {
            Arc::new(Conversation {
                id: id.into(),
                name: id.into(),
                people: 2,
                ..Default::default()
            })
        };
        let first = Snapshot {
            conversations: vec![dm("20"), dm("30")],
            ..Default::default()
        };
        let mut kept = Index::default();
        let (mut rooms, mut servers) = (Vec::new(), Vec::new());
        assert!(kept.update_into(&first, false, &mut rooms, &mut servers));
        let before = rooms.clone();
        assert!(!kept.update_into(&first, false, &mut rooms, &mut servers));

        // A message comes to one: only its room is new, and it goes first.
        let unread = Arc::new(Conversation {
            unread: true,
            ..(*first.conversations[1]).clone()
        });
        let next = Snapshot {
            conversations: vec![unread, first.conversations[0].clone()],
            ..Default::default()
        };
        assert!(kept.update_into(&next, false, &mut rooms, &mut servers));
        assert_eq!(
            (rooms[0].id.as_str(), rooms[0].unread),
            ("discord:@me:30", 1)
        );
        assert!(Arc::ptr_eq(&rooms[1], &before[0]));

        // Someone joining one's call makes its room again; a DM closed is
        // forgotten.
        let mut call = Snapshot {
            conversations: vec![next.conversations[1].clone()],
            ..Default::default()
        };
        call.voice.insert(
            "20".into(),
            vec![VoiceMember {
                user_id: "2".into(),
                name: "Ann".into(),
                avatar: String::new(),
                decoration: None,
                muted: false,
                deafened: false,
                server_muted: false,
                server_deafened: false,
                streaming: false,
                video: false,
                elsewhere: false,
                session: None,
                tag: None,
                style: None,
                suppressed: false,
                requested_to_speak: None,
                color: None,
            }],
        );
        assert!(kept.update_into(&call, false, &mut rooms, &mut servers));
        assert_eq!(rooms.len(), 1);
        assert_eq!(rooms[0].people.len(), 1);
        assert_eq!(kept.dm_sources.len(), 1);
    }

    #[test]
    fn reacting_follows_add_reactions_rather_than_sending() {
        use backcord_discord::ready::{
            Overwrite, Thread, Timeout,
            permission::{
                ADD_REACTIONS, READ_MESSAGE_HISTORY, SEND_MESSAGES, SEND_MESSAGES_IN_THREADS,
                VIEW_CHANNEL,
            },
        };
        let reader = VIEW_CHANNEL | READ_MESSAGE_HISTORY | ADD_REACTIONS;
        let everyone = |allow, deny| Overwrite {
            id: "10".into(),
            member: false,
            allow,
            deny,
        };
        let channel = |overwrites| Channel {
            id: "21".into(),
            overwrites: std::sync::Arc::new(overwrites),
            ..Default::default()
        };
        let server = |my_timeout| {
            marked(
                Server {
                    id: "10".into(),
                    roles: HashMap::from([("10".to_owned(), reader)]).into(),
                    my_timeout,
                    ..Default::default()
                },
                &[],
            )
        };
        let timed_out = server(Some(Timeout {
            user: "1".into(),
            until: u64::MAX,
        }));
        let server = server(None);
        // An announcement channel: nobody sends, everyone reacts.
        let announcements = channel(vec![]);
        assert!(!server.may_send(&announcements, "1", &[]));
        assert_eq!(reacts(&server, &announcements, "1"), Reacts::Any);
        let no_reactions = channel(vec![everyone(SEND_MESSAGES, ADD_REACTIONS)]);
        assert_eq!(
            reacts(&server, &no_reactions, "1"),
            Reacts::Existing,
            "adding to a reaction there needs no Add Reactions"
        );
        let archived = |locked| Channel {
            thread: Some(Box::new(Thread {
                archived: true,
                locked,
                ..Default::default()
            })),
            ..channel(vec![everyone(SEND_MESSAGES | SEND_MESSAGES_IN_THREADS, 0)])
        };
        assert_eq!(reacts(&server, &archived(false), "1"), Reacts::Any);
        assert_eq!(
            reacts(&server, &archived(true), "1"),
            Reacts::None,
            "an archived thread that's locked takes none"
        );
        assert_eq!(
            reacts(&timed_out, &announcements, "1"),
            Reacts::None,
            "a timeout takes reacting away"
        );
    }

    #[test]
    fn a_busy_voice_channel_counts_from_when_its_call_started() {
        let channel = |id: &str| Channel {
            id: id.into(),
            name: id.into(),
            ..Default::default()
        };
        let ann = backcord_discord::service::VoiceMember {
            user_id: "2".into(),
            name: "Ann".into(),
            avatar: String::new(),
            decoration: None,
            muted: false,
            deafened: false,
            server_muted: false,
            server_deafened: false,
            streaming: false,
            video: false,
            elsewhere: false,
            session: None,
            tag: None,
            style: None,
            suppressed: false,
            requested_to_speak: None,
            color: None,
        };
        let snapshot = Snapshot {
            servers: vec![MarkedServer::marked(
                Server {
                    id: "10".into(),
                    name: "Test".into(),
                    voice_channels: vec![channel("11"), channel("12")],
                    ..Default::default()
                },
                ServerMarks::default(),
                |_| ChannelMarks {
                    access: Access::Join,
                    ..Default::default()
                },
            )],
            voice: [("11".to_owned(), vec![ann])].into(),
            // Discord's word that 12's call ended hasn't come yet.
            voice_started: Arc::new([("11".to_owned(), 100), ("12".to_owned(), 50)].into()),
            ..Default::default()
        };
        let mut kept = Index::default();
        kept.update(&snapshot, false);
        let started = |kept: &Index| {
            kept.rooms()
                .map(|room| room.voice_started)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            started(&kept),
            [Some(100), Some(50)],
            "Discord doesn't always say who's in a call"
        );

        // A new start time alone makes the server's rooms again.
        let restarted = Snapshot {
            voice_started: Arc::new([("11".to_owned(), 200)].into()),
            ..snapshot.clone()
        };
        kept.update(&restarted, false);
        assert_eq!(started(&kept), [Some(200), None]);
    }

    #[test]
    fn lists_channels_under_their_server() {
        let channel = |id: &str| Channel {
            id: id.into(),
            name: id.into(),
            ..Default::default()
        };
        let access = |access| ChannelMarks {
            access,
            ..Default::default()
        };
        let snapshot = Snapshot {
            servers: vec![MarkedServer::marked(
                Server {
                    id: "10".into(),
                    name: "Test".into(),
                    text_channels: vec![channel("21"), channel("22"), channel("23")],
                    voice_channels: vec![channel("11"), channel("12"), channel("13")],
                    icon: Some("icon.png".into()),
                    ..Default::default()
                },
                ServerMarks::default(),
                // Each server's second channel is locked, its third hidden.
                |channel| match &channel.id[1..] {
                    "2" => access(Access::Locked),
                    "3" => access(Access::Hidden),
                    _ => access(Access::Join),
                },
            )],
            voice: [(
                "11".to_owned(),
                vec![backcord_discord::service::VoiceMember {
                    user_id: "2".into(),
                    name: "Ann".into(),
                    avatar: "ann.png".into(),
                    decoration: None,
                    muted: true,
                    deafened: false,
                    streaming: true,
                    video: false,
                    elsewhere: false,
                    session: None,
                    tag: None,
                    style: None,
                    server_muted: false,
                    server_deafened: false,
                    suppressed: false,
                    requested_to_speak: None,
                    color: None,
                }],
            )]
            .into(),
            ..Default::default()
        };
        let snapshot = Snapshot {
            listed: Some(backcord_discord::service::Listed {
                channel: "21".into(),
                count: 4,
                online: Some(2),
            }),
            ..snapshot
        };
        let (rooms, servers) = index(&snapshot, false);
        assert_eq!(
            (rooms[0].members, rooms[1].members),
            (4, 0),
            "a listed text channel counts its readers"
        );
        assert_eq!(
            (rooms[0].online, rooms[1].online),
            (Some(2), None),
            "and those of them online"
        );
        assert_eq!(rooms[0].id, "discord:10:21");
        assert!(rooms.iter().all(|room| room.network == Network::Discord));
        assert!(rooms[0].capabilities.categories && rooms[0].capabilities.forward);
        assert_eq!(
            rooms[2].people[0].name, "Ann",
            "who is in voice shows without joining"
        );
        assert!(rooms[2].people[0].muted && rooms[3].people.is_empty());
        assert!(rooms[2].people[0].streaming, "who is live shows");
        assert_eq!(rooms[2].people[0].avatar.as_deref(), Some("ann.png"));
        assert!(rooms.iter().all(|room| room.category.is_empty()));
        assert!(!rooms[0].voice && !rooms[0].encrypted && !rooms[0].read_only);
        assert!(rooms[1].read_only && !rooms[1].locked);
        assert_eq!(rooms[2].id, "discord:10:11");
        assert!(rooms[2].voice && !rooms[2].locked);
        assert!(rooms[3].join_locked && !rooms[3].locked);
        assert_eq!(rooms.len(), 4, "hidden channels stay hidden");
        assert_eq!(servers[0].id, "discord:10");
        assert_eq!(servers[0].icon.as_deref(), Some("icon.png"));
        assert_eq!(
            servers[0].channels,
            [
                "discord:10:21",
                "discord:10:22",
                "discord:10:11",
                "discord:10:12"
            ]
        );
        let (rooms, _) = index(&snapshot, true);
        assert!(rooms.len() == 6 && rooms[2].locked && rooms[5].locked);
        assert_eq!(parse_room("discord:10:11"), Some(("10", "11")));
        assert_eq!(parse_room("!room:example.org"), None);
    }
}
