//! Folder Mirror (`outside_window`): Discord as a folder. Each server is a folder
//! under `Servers`, each of its channels a folder in it, and each DM a
//! folder under `Direct Messages`, named with its id in brackets. A text
//! file put in a channel's folder is sent there as a message, any other
//! file as an attachment; what was sent moves to `sent`, what Discord
//! refused to `failed` with the reason in `errors.log`. New messages are
//! added to each folder's `messages.log` as they come; a file named `fetch`
//! writes the latest ones into `history.txt`. This is a folder BACKCORD
//! watches, the same on every system, rather than a FUSE file system: it
//! needs no driver, and Explorer, editors and scripts all see it.

use std::{
    collections::HashMap,
    io::Write as _,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime},
};

use backcord_discord::{
    api::Api,
    message_feed,
    outside_window_rest::{self, dm_name, line, oldest_first, person_name},
};
use serde_json::Value;

/// How often the folders are looked at.
const EVERY: Duration = Duration::from_secs(2);
/// How often while none has a file to handle: a large account has thousands.
const IDLE: Duration = Duration::from_secs(10);
/// How often the servers and channels are listed again.
const RELIST: Duration = Duration::from_secs(30 * 60);
/// How long until the first listing is tried again: longer than one
/// request's, as it asks for every server's channels.
const RETRY: Duration = Duration::from_secs(60);
/// How many messages wait for their new channel's folder.
const WAITING: usize = 500;
/// The largest file sent, as Discord takes without Nitro.
const LARGEST: u64 = 10 * 1024 * 1024;
/// A folder's `messages.log` or `errors.log` past this starts again, the
/// old one kept beside it.
const LOG_LIMIT: u64 = 1024 * 1024;
/// How many messages `fetch` writes.
const FETCHED: usize = 50;

/// The files BACKCORD writes in a channel's folder, which are never sent.
const OWN: [&str; 8] = [
    "messages.log",
    "messages.old.log",
    "history.txt",
    "errors.log",
    "errors.old.log",
    "README.txt",
    "desktop.ini",
    "Thumbs.db",
];
/// The file that asks for `history.txt`.
const FETCH: &str = "fetch";

/// What's written in the mirror's own folder.
const README: &str = "BACKCORD Folder Mirror\r\n\r\n\
Servers\\NAME [ID]\\#CHANNEL [ID] and Direct Messages\\NAME [ID] are your Discord channels.\r\n\
Put a .txt or .md file in a channel's folder to send its text there; any other file goes as an attachment.\r\n\
Sent files move to its sent folder; refused ones to failed, with the reason in errors.log.\r\n\
messages.log gets each new message as it comes, while BACKCORD runs.\r\n\
Make an empty file named fetch to write the latest 50 messages into history.txt.\r\n";

/// A name as a folder's on every system, with the id after it.
pub fn folder_name(name: &str, id: &str) -> String {
    let short: String = name.chars().take(60).collect();
    let clean = crate::saved_files::safe_name(&short, "channel");
    format!("{clean} [{id}]")
}

/// The id a folder's name ends with, in brackets.
pub fn id_of(name: &str) -> Option<&str> {
    let inside = name.strip_suffix(']')?.rsplit_once('[')?.1;
    outside_window_rest::is_snowflake(inside).then_some(inside)
}

/// Whether a file in a channel's folder is one to send.
pub fn to_send(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    !(name.starts_with('.')
        || name.starts_with('~')
        || name == FETCH
        || OWN.iter().any(|own| own.eq_ignore_ascii_case(name))
        || [".tmp", ".part", ".crdownload", ".swp", ".partial"]
            .iter()
            .any(|ending| lower.ends_with(ending)))
}

/// Whether a file is sent as text rather than attached.
pub fn is_text(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".txt") || lower.ends_with(".md") || !lower.contains('.')
}

