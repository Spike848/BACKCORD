//! Music Rich Presence: the song Last.fm or ListenBrainz says this account
//! listens to now, shown as Listening, as Vencord's LastFMRichPresence and
//! ListenBrainzRPC do: its title, artist and album, its cover through
//! Discord's media proxy, a button that opens it, and since when it plays.
//! It goes once nothing plays. Last.fm needs the account's API key;
//! ListenBrainz's playing-now needs none. Each is asked every [`POLL`] while
//! the feature is on, and never while it's off.
//!
//! It takes the music's place in the presence, beside the game (the Custom
//! Activity, Rich Presence, detection): while Spotify shares a song, that
//! one goes first unless `spotify_first` is off.

use std::{
    sync::{Arc, LazyLock},
    time::Duration,
};

use anyhow::{Context, Result};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::{api::Api, client};

type Activity = Option<Arc<Value>>;

/// The services it asks.
pub const LASTFM: u8 = 0;
pub const LISTENBRAINZ: u8 = 1;

/// How often the service is asked what plays.
const POLL: Duration = Duration::from_secs(20);
const TIMEOUT: Duration = Duration::from_secs(10);
/// Last.fm's picture for a song without one of its own.
const LASTFM_BLANK: &str = "2a96cbd8b46e442fc41c2b86b821562f";

/// Music Rich Presence's settings, as Settings' Extra Features write them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MusicPresence {
    /// [`LASTFM`] or [`LISTENBRAINZ`].
    pub service: u8,
    pub username: String,
    /// Last.fm's API key; ListenBrainz needs none.
    pub api_key: String,
    /// While Spotify shares a song, that one shows instead.
    pub spotify_first: bool,
}

impl Default for MusicPresence {
    fn default() -> Self {
        Self {
            service: LASTFM,
            username: String::new(),
            api_key: String::new(),
            spotify_first: true,
        }
    }
}

impl MusicPresence {
    /// Whether it has what its service needs to be asked.
    pub fn ready(&self) -> bool {
        !self.username.trim().is_empty()
            && (self.service == LISTENBRAINZ || !self.api_key.trim().is_empty())
    }
}

/// The settings, none while it's off or not filled in.
static CHOSEN: LazyLock<watch::Sender<Option<MusicPresence>>> =
    LazyLock::new(|| watch::channel(None).0);

/// Follows `chosen`, or stops with none.
pub fn set_music_presence(chosen: Option<MusicPresence>) {
    let chosen = chosen.filter(MusicPresence::ready);
    CHOSEN.send_if_modified(|old| {
        let changed = *old != chosen;
        if changed {
            *old = chosen;
        }
        changed
    });
}

/// A song a service says plays now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Track {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    /// Its cover's address.
    pub cover: Option<String>,
    /// Where it opens.
    pub link: Option<String>,
}

