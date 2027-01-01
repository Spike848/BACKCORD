//! The Quests page, as Discord's Quest Home: the quests this account can
//! take part in, sorted and filtered as Phoenix's, and those it claimed;
//! Accept Quest, the progress, Claim Reward (with the captcha Discord may
//! ask for, in the browser), a reward's code, Hide This, and a video
//! quest's video played here, whose progress counts only what really
//! played ([`VideoWatch`]). The games played or streamed for a quest are
//! the backend's heartbeats' (`discord_text/quests.rs`); this shows what
//! Discord says of them. See docs/discord/quests.md.

use std::collections::HashMap;

use super::*;
use crate::quests::{
    ClaimedQuest, QuestAnswer, QuestAsk, QuestList, RewardCode, RewardKind, TaskKind, VideoWatch,
};

/// Which quests the page lists, as Phoenix's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QuestTab {
    #[default]
    All,
    Claimed,
}

/// How the page sorts its quests, as Phoenix's Sort menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QuestSort {
    /// Discord's order.
    #[default]
    Suggested,
    /// The newest first.
    MostRecent,
    /// Those that end soonest first.
    ExpiringSoon,
    /// Questify's: by status group, each group by its subsort
    /// ([`super::Questify`]).
    Questify,
}

/// A filter of Phoenix's: by Quest Type or by Reward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestFilter {
    Watch,
    Play,
    AvatarDecoration,
    InGame,
    Orbs,
}

impl QuestFilter {
    pub(super) fn keeps(self, quest: &crate::quests::Quest) -> bool {
        let task =
            |wanted: fn(&TaskKind) -> bool| quest.tasks.iter().any(|task| wanted(&task.kind));
        let reward = |wanted: &[RewardKind]| {
            quest
                .rewards
                .iter()
                .any(|reward| wanted.contains(&reward.kind))
        };
        match self {
            Self::Watch => task(TaskKind::video),
            Self::Play => task(|kind| !kind.video()),
            Self::AvatarDecoration => reward(&[RewardKind::Collectible]),
            Self::InGame => reward(&[RewardKind::Code, RewardKind::InGame]),
            Self::Orbs => reward(&[RewardKind::Orbs]),
        }
    }
}

/// What's under way for a quest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuestBusy {
    Accepting,
    Claiming,
    /// Discord asks for a captcha before the claim, on this page.
    Captcha(String),
    Hiding,
}

/// The last heartbeat for a quest's game: streamed or played, when, and
/// why Discord didn't take it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestBeat {
    pub stream: bool,
    pub at_ms: u64,
    pub error: Option<String>,
}

/// The Quests page, and what's known of the quests while it's shut.
#[derive(Clone, Debug, Default)]
pub struct QuestsPage {
    pub open: bool,
    pub list: Loaded<QuestList>,
    pub claimed: Loaded<Vec<ClaimedQuest>>,
    pub tab: QuestTab,
    pub sort: QuestSort,
    pub filters: Vec<QuestFilter>,
    /// The quest whose details show.
    pub details: Option<String>,
    /// The quest a link opened the page for, listed first.
    pub linked: Option<String>,
    pub busy: HashMap<String, QuestBusy>,
    pub errors: HashMap<String, String>,
    /// "Quest Accepted", for this quest, until it's closed.
    pub accepted: Option<String>,
    /// The reward claimed lately, shown until closed.
    pub rewarded: Option<String>,
    /// Reward codes, by quest.
    pub codes: HashMap<String, RewardCode>,
    /// The platform chosen for a reward, by quest.
    pub platforms: HashMap<String, u8>,
    /// The video quest whose video plays, and how much of it was watched.
    pub video: Option<(String, VideoWatch)>,
    /// The last heartbeat, by quest, while its game runs here.
    pub beats: HashMap<String, QuestBeat>,
    /// Questify's settings, while it's on (`application/questify.rs`).
    pub questify: Option<super::Questify>,
    /// The quests whose completion Questify told of.
    pub told_completed: std::collections::HashSet<String>,
    /// Questify's auto-enroll.
    pub auto_enroll: super::questify::AutoEnroll,
    /// Questify's auto-complete.
    pub auto: super::questify_auto::AutoComplete,
    /// This account's Orbs, as Discord last said.
    pub orbs: Option<u64>,
    /// The quests Discord says were claimed though its list may not:
    /// Claimed Quests' and those whose claim it refused as already made.
    pub known_claimed: HashMap<String, u64>,
    /// The quests closed on the bar over the account's card, which the
    /// window keeps.
    pub bar_closed: Vec<String>,
}

