//! Copy to Other Channels, on Channel Permissions: the channel's rights
//! given to the channels picked of its server, all of them in place of
//! theirs, or only some roles' and members' added to theirs. What each
//! channel would change shows before anything is asked of Discord; one that
//! wouldn't change is left out, and one this account may not change, or
//! would be shut out of, can't be picked. The channels change as a paced job
//! ([`PacedKind::Channels`]), a request each. See "Channel settings" in
//! docs/discord/server-settings.md.

use std::collections::BTreeSet;

use super::*;
use crate::chat::{PacedKind, PacedStep};

/// What Copy to Other Channels was given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CopyRightsInput {
    Open,
    Close,
    /// What the channels' names are looked for by.
    Find(String),
    /// Ticks these channels, by their room ids, or none of them once all are.
    Tick(Vec<String>),
    /// The picked channels get exactly these rights, or keep theirs but for
    /// the roles and members ticked.
    Replace(bool),
    /// Ticks a role or member to add, by their id, or not.
    Who(String),
    Go,
}

/// Copy to Other Channels, while it's open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CopyRights {
    pub query: String,
    /// The channels ticked, by their room ids.
    pub picked: BTreeSet<String>,
    pub replace: bool,
    /// The roles and members ticked to add, by their ids.
    pub who: BTreeSet<String>,
}

/// Why a channel can't take the rights.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyBlock {
    /// This account can't change its permissions.
    NotAllowed,
    /// It would change a permission this account doesn't have.
    NotHeld,
    /// This account couldn't see it, or change its permissions, any more.
    ShutsOut,
}

/// A channel the rights may be copied to, and what that would change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyTarget {
    pub room: String,
    pub name: String,
    pub voice: bool,
    pub blocked: Option<CopyBlock>,
    /// How many roles and members would change; none when it's the same
    /// already.
    pub changes: usize,
    /// It would become private, or open to someone without any role.
    pub private: Option<bool>,
    /// It would no longer follow its category.
    pub unlinked: bool,
}

/// The channels of a category, or those in none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyGroup {
    pub category: Option<String>,
    pub targets: Vec<CopyTarget>,
}

/// A category's name, or none, and its channels, each with whether the search
/// finds it.
type Searched = (Option<String>, Vec<(bool, CopyTarget)>);

/// The rights a channel with `current` has once `rights` are copied to it:
/// those alone with `replace`, else its own but for the roles and members
/// they're for.
pub fn copied_rights(
    current: &[ChannelOverwrite],
    rights: &[ChannelOverwrite],
    replace: bool,
) -> Vec<ChannelOverwrite> {
    if replace {
        return rights.to_vec();
    }
    let mut copied = current.to_vec();
    for right in rights {
        match copied.iter_mut().find(|known| known.id == right.id) {
            Some(known) => known.clone_from(right),
            None => copied.push(right.clone()),
        }
    }
    copied
}

/// Whom two channels' rights differ for, with the permissions that do; a
/// role or member with nothing set is as good as none.
fn differences(a: &[ChannelOverwrite], b: &[ChannelOverwrite]) -> Vec<(String, u64)> {
    let of = |list: &[ChannelOverwrite], id: &str| {
        list.iter()
            .find(|known| known.id == id)
            .map_or((0, 0), |known| (known.allow, known.deny))
    };
    let ids: BTreeSet<&str> = a.iter().chain(b).map(|known| known.id.as_str()).collect();
    ids.into_iter()
        .filter_map(|id| {
            let (was, now) = (of(a, id), of(b, id));
            let bits = (was.0 ^ now.0) | (was.1 ^ now.1);
            (bits != 0).then(|| (id.to_owned(), bits))
        })
        .collect()
}

/// Whether two channels' rights are the same.
pub fn same_rights(a: &[ChannelOverwrite], b: &[ChannelOverwrite]) -> bool {
    differences(a, b).is_empty()
}