fn text(value: &Value) -> Option<String> {
    let text = value.as_str()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn web_address(value: &Value) -> Option<String> {
    text(value).filter(|text| text.starts_with("https://") || text.starts_with("http://"))
}

/// The song Last.fm's `user.getrecenttracks` says plays now.
pub(crate) fn lastfm_now(answer: &Value) -> Option<Track> {
    let tracks = &answer["recenttracks"]["track"];
    let track = match tracks {
        Value::Array(tracks) => tracks.first()?,
        Value::Object(_) => tracks,
        _ => return None,
    };
    if track["@attr"]["nowplaying"] != "true" {
        return None;
    }
    let images = track["image"].as_array();
    let cover = images
        .and_then(|images| {
            images
                .iter()
                .find(|image| image["size"] == "extralarge")
                .or_else(|| images.last())
        })
        .and_then(|image| web_address(&image["#text"]))
        .filter(|cover| !cover.contains(LASTFM_BLANK));
    Some(Track {
        title: text(&track["name"])?,
        artist: text(&track["artist"]["#text"]).or_else(|| text(&track["artist"]["name"]))?,
        album: text(&track["album"]["#text"]),
        cover,
        link: web_address(&track["url"]),
    })
}

/// A MusicBrainz id, which goes in an address as it is.
fn mbid(value: &Value) -> Option<String> {
    text(value).filter(|id| {
        id.len() == 36
            && id
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    })
}

/// The song ListenBrainz's `playing-now` says plays.
pub(crate) fn listenbrainz_now(answer: &Value) -> Option<Track> {
    let payload = &answer["payload"];
    if payload["playing_now"] == false {
        return None;
    }
    let meta = &payload["listens"].as_array()?.first()?["track_metadata"];
    let info = &meta["additional_info"];
    let mapping = &meta["mbid_mapping"];
    let release = mbid(&info["release_mbid"])
        .or_else(|| mbid(&mapping["caa_release_mbid"]))
        .or_else(|| mbid(&mapping["release_mbid"]));
    let recording = mbid(&info["recording_mbid"]).or_else(|| mbid(&mapping["recording_mbid"]));
    Some(Track {
        title: text(&meta["track_name"])?,
        artist: text(&meta["artist_name"])?,
        album: text(&meta["release_name"]),
        cover: release.map(|id| format!("https://coverartarchive.org/release/{id}/front-500")),
        link: web_address(&info["origin_url"])
            .or_else(|| recording.map(|id| format!("https://musicbrainz.org/recording/{id}"))),
    })
}

/// The activity for `track`, playing since `since` (Unix milliseconds),
/// with its cover as Discord's proxy named it.
pub(crate) fn activity(service: u8, track: &Track, since: u64, cover: Option<&str>) -> Value {
    let clip = crate::spotify::clip;
    let name = if service == LISTENBRAINZ {
        "ListenBrainz"
    } else {
        "Last.fm"
    };
    let mut activity = json!({
        "type": 2,
        "name": name,
        "application_id": crate::custom_activity::PICTURES_APP,
        "details": clip(&track.title),
        "state": clip(&track.artist),
        "timestamps": {"start": since},
    });
    let mut assets = json!({});
    if let Some(cover) = cover {
        assets["large_image"] = json!(cover);
    }
    if let Some(album) = &track.album {
        assets["large_text"] = json!(clip(album));
    }
    if assets.as_object().is_some_and(|assets| !assets.is_empty()) {
        activity["assets"] = assets;
    }
    if let Some(link) = &track.link {
        activity["buttons"] = json!(["Open song"]);
        activity["metadata"] = json!({"button_urls": [link]});
    }
    activity
}

/// Gives the music to share: Spotify's or the one the service says, as
/// the settings put them, until the receiver goes.
pub(crate) fn start(
    api: Arc<Api>,
    spotify: watch::Receiver<Activity>,
) -> watch::Receiver<Activity> {
    let (shown, receiver) = watch::channel(spotify.borrow().clone());
    let (heard, heard_rx) = watch::channel(None);
    // A test server doesn't stand in for Last.fm, so nothing reaches it.
    if client::test_server().is_none() {
        tokio::spawn(follow(api, CHOSEN.subscribe(), heard));
    }
    tokio::spawn(choose(spotify, heard_rx, CHOSEN.subscribe(), shown));
    receiver
}

async fn choose(
    mut spotify: watch::Receiver<Activity>,
    mut heard: watch::Receiver<Activity>,
    mut chosen: watch::Receiver<Option<MusicPresence>>,
    shown: watch::Sender<Activity>,
) {
    let (mut spotify_open, mut heard_open, mut chosen_open) = (true, true, true);
    loop {
        let spotify_first = chosen
            .borrow_and_update()
            .as_ref()
            .is_none_or(|chosen| chosen.spotify_first);
        let from_spotify = spotify_open
            .then(|| spotify.borrow_and_update().clone())
            .flatten();
        let from_service = heard_open
            .then(|| heard.borrow_and_update().clone())
            .flatten();
        let next = if spotify_first {
            from_spotify.or(from_service)
        } else {
            from_service.or(from_spotify)
        };
        shown.send_if_modified(|old| {
            let changed = *old != next;
            *old = next;
            changed
        });
        tokio::select! {
            () = shown.closed() => return,
            result = spotify.changed(), if spotify_open => spotify_open = result.is_ok(),
            result = heard.changed(), if heard_open => heard_open = result.is_ok(),
            result = chosen.changed(), if chosen_open => chosen_open = result.is_ok(),
        }
    }
}

/// Asks the service chosen what plays, every [`POLL`] while it's on.
async fn follow(
    api: Arc<Api>,
    mut chosen: watch::Receiver<Option<MusicPresence>>,
    heard: watch::Sender<Activity>,
) {
    let mut http = None;
    // The song shown and its activity.
    let mut last: Option<(Track, Arc<Value>)> = None;
    loop {
        let settings = chosen.borrow_and_update().clone();
        let polling = settings.is_some();
        match settings {
            Some(settings) => {
                if http.is_none() {
                    match http_client() {
                        Ok(client) => http = Some(client),
                        Err(error) => {
                            tracing::warn!(%error, "Music Rich Presence can't ask its service");
                            return;
                        }
                    }
                }
                let Some(client) = http.as_ref() else { return };
                match now_playing(client, &settings).await {
                    Ok(Some(track)) => {
                        if last.as_ref().is_none_or(|(shown, _)| *shown != track) {
                            let cover = match &track.cover {
                                Some(address) => external(&api, address).await,
                                None => None,
                            };
                            let since = crate::service::now_ms();
                            let value = activity(settings.service, &track, since, cover.as_deref());
                            last = Some((track, Arc::new(value)));
                        }
                        show(&heard, last.as_ref().map(|(_, value)| value.clone()));
                    }
                    Ok(None) => {
                        last = None;
                        show(&heard, None);
                    }
                    // What shows stays until the service answers again.
                    Err(error) => tracing::warn!(%error, "Music Rich Presence: no answer"),
                }
            }
            None => {
                last = None;
                show(&heard, None);
            }
        }
        tokio::select! {
            () = heard.closed() => return,
            result = chosen.changed() => if result.is_err() { return },
            () = tokio::time::sleep(POLL), if polling => {}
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

/// A client of its own, so that Discord's cookies and login never reach
/// the service.
fn http_client() -> reqwest::Result<Client> {
    crate::net::configure(Client::builder())
        .user_agent(concat!("BACKCORD/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(TIMEOUT)
        .timeout(TIMEOUT)
        .build()
}

/// The JSON `request` is answered with. Its address may hold a key or a
/// password (Last.fm's, Navidrome's) and the errors go to the log, so they
/// come without it.
pub(crate) async fn answer_to(request: reqwest::RequestBuilder) -> Result<Value> {
    let answer = async { request.send().await?.error_for_status() }
        .await
        .map_err(reqwest::Error::without_url)?;
    let body = crate::file_fetch::read(answer, crate::file_fetch::ANSWER).await?;
    serde_json::from_slice(&body).context("not JSON")
}

async fn now_playing(http: &Client, settings: &MusicPresence) -> Result<Option<Track>> {
    let user = settings.username.trim();
    let url = if settings.service == LISTENBRAINZ {
        let mut url = Url::parse("https://api.listenbrainz.org/1/user/")?;
        url.path_segments_mut()
            .map_err(|()| anyhow::anyhow!("not a base"))?
            .pop_if_empty()
            .push(user)
            .push("playing-now");
        url
    } else {
        Url::parse_with_params(
            "https://ws.audioscrobbler.com/2.0/",
            [
                ("method", "user.getrecenttracks"),
                ("user", user),
                ("api_key", settings.api_key.trim()),
                ("format", "json"),
                ("limit", "1"),
            ],
        )?
    };
    let answer = answer_to(http.get(url)).await?;
    Ok(if settings.service == LISTENBRAINZ {
        listenbrainz_now(&answer)
    } else {
        lastfm_now(&answer)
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
            tracing::warn!(%error, "Music Rich Presence: the cover couldn't be had");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_fm_gives_the_song_playing_now() {
        let mut answer = json!({"recenttracks": {"track": [{
            "@attr": {"nowplaying": "true"},
            "name": "Song",
            "artist": {"#text": "Artist"},
            "album": {"#text": "Album"},
            "url": "https://www.last.fm/music/Artist/_/Song",
            "image": [
                {"size": "small", "#text": "https://lastfm.freetls.fastly.net/i/u/34s/a.png"},
                {"size": "extralarge", "#text": "https://lastfm.freetls.fastly.net/i/u/300x300/a.png"}
            ]
        }]}});
        let track = lastfm_now(&answer).expect("a song");
        assert_eq!(track.title, "Song");
        assert_eq!(track.artist, "Artist");
        assert_eq!(track.album.as_deref(), Some("Album"));
        assert_eq!(
            track.cover.as_deref(),
            Some("https://lastfm.freetls.fastly.net/i/u/300x300/a.png")
        );
        assert_eq!(
            track.link.as_deref(),
            Some("https://www.last.fm/music/Artist/_/Song")
        );
        // Last.fm's blank cover is none.
        answer["recenttracks"]["track"][0]["image"][1]["#text"] = json!(format!(
            "https://lastfm.freetls.fastly.net/i/u/300x300/{LASTFM_BLANK}.png"
        ));
        assert_eq!(lastfm_now(&answer).unwrap().cover, None);
        // The last song heard, no longer playing, is nothing.
        answer["recenttracks"]["track"][0]["@attr"] = json!(null);
        assert_eq!(lastfm_now(&answer), None);
        assert_eq!(lastfm_now(&json!({"error": 10})), None);
    }

    #[test]
    fn listenbrainz_gives_the_song_playing_now() {
        let release = "0b5e8d3c-3a4e-4b8e-9c55-123456789abc";
        let answer = json!({"payload": {"playing_now": true, "listens": [{"track_metadata": {
            "track_name": "Song",
            "artist_name": "Artist",
            "release_name": "Album",
            "additional_info": {"release_mbid": release, "recording_mbid": "nope"}
        }}]}});
        let track = listenbrainz_now(&answer).expect("a song");
        assert_eq!(track.title, "Song");
        assert_eq!(
            track.cover,
            Some(format!(
                "https://coverartarchive.org/release/{release}/front-500"
            ))
        );
        assert_eq!(track.link, None, "not an id");
        let nothing = json!({"payload": {"playing_now": true, "listens": [], "count": 0}});
        assert_eq!(listenbrainz_now(&nothing), None);
    }

    #[test]
    fn the_song_shows_as_listening_with_its_cover_and_button() {
        let track = Track {
            title: "Song".into(),
            artist: "Artist".into(),
            album: Some("Album".into()),
            cover: Some("https://example.com/a.png".into()),
            link: Some("https://example.com/song".into()),
        };
        let value = activity(LASTFM, &track, 5, Some("mp:external/a"));
        assert_eq!(value["type"], 2);
        assert_eq!(value["name"], "Last.fm");
        assert_eq!(value["details"], "Song");
        assert_eq!(value["state"], "Artist");
        assert_eq!(value["timestamps"]["start"], 5);
        assert_eq!(value["assets"]["large_image"], "mp:external/a");
        assert_eq!(value["assets"]["large_text"], "Album");
        assert_eq!(
            value["metadata"]["button_urls"],
            json!(["https://example.com/song"])
        );
        let shown = crate::activity::activities(&json!([value]));
        assert_eq!(shown.len(), 1);
        let bare = Track {
            album: None,
            cover: None,
            link: None,
            ..track
        };
        let value = activity(LISTENBRAINZ, &bare, 5, None);
        assert_eq!(value["name"], "ListenBrainz");
        assert!(value.get("assets").is_none() && value.get("buttons").is_none());
    }

    #[test]
    fn last_fm_needs_a_key_and_listenbrainz_only_a_name() {
        let mut settings = MusicPresence {
            username: "someone".into(),
            ..Default::default()
        };
        assert!(
            settings.spotify_first,
            "Spotify goes first unless turned off"
        );
        assert!(!settings.ready());
        settings.api_key = "key".into();
        assert!(settings.ready());
        settings.service = LISTENBRAINZ;
        settings.api_key.clear();
        assert!(settings.ready());
        settings.username = " ".into();
        assert!(!settings.ready());
    }

    #[tokio::test]
    async fn an_answer_without_end_is_an_error_not_all_the_memory() {
        use crate::file_fetch::{endless, ends};
        let error = ends(answer_to(endless("200 OK").await)).await.unwrap_err();
        assert_eq!(error.to_string(), "the answer is too large");
    }

    #[tokio::test]
    async fn a_refused_ask_never_names_the_key() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!(
            "http://{}/2.0/?api_key=s3cretkey",
            server.local_addr().unwrap()
        );
        tokio::spawn(async move {
            let (mut asked, _) = server.accept().await.unwrap();
            let mut head = [0; 4096];
            assert!(asked.read(&mut head).await.unwrap() > 0);
            asked
                .write_all(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
        });
        let http = Client::builder().no_proxy().build().unwrap();
        let error = answer_to(http.get(address)).await.unwrap_err();
        let said = format!("{error:#} {error:?}");
        assert!(said.contains("403"), "{said}");
        assert!(!said.contains("s3cretkey"), "{said}");
    }

    #[tokio::test]
    async fn spotify_goes_first_unless_turned_off() {
        let (spotify, spotify_rx) = watch::channel(None);
        let (heard, heard_rx) = watch::channel(None);
        let (chosen, chosen_rx) = watch::channel(None);
        let (shown, mut music) = watch::channel(None);
        let worker = tokio::spawn(choose(spotify_rx, heard_rx, chosen_rx, shown));
        let song = Arc::new(json!({"type": 2, "name": "Spotify"}));
        let scrobbled = Arc::new(json!({"type": 2, "name": "Last.fm"}));
        heard.send_replace(Some(scrobbled.clone()));
        music.changed().await.unwrap();
        assert_eq!(music.borrow_and_update().as_ref(), Some(&scrobbled));
        spotify.send_replace(Some(song.clone()));
        music.changed().await.unwrap();
        assert_eq!(music.borrow_and_update().as_ref(), Some(&song));
        chosen.send_replace(Some(MusicPresence {
            spotify_first: false,
            ..Default::default()
        }));
        music.changed().await.unwrap();
        assert_eq!(music.borrow_and_update().as_ref(), Some(&scrobbled));
        heard.send_replace(None);
        music.changed().await.unwrap();
        assert_eq!(music.borrow_and_update().as_ref(), Some(&song));
        drop(music);
        worker.await.unwrap();
    }
}