impl QuestsPage {
    /// The quests the open tab lists, filtered and sorted.
    pub fn shown(&self, now: u64) -> Vec<&crate::quests::Quest> {
        let questify = self.questify();
        if let Some(questify) = questify
            && self.sort == QuestSort::Questify
        {
            return self.questify_shown(questify, now);
        }
        let Some(list) = &self.list.value else {
            return Vec::new();
        };
        let mut shown: Vec<&crate::quests::Quest> = list
            .quests
            .iter()
            .filter(|quest| !quest.claimed())
            // Hide This takes one off, unless it's under way.
            .filter(|quest| {
                quest.accepted()
                    || !quest
                        .status
                        .as_ref()
                        .is_some_and(crate::quests::QuestStatus::hidden)
            })
            .filter(|quest| !quest.expired(now) || quest.completed())
            // Questify's hidden groups go whatever the sort.
            .filter(|quest| questify.is_none_or(|questify| !questify.hides(quest, now)))
            .filter(|quest| {
                self.filters.is_empty() || self.filters.iter().any(|filter| filter.keeps(quest))
            })
            .collect();
        match self.sort {
            QuestSort::Suggested | QuestSort::Questify => {}
            QuestSort::MostRecent => {
                shown.sort_by_key(|quest| std::cmp::Reverse(quest.starts_ms.unwrap_or(0)));
            }
            QuestSort::ExpiringSoon => {
                shown.sort_by_key(|quest| quest.expires_ms.unwrap_or(u64::MAX));
            }
        }
        shown
    }

    /// The quest the bar over the account's card shows: one with a reward to
    /// claim, else one under way, else the first Discord suggests; never one
    /// hidden or closed there, nor one Questify hides or ignores.
    pub fn bar(&self, now: u64) -> Option<&crate::quests::Quest> {
        if self.questify.as_ref().is_some_and(|questify| questify.off) {
            return None;
        }
        let questify = self.questify();
        self.list
            .value
            .as_ref()?
            .quests
            .iter()
            .filter(|quest| !quest.claimed() && !self.bar_closed.contains(&quest.id))
            .filter(|quest| {
                if quest.completed() {
                    quest.claimable(now)
                } else {
                    !quest.expired(now) && quest.starts_ms.is_none_or(|starts| starts <= now)
                }
            })
            .filter(|quest| {
                quest.accepted()
                    || !quest
                        .status
                        .as_ref()
                        .is_some_and(crate::quests::QuestStatus::hidden)
            })
            .filter(|quest| {
                questify.is_none_or(|questify| {
                    !questify.hides(quest, now) && !questify.ignored.contains(&quest.id)
                })
            })
            .min_by_key(|quest| match (quest.claimable(now), quest.accepted()) {
                (true, _) => 0,
                (false, true) => 1,
                (false, false) => 2,
            })
    }

    pub fn quest(&self, id: &str) -> Option<&crate::quests::Quest> {
        self.list
            .value
            .as_ref()?
            .quests
            .iter()
            .find(|quest| quest.id == id)
    }

    /// Marks the quests Discord says were claimed as claimed in the list,
    /// so no Claim Reward shows for them however the list was read.
    fn mark_claimed(&mut self) {
        if let Some(claimed) = &self.claimed.value {
            for found in claimed {
                self.known_claimed
                    .entry(found.id.clone())
                    .or_insert_with(|| found.claimed_ms.unwrap_or_else(crate::clock::now_ms));
            }
        }
        let Some(list) = &mut self.list.value else {
            return;
        };
        for quest in &mut list.quests {
            if let Some(at) = self.known_claimed.get(&quest.id) {
                quest.mark_claimed(*at);
            }
        }
    }

    fn quest_mut(&mut self, id: &str) -> Option<&mut crate::quests::Quest> {
        self.list
            .value
            .as_mut()?
            .quests
            .iter_mut()
            .find(|quest| quest.id == id)
    }

