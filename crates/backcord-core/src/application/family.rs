//! Family Center, from Settings: the links between this account and a
//! parent's or a teen's, the week's activity Discord shares over one, and
//! the code a teen's account is linked with. Kept in memory while its page
//! is open and dropped as it closes or the account changes; the code only
//! from a press until it's hidden, it ends or the screen is shared. See
//! "Family Center" in docs/discord/README.md.

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::chat::{
    FamilyAnswer, FamilyAsk, FamilyChange, FamilyCode, FamilyEntry, FamilyKind, FamilyLink,
    FamilyLinkState, FamilyOverview, FamilyTally, FamilyWeek, read_family_link,
};

/// What the preview can't do, without Discord.
const PREVIEW: &str = "The preview can't change a Discord account.";
/// Why the code isn't shown to a stream.
const SHARING: &str = "The code stays hidden while you share your screen.";
/// Why what was typed isn't sent.
const NOT_A_LINK: &str = "This isn't a Family Center link.";

/// Never the same twice while BACKCORD runs, also over an account's
/// change, so an answer for the account before is told apart.
fn next_serial() -> u64 {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    SERIAL.fetch_add(1, Ordering::Relaxed) + 1
}

/// Family Center as its page shows it.
#[derive(Clone, Default)]
pub struct Family {
    /// Its page shows: nothing is asked or kept otherwise.
    pub open: bool,
    /// This opening of the page; answers for another are dropped.
    serial: u64,
    /// A link changed while they were being read: they're read once more.
    again: bool,
    pub overview: Loaded<FamilyOverview>,
    /// Discord won't give this account Family Center.
    pub refused: bool,
    /// The code shown, from a press until it's hidden or ends.
    pub code: Option<FamilyCode>,
    pub code_loading: bool,
    pub code_error: Option<String>,
    /// The link of a teen's code, as typed or pasted.
    pub link: String,
    /// Why that link can't be used.
    pub link_error: Option<String>,
    /// The change being asked about, before it's confirmed.
    pub asking: Option<FamilyChange>,
    /// Waiting for Discord to make it.
    pub busy: bool,
    /// Why it failed, in its dialog.
    pub error: Option<String>,
}

/// Neither who is linked nor a code.
impl std::fmt::Debug for Family {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Family")
            .field("open", &self.open)
            .finish_non_exhaustive()
    }
}

impl Family {
    fn hide_code(&mut self) {
        self.code = None;
        self.code_loading = false;
        self.code_error = None;
    }

    /// No answer can come any more.
    pub(super) fn stopped(&mut self) {
        self.again = false;
        self.overview.stopped();
        if std::mem::take(&mut self.code_loading) {
            self.code_error = Some(STOPPED.into());
        }
        if std::mem::take(&mut self.busy) {
            self.error = Some(STOPPED.into());
        }
    }

    /// The screen is shared: a stream mustn't show the code.
    pub(super) fn screen_shared(&mut self) {
        if self.code.is_some() || self.code_loading {
            self.hide_code();
            self.code_error = Some(SHARING.into());
        }
    }
}

/// Something done on Family Center's page.
#[derive(Clone)]
pub enum FamilyInput {
    /// The page showed.
    Open,
    /// The page closed: all of it is dropped.
    Close,
    /// Refresh or Try Again was pressed.
    Load,
    ShowCode,
    HideCode,
    WriteLink(String),
    /// Asks before sending a request with the link written.
    AskRequest,
    /// Asks before a change, or with none stops asking.
    Ask(Option<FamilyChange>),
    Confirm,
}

/// Never the link written, which has a code in it.
impl std::fmt::Debug for FamilyInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FamilyInput")
    }
}

fn preview_entry(id: &str, name: &str) -> FamilyEntry {
    FamilyEntry {
        id: id.into(),
        name: name.into(),
        picture: None,
    }
}

/// The preview's: a parent's account with a teen linked and a request sent.
fn preview_overview() -> FamilyOverview {
    let day = 24 * 60 * 60 * 1000;
    let now = crate::clock::now_ms();
    let people = |count: usize| -> Vec<FamilyEntry> {
        ["Bob", "Carol", "Dave", "Erin", "Frank", "Grace", "Heidi"]
            .iter()
            .take(count)
            .enumerate()
            .map(|(at, name)| preview_entry(&(20 + at).to_string(), name))
            .collect()
    };
    let tally = |kind, entries: Vec<FamilyEntry>| FamilyTally {
        kind,
        total: entries.len() as u64,
        entries,
    };
    FamilyOverview {
        links: vec![
            FamilyLink {
                other: preview_entry("11", "Robin"),
                parent: true,
                state: FamilyLinkState::Connected,
                since: Some(now - 30 * day),
            },
            FamilyLink {
                other: preview_entry("12", "Sam"),
                parent: true,
                state: FamilyLinkState::Pending,
                since: Some(now - day),
            },
        ],
        week: Some(FamilyWeek {
            teen: Some("11".into()),
            since: Some(now - 7 * day),
            tallies: vec![
                tally(FamilyKind::FriendsAdded, people(1)),
                tally(FamilyKind::PeopleMessaged, people(7)),
                tally(FamilyKind::PeopleCalled, vec![]),
                tally(
                    FamilyKind::ServersJoined,
                    vec![preview_entry("30", "Chess Club")],
                ),
                tally(
                    FamilyKind::ServersActive,
                    vec![preview_entry("30", "Chess Club")],
                ),
                FamilyTally {
                    kind: FamilyKind::VoiceMinutes,
                    total: 95,
                    entries: vec![],
                },
            ],
        }),
    }
}

