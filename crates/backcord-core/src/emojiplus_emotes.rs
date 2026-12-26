//! Twitch Emotes, in Plugins: the emotes of 7TV, BetterTTV and FrankerFaceZ
//! (their global sets, and those of the Twitch channels chosen), which a
//! message shows as pictures where it names one. The lists come from the
//! three services' public APIs, kept in BACKCORD's folder and asked for
//! again once a day; nothing of Discord's goes to them. The window lays the
//! messages out with [`table`]; while the plug-in is off it is empty.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Where an emote is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    SevenTv,
    Bttv,
    Ffz,
}

impl Source {
    pub const ALL: [Source; 3] = [Source::SevenTv, Source::Bttv, Source::Ffz];

    pub fn name(self) -> &'static str {
        match self {
            Source::SevenTv => "7TV",
            Source::Bttv => "BetterTTV",
            Source::Ffz => "FrankerFaceZ",
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// An emote: the word that names it and its picture's address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Emote {
    pub name: String,
    pub url: String,
    pub animated: bool,
    pub source: Source,
}

/// What an emote's link starts with: its source's number and its name
/// follow, as [`link`] writes them.
pub const LINK: &str = "backcord:emote/";
/// What the id of an emote offered as a custom emoji starts with.
pub const ID: &str = "emojiplus-";

impl Emote {
    /// The link its run carries, which names it under the pointer.
    pub fn link(&self) -> String {
        format!("{LINK}{}/{}", self.source.index(), self.name)
    }

    /// Its id where a list offers it among the custom emoji.
    pub fn id(&self) -> String {
        format!("{ID}{}-{}", self.source.index(), self.name)
    }

    /// Its name and where it is from, as its tooltip says them.
    pub fn title(&self) -> String {
        format!("{} · {}", self.name, self.source.name())
    }
}

fn source_and_name(rest: &str, apart: char) -> Option<(Source, &str)> {
    let (source, name) = rest.split_once(apart)?;
    let source = *Source::ALL.get(source.parse::<usize>().ok()?)?;
    (!name.is_empty()).then_some((source, name))
}

/// Whether `link` is an emote's.
pub fn is_link(link: &str) -> bool {
    link.starts_with(LINK)
}

/// What shows over an emote's link: its name and its source.
pub fn link_title(link: &str) -> Option<String> {
    let (source, name) = source_and_name(link.strip_prefix(LINK)?, '/')?;
    Some(format!("{name} · {}", source.name()))
}

/// The emote's name and source in an id [`Emote::id`] made.
pub fn of_id(id: &str) -> Option<(Source, &str)> {
    source_and_name(id.strip_prefix(ID)?, '-')
}

/// The emote's name in an emoji key (`name:id`) whose id [`Emote::id`]
/// made, and its title.
pub fn of_key(key: &str) -> Option<(&str, String)> {
    let (_, id) = key.split_once(':')?;
    let (source, name) = of_id(id)?;
    Some((name, format!("{name} · {}", source.name())))
}

/// The emotes shown, and how a message's words name them.
#[derive(Debug, Default)]
pub struct Table {
    pub emotes: Vec<Emote>,
    exact: HashMap<String, usize>,
    folded: HashMap<String, usize>,
    /// Only a whole word names an emote; else one with punctuation round
    /// it does too.
    pub whole_words: bool,
    pub case_sensitive: bool,
}

impl Table {
    pub fn new(emotes: Vec<Emote>, whole_words: bool, case_sensitive: bool) -> Self {
        let mut exact = HashMap::with_capacity(emotes.len());
        let mut folded = HashMap::new();
        // The first of a name wins: 7TV's, then BetterTTV's, then
        // FrankerFaceZ's, a channel's after the global ones.
        for (index, emote) in emotes.iter().enumerate() {
            exact.entry(emote.name.clone()).or_insert(index);
            if !case_sensitive {
                folded.entry(emote.name.to_lowercase()).or_insert(index);
            }
        }
        Self {
            emotes,
            exact,
            folded,
            whole_words,
            case_sensitive,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.emotes.is_empty()
    }

    /// The emote `word` is the name of.
    pub fn named(&self, word: &str) -> Option<&Emote> {
        let index = match self.exact.get(word) {
            Some(index) => Some(index),
            None if !self.case_sensitive => self.folded.get(&word.to_lowercase()),
            None => None,
        };
        index.map(|index| &self.emotes[*index])
    }

    /// Each emote `text` names, with where: a word between spaces, and
    /// unless only whole words count, one with punctuation before or after
    /// it, such as `KEKW!`.
    pub fn found<'t>(&'t self, text: &str) -> Vec<(std::ops::Range<usize>, &'t Emote)> {
        let mut found = Vec::new();
        if self.is_empty() {
            return found;
        }
        for word in text.split(char::is_whitespace) {
            // A space can be more than one byte (a no-break space is two,
            // an ideographic one three), so the word's place is read from
            // where it sits in `text` rather than counted.
            let start = word.as_ptr() as usize - text.as_ptr() as usize;
            if word.is_empty() {
                continue;
            }
            if let Some(emote) = self.named(word) {
                found.push((start..start + word.len(), emote));
                continue;
            }
            if self.whole_words {
                continue;
            }
            let trimmed = word.trim_start_matches(|c: char| c.is_ascii_punctuation());
            let lead = word.len() - trimmed.len();
            let trimmed = trimmed.trim_end_matches(|c: char| c.is_ascii_punctuation());
            if !trimmed.is_empty()
                && trimmed.len() < word.len()
                && let Some(emote) = self.named(trimmed)
            {
                found.push((start + lead..start + lead + trimmed.len(), emote));
            }
        }
        found
    }

