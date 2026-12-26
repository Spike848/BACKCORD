//! BadgeFarmer's runs on Discord (see `crate::badge_farm`): Game Time
//! shows its games as played and sends their heartbeats, every five
//! minutes, as the desktop client does for a game it detects; Game Variety
//! sends each unused game's launch and a couple of minutes' play, twenty
//! games a request. One run at a time; a new one, or Stop, ends the last.

use std::collections::HashSet;

use backcord_discord::{
    badge_farm::{self as farm, ScienceEvent},
    service::Discord,
};
use rand::seq::SliceRandom;
use tokio::time::{Duration, Instant};

use super::*;
use crate::badge_farm::{AltNote, FarmAnswer, FarmAsk, FarmGame, FarmLedger, FarmMode, FarmRun};
use crate::clock::now_ms;

/// How often a Game Time run looks at the clock.
const TICK: Duration = Duration::from_secs(8);
/// How often Game Time's counted time is told, to be kept.
const COUNT_EVERY: Duration = Duration::from_secs(24);
/// A game's heartbeat, as the desktop client sends one.
const BEAT_EVERY_MS: u64 = 5 * 60 * 1000;
/// Time played that counts, the least.
const LEAST_MS: u64 = 60_000;
/// How long Game Time shows the same unused games before others.
const ROTATE_MS: u64 = 12 * 60 * 60 * 1000;
/// Game Variety's games a request, and the wait between requests.
const BATCH: usize = 20;
const BATCH_GAP: Duration = Duration::from_millis(550);
/// How long until a ledger the system won't read is read again.
const LEDGER_AGAIN: Duration = Duration::from_secs(15);
/// Failed requests in a row before a run stops.
const MOST_FAILURES: u32 = 5;

/// The run going on, if any, and the second account watching this one's
/// streams, beside it.
#[derive(Default)]
pub(super) struct BadgeFarm {
    run: Option<tokio::task::JoinHandle<()>>,
    /// Stops the watching account, which then leaves the call and signs out.
    alt: Option<tokio::sync::oneshot::Sender<()>>,
    /// The badges and the ledger being read, which may wait for the ledger's
    /// key: not past the account.
    load: Option<tokio::task::JoinHandle<()>>,
    /// The ledger kept was read: until then none is written over it.
    ledger_read: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Saves asked so far, and the latest one written: saves run on their
    /// own threads and may finish out of order, so an older one never
    /// writes over a newer (Game Time left running after a quick Stop).
    saves_asked: u64,
    saved: std::sync::Arc<std::sync::Mutex<u64>>,
}

impl Drop for BadgeFarm {
    fn drop(&mut self) {
        self.stop();
        self.stop_alt();
        if let Some(load) = self.load.take() {
            load.abort();
        }
    }
}

pub(super) fn alt_note(status: backcord_discord::alt_viewer::Status) -> AltNote {
    use backcord_discord::alt_viewer::Status;
    match status {
        Status::Connecting => AltNote::Connecting,
        Status::WaitingCall(name) => AltNote::WaitingCall(name),
        Status::WaitingStream(name) => AltNote::WaitingStream(name),
        Status::Watching(name) => AltNote::Watching(name),
        Status::InCall(name) => AltNote::InCall(name),
        Status::Joining(name) => AltNote::Joining(name),
        Status::Captcha(name, page) => AltNote::Captcha(name, page),
        Status::Refused(name, why) => {
            use crate::badge_farm::JoinRefusal;
            use backcord_discord::alt_viewer::Refusal;
            AltNote::Refused(
                name,
                match why {
                    Refusal::Full => JoinRefusal::Full,
                    Refusal::NoPermission => JoinRefusal::NoPermission,
                    Refusal::NotInServer => JoinRefusal::NotInServer,
                    Refusal::NoAnswer => JoinRefusal::NoAnswer,
                },
            )
        }
        Status::Ended(why) => AltNote::Ended(why),
    }
}

fn into_core(game: &farm::FarmGame) -> FarmGame {
    FarmGame {
        id: game.id.clone(),
        name: game.name.clone(),
        exe: game.exe.clone(),
    }
}

fn from_core(game: &FarmGame) -> farm::FarmGame {
    farm::FarmGame {
        id: game.id.clone(),
        name: game.name.clone(),
        exe: game.exe.clone(),
    }
}

