//! What the integrations of `settings/pages/outside_services_page.rs` do: Anime and
//! Manga Search asks Kitsu or MyAnimeList (through Jikan) for a title and
//! keeps what came for its dialog; Aurora RGB Lighting posts the account's
//! state to Project Aurora on this PC as it changes; DM by User ID opens
//! the DM with whoever has the id written.

use std::time::Duration;

use backcord_core::application::{Action, AppState, Navigation, network_id};
use backcord_iced_kit::i18n::{t, tr};
use iced::{Subscription, Task};

use crate::app::{App, Message};
use crate::layout::Prefs;
use crate::lists_seen::{RoomsKey, rooms_key};
use crate::settings::outside_services_page::{self as plugins, OutsideServices};

/// What Anime and Manga Search's dialog says of the last search and what
/// it found, and what Aurora's says of the last send: for the moment only.
pub const ANIME_SAID: &str = "~anime_said";
pub const ANIME_FOUND: &str = "~anime_found";
pub const AURORA_SAID: &str = "~aurora_said";
/// The text Image Text (OCR) last read, for its dialog, and how much of
/// it the notice shows.
pub const OCR_TEXT: &str = "~ocr_text";
const OCR_SHOWN: usize = 80;
/// Music Previews: the link whose preview plays, and the one asked for.
pub const PREVIEW_PLAYING: &str = "~preview_playing";
pub const PREVIEW_LOADING: &str = "~preview_loading";
/// The most titles a search shows, and the most of a synopsis.
const ANIME_MOST: usize = 5;
const SYNOPSIS_MOST: usize = 400;
/// Aurora's port unless set otherwise, as AuroraGSI has it.
pub const AURORA_PORT: u16 = 9088;

/// What Anime and Manga Search looks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Anime,
    /// Manga and light novels: both sites list them together.
    Manga,
}

/// A title found: its name, its facts in a line, the start of its
/// synopsis, and its page.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Found {
    pub title: String,
    pub facts: String,
    pub synopsis: String,
    pub link: String,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Anime and Manga Search: Search, and what came.
    AnimeSearch(Kind),
    AnimeCame(Result<Vec<Found>, String>),
    /// Words to the clipboard.
    Copy(String),
    /// A token or a password to it.
    CopySecret(String),
    /// Aurora took the state, or didn't; the wait after it didn't is over.
    AuroraSent(Result<(), String>),
    AuroraRetry,
    /// DM by User ID's Open DM.
    OpenDm,
    /// Image Text (OCR): the text read of a picture, or why not.
    OcrCame(Result<String, String>),
    /// Music Previews: a link's button pressed; its preview, downloaded;
    /// and the clock that sees it end.
    PreviewToggle(String),
    PreviewCame(String, Result<std::sync::Arc<[u8]>, String>),
    PreviewTick,
    /// MCP Server: a request from a program on this PC.
    Mcp(crate::mcp_server::Ask),
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// Anime and Manga Search is asking.
    anime_asking: bool,
    /// Aurora: the port and state last sent, and a send under way.
    aurora: Option<(u16, String)>,
    aurora_sending: bool,
    /// What Aurora is told of all the rooms, and what it was counted from.
    aurora_marks: Option<(RoomsKey, Navigation, Marks)>,
    /// Image Text (OCR) is reading a picture.
    ocr_reading: bool,
}

fn on(prefs: &Prefs, plugin: OutsideServices) -> bool {
    plugins::is_on(prefs, plugin)
}

/// Their clocks and listeners, while on.
pub fn subscriptions(app: &App) -> Vec<Subscription<Message>> {
    let mut subscriptions = Vec::new();
    let prefs = &app.layout.prefs;
    let token = plugins::text_of(prefs, plugins::MCP_TOKEN)
        .trim()
        .to_owned();
    if on(prefs, OutsideServices::Mcp)
        && crate::settings::tool_plugins::listens_with(&token)
        && !crate::chatwin::is_child()
    {
        subscriptions.push(
            Subscription::run_with((mcp_port(prefs), token), |(port, token)| {
                crate::mcp_server::listen(*port, token.clone())
            })
            .map(|ask| Message::OutsideServices(Event::Mcp(ask))),
        );
    }
    if !plugins::text_of(&app.layout.prefs, PREVIEW_PLAYING).is_empty() {
        subscriptions.push(preview_ends());
    }
    subscriptions
}