    /// The emotes a `:name` being typed suggests, at most `limit`: those
    /// named `query`, then those whose name starts with it, then those that
    /// hold it, whatever the case.
    pub fn suggestions(&self, query: &str, limit: usize) -> Vec<&Emote> {
        let query = query.to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<(u8, &Emote)> = self
            .emotes
            .iter()
            .enumerate()
            .filter(|(index, emote)| self.exact.get(&emote.name) == Some(index))
            .filter_map(|(_, emote)| {
                let lower = emote.name.to_lowercase();
                let rank = if lower == query {
                    0
                } else if lower.starts_with(&query) {
                    1
                } else if lower.contains(&query) {
                    2
                } else {
                    return None;
                };
                Some((rank, emote))
            })
            .collect();
        found.sort_by_key(|(rank, _)| *rank);
        found
            .into_iter()
            .take(limit)
            .map(|(_, emote)| emote)
            .collect()
    }

    /// How many emotes each source gave.
    pub fn counts(&self) -> [usize; 3] {
        let mut counts = [0; 3];
        for emote in &self.emotes {
            counts[emote.source.index()] += 1;
        }
        counts
    }
}

static TABLE: RwLock<Option<Arc<Table>>> = RwLock::new(None);

/// The emotes shown now: none while Twitch Emotes is off.
pub fn table() -> Arc<Table> {
    TABLE
        .read()
        .ok()
        .and_then(|table| table.clone())
        .unwrap_or_default()
}

/// Shows `table`'s emotes from now on; none, with the plug-in off. Their
/// pictures may be downloaded only while one is set.
pub fn set(table: Option<Table>) {
    backcord_discord::emojiplus_hosts::allow(table.is_some());
    if let Ok(mut held) = TABLE.write() {
        *held = table.map(Arc::new);
    }
}

/// 7TV's emotes in an emote set, as `7tv.io/v3/emote-sets/…` answers, or in
/// a user's (`/v3/users/twitch/…`, under `emote_set`).
pub fn seven_tv(answer: &Value) -> Vec<Emote> {
    let set = if answer["emote_set"].is_object() {
        &answer["emote_set"]
    } else {
        answer
    };
    set["emotes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|emote| {
            let name = emote["name"].as_str()?;
            let host = emote["data"]["host"]["url"].as_str()?;
            let animated = emote["data"]["animated"].as_bool().unwrap_or(false);
            let host = host.strip_prefix("https:").unwrap_or(host);
            // A moving one at its smallest size: each frame is decoded.
            let size = if animated { "1x" } else { "2x" };
            Some(Emote {
                name: name.to_owned(),
                url: format!("https:{host}/{size}.webp"),
                animated,
                source: Source::SevenTv,
            })
        })
        .collect()
}

