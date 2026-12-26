//! BadgeFarmer in the window (see `crate::badge_farm`): turned on in Extra
//! Features, its dialog shows this account's Game Time, Game Variety and
//! Streaming badges, and starts and stops its runs. What it added and
//! claimed, and its choices, are kept on this computer by account.

use super::*;
use crate::badge_farm::{
    AltNote, FarmAnswer, FarmAsk, FarmGame, FarmLedger, FarmRun, MAX_SLOTS, Track, TrackProgress,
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
    /// Streaming: how the second account watching this one's streams
    /// stands, while it runs or since it stopped.
    pub alt: Option<AltNote>,
    /// The blank stream BadgeFarmer started for it is live, so stopping
    /// ends it too.
    pub blank_live: bool,
    /// That blank stream's pictures, once it's seen live: told apart from
    /// a stream of the person's own started after it ended, which
    /// stopping BadgeFarmer leaves alone.
    pub blank: Option<std::sync::Arc<crate::frames::Frames>>,
    /// Streaming's Starts so far: answers from a watching account stopped
    /// before the last Start are the old one's.
    pub alt_run: u64,
    /// Game Time kept running from before was looked for: it starts again
    /// on the first read after startup only, not on every Sync.
    pub resume_checked: bool,
    /// Started over for another account while on: its badges are read
    /// once Discord is online for it.
    pub reload: bool,
}

impl BadgeFarmState {
    /// Whether the watching account runs.
    pub fn alt_running(&self) -> bool {
        self.alt
            .as_ref()
            .is_some_and(|note| !matches!(note, AltNote::Ended(_)))
    }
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
    /// Streaming: the saved account, by id, that watches the streams.
    StreamAlt(String),
    /// Streaming: goes live with a blank stream, unless already live, and
    /// has the saved account join the call and watch it.
    StartStream,
    StopStream,
}

fn ask(ask: FarmAsk) -> Vec<Effect> {
    vec![Effect::Backend(Command::Discord(
        DiscordCommand::BadgeFarm(ask),
    ))]
}

