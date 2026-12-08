//! Questify, ported from Equicord's plugin (Questify by Etorix, Equicord,
//! GPL-3.0-or-later): what it adds to the Quests page. Each quest's status
//! group (Unclaimed, Claimed, Ignored, Expired), its sort by those groups
//! and their subsorts, the groups hidden, the quests ignored on this
//! device, the count the rail's Quests button shows, the notifications of a
//! quest completed and of new quests, and auto-enroll. Its auto-complete,
//! off by default, is `questify_auto.rs`. See docs/discord/quests.md.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::*;
use crate::quests::{Quest, QuestAsk, RewardKind, TaskKind};

/// A quest's status, as Questify groups the Quests page by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QuestGroup {
    /// Not claimed and still running, or completed and not yet claimed.
    Unclaimed,
    Claimed,
    /// Ignored on this device, unless it ended without being completed.
    Ignored,
    /// Ended without being completed.
    Expired,
}

impl QuestGroup {
    /// Questify's order, which [`Questify::order`] starts as.
    pub const ALL: [Self; 4] = [Self::Unclaimed, Self::Claimed, Self::Ignored, Self::Expired];

    /// Its place in [`Self::ALL`], which [`Questify::subsorts`] follows.
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|group| *group == self)
            .unwrap_or(0)
    }
}

/// How a group's quests are sorted within it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Subsort {
    /// By when the quest started (`starts_at`): newest first, or oldest.
    AddedNewest,
    AddedOldest,
    /// By when it ends (`expires_at`): soonest first, or latest.
    ExpiringSoonest,
    ExpiringLatest,
    /// By when its reward was claimed: most recent first, or least.
    ClaimedRecent,
    ClaimedOldest,
}

impl Subsort {
    /// Questify's: Unclaimed by expiring soonest, Claimed by claimed most
    /// recently, Ignored by added newest, Expired by expired most recently.
    pub const DEFAULTS: [Self; 4] = [
        Self::ExpiringSoonest,
        Self::ClaimedRecent,
        Self::AddedNewest,
        Self::ExpiringLatest,
    ];

    fn key(self, quest: &Quest) -> u64 {
        match self {
            Self::AddedNewest | Self::AddedOldest => quest.starts_ms.unwrap_or(0),
            Self::ExpiringSoonest | Self::ExpiringLatest => quest.expires_ms.unwrap_or(u64::MAX),
            Self::ClaimedRecent | Self::ClaimedOldest => quest
                .status
                .as_ref()
                .and_then(|status| status.claimed_ms)
                .unwrap_or(0),
        }
    }

    fn descending(self) -> bool {
        matches!(
            self,
            Self::AddedNewest | Self::ExpiringLatest | Self::ClaimedRecent
        )
    }
}

/// The task kinds Questify's "Quest Relevancy" lists, in its order, by the
/// bit [`Questify::skipped_tasks`] keeps for each.
pub const TASK_KINDS: [TaskKind; 9] = [
    TaskKind::WatchVideo,
    TaskKind::WatchVideoOnMobile,
    TaskKind::AchievementInActivity,
    TaskKind::AchievementInGame,
    TaskKind::PlayOnDesktop,
    TaskKind::StreamOnDesktop,
    TaskKind::PlayOnPlayStation,
    TaskKind::PlayOnXbox,
    TaskKind::PlayActivity,
];

/// The reward kinds it lists, by the bit [`Questify::skipped_rewards`]
/// keeps for each.
pub const REWARD_KINDS: [RewardKind; 5] = [
    RewardKind::Orbs,
    RewardKind::Nitro,
    RewardKind::Code,
    RewardKind::InGame,
    RewardKind::Collectible,
];

/// What Questify tells of: a quest completed, new quests, new excluded
/// quests, by their place here.
pub const TOLD_COMPLETED: usize = 0;
pub const TOLD_NEW: usize = 1;
pub const TOLD_EXCLUDED: usize = 2;