/// BetterTTV's emotes: the global list, or a channel's own and shared ones.
pub fn bttv(answer: &Value) -> Vec<Emote> {
    let lists: Vec<&Value> = match answer {
        Value::Array(_) => vec![answer],
        _ => vec![&answer["channelEmotes"], &answer["sharedEmotes"]],
    };
    lists
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|emote| {
            let name = emote["code"].as_str()?;
            let id = emote["id"].as_str()?;
            let animated = emote["animated"].as_bool().unwrap_or(false);
            let size = if animated { "1x" } else { "2x" };
            Some(Emote {
                name: name.to_owned(),
                url: format!("https://cdn.betterttv.net/emote/{id}/{size}.webp"),
                animated,
                source: Source::Bttv,
            })
        })
        .collect()
}

/// FrankerFaceZ's emotes: the global answer's default sets, or a room's
/// sets.
pub fn ffz(answer: &Value) -> Vec<Emote> {
    let Some(sets) = answer["sets"].as_object() else {
        return Vec::new();
    };
    let wanted: Option<Vec<String>> = answer["default_sets"].as_array().map(|sets| {
        sets.iter()
            .filter_map(|set| set.as_u64().map(|set| set.to_string()))
            .collect()
    });
    let mut emotes = Vec::new();
    for (id, set) in sets {
        if wanted.as_ref().is_some_and(|wanted| !wanted.contains(id)) {
            continue;
        }
        for emote in set["emoticons"].as_array().into_iter().flatten() {
            let Some(name) = emote["name"].as_str() else {
                continue;
            };
            let sized = |urls: &Value| {
                urls["2"]
                    .as_str()
                    .or_else(|| urls["1"].as_str())
                    .map(str::to_owned)
            };
            let moving = emote["animated"]["1"].as_str().map(str::to_owned);
            let animated = moving.is_some();
            let Some(url) = moving.or_else(|| sized(&emote["urls"])) else {
                continue;
            };
            let url = match url.strip_prefix("//") {
                Some(rest) => format!("https://{rest}"),
                None => url,
            };
            emotes.push(Emote {
                name: name.to_owned(),
                url,
                animated,
                source: Source::Ffz,
            });
        }
    }
    emotes
}

/// The channels written in the plug-in's settings: Twitch names or ids,
/// apart by commas, spaces or lines, lower case, each once.
pub fn channels(written: &str) -> Vec<String> {
    let mut channels: Vec<String> = Vec::new();
    for channel in written.split([',', ';', ' ', '\n', '\t']) {
        let channel = channel
            .trim()
            .trim_start_matches("https://www.twitch.tv/")
            .trim_start_matches("https://twitch.tv/")
            .trim_start_matches('@')
            .trim_end_matches('/')
            .to_lowercase();
        let fine = !channel.is_empty()
            && channel.len() <= 32
            && channel
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_');
        if fine && !channels.contains(&channel) {
            channels.push(channel);
        }
    }
    channels.truncate(20);
    channels
}

/// What is kept of the lists between runs.
#[derive(Serialize, Deserialize)]
struct Kept {
    /// When they were asked for, in seconds.
    fetched: u64,
    channels: Vec<String>,
    emotes: Vec<Emote>,
}

/// How long the kept lists serve before they're asked for again: a day.
const FRESH: u64 = 24 * 60 * 60;

