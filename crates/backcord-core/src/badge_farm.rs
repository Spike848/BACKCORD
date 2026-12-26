//! BadgeFarmer, ported from aboveproof's plug-in for Equicord and Vencord
//! (https://github.com/aboveproof/BadgeFarmer, GPL-3.0): Discord's Game
//! Time, Game Variety and Streaming badges, their tiers, this account's
//! progress on them, and what the settings ask of Discord to raise it.
//!
//! Game Time counts live: a game shows as played on the profile while
//! heartbeats tell Discord it runs, at one hour an hour. Game Variety claims
//! Windows games this account never played, a couple of minutes each, in a
//! few seconds. Streaming counts only real Go Live streams someone watches,
//! so BadgeFarmer leaves it to a stream started as usual. Discord updates
//! the badges a day or two later.

use serde::{Deserialize, Serialize};

/// One of the three badges that level up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Track {
    Time,
    Variety,
    Stream,
}

impl Track {
    pub const ALL: [Self; 3] = [Self::Time, Self::Variety, Self::Stream];

    /// The badge's name, as Discord's directory gives it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Time => "Game Time",
            Self::Variety => "Game Variety",
            Self::Stream => "Streaming",
        }
    }

    /// What it counts: hours, or games.
    pub fn unit(self) -> &'static str {
        match self {
            Self::Variety => "games",
            Self::Time | Self::Stream => "hours",
        }
    }

    pub fn tiers(self) -> &'static [Tier; 10] {
        match self {
            Self::Time => &TIME_TIERS,
            Self::Variety => &VARIETY_TIERS,
            Self::Stream => &STREAM_TIERS,
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Time => 0,
            Self::Variety => 1,
            Self::Stream => 2,
        }
    }
}

/// A tier: its name and what reaches it, in hours or games.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tier {
    pub name: &'static str,
    pub at: u32,
}

const fn tier(name: &'static str, at: u32) -> Tier {
    Tier { name, at }
}

pub const TIME_TIERS: [Tier; 10] = [
    tier("Casual", 1),
    tier("Recreational", 5),
    tier("Dedicated", 20),
    tier("Committed", 75),
    tier("Serious", 150),
    tier("Devoted", 300),
    tier("Seasoned", 500),
    tier("Ironclad", 1_000),
    tier("Unshakeable", 2_000),
    tier("Eternal", 5_000),
];
pub const VARIETY_TIERS: [Tier; 10] = [
    tier("Sampler", 2),
    tier("Dabbler", 5),
    tier("Enthusiast", 10),
    tier("Ranger", 15),
    tier("Explorer", 20),
    tier("Adventurer", 30),
    tier("Voyager", 40),
    tier("Maverick", 60),
    tier("Polymath", 80),
    tier("Universalist", 100),
];
pub const STREAM_TIERS: [Tier; 10] = [
    tier("Newcomer", 1),
    tier("Fledgling", 5),
    tier("Breakout", 20),
    tier("Standout", 75),
    tier("Trendsetter", 150),
    tier("Headliner", 300),
    tier("Star", 500),
    tier("Sensation", 1_000),
    tier("Visionary", 2_000),
    tier("Phenomenon", 5_000),
];

/// The most games Game Time shows at once.
pub const MAX_SLOTS: u8 = 5;

/// The tier `value` reaches, by its place.
pub fn reached(track: Track, value: f64) -> Option<usize> {
    track
        .tiers()
        .iter()
        .rposition(|tier| value >= f64::from(tier.at))
}

/// A game Discord detects on Windows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FarmGame {
    pub id: String,
    pub name: String,
    pub exe: String,
}

/// A badge's progress as Discord's directory tells it: the tier reached,
/// by its place, and the hours or games its words say, at least the tier's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackProgress {
    pub tier: Option<usize>,
    pub value: f64,
    /// What Discord says of it, such as "120 hours played".
    pub info: String,
}