/// Looks twice a second whether the preview playing ended, and wakes the
/// window only then: its button is Play again. Turned off as one plays,
/// [`sync`] stops it.
pub(crate) fn preview_ends() -> Subscription<Message> {
    iced::time::every(Duration::from_millis(500)).filter_map(|_| {
        (!backcord_core::music_preview::playing())
            .then_some(Message::OutsideServices(Event::PreviewTick))
    })
}

fn say(app: &mut App, key: &str, words: String) {
    app.layout.prefs.mq4_text.insert(key.to_owned(), words);
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::AnimeSearch(kind) => {
            let prefs = &app.layout.prefs;
            let query = plugins::text_of(prefs, plugins::ANIME_QUERY)
                .trim()
                .to_owned();
            if !on(prefs, OutsideServices::AnimeSearch)
                || app.outside_services.anime_asking
                || query.is_empty()
            {
                return Task::none();
            }
            let mal = plugins::text_of(prefs, plugins::ANIME_SOURCE) == "mal";
            app.outside_services.anime_asking = true;
            say(app, ANIME_SAID, tr("Searching…").to_owned());
            Task::perform(
                async move {
                    let body = backcord_core::backcord_discord::plugin_fetch::get(anime_address(
                        kind, mal, &query,
                    ))
                    .await?;
                    if mal {
                        jikan_found(&body)
                    } else {
                        kitsu_found(&body)
                    }
                },
                |came| Message::OutsideServices(Event::AnimeCame(came)),
            )
        }
        Event::AnimeCame(came) => {
            app.outside_services.anime_asking = false;
            let (said, found) = match came {
                Ok(found) if found.is_empty() => (tr("Nothing found.").to_owned(), found),
                Ok(found) => (String::new(), found),
                Err(error) => (t(error), Vec::new()),
            };
            say(app, ANIME_SAID, said);
            say(
                app,
                ANIME_FOUND,
                serde_json::to_string(&found).unwrap_or_default(),
            );
            Task::none()
        }
        Event::Copy(words) => iced::clipboard::write(words),
        Event::CopySecret(words) => crate::copy_secret(words),
        Event::AuroraSent(sent) => {
            let said = match sent {
                Ok(()) => "Aurora took it.".to_owned(),
                Err(error) => {
                    say(app, AURORA_SAID, error);
                    return aurora_failed(&mut app.outside_services);
                }
            };
            app.outside_services.aurora_sending = false;
            say(app, AURORA_SAID, said);
            // What changed meanwhile goes now.
            aurora_sync(app)
        }
        Event::AuroraRetry => {
            app.outside_services.aurora_sending = false;
            aurora_sync(app)
        }
        Event::OcrCame(came) => {
            app.outside_services.ocr_reading = false;
            let (notice, copied) = match came {
                Ok(text) if text.is_empty() => {
                    (tr("No text was found in the image.").to_owned(), None)
                }
                Ok(text) => {
                    let start: String = text.chars().take(OCR_SHOWN).collect();
                    let start = start.replace('\n', " ");
                    (t(format!("Text copied: {start}")), Some(text))
                }
                Err(error) => (t(error), None),
            };
            app.client.dispatch(Action::Notice(notice));
            let copy = match copied {
                Some(text) => {
                    say(app, OCR_TEXT, text.clone());
                    iced::clipboard::write(text)
                }
                None => Task::none(),
            };
            Task::batch([app.sync(), copy])
        }
        Event::PreviewToggle(link) => {
            let prefs = &app.layout.prefs;
            let playing = plugins::text_of(prefs, PREVIEW_PLAYING) == link;
            let loading = plugins::text_of(prefs, PREVIEW_LOADING) == link;
            backcord_core::music_preview::stop();
            app.layout.prefs.mq4_text.remove(PREVIEW_PLAYING);
            app.layout.prefs.mq4_text.remove(PREVIEW_LOADING);
            if playing || loading || !on(&app.layout.prefs, OutsideServices::MusicPreview) {
                return Task::none();
            }
            say(app, PREVIEW_LOADING, link.clone());
            Task::perform(crate::music_previews::fetch(link.clone()), move |came| {
                Message::OutsideServices(Event::PreviewCame(link, came))
            })
        }
        Event::PreviewCame(link, came) => {
            // Another was asked for meanwhile, or this one stopped.
            if plugins::text_of(&app.layout.prefs, PREVIEW_LOADING) != link {
                return Task::none();
            }
            app.layout.prefs.mq4_text.remove(PREVIEW_LOADING);
            match came {
                Ok(preview) if on(&app.layout.prefs, OutsideServices::MusicPreview) => {
                    let volume = app.layout.audio_volume.unwrap_or(1.0);
                    let speaker = app.client.state().voice.speaker.clone();
                    backcord_core::music_preview::play(preview, volume, speaker.as_deref());
                    say(app, PREVIEW_PLAYING, link);
                    Task::none()
                }
                Ok(_) => Task::none(),
                Err(error) => {
                    app.client.dispatch(Action::Notice(t(error)));
                    app.sync()
                }
            }
        }
        Event::PreviewTick => {
            // Turned off as one plays: its Stop button is gone, so it stops.
            if !on(&app.layout.prefs, OutsideServices::MusicPreview) {
                backcord_core::music_preview::stop();
            }
            if !backcord_core::music_preview::playing() {
                app.layout.prefs.mq4_text.remove(PREVIEW_PLAYING);
            }
            Task::none()
        }
        Event::Mcp(ask) => {
            if !on(&app.layout.prefs, OutsideServices::Mcp) {
                ask.answer(None);
                return Task::none();
            }
            // Told of a failure already, the agent may have asked again: done
            // now as well, a message would go twice.
            if !ask.waits() {
                return Task::none();
            }
            // App Lock: an agent reads and does nothing either.
            if app.lock.locked {
                let answers = ask.request.get("id").is_some_and(|id| !id.is_null());
                ask.answer(
                    answers
                        .then(|| crate::mcp_server::refused(&ask.request, "BACKCORD is locked.")),
                );
                return Task::none();
            }
            let (mut answer, mut acts) =
                crate::mcp_server::answer(app.client.state(), &ask.request);
            // Secret Guard: an agent's message with what seems a secret in
            // it isn't sent, and the agent is told so.
            let refused = acts.iter().find_map(|act| match act {
                Action::ReplyFromNotification { text, .. } => {
                    crate::sendguard::unasked_refusal(&app.layout.prefs, text)
                }
                _ => None,
            });
            if let Some(why) = refused {
                acts.clear();
                answer = Some(crate::mcp_server::refused(&ask.request, why));
            }
            let acted = !acts.is_empty();
            for act in acts {
                app.client.dispatch(act);
            }
            ask.answer(answer);
            if acted { app.sync() } else { Task::none() }
        }
        Event::OpenDm => {
            let prefs = &app.layout.prefs;
            let Some(id) = user_id(plugins::text_of(prefs, plugins::DM_ID)) else {
                app.client.dispatch(Action::Notice(
                    tr("A user ID is 17 to 20 digits.").to_owned(),
                ));
                return app.sync();
            };
            if !on(prefs, OutsideServices::DmById) {
                return Task::none();
            }
            app.client.dispatch(Action::MessageById(id));
            app.layout.prefs.mq4_text.remove(plugins::DM_ID);
            Task::batch([
                app.sync(),
                Task::done(Message::Settings(crate::settings::Event::Close)),
            ])
        }
    }
}

