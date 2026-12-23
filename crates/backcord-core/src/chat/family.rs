//! What Family Center's page asks of Discord and is answered. None of it
//! is written anywhere, and none of the types prints a code.

pub use backcord_discord::family_center::{
    Change as FamilyChange, Code as FamilyCode, Entry as FamilyEntry, Kind as FamilyKind,
    Link as FamilyLink, MOST_TEENS as MOST_FAMILY_LINKS, Overview as FamilyOverview,
    State as FamilyLinkState, Tally as FamilyTally, Week as FamilyWeek,
    link_address as family_link_address, read_link as read_family_link,
};

/// Something Family Center's page asks of Discord. `serial` is the page's
/// opening it's for: the answer to one closed since is dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FamilyAsk {
    Overview { serial: u64 },
    Code { serial: u64 },
    Change { serial: u64, change: FamilyChange },
}

/// Why Family Center couldn't be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FamilyFailure {
    pub why: String,
    /// Discord won't give it to this account: asking again won't help.
    pub refused: bool,
}

/// What Discord answered a [`FamilyAsk`] with, or told the page.
#[derive(Clone, Debug)]
pub enum FamilyAnswer {
    Overview {
        serial: u64,
        result: Result<FamilyOverview, FamilyFailure>,
    },
    Code {
        serial: u64,
        result: Result<FamilyCode, FamilyFailure>,
    },
    /// The code that worked until `expires` stopped working.
    CodeExpired { expires: u64 },
    Change {
        serial: u64,
        result: Result<(), String>,
    },
    /// A link may have changed on Discord.
    Changed,
}
