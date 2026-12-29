//! Two roles side by side: which permissions each gives, and what each is
//! allowed or denied in the server's channels and categories, as Discord has
//! them. Worked out from what's here already: Discord is asked nothing.

use super::*;

/// What two roles have of one permission, the left one's first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComparedPermission {
    /// Its bit's number.
    pub bit: u32,
    pub has: [bool; 2],
}

/// A channel or category whose overrides aren't the same for both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComparedChannel {
    pub name: String,
    pub category: bool,
    /// Each permission that differs, by its bit's number: allowed, denied
    /// or not set.
    pub rights: Vec<(u32, [Option<bool>; 2])>,
}

/// The panel, while it's open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleCompare {
    /// The two roles, by id.
    pub roles: [String; 2],
    /// Every permission, in Roles' order.
    pub permissions: Vec<ComparedPermission>,
    /// The channels where they differ, in the server's order, and the names
    /// of those with overrides that are the same for both.
    pub channels: Vec<ComparedChannel>,
    pub same: Vec<String>,
}

/// The permissions' bits, in Roles' order.
fn known_bits() -> impl Iterator<Item = u32> {
    ROLE_PERMISSIONS
        .iter()
        .flat_map(|group| group.permissions)
        .map(|info| info.bit)
}

/// `bits` one by one: those Roles lists, in its order, then any other.
#[cfg(feature = "discord")]
fn in_order(bits: u64) -> Vec<u32> {
    let mut left = bits;
    let mut found = Vec::new();
    for bit in known_bits().chain(0..u64::BITS) {
        if left & (1 << bit) != 0 {
            left &= !(1 << bit);
            found.push(bit);
        }
    }
    found
}

impl Application {
    /// Opens the panel on two roles, by id, or closes it.
    pub(super) fn compare_roles(&mut self, roles: Option<[String; 2]>) {
        let compared = roles.and_then(|roles| self.compared(roles));
        if let Some(settings) = self.state.server_settings.as_mut() {
            settings.role_compare = compared;
        }
    }

    /// The panel follows a role changed or deleted meanwhile.
    pub(super) fn compare_roles_again(&mut self) {
        let open = self
            .state
            .server_settings
            .as_ref()
            .and_then(|settings| settings.role_compare.as_ref())
            .map(|panel| panel.roles.clone());
        if open.is_some() {
            self.compare_roles(open);
        }
    }

    fn compared(&self, roles: [String; 2]) -> Option<RoleCompare> {
        let settings = self.state.server_settings.as_ref()?;
        let Some(Page::Roles(page)) = &settings.page else {
            return None;
        };
        let given = [
            page.role(&roles[0])?.permissions,
            page.role(&roles[1])?.permissions,
        ];
        let permissions = known_bits()
            .map(|bit| ComparedPermission {
                bit,
                has: given.map(|given| given & (1 << bit) != 0),
            })
            .collect();
        let (channels, same) = self.compared_channels(&settings.server, &roles);
        Some(RoleCompare {
            roles,
            permissions,
            channels,
            same,
        })
    }

    #[cfg(not(feature = "discord"))]
    fn compared_channels(&self, _: &str, _: &[String; 2]) -> (Vec<ComparedChannel>, Vec<String>) {
        (Vec::new(), Vec::new())
    }

    /// The channels where the two roles' overrides differ, and those where
    /// they're the same.
    #[cfg(feature = "discord")]
    fn compared_channels(
        &self,
        server: &str,
        roles: &[String; 2],
    ) -> (Vec<ComparedChannel>, Vec<String>) {
        use backcord_discord::ready::{OBFUSCATED_NAME, Overwrite};

        let Some((listed, _, _)) = self.discord_place(server) else {
            return (Vec::new(), Vec::new());
        };
        let server = listed.server.real();
        // Each with its place: its category's, itself under it, and voice
        // channels under the others.
        let mut places: Vec<(_, String, bool, &[Overwrite])> = Vec::new();
        let category_place = |id: Option<&str>| {
            id.and_then(|id| Some((server.categories.get(id)?.position, id.to_owned())))
        };
        for (id, category) in server.categories.iter() {
            places.push((
                (category_place(Some(id.as_str())), 0, 0, String::new()),
                category.name.clone(),
                true,
                category.overwrites.as_slice(),
            ));
        }
        for (group, channels) in [(1, &server.text_channels), (2, &server.voice_channels)] {
            for channel in channels {
                let name = if group == 1 {
                    format!("#{}", channel.name)
                } else {
                    channel.name.clone()
                };
                places.push((
                    (
                        category_place(channel.parent.as_deref()),
                        group,
                        channel.position,
                        channel.id.clone(),
                    ),
                    name,
                    false,
                    channel.overwrites.as_slice(),
                ));
            }
        }
        // Discord hides the names of those this account can't see.
        places.retain(|(_, name, ..)| name.trim_start_matches('#') != OBFUSCATED_NAME);
        places.sort_by(|a, b| a.0.cmp(&b.0));

        let (mut different, mut same) = (Vec::new(), Vec::new());
        for (_, name, category, overwrites) in places {
            let [left, right] = [&roles[0], &roles[1]].map(|role| {
                overwrites
                    .iter()
                    .find(|known| !known.member && known.id == *role)
                    .map_or((0, 0), |known| (known.allow, known.deny))
            });
            let bits = (left.0 ^ right.0) | (left.1 ^ right.1);
            if bits == 0 {
                if left != (0, 0) {
                    same.push(name);
                }
                continue;
            }
            let state = |(allow, deny): (u64, u64), bit: u32| {
                if allow & (1 << bit) != 0 {
                    Some(true)
                } else if deny & (1 << bit) != 0 {
                    Some(false)
                } else {
                    None
                }
            };
            let rights = in_order(bits)
                .into_iter()
                .map(|bit| (bit, [state(left, bit), state(right, bit)]))
                .collect();
            different.push(ComparedChannel {
                name,
                category,
                rights,
            });
        }
        (different, same)
    }
}