/// After each change: what they follow of the app's state.
pub fn sync(app: &mut App) -> Task<Message> {
    backcord_core::backcord_discord::botlogin::list_dms(on(
        &app.layout.prefs,
        OutsideServices::DmById,
    ));
    backcord_core::backcord_discord::own_activity::stream_deck(
        on(&app.layout.prefs, OutsideServices::StreamDeck) && !crate::chatwin::is_child(),
    );
    // Off, a preview has no Stop: it stops with the switch.
    if !on(&app.layout.prefs, OutsideServices::MusicPreview) {
        let texts = &mut app.layout.prefs.mq4_text;
        let loading = texts.remove(PREVIEW_LOADING).is_some();
        if texts.remove(PREVIEW_PLAYING).is_some() || loading {
            backcord_core::music_preview::stop();
        }
    }
    aurora_sync(app)
}

// Anime and Manga Search.

/// Where a search is asked: Kitsu's API, or Jikan's, which reads
/// MyAnimeList without a key.
pub fn anime_address(kind: Kind, mal: bool, query: &str) -> String {
    let what = match kind {
        Kind::Anime => "anime",
        Kind::Manga => "manga",
    };
    let query = crate::browser::url_part(query);
    if mal {
        format!("https://api.jikan.moe/v4/{what}?q={query}&limit={ANIME_MOST}&sfw=true")
    } else {
        format!(
            "https://kitsu.app/api/edge/{what}?filter%5Btext%5D={query}&page%5Blimit%5D={ANIME_MOST}"
        )
    }
}