/// Questify's settings the core acts on, as the window's Extra Features
/// keep them; none on the page while it's off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Questify {
    /// "Disable all Quest features": no Quests button or page.
    pub off: bool,
    /// The Quest badge doesn't show on profiles.
    pub hide_badge: bool,
    /// The quests ignored on this device, by id.
    pub ignored: Vec<String>,
    /// The task and reward kinds left out of what counts, a bit each by
    /// their place in [`TASK_KINDS`] and [`REWARD_KINDS`].
    pub skipped_tasks: u16,
    pub skipped_rewards: u8,
    /// The groups' order in Questify's sort, those hidden, and each
    /// group's subsort, by [`QuestGroup::index`].
    pub order: [QuestGroup; 4],
    pub hidden: Vec<QuestGroup>,
    pub subsorts: [Subsort; 4],
    /// The page opens with the sort and filters it was left with; else
    /// with Questify's sort and none.
    pub remember_sort: bool,
    pub remember_filters: bool,
    /// What's told of, by [`TOLD_COMPLETED`], [`TOLD_NEW`] and
    /// [`TOLD_EXCLUDED`]: a notification, a sound or both.
    pub told: [bool; 3],
    /// Accepts each eligible quest as it's read.
    pub auto_enroll: bool,
    /// Reports progress even when it isn't made: auto-complete.
    pub auto_complete: bool,
}

impl Default for Questify {
    fn default() -> Self {
        Self {
            off: false,
            hide_badge: false,
            ignored: Vec::new(),
            skipped_tasks: 0,
            skipped_rewards: 0,
            order: QuestGroup::ALL,
            hidden: Vec::new(),
            subsorts: Subsort::DEFAULTS,
            remember_sort: true,
            remember_filters: true,
            told: [true, true, false],
            auto_enroll: false,
            auto_complete: false,
        }
    }
}

impl Questify {
    /// `quest`'s group at `now`.
    pub fn group(&self, quest: &Quest, now: u64) -> QuestGroup {
        // Still to do or to claim; completed but past the time to claim
        // its reward counts as expired.
        let open = !quest.claim_expired(now) && (quest.completed() || !quest.expired(now));
        if quest.claimed() {
            QuestGroup::Claimed
        } else if self.ignored.contains(&quest.id) && open {
            QuestGroup::Ignored
        } else if open {
            QuestGroup::Unclaimed
        } else {
            QuestGroup::Expired
        }
    }

    /// Whether `quest` counts: one of its rewards and one of its tasks of a
    /// kind not left out (those Questify doesn't list always count).
    pub fn counts(&self, quest: &Quest) -> bool {
        let reward = quest.rewards.iter().any(|reward| {
            REWARD_KINDS
                .iter()
                .position(|kind| *kind == reward.kind)
                .is_none_or(|at| self.skipped_rewards & (1 << at) == 0)
        });
        let task = quest.tasks.iter().any(|task| {
            TASK_KINDS
                .iter()
                .position(|kind| *kind == task.kind)
                .is_none_or(|at| self.skipped_tasks & (1 << at) == 0)
        });
        reward && task
    }

    /// Whether `quest`'s group is hidden.
    pub fn hides(&self, quest: &Quest, now: u64) -> bool {
        self.hidden.contains(&self.group(quest, now))
    }

    /// Sorts `quests` by group in [`Self::order`], each by its subsort;
    /// an Unclaimed quest completed goes after those still to do.
    pub fn sort(&self, quests: &mut [&Quest], now: u64) {
        let rank = |group: QuestGroup| {
            self.order
                .iter()
                .position(|known| *known == group)
                .unwrap_or(QuestGroup::ALL.len())
        };
        quests.sort_by(|a, b| {
            let (group_a, group_b) = (self.group(a, now), self.group(b, now));
            let subsort = self.subsorts[group_a.index()];
            let order = |quest: &Quest| subsort.key(quest);
            rank(group_a)
                .cmp(&rank(group_b))
                .then_with(|| {
                    if group_a == QuestGroup::Unclaimed {
                        a.completed().cmp(&b.completed())
                    } else {
                        std::cmp::Ordering::Equal
                    }
                })
                .then_with(|| {
                    if subsort.descending() {
                        order(b).cmp(&order(a))
                    } else {
                        order(a).cmp(&order(b))
                    }
                })
        });
    }

