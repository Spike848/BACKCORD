//! Media Rich Presence: what the account's own media servers and players
//! say plays now, shown in the music's place of the presence, as
//! Equicord's MediaStatus, NavidromeRPC, RichPresence and
//! SoundCloudRichPresence do. Its sources, each off unless Settings'
//! Plugins turns it on:
//!
//! - Jellyfin and Plex (Media Status): the session of the user named, with
//!   the server's API key or token;
//! - Navidrome: its Subsonic API's now playing, with the user's password;
//! - Audiobookshelf: the book of the user's newest listening session, while
//!   it's still being synced, with an API token;
//! - stats.fm: the public profile's current stream, without a key;
//! - osu!: the map played, as tosu or gosumemory serve it on this PC;
//! - SoundCloud: what the SoundCloud app (or, as chosen, a browser) plays,
//!   as Windows' media controls tell of it (`backcord_core::media_sessions`).
//!
//! Servers are asked every [`POLL`] while a source is on, never while
//! it's off; the first that plays something shows. A self-hosted server's
//! address never goes to Discord, so its covers don't show: only stats.fm's
//! and osu!'s, which are public, go through Discord's media proxy.
//!
//! Spotify Activity Toggle is here too: while Spotify's song is hidden, it
//! leaves the presence, the rest staying.

use std::{
    sync::{Arc, LazyLock},
    time::Duration,
};

use anyhow::{Result, bail};
use reqwest::{Client, Url};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::{api::Api, client, music_presence::answer_to};

type Activity = Option<Arc<Value>>;

/// Discord's activity types the sources show as.
const PLAYING: u8 = 0;
const LISTENING: u8 = 2;
const WATCHING: u8 = 3;

/// How often the servers are asked what plays.
const POLL: Duration = Duration::from_secs(20);
const TIMEOUT: Duration = Duration::from_secs(10);
/// An Audiobookshelf session synced longer ago than this is no longer
/// being listened to.
const BOOK_QUIET_MS: u64 = 90_000;

/// A media server: its address, its key, token or password, and the
/// user whose playing shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Server {
    pub url: String,
    pub key: String,
    pub user: String,
}

impl Server {
    /// Its address without the slash after it, if it's a web address.
    fn base(&self) -> Option<&str> {
        let url = self.url.trim().trim_end_matches('/');
        (url.starts_with("http://") || url.starts_with("https://")).then_some(url)
    }
}

/// One source of what plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Jellyfin(Server),
    Plex(Server),
    /// Its key is the user's password.
    Navidrome(Server),
    Audiobookshelf(Server),
    /// stats.fm's user, by name or id.
    StatsFm(String),
    /// tosu's or gosumemory's address, `http://127.0.0.1:24050/json` by
    /// default.
    Osu(String),
    /// SoundCloud through Windows' media controls.
    SoundCloud,
}

/// tosu's and gosumemory's address unless another is written.
pub const OSU_DEFAULT: &str = "http://127.0.0.1:24050/json";

impl Source {
    /// Whether it has what it needs to be asked.
    pub fn ready(&self) -> bool {
        match self {
            Source::Jellyfin(server) | Source::Plex(server) | Source::Audiobookshelf(server) => {
                server.base().is_some() && !server.key.trim().is_empty()
            }
            Source::Navidrome(server) => {
                server.base().is_some() && !server.key.is_empty() && !server.user.trim().is_empty()
            }
            Source::StatsFm(user) => !user.trim().is_empty(),
            Source::Osu(_) | Source::SoundCloud => true,
        }
    }
}

/// The sources on, first to last; none while every one is off.
static SOURCES: LazyLock<watch::Sender<Vec<Source>>> =
    LazyLock::new(|| watch::channel(Vec::new()).0);

/// Follows `sources`, leaving out those not filled in.
pub fn set_sources(sources: Vec<Source>) {
    let sources: Vec<Source> = sources.into_iter().filter(Source::ready).collect();
    SOURCES.send_if_modified(|old| {
        let changed = *old != sources;
        if changed {
            *old = sources;
        }
        changed
    });
}

/// A song a player on this PC plays, as Windows' media controls tell of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalTrack {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

static LOCAL: LazyLock<watch::Sender<Option<LocalTrack>>> =
    LazyLock::new(|| watch::channel(None).0);

/// What SoundCloud plays on this PC now, or nothing.
pub fn set_local(track: Option<LocalTrack>) {
    LOCAL.send_if_modified(|old| {
        let changed = *old != track;
        if changed {
            *old = track;
        }
        changed
    });
}

/// Spotify Activity Toggle: Spotify's song is kept off the presence.
static SPOTIFY_HIDDEN: LazyLock<watch::Sender<bool>> = LazyLock::new(|| watch::channel(false).0);

/// Hides Spotify's song from the presence, or shows it again.
pub fn hide_spotify(hidden: bool) {
    SPOTIFY_HIDDEN.send_if_modified(|old| {
        let changed = *old != hidden;
        *old = hidden;
        changed
    });
}