/// A message as a line of `messages.log` or `history.txt`.
pub fn log_line(message: &Value) -> String {
    let when = message["timestamp"]
        .as_str()
        .and_then(|stamp| chrono::DateTime::parse_from_rfc3339(stamp).ok())
        .map(|stamp| {
            stamp
                .with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default();
    let text = outside_window_rest::plain_text(&line(message)).replace('\n', "\n    ");
    format!("[{when}] {}: {text}\n", person_name(&message["author"]))
}

static STATUS: Mutex<String> = Mutex::new(String::new());

/// What the mirror is doing, for its settings to show.
pub fn status() -> String {
    STATUS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

fn set_status(words: String) {
    *STATUS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = words;
}

/// The folder each channel is mirrored in, by channel id.
type Places = HashMap<String, PathBuf>;

/// Makes `folder`'s tree for the servers and DMs: a folder each, renamed
/// when its channel was.
async fn build(api: &Api, folder: &Path) -> anyhow::Result<Places> {
    let mut places = Places::new();
    std::fs::create_dir_all(folder)?;
    std::fs::write(folder.join("README.txt"), README)?;
    let servers = folder.join("Servers");
    for guild in api.outside_window_guilds().await? {
        let (Some(id), Some(name)) = (guild["id"].as_str(), guild["name"].as_str()) else {
            continue;
        };
        let guild_folder = place(&servers, name, id)?;
        let channels = match api.guild_channels(id).await {
            Ok(Value::Array(channels)) => channels,
            Ok(_) => continue,
            Err(error) => {
                tracing::info!(error = %format!("{error:#}"), "Folder Mirror: a server's channels");
                continue;
            }
        };
        for channel in &channels {
            let Some(channel_id) = channel["id"].as_str() else {
                continue;
            };
            if !outside_window_rest::has_messages(channel)
                || matches!(channel["type"].as_u64(), Some(10..=12))
            {
                continue;
            }
            let name = format!("#{}", channel["name"].as_str().unwrap_or("channel"));
            places.insert(
                channel_id.to_owned(),
                place(&guild_folder, &name, channel_id)?,
            );
        }
    }
    let dms = folder.join("Direct Messages");
    for channel in api.outside_window_dms().await? {
        let Some(id) = channel["id"].as_str() else {
            continue;
        };
        places.insert(id.to_owned(), place(&dms, &dm_name(&channel), id)?);
    }
    Ok(places)
}

/// The new channel's folder, made from its event, none if it isn't mirrored.
/// All are listed again only where this can't tell: servers where joining a
/// voice channel makes one had every server's channels asked for each time.
fn place_new(folder: &Path, channel: &Value) -> Option<Option<(String, PathBuf)>> {
    let id = channel["id"].as_str()?;
    if !outside_window_rest::has_messages(channel)
        || matches!(channel["type"].as_u64(), Some(10..=12))
    {
        return Some(None);
    }
    let path = if let Some(guild) = channel["guild_id"].as_str() {
        let server = std::fs::read_dir(folder.join("Servers"))
            .ok()?
            .flatten()
            .find(|entry| entry.file_name().to_str().and_then(id_of) == Some(guild))?
            .path();
        let name = format!("#{}", channel["name"].as_str().unwrap_or("channel"));
        place(&server, &name, id).ok()?
    } else {
        channel["recipients"].as_array()?;
        place(&folder.join("Direct Messages"), &dm_name(channel), id).ok()?
    };
    Some(Some((id.to_owned(), path)))
}

/// The folder for `id` in `parent`: the one there with its id, renamed to
/// `name` if it has another, or a new one.
fn place(parent: &Path, name: &str, id: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(parent)?;
    let wanted = parent.join(folder_name(name, id));
    if wanted.is_dir() {
        return Ok(wanted);
    }
    let earlier = std::fs::read_dir(parent)?
        .flatten()
        .find(|entry| entry.file_name().to_str().and_then(id_of) == Some(id))
        .map(|entry| entry.path());
    match earlier {
        Some(earlier) if std::fs::rename(&earlier, &wanted).is_err() => Ok(earlier),
        _ => {
            std::fs::create_dir_all(&wanted)?;
            Ok(wanted)
        }
    }
}

/// A file found in a channel's folder: its channel, path, size and time.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    channel: String,
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
}

/// The files in the channels' folders, and the folders asking to fetch.
fn look(places: &Places) -> (Vec<Found>, Vec<(String, PathBuf)>) {
    let mut found = Vec::new();
    let mut fetch = Vec::new();
    for (channel, folder) in places {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == FETCH {
                fetch.push((channel.clone(), folder.clone()));
            } else if to_send(&name) {
                found.push(Found {
                    channel: channel.clone(),
                    path: entry.path(),
                    size: meta.len(),
                    modified: meta.modified().ok(),
                });
            }
        }
    }
    (found, fetch)
}

/// Those of `now` that were the same at the last look, so they're
/// written to their end; `last` becomes `now`.
fn settled(last: &mut Vec<Found>, now: Vec<Found>) -> Vec<Found> {
    let ready = now
        .iter()
        .filter(|file| last.contains(file))
        .cloned()
        .collect();
    *last = now;
    ready
}

/// Moves a handled file into `sent` or `failed` beside it; whether it's
/// gone from where it was. One that was sent and can't move is deleted; one
/// that wasn't never is.
fn put_away(path: &Path, into: &str) -> bool {
    let Some(folder) = path.parent() else {
        return false;
    };
    let away = folder.join(into);
    let name = format!(
        "{} {}",
        chrono::Local::now().format("%Y%m%d-%H%M%S"),
        path.file_name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default()
    );
    let moved =
        std::fs::create_dir_all(&away).and_then(|()| std::fs::rename(path, away.join(name)));
    moved.is_ok() || (into == "sent" && std::fs::remove_file(path).is_ok())
}

fn append(path: &Path, text: &str) {
    if std::fs::metadata(path).is_ok_and(|meta| meta.len() > LOG_LIMIT) {
        let _ = std::fs::rename(path, path.with_extension("old.log"));
    }
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()));
    if let Err(error) = written {
        tracing::debug!(%error, "Folder Mirror: could not write a log");
    }
}

