//! Discord's quests, as its Quest Home shows them: each quest's game and
//! art, its tasks and how far this account got, its rewards, and when it
//! ends. Read from Discord's JSON (`GET /quests/@me`, `/quests/@me/claimed`,
//! a user status from a heartbeat or QUESTS_USER_STATUS_UPDATE); what the
//! window and the backend share. See docs/discord/quests.md.

use serde_json::Value;

/// Discord's CDN, where a quest's pictures and videos are.
const CDN: &str = "https://cdn.discordapp.com/assets/";
/// Marks a quest's art, which the pictures decode as wide as a profile's
/// banner rather than as an icon.
pub const ART: &str = "#quest-art";

/// What a task asks, by Discord's `type`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TaskKind {
    /// Watch the quest's video, here.
    WatchVideo,
    /// Watch it in Discord's phone app.
    WatchVideoOnMobile,
    /// Play the game on this computer with Discord open.
    PlayOnDesktop,
    /// Play it and stream it with Go Live to someone.
    StreamOnDesktop,
    PlayOnXbox,
    PlayOnPlayStation,
    /// Play an Activity inside Discord.
    PlayActivity,
    /// Something done in the game or Activity, which it tells Discord of.
    AchievementInGame,
    AchievementInActivity,
    Other(String),
}

impl TaskKind {
    pub fn parse(kind: &str) -> Self {
        match kind {
            "WATCH_VIDEO" => Self::WatchVideo,
            "WATCH_VIDEO_ON_MOBILE" => Self::WatchVideoOnMobile,
            "PLAY_ON_DESKTOP" | "PLAY_ON_DESKTOP_V2" => Self::PlayOnDesktop,
            "STREAM_ON_DESKTOP" => Self::StreamOnDesktop,
            "PLAY_ON_XBOX" => Self::PlayOnXbox,
            "PLAY_ON_PLAYSTATION" => Self::PlayOnPlayStation,
            "PLAY_ACTIVITY" => Self::PlayActivity,
            "ACHIEVEMENT_IN_GAME" => Self::AchievementInGame,
            "ACHIEVEMENT_IN_ACTIVITY" => Self::AchievementInActivity,
            other => Self::Other(other.to_owned()),
        }
    }

    /// Whether BACKCORD can do it itself, honestly: the video it plays, a
    /// game game detection finds, a game streamed with Go Live.
    pub fn here(&self) -> bool {
        matches!(
            self,
            Self::WatchVideo | Self::PlayOnDesktop | Self::StreamOnDesktop
        )
    }

    /// A video task, watched (here or on the phone).
    pub fn video(&self) -> bool {
        matches!(self, Self::WatchVideo | Self::WatchVideoOnMobile)
    }
}

/// One of a quest's tasks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestTask {
    /// Discord's name for it, which the progress is keyed by.
    pub key: String,
    pub kind: TaskKind,
    /// What its progress must reach: seconds, for those that take time.
    pub target: u64,
    /// The games that count for it, by application id.
    pub applications: Vec<String>,
    /// A video task's video, and its poster.
    pub video: Option<String>,
    pub poster: Option<String>,
    /// A video's title, or the task's own words.
    pub title: Option<String>,
    pub description: Option<String>,
}

/// What a reward is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RewardKind {
    /// A code to redeem in the game.
    Code,
    /// Given in the game itself.
    InGame,
    /// An avatar decoration or another collectible, on Discord.
    Collectible,
    Orbs,
    /// Days of Nitro.
    Nitro,
    Other,
}

impl RewardKind {
    fn of(kind: u64) -> Self {
        match kind {
            1 => Self::Code,
            2 => Self::InGame,
            3 => Self::Collectible,
            4 => Self::Orbs,
            5 => Self::Nitro,
            _ => Self::Other,
        }
    }
}

/// One of a quest's rewards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestReward {
    pub kind: RewardKind,
    pub name: String,
    /// "a Cybernetic Headgear", as the instructions say it.
    pub with_article: String,
    /// Its picture.
    pub picture: Option<String>,
    /// How many Orbs it gives.
    pub orbs: Option<u64>,
    /// Where the code is redeemed.
    pub redemption_link: Option<String>,
    /// How to redeem it, by platform (0 for any).
    pub instructions: Vec<(u8, String)>,
    /// When a collectible it gives goes, in Unix milliseconds.
    pub expires_ms: Option<u64>,
}