impl BadgeFarm {
    fn stop(&mut self) {
        if let Some(run) = self.run.take() {
            run.abort();
            farm::show(None, 0);
        }
    }

    fn stop_alt(&mut self) {
        if let Some(stop) = self.alt.take() {
            let _ = stop.send(());
        }
    }

    pub(super) fn command(
        &mut self,
        ask: FarmAsk,
        discord: &Discord,
        events: &UnboundedSender<Event>,
    ) {
        let (discord, sent) = (discord.clone(), events.clone());
        let say = move |answer| {
            let _ = sent.send(Event::BadgeFarm(answer));
        };
        let user = discord
            .snapshots()
            .borrow()
            .user_id
            .clone()
            .unwrap_or_default();
        match ask {
            FarmAsk::Load => {
                let ledger_read = self.ledger_read.clone();
                let load = tokio::spawn(async move {
                    // At startup Discord may not have said who this is yet:
                    // wait for it, so a run kept from before can start again.
                    let mut user = user;
                    let mut snapshots = discord.snapshots();
                    while user.is_empty() {
                        if let Some(id) = snapshots
                            .borrow_and_update()
                            .user_id
                            .clone()
                            .filter(|id| !id.is_empty())
                        {
                            user = id;
                            continue;
                        }
                        let changed =
                            tokio::time::timeout(Duration::from_secs(600), snapshots.changed())
                                .await;
                        if !matches!(changed, Ok(Ok(()))) {
                            break;
                        }
                    }
                    let read = || async {
                        tokio::task::spawn_blocking(
                            backcord_discord::cache::read_badge_farm::<FarmLedger>,
                        )
                        .await
                        .ok()
                        .flatten()
                    };
                    let mut kept = read().await;
                    let progress = discord
                        .farm_badges()
                        .await
                        .map(|badges| {
                            let read: Vec<_> = badges
                                .iter()
                                .map(|badge| {
                                    let current = badge.tiers.iter().find(|tier| {
                                        Some(&tier.key) == badge.current_tier.as_ref()
                                    });
                                    (
                                        badge.name.clone(),
                                        badge.info.clone(),
                                        current
                                            .map(|tier| tier.name.clone())
                                            .or_else(|| badge.current_tier.clone()),
                                        badge.tiers.iter().map(|tier| tier.name.clone()).collect(),
                                    )
                                })
                                .collect();
                            crate::badge_farm::progress(&read)
                        })
                        .map_err(|error| {
                            format!("Couldn't read your badges: {}", in_words(&error))
                        });
                    if kept.is_none() {
                        say(FarmAnswer::Unread(Box::new(progress.clone())));
                    }
                    let kept = loop {
                        if let Some(kept) = kept {
                            break kept;
                        }
                        if backcord_discord::cache::waits_for_key() {
                            backcord_discord::cache::key_comes().await;
                        } else {
                            tokio::time::sleep(LEDGER_AGAIN).await;
                        }
                        kept = read().await;
                    };
                    ledger_read.store(true, std::sync::atomic::Ordering::Relaxed);
                    let ledger = kept.filter(|ledger| ledger.user == user);
                    say(FarmAnswer::Loaded {
                        user,
                        progress: Box::new(progress),
                        ledger,
                    });
                });
                // Sync again: this one reads it all.
                if let Some(before) = self.load.replace(load) {
                    before.abort();
                }
            }
            FarmAsk::Search(query) => {
                tokio::spawn(async move {
                    let query = query.trim().to_lowercase();
                    let found = discord
                        .farm_games()
                        .await
                        .map(|games| {
                            games
                                .iter()
                                .filter(|game| game.name.to_lowercase().contains(&query))
                                .take(12)
                                .map(into_core)
                                .collect()
                        })
                        .map_err(|error| {
                            format!("Couldn't read Discord's game list: {}", in_words(&error))
                        });
                    say(FarmAnswer::Found(found));
                });
            }
            FarmAsk::Save(ledger) => {
                if !self.ledger_read.load(std::sync::atomic::Ordering::Relaxed) {
                    return;
                }
                self.saves_asked += 1;
                let (asked, saved) = (self.saves_asked, self.saved.clone());
                tokio::task::spawn_blocking(move || {
                    // One at a time, and only if none newer went first.
                    let mut written = saved
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if *written > asked {
                        return;
                    }
                    *written = asked;
                    backcord_discord::cache::keep_badge_farm(&ledger);
                });
            }
            FarmAsk::Stop => self.stop(),
            FarmAsk::AltStart {
                run,
                account,
                guild,
                channel,
            } => {
                self.stop_alt();
                let (stop, stopped) = tokio::sync::oneshot::channel();
                self.alt = Some(stop);
                tokio::spawn(async move {
                    let login = super::henchmen::login(&account).await;
                    match login {
                        Ok(token) => {
                            backcord_discord::alt_viewer::run(
                                token,
                                user,
                                Some((guild, channel)),
                                backcord_discord::alt_viewer::Follow {
                                    watch: true,
                                    quiet: true,
                                    stay: false,
                                    control: None,
                                    invite: None,
                                },
                                stopped,
                                move |status| {
                                    say(FarmAnswer::Alt {
                                        run,
                                        note: alt_note(status),
                                    });
                                },
                            )
                            .await;
                        }
                        Err(error) => {
                            say(FarmAnswer::Alt {
                                run,
                                note: AltNote::Ended(Some(in_words(&error))),
                            });
                        }
                    }
                });
            }
            FarmAsk::AltStop => self.stop_alt(),
            FarmAsk::Time {
                pinned,
                slots,
                needed_ms,
                exclude,
            } => {
                self.stop();
                self.run = Some(tokio::spawn(time(
                    discord, user, pinned, slots, needed_ms, exclude, say,
                )));
            }
            FarmAsk::Variety {
                count,
                minutes,
                exclude,
            } => {
                self.stop();
                self.run = Some(tokio::spawn(variety(
                    discord, user, count, minutes, exclude, say,
                )));
            }
        }
    }
}