    /// The quests' pictures while the page shows: each card's art, game
    /// and reward; else the game's of the one on the bar.
    pub fn pictures(&self) -> impl Iterator<Item = &str> {
        let open = self.open;
        let listed = self
            .list
            .value
            .iter()
            .flat_map(|list| &list.quests)
            .filter(move |_| open)
            .flat_map(|quest| {
                [
                    quest.hero.as_deref(),
                    quest.tile.as_deref(),
                    quest.reward().and_then(|reward| reward.picture.as_deref()),
                ]
            });
        let claimed = self
            .claimed
            .value
            .iter()
            .flatten()
            .filter(move |_| open && self.tab == QuestTab::Claimed)
            .flat_map(|quest| {
                [
                    quest.tile.as_deref(),
                    quest
                        .rewards
                        .first()
                        .and_then(|reward| reward.picture.as_deref()),
                ]
            });
        let bar = (!open)
            .then(|| self.bar(crate::clock::now_ms()))
            .flatten()
            .and_then(|quest| quest.tile.as_deref());
        listed.chain(claimed).flatten().chain(bar)
    }
}

/// Something done on the Quests page.
#[derive(Clone, Debug, PartialEq)]
pub enum QuestInput {
    /// The rail's Quests: the page opens, and the quests are read again.
    Open,
    /// The page, opened by a link to this quest: it's first, with its
    /// details.
    Show(String),
    /// Questify's settings, or none while it's off.
    Questify(Option<Box<super::Questify>>),
    /// Questify's fetch interval: the quests read again, the page open or
    /// not.
    Refresh,
    Close,
    Tab(QuestTab),
    Sort(QuestSort),
    Filter(QuestFilter),
    ClearFilters,
    /// A quest's details, or none to close them.
    Details(Option<String>),
    Accept(String),
    /// The platform a reward is claimed for.
    Platform(String, u8),
    Claim(String),
    /// Shows the captcha's page again.
    Captcha(String),
    /// Reads a claimed reward's code.
    Code(String),
    Hide(String),
    /// The quests closed on the bar over the account's card.
    BarClosed(Vec<String>),
    /// Plays a video quest's video, drawn this large.
    Watch {
        quest: String,
        width: u32,
        height: u32,
    },
    /// The video showed this far into it, in milliseconds.
    Watched(u64),
    /// Back to where the video was watched to.
    Resume,
    StopVideo,
    /// Opens the game's page, or a reward's redemption page.
    OpenLink(String),
    /// Closes "Quest Accepted" or the reward's notice.
    CloseNotice,
    Retry,
    /// Questify's auto-complete ticks: what needs a report now.
    AutoTick,
}

fn ask(ask: QuestAsk) -> Vec<Effect> {
    vec![Effect::Backend(Command::Discord(DiscordCommand::Quests(
        ask,
    )))]
}