/// What a source says plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Media {
    /// Discord's activity type.
    pub kind: u8,
    /// The name it shows under: the service or the game.
    pub app: &'static str,
    pub details: String,
    pub state: Option<String>,
    /// What the cover's tooltip says: the album, the season.
    pub large_text: Option<String>,
    /// Its cover's public address.
    pub cover: Option<String>,
    /// A button's words and where it goes.
    pub link: Option<(&'static str, String)>,
    /// When it started and when it ends, in Unix milliseconds, when the
    /// source says.
    pub start: Option<u64>,
    pub end: Option<u64>,
}

impl Media {
    /// Whether it's the same thing playing as `other`, whatever its times.
    fn same(&self, other: &Media) -> bool {
        (
            self.kind,
            self.app,
            &self.details,
            &self.state,
            &self.large_text,
        ) == (
            other.kind,
            other.app,
            &other.details,
            &other.state,
            &other.large_text,
        )
    }

    /// Whether `other`, the same thing playing, started again or was
    /// skipped through since this was shown: its times then change.
    fn moved(&self, other: &Media) -> bool {
        match (self.start, other.start) {
            (Some(shown), Some(now)) => shown.abs_diff(now) > SAME_PLAY_MS,
            (shown, now) => shown.is_some() != now.is_some(),
        }
    }
}

/// How far a source's start may move between two polls of the same play:
/// stats.fm gives it to the minute, and the rest as often as they report
/// their position. Past it, the item played again or was skipped through.
const SAME_PLAY_MS: u64 = 65_000;

