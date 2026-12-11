//! BadgeFarmer in the window (see `crate::badge_farm`): turned on in Extra
//! Features, its dialog shows this account's Game Time, Game Variety and
//! Streaming badges, and starts and stops its runs. What it added and
//! claimed, and its choices, are kept on this computer by account.

use super::*;
use crate::badge_farm::{
    FarmAnswer, FarmAsk, FarmGame, FarmLedger, FarmRun, MAX_SLOTS, Track, TrackProgress,
};

/// BadgeFarmer's state while it's on.
#[derive(Clone, Debug, Default)]
pub struct BadgeFarmState {
    pub on: bool,
    /// The badges are being read.
    pub loading: bool,
    /// The badges' progress by [`Track::ALL`], or why Discord didn't say.
    pub progress: Option<Result<[TrackProgress; 3], String>>,
    /// What's kept for this account; its user is empty before it's read.
    pub ledger: FarmLedger,
    /// The game search's words, and what it found.
    pub search: String,
    pub found: Option<Result<Vec<FarmGame>, String>>,
    /// The run going on.
    pub run: Option<FarmRun>,
    /// How the last run ended: whether it reached its end, and its words.
    pub ended: Option<(bool, String)>,
}

impl BadgeFarmState {
    /// A badge's progress as Discord last said it.
    pub fn track(&self, track: Track) -> Option<&TrackProgress> {
        let at = Track::ALL.iter().position(|known| *known == track)?;
        self.progress.as_ref()?.as_ref().ok().map(|all| &all[at])
    }

    /// Hours of Game Time, or games of Variety, as far as is known: what
    /// Discord says, or what was added here when that's more.
    pub fn current(&self, track: Track) -> f64 {
        let said = self.track(track).map_or(0.0, |progress| progress.value);
        match track {
            Track::Time => said.max(self.ledger.live_ms as f64 / 3_600_000.0),
            Track::Variety | Track::Stream => said,
        }
    }
}

/// Something done in BadgeFarmer's dialog.
#[derive(Clone, Debug, PartialEq)]
pub enum FarmInput {
    /// BadgeFarmer turned on or off in Extra Features.
    Enable(bool),
    /// Sync Profile: the badges read again.
    Sync,
    Search(String),
    Pin(FarmGame),
    Unpin(String),
    Slots(u8),
    /// The tier aimed at, by place.
    Target(Track, usize),
    VarietyMinutes(u32),
    StartTime,
    StartVariety,
    Stop,
    /// Reset Local Cache: what was added and claimed here is forgotten.
    ResetLocal,
    DismissEnded,
}

fn ask(ask: FarmAsk) -> Vec<Effect> {
    vec![Effect::Backend(Command::Discord(DiscordCommand::BadgeFarm(ask)))]
}