    /// Whether Questify accepts `quest` by itself: still to do and
    /// running, not ignored, counted, not hidden by Discord, and with a task
    /// Discord lets a desktop client accept.
    fn enrolls(&self, quest: &Quest, now: u64) -> bool {
        !quest.accepted()
            && !quest.expired(now)
            && self.group(quest, now) == QuestGroup::Unclaimed
            && self.counts(quest)
            && !quest
                .status
                .as_ref()
                .is_some_and(crate::quests::QuestStatus::hidden)
            && quest.tasks.iter().any(|task| {
                matches!(
                    task.kind,
                    TaskKind::WatchVideo
                        | TaskKind::WatchVideoOnMobile
                        | TaskKind::PlayOnDesktop
                        | TaskKind::PlayOnXbox
                        | TaskKind::PlayOnPlayStation
                        | TaskKind::PlayActivity
                        | TaskKind::AchievementInGame
                        | TaskKind::AchievementInActivity
                )
            })
    }
}

/// What the list held before it was read again: each quest's id and
/// whether it was completed, and the excluded quests' ids.
pub(super) type Listed = (Vec<(String, bool)>, Vec<String>);

/// Questify's auto-enroll: the quest it's accepting, those it tried, and
/// whether a refusal stopped it until its settings change.
#[derive(Clone, Debug, Default)]
pub struct AutoEnroll {
    pub current: Option<String>,
    tried: HashSet<String>,
    pub stopped: bool,
    /// When the next enrollment may go, in ms; 0 before the first is due.
    next_at: u64,
}

/// The wait before auto-enroll's first enrollment, and between one and
/// the next: the least, plus up to as much again, spread by the clock so
/// they don't come at a steady beat.
const ENROLL_FIRST_MS: u64 = 15_000;
const ENROLL_EVERY_MS: u64 = 45_000;

impl AutoEnroll {
    /// The wait over: the next enrollment may go at once.
    #[cfg(test)]
    pub fn skip_wait(&mut self) {
        self.next_at = 1;
    }
}

fn enroll_wait(least: u64, now: u64) -> u64 {
    least + now.wrapping_mul(2_654_435_761) % least
}

/// A quest's name as Questify's notifications say it: in capitals, without
/// a closing "QUEST".
fn shouted(quest: &Quest) -> String {
    let name = quest.name.trim().to_uppercase();
    match name.strip_suffix("QUEST") {
        Some(name) => name.trim().to_owned(),
        None => name,
    }
}

/// Questify's notification: its title and body, in English, which the
/// window translates.
fn told(notice: chat::OwnNotice, title: &str, body: String) -> Effect {
    Effect::Notify(chat::Alert {
        room: String::new(),
        title: title.to_owned(),
        body,
        picture: None,
        call: false,
        mention: false,
        relationship: false,
        friend: None,
        event: false,
        notice: Some(notice),
        english_body: true,
    })
}

impl QuestsPage {
    /// Questify's settings, while it's on and not turned off whole.
    pub fn questify(&self) -> Option<&Questify> {
        self.questify.as_ref().filter(|questify| !questify.off)
    }

    /// The unclaimed quests that count, for the rail's Quests button: none
    /// while Questify is off.
    pub fn unclaimed(&self, now: u64) -> usize {
        let (Some(questify), Some(list)) = (self.questify(), &self.list.value) else {
            return 0;
        };
        list.quests
            .iter()
            .filter(|quest| {
                questify.group(quest, now) == QuestGroup::Unclaimed
                    && !questify.hides(quest, now)
                    && questify.counts(quest)
                    && (quest.accepted()
                        || !quest
                            .status
                            .as_ref()
                            .is_some_and(crate::quests::QuestStatus::hidden))
            })
            .count()
    }