fn ask(ask: FamilyAsk) -> Vec<Effect> {
    vec![Effect::Backend(Command::Discord(DiscordCommand::Family(
        ask,
    )))]
}

impl Application {
    pub(super) fn family_input(&mut self, input: FamilyInput) -> Vec<Effect> {
        let preview = self.state.preview;
        let sharing = self.state.voice.sharing.is_some();
        let family = &mut self.state.family;
        match input {
            FamilyInput::Open => {
                *family = Family {
                    open: true,
                    serial: next_serial(),
                    ..Family::default()
                };
                return self.read_family();
            }
            FamilyInput::Close => *family = Family::default(),
            FamilyInput::Load => {
                // The account changed under the open page.
                if !family.open {
                    return self.family_input(FamilyInput::Open);
                }
                return self.read_family();
            }
            FamilyInput::ShowCode => {
                if !family.open || family.code_loading {
                    return vec![];
                }
                family.hide_code();
                if sharing || preview {
                    family.code_error = Some(if sharing { SHARING } else { PREVIEW }.into());
                    return vec![];
                }
                family.code_loading = true;
                return ask(FamilyAsk::Code {
                    serial: family.serial,
                });
            }
            FamilyInput::HideCode => family.hide_code(),
            FamilyInput::WriteLink(link) => {
                if family.open {
                    family.link = link;
                    family.link_error = None;
                }
            }
            FamilyInput::AskRequest => {
                if family.busy || !family.open {
                    return vec![];
                }
                match read_family_link(&family.link) {
                    Some((teen, code)) => {
                        family.asking = Some(FamilyChange::Request { teen, code });
                        family.error = None;
                    }
                    None => family.link_error = Some(NOT_A_LINK.into()),
                }
            }
            FamilyInput::Ask(asking) => {
                if !family.busy {
                    family.asking = asking;
                    family.error = None;
                }
            }
            FamilyInput::Confirm => {
                let Some(change) = family.asking.clone().filter(|_| !family.busy) else {
                    return vec![];
                };
                if preview {
                    family.error = Some(PREVIEW.into());
                    return vec![];
                }
                family.busy = true;
                family.error = None;
                return ask(FamilyAsk::Change {
                    serial: family.serial,
                    change,
                });
            }
        }
        vec![]
    }

    /// Reads the links and the activity, once more after a read under way.
    fn read_family(&mut self) -> Vec<Effect> {
        let family = &mut self.state.family;
        if self.state.preview {
            family.overview.value.get_or_insert_with(preview_overview);
            return vec![];
        }
        if !family.overview.start() {
            family.again = true;
            return vec![];
        }
        ask(FamilyAsk::Overview {
            serial: family.serial,
        })
    }

    pub(super) fn family_answered(&mut self, answer: FamilyAnswer) -> Vec<Effect> {
        let family = &mut self.state.family;
        if !family.open {
            return vec![];
        }
        match answer {
            FamilyAnswer::Overview { serial, result } if serial == family.serial => {
                family.refused = result.as_ref().is_err_and(|failure| failure.refused);
                if family.refused {
                    family.overview.value = None;
                }
                family
                    .overview
                    .finish(result.map_err(|failure| failure.why));
                if std::mem::take(&mut family.again) {
                    return self.read_family();
                }
            }
            // Hidden before it came: it isn't shown.
            FamilyAnswer::Code { serial, result }
                if serial == family.serial && family.code_loading =>
            {
                family.code_loading = false;
                match result {
                    Ok(code) => family.code = Some(code),
                    Err(failure) => family.code_error = Some(failure.why),
                }
            }
            FamilyAnswer::CodeExpired { expires } => {
                if family
                    .code
                    .as_ref()
                    .is_some_and(|code| code.expires == expires)
                {
                    family.hide_code();
                    family.code_error = Some("The code expired.".into());
                }
            }
            FamilyAnswer::Change { serial, result } if serial == family.serial => {
                family.busy = false;
                match result {
                    Ok(()) => {
                        if let Some(FamilyChange::Request { .. }) = family.asking.take() {
                            family.link.clear();
                        }
                        return self.read_family();
                    }
                    Err(error) => family.error = Some(error),
                }
            }
            FamilyAnswer::Changed => return self.read_family(),
            FamilyAnswer::Overview { .. }
            | FamilyAnswer::Code { .. }
            | FamilyAnswer::Change { .. } => {}
        }
        vec![]
    }
}