impl Application {
    pub(super) fn badge_farm_input(&mut self, input: FarmInput) -> Vec<Effect> {
        let preview = self.state.preview;
        let farm = &mut self.state.badge_farm;
        if !farm.on && !matches!(input, FarmInput::Enable(true)) {
            return vec![];
        }
        match input {
            FarmInput::Enable(on) => {
                if farm.on == on {
                    return vec![];
                }
                #[cfg(feature = "discord")]
                backcord_discord::badge_farm::allow_badge_tracking(on);
                let was_running = farm.run.is_some();
                *farm = BadgeFarmState {
                    on,
                    loading: on && !preview,
                    ..BadgeFarmState::default()
                };
                if preview {
                    return vec![];
                }
                if on {
                    return ask(FarmAsk::Load);
                }
                if was_running {
                    return ask(FarmAsk::Stop);
                }
            }
            FarmInput::Sync => {
                if !preview {
                    farm.loading = true;
                    return ask(FarmAsk::Load);
                }
            }
            FarmInput::Search(words) => {
                let wanted = words.trim().chars().count() >= 2;
                farm.search = words;
                if !wanted {
                    farm.found = None;
                } else if !preview {
                    return ask(FarmAsk::Search(farm.search.clone()));
                }
            }
            FarmInput::Pin(game) => {
                let pinned = &mut farm.ledger.pinned;
                if pinned.len() < usize::from(MAX_SLOTS) && !pinned.iter().any(|known| known.id == game.id) {
                    pinned.push(game);
                    return self.badge_farm_save();
                }
            }
            FarmInput::Unpin(id) => {
                farm.ledger.pinned.retain(|game| game.id != id);
                return self.badge_farm_save();
            }
            FarmInput::Slots(slots) => {
                farm.ledger.slots = slots.clamp(1, MAX_SLOTS);
                return self.badge_farm_save();
            }
            FarmInput::Target(track, at) => {
                let at = at.min(track.tiers().len() - 1);
                match track {
                    Track::Time => farm.ledger.time_target = at,
                    Track::Variety => farm.ledger.variety_target = at,
                    Track::Stream => return vec![],
                }
                return self.badge_farm_save();
            }
            FarmInput::VarietyMinutes(minutes) => {
                farm.ledger.variety_minutes = minutes.clamp(1, 60);
                return self.badge_farm_save();
            }
            FarmInput::StartTime => {
                if farm.run.is_some() || preview || farm.ledger.user.is_empty() {
                    return vec![];
                }
                let target = f64::from(Track::Time.tiers()[farm.ledger.time_target].at);
                let needed = (target - farm.current(Track::Time)) * 3_600_000.0;
                if needed < 60_000.0 {
                    farm.ended = Some((true, "Game Time already reached that tier.".to_owned()));
                    return vec![];
                }
                farm.ended = None;
                farm.run = Some(FarmRun {
                    mode: Some(crate::badge_farm::FarmMode::Time),
                    needed_ms: needed as u64,
                    ..FarmRun::default()
                });
                return ask(FarmAsk::Time {
                    pinned: farm.ledger.pinned.clone(),
                    slots: farm.ledger.slots.max(1),
                    needed_ms: needed as u64,
                    exclude: farm.ledger.claimed.clone(),
                });
            }
            FarmInput::StartVariety => {
                if farm.run.is_some() || preview || farm.ledger.user.is_empty() {
                    return vec![];
                }
                let target = Track::Variety.tiers()[farm.ledger.variety_target].at;
                let have = farm.current(Track::Variety) as u32;
                let count = target.saturating_sub(have);
                if count == 0 {
                    farm.ended = Some((true, "Game Variety already reached that tier.".to_owned()));
                    return vec![];
                }
                farm.ended = None;
                farm.run = Some(FarmRun {
                    mode: Some(crate::badge_farm::FarmMode::Variety),
                    needed_games: count,
                    ..FarmRun::default()
                });
                return ask(FarmAsk::Variety {
                    count,
                    minutes: farm.ledger.variety_minutes.max(1),
                    exclude: farm.ledger.claimed.clone(),
                });
            }
            FarmInput::Stop => {
                if farm.run.take().is_some() {
                    farm.ended = Some((false, "Stopped.".to_owned()));
                    return ask(FarmAsk::Stop);
                }
            }
            FarmInput::ResetLocal => {
                farm.ledger.live_ms = 0;
                farm.ledger.claimed.clear();
                return self.badge_farm_save();
            }
            FarmInput::DismissEnded => farm.ended = None,
        }
        vec![]
    }

    fn badge_farm_save(&self) -> Vec<Effect> {
        let farm = &self.state.badge_farm;
        if self.state.preview || farm.ledger.user.is_empty() {
            return vec![];
        }
        ask(FarmAsk::Save(farm.ledger.clone()))
    }

    pub(super) fn badge_farm_answered(&mut self, answer: FarmAnswer) -> Vec<Effect> {
        let farm = &mut self.state.badge_farm;
        if !farm.on {
            return vec![];
        }
        match answer {
            FarmAnswer::Loaded {
                user,
                progress,
                ledger,
            } => {
                farm.loading = false;
                farm.progress = Some(progress);
                if farm.ledger.user != user {
                    farm.ledger = ledger.unwrap_or_else(|| FarmLedger::new(&user));
                    if farm.ledger.slots == 0 {
                        farm.ledger.slots = 1;
                    }
                }
            }
            FarmAnswer::Found(found) => {
                if farm.search.trim().chars().count() >= 2 {
                    farm.found = Some(found);
                }
            }
            FarmAnswer::Running(run) => {
                if farm.run.is_some() {
                    farm.run = Some(run);
                }
            }
            FarmAnswer::Counted(ms) => {
                farm.ledger.live_ms += ms;
                return self.badge_farm_save();
            }
            FarmAnswer::Claimed(ids) => {
                for id in ids {
                    if !farm.ledger.claimed.contains(&id) {
                        farm.ledger.claimed.push(id);
                    }
                }
                return self.badge_farm_save();
            }
            FarmAnswer::Ended { reached, words } => {
                farm.run = None;
                farm.ended = Some((reached, words));
            }
        }
        vec![]
    }
}