impl Application {
    pub(super) fn quest_input(&mut self, input: QuestInput) -> Vec<Effect> {
        let preview = self.state.preview;
        let page = &mut self.state.quests;
        match input {
            QuestInput::Open => {
                page.open = true;
                page.details = None;
                page.linked = None;
                // The page has no sorts or filters of its own: always
                // Questify's order, every quest.
                if page.questify().is_some() {
                    page.sort = QuestSort::Questify;
                    page.filters.clear();
                }
                if preview {
                    page.list.value.get_or_insert_with(QuestList::default);
                    return vec![];
                }
                let mut effects = Vec::new();
                if page.list.start() {
                    effects.extend(ask(QuestAsk::Load));
                }
                // Claimed Quests too, so a reward Discord has as claimed
                // shows no Claim Reward; and the Orbs, in the header.
                if page.claimed.start() {
                    effects.extend(ask(QuestAsk::Claimed));
                }
                effects.extend(ask(QuestAsk::Orbs));
                return effects;
            }
            QuestInput::Show(quest) => {
                let effects = self.quest_input(QuestInput::Open);
                let page = &mut self.state.quests;
                page.tab = if page
                    .quest(&quest)
                    .is_some_and(crate::quests::Quest::claimed)
                {
                    QuestTab::Claimed
                } else {
                    QuestTab::All
                };
                page.filters.clear();
                page.details = Some(quest.clone());
                page.linked = Some(quest);
                return effects;
            }
            QuestInput::Questify(questify) => {
                return self.questify_set(questify.map(|questify| *questify));
            }
            QuestInput::Refresh => {
                if !preview && page.questify().is_some() && page.list.start() {
                    return ask(QuestAsk::Load);
                }
            }
            QuestInput::Close => {
                let stopped = self.quest_video_stop();
                let page = &mut self.state.quests;
                page.open = false;
                page.details = None;
                page.linked = None;
                page.accepted = None;
                page.rewarded = None;
                return stopped;
            }
            QuestInput::Tab(tab) => {
                page.tab = tab;
                if tab == QuestTab::Claimed && !preview && page.claimed.start() {
                    return ask(QuestAsk::Claimed);
                }
            }
            QuestInput::Sort(sort) => page.sort = sort,
            QuestInput::Filter(filter) => {
                if let Some(at) = page.filters.iter().position(|known| *known == filter) {
                    page.filters.remove(at);
                } else {
                    page.filters.push(filter);
                }
            }
            QuestInput::ClearFilters => page.filters.clear(),
            QuestInput::Details(quest) => page.details = quest,
            QuestInput::Accept(quest) => {
                if page.busy.contains_key(&quest) || preview {
                    return vec![];
                }
                page.errors.remove(&quest);
                page.busy.insert(quest.clone(), QuestBusy::Accepting);
                return ask(QuestAsk::Enroll(quest));
            }
            QuestInput::Platform(quest, platform) => {
                page.platforms.insert(quest, platform);
            }
            QuestInput::Claim(quest) => {
                let now = crate::clock::now_ms();
                let Some(found) = page.quest(&quest).filter(|found| found.claimable(now)) else {
                    return vec![];
                };
                let platform = page
                    .platforms
                    .get(&quest)
                    .copied()
                    .unwrap_or_else(|| found.default_platform());
                if page.busy.contains_key(&quest) || preview {
                    return vec![];
                }
                page.errors.remove(&quest);
                page.busy.insert(quest.clone(), QuestBusy::Claiming);
                return ask(QuestAsk::Claim { quest, platform });
            }
            QuestInput::Captcha(quest) => {
                if let Some(QuestBusy::Captcha(url)) = page.busy.get(&quest) {
                    return vec![Effect::OpenPage(url.clone())];
                }
            }
            QuestInput::Code(quest) => {
                if !preview && !page.codes.contains_key(&quest) {
                    return ask(QuestAsk::Code(quest));
                }
            }
            QuestInput::Hide(quest) => {
                if page.busy.contains_key(&quest) || preview {
                    return vec![];
                }
                page.busy.insert(quest.clone(), QuestBusy::Hiding);
                return ask(QuestAsk::Hide(quest));
            }
            QuestInput::BarClosed(closed) => page.bar_closed = closed,
            QuestInput::Watch {
                quest,
                width,
                height,
            } => return self.quest_watch(quest, width, height),
            QuestInput::Watched(at_ms) => return self.quest_watched(at_ms),
            QuestInput::Resume => {
                if let Some((_, watch)) = &page.video {
                    return vec![Effect::Backend(Command::Video(chat::VideoCommand::Seek(
                        watch.watched_s * 1000,
                    )))];
                }
            }
            QuestInput::StopVideo => return self.quest_video_stop(),
            QuestInput::OpenLink(link) => {
                if link.starts_with("https://") {
                    return vec![Effect::OpenPage(link)];
                }
            }
            QuestInput::CloseNotice => {
                page.accepted = None;
                page.rewarded = None;
            }
            QuestInput::AutoTick => {
                let mut effects = self.questify_enroll();
                effects.extend(self.questify_auto_tick());
                return effects;
            }
            QuestInput::Retry => {
                if preview {
                    return vec![];
                }
                if page.tab == QuestTab::Claimed {
                    if page.claimed.start() {
                        return ask(QuestAsk::Claimed);
                    }
                } else if page.list.start() {
                    return ask(QuestAsk::Load);
                }
            }
        }
        vec![]
    }

    /// Plays an accepted video quest's video, from its start: what Discord
    /// already counted stays, and a stretch counts once it plays on from it.
    fn quest_watch(&mut self, quest: String, width: u32, height: u32) -> Vec<Effect> {
        let mut effects = self.quest_video_stop();
        let page = &mut self.state.quests;
        let Some(found) = page.quest(&quest).filter(|found| found.accepted()) else {
            return effects;
        };
        let Some(task) = found
            .tasks
            .iter()
            .find(|task| task.kind == TaskKind::WatchVideo)
        else {
            return effects;
        };
        let Some(url) = task.video.clone() else {
            page.errors
                .insert(quest, "This Quest's video isn't available.".into());
            return effects;
        };
        let watched = found
            .status
            .as_ref()
            .map_or(0, |status| status.value(&task.key));
        page.video = Some((quest.clone(), VideoWatch::from(watched)));
        if self.state.preview {
            return effects;
        }
        effects.extend(ask(QuestAsk::PlayVideo {
            quest,
            url,
            width,
            height,
            speakers: self.state.voice.speaker.clone(),
        }));
        effects
    }