    /// The quests Questify's sort lists: every one Discord lists, those it
    /// hid (Hide This) unless accepted, in their groups.
    pub(super) fn questify_shown(&self, questify: &Questify, now: u64) -> Vec<&Quest> {
        let Some(list) = &self.list.value else {
            return Vec::new();
        };
        let mut shown: Vec<&Quest> = list
            .quests
            .iter()
            .filter(|quest| {
                quest.accepted()
                    || !quest
                        .status
                        .as_ref()
                        .is_some_and(crate::quests::QuestStatus::hidden)
            })
            .filter(|quest| !questify.hides(quest, now))
            .filter(|quest| {
                self.filters.is_empty() || self.filters.iter().any(|filter| filter.keeps(quest))
            })
            .collect();
        questify.sort(&mut shown, now);
        shown
    }
}

impl Application {
    /// Questify's settings changed, or it was turned on or off.
    pub(super) fn questify_set(&mut self, questify: Option<Questify>) -> Vec<Effect> {
        let auto_complete = questify
            .as_ref()
            .is_some_and(|questify| questify.auto_complete && !questify.off);
        let page = &mut self.state.quests;
        let auto = questify
            .as_ref()
            .is_some_and(|questify| questify.auto_enroll);
        if page.questify.as_ref().map(|known| known.auto_enroll) != Some(auto) {
            page.auto_enroll = AutoEnroll::default();
        }
        if questify.is_none() && page.sort == QuestSort::Questify {
            page.sort = QuestSort::Suggested;
        }
        page.questify = questify;
        self.questify_auto_set(auto_complete);
        self.questify_enroll()
    }

    /// What a new reading of the list tells of: the quests new since the
    /// last, those completed meanwhile, and new excluded ones, whose
    /// configs are read first.
    pub(super) fn questify_listed(&mut self, before: Option<Listed>) -> Vec<Effect> {
        let now = crate::clock::now_ms();
        let page = &self.state.quests;
        let (Some(questify), Some(list), Some((before, excluded_before))) =
            (page.questify(), &page.list.value, before)
        else {
            return self.questify_enroll();
        };
        let mut effects = Vec::new();
        // As Questify: nothing is new while nothing was listed before.
        if !before.is_empty() {
            let new: Vec<&Quest> = list
                .quests
                .iter()
                .filter(|quest| before.iter().all(|(id, _)| *id != quest.id))
                .filter(|quest| {
                    questify.counts(quest)
                        && !questify.ignored.contains(&quest.id)
                        && !questify.hides(quest, now)
                })
                .collect();
            if questify.told[TOLD_NEW] {
                effects.extend(new_quests(&new, false));
            }
            let excluded: Vec<String> = list
                .excluded
                .iter()
                .filter(|id| !excluded_before.contains(id))
                .cloned()
                .collect();
            if questify.told[TOLD_EXCLUDED] && !excluded.is_empty() && !self.state.preview {
                effects.push(Effect::Backend(Command::Discord(DiscordCommand::Quests(
                    QuestAsk::Excluded(excluded),
                ))));
            }
        }
        let completed: Vec<String> = list
            .quests
            .iter()
            .filter(|quest| quest.completed() && !quest.claimed())
            .filter(|quest| {
                before
                    .iter()
                    .any(|(id, completed)| *id == quest.id && !completed)
            })
            .map(|quest| quest.id.clone())
            .collect();
        for quest in completed {
            effects.extend(self.questify_completed(&quest));
        }
        effects.extend(self.questify_enroll());
        effects.extend(self.questify_auto_tick());
        effects
    }

    /// A quest's status changed: told of once it's completed.
    pub(super) fn questify_status(&mut self, quest: &str, was_completed: bool) -> Vec<Effect> {
        let now_completed = self
            .state
            .quests
            .quest(quest)
            .is_some_and(|found| found.completed() && !found.claimed());
        if was_completed || !now_completed {
            return vec![];
        }
        self.questify_completed(quest)
    }