/// What BadgeFarmer keeps on this computer, by account: what it added that
/// Discord may not show yet, the games it claimed, and its settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FarmLedger {
    pub user: String,
    /// Game Time it added, in milliseconds.
    pub live_ms: u64,
    /// The games Game Variety claimed, and those Game Time showed.
    pub claimed: Vec<String>,
    /// The games Game Time shows, chosen; none picks unused ones.
    pub pinned: Vec<FarmGame>,
    /// How many games Game Time shows at once, 1 to [`MAX_SLOTS`].
    pub slots: u8,
    /// The tiers aimed at, by place, for Game Time and Game Variety.
    pub time_target: usize,
    pub variety_target: usize,
    /// Minutes each game Game Variety claims is played.
    pub variety_minutes: u32,
    /// The saved account that watches this account's streams, by id.
    pub stream_alt: String,
    /// Game Time was running when BACKCORD last stopped, or crashed: it
    /// starts again once BACKCORD is back and the badges are read. Stop, or
    /// reaching the tier, clears it.
    pub time_running: bool,
}

impl FarmLedger {
    /// A new account's: one game at a time, aiming at the last tiers.
    pub fn new(user: &str) -> Self {
        Self {
            user: user.to_owned(),
            slots: 1,
            time_target: 9,
            variety_target: 9,
            variety_minutes: 2,
            ..Self::default()
        }
    }
}

/// What's running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FarmMode {
    Time,
    Variety,
}

/// How a run stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FarmRun {
    pub mode: Option<FarmMode>,
    /// The games shown or being claimed now, by name.
    pub games: Vec<String>,
    /// Heartbeats Discord took this run.
    pub beats: u32,
    /// Game Time: milliseconds counted this run, and needed.
    pub done_ms: u64,
    pub needed_ms: u64,
    /// Game Variety: games claimed this run, and to claim.
    pub done_games: u32,
    pub needed_games: u32,
    /// Why it's waiting, or the last refusal it's past.
    pub note: Option<String>,
}

/// What BadgeFarmer asks of Discord.
#[derive(Clone, Debug, PartialEq)]
pub enum FarmAsk {
    /// This account's badges, and what's kept for it here.
    Load,
    /// The games whose names have `query`, from Discord's list.
    Search(String),
    /// Keeps `ledger` on this computer.
    Save(FarmLedger),
    /// Game Time: shows `pinned` (or `slots` unused games, not in
    /// `exclude`) for `needed_ms`, with heartbeats.
    Time {
        pinned: Vec<FarmGame>,
        slots: u8,
        needed_ms: u64,
        exclude: Vec<String>,
    },
    /// Game Variety: claims `count` games not in `exclude`, each played
    /// `minutes`.
    Variety {
        count: u32,
        minutes: u32,
        exclude: Vec<String>,
    },
    Stop,
    /// Streaming: the saved account `account` follows this account into
    /// its voice channel and watches its streams, taking nothing.
    /// `guild` and `channel` are where this account is in voice now.
    AltStart {
        /// Which Start this is, carried in its answers.
        run: u64,
        account: String,
        guild: String,
        channel: String,
    },
    AltStop,
}

/// How the account watching this one's streams stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AltNote {
    Connecting,
    /// Signed in as this name, waiting for this account to join a call.
    WaitingCall(String),
    /// In the call, waiting for the stream.
    WaitingStream(String),
    Watching(String),
    /// In the call, keeping this account company (Summon Henchmen).
    InCall(String),
    /// Joining this account's server by an invite first.
    Joining(String),
    /// Discord asked for a captcha to join it: the name, and the page
    /// where this account's person solves it.
    Captcha(String, String),
    /// Discord doesn't let it into the call, asked a few times: the name,
    /// and why. It keeps asking, in case a place frees up.
    Refused(String, JoinRefusal),
    /// Stopped, with why when it wasn't asked to.
    Ended(Option<String>),
}

/// Why Discord doesn't let a henchman into the call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinRefusal {
    /// The channel is at its user limit.
    Full,
    /// It may not see the channel or connect to it.
    NoPermission,
    /// It isn't in the server.
    NotInServer,
    /// Discord didn't say why.
    NoAnswer,
}