/// The start of a synopsis, in one paragraph.
fn synopsis(words: &str) -> String {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().count() <= SYNOPSIS_MOST {
        return words;
    }
    let mut cut: String = words.chars().take(SYNOPSIS_MOST).collect();
    cut.push('…');
    cut
}

/// A title's facts in a line, those known.
fn facts(parts: &[Option<String>]) -> String {
    parts
        .iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" · ")
}

/// How many of something, such as "28 episodes".
fn count(value: &serde_json::Value, what: &str) -> Option<String> {
    let count = value.as_u64().filter(|count| *count > 0)?;
    Some(t(format!("{count} {what}")))
}

/// The titles of Kitsu's answer.
pub fn kitsu_found(body: &[u8]) -> Result<Vec<Found>, String> {
    let unread = || "Kitsu's answer couldn't be read.".to_owned();
    let answer: serde_json::Value = serde_json::from_slice(body).map_err(|_| unread())?;
    let listed = answer["data"].as_array().ok_or_else(unread)?;
    Ok(listed
        .iter()
        .filter_map(|entry| {
            let about = &entry["attributes"];
            let words = |key: &str| about[key].as_str().map(str::to_owned);
            let kind = entry["type"].as_str()?;
            let dates = match (words("startDate"), words("endDate")) {
                (Some(start), Some(end)) if start != end => Some(format!("{start} – {end}")),
                (Some(start), _) => Some(start),
                _ => None,
            };
            Some(Found {
                title: words("canonicalTitle")?,
                facts: facts(&[
                    words("subtype"),
                    count(&about["episodeCount"], "episodes"),
                    count(&about["chapterCount"], "chapters"),
                    count(&about["volumeCount"], "volumes"),
                    words("status"),
                    words("averageRating").map(|rating| format!("★ {rating}%")),
                    dates,
                ]),
                synopsis: synopsis(about["synopsis"].as_str().unwrap_or_default()),
                link: format!("https://kitsu.app/{kind}/{}", words("slug")?),
            })
        })
        .collect())
}

/// The titles of Jikan's answer, which are MyAnimeList's.
pub fn jikan_found(body: &[u8]) -> Result<Vec<Found>, String> {
    let unread = || "MyAnimeList's answer couldn't be read.".to_owned();
    let answer: serde_json::Value = serde_json::from_slice(body).map_err(|_| unread())?;
    let listed = answer["data"].as_array().ok_or_else(unread)?;
    Ok(listed
        .iter()
        .filter_map(|entry| {
            let words = |key: &str| entry[key].as_str().map(str::to_owned);
            let dates = ["aired", "published"]
                .iter()
                .find_map(|key| entry[*key]["string"].as_str().map(str::to_owned));
            Some(Found {
                title: words("title")?,
                facts: facts(&[
                    words("type"),
                    count(&entry["episodes"], "episodes"),
                    count(&entry["chapters"], "chapters"),
                    count(&entry["volumes"], "volumes"),
                    words("status"),
                    entry["score"]
                        .as_f64()
                        .filter(|score| *score > 0.0)
                        .map(|score| format!("★ {score:.2}")),
                    dates,
                ]),
                synopsis: synopsis(entry["synopsis"].as_str().unwrap_or_default()),
                link: words("url").filter(|link| link.starts_with("https://"))?,
            })
        })
        .collect())
}

/// What the last search found, for the dialog.
pub fn anime_found(prefs: &Prefs) -> Vec<Found> {
    serde_json::from_str(plugins::text_of(prefs, ANIME_FOUND)).unwrap_or_default()
}

// Aurora RGB Lighting.

/// What Aurora is told of all the rooms: whether one in the place open has a
/// mention or, not muted, an unread message, and whether someone calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Marks {
    mentions: bool,
    unread: bool,
    called: bool,
}