fn kept_file(folder: &Path) -> PathBuf {
    folder.join("emojiplus").join("emotes.json")
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

fn read_kept(folder: &Path) -> Option<Kept> {
    serde_json::from_slice(&std::fs::read(kept_file(folder)).ok()?).ok()
}

/// The kept lists for `channels` when they're a day old at most.
fn fresh(kept: Option<&Kept>, channels: &[String], now: u64) -> bool {
    kept.is_some_and(|kept| {
        kept.channels == channels && now.saturating_sub(kept.fetched) < FRESH && now >= kept.fetched
    })
}

async fn json(url: &str) -> Option<Value> {
    let bytes = crate::look_tools::fetch(url, 8 * 1024 * 1024).await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// A Twitch channel's id: itself when written as one, else asked of
/// FrankerFaceZ's room by its name, then of ivr.fi.
async fn twitch_id(channel: &str) -> Option<(String, Option<Value>)> {
    if channel.bytes().all(|byte| byte.is_ascii_digit()) {
        return Some((channel.to_owned(), None));
    }
    if let Some(room) = json(&format!("https://api.frankerfacez.com/v1/room/{channel}")).await
        && let Some(id) = room["room"]["twitch_id"].as_u64()
    {
        return Some((id.to_string(), Some(room)));
    }
    let users = json(&format!(
        "https://api.ivr.fi/v2/twitch/user?login={channel}"
    ))
    .await?;
    let id = users[0]["id"].as_str()?;
    id.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| (id.to_owned(), None))
}

/// Adds to `emotes` those `kept` of the services that were `silent`: one
/// that's down for a moment would lose its emotes for a day.
fn keep_silent(emotes: &mut Vec<Emote>, kept: Vec<Emote>, silent: &[Source]) {
    let had: std::collections::HashSet<(usize, String)> = emotes
        .iter()
        .map(|emote| (emote.source.index(), emote.name.clone()))
        .collect();
    emotes.extend(kept.into_iter().filter(|emote| {
        silent.contains(&emote.source) && !had.contains(&(emote.source.index(), emote.name.clone()))
    }));
}

/// The emotes to show: the global sets of the three services and those of
/// `channels`, from `folder` when kept there within the day (and not
/// `again`), else from the services and kept. A service that doesn't answer
/// keeps the emotes it gave last; with none answering, the kept lists serve
/// whatever their age.
pub async fn load(folder: PathBuf, channels: Vec<String>, again: bool) -> Vec<Emote> {
    let kept = read_kept(&folder);
    if !again && fresh(kept.as_ref(), &channels, now()) {
        return kept.map(|kept| kept.emotes).unwrap_or_default();
    }
    let mut emotes = Vec::new();
    let mut silent = Vec::new();
    let (seven, better, franker) = tokio::join!(
        json("https://7tv.io/v3/emote-sets/global"),
        json("https://api.betterttv.net/3/cached/emotes/global"),
        json("https://api.frankerfacez.com/v1/set/global"),
    );
    for (source, answer, parse) in [
        (Source::SevenTv, seven, seven_tv as fn(&Value) -> Vec<Emote>),
        (Source::Bttv, better, bttv),
        (Source::Ffz, franker, ffz),
    ] {
        match answer {
            Some(answer) => emotes.extend(parse(&answer)),
            None => silent.push(source),
        }
    }
    for channel in &channels {
        let Some((id, room)) = twitch_id(channel).await else {
            tracing::info!(channel, "no Twitch channel of this name");
            continue;
        };
        let seven = format!("https://7tv.io/v3/users/twitch/{id}");
        let better = format!("https://api.betterttv.net/3/cached/users/twitch/{id}");
        let (seven, better, franker) = tokio::join!(json(&seven), json(&better), async {
            match room {
                Some(room) => Some(room),
                None => json(&format!("https://api.frankerfacez.com/v1/room/id/{id}")).await,
            }
        },);
        emotes.extend(seven.iter().flat_map(seven_tv));
        emotes.extend(better.iter().flat_map(bttv));
        emotes.extend(franker.iter().flat_map(ffz));
    }
    emotes.retain(|emote| {
        !emote.name.is_empty()
            && !emote.name.chars().any(char::is_whitespace)
            && emote.url.starts_with("https://")
            && backcord_discord::emojiplus_hosts::emote_host(&emote.url)
    });
    if silent.len() == Source::ALL.len() {
        return kept.map(|kept| kept.emotes).unwrap_or_default();
    }
    if let Some(kept) = kept.filter(|kept| kept.channels == channels) {
        keep_silent(&mut emotes, kept.emotes, &silent);
    }
    let kept = Kept {
        fetched: now(),
        channels,
        emotes,
    };
    let file = kept_file(&folder);
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec(&kept) {
        let _ = backcord_discord::kept_file::replace(&file, bytes);
    }
    kept.emotes
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn emote(name: &str, source: Source) -> Emote {
        Emote {
            name: name.into(),
            url: format!("https://cdn.7tv.app/emote/{name}/2x.webp"),
            animated: false,
            source,
        }
    }

    #[test]
    fn a_silent_service_keeps_the_emotes_it_gave() {
        let mut emotes = vec![emote("EZ", Source::SevenTv), emote("new", Source::Ffz)];
        let kept = vec![
            emote("EZ", Source::SevenTv),
            emote("KEKW", Source::SevenTv),
            emote("gone", Source::Ffz),
        ];
        keep_silent(&mut emotes, kept, &[Source::SevenTv]);
        let names: Vec<&str> = emotes.iter().map(|emote| emote.name.as_str()).collect();
        assert_eq!(names, ["EZ", "new", "KEKW"]);
    }

    #[test]
    fn seven_tv_emotes_are_read_from_a_set_and_from_a_user() {
        let set = json!({"emotes": [
            {"name": "SteerR", "data": {"animated": true, "host": {"url": "//cdn.7tv.app/emote/01A"}}},
            {"name": "EZ", "data": {"animated": false, "host": {"url": "//cdn.7tv.app/emote/01B"}}},
            {"name": "broken", "data": {}},
        ]});
        let emotes = seven_tv(&set);
        assert_eq!(emotes.len(), 2);
        assert_eq!(emotes[0].url, "https://cdn.7tv.app/emote/01A/1x.webp");
        assert!(emotes[0].animated);
        assert_eq!(emotes[1].url, "https://cdn.7tv.app/emote/01B/2x.webp");
        assert_eq!(seven_tv(&json!({"emote_set": set})), emotes);
        assert!(seven_tv(&json!({"emote_set": null})).is_empty());
    }

    #[test]
    fn betterttv_emotes_are_read_from_the_global_list_and_a_channel() {
        let global = json!([
            {"id": "54fa", "code": ":tf:", "imageType": "png", "animated": false},
            {"id": "566c", "code": "SourPls", "imageType": "gif", "animated": true},
        ]);
        let emotes = bttv(&global);
        assert_eq!(emotes[0].name, ":tf:");
        assert_eq!(
            emotes[0].url,
            "https://cdn.betterttv.net/emote/54fa/2x.webp"
        );
        assert_eq!(
            emotes[1].url,
            "https://cdn.betterttv.net/emote/566c/1x.webp"
        );
        let channel = json!({"channelEmotes": [global[0]], "sharedEmotes": [global[1]]});
        assert_eq!(bttv(&channel), emotes);
    }

    #[test]
    fn frankerfacez_emotes_are_the_default_sets_or_a_rooms() {
        let emoticon = |name: &str, id: u32| {
            json!({"name": name, "urls": {
                "1": format!("https://cdn.frankerfacez.com/emote/{id}/1"),
                "2": format!("https://cdn.frankerfacez.com/emote/{id}/2"),
            }})
        };
        let global = json!({"default_sets": [3], "sets": {
            "3": {"emoticons": [emoticon("ZrehplaR", 9)]},
            "4330": {"emoticons": [emoticon("Hidden", 1)]},
        }});
        let emotes = ffz(&global);
        assert_eq!(emotes.len(), 1);
        assert_eq!(emotes[0].url, "https://cdn.frankerfacez.com/emote/9/2");
        let room = json!({"room": {"twitch_id": 5}, "sets": {"7": {"emoticons": [
            {"name": "Moves", "urls": {"1": "https://cdn.frankerfacez.com/emote/2/1"},
             "animated": {"1": "https://cdn.frankerfacez.com/emote/2/animated/1"}},
        ]}}});
        let emotes = ffz(&room);
        assert_eq!(
            emotes[0].url,
            "https://cdn.frankerfacez.com/emote/2/animated/1"
        );
        assert!(emotes[0].animated);
    }

    #[test]
    fn a_whole_word_names_an_emote_and_its_case_counts_unless_told() {
        let emotes = vec![
            emote("KEKW", Source::SevenTv),
            emote("KEKW", Source::Ffz),
            emote("D:", Source::Bttv),
        ];
        let table = Table::new(emotes.clone(), true, true);
        let found = table.found("so KEKW, KEKW  kekw D: xKEKW");
        let places: Vec<_> = found
            .iter()
            .map(|(at, emote)| (at.clone(), emote.source))
            .collect();
        assert_eq!(places, [(9..13, Source::SevenTv), (20..22, Source::Bttv)]);
        // With punctuation round it, and whatever its case.
        let loose = Table::new(emotes, false, false);
        let found = loose.found("so KEKW, (kekw) D: xKEKW");
        let places: Vec<_> = found.iter().map(|(at, _)| at.clone()).collect();
        assert_eq!(places, [3..7, 10..14, 16..18]);
        assert!(Table::default().found("KEKW").is_empty());
    }

    #[test]
    fn an_emote_after_a_wide_space_is_found_where_it_is() {
        let table = Table::new(vec![emote("KEKW", Source::SevenTv)], true, true);
        let text = "hi\u{A0}KEKW\u{3000}KEKW";
        let found: Vec<_> = table.found(text).iter().map(|(at, _)| at.clone()).collect();
        assert_eq!(found, [4..8, 11..15]);
        for at in found {
            assert_eq!(&text[at], "KEKW");
        }
    }

    #[test]
    fn a_typed_name_suggests_emotes_the_nearest_first_each_once() {
        let table = Table::new(
            vec![
                emote("monkaS", Source::SevenTv),
                emote("KEKW", Source::SevenTv),
                emote("KEKWait", Source::Bttv),
                emote("KEKW", Source::Ffz),
            ],
            true,
            true,
        );
        let names: Vec<_> = table
            .suggestions("kekw", 5)
            .iter()
            .map(|emote| emote.title())
            .collect();
        assert_eq!(names, ["KEKW · 7TV", "KEKWait · BetterTTV"]);
        assert_eq!(table.suggestions("k", 1).len(), 1);
        assert!(table.suggestions("", 5).is_empty());
        assert_eq!(table.counts(), [2, 1, 1]);
    }

    #[test]
    fn an_emotes_link_and_id_say_its_name_and_source() {
        let emote = emote("D:", Source::Bttv);
        assert_eq!(link_title(&emote.link()).as_deref(), Some("D: · BetterTTV"));
        assert!(is_link(&emote.link()));
        assert_eq!(of_id(&emote.id()), Some((Source::Bttv, "D:")));
        assert_eq!(
            of_key(&format!("D:{}", emote.id())).map(|(name, _)| name),
            Some("D:")
        );
        assert_eq!(of_key("pog:123"), None);
        assert_eq!(link_title("backcord:emote/9/x"), None);
    }

    #[test]
    fn channels_are_read_as_written_each_once() {
        assert_eq!(
            channels("xQc, https://twitch.tv/Forsen/ 71092938\n@xqc bad-name"),
            ["xqc", "forsen", "71092938"]
        );
    }

    #[test]
    fn kept_lists_serve_for_a_day_and_for_the_same_channels() {
        let kept = Kept {
            fetched: 1_000,
            channels: vec!["xqc".into()],
            emotes: Vec::new(),
        };
        assert!(fresh(Some(&kept), &["xqc".into()], 1_000 + FRESH - 1));
        assert!(!fresh(Some(&kept), &["xqc".into()], 1_000 + FRESH));
        assert!(!fresh(Some(&kept), &[], 2_000));
        assert!(!fresh(None, &[], 2_000));
    }

    /// Asks the three services for their lists and decodes an emote of
    /// each: run by hand, as it needs the internet.
    #[tokio::test]
    #[ignore = "asks 7TV, BetterTTV and FrankerFaceZ; run by hand"]
    async fn live_lists_load_and_their_pictures_decode() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let folder = tempfile::tempdir().expect("a folder");
        let emotes = load(folder.path().to_owned(), vec!["xqc".into()], false).await;
        let table = Table::new(emotes.clone(), true, true);
        println!("{} emotes: {:?}", emotes.len(), table.counts());
        assert!(table.counts().iter().all(|count| *count > 10));
        assert!(kept_file(folder.path()).exists());
        // Kept: the same without asking again.
        assert_eq!(
            load(folder.path().to_owned(), vec!["xqc".into()], false).await,
            emotes
        );
        for source in Source::ALL {
            for animated in [false, true] {
                let Some(emote) = emotes
                    .iter()
                    .find(|emote| emote.source == source && emote.animated == animated)
                else {
                    println!("{source:?} animated={animated}: none");
                    continue;
                };
                let bytes = crate::look_tools::fetch(&emote.url, 4 * 1024 * 1024)
                    .await
                    .expect("its picture");
                let picture = crate::chat::decode_picture(&bytes, 128, 128).expect("decoded");
                println!(
                    "{source:?} {} {} {}x{} moving={}",
                    emote.name,
                    emote.url,
                    picture.width,
                    picture.height,
                    picture.animation.is_some()
                );
                assert_eq!(picture.animation.is_some(), animated, "{}", emote.url);
            }
        }
    }
}
