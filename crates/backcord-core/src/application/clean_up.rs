//! Clean Up Inactive Group DMs, as Discord's DM list offers it: the group
//! DMs no one wrote in for about six months, each ticked or not, sorted
//! newest or oldest first, left at once without telling anyone
//! (`POST /users/@me/channels/bulk-leave`), a thousand at most. See
//! "Group DMs" in docs/discord/people.md.

use super::*;

/// How long a group DM has had no message to count as inactive: about
/// six months, as Discord's dialog says.
pub const INACTIVE_MS: u64 = 183 * 24 * 60 * 60 * 1000;
/// The most group DMs one clean up leaves.
pub const CLEAN_UP_MOST: usize = 1000;

/// A group DM Clean Up lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InactiveGroup {
    pub room: String,
    pub name: String,
    pub avatar: Option<String>,
    /// Everyone in it, this account included.
    pub people: usize,
    /// When its last message was sent, or it was made, in Unix
    /// milliseconds.
    pub active_ms: u64,
}

/// Clean Up Inactive Group DMs' dialog, while it's open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CleanUp {
    /// The inactive groups, in the order shown.
    pub groups: Vec<InactiveGroup>,
    /// Those ticked, by room id.
    pub picked: Vec<String>,
    /// The most lately active first, rather than the oldest.
    pub newest_first: bool,
    /// Every group DM listed, not only the inactive ones (Leave All
    /// Groups).
    pub everyone: bool,
    pub leaving: bool,
    pub error: Option<String>,
}

/// Something done in Clean Up Inactive Group DMs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CleanUpInput {
    Open,
    Close,
    /// A group ticked or unticked, by its room id.
    Pick(String),
    /// Select All, or Unselect All.
    All(bool),
    /// Sorted newest first, or oldest first.
    Newest(bool),
    /// Every group DM listed, or only the inactive ones.
    Everyone(bool),
    /// Leave the groups ticked, silently.
    Leave,
}

impl CleanUp {
    fn sort(&mut self) {
        if self.newest_first {
            self.groups
                .sort_by_key(|group| std::cmp::Reverse(group.active_ms));
        } else {
            self.groups.sort_by_key(|group| group.active_ms);
        }
    }
}

impl Application {
    pub(super) fn clean_up(&mut self, input: CleanUpInput) -> Vec<Effect> {
        if input == CleanUpInput::Open {
            let mut dialog = CleanUp {
                groups: self.inactive_groups(crate::clock::now_ms(), false),
                ..CleanUp::default()
            };
            dialog.sort();
            self.state.clean_up = Some(dialog);
            return vec![];
        }
        if let CleanUpInput::Everyone(everyone) = input {
            let groups = self.inactive_groups(crate::clock::now_ms(), everyone);
            if let Some(dialog) = self.state.clean_up.as_mut()
                && !dialog.leaving
            {
                dialog
                    .picked
                    .retain(|room| groups.iter().any(|group| group.room == *room));
                dialog.groups = groups;
                dialog.everyone = everyone;
                dialog.error = None;
                dialog.sort();
            }
            return vec![];
        }
        let preview = self.state.preview;
        let Some(dialog) = self.state.clean_up.as_mut() else {
            return vec![];
        };
        match input {
            CleanUpInput::Open => {}
            CleanUpInput::Close => {
                if !dialog.leaving {
                    self.state.clean_up = None;
                }
            }
            CleanUpInput::Pick(room) if !dialog.leaving => {
                if let Some(at) = dialog.picked.iter().position(|picked| *picked == room) {
                    dialog.picked.remove(at);
                } else if dialog.picked.len() < CLEAN_UP_MOST
                    && dialog.groups.iter().any(|group| group.room == room)
                {
                    dialog.picked.push(room);
                }
                dialog.error = None;
            }
            CleanUpInput::All(all) if !dialog.leaving => {
                dialog.picked = if all {
                    dialog
                        .groups
                        .iter()
                        .take(CLEAN_UP_MOST)
                        .map(|group| group.room.clone())
                        .collect()
                } else {
                    Vec::new()
                };
                dialog.error = None;
            }
            CleanUpInput::Newest(newest) => {
                dialog.newest_first = newest;
                dialog.sort();
            }
            CleanUpInput::Leave if !dialog.leaving && !dialog.picked.is_empty() => {
                if preview {
                    let left = dialog.picked.len();
                    self.state.clean_up = None;
                    self.groups_left(Ok(left));
                    return vec![];
                }
                dialog.leaving = true;
                dialog.error = None;
                return vec![Effect::Backend(Command::Discord(
                    DiscordCommand::LeaveGroups {
                        rooms: dialog.picked.clone(),
                    },
                ))];
            }
            CleanUpInput::Pick(_)
            | CleanUpInput::All(_)
            | CleanUpInput::Leave
            | CleanUpInput::Everyone(_) => {}
        }
        vec![]
    }

    /// The groups left: the dialog closes, and the notice says how many;
    /// their CHANNEL_DELETEs take them out of the DM list. Or why not.
    pub(super) fn groups_left(&mut self, result: Result<usize, String>) {
        match result {
            Ok(left) => {
                self.state.clean_up = None;
                self.state.notice = Some(if left == 1 {
                    "Left 1 Group DM".to_owned()
                } else {
                    format!("Left {left} Group DMs")
                });
            }
            Err(error) => {
                tracing::warn!(error, "could not leave the inactive group DMs");
                if let Some(dialog) = self.state.clean_up.as_mut() {
                    dialog.leaving = false;
                    dialog.error =
                        Some("Couldn't leave those Group DMs. Please try again.".to_owned());
                }
            }
        }
    }

    /// The Discord group DMs with no message for [`INACTIVE_MS`] at `now`,
    /// or all of them with `everyone`, message requests aside; the
    /// preview's own.
    fn inactive_groups(&self, now: u64, everyone: bool) -> Vec<InactiveGroup> {
        if self.state.preview {
            return preview_groups(now);
        }
        #[cfg(feature = "discord")]
        if let Some(snapshot) = self.discord.as_ref() {
            return snapshot
                .conversations
                .iter()
                .filter(|conversation| conversation.group && !conversation.request)
                .filter_map(|conversation| {
                    let last = if conversation.last_message > 0 {
                        conversation.last_message
                    } else {
                        conversation.id.parse().unwrap_or_default()
                    };
                    let active_ms = (last > 0)
                        .then(|| backcord_discord::message::snowflake_ms(&last.to_string()))?;
                    (everyone || now.saturating_sub(active_ms) >= INACTIVE_MS).then(|| {
                        InactiveGroup {
                            room: crate::discord::room_id(
                                backcord_discord::ready::PRIVATE,
                                &conversation.id,
                            ),
                            name: conversation.name.clone(),
                            avatar: conversation.avatar.clone(),
                            people: conversation.people,
                            active_ms,
                        }
                    })
                })
                .collect();
        }
        let _ = (now, everyone);
        Vec::new()
    }
}

/// The preview's inactive groups, quiet for seven and fourteen months.
fn preview_groups(now: u64) -> Vec<InactiveGroup> {
    const MONTH: u64 = 30 * 24 * 60 * 60 * 1000;
    vec![
        InactiveGroup {
            room: "preview:old-raid".into(),
            name: "Old raid team".into(),
            avatar: None,
            people: 6,
            active_ms: now.saturating_sub(14 * MONTH),
        },
        InactiveGroup {
            room: "preview:summer-trip".into(),
            name: "Summer trip".into(),
            avatar: None,
            people: 3,
            active_ms: now.saturating_sub(7 * MONTH),
        },
    ]
}