impl CopyRights {
    /// Opens with every role and member of `page` that has something set.
    fn of(page: &Overwrites) -> Self {
        Self {
            who: page
                .original
                .iter()
                .filter(|known| known.allow != 0 || known.deny != 0)
                .map(|known| known.id.clone())
                .collect(),
            ..Self::default()
        }
    }

    /// What's copied: every right of `page`, or those ticked.
    fn rights(&self, page: &Overwrites) -> Vec<ChannelOverwrite> {
        page.original
            .iter()
            .filter(|known| self.replace || self.who.contains(&known.id))
            .cloned()
            .collect()
    }
}

impl Application {
    /// The channels the open channel's rights may be copied to, by category
    /// as the sidebar lists them, those the search finds; and how many of
    /// those ticked would change, searched for or not. Together, as what each
    /// channel would change is worked out for both.
    pub fn copy_lists(&self) -> (Vec<CopyGroup>, usize) {
        let mut going = 0;
        let groups = self
            .copy_targets()
            .into_iter()
            .filter_map(|(category, targets)| {
                going += targets
                    .iter()
                    .filter(|(_, target)| self.copy_goes(target))
                    .count();
                let targets: Vec<CopyTarget> = targets
                    .into_iter()
                    .filter_map(|(found, target)| found.then_some(target))
                    .collect();
                (!targets.is_empty()).then_some(CopyGroup { category, targets })
            })
            .collect();
        (groups, going)
    }

    /// Those the search finds alone.
    pub fn copy_groups(&self) -> Vec<CopyGroup> {
        self.copy_lists().0
    }

    /// Every channel the rights may be copied to, by category, each with
    /// whether the search finds it.
    fn copy_targets(&self) -> Vec<Searched> {
        #[cfg(feature = "discord")]
        if let Some(screen) = self.state.channel_settings.as_ref()
            && let Some(copying) = &screen.permissions.copying
            && let Some((server, Some(own), me)) = self.discord_place(&screen.room)
        {
            let roles = &server.marks.roles;
            let rights = copying.rights(&screen.permissions);
            let query = copying.query.trim().to_lowercase();
            let mut channels: Vec<_> = server
                .text_channels
                .iter()
                .map(|channel| (channel, false))
                .chain(server.voice_channels.iter().map(|channel| (channel, true)))
                .filter(|(channel, _)| {
                    channel.id != own
                        && server.channel_permissions(channel, me, roles) & VIEW_CHANNEL != 0
                })
                .collect();
            channels
                .sort_by_key(|(channel, voice)| (*voice, channel.position, channel.id.as_str()));
            let mut categories: Vec<_> = server.categories.iter().collect();
            categories.sort_by_key(|(id, category)| (category.position, id.as_str()));
            return std::iter::once(None)
                .chain(categories.into_iter().map(Some))
                .map(|category| {
                    let id = category.map(|(id, _)| id.as_str());
                    let name = category.map(|(_, category)| category.name.clone());
                    let all = query.is_empty()
                        || name
                            .as_ref()
                            .is_some_and(|name| name.to_lowercase().contains(&query));
                    let targets = channels
                        .iter()
                        .filter(|(channel, _)| {
                            let parent = channel.parent.as_deref();
                            parent.filter(|parent| server.categories.contains_key(*parent)) == id
                        })
                        .filter_map(|(channel, voice)| {
                            let found = all || channel.name.to_lowercase().contains(&query);
                            let room = discord::room_id(&server.id, &channel.id);
                            let target =
                                self.copy_target(room, *voice, &rights, copying.replace)?;
                            Some((found, target))
                        })
                        .collect();
                    (name, targets)
                })
                .collect();
        }
        vec![]
    }