impl Marks {
    /// Those of `state`, in one pass over its rooms. Which are in the place
    /// open is what [`AppState::in_scope`] says, its server found once.
    fn of(state: &AppState) -> Self {
        let mut marks = Self::default();
        let channels: std::collections::HashSet<&str> = match &state.navigation {
            Navigation::DirectMessages => Default::default(),
            Navigation::Server(id) => state
                .servers
                .iter()
                .filter(|server| server.id == *id)
                .flat_map(|server| server.channels.iter().map(String::as_str))
                .collect(),
            Navigation::Favorites => state.favorite_ids(),
        };
        let listed = |room: &backcord_core::chat::ChatRoom| match &state.navigation {
            Navigation::DirectMessages => room.direct,
            Navigation::Server(_) => !room.direct && channels.contains(room.id.as_str()),
            Navigation::Favorites => channels.contains(network_id(&room.id)),
        };
        for room in &state.rooms {
            marks.called |= room.incoming;
            let mentions = !marks.mentions && room.mentions > 0;
            let unread = !marks.unread && room.unread > 0 && !room.muted;
            if (mentions || unread) && listed(room) {
                marks.mentions |= mentions;
                marks.unread |= unread;
            }
        }
        marks
    }
}

/// The [`Marks`] of `state`, counted again once its rooms, servers or
/// favorites change, or another place is open.
fn aurora_marks(kept: &mut Option<(RoomsKey, Navigation, Marks)>, state: &AppState) -> Marks {
    let key = rooms_key(state);
    if let Some((rooms, navigation, marks)) = kept
        && *rooms == key
        && *navigation == state.navigation
    {
        return *marks;
    }
    let marks = Marks::of(state);
    *kept = Some((key, state.navigation.clone(), marks));
    marks
}

/// The account's state as AuroraGSI tells it to Aurora.
fn aurora_json(state: &AppState, marks: Marks) -> String {
    use serde_json::{Value, json};
    let nowhere = || json!({"id": -1, "name": "", "type": -1});
    let place = |id: &str, name: &str, voice: bool| -> (Value, Option<String>) {
        let parsed = backcord_core::discord::parse_room(id);
        let server = parsed
            .map(|(server, _)| server)
            .filter(|server| *server != backcord_core::discord::DM_GUILD);
        let kind = match (server.is_some(), voice) {
            (true, true) => 2,
            (true, false) => 0,
            (false, _) => 1,
        };
        let channel = parsed.map_or(id, |(_, channel)| channel);
        (
            json!({"id": channel, "name": name, "type": kind}),
            server.map(str::to_owned),
        )
    };
    let (text, server) = state.selected_room().map_or_else(
        || (nowhere(), None),
        |room| place(&room.id, &room.name, false),
    );
    let guild = server
        .and_then(|id| {
            let name = state
                .servers
                .iter()
                .find(|server| server.id == id)
                .map(|server| server.name.clone())?;
            Some(json!({"id": id, "name": name}))
        })
        .unwrap_or_else(|| json!({"id": -1, "name": ""}));
    let call = &state.voice;
    let voice = call
        .room
        .as_deref()
        .filter(|_| call.active())
        .map_or_else(nowhere, |id| place(id, &call.name, true).0);
    json!({
        "provider": {"name": "discord", "appid": -1},
        "user": {
            "id": state.discord_user.as_deref().map_or(json!(-1), |id| json!(id)),
            "status": state.discord_presence.as_deref().unwrap_or("online"),
            "self_mute": call.muted,
            "self_deafen": call.deafened,
            "mentions": marks.mentions,
            "unread_messages": marks.unread,
            "being_called": marks.called,
        },
        "guild": guild,
        "text": text,
        "voice": voice,
    })
    .to_string()
}

/// Aurora's port as set, or its own.
pub fn aurora_port(prefs: &Prefs) -> u16 {
    plugins::text_of(prefs, plugins::AURORA_PORT)
        .trim()
        .parse()
        .ok()
        .filter(|port| *port != 0)
        .unwrap_or(AURORA_PORT)
}

/// Posts `body` to Aurora's listener on this PC.
async fn aurora_post(port: u16, body: String) -> Result<(), String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let post = async {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await?;
        let head = format!(
            "POST / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(body.as_bytes()).await?;
        // Its answer says nothing BACKCORD uses; read so the post isn't cut.
        let mut answer = Vec::new();
        (&mut stream).take(4096).read_to_end(&mut answer).await.ok();
        std::io::Result::Ok(())
    };
    match tokio::time::timeout(Duration::from_secs(3), post).await {
        Ok(Ok(())) => Ok(()),
        _ => Err("Aurora isn't answering on this port.".to_owned()),
    }
}