fn text(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Whether a name is `wanted` but for case; any name when none is wanted.
fn named(value: &Value, wanted: &str) -> bool {
    let wanted = wanted.trim();
    wanted.is_empty()
        || value
            .as_str()
            .is_some_and(|name| crate::own_activity::same_name(name, wanted))
}

/// `S1E2 · Title`, or the title without its numbers.
fn episode(season: &Value, episode: &Value, title: Option<String>) -> Option<String> {
    let numbers = season
        .as_u64()
        .zip(episode.as_u64())
        .map(|(season, episode)| format!("S{season}E{episode}"));
    match (numbers, title) {
        (Some(numbers), Some(title)) => Some(format!("{numbers} · {title}")),
        (numbers, title) => numbers.or(title),
    }
}

/// The item Jellyfin's `/Sessions` says `user` plays, unpaused, at `now`.
pub(crate) fn jellyfin_now(answer: &Value, user: &str, now: u64) -> Option<Media> {
    answer.as_array()?.iter().find_map(|session| {
        let item = &session["NowPlayingItem"];
        if !item.is_object() || !named(&session["UserName"], user) {
            return None;
        }
        if session["PlayState"]["IsPaused"] == true {
            return None;
        }
        let name = text(&item["Name"])?;
        // Ticks are tenths of microseconds.
        let ms = |value: &Value| value.as_u64().map(|ticks| ticks / 10_000);
        let start = now.saturating_sub(ms(&session["PlayState"]["PositionTicks"]).unwrap_or(0));
        let end = ms(&item["RunTimeTicks"]).map(|length| start + length);
        let (kind, details, state, large_text) = match item["Type"].as_str() {
            Some("Audio") => {
                let artists = item["Artists"]
                    .as_array()
                    .map(|artists| {
                        artists
                            .iter()
                            .filter_map(text)
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .filter(|artists| !artists.is_empty())
                    .or_else(|| text(&item["AlbumArtist"]));
                (LISTENING, name, artists, text(&item["Album"]))
            }
            Some("Episode") => match text(&item["SeriesName"]) {
                Some(series) => (
                    WATCHING,
                    series,
                    episode(&item["ParentIndexNumber"], &item["IndexNumber"], Some(name)),
                    text(&item["SeasonName"]),
                ),
                None => (WATCHING, name, None, None),
            },
            _ => (
                WATCHING,
                name,
                item["ProductionYear"].as_u64().map(|year| year.to_string()),
                None,
            ),
        };
        Some(Media {
            kind,
            app: "Jellyfin",
            details,
            state,
            large_text,
            cover: None,
            link: None,
            start: Some(start),
            end,
        })
    })
}

/// What Plex's `/status/sessions` says `user` plays, unpaused, at `now`.
pub(crate) fn plex_now(answer: &Value, user: &str, now: u64) -> Option<Media> {
    answer["MediaContainer"]["Metadata"]
        .as_array()?
        .iter()
        .find_map(|item| {
            if !named(&item["User"]["title"], user) || item["Player"]["state"] != "playing" {
                return None;
            }
            let title = text(&item["title"])?;
            let start = now.saturating_sub(item["viewOffset"].as_u64().unwrap_or(0));
            let end = item["duration"].as_u64().map(|length| start + length);
            let (kind, details, state, large_text) = match item["type"].as_str() {
                Some("track") => (
                    LISTENING,
                    title,
                    text(&item["originalTitle"]).or_else(|| text(&item["grandparentTitle"])),
                    text(&item["parentTitle"]),
                ),
                Some("episode") => match text(&item["grandparentTitle"]) {
                    Some(show) => (
                        WATCHING,
                        show,
                        episode(&item["parentIndex"], &item["index"], Some(title)),
                        text(&item["parentTitle"]),
                    ),
                    None => (WATCHING, title, None, None),
                },
                _ => (
                    WATCHING,
                    title,
                    item["year"].as_u64().map(|year| year.to_string()),
                    None,
                ),
            };
            Some(Media {
                kind,
                app: "Plex",
                details,
                state,
                large_text,
                cover: None,
                link: None,
                start: Some(start),
                end,
            })
        })
}

/// The song Navidrome's `getNowPlaying` says `user` plays.
pub(crate) fn navidrome_now(answer: &Value, user: &str, now: u64) -> Option<Media> {
    let reply = &answer["subsonic-response"];
    if reply["status"] != "ok" {
        return None;
    }
    let entries = &reply["nowPlaying"]["entry"];
    let entries = match entries {
        Value::Array(entries) => entries.as_slice(),
        Value::Object(_) => std::slice::from_ref(entries),
        _ => return None,
    };
    entries.iter().find_map(|entry| {
        if !named(&entry["username"], user) {
            return None;
        }
        let start = now.saturating_sub(entry["minutesAgo"].as_u64().unwrap_or(0) * 60_000);
        Some(Media {
            kind: LISTENING,
            app: "Navidrome",
            details: text(&entry["title"])?,
            state: text(&entry["artist"]),
            large_text: text(&entry["album"]),
            cover: None,
            link: None,
            start: Some(start),
            end: entry["duration"]
                .as_u64()
                .map(|seconds| start + seconds * 1000),
        })
    })
}

/// The book of Audiobookshelf's newest listening session, while it's
/// still being synced at `now`.
pub(crate) fn audiobookshelf_now(answer: &Value, now: u64) -> Option<Media> {
    let session = answer["sessions"].as_array()?.first()?;
    let synced = session["updatedAt"].as_u64()?;
    if now.saturating_sub(synced) > BOOK_QUIET_MS {
        return None;
    }
    let seconds = |value: &Value| value.as_f64().filter(|seconds| *seconds >= 0.0);
    let position = seconds(&session["currentTime"]).unwrap_or(0.0) as u64 * 1000;
    let start = now.saturating_sub(position);
    Some(Media {
        kind: LISTENING,
        app: "Audiobookshelf",
        details: text(&session["displayTitle"])?,
        state: text(&session["displayAuthor"]).map(|author| format!("by {author}")),
        large_text: None,
        cover: None,
        link: None,
        start: Some(start),
        end: seconds(&session["duration"]).map(|length| start + length as u64 * 1000),
    })
}

/// The song stats.fm's `streams/current` says plays.
pub(crate) fn statsfm_now(answer: &Value, now: u64) -> Option<Media> {
    let item = &answer["item"];
    if item["isPlaying"] != true {
        return None;
    }
    let track = &item["track"];
    let artists = track["artists"]
        .as_array()
        .map(|artists| {
            artists
                .iter()
                .filter_map(|artist| text(&artist["name"]))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|artists| !artists.is_empty());
    let album = &track["albums"][0];
    let start = now.saturating_sub(item["progressMs"].as_u64().unwrap_or(0));
    let spotify = text(&track["externalIds"]["spotify"][0])
        .filter(|id| id.bytes().all(|byte| byte.is_ascii_alphanumeric()));
    Some(Media {
        kind: LISTENING,
        app: "stats.fm",
        details: text(&track["name"])?,
        state: artists,
        large_text: text(&album["name"]),
        cover: text(&album["image"]).filter(|cover| cover.starts_with("https://")),
        link: spotify.map(|id| ("Open song", format!("https://open.spotify.com/track/{id}"))),
        start: Some(start),
        end: track["durationMs"].as_u64().map(|length| start + length),
    })
}

/// The map tosu's or gosumemory's `/json` says is being played.
pub(crate) fn osu_now(answer: &Value) -> Option<Media> {
    let menu = &answer["menu"];
    // 2 is playing; the menus, song select and results aren't shown.
    if menu["state"] != 2 {
        return None;
    }
    let meta = &menu["bm"]["metadata"];
    let title = text(&meta["title"])?;
    let details = match text(&meta["artist"]) {
        Some(artist) => format!("{artist} - {title}"),
        None => title,
    };
    let mods = text(&menu["mods"]["str"]).filter(|mods| mods != "NM");
    let state = match (text(&meta["difficulty"]), mods) {
        (Some(difficulty), Some(mods)) => Some(format!("[{difficulty}] +{mods}")),
        (Some(difficulty), None) => Some(format!("[{difficulty}]")),
        (None, mods) => mods.map(|mods| format!("+{mods}")),
    };
    let set = menu["bm"]["set"].as_u64().filter(|set| *set > 0);
    Some(Media {
        kind: PLAYING,
        app: "osu!",
        details,
        state,
        large_text: text(&meta["mapper"]).map(|mapper| format!("Mapped by {mapper}")),
        cover: set.map(|set| format!("https://assets.ppy.sh/beatmaps/{set}/covers/list@2x.jpg")),
        link: set.map(|set| ("Open map", format!("https://osu.ppy.sh/beatmapsets/{set}"))),
        start: None,
        end: None,
    })
}

/// What SoundCloud plays on this PC, while it plays.
pub(crate) fn soundcloud_now(local: Option<&LocalTrack>) -> Option<Media> {
    let local = local.filter(|local| local.playing)?;
    let title = local.title.trim();
    if title.is_empty() {
        return None;
    }
    let artist = local.artist.trim();
    let query = if artist.is_empty() {
        title.to_owned()
    } else {
        format!("{artist} {title}")
    };
    let mut link = Url::parse("https://soundcloud.com/search").ok()?;
    link.query_pairs_mut().append_pair("q", &query);
    Some(Media {
        kind: LISTENING,
        app: "SoundCloud",
        details: title.to_owned(),
        state: (!artist.is_empty()).then(|| artist.to_owned()),
        large_text: None,
        cover: None,
        link: Some(("Find on SoundCloud", link.to_string())),
        start: None,
        end: None,
    })
}

/// The activity for `media`, seen since `since` (Unix milliseconds) when it
/// doesn't say, with its cover as Discord's proxy named it.
pub(crate) fn activity(media: &Media, since: u64, cover: Option<&str>) -> Value {
    let clip = crate::spotify::clip;
    let mut activity = json!({
        "type": media.kind,
        "name": media.app,
        "application_id": crate::custom_activity::PICTURES_APP,
        "details": clip(&media.details),
        "timestamps": {"start": media.start.unwrap_or(since)},
    });
    if let Some(state) = &media.state {
        activity["state"] = json!(clip(state));
    }
    if let Some(end) = media.end {
        activity["timestamps"]["end"] = json!(end);
    }
    let mut assets = json!({});
    if let Some(cover) = cover {
        assets["large_image"] = json!(cover);
    }
    if let Some(large_text) = &media.large_text {
        assets["large_text"] = json!(clip(large_text));
    }
    if assets.as_object().is_some_and(|assets| !assets.is_empty()) {
        activity["assets"] = assets;
    }
    if let Some((words, link)) = &media.link {
        activity["buttons"] = json!([words]);
        activity["metadata"] = json!({"button_urls": [link]});
    }
    activity
}

/// Spotify's song, or none while Spotify Activity Toggle hides it, until
/// the receiver goes.
pub(crate) fn gate_spotify(mut spotify: watch::Receiver<Activity>) -> watch::Receiver<Activity> {
    let (shown, receiver) = watch::channel(spotify.borrow().clone());
    tokio::spawn(async move {
        let mut hidden = SPOTIFY_HIDDEN.subscribe();
        let (mut spotify_open, mut hidden_open) = (true, true);
        loop {
            let next = if *hidden.borrow_and_update() {
                None
            } else {
                spotify.borrow_and_update().clone()
            };
            show(&shown, next);
            tokio::select! {
                () = shown.closed() => return,
                result = spotify.changed(), if spotify_open => spotify_open = result.is_ok(),
                result = hidden.changed(), if hidden_open => hidden_open = result.is_ok(),
            }
        }
    });
    receiver
}

/// Gives the music to share: what a source on says plays, else `music`
/// (Spotify's, Last.fm's or ListenBrainz's), until the receiver goes.
pub(crate) fn start(api: Arc<Api>, music: watch::Receiver<Activity>) -> watch::Receiver<Activity> {
    let (shown, receiver) = watch::channel(music.borrow().clone());
    let (heard, heard_rx) = watch::channel(None);
    // A test server doesn't stand in for the media servers.
    if client::test_server().is_none() {
        tokio::spawn(follow(api, SOURCES.subscribe(), LOCAL.subscribe(), heard));
    }
    tokio::spawn(choose(music, heard_rx, shown));
    receiver
}

async fn choose(
    mut music: watch::Receiver<Activity>,
    mut heard: watch::Receiver<Activity>,
    shown: watch::Sender<Activity>,
) {
    let (mut music_open, mut heard_open) = (true, true);
    loop {
        let from_sources = heard_open
            .then(|| heard.borrow_and_update().clone())
            .flatten();
        let from_music = music_open
            .then(|| music.borrow_and_update().clone())
            .flatten();
        show(&shown, from_sources.or(from_music));
        tokio::select! {
            () = shown.closed() => return,
            result = music.changed(), if music_open => music_open = result.is_ok(),
            result = heard.changed(), if heard_open => heard_open = result.is_ok(),
        }
    }
}

fn show(shown: &watch::Sender<Activity>, next: Activity) {
    shown.send_if_modified(|old| {
        let changed = *old != next;
        *old = next;
        changed
    });
}

/// Asks the sources on what plays, every [`POLL`] while one is a server's,
/// and at once as SoundCloud changes.
async fn follow(
    api: Arc<Api>,
    mut sources: watch::Receiver<Vec<Source>>,
    mut local: watch::Receiver<Option<LocalTrack>>,
    heard: watch::Sender<Activity>,
) {
    let mut http = None;
    // What shows, since when, and its activity, and the source it's from.
    let mut last: Option<(Media, Arc<Value>, Source)> = None;
    loop {
        let on = sources.borrow_and_update().clone();
        let playing_here = local.borrow_and_update().clone();
        let polling = on.iter().any(|source| *source != Source::SoundCloud);
        if on.is_empty() {
            last = None;
            show(&heard, None);
        } else {
            if http.is_none() {
                match http_client() {
                    Ok(client) => http = Some(client),
                    Err(error) => {
                        tracing::warn!(%error, "Media Rich Presence can't ask its sources");
                        return;
                    }
                }
            }
            let Some(client) = http.as_ref() else { return };
            let mut found = None;
            let mut failed = Vec::new();
            for source in &on {
                match now_playing(client, source, playing_here.as_ref()).await {
                    Ok(Some(media)) => {
                        found = Some((media, source));
                        break;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        failed.push(source);
                        tracing::warn!(%error, "Media Rich Presence: no answer");
                    }
                }
            }
            match found {
                Some((media, source)) => {
                    let same = last
                        .as_ref()
                        .is_some_and(|(shown, _, _)| shown.same(&media) && !shown.moved(&media));
                    if same {
                        if let Some((_, _, from)) = last.as_mut() {
                            from.clone_from(source);
                        }
                    } else {
                        let cover = match &media.cover {
                            Some(address) => external(&api, address).await,
                            None => None,
                        };
                        let value = activity(&media, crate::service::now_ms(), cover.as_deref());
                        last = Some((media, Arc::new(value), source.clone()));
                    }
                    show(&heard, last.as_ref().map(|(_, value, _)| value.clone()));
                }
                // What shows stays while its source doesn't answer; one
                // that answered nothing plays ends it, whoever else failed.
                None if last
                    .as_ref()
                    .is_some_and(|(_, _, from)| stays(from, &failed)) => {}
                None => {
                    last = None;
                    show(&heard, None);
                }
            }
        }
        tokio::select! {
            () = heard.closed() => return,
            result = sources.changed() => if result.is_err() { return },
            result = local.changed() => if result.is_err() { return },
            () = tokio::time::sleep(POLL), if polling => {}
        }
    }
}

/// Whether what shows, from `from`, stays when no source says anything
/// plays: only while `from` itself is among the `failed` that didn't answer.
fn stays(from: &Source, failed: &[&Source]) -> bool {
    failed.contains(&from)
}

/// A client of its own, so that Discord's cookies and login never reach
/// the sources.
fn http_client() -> reqwest::Result<Client> {
    crate::net::configure(Client::builder())
        .user_agent(concat!("BACKCORD/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(TIMEOUT)
        .timeout(TIMEOUT)
        .build()
}

/// The client tosu and gosumemory are asked with: straight, as a proxy
/// elsewhere would look for them on its own computer. Made at the first use.
fn osu_client() -> Result<&'static Client> {
    static CLIENT: LazyLock<Option<Client>> = LazyLock::new(|| {
        crate::net::with_firewall(crate::net::here_client())
            .user_agent(concat!("BACKCORD/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(TIMEOUT)
            .timeout(TIMEOUT)
            .build()
            .ok()
    });
    CLIENT
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("no client for this PC"))
}

/// `base` with `path` after it.
fn address(base: &str, path: &str) -> Result<Url> {
    Ok(Url::parse(&format!("{base}{path}"))?)
}

/// The password as Subsonic's `enc:` hex, which keeps it out of plain sight
/// in the server's logs.
fn subsonic_password(password: &str) -> String {
    use std::fmt::Write;
    password
        .bytes()
        .fold(String::from("enc:"), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

async fn now_playing(
    http: &Client,
    source: &Source,
    local: Option<&LocalTrack>,
) -> Result<Option<Media>> {
    let now = crate::service::now_ms();
    Ok(match source {
        Source::Jellyfin(server) => {
            let Some(base) = server.base() else {
                bail!("not an address")
            };
            let request = http
                .get(address(base, "/Sessions")?)
                .header("X-Emby-Token", server.key.trim());
            jellyfin_now(&answer_to(request).await?, &server.user, now)
        }
        Source::Plex(server) => {
            let Some(base) = server.base() else {
                bail!("not an address")
            };
            let request = http
                .get(address(base, "/status/sessions")?)
                .header("X-Plex-Token", server.key.trim())
                .header("Accept", "application/json");
            plex_now(&answer_to(request).await?, &server.user, now)
        }
        Source::Navidrome(server) => {
            let Some(base) = server.base() else {
                bail!("not an address")
            };
            let url = Url::parse_with_params(
                &format!("{base}/rest/getNowPlaying.view"),
                [
                    ("u", server.user.trim()),
                    ("p", &subsonic_password(&server.key)),
                    ("v", "1.16.1"),
                    ("c", "BACKCORD"),
                    ("f", "json"),
                ],
            )?;
            navidrome_now(&answer_to(http.get(url)).await?, &server.user, now)
        }
        Source::Audiobookshelf(server) => {
            let Some(base) = server.base() else {
                bail!("not an address")
            };
            let request = http
                .get(address(
                    base,
                    "/api/me/listening-sessions?itemsPerPage=1&page=0",
                )?)
                .bearer_auth(server.key.trim());
            audiobookshelf_now(&answer_to(request).await?, now)
        }
        Source::StatsFm(user) => {
            let mut url = Url::parse("https://api.stats.fm/api/v1/users/")?;
            url.path_segments_mut()
                .map_err(|()| anyhow::anyhow!("not a base"))?
                .pop_if_empty()
                .push(user.trim())
                .push("streams")
                .push("current");
            statsfm_now(&answer_to(http.get(url)).await?, now)
        }
        Source::Osu(written) => {
            let written = written.trim();
            let url = Url::parse(if written.is_empty() {
                OSU_DEFAULT
            } else {
                written
            })?;
            // Only this PC's tosu or gosumemory.
            let local_host = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
            if !local_host {
                bail!("osu! is only asked on this PC");
            }
            match answer_to(osu_client()?.get(url)).await {
                Ok(answer) => osu_now(&answer),
                // Neither runs: osu! isn't being played.
                Err(error)
                    if error
                        .downcast_ref::<reqwest::Error>()
                        .is_some_and(reqwest::Error::is_connect) =>
                {
                    None
                }
                Err(error) => return Err(error),
            }
        }
        Source::SoundCloud => soundcloud_now(local),
    })
}

/// The cover's key through Discord's media proxy, none if it won't take it.
async fn external(api: &Api, address: &str) -> Option<String> {
    let answer = api
        .rpc_external_assets(crate::custom_activity::PICTURES_APP, &[address])
        .await;
    match answer {
        Ok(answer) => answer
            .as_array()?
            .iter()
            .find_map(|asset| asset["external_asset_path"].as_str())
            .map(|path| format!("mp:{path}")),
        Err(error) => {
            tracing::warn!(%error, "Media Rich Presence: the cover couldn't be had");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_shows_stays_only_while_its_own_source_fails() {
        let osu = Source::Osu(OSU_DEFAULT.into());
        let cloud = Source::SoundCloud;
        assert!(stays(&cloud, &[&osu, &cloud]));
        assert!(
            !stays(&cloud, &[&osu]),
            "another source out of reach keeps nothing"
        );
        assert!(!stays(&cloud, &[]));
    }

    #[tokio::test]
    async fn a_failed_ask_never_names_the_password() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let source = Source::Navidrome(Server {
            url: format!("http://{}", server.local_addr().unwrap()),
            key: "ab".into(),
            user: "me".into(),
        });
        // It hangs up without an answer.
        tokio::spawn(async move { drop(server.accept().await) });
        let http = Client::builder().no_proxy().build().unwrap();
        let error = now_playing(&http, &source, None).await.unwrap_err();
        assert!(error.is::<reqwest::Error>(), "{error:?}");
        let said = format!("{error:#} {error:?}");
        assert!(!said.contains("enc:") && !said.contains("6162"), "{said}");
    }

    /// osu! is asked on this PC around the proxy the other sources go
    /// through, and never followed off it.
    #[tokio::test]
    async fn osu_is_asked_around_the_proxy() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let here = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let source = Source::Osu(format!("http://{}/json", here.local_addr().unwrap()));
        let served = tokio::spawn(async move {
            let answers = [
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
                "HTTP/1.1 302 X\r\nLocation: http://elsewhere.invalid/\r\n\
                 Content-Length: 0\r\nConnection: close\r\n\r\n",
            ];
            for answer in answers {
                let (mut stream, _) = here.accept().await.unwrap();
                let mut read = [0u8; 4096];
                let _ = stream.read(&mut read).await.unwrap();
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        // The others' client, whose proxy nothing answers at.
        let http = Client::builder()
            .proxy(reqwest::Proxy::all("http://127.0.0.1:9").unwrap())
            .build()
            .unwrap();
        assert!(now_playing(&http, &source, None).await.unwrap().is_none());
        let error = now_playing(&http, &source, None).await.unwrap_err();
        assert!(
            error
                .downcast_ref::<reqwest::Error>()
                .is_some_and(reqwest::Error::is_redirect),
            "{error:?}"
        );
        served.await.unwrap();
    }

    #[test]
    fn playing_again_or_skipping_through_moves_the_times() {
        let answer = |position: u64| {
            json!([{"UserName": "me", "PlayState": {"PositionTicks": position * 10_000},
                "NowPlayingItem": {"Name": "Song", "Type": "Audio", "RunTimeTicks": 1_800_000_000u64}}])
        };
        let shown = jellyfin_now(&answer(170_000), "me", 1_000_000).expect("the song");
        // A poll later, the same play.
        let later = jellyfin_now(&answer(175_000), "me", 1_005_000).expect("the song");
        assert!(shown.same(&later) && !shown.moved(&later));
        // Repeat one: the song starts over.
        let again = jellyfin_now(&answer(2_000), "me", 1_012_000).expect("the song");
        assert!(shown.same(&again) && shown.moved(&again));
    }

    #[test]
    fn jellyfin_gives_the_users_unpaused_item() {
        let answer = json!([
            {"UserName": "other", "NowPlayingItem": {"Name": "Not mine", "Type": "Movie"}},
            {"UserName": "Me", "PlayState": {"PositionTicks": 600_000_000u64, "IsPaused": false},
             "NowPlayingItem": {"Name": "Pilot", "Type": "Episode", "SeriesName": "Show",
               "ParentIndexNumber": 1, "IndexNumber": 2, "RunTimeTicks": 18_000_000_000u64}},
        ]);
        let media = jellyfin_now(&answer, "me", 100_000).expect("the episode");
        assert_eq!(media.kind, WATCHING);
        assert_eq!(media.details, "Show");
        assert_eq!(media.state.as_deref(), Some("S1E2 · Pilot"));
        assert_eq!(media.start, Some(40_000));
        assert_eq!(media.end, Some(40_000 + 1_800_000));
        let song = json!([{"UserName": "me", "NowPlayingItem": {"Name": "Song", "Type": "Audio",
            "Artists": ["A", "B"], "Album": "Album"}}]);
        let media = jellyfin_now(&song, "", 0).expect("the song");
        assert_eq!(
            (
                media.kind,
                media.state.as_deref(),
                media.large_text.as_deref()
            ),
            (LISTENING, Some("A, B"), Some("Album"))
        );
        let paused = json!([{"UserName": "me", "PlayState": {"IsPaused": true},
            "NowPlayingItem": {"Name": "Song", "Type": "Audio"}}]);
        assert_eq!(jellyfin_now(&paused, "me", 0), None);
        assert_eq!(jellyfin_now(&json!([{"UserName": "me"}]), "me", 0), None);
    }

    #[test]
    fn plex_gives_the_users_playing_session() {
        let answer = json!({"MediaContainer": {"Metadata": [
            {"type": "movie", "title": "Film", "year": 1999, "viewOffset": 1000, "duration": 5000,
             "User": {"title": "me"}, "Player": {"state": "paused"}},
            {"type": "track", "title": "Song", "grandparentTitle": "Artist", "parentTitle": "Album",
             "viewOffset": 1000, "duration": 5000, "User": {"title": "me"}, "Player": {"state": "playing"}},
        ]}});
        let media = plex_now(&answer, "ME", 10_000).expect("the song");
        assert_eq!(media.app, "Plex");
        assert_eq!(media.details, "Song");
        assert_eq!(media.state.as_deref(), Some("Artist"));
        assert_eq!((media.start, media.end), (Some(9_000), Some(14_000)));
        assert_eq!(plex_now(&answer, "someone else", 0), None);
    }

    #[test]
    fn navidrome_gives_the_users_song() {
        let answer = json!({"subsonic-response": {"status": "ok", "nowPlaying": {"entry": [
            {"username": "me", "title": "Song", "artist": "Artist", "album": "Album",
             "minutesAgo": 1, "duration": 200}
        ]}}});
        let media = navidrome_now(&answer, "me", 100_000).expect("the song");
        assert_eq!(media.details, "Song");
        assert_eq!((media.start, media.end), (Some(40_000), Some(240_000)));
        assert_eq!(navidrome_now(&answer, "you", 0), None);
        let failed = json!({"subsonic-response": {"status": "failed"}});
        assert_eq!(navidrome_now(&failed, "me", 0), None);
        assert_eq!(subsonic_password("ab"), "enc:6162");
    }

    #[test]
    fn audiobookshelf_shows_a_book_while_it_syncs() {
        let answer = json!({"sessions": [{"displayTitle": "Book", "displayAuthor": "Writer",
            "updatedAt": 1_000_000u64, "currentTime": 30.5, "duration": 3600.0}]});
        let media = audiobookshelf_now(&answer, 1_010_000).expect("the book");
        assert_eq!(media.state.as_deref(), Some("by Writer"));
        assert_eq!(media.start, Some(980_000));
        assert_eq!(
            audiobookshelf_now(&answer, 1_000_000 + BOOK_QUIET_MS + 1),
            None
        );
    }

    #[test]
    fn stats_fm_gives_the_stream_with_its_cover_and_song() {
        let answer = json!({"item": {"isPlaying": true, "progressMs": 1000, "track": {
            "name": "Song", "durationMs": 3000, "artists": [{"name": "A"}],
            "albums": [{"name": "Album", "image": "https://i.scdn.co/image/x"}],
            "externalIds": {"spotify": ["abc123"]}}}});
        let media = statsfm_now(&answer, 5000).expect("the song");
        assert_eq!(media.cover.as_deref(), Some("https://i.scdn.co/image/x"));
        assert_eq!(
            media.link,
            Some(("Open song", "https://open.spotify.com/track/abc123".into()))
        );
        assert_eq!((media.start, media.end), (Some(4000), Some(7000)));
        assert_eq!(statsfm_now(&json!({"item": null}), 0), None);
    }

    #[test]
    fn osu_shows_only_while_a_map_is_played() {
        let mut answer = json!({"menu": {"state": 2, "bm": {"set": 42, "metadata": {
            "artist": "Artist", "title": "Song", "difficulty": "Insane", "mapper": "Someone"}},
            "mods": {"str": "HDDT"}}});
        let media = osu_now(&answer).expect("the map");
        assert_eq!(media.kind, PLAYING);
        assert_eq!(media.details, "Artist - Song");
        assert_eq!(media.state.as_deref(), Some("[Insane] +HDDT"));
        assert_eq!(
            media.link.map(|(_, link)| link).as_deref(),
            Some("https://osu.ppy.sh/beatmapsets/42")
        );
        answer["menu"]["mods"]["str"] = json!("NM");
        assert_eq!(osu_now(&answer).unwrap().state.as_deref(), Some("[Insane]"));
        answer["menu"]["state"] = json!(5);
        assert_eq!(osu_now(&answer), None);
    }

    #[test]
    fn soundcloud_shows_while_it_plays_with_a_search_link() {
        let mut local = LocalTrack {
            title: "Song".into(),
            artist: "Artist".into(),
            playing: true,
        };
        let media = soundcloud_now(Some(&local)).expect("the song");
        assert_eq!(media.app, "SoundCloud");
        assert_eq!(
            media.link.unwrap().1,
            "https://soundcloud.com/search?q=Artist+Song"
        );
        local.playing = false;
        assert_eq!(soundcloud_now(Some(&local)), None);
        assert_eq!(soundcloud_now(None), None);
    }

    #[test]
    fn the_activity_carries_times_cover_and_button() {
        let media = Media {
            kind: WATCHING,
            app: "Jellyfin",
            details: "Show".into(),
            state: Some("S1E1".into()),
            large_text: Some("Season 1".into()),
            cover: None,
            link: Some(("Open", "https://example.com".into())),
            start: None,
            end: Some(9),
        };
        let value = activity(&media, 5, Some("mp:external/a"));
        assert_eq!(value["type"], 3);
        assert_eq!(value["name"], "Jellyfin");
        assert_eq!(value["timestamps"], json!({"start": 5, "end": 9}));
        assert_eq!(value["assets"]["large_image"], "mp:external/a");
        assert_eq!(
            value["metadata"]["button_urls"],
            json!(["https://example.com"])
        );
        assert_eq!(crate::activity::activities(&json!([value])).len(), 1);
    }

    #[test]
    fn sources_need_what_they_ask_with() {
        let server = |url: &str, key: &str, user: &str| Server {
            url: url.into(),
            key: key.into(),
            user: user.into(),
        };
        assert!(Source::Jellyfin(server("http://nas:8096/", "key", "")).ready());
        assert!(!Source::Jellyfin(server("nas:8096", "key", "")).ready());
        assert!(!Source::Plex(server("http://nas", " ", "")).ready());
        assert!(!Source::Navidrome(server("http://nas", "pass", "")).ready());
        assert!(Source::Navidrome(server("http://nas", "pass", "me")).ready());
        assert!(!Source::StatsFm(" ".into()).ready());
        assert!(Source::SoundCloud.ready());
    }

    #[tokio::test]
    async fn a_source_goes_before_the_music_and_spotify_hides() {
        let (music, music_rx) = watch::channel(None);
        let (heard, heard_rx) = watch::channel(None);
        let (shown, mut out) = watch::channel(None);
        let worker = tokio::spawn(choose(music_rx, heard_rx, shown));
        let song = Arc::new(json!({"type": 2, "name": "Spotify"}));
        let film = Arc::new(json!({"type": 3, "name": "Jellyfin"}));
        music.send_replace(Some(song.clone()));
        while out.borrow_and_update().as_ref() != Some(&song) {
            out.changed().await.unwrap();
        }
        heard.send_replace(Some(film.clone()));
        out.changed().await.unwrap();
        assert_eq!(out.borrow_and_update().as_ref(), Some(&film));
        heard.send_replace(None);
        out.changed().await.unwrap();
        assert_eq!(out.borrow_and_update().as_ref(), Some(&song));
        drop(out);
        worker.await.unwrap();

        let (spotify, spotify_rx) = watch::channel(Some(song.clone()));
        let mut gated = gate_spotify(spotify_rx);
        assert_eq!(gated.borrow_and_update().as_ref(), Some(&song));
        hide_spotify(true);
        gated.changed().await.unwrap();
        assert!(gated.borrow_and_update().is_none());
        hide_spotify(false);
        gated.changed().await.unwrap();
        assert_eq!(gated.borrow_and_update().as_ref(), Some(&song));
        drop(spotify);
    }
}