impl JoinRefusal {
    /// Why, after henchmen's names in a notice.
    pub fn reason(self) -> &'static str {
        match self {
            Self::Full => "channel full",
            Self::NoPermission => "no permission",
            Self::NotInServer => "not in the server",
            Self::NoAnswer => "Discord didn't let them in",
        }
    }

    /// Why, as a henchman's line in the list shows it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Full => "Channel full",
            Self::NoPermission => "No permission",
            Self::NotInServer => "Not in the server",
            Self::NoAnswer => "Discord didn't let it in",
        }
    }
}

/// What came of it.
#[derive(Clone, Debug, PartialEq)]
pub enum FarmAnswer {
    /// The badges' progress, by [`Track::ALL`], or why not; and what's
    /// kept here for the account, if anything.
    Loaded {
        user: String,
        /// Boxed: the other answers are small.
        progress: Box<Result<[TrackProgress; 3], String>>,
        ledger: Option<FarmLedger>,
    },
    /// The badges' progress alone, as what's kept here for the account can't
    /// be read yet: [`Self::Loaded`] comes once it can. Until then there's no
    /// ledger, and none is kept: a new one would take its place.
    Unread(Box<Result<[TrackProgress; 3], String>>),
    Found(Result<Vec<FarmGame>, String>),
    /// How the run stands.
    Running(FarmRun),
    /// Game Time counted `ms` more since the last.
    Counted(u64),
    /// Games claimed, or shown, for good.
    Claimed(Vec<String>),
    /// The run ended: with what it says, and whether it reached its end.
    Ended {
        reached: bool,
        words: String,
    },
    /// How the account watching the streams stands, for the Start
    /// `run` (see [`FarmAsk::AltStart`]): one stopped may still answer
    /// after the next began.
    Alt {
        run: u64,
        note: AltNote,
    },
}

/// Reads a badge's progress from the directory's badges: by its name, or
/// its tiers' names, its tier, and the number its words or tier say.
pub fn progress(badges: &[(String, String, Option<String>, Vec<String>)]) -> [TrackProgress; 3] {
    let mut found: [TrackProgress; 3] = Default::default();
    for (name, info, current, tier_names) in badges {
        let Some(track) = Track::ALL.into_iter().find(|track| {
            name.eq_ignore_ascii_case(track.name())
                || track
                    .tiers()
                    .iter()
                    .filter(|tier| {
                        tier_names
                            .iter()
                            .any(|known| known.eq_ignore_ascii_case(tier.name))
                    })
                    .count()
                    >= 3
        }) else {
            continue;
        };
        let tier = current.as_deref().and_then(|current| {
            let current = current.to_lowercase();
            track.tiers().iter().position(|tier| {
                current.contains(&tier.name.to_lowercase())
                    || (tier.name == "Unshakeable" && current.contains("unshakable"))
            })
        });
        let floor = tier.map_or(0.0, |at| f64::from(track.tiers()[at].at));
        let said = number(info).unwrap_or(0.0);
        found[track.index()] = TrackProgress {
            tier: tier.or_else(|| reached(track, said)),
            value: said.max(floor),
            info: info.clone(),
        };
    }
    found
}

/// The first number in `words`, with its thousands' commas or points.
fn number(words: &str) -> Option<f64> {
    let start = words.find(|c: char| c.is_ascii_digit())?;
    let digits: String = words[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | '\u{a0}' | ' '))
        .filter(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_is_read_by_name_or_tiers_with_the_number_said() {
        let badges = vec![
            (
                "Game Time".to_owned(),
                "1,234 hours played".to_owned(),
                Some("game_time_ironclad".to_owned()),
                vec![],
            ),
            (
                "Something".to_owned(),
                String::new(),
                Some("dabbler".to_owned()),
                ["Sampler", "Dabbler", "Enthusiast", "Ranger"]
                    .map(str::to_owned)
                    .to_vec(),
            ),
        ];
        let [time, variety, stream] = progress(&badges);
        assert_eq!((time.tier, time.value), (Some(7), 1234.0));
        assert_eq!((variety.tier, variety.value), (Some(1), 5.0));
        assert_eq!(stream, TrackProgress::default());
    }

    #[test]
    fn tiers_are_reached_at_their_values() {
        assert_eq!(reached(Track::Time, 0.5), None);
        assert_eq!(reached(Track::Time, 5.0), Some(1));
        assert_eq!(reached(Track::Variety, 100.0), Some(9));
    }
}