/// After each change: posts the state again when what Aurora is told of
/// it changed, from the main window of a real account. One post at a
/// time; what changes meanwhile goes after it.
fn aurora_sync(app: &mut App) -> Task<Message> {
    if !on(&app.layout.prefs, OutsideServices::Aurora) {
        app.outside_services.aurora = None;
        app.outside_services.aurora_marks = None;
        return Task::none();
    }
    if app.outside_services.aurora_sending
        || crate::chatwin::is_child()
        || app.client.state().preview
    {
        return Task::none();
    }
    let port = aurora_port(&app.layout.prefs);
    let marks = aurora_marks(&mut app.outside_services.aurora_marks, app.client.state());
    let json = aurora_json(app.client.state(), marks);
    if app
        .outside_services
        .aurora
        .as_ref()
        .is_some_and(|(at, sent)| *at == port && *sent == json)
    {
        return Task::none();
    }
    app.outside_services.aurora = Some((port, json.clone()));
    app.outside_services.aurora_sending = true;
    Task::perform(aurora_post(port, json), |sent| {
        Message::OutsideServices(Event::AuroraSent(sent))
    })
}

/// Aurora didn't take the state: it isn't noted as sent, and it's sent
/// again after [`AURORA_RETRY`], which may find Aurora started since. No
/// other post goes meanwhile.
fn aurora_failed(state: &mut State) -> Task<Message> {
    state.aurora = None;
    state.aurora_sending = true;
    // The timer is made on the runtime, as the task runs.
    Task::perform(async { tokio::time::sleep(AURORA_RETRY).await }, |()| {
        Message::OutsideServices(Event::AuroraRetry)
    })
}

/// How long Aurora's state waits to be sent again after a send failed.
const AURORA_RETRY: Duration = Duration::from_secs(15);

// Image Text (OCR).

/// Read Text in a picture's menu, with the plugin on.
pub fn ocr_row(prefs: &Prefs, rows: &mut Vec<crate::menus::MenuRow>, index: usize, video: bool) {
    if on(prefs, OutsideServices::Ocr) && !video {
        rows.push(
            crate::menus::MenuRow::new(
                crate::menus::MenuAct::OutsideServicesReadText,
                tr("Copy Text in Image"),
                crate::pictures::Icon::Image,
            )
            .key(index.to_string()),
        );
    }
}

/// Reads the text of the picture `index` of the message `item`: the
/// file itself, asked of where the message has it with nothing of the
/// account, or else the picture as BACKCORD shows it.
pub fn ocr_start(app: &mut App, item: &str, index: usize) -> Task<Message> {
    let prefs = &app.layout.prefs;
    if !on(prefs, OutsideServices::Ocr) || app.outside_services.ocr_reading {
        return Task::none();
    }
    let state = app.client.state();
    let Some(attachment) = state
        .message(item)
        .and_then(|message| message.attachments.get(index))
    else {
        return Task::none();
    };
    let shown = state
        .viewer
        .as_ref()
        .filter(|viewer| viewer.item == item)
        .and_then(|viewer| match viewer.pictures.get(&index) {
            Some(Some(Ok(picture))) => Some(picture.clone()),
            _ => None,
        })
        .or_else(|| attachment.preview.clone());
    let address = attachment
        .url
        .as_deref()
        .filter(|url| url.starts_with("https://") && !state.preview)
        .map(str::to_owned);
    let language = plugins::text_of(prefs, plugins::OCR_LANGUAGE)
        .trim()
        .to_owned();
    app.outside_services.ocr_reading = true;
    app.client
        .dispatch(Action::Notice(tr("Reading the image's text…").to_owned()));
    let read = Task::perform(
        async move {
            let file = match address {
                Some(address) => backcord_core::backcord_discord::plugin_fetch::get(address)
                    .await
                    .ok(),
                None => None,
            };
            tokio::task::spawn_blocking(move || ocr_read(file, shown.as_deref(), &language))
                .await
                .unwrap_or_else(|_| Err("The text reader stopped.".to_owned()))
        },
        |came| Message::OutsideServices(Event::OcrCame(came)),
    );
    Task::batch([app.sync(), read])
}