/// `count` unused games of `games`, not in `exclude`, in no order.
fn fresh(games: &[farm::FarmGame], count: usize, exclude: &HashSet<String>) -> Vec<farm::FarmGame> {
    let mut unused: Vec<&farm::FarmGame> = games
        .iter()
        .filter(|game| !exclude.contains(&game.id))
        .collect();
    unused.shuffle(&mut rand::rng());
    unused.into_iter().take(count).cloned().collect()
}

/// A game shown by Game Time: its heartbeats' session, the time since the
/// last, and whether the first went.
struct Slot {
    game: farm::FarmGame,
    session: String,
    since_ms: u64,
    last_beat: u64,
    started: bool,
}

impl Slot {
    fn new(game: farm::FarmGame, now: u64) -> Self {
        Self {
            game,
            session: farm::new_id(),
            since_ms: 0,
            last_beat: now,
            started: false,
        }
    }
}

async fn time(
    discord: Discord,
    user: String,
    pinned: Vec<FarmGame>,
    slots: u8,
    needed_ms: u64,
    exclude: Vec<String>,
    say: impl Fn(FarmAnswer),
) {
    let pinned: Vec<farm::FarmGame> = pinned.iter().map(from_core).collect();
    let mut shown_ever: HashSet<String> = exclude.into_iter().collect();
    let catalogue = if pinned.is_empty() {
        match discord.farm_games().await {
            Ok(games) => Some(games),
            Err(error) => {
                say(FarmAnswer::Ended {
                    reached: false,
                    words: format!("Couldn't read Discord's game list: {}", in_words(&error)),
                });
                return;
            }
        }
    } else {
        None
    };
    let pick = |shown_ever: &HashSet<String>| -> Vec<farm::FarmGame> {
        match &catalogue {
            Some(games) => fresh(
                games,
                usize::from(slots.clamp(1, crate::badge_farm::MAX_SLOTS)),
                shown_ever,
            ),
            None => pinned.clone(),
        }
    };
    let mut games = pick(&shown_ever);
    if games.is_empty() {
        say(FarmAnswer::Ended {
            reached: false,
            words: "There's no game left to show.".to_owned(),
        });
        return;
    }
    let mut mounted = now_ms();
    let mut slots: Vec<Slot> = games
        .drain(..)
        .map(|game| Slot::new(game, mounted))
        .collect();
    for slot in &slots {
        shown_ever.insert(slot.game.id.clone());
    }
    say(FarmAnswer::Claimed(
        slots.iter().map(|slot| slot.game.id.clone()).collect(),
    ));
    farm::show(slots.first().map(|slot| &slot.game), mounted);
    let mut run = FarmRun {
        mode: Some(FarmMode::Time),
        games: slots.iter().map(|slot| slot.game.name.clone()).collect(),
        needed_ms,
        ..FarmRun::default()
    };
    say(FarmAnswer::Running(run.clone()));
    let mut last = Instant::now();
    let mut told = Instant::now();
    let mut uncounted = 0u64;
    let mut failures = 0;
    while run.done_ms < needed_ms {
        tokio::time::sleep(TICK).await;
        let now = now_ms();
        let delta = u64::try_from(last.elapsed().min(TICK * 3).as_millis()).unwrap_or(0);
        last = Instant::now();
        run.done_ms += delta;
        uncounted += delta;
        let mut sent = Vec::new();
        for slot in &mut slots {
            slot.since_ms += delta;
            if !slot.started && now.saturating_sub(mounted) >= 15_000 {
                sent.push(ScienceEvent::Launch {
                    game: slot.game.clone(),
                    at_ms: now,
                });
                sent.push(ScienceEvent::Heartbeat {
                    game: slot.game.clone(),
                    session: slot.session.clone(),
                    duration_ms: 0,
                    initial: true,
                    last: false,
                    at_ms: now,
                });
                slot.started = true;
            } else if slot.started
                && now.saturating_sub(slot.last_beat) >= BEAT_EVERY_MS
                && slot.since_ms >= LEAST_MS
            {
                sent.push(ScienceEvent::Heartbeat {
                    game: slot.game.clone(),
                    session: slot.session.clone(),
                    duration_ms: slot.since_ms,
                    initial: false,
                    last: false,
                    at_ms: now,
                });
                slot.since_ms = 0;
                slot.last_beat = now;
            }
        }
        if !sent.is_empty() {
            match discord.farm_science(&user, "online", &sent).await {
                Ok(()) => {
                    failures = 0;
                    run.beats += 1;
                    run.note = None;
                }
                Err(error) => {
                    failures += 1;
                    let why = in_words(&error);
                    run.note = Some(format!("Discord refused a heartbeat: {why}"));
                    if failures >= MOST_FAILURES {
                        finish(&discord, &user, &slots).await;
                        farm::show(None, 0);
                        say(FarmAnswer::Counted(uncounted));
                        say(FarmAnswer::Ended {
                            reached: false,
                            words: format!(
                                "Stopped after {MOST_FAILURES} refusals in a row: {why}"
                            ),
                        });
                        return;
                    }
                }
            }
        }
        if told.elapsed() >= COUNT_EVERY {
            say(FarmAnswer::Counted(std::mem::take(&mut uncounted)));
            told = Instant::now();
        }
        // Unused games give way to others now and then.
        if catalogue.is_some() && now.saturating_sub(mounted) >= ROTATE_MS {
            finish(&discord, &user, &slots).await;
            let next = pick(&shown_ever);
            if !next.is_empty() {
                mounted = now_ms();
                slots = next
                    .into_iter()
                    .map(|game| Slot::new(game, mounted))
                    .collect();
                for slot in &slots {
                    shown_ever.insert(slot.game.id.clone());
                }
                say(FarmAnswer::Claimed(
                    slots.iter().map(|slot| slot.game.id.clone()).collect(),
                ));
                farm::show(slots.first().map(|slot| &slot.game), mounted);
                run.games = slots.iter().map(|slot| slot.game.name.clone()).collect();
            }
        }
        say(FarmAnswer::Running(run.clone()));
    }
    finish(&discord, &user, &slots).await;
    farm::show(None, 0);
    say(FarmAnswer::Counted(uncounted));
    say(FarmAnswer::Ended {
        reached: true,
        words: "Game Time reached its target. Discord updates the badge in a day or two."
            .to_owned(),
    });
}