/// Adds a new message to its channel's log. One in a channel with no folder
/// waits in `waiting` while the channels are about to be listed again: a
/// new DM comes just before its first message.
fn log_message(
    places: &Places,
    relist: bool,
    waiting: &mut Vec<(String, String)>,
    message: &Value,
) {
    let Some(channel) = message["channel_id"].as_str() else {
        return;
    };
    if let Some(place) = places.get(channel) {
        append(&place.join("messages.log"), &log_line(message));
    } else if relist && waiting.len() < WAITING {
        waiting.push((channel.to_owned(), log_line(message)));
    }
}

/// Writes the lines that waited for their channel's folder; those of
/// channels not mirrored, as threads, are let go.
fn log_waiting(places: &Places, waiting: &mut Vec<(String, String)>) {
    for (channel, line) in waiting.drain(..) {
        if let Some(place) = places.get(&channel) {
            append(&place.join("messages.log"), &line);
        }
    }
}

/// Sends one file to its channel.
async fn send(api: &Api, file: &Found) -> anyhow::Result<()> {
    let name = file
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    anyhow::ensure!(file.size <= LARGEST, "it's larger than 10 MB");
    let bytes = tokio::fs::read(&file.path).await?;
    if is_text(&name) {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        anyhow::ensure!(!text.trim().is_empty(), "it's empty");
        if let Some(why) = crate::security::clear_refusal(&file.channel) {
            anyhow::bail!(why);
        }
        api.outside_window_send(&file.channel, &text, Vec::new(), None, false)
            .await?;
    } else {
        let sent = crate::security::private_file(&name, bytes).map_err(anyhow::Error::msg)?;
        api.outside_window_send(&file.channel, "", vec![sent], None, false)
            .await?;
    }
    Ok(())
}