/// The text of a picture, from its `file` as downloaded or, failing
/// that, from its pixels as `shown`: each written to the temporary folder
/// for the reader and removed after.
fn ocr_read(
    file: Option<Vec<u8>>,
    shown: Option<&backcord_core::chat::Picture>,
    language: &str,
) -> Result<String, String> {
    let beside = std::env::temp_dir().join(format!(
        "backcord-ocr-{}-{}",
        std::process::id(),
        backcord_core::clock::now_ms()
    ));
    let mut text = Err("The image isn't loaded yet.".to_owned());
    if let Some(bytes) = file
        && let Some(extension) = crate::image_text::extension(&bytes)
    {
        let path = beside.with_extension(extension);
        if std::fs::write(&path, &bytes).is_ok() {
            text = crate::image_text::read(&path, language);
            std::fs::remove_file(&path).ok();
        }
    }
    if text.is_err()
        && let Some(picture) = shown
    {
        let path = beside.with_extension("png");
        let saved = image::save_buffer(
            &path,
            &picture.rgba,
            picture.width,
            picture.height,
            image::ExtendedColorType::Rgba8,
        );
        if saved.is_ok() {
            text = crate::image_text::read(&path, language);
        }
        std::fs::remove_file(&path).ok();
    }
    text
}

// MCP Server.

/// The MCP server's port as set, or its own.
pub fn mcp_port(prefs: &Prefs) -> u16 {
    plugins::text_of(prefs, plugins::MCP_PORT)
        .trim()
        .parse()
        .ok()
        .filter(|port| *port != 0)
        .unwrap_or(crate::mcp_server::PORT)
}

// DM by User ID.