    /// The video played this far, as the window saw its frames: what
    /// counts goes to Discord every few seconds of it, and at its target.
    fn quest_watched(&mut self, at_ms: u64) -> Vec<Effect> {
        let playing = self.state.video.as_ref().is_some_and(|video| {
            video.room == crate::quests::VIDEO_ROOM && video.playing && !video.ended
        });
        let page = &mut self.state.quests;
        let Some((quest, watch)) = &mut page.video else {
            return vec![];
        };
        let Some(target) = page
            .list
            .value
            .iter()
            .flat_map(|list| &list.quests)
            .find(|found| found.id == *quest)
            .and_then(|found| {
                found
                    .tasks
                    .iter()
                    .find(|task| task.kind == TaskKind::WatchVideo)
            })
            .map(|task| task.target)
        else {
            return vec![];
        };
        let told = if playing {
            watch.played(at_ms, crate::clock::now_ms(), target)
        } else {
            watch.flush()
        };
        match told {
            Some(timestamp) => ask(QuestAsk::VideoProgress {
                quest: quest.clone(),
                timestamp,
            }),
            None => vec![],
        }
    }

    /// The quest's video paused or ended: what played and isn't yet told.
    pub(super) fn quest_video_paused(&mut self) -> Vec<Effect> {
        let Some((quest, watch)) = &mut self.state.quests.video else {
            return vec![];
        };
        match watch.flush() {
            Some(timestamp) => ask(QuestAsk::VideoProgress {
                quest: quest.clone(),
                timestamp,
            }),
            None => vec![],
        }
    }

    /// Stops the quest's video, telling Discord what was watched and not
    /// yet told.
    fn quest_video_stop(&mut self) -> Vec<Effect> {
        let Some((quest, mut watch)) = self.state.quests.video.take() else {
            return vec![];
        };
        let mut effects = Vec::new();
        if let Some(timestamp) = watch.flush() {
            effects.extend(ask(QuestAsk::VideoProgress {
                quest: quest.clone(),
                timestamp,
            }));
        }
        if self
            .state
            .video
            .as_ref()
            .is_some_and(|video| video.room == crate::quests::VIDEO_ROOM && video.item == quest)
        {
            self.state.video = None;
            effects.push(Effect::Backend(Command::Video(chat::VideoCommand::Stop)));
        }
        effects
    }