impl Application {
    pub(super) fn badge_farm_input(&mut self, input: FarmInput) -> Vec<Effect> {
        let preview = self.state.preview;
        self.blank_still_live();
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
                let (alt_running, blank_live) = (farm.alt_running(), farm.blank_live);
                // Turning BadgeFarmer off stops Game Time for good.
                let mut forget = None;
                if !on && farm.ledger.time_running && !farm.ledger.user.is_empty() && !preview {
                    let mut ledger = farm.ledger.clone();
                    ledger.time_running = false;
                    forget = Some(ledger);
                }
                *farm = BadgeFarmState {
                    on,
                    loading: on && !preview,
                    alt_run: farm.alt_run,
                    resume_checked: farm.resume_checked,
                    ..BadgeFarmState::default()
                };
                if preview {
                    return vec![];
                }
                if on {
                    let mut effects = ask(FarmAsk::Load);
                    effects.push(Effect::ListSavedAccounts);
                    return effects;
                }
                let mut effects = vec![];
                if was_running {
                    effects.extend(ask(FarmAsk::Stop));
                }
                if let Some(ledger) = forget {
                    effects.extend(ask(FarmAsk::Save(ledger)));
                }
                if alt_running {
                    effects.extend(ask(FarmAsk::AltStop));
                }
                if blank_live {
                    effects.push(Effect::Backend(Command::Voice(voice::Command::StopLive)));
                }
                return effects;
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
                if pinned.len() < usize::from(MAX_SLOTS)
                    && !pinned.iter().any(|known| known.id == game.id)
                {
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
                    if std::mem::take(&mut farm.ledger.time_running) {
                        return self.badge_farm_save();
                    }
                    return vec![];
                }
                farm.ended = None;
                farm.run = Some(FarmRun {
                    mode: Some(crate::badge_farm::FarmMode::Time),
                    needed_ms: needed as u64,
                    ..FarmRun::default()
                });
                farm.ledger.time_running = true;
                let mut effects = ask(FarmAsk::Time {
                    pinned: farm.ledger.pinned.clone(),
                    slots: farm.ledger.slots.max(1),
                    needed_ms: needed as u64,
                    exclude: farm.ledger.claimed.clone(),
                });
                effects.extend(self.badge_farm_save());
                return effects;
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
                    farm.ledger.time_running = false;
                    let mut effects = ask(FarmAsk::Stop);
                    effects.extend(self.badge_farm_save());
                    return effects;
                }
            }
            FarmInput::ResetLocal => {
                farm.ledger.live_ms = 0;
                farm.ledger.claimed.clear();
                return self.badge_farm_save();
            }
            FarmInput::DismissEnded => farm.ended = None,
            FarmInput::StreamAlt(id) => {
                if farm.alt_running() || farm.ledger.stream_alt == id {
                    return vec![];
                }
                farm.ledger.stream_alt = id;
                return self.badge_farm_save();
            }
            FarmInput::StartStream => {
                if farm.alt_running() || preview || farm.ledger.user.is_empty() {
                    return vec![];
                }
                if farm.ledger.stream_alt.is_empty() || farm.ledger.stream_alt == farm.ledger.user {
                    farm.alt = Some(AltNote::Ended(Some(
                        "Pick the second account first.".to_owned(),
                    )));
                    return vec![];
                }
                let Some((guild, channel)) = super::server_call(&self.state.voice) else {
                    farm.alt = Some(AltNote::Ended(Some(
                        "Join a voice channel of a server first.".to_owned(),
                    )));
                    return vec![];
                };
                farm.alt = Some(AltNote::Connecting);
                farm.alt_run += 1;
                let mut effects = ask(FarmAsk::AltStart {
                    run: farm.alt_run,
                    account: farm.ledger.stream_alt.clone(),
                    guild,
                    channel,
                });
                // A stream already going is watched as it is.
                if self.state.voice.sharing.is_none() {
                    farm.blank_live = true;
                    farm.blank = None;
                    effects.push(Effect::Backend(Command::Voice(voice::Command::GoLiveBlank)));
                }
                return effects;
            }
            FarmInput::StopStream => {
                let mut effects = vec![];
                if farm.alt_running() {
                    farm.alt = None;
                    effects.extend(ask(FarmAsk::AltStop));
                }
                farm.blank = None;
                if std::mem::take(&mut farm.blank_live) {
                    effects.push(Effect::Backend(Command::Voice(voice::Command::StopLive)));
                }
                return effects;
            }
        }
        vec![]
    }

    /// Whether the blank stream BadgeFarmer started is still the one live,
    /// forgetting it once it isn't: the call left, or its stream ended (a
    /// stream started since is the person's own, which StopLive would end).
    pub(super) fn blank_still_live(&mut self) -> bool {
        let call = &self.state.voice;
        let farm = &mut self.state.badge_farm;
        if !farm.blank_live {
            return false;
        }
        let there = matches!(
            call.phase,
            voice::Phase::Connected | voice::Phase::Reconnecting
        );
        let still = there
            && match (&call.sharing, &farm.blank) {
                // Seen live the first time since it was asked for: that's it.
                (Some(sharing), None) => {
                    farm.blank = Some(sharing.frames.clone());
                    true
                }
                (Some(sharing), Some(blank)) => std::sync::Arc::ptr_eq(&sharing.frames, blank),
                // Asked for, not live yet.
                (None, None) => true,
                // It was live, and ended.
                (None, Some(_)) => false,
            };
        if !still {
            farm.blank_live = false;
            farm.blank = None;
        }
        still
    }

    /// After a start over with BadgeFarmer on: the new account's badges
    /// are read, once Discord is online for it, as turning it on does.
    #[cfg(feature = "discord")]
    pub(super) fn badge_farm_reload(&mut self) -> Vec<Effect> {
        let farm = &mut self.state.badge_farm;
        if !self.state.discord_online || !farm.on || !std::mem::take(&mut farm.reload) {
            return vec![];
        }
        farm.loading = !self.state.preview;
        if self.state.preview {
            return vec![];
        }
        let mut effects = ask(FarmAsk::Load);
        effects.push(Effect::ListSavedAccounts);
        effects
    }

    fn badge_farm_save(&self) -> Vec<Effect> {
        let farm = &self.state.badge_farm;
        if self.state.preview || farm.ledger.user.is_empty() {
            return vec![];
        }
        ask(FarmAsk::Save(farm.ledger.clone()))
    }

    pub(super) fn badge_farm_answered(&mut self, answer: FarmAnswer) -> Vec<Effect> {
        self.blank_still_live();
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
                farm.progress = Some(*progress);
                if farm.ledger.user != user {
                    farm.ledger = ledger.unwrap_or_else(|| FarmLedger::new(&user));
                    if farm.ledger.slots == 0 {
                        farm.ledger.slots = 1;
                    }
                }
                // Game Time was running before a restart or a crash: started
                // again on the first read after startup, not on a Sync.
                if farm.ledger.user.is_empty() {
                    return vec![];
                }
                let first = !std::mem::replace(&mut farm.resume_checked, true);
                if first && farm.ledger.time_running && farm.run.is_none() {
                    return self.badge_farm_input(FarmInput::StartTime);
                }
            }
            FarmAnswer::Unread(progress) => {
                farm.loading = false;
                farm.progress = Some(*progress);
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
                let time = farm
                    .run
                    .take()
                    .is_some_and(|run| run.mode == Some(crate::badge_farm::FarmMode::Time));
                farm.ended = Some((reached, words));
                // Ended, reached or failed: it's not running any more, so
                // it doesn't start again with BACKCORD or the next read
                // (a crash, which never says it ended, still does).
                if time && std::mem::take(&mut farm.ledger.time_running) {
                    return self.badge_farm_save();
                }
            }
            FarmAnswer::Alt { run, note } => {
                // An answer after Stop, or from before the last Start, is
                // an old run's.
                if farm.alt.is_none() || run != farm.alt_run {
                    return vec![];
                }
                let ended = matches!(note, AltNote::Ended(_));
                let mut effects = vec![];
                // A captcha to join: the person solves it in the browser.
                if let AltNote::Captcha(_, page) = &note {
                    effects.push(Effect::OpenPage(page.clone()));
                }
                farm.alt = Some(note);
                if ended {
                    farm.blank = None;
                    if std::mem::take(&mut farm.blank_live) {
                        effects.push(Effect::Backend(Command::Voice(voice::Command::StopLive)));
                    }
                }
                return effects;
            }
        }
        vec![]
    }
}