/// A Discord user id as written, with what's around it: 17 to 20 digits.
pub fn user_id(written: &str) -> Option<String> {
    let id = written
        .trim()
        .trim_start_matches("<@")
        .trim_start_matches('!')
        .trim_end_matches('>');
    ((17..=20).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| id.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_is_asked_with_its_words_encoded() {
        assert_eq!(
            anime_address(Kind::Anime, false, "one piece & co"),
            "https://kitsu.app/api/edge/anime?filter%5Btext%5D=one%20piece%20%26%20co&page%5Blimit%5D=5"
        );
        assert_eq!(
            anime_address(Kind::Manga, true, "葬"),
            "https://api.jikan.moe/v4/manga?q=%E8%91%AC&limit=5&sfw=true"
        );
    }

    #[test]
    fn kitsu_and_myanimelist_titles_are_read() {
        let kitsu = br#"{"data":[{"id":"1","type":"anime","attributes":{
            "slug":"sousou-no-frieren","canonicalTitle":"Sousou no Frieren","subtype":"TV",
            "episodeCount":28,"status":"finished","averageRating":"88.86",
            "startDate":"2023-09-29","endDate":"2024-03-22","synopsis":"After  the party\n\nof heroes."}},
            {"id":"2","type":"manga","attributes":{"slug":"x","canonicalTitle":"X","subtype":"novel",
            "chapterCount":null,"volumeCount":3,"status":"current","startDate":"2020-04-28","endDate":null}},
            {"id":"3","type":"anime","attributes":{"slug":"untitled"}}]}"#;
        let found = kitsu_found(kitsu).expect("read");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].title, "Sousou no Frieren");
        assert_eq!(
            found[0].facts,
            "TV · 28 episodes · finished · ★ 88.86% · 2023-09-29 – 2024-03-22"
        );
        assert_eq!(found[0].synopsis, "After the party of heroes.");
        assert_eq!(found[0].link, "https://kitsu.app/anime/sousou-no-frieren");
        assert_eq!(found[1].facts, "novel · 3 volumes · current · 2020-04-28");
        assert!(kitsu_found(b"<html>").is_err());
        assert!(kitsu_found(b"{}").is_err());

        let jikan = br#"{"data":[{"mal_id":1,"url":"https://myanimelist.net/manga/126287/x",
            "title":"Sousou no Frieren","type":"Manga","chapters":null,"volumes":null,
            "status":"Publishing","score":8.91,"published":{"string":"Apr 28, 2020 to ?"},
            "synopsis":null},{"title":"no page"}]}"#;
        let found = jikan_found(jikan).expect("read");
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].facts,
            "Manga · Publishing · ★ 8.91 · Apr 28, 2020 to ?"
        );
        assert!(jikan_found(b"{\"status\":429}").is_err());
        let long = "word ".repeat(200);
        assert_eq!(synopsis(&long).chars().count(), SYNOPSIS_MOST + 1);
    }

    /// A state Aurora didn't take isn't kept as sent, and no other post
    /// goes until it's sent again.
    #[test]
    fn a_state_aurora_didnt_take_is_sent_again() {
        let mut state = State {
            aurora: Some((9088, "{}".to_owned())),
            aurora_sending: true,
            ..State::default()
        };
        let _ = aurora_failed(&mut state);
        assert_eq!(state.aurora, None);
        assert!(state.aurora_sending, "waiting to send again");
    }

    #[test]
    fn aurora_is_told_a_state_of_auroragsis_shape() {
        let json: serde_json::Value =
            serde_json::from_str(&aurora_json(&AppState::default(), Marks::default()))
                .expect("json");
        assert_eq!(json["provider"]["name"], "discord");
        assert_eq!(json["user"]["id"], -1);
        assert_eq!(json["user"]["status"], "online");
        assert_eq!(json["user"]["mentions"], false);
        assert_eq!(json["guild"]["id"], -1);
        assert_eq!(json["text"]["type"], -1);
        assert_eq!(json["voice"]["id"], -1);
    }

    /// The marks as they were counted, a pass over the rooms for each.
    fn marks_anew(state: &AppState) -> Marks {
        let listed = |room: &&std::sync::Arc<backcord_core::chat::ChatRoom>| state.in_scope(room);
        let mut rooms = state.rooms.iter().filter(listed);
        let mentions = rooms.any(|room| room.mentions > 0);
        let mut rooms = state.rooms.iter().filter(listed);
        Marks {
            mentions,
            unread: rooms.any(|room| room.unread > 0 && !room.muted),
            called: state.rooms.iter().any(|room| room.incoming),
        }
    }

    #[test]
    fn aurora_is_told_of_the_rooms_in_the_place_open() {
        use backcord_core::chat::{ChatRoom, ChatServer};
        use std::sync::Arc;
        let (app, _folder) = crate::tests::preview();
        let plain = app.client.state().rooms.first().expect("a room").clone();
        let room = |id: &str, direct: bool| ChatRoom {
            id: id.to_owned(),
            direct,
            unread: 0,
            mentions: 0,
            muted: false,
            incoming: false,
            ..(*plain).clone()
        };
        let mut state = AppState::default();
        state.rooms = vec![
            Arc::new(room("discord:@me:1", true)),
            Arc::new(room("discord:7:2", false)),
            Arc::new(room("discord:8:3", false)),
        ];
        state.servers = ["7", "8"]
            .map(|id| {
                let at = if id == "7" { 2 } else { 3 };
                Arc::new(ChatServer {
                    id: format!("discord:{id}"),
                    channels: vec![format!("discord:{id}:{at}")],
                    ..ChatServer::default()
                })
            })
            .to_vec();
        let places = [
            Navigation::DirectMessages,
            Navigation::Favorites,
            Navigation::Server("discord:7".into()),
            Navigation::Server("discord:8".into()),
            Navigation::Server("discord:9".into()),
        ];
        let mut kept = None;
        // Each room in turn with each mark, seen from each place.
        for at in 0..3 {
            for mark in 0..5 {
                let before = state.rooms[at].clone();
                let marked = Arc::make_mut(&mut state.rooms[at]);
                match mark {
                    0 => marked.mentions = 1,
                    1 => marked.unread = 1,
                    2 => (marked.unread, marked.muted) = (1, true),
                    3 => marked.incoming = true,
                    _ => (marked.mentions, marked.unread) = (2, 3),
                }
                state.list_changes += 1;
                for place in &places {
                    state.navigation = place.clone();
                    let marks = aurora_marks(&mut kept, &state);
                    assert_eq!(marks, marks_anew(&state), "room {at}, {mark}, {place:?}");
                    assert_eq!(aurora_marks(&mut kept, &state), marks, "kept");
                }
                state.rooms[at] = before;
                state.list_changes += 1;
            }
        }
    }

    #[test]
    fn a_user_id_is_read_from_what_is_written() {
        assert_eq!(
            user_id(" 80351110224678912 ").as_deref(),
            Some("80351110224678912")
        );
        assert_eq!(
            user_id("<@!80351110224678912>").as_deref(),
            Some("80351110224678912")
        );
        assert_eq!(user_id("12345"), None);
        assert_eq!(user_id("8035111022467891x"), None);
        assert_eq!(user_id(""), None);
    }
}