/// Runs the mirror in `folder` until dropped.
pub async fn run(folder: PathBuf) {
    let api = match backcord_discord::token::load().and_then(Api::new) {
        Ok(api) => api,
        Err(error) => {
            set_status(format!("Not started: {error}"));
            return;
        }
    };
    let mut feed = message_feed::subscribe();
    set_status(format!(
        "Listing servers and channels into {}…",
        folder.display()
    ));
    let Some(mut places) = outside_window_rest::until_answered(
        RETRY,
        |error| set_status(format!("Could not make the folders: {error}")),
        || build(&api, &folder),
    )
    .await
    else {
        return;
    };
    let mut listed = tokio::time::Instant::now();
    // Whether to list again at the next look, whenever that last was.
    let mut relist = false;
    // Lines of new channels, by channel id, until those have a folder.
    let mut waiting: Vec<(String, String)> = Vec::new();
    let mut last: Vec<Found> = Vec::new();
    // Files handled that couldn't be moved, as when another program holds
    // them open: left alone until they change.
    let mut stuck: Vec<Found> = Vec::new();
    let mut sent = 0usize;
    let mut tick = tokio::time::interval(EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        set_status(format!(
            "Mirroring {} channels in {}; {sent} files sent.",
            places.len(),
            folder.display()
        ));
        tokio::select! {
            _ = tick.tick() => {}
            event = feed.recv() => {
                match event {
                    Ok(event) if event.name == "MESSAGE_CREATE" => {
                        log_message(&places, relist, &mut waiting, &event.data);
                    }
                    Ok(event) if event.name == "CHANNEL_CREATE" => {
                        match place_new(&folder, &event.data) {
                            Some(Some((id, path))) => {
                                places.insert(id, path);
                            }
                            Some(None) => {}
                            None => {
                                relist = true;
                                tick.reset_after(EVERY);
                            }
                        }
                    }
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => return,
                }
                continue;
            }
        }
        if relist || listed.elapsed() >= RELIST {
            relist = false;
            if let Ok(fresh) = build(&api, &folder).await {
                places = fresh;
                log_waiting(&places, &mut waiting);
            }
            listed = tokio::time::Instant::now();
        }
        let looked = places.clone();
        let Ok((found, fetch)) = tokio::task::spawn_blocking(move || look(&looked)).await else {
            continue;
        };
        if found.is_empty() && fetch.is_empty() {
            tick.reset_after(IDLE);
        }
        for (channel, place) in fetch {
            let _ = std::fs::remove_file(place.join(FETCH));
            let text = match api.messages_before(&channel, None, FETCHED).await {
                Ok(messages) => oldest_first(messages)
                    .iter()
                    .map(log_line)
                    .collect::<String>(),
                Err(error) => format!("Discord didn't answer: {error:#}\n"),
            };
            let _ = std::fs::write(place.join("history.txt"), text);
        }
        stuck.retain(|file| found.contains(file));
        for file in settled(&mut last, found) {
            if stuck.contains(&file) {
                continue;
            }
            let gone = match send(&api, &file).await {
                Ok(()) => {
                    sent += 1;
                    put_away(&file.path, "sent")
                }
                Err(error) => {
                    if let Some(folder) = file.path.parent() {
                        append(
                            &folder.join("errors.log"),
                            &format!(
                                "[{}] {}: {error:#}\n",
                                chrono::Local::now().format("%Y-%m-%d %H:%M"),
                                file.path
                                    .file_name()
                                    .map(|name| name.to_string_lossy())
                                    .unwrap_or_default()
                            ),
                        );
                    }
                    put_away(&file.path, "failed")
                }
            };
            last.retain(|seen| seen.path != file.path);
            if !gone {
                stuck.push(file);
            }
        }
    }
}

