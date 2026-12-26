//! What the person allowed each custom plug-in: the permissions and sites its
//! `plugin.toml` asked for when it was turned on, kept in the plug-ins'
//! folder as `allowed.json`. One whose `plugin.toml` asks for more later,
//! whoever changed it, stays off until it's turned on again.

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

use super::{FOLDER, Permission};

/// What a plug-in asks for, or was allowed.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Grant {
    #[serde(default)]
    permissions: Vec<String>,
    /// The sites it may reach, with Network.
    #[serde(default)]
    domains: Vec<String>,
}

/// What a plug-in asks for that the person hasn't allowed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct More {
    pub permissions: Vec<Permission>,
    pub sites: Vec<String>,
}

impl Grant {
    /// What a plug-in with these permissions and sites asks for.
    pub(super) fn of(permissions: &[Permission], domains: &[String]) -> Self {
        let sites = permissions.contains(&Permission::Network)
            && !permissions.contains(&Permission::FullAccess);
        Self {
            permissions: permissions
                .iter()
                .map(|permission| permission.word().to_owned())
                .collect(),
            domains: if sites {
                domains.iter().map(|site| plain(site)).collect()
            } else {
                Vec::new()
            },
        }
    }

    /// What `asked` has that this doesn't cover; none when it covers it all.
    fn lacks(&self, asked: &Self) -> Option<More> {
        let has = |permission: Permission| {
            self.permissions
                .iter()
                .any(|word| word == permission.word())
        };
        // Full access already gives files and every site.
        let full = has(Permission::FullAccess);
        let permissions: Vec<Permission> = asked
            .permissions
            .iter()
            .filter_map(|word| Permission::parse(word))
            .filter(|permission| {
                let covered = full && matches!(permission, Permission::Files | Permission::Network);
                !covered && !has(*permission)
            })
            .collect();
        let sites: Vec<String> = asked
            .domains
            .iter()
            .filter(|site| !full && !site.is_empty() && !self.reaches(site))
            .cloned()
            .collect();
        (!permissions.is_empty() || !sites.is_empty()).then_some(More { permissions, sites })
    }

    /// Whether a site allowed is `site`, or a `*.` one it's under.
    fn reaches(&self, site: &str) -> bool {
        self.domains.iter().any(|allowed| {
            allowed == site
                || allowed
                    .strip_prefix("*.")
                    .is_some_and(|under| !under.is_empty() && site.ends_with(&format!(".{under}")))
        })
    }
}

/// A site as `plugin.toml` lists it, written one way.
fn plain(site: &str) -> String {
    site.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// The grants kept, by plug-in.
pub(super) struct Allowed {
    file: PathBuf,
    grants: BTreeMap<String, Grant>,
    /// No file yet: BACKCORD kept none before, so what's on now was turned
    /// on by the person, and is allowed as it stands.
    first: bool,
    changed: bool,
}

impl Allowed {
    pub(super) fn read(root: &Path) -> Self {
        let file = root.join(FOLDER).join("allowed.json");
        // Looked at before reading, which sets a broken one aside.
        let first = matches!(file.try_exists(), Ok(false));
        Self {
            grants: backcord_discord::kept_file::read(&file),
            first,
            changed: first,
            file,
        }
    }

    pub(super) fn allow(&mut self, id: &str, grant: Grant) {
        if self.grants.get(id) != Some(&grant) {
            self.grants.insert(id.to_owned(), grant);
            self.changed = true;
        }
    }

    /// What `id`, on or off, asks for that wasn't allowed. One that's off
    /// and was never allowed anything has nothing to compare with.
    pub(super) fn more(&mut self, id: &str, on: bool, asked: &Grant) -> Option<More> {
        if self.first && on {
            self.allow(id, asked.clone());
        }
        match self.grants.get(id) {
            Some(grant) => grant.lacks(asked),
            None if on => Grant::default().lacks(asked),
            None => None,
        }
    }

    /// Lets go of the plug-ins no longer in the folder: another one put there
    /// under the same name starts from nothing.
    pub(super) fn keep_only(&mut self, present: &HashSet<String>) {
        let before = self.grants.len();
        self.grants.retain(|id, _| present.contains(id));
        self.changed |= self.grants.len() != before;
    }

    pub(super) fn write(&self) {
        if !self.changed {
            return;
        }
        let written = serde_json::to_vec_pretty(&self.grants)
            .map_err(std::io::Error::other)
            .and_then(|bytes| backcord_discord::kept_file::write(&self.file, bytes));
        if let Err(error) = written {
            tracing::warn!(%error, "could not keep what the plug-ins were allowed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant(permissions: &[Permission], domains: &[&str]) -> Grant {
        let domains: Vec<String> = domains.iter().map(|&site| site.to_owned()).collect();
        Grant::of(permissions, &domains)
    }

    #[test]
    fn only_what_is_new_is_asked_again() {
        use Permission::{Files, FullAccess, Network, Read, Send};
        let had = grant(&[Read, Network], &["api.github.com", "*.example.com"]);
        assert_eq!(had.lacks(&had), None);
        assert_eq!(had.lacks(&grant(&[Read], &[])), None, "less is fine");
        for covered in ["API.github.com.", "a.example.com", "*.b.example.com"] {
            assert_eq!(had.lacks(&grant(&[Network], &[covered])), None, "{covered}");
        }
        for new in [
            "github.com",
            "example.com",
            "badexample.com",
            "*.github.com",
        ] {
            let more = had.lacks(&grant(&[Network], &[new])).expect(new);
            assert_eq!(more.sites, [new]);
            assert!(more.permissions.is_empty());
        }
        let more = had.lacks(&grant(&[Read, Send, Files], &[])).unwrap();
        assert_eq!(more.permissions, [Send, Files]);
        // Full access covers files and sites, and nothing covers it.
        let full = grant(&[FullAccess], &[]);
        assert_eq!(full.lacks(&grant(&[Files, Network], &["a.com"])), None);
        assert!(full.lacks(&grant(&[Read], &[])).is_some());
        assert_eq!(
            had.lacks(&full).unwrap().permissions,
            [FullAccess],
            "gained by an update"
        );
    }
}