/// How far this account got in a quest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuestStatus {
    pub enrolled_ms: Option<u64>,
    pub completed_ms: Option<u64>,
    pub claimed_ms: Option<u64>,
    /// The content areas it was dismissed from, Discord's bits.
    pub dismissed: u64,
    /// Each task's progress, by its key.
    pub progress: Vec<(String, u64)>,
}

impl QuestStatus {
    /// A user status as Discord sends it, and the quest it's of.
    pub fn parse(status: &Value) -> Option<(String, Self)> {
        let quest = status["quest_id"].as_str()?.to_owned();
        Some((quest, Self::of(status)))
    }

    fn of(status: &Value) -> Self {
        let progress = status["progress"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, task)| (key.clone(), task["value"].as_u64().unwrap_or(0)))
            .collect();
        Self {
            enrolled_ms: iso(&status["enrolled_at"]),
            completed_ms: iso(&status["completed_at"]),
            claimed_ms: iso(&status["claimed_at"]),
            dismissed: status["dismissed_quest_content"].as_u64().unwrap_or(0),
            progress,
        }
    }

    pub fn value(&self, key: &str) -> u64 {
        self.progress
            .iter()
            .find(|(task, _)| task == key)
            .map_or(0, |(_, value)| *value)
    }

    /// Dismissed from the Quest bar ("Hide This").
    pub fn hidden(&self) -> bool {
        self.dismissed & (1 << 1) != 0
    }
}

/// A quest, as the Quest Home shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quest {
    pub id: String,
    pub name: String,
    pub game: String,
    pub publisher: String,
    /// The game's application.
    pub application: Option<String>,
    pub starts_ms: Option<u64>,
    pub expires_ms: Option<u64>,
    /// Its banner, the game's tile and logo.
    pub hero: Option<String>,
    pub tile: Option<String>,
    pub logo: Option<String>,
    /// Its colours, `0xRRGGBB`.
    pub colors: Option<(u32, u32)>,
    pub tasks: Vec<QuestTask>,
    /// Any one task completes it (`or`), rather than every one.
    pub any_task: bool,
    pub rewards: Vec<QuestReward>,
    /// Until when the reward can be claimed.
    pub claim_by_ms: Option<u64>,
    /// The platforms its reward is for: 0 any, 1 Xbox, 2 PlayStation, 3
    /// Switch, 4 PC.
    pub platforms: Vec<u8>,
    /// The game's page, and its button's words.
    pub link: Option<(String, String)>,
    pub status: Option<QuestStatus>,
}