/// The folder the mirror uses: the one set, or `Mirror` in the data folder.
pub fn folder(root: &Path, set: &str) -> PathBuf {
    match set.trim().trim_matches('"') {
        "" => root.join("Mirror"),
        set => PathBuf::from(set),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn folder_names_work_on_every_system() {
        assert_eq!(folder_name("general", "1"), "general [1]");
        assert_eq!(folder_name("a/b:c?", "2"), "a_b_c_ [2]");
        assert_eq!(folder_name("CON", "3"), "_CON [3]");
        assert_eq!(folder_name("com1.txt", "3"), "_com1.txt [3]");
        assert_eq!(folder_name("...", "4"), "channel [4]");
        assert_eq!(id_of("#general [123]"), Some("123"));
        assert_eq!(id_of("x [abc]"), None);
        assert_eq!(id_of("plain"), None);
    }

    /// Each channel made anywhere had every server's channels asked for.
    #[test]
    fn a_new_channel_gets_its_folder_from_its_event() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path();
        let text = |guild: &str| json!({"id": "7", "type": 0, "name": "new", "guild_id": guild});
        assert_eq!(
            place_new(folder, &text("5")),
            None,
            "its server isn't there"
        );
        place(&folder.join("Servers"), "Mine", "5").unwrap();
        let (id, path) = place_new(folder, &text("5")).flatten().unwrap();
        assert_eq!(id, "7");
        assert!(path.is_dir() && path.ends_with("Servers/Mine [5]/#new [7]"));
        let category = json!({"id": "8", "type": 4, "name": "c", "guild_id": "5"});
        assert_eq!(place_new(folder, &category), Some(None));
        let dm = json!({"id": "9", "type": 1, "recipients": [{"id": "2", "username": "bob"}]});
        let (id, path) = place_new(folder, &dm).flatten().unwrap();
        assert_eq!(id, "9");
        assert!(path.is_dir() && path.starts_with(folder.join("Direct Messages")));
    }

    #[test]
    fn only_files_put_there_are_sent() {
        assert!(to_send("hello.txt"));
        assert!(to_send("photo.png"));
        for own in [
            "messages.log",
            "history.txt",
            "fetch",
            ".hidden",
            "~lock",
            "a.tmp",
            "x.crdownload",
        ] {
            assert!(!to_send(own), "{own}");
        }
        assert!(is_text("note.md"));
        assert!(is_text("NOTE"));
        assert!(!is_text("photo.png"));
    }

    /// It went in the clear, where the window sends encrypted.
    #[tokio::test]
    async fn a_text_file_for_an_encrypted_chat_is_refused() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("note.txt");
        std::fs::write(&path, "hi").expect("written");
        let file = Found {
            // Not a number, so nothing would go to Discord whatever happens.
            channel: "mirror-secret".into(),
            path,
            size: 2,
            modified: None,
        };
        let api = Api::new("a-token".to_owned()).expect("an API");
        let room = "discord:10:mirror-secret";
        crate::security::test_encrypted_messages(true);
        crate::security::told_secret_chat(room, Some("a shared secret".into()), true);
        let sent = send(&api, &file).await;
        crate::security::told_secret_chat(room, None, false);
        crate::security::test_encrypted_messages(false);
        let why = sent.expect_err("refused").to_string();
        assert_eq!(why, crate::security::ONLY_IN_THE_WINDOW);
    }

    #[test]
    fn a_file_is_sent_once_it_stops_changing() {
        let file = |size| Found {
            channel: "1".into(),
            path: "a.txt".into(),
            size,
            modified: None,
        };
        let mut last = Vec::new();
        assert!(settled(&mut last, vec![file(3)]).is_empty());
        assert!(
            settled(&mut last, vec![file(5)]).is_empty(),
            "still growing"
        );
        assert_eq!(settled(&mut last, vec![file(5)]), vec![file(5)]);
    }

    #[test]
    fn the_tree_finds_renamed_channels_and_new_files() {
        let folder = tempfile::tempdir().expect("a folder");
        let old = folder.path().join("old-name [7]");
        std::fs::create_dir_all(&old).expect("made");
        std::fs::write(old.join("hi.txt"), "hello").expect("written");
        let moved = place(folder.path(), "new name", "7").expect("placed");
        assert_eq!(moved, folder.path().join("new name [7]"));
        assert!(moved.join("hi.txt").exists());
        std::fs::write(moved.join("messages.log"), "x").expect("written");
        std::fs::write(moved.join(FETCH), "").expect("written");
        let places = Places::from([("7".to_owned(), moved.clone())]);
        let (found, fetch) = look(&places);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, moved.join("hi.txt"));
        assert_eq!(fetch, vec![("7".to_owned(), moved.clone())]);
        put_away(&found[0].path, "sent");
        assert!(!moved.join("hi.txt").exists());
        assert_eq!(
            std::fs::read_dir(moved.join("sent")).expect("sent").count(),
            1
        );
    }

    #[test]
    fn a_new_dms_first_message_waits_for_its_folder() {
        let folder = tempfile::tempdir().expect("a folder");
        let said = |channel: &str, text: &str| {
            json!({
                "id": "1", "channel_id": channel, "content": text,
                "author": {"username": "ann"}, "attachments": [],
            })
        };
        let mut waiting = Vec::new();
        let mut places = Places::new();
        // A thread's, with no new channel to list: never mirrored.
        log_message(&places, false, &mut waiting, &said("8", "thread"));
        assert!(waiting.is_empty());
        log_message(&places, true, &mut waiting, &said("7", "first"));
        log_message(&places, true, &mut waiting, &said("8", "thread"));
        let dm = place(folder.path(), "ann", "7").expect("placed");
        places.insert("7".to_owned(), dm.clone());
        log_waiting(&places, &mut waiting);
        assert!(waiting.is_empty());
        log_message(&places, false, &mut waiting, &said("7", "second"));
        let log = std::fs::read_to_string(dm.join("messages.log")).expect("a log");
        let lines: Vec<&str> = log.lines().collect();
        assert_eq!(lines.len(), 2, "{log}");
        assert!(lines[0].ends_with("ann: first"), "{log}");
        assert!(lines[1].ends_with("ann: second"), "{log}");
    }

    #[test]
    fn messages_are_logged_a_line_each() {
        let message = json!({
            "id": "1", "content": "hi\nthere", "timestamp": "2026-12-10T10:00:00+00:00",
            "author": {"username": "ann", "global_name": "Ann"}, "attachments": [],
        });
        let line = log_line(&message);
        assert!(line.ends_with("] Ann: hi\n    there\n"), "{line}");
        assert_eq!(folder(Path::new("/data"), ""), Path::new("/data/Mirror"));
    }
}