    pub(super) fn quest_answered(&mut self, answer: QuestAnswer) -> Vec<Effect> {
        let page = &mut self.state.quests;
        match answer {
            QuestAnswer::List(result) => {
                // What Questify compares the new reading with.
                let before = page.list.value.as_ref().map(|list| {
                    (
                        list.quests
                            .iter()
                            .map(|quest| (quest.id.clone(), quest.completed()))
                            .collect(),
                        list.excluded.clone(),
                    )
                });
                let read = result.is_ok();
                // The heartbeats' own reading, as Discord connects, fills
                // the page too.
                page.list.finish(result);
                page.mark_claimed();
                if let Some(list) = &page.list.value {
                    page.busy.retain(|quest, busy| {
                        matches!(busy, QuestBusy::Claiming | QuestBusy::Captcha(_))
                            || list.quests.iter().all(|found| found.id != *quest)
                    });
                }
                if read {
                    return self.questify_listed(before);
                }
            }
            QuestAnswer::Claimed(result) => {
                page.claimed.finish(result);
                page.mark_claimed();
            }
            QuestAnswer::Linked { quest, result } => self.quest_card_resolved(&quest, result),
            QuestAnswer::Status { quest, status } => {
                let mut was_completed = true;
                if let Some(found) = page.quest_mut(&quest) {
                    was_completed = found.completed();
                    found.status = Some(status);
                }
                page.mark_claimed();
                return self.questify_status(&quest, was_completed);
            }
            QuestAnswer::Enrolled { quest, result } => {
                page.busy.remove(&quest);
                // Questify's auto-enroll accepts it without "Quest Accepted",
                // and stops at a refusal.
                let auto = page.auto_enroll.current.as_deref() == Some(quest.as_str());
                if auto {
                    page.auto_enroll.current = None;
                }
                match result {
                    Ok(status) => {
                        if let Some(found) = page.quest_mut(&quest) {
                            found.status = Some(status);
                        }
                        if !auto {
                            page.accepted = Some(quest);
                        }
                    }
                    Err(error) => {
                        if auto {
                            tracing::warn!(quest, error, "Questify's auto-enroll stopped");
                            page.auto_enroll.stopped = true;
                        }
                        page.errors.insert(quest, error);
                    }
                }
                return self.questify_enroll();
            }
            QuestAnswer::Captcha { quest, url } => {
                page.busy.insert(quest, QuestBusy::Captcha(url.clone()));
                return vec![Effect::OpenPage(url)];
            }
            QuestAnswer::Rewarded { quest, result } => {
                page.busy.remove(&quest);
                match result {
                    Ok(()) => {
                        let code = page
                            .quest(&quest)
                            .and_then(|found| found.reward())
                            .is_some_and(|reward| reward.kind == RewardKind::Code);
                        let orbs = page.quest(&quest).is_some_and(|found| {
                            found
                                .rewards
                                .iter()
                                .any(|reward| reward.kind == RewardKind::Orbs)
                        });
                        page.known_claimed
                            .insert(quest.clone(), crate::clock::now_ms());
                        page.mark_claimed();
                        page.rewarded = Some(quest.clone());
                        // Claimed Quests and the list, as Discord has them now.
                        page.claimed = Loaded::default();
                        let mut effects = ask(QuestAsk::Load);
                        page.list.loading = true;
                        // On screen, they'd wait for the tab to open again.
                        if page.tab == QuestTab::Claimed && page.claimed.start() {
                            effects.extend(ask(QuestAsk::Claimed));
                        }
                        if code {
                            effects.extend(ask(QuestAsk::Code(quest)));
                        }
                        if orbs {
                            effects.extend(ask(QuestAsk::Orbs));
                        }
                        return effects;
                    }
                    Err(error) => {
                        page.errors.insert(quest, error);
                    }
                }
            }
            QuestAnswer::AlreadyClaimed { quest } => {
                // Claimed already (on another device, or Discord's list
                // was behind): no error, it goes to Claimed Quests.
                page.busy.remove(&quest);
                page.errors.remove(&quest);
                page.known_claimed.insert(quest, crate::clock::now_ms());
                page.mark_claimed();
                page.claimed = Loaded::default();
                if page.claimed.start() {
                    return ask(QuestAsk::Claimed);
                }
            }
            QuestAnswer::Orbs(result) => match result {
                Ok(orbs) => {
                    page.orbs = Some(orbs);
                    // The Shop's too: what a claim just gave can be spent
                    // there before its catalog is read again.
                    if let Some(catalog) = &mut self.state.shop.catalog.value {
                        catalog.orbs = Some(orbs);
                    }
                }
                Err(error) => tracing::warn!(error, "the Orbs balance wasn't read"),
            },
            QuestAnswer::Code { quest, result } => match result {
                Ok(code) => {
                    page.codes.insert(quest, code);
                }
                Err(error) => {
                    page.errors.insert(quest, error);
                }
            },
            QuestAnswer::Hidden { quest, result } => {
                page.busy.remove(&quest);
                match result {
                    Ok(status) => {
                        if let Some(found) = page.quest_mut(&quest)
                            && let Some(known) = &mut found.status
                        {
                            known.dismissed |= status.dismissed | (1 << 1);
                        }
                    }
                    Err(error) => {
                        page.errors.insert(quest, error);
                    }
                }
            }
            QuestAnswer::VideoFailed { quest, error } => {
                page.auto.video_failed(&quest);
                if let Some((playing, watch)) = &mut page.video
                    && *playing == quest
                {
                    watch.failed();
                }
                page.errors.insert(quest, error);
            }
            QuestAnswer::Beat {
                quest,
                stream,
                last,
                result,
            } => {
                if last && result.is_ok() {
                    page.beats.remove(&quest);
                } else {
                    page.beats.insert(
                        quest,
                        QuestBeat {
                            stream,
                            at_ms: crate::clock::now_ms(),
                            error: result.err(),
                        },
                    );
                }
            }
            QuestAnswer::Blocked(until) => {
                if let Some(list) = &mut page.list.value {
                    list.blocked_until_ms = until;
                }
            }
            QuestAnswer::Excluded(quests) => return self.questify_excluded(quests),
        }
        vec![]
    }
}