impl Quest {
    pub fn parse(quest: &Value) -> Option<Self> {
        let id = quest["id"].as_str()?.to_owned();
        let config = &quest["config"];
        let asset = |name: &str| picture(&id, config["assets"][name].as_str());
        let mut tasks: Vec<QuestTask> = config["task_config_v2"]["tasks"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, task)| parse_task(&id, key, task))
            .collect();
        // The ones BACKCORD can do first, then as Discord listed them.
        tasks.sort_by_key(|task| !task.kind.here());
        let rewards_config = &config["rewards_config"];
        Some(Self {
            name: config["messages"]["quest_name"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            game: config["messages"]["game_title"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            publisher: config["messages"]["game_publisher"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            application: config["application"]["id"].as_str().map(str::to_owned),
            starts_ms: iso(&config["starts_at"]),
            expires_ms: iso(&config["expires_at"]),
            hero: asset("hero").map(|hero| hero + ART),
            tile: asset("game_tile"),
            logo: asset("logotype"),
            colors: colour(&config["colors"]["primary"])
                .zip(colour(&config["colors"]["secondary"])),
            tasks,
            any_task: config["task_config_v2"]["join_operator"] != "and",
            rewards: rewards_config["rewards"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|reward| parse_reward(&id, reward))
                .collect(),
            claim_by_ms: iso(&rewards_config["rewards_expire_at"]),
            platforms: rewards_config["platforms"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_u64)
                .filter_map(|platform| u8::try_from(platform).ok())
                .collect(),
            link: config["cta_config"]["link"]
                .as_str()
                .filter(|link| link.starts_with("https://"))
                .map(|link| {
                    let label = config["cta_config"]["button_label"]
                        .as_str()
                        .unwrap_or_default();
                    (link.to_owned(), label.to_owned())
                }),
            status: quest["user_status"]
                .is_object()
                .then(|| QuestStatus::of(&quest["user_status"])),
            id,
        })
    }

    /// A quest from its config alone, as `GET /quests/{id}` answers: an
    /// excluded quest, which has no user status.
    pub fn from_config(config: &Value) -> Option<Self> {
        let id = config["id"].as_str()?;
        Self::parse(&serde_json::json!({"id": id, "config": config}))
    }

    pub fn accepted(&self) -> bool {
        self.status
            .as_ref()
            .is_some_and(|status| status.enrolled_ms.is_some())
    }

    pub fn completed(&self) -> bool {
        self.status
            .as_ref()
            .is_some_and(|status| status.completed_ms.is_some())
    }

    pub fn claimed(&self) -> bool {
        self.status
            .as_ref()
            .is_some_and(|status| status.claimed_ms.is_some())
    }

    /// Ended at `now`: it can't be accepted or played any more.
    pub fn expired(&self, now: u64) -> bool {
        self.expires_ms.is_some_and(|ends| ends <= now)
    }

    /// Its reward can't be claimed any more at `now`: the time to claim
    /// it (`rewards_expire_at`) is over.
    pub fn claim_expired(&self, now: u64) -> bool {
        self.claim_by_ms.is_some_and(|by| by <= now)
    }

    /// Whether Claim Reward shows for it at `now`: completed, not yet
    /// claimed, and still in time.
    pub fn claimable(&self, now: u64) -> bool {
        self.completed() && !self.claimed() && !self.claim_expired(now)
    }

    /// Marks it claimed here, at `at_ms`, as Discord already has it (its
    /// Claimed Quests, or a claim refused as already made).
    pub fn mark_claimed(&mut self, at_ms: u64) {
        let status = self.status.get_or_insert_with(QuestStatus::default);
        status.claimed_ms.get_or_insert(at_ms);
    }

    /// The task that counts: the first BACKCORD can do, else the first.
    pub fn task(&self) -> Option<&QuestTask> {
        self.tasks.first()
    }

    /// How far it got, from 0 to 1: its best task's share of its target
    /// (every task's least, when all must be done).
    pub fn progress(&self) -> f32 {
        if self.completed() {
            return 1.0;
        }
        let Some(status) = &self.status else {
            return 0.0;
        };
        let shares = self.tasks.iter().map(|task| {
            if task.target == 0 {
                0.0
            } else {
                (status.value(&task.key) as f32 / task.target as f32).min(1.0)
            }
        });
        if self.any_task || self.tasks.is_empty() {
            shares.fold(0.0, f32::max)
        } else {
            shares.fold(1.0, f32::min)
        }
    }

    /// The platform its reward is claimed for when none is chosen: any, or
    /// else PC, or else its first.
    pub fn default_platform(&self) -> u8 {
        if self.platforms.is_empty() || self.platforms.contains(&0) {
            0
        } else if self.platforms.contains(&4) {
            4
        } else {
            self.platforms[0]
        }
    }

    pub fn reward(&self) -> Option<&QuestReward> {
        self.rewards.first()
    }
}

/// A quest whose reward this account claimed, as Claimed Quests lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimedQuest {
    pub id: String,
    pub name: String,
    pub game: String,
    pub tile: Option<String>,
    pub hero: Option<String>,
    pub claimed_ms: Option<u64>,
    pub rewards: Vec<QuestReward>,
}

impl ClaimedQuest {
    pub fn parse(quest: &Value) -> Option<Self> {
        let id = quest["id"].as_str()?.to_owned();
        let config = &quest["config"];
        Some(Self {
            name: config["messages"]["quest_name"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            game: config["messages"]["game_title"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            tile: picture(&id, config["assets"]["game_tile"].as_str()),
            hero: picture(&id, config["assets"]["hero"].as_str()),
            claimed_ms: iso(&quest["user_status"]["claimed_at"]),
            rewards: config["rewards"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|reward| QuestReward {
                    kind: RewardKind::of(reward["type"].as_u64().unwrap_or(0)),
                    name: reward["name"].as_str().unwrap_or_default().to_owned(),
                    with_article: reward["name_with_article"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    picture: picture(&id, reward["asset"].as_str()),
                    orbs: reward["orb_quantity"].as_u64(),
                    redemption_link: None,
                    instructions: Vec::new(),
                    expires_ms: None,
                })
                .collect(),
            id,
        })
    }
}

/// The quests `GET /quests/@me` lists, Discord's order kept, and until when
/// this account can't accept any.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuestList {
    pub quests: Vec<Quest>,
    pub blocked_until_ms: Option<u64>,
    /// Whether Discord takes this client's heartbeats for a game played or
    /// streamed: only its desktop app's.
    pub heartbeats: bool,
    /// The quests this account can't take part in (`excluded_quests`), by
    /// their ids.
    pub excluded: Vec<String>,
}

impl QuestList {
    pub fn parse(answer: &Value) -> Self {
        Self {
            quests: answer["quests"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|quest| quest["preview"] != true)
                .filter_map(Quest::parse)
                .collect(),
            blocked_until_ms: iso(&answer["quest_enrollment_blocked_until"]),
            heartbeats: false,
            excluded: answer["excluded_quests"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|quest| quest["id"].as_str().map(str::to_owned))
                .collect(),
        }
    }
}

/// The claimed quests in `GET /quests/@me/claimed`'s answer.
pub fn claimed(answer: &Value) -> Vec<ClaimedQuest> {
    answer["quests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(ClaimedQuest::parse)
        .collect()
}

/// A reward's code, for the platform it's for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RewardCode {
    pub code: String,
    pub platform: u8,
}

impl RewardCode {
    pub fn parse(answer: &Value) -> Option<Self> {
        Some(Self {
            code: answer["code"].as_str()?.to_owned(),
            platform: answer["platform"]
                .as_u64()
                .and_then(|platform| u8::try_from(platform).ok())
                .unwrap_or(0),
        })
    }
}

/// What claiming a reward gave: the entitlements, and why any failed.
pub fn claim_errors(answer: &Value) -> Vec<String> {
    answer["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|error| error["message"].as_str().map(str::to_owned))
        .collect()
}

fn parse_task(quest: &str, key: &str, task: &Value) -> QuestTask {
    let video = &task["assets"]["video"];
    let low = &task["assets"]["video_low_res"];
    QuestTask {
        key: key.to_owned(),
        kind: TaskKind::parse(task["type"].as_str().unwrap_or(key)),
        target: task["target"].as_u64().unwrap_or(0),
        applications: task["applications"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|application| application["id"].as_str().map(str::to_owned))
            .collect(),
        // The full video, as Discord's player plays it unless it's slow;
        // HLS's playlist isn't a file to play.
        video: picture(quest, video["url"].as_str())
            .or_else(|| picture(quest, low["url"].as_str())),
        poster: picture(quest, video["thumbnail"].as_str()),
        title: task["messages"]["video_title"]
            .as_str()
            .or(task["messages"]["task_title"].as_str())
            .map(str::to_owned),
        description: task["messages"]["task_description"]
            .as_str()
            .map(str::to_owned),
    }
}

fn parse_reward(quest: &str, reward: &Value) -> QuestReward {
    let messages = &reward["messages"];
    let mut instructions: Vec<(u8, String)> = messages["redemption_instructions_by_platform"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(platform, words)| Some((platform.parse().ok()?, words.as_str()?.to_owned())))
        .collect();
    instructions.sort();
    QuestReward {
        kind: RewardKind::of(reward["type"].as_u64().unwrap_or(0)),
        name: messages["name"].as_str().unwrap_or_default().to_owned(),
        with_article: messages["name_with_article"]
            .as_str()
            .or(messages["name"].as_str())
            .unwrap_or_default()
            .to_owned(),
        picture: picture(quest, reward["asset"].as_str()),
        orbs: reward["orb_quantity"].as_u64(),
        redemption_link: reward["redemption_link"]
            .as_str()
            .filter(|link| link.starts_with("https://"))
            .map(str::to_owned),
        instructions,
        expires_ms: iso(&reward["expires_at"]),
    }
}

/// A quest's asset on Discord's CDN: a whole address as it is, a path
/// (`quests/{id}/{file}`) under the assets, or else a file of the quest's.
/// With a test server, the assets are its own.
pub fn picture(quest: &str, asset: Option<&str>) -> Option<String> {
    let asset = asset.filter(|asset| !asset.is_empty())?;
    if asset.starts_with("https://") {
        return Some(asset.to_owned());
    }
    let assets = match backcord_discord::client::test_server() {
        Some(server) => format!("{server}/assets/"),
        None => CDN.to_owned(),
    };
    Some(if asset.contains('/') {
        format!("{assets}{}", asset.trim_start_matches('/'))
    } else {
        format!("{assets}quests/{quest}/{asset}")
    })
}

fn iso(value: &Value) -> Option<u64> {
    let at = chrono::DateTime::parse_from_rfc3339(value.as_str()?).ok()?;
    u64::try_from(at.timestamp_millis()).ok()
}

fn colour(value: &Value) -> Option<u32> {
    u32::from_str_radix(value.as_str()?.trim_start_matches('#'), 16).ok()
}

/// The room a quest's video plays in, as BACKCORD's player names where a
/// video is; its item is the quest's id.
pub const VIDEO_ROOM: &str = "quests";

/// What the Quests page asks of Discord; [`QuestAnswer`] follows.
#[derive(Clone, Debug, PartialEq)]
pub enum QuestAsk {
    /// The quests (`GET /quests/@me`).
    Load,
    /// The quests whose rewards were claimed.
    Claimed,
    /// Accept Quest.
    Enroll(String),
    /// Claim Reward, for a platform.
    Claim { quest: String, platform: u8 },
    /// The code a claimed reward gave.
    Code(String),
    /// Hide This: off the Quest bar.
    Hide(String),
    /// This account's Orbs balance.
    Orbs,
    /// The configs of excluded quests, by their ids (`GET /quests/{id}`),
    /// for Questify's new excluded quests.
    Excluded(Vec<String>),
    /// The quest a message links to (`GET /quests/{id}`), for its card.
    Linked(String),
    /// How far a video quest's video was watched, in whole seconds.
    VideoProgress { quest: String, timestamp: u64 },
    /// Play a video quest's video, drawn this large.
    PlayVideo {
        quest: String,
        url: String,
        width: u32,
        height: u32,
        speakers: Option<String>,
    },
    /// Questify's auto-complete: a video's progress, sent without the video
    /// playing.
    AutoVideoProgress { quest: String, timestamp: u64 },
    /// Questify's auto-complete: a heartbeat without the game running.
    AutoHeartbeat {
        quest: String,
        application: Option<String>,
        stream_key: Option<String>,
        terminal: bool,
    },
}

/// What Discord answered a [`QuestAsk`] with, or told of itself.
#[derive(Clone, Debug, PartialEq)]
pub enum QuestAnswer {
    List(Result<QuestList, String>),
    Claimed(Result<Vec<ClaimedQuest>, String>),
    /// A quest a message links to. Its error starts with
    /// [`crate::chat::PASSING`] when asking again later may help.
    Linked {
        quest: String,
        result: Result<Box<Quest>, String>,
    },
    /// A quest's progress changed: a heartbeat's or a video's answer, or
    /// QUESTS_USER_STATUS_UPDATE.
    Status {
        quest: String,
        status: QuestStatus,
    },
    Enrolled {
        quest: String,
        result: Result<QuestStatus, String>,
    },
    /// Discord asks for a captcha before the claim, on this page.
    Captcha {
        quest: String,
        url: String,
    },
    /// The reward was claimed, or why not.
    Rewarded {
        quest: String,
        result: Result<(), String>,
    },
    /// Discord refused the claim as already made (code 260010): the
    /// reward is this account's already.
    AlreadyClaimed {
        quest: String,
    },
    /// This account's Orbs (`GET /users/@me/virtual-currency/balance`).
    Orbs(Result<u64, String>),
    Code {
        quest: String,
        result: Result<RewardCode, String>,
    },
    Hidden {
        quest: String,
        result: Result<QuestStatus, String>,
    },
    /// A video's progress wasn't taken.
    VideoFailed {
        quest: String,
        error: String,
    },
    /// A heartbeat for a quest's game, played (`stream` false) or streamed
    /// here: Discord took it, or why not; `last` once it stopped.
    Beat {
        quest: String,
        stream: bool,
        last: bool,
        result: Result<(), String>,
    },
    /// Until when this account can't accept quests.
    Blocked(Option<u64>),
    /// The excluded quests whose configs Discord gave.
    Excluded(Vec<Quest>),
}

/// How a video quest's video counts as watched: only what really played,
/// as it played. A stretch counts when it starts within what was already
/// watched and plays no faster than the clock, so skipping ahead or a
/// faster speed adds nothing; the next stretch counts from where it got.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VideoWatch {
    /// How far it was watched, in whole seconds: Discord's progress at
    /// first.
    pub watched_s: u64,
    /// The last place reported, and when, in milliseconds.
    last: Option<(u64, u64)>,
    /// The last progress told to Discord.
    pub sent_s: u64,
    /// Discord didn't take it: it goes again once playing stops.
    untaken: bool,
}

/// How much a stretch may run ahead of the clock, for the frames' and
/// messages' timing.
const SLACK_MS: u64 = 1_500;
/// How often progress is told to Discord as it plays, as its client does.
pub const REPORT_EVERY_S: u64 = 10;

impl VideoWatch {
    pub fn from(progress_s: u64) -> Self {
        Self {
            watched_s: progress_s,
            last: None,
            sent_s: progress_s,
            untaken: false,
        }
    }

    /// Discord didn't take the last progress told.
    pub fn failed(&mut self) {
        self.untaken = true;
    }

    /// The video showed `at_ms` into it at `now_ms`; whether a new progress
    /// should be told to Discord (`target_s` is the task's), and which.
    pub fn played(&mut self, at_ms: u64, now_ms: u64, target_s: u64) -> Option<u64> {
        if let Some((last_at, last_now)) = self.last {
            let advanced = at_ms.saturating_sub(last_at);
            let elapsed = now_ms.saturating_sub(last_now);
            let contiguous = last_at <= self.watched_s * 1000 + SLACK_MS;
            if at_ms > last_at && advanced <= elapsed + SLACK_MS && contiguous {
                self.watched_s = self.watched_s.max(at_ms / 1000);
            }
        }
        self.last = Some((at_ms, now_ms));
        let done = target_s > 0 && self.watched_s >= target_s;
        let due = self.watched_s >= self.sent_s + REPORT_EVERY_S;
        ((done && self.watched_s > self.sent_s) || due).then(|| {
            self.untaken = false;
            self.sent_s = self.watched_s;
            self.watched_s
        })
    }

    /// Playing stopped (paused, closed, ended): what's not yet told, or
    /// wasn't taken, if anything.
    pub fn flush(&mut self) -> Option<u64> {
        self.last = None;
        let untaken = std::mem::take(&mut self.untaken);
        (untaken || self.watched_s > self.sent_s).then(|| {
            self.sent_s = self.watched_s;
            self.watched_s
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn example() -> Value {
        json!({
            "quests": [{
                "id": "8206816794116096000",
                "preview": false,
                "config": {
                    "id": "8206816794116096000",
                    "starts_at": "2025-02-21T18:00:00+00:00",
                    "expires_at": "2025-02-28T01:00:00+00:00",
                    "application": {"id": "891436233903964161", "name": "Cyberalien 2077"},
                    "assets": {"hero": "hero.jpg", "game_tile": "quests/8206816794116096000/gametile.jpg", "logotype": "wordmark.png"},
                    "colors": {"primary": "#E944D4", "secondary": "#5318A7"},
                    "messages": {"quest_name": "Kill the Aliens", "game_title": "Cyberalien 2077", "game_publisher": "Alien Studios"},
                    "task_config_v2": {"join_operator": "or", "tasks": {
                        "PLAY_ON_XBOX": {"type": "PLAY_ON_XBOX", "target": 900},
                        "PLAY_ON_DESKTOP": {"type": "PLAY_ON_DESKTOP", "target": 900, "applications": [{"id": "891436233903964161"}]}
                    }},
                    "rewards_config": {"assignment_method": 1, "rewards": [{
                        "type": 1, "sku_id": "1", "asset": "headgear.png",
                        "messages": {"name": "Cybernetic Headgear", "name_with_article": "a Cybernetic Headgear",
                            "redemption_instructions_by_platform": {"0": "Go to the site"}},
                        "redemption_link": "https://alien.studios/redeem"
                    }], "rewards_expire_at": "2025-03-28T00:00:00+00:00", "platforms": [0]},
                    "cta_config": {"link": "https://alien.studios/cyberalien", "button_label": "Play Now"}
                },
                "user_status": {"user_id": "1", "quest_id": "8206816794116096000",
                    "enrolled_at": "2025-02-22T00:00:00+00:00", "completed_at": null, "claimed_at": null,
                    "dismissed_quest_content": 2,
                    "progress": {"PLAY_ON_DESKTOP": {"event_name": "PLAY_ON_DESKTOP", "value": 450}}}
            }, {"id": "9", "preview": true, "config": {}}],
            "excluded_quests": [],
            "quest_enrollment_blocked_until": null
        })
    }

    #[test]
    fn reads_a_quest_as_the_quest_home_shows_it() {
        let list = QuestList::parse(&example());
        assert_eq!(list.quests.len(), 1, "previews are Discord's own");
        let quest = &list.quests[0];
        assert_eq!(quest.name, "Kill the Aliens");
        assert_eq!(
            quest.hero.as_deref(),
            Some("https://cdn.discordapp.com/assets/quests/8206816794116096000/hero.jpg#quest-art")
        );
        assert_eq!(
            quest.tile.as_deref(),
            Some("https://cdn.discordapp.com/assets/quests/8206816794116096000/gametile.jpg")
        );
        assert_eq!(quest.colors, Some((0xE944D4, 0x5318A7)));
        assert_eq!(
            quest.task().map(|task| &task.kind),
            Some(&TaskKind::PlayOnDesktop)
        );
        assert_eq!(quest.tasks[0].applications, ["891436233903964161"]);
        assert!(quest.accepted() && !quest.completed());
        assert!((quest.progress() - 0.5).abs() < 0.01);
        assert!(quest.status.as_ref().is_some_and(QuestStatus::hidden));
        let reward = quest.reward().unwrap();
        assert_eq!(reward.kind, RewardKind::Code);
        assert_eq!(reward.instructions, [(0, "Go to the site".to_owned())]);
        assert_eq!(quest.default_platform(), 0);
        assert!(quest.expired(crate::clock::now_ms()));
    }

    #[test]
    fn a_status_update_names_its_quest() {
        let (quest, status) = QuestStatus::parse(&json!({
            "quest_id": "5", "enrolled_at": "2025-02-22T00:00:00+00:00",
            "completed_at": "2025-02-22T00:15:00+00:00", "progress": {"WATCH_VIDEO": {"value": 60}}
        }))
        .unwrap();
        assert_eq!(quest, "5");
        assert_eq!(status.value("WATCH_VIDEO"), 60);
        assert!(status.completed_ms.is_some());
    }

    #[test]
    fn only_what_really_played_counts() {
        let mut watch = VideoWatch::from(0);
        assert_eq!(watch.played(0, 1_000, 30), None);
        // Played at the clock's pace.
        assert_eq!(watch.played(5_000, 6_000, 30), None);
        assert_eq!(watch.watched_s, 5);
        assert_eq!(watch.played(10_000, 11_000, 30), Some(10), "every 10 s");
        // Skipped ahead: nothing counts, nor the stretch after it.
        assert_eq!(watch.played(25_000, 11_500, 30), None);
        assert_eq!(watch.played(27_000, 13_500, 30), None);
        assert_eq!(watch.watched_s, 10);
        // Back to where it was watched, then on at twice the speed.
        watch.played(9_000, 14_000, 30);
        watch.played(19_000, 19_000, 30);
        assert_eq!(watch.watched_s, 10, "faster than the clock");
        // Played on from what was watched, to the target.
        watch.played(10_000, 20_000, 30);
        watch.played(20_000, 30_000, 30);
        assert_eq!(watch.watched_s, 20);
        watch.played(30_000, 40_000, 30);
        assert_eq!(watch.sent_s, 30, "the target, told at once");
        assert_eq!(watch.flush(), None);
    }

    #[test]
    fn resumes_from_discords_progress_and_tells_the_rest_when_stopped() {
        let mut watch = VideoWatch::from(40);
        watch.played(0, 0, 120);
        // Ahead of the 40 s Discord has, from 0, doesn't count...
        watch.played(41_000, 1_000, 120);
        assert_eq!(watch.watched_s, 40);
        // ...but from within them it does.
        watch.played(38_000, 2_000, 120);
        watch.played(44_000, 8_000, 120);
        assert_eq!(watch.watched_s, 44);
        assert_eq!(watch.flush(), Some(44));
    }
}