    /// What copying `rights` to a channel would do; none for one BACKCORD
    /// no longer knows.
    #[cfg(feature = "discord")]
    fn copy_target(
        &self,
        room: String,
        voice: bool,
        rights: &[ChannelOverwrite],
        replace: bool,
    ) -> Option<CopyTarget> {
        let was = self.snapshot_overwrites(&room)?;
        let now = copied_rights(&was, rights, replace);
        let changed = differences(&was, &now);
        let rules = self.overwrite_rules(&room);
        // As someone without any role sees it.
        let (server, ..) = self.discord_place(&room)?;
        let hidden = |list: &[ChannelOverwrite]| {
            server.really_overwritten(&as_discords(list), "", &[]) & VIEW_CHANNEL == 0
        };
        let blocked = if !self.may(&room, Permission::ManageRoles) {
            Some(CopyBlock::NotAllowed)
        } else if changed
            .iter()
            .any(|(_, bits)| (0..64).any(|bit| *bits & (1u64 << bit) != 0 && rules.locked(bit)))
        {
            Some(CopyBlock::NotHeld)
        } else if !changed.is_empty()
            && [VIEW_CHANNEL.trailing_zeros(), MANAGE_ROLES]
                .into_iter()
                .any(|bit| !self.keeps(&room, &now, bit))
        {
            Some(CopyBlock::ShutsOut)
        } else {
            None
        };
        let unlinked = self
            .category_of(&room)
            .and_then(|category| self.snapshot_overwrites(&category))
            .is_some_and(|theirs| same_rights(&was, &theirs) && !same_rights(&now, &theirs));
        let name = self.channel_title(&room);
        Some(CopyTarget {
            name,
            voice,
            blocked,
            changes: changed.len(),
            private: (hidden(&was) != hidden(&now)).then(|| hidden(&now)),
            unlinked,
            room,
        })
    }

    /// Whether a channel is ticked and would change.
    fn copy_goes(&self, target: &CopyTarget) -> bool {
        target.blocked.is_none()
            && target.changes > 0
            && self
                .state
                .channel_settings
                .as_ref()
                .and_then(|screen| screen.permissions.copying.as_ref())
                .is_some_and(|copying| copying.picked.contains(&target.room))
    }

    /// The channels ticked that would change, searched for or not.
    fn copy_going(&self) -> Vec<String> {
        self.copy_targets()
            .into_iter()
            .flat_map(|(_, targets)| targets)
            .filter(|(_, target)| self.copy_goes(target))
            .map(|(_, target)| target.room)
            .collect()
    }

    pub(super) fn copy_input(&mut self, input: CopyRightsInput) -> Vec<Effect> {
        let going = match input {
            CopyRightsInput::Go => self.copy_going(),
            _ => vec![],
        };
        let Some(screen) = self.state.channel_settings.as_ref() else {
            return vec![];
        };
        let editable = !screen.saving
            && !screen.changed()
            && self
                .channel_sections(&screen.room)
                .contains(&ChannelSection::Permissions);
        let Some(screen) = self.state.channel_settings.as_mut() else {
            return vec![];
        };
        let page = &mut screen.permissions;
        if input == CopyRightsInput::Open {
            if editable && page.copying.is_none() {
                page.copying = Some(CopyRights::of(page));
            }
            return vec![];
        }
        let Some(mut copying) = page.copying.take() else {
            return vec![];
        };
        match input {
            CopyRightsInput::Open => {}
            CopyRightsInput::Close => return vec![],
            CopyRightsInput::Find(query) => copying.query = query,
            CopyRightsInput::Tick(rooms) => {
                if rooms.iter().all(|room| copying.picked.contains(room)) {
                    copying.picked.retain(|room| !rooms.contains(room));
                } else {
                    copying.picked.extend(rooms);
                }
            }
            CopyRightsInput::Replace(replace) => copying.replace = replace,
            CopyRightsInput::Who(id) => {
                if !copying.who.remove(&id) {
                    copying.who.insert(id);
                }
            }
            CopyRightsInput::Go => {
                if !editable || going.is_empty() {
                    page.copying = Some(copying);
                    return vec![];
                }
                let replace = copying.replace;
                let rights = copying.rights(page);
                let steps = going
                    .into_iter()
                    .map(|room| PacedStep::Overwrites {
                        room,
                        rights: rights.clone(),
                        replace,
                        expects: None,
                    })
                    .collect();
                return vec![self.paced_job(PacedKind::Channels, steps)];
            }
        }
        page.copying = Some(copying);
        vec![]
    }
}