/// Each game's last heartbeat, with the time since the one before.
async fn finish(discord: &Discord, user: &str, slots: &[Slot]) {
    let now = now_ms();
    let sent: Vec<ScienceEvent> = slots
        .iter()
        .filter(|slot| slot.started && slot.since_ms >= LEAST_MS)
        .map(|slot| ScienceEvent::Heartbeat {
            game: slot.game.clone(),
            session: slot.session.clone(),
            duration_ms: slot.since_ms,
            initial: false,
            last: true,
            at_ms: now,
        })
        .collect();
    if !sent.is_empty()
        && let Err(error) = discord.farm_science(user, "online", &sent).await
    {
        tracing::warn!(
            error = format!("{error:#}"),
            "BadgeFarmer's last heartbeats weren't taken"
        );
    }
}

async fn variety(
    discord: Discord,
    user: String,
    count: u32,
    minutes: u32,
    exclude: Vec<String>,
    say: impl Fn(FarmAnswer),
) {
    let games = match discord.farm_games().await {
        Ok(games) => games,
        Err(error) => {
            say(FarmAnswer::Ended {
                reached: false,
                words: format!("Couldn't read Discord's game list: {}", in_words(&error)),
            });
            return;
        }
    };
    let exclude: HashSet<String> = exclude.into_iter().collect();
    let chosen = fresh(&games, usize::try_from(count).unwrap_or(0), &exclude);
    if chosen.is_empty() {
        say(FarmAnswer::Ended {
            reached: false,
            words: "There's no unused game left to claim.".to_owned(),
        });
        return;
    }
    let length = u64::from(minutes.clamp(1, 24 * 60)) * 60_000;
    let mut run = FarmRun {
        mode: Some(FarmMode::Variety),
        needed_games: u32::try_from(chosen.len()).unwrap_or(u32::MAX),
        ..FarmRun::default()
    };
    // Played one after another, each ending before the next began, going
    // back from now.
    let mut cursor = now_ms();
    let mut failures = 0;
    let mut batches = chosen.chunks(BATCH).peekable();
    while let Some(batch) = batches.next() {
        let mut sent = Vec::new();
        for game in batch {
            let gap = 20_000 + rand::random_range(0..70_000);
            let start = cursor.saturating_sub(length + gap).max(LEAST_MS);
            cursor = start;
            let end = start + length;
            let session = farm::new_id();
            sent.push(ScienceEvent::Launch {
                game: game.clone(),
                at_ms: start,
            });
            sent.push(ScienceEvent::Heartbeat {
                game: game.clone(),
                session: session.clone(),
                duration_ms: 0,
                initial: true,
                last: false,
                at_ms: start,
            });
            sent.push(ScienceEvent::Heartbeat {
                game: game.clone(),
                session,
                duration_ms: length,
                initial: false,
                last: true,
                at_ms: end,
            });
        }
        farm::show(batch.first(), now_ms());
        run.games = vec![batch[0].name.clone()];
        say(FarmAnswer::Running(run.clone()));
        loop {
            match discord.farm_science(&user, "online", &sent).await {
                Ok(()) => {
                    failures = 0;
                    run.beats += 1;
                    run.done_games += u32::try_from(batch.len()).unwrap_or(0);
                    run.note = None;
                    say(FarmAnswer::Claimed(
                        batch.iter().map(|game| game.id.clone()).collect(),
                    ));
                    break;
                }
                Err(error) => {
                    failures += 1;
                    let why = in_words(&error);
                    run.note = Some(format!("Discord refused a request: {why}"));
                    say(FarmAnswer::Running(run.clone()));
                    if failures >= MOST_FAILURES {
                        farm::show(None, 0);
                        say(FarmAnswer::Ended {
                            reached: false,
                            words: format!(
                                "Stopped after {MOST_FAILURES} refusals in a row: {why}"
                            ),
                        });
                        return;
                    }
                    tokio::time::sleep(Duration::from_secs(3)).await;
                }
            }
        }
        say(FarmAnswer::Running(run.clone()));
        if batches.peek().is_some() {
            tokio::time::sleep(BATCH_GAP).await;
        }
    }
    farm::show(None, 0);
    say(FarmAnswer::Ended {
        reached: true,
        words: format!(
            "Claimed {} new games. Discord updates the badge in a day or two.",
            run.done_games
        ),
    });
}