    /// "Quest Completed!", once a quest.
    fn questify_completed(&mut self, quest: &str) -> Vec<Effect> {
        let page = &mut self.state.quests;
        let Some(questify) = page.questify.as_ref().filter(|questify| !questify.off) else {
            return vec![];
        };
        if !questify.told[TOLD_COMPLETED] || !page.told_completed.insert(quest.to_owned()) {
            return vec![];
        }
        let Some(found) = page.quest(quest) else {
            return vec![];
        };
        vec![told(
            chat::OwnNotice::QuestCompleted,
            "Quest Completed!",
            format!("The {} Quest has completed.", shouted(found)),
        )]
    }

    /// The configs of new excluded quests came: told of, those that count.
    pub(super) fn questify_excluded(&self, quests: Vec<Quest>) -> Vec<Effect> {
        let now = crate::clock::now_ms();
        let Some(questify) = self.state.quests.questify() else {
            return vec![];
        };
        if !questify.told[TOLD_EXCLUDED] {
            return vec![];
        }
        let counted: Vec<&Quest> = quests
            .iter()
            .filter(|quest| {
                questify.counts(quest)
                    && !questify.ignored.contains(&quest.id)
                    && !questify.hides(quest, now)
            })
            .collect();
        for quest in &counted {
            tracing::info!(quest = quest.id, name = quest.name, "new excluded quest");
        }
        new_quests(&counted, true).into_iter().collect()
    }

    /// Auto-enroll: the next eligible quest accepted, one at a time; a
    /// refusal stops it.
    pub(super) fn questify_enroll(&mut self) -> Vec<Effect> {
        let now = crate::clock::now_ms();
        let preview = self.state.preview;
        let page = &mut self.state.quests;
        let Some(questify) = page.questify.as_ref().filter(|questify| !questify.off) else {
            return vec![];
        };
        let Some(list) = &page.list.value else {
            return vec![];
        };
        if !questify.auto_enroll
            || preview
            || page.auto_enroll.stopped
            || page.auto_enroll.current.is_some()
            || list.blocked_until_ms.is_some_and(|until| until > now)
        {
            return vec![];
        }
        // Spaced out, so enrollments don't all go at once: the ticks (every
        // five seconds) come back for the next.
        if page.auto_enroll.next_at == 0 {
            page.auto_enroll.next_at = now + enroll_wait(ENROLL_FIRST_MS, now);
        }
        if now < page.auto_enroll.next_at {
            return vec![];
        }
        let Some(quest) = list
            .quests
            .iter()
            .filter(|quest| !page.busy.contains_key(&quest.id))
            .filter(|quest| !page.auto_enroll.tried.contains(&quest.id))
            .find(|quest| questify.enrolls(quest, now))
            .map(|quest| quest.id.clone())
        else {
            return vec![];
        };
        page.auto_enroll.tried.insert(quest.clone());
        page.auto_enroll.current = Some(quest.clone());
        page.auto_enroll.next_at = now + enroll_wait(ENROLL_EVERY_MS, now);
        page.busy.insert(quest.clone(), QuestBusy::Accepting);
        vec![Effect::Backend(Command::Discord(DiscordCommand::Quests(
            QuestAsk::Enroll(quest),
        )))]
    }
}

/// "New Quest Detected!", or of several; of excluded ones with `excluded`.
fn new_quests(quests: &[&Quest], excluded: bool) -> Option<Effect> {
    let (notice, one, many) = if excluded {
        (
            chat::OwnNotice::NewExcludedQuests,
            "New Excluded Quest Detected!",
            "New Excluded Quests Detected!",
        )
    } else {
        (
            chat::OwnNotice::NewQuests,
            "New Quest Detected!",
            "New Quests Detected!",
        )
    };
    match quests {
        [] => None,
        [quest] => Some(told(
            notice,
            one,
            if excluded {
                format!(
                    "The excluded {} Quest was detected. ID: {}",
                    shouted(quest),
                    quest.id
                )
            } else {
                format!("The {} Quest is now available.", shouted(quest))
            },
        )),
        quests => Some(told(
            notice,
            many,
            if excluded {
                format!("{} new excluded Quests were detected.", quests.len())
            } else {
                format!("{} new Quests are now available.", quests.len())
            },
        )),
    }
}
