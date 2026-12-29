//! "Go back one version": which release Settings' Updates page offers to
//! return to, and what that one doesn't read of what this one wrote.
//!
//! It is fetched again and put in place as an update is ([`super::install`]):
//! its sums signed for its own tag, its file matching them. Nothing here is
//! ever offered as an update, so whoever changes the list of releases can't
//! have an old one installed: [`super::decide`] takes only a newer one, and
//! this is asked only as a person presses the button, with the version named
//! in the question.

use super::{Release, Version};
use crate::build_info::Channel;

/// The release to go back to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Earlier {
    pub release: Release,
    /// This PC ran it: it installed the version after it.
    pub ran_here: bool,
    /// Its file's size, in bytes.
    pub size: u64,
}

const FROM_SOURCE: &str = "A build from source doesn't go back to a release.";
const NONE: &str = "There's no earlier version to go back to.";

/// The release to go back to from `current`: `ran_before`, the tag of the
/// one that installed a newer one here, where it's listed and older; else the
/// newest older one, a prerelease only from a prerelease. `size_here` gives
/// the size of a release's file for this install, or why it has none.
pub fn earlier(
    releases: &[Release],
    current: &Version,
    channel: Channel,
    ran_before: Option<&str>,
    size_here: impl Fn(&Release) -> Result<u64, String>,
) -> Result<Earlier, String> {
    if channel == Channel::Development {
        return Err(FROM_SOURCE.into());
    }
    let older: Vec<&Release> = releases
        .iter()
        .filter(|release| release.version < *current)
        .collect();
    let ran = older
        .iter()
        .copied()
        .find(|release| Some(release.tag.as_str()) == ran_before);
    let newest = older
        .iter()
        .copied()
        .filter(|release| release.version.pre.is_empty() || !current.pre.is_empty())
        .max_by(|a, b| a.version.cmp(&b.version));
    // No further back than these: with a file or a signature missing, the
    // reason shows rather than an ever older version.
    let mut why = None;
    for release in ran.into_iter().chain(newest) {
        match size_here(release) {
            Ok(size) => {
                return Ok(Earlier {
                    release: release.clone(),
                    ran_here: Some(release.tag.as_str()) == ran_before,
                    size,
                });
            }
            Err(reason) => {
                why.get_or_insert(reason);
            }
        }
    }
    Err(why.unwrap_or_else(|| NONE.into()))
}

/// The oldest version one on trial may go back to by itself
/// ([`super::trial`]); none while any may. A release that closes a security
/// hole says its own here, and so does every one after it: going back past it
/// is then left to the person, who is asked. This version decides, whose
/// program was signed, so nobody can lower it from outside.
pub const LOWEST: Option<&str> = None;

/// The version this start's update came from, from what the one before
/// handed over (`install::UPDATED_FROM`): an older one's tag. The one that
/// started again as the update failed, or anything else, isn't.
pub fn came_from(handed: Option<String>, current: &Version) -> Option<String> {
    handed.filter(|tag| Version::parse(tag).is_some_and(|version| version < *current))
}

/// Something a version writes that those before it don't read, or a guard
/// they don't have.
struct Change {
    since: &'static str,
    /// In English, through the window's table as it's shown.
    words: &'static str,
}

/// To add one: the first release that writes it, and what a person on an
/// older one meets. Those older than anyone goes back to can go.
const CHANGES: [Change; 8] = [
    // `kept_secrets.rs`: 1.9.7 takes the sealed words as they stand, and
    // leaves out a proxy that isn't an address, connecting without it.
    Change {
        since: "1.9.8",
        words: "The keys, tokens and passwords written in Settings are sealed: what uses them doesn't work there. A proxy with a name and password isn't used either, so BACKCORD connects without it.",
    },
    // `cache/entry_log.rs`.
    Change {
        since: "1.9.9",
        words: "Stalking's logs are sealed: they don't show there, and new ones are written unsealed.",
    },
    // `app_lock_file.rs` and `account_lock.rs`.
    Change {
        since: "1.9.9",
        words: "App Lock keeps its password, but doesn't lock the windows of other accounts, and forgets wrong passwords when BACKCORD restarts.",
    },
    // `wipe_queue.rs`.
    Change {
        since: "1.9.9",
        words: "Deleting your messages in servers, if it's under way, stops.",
    },
    // `plugins/allowed.rs`.
    Change {
        since: "1.9.9",
        words: "A custom plug-in changed to ask for more isn't held back until you say yes.",
    },
    // `discord_text/waiting.rs`.
    Change {
        since: "1.9.9",
        words: "Messages that didn't go out are sent by themselves as it starts, if they're less than an hour old.",
    },
    // `cache/shelf.rs`.
    Change {
        since: "1.9.9",
        words: "Messages pinned for you and bookmark folders don't show, but stay saved.",
    },
    // `discord_text/unfinished.rs`.
    Change {
        since: "1.9.9",
        words: "The reply, the edit and the files kept with a message being written don't show; its words do.",
    },
];

/// What `version` doesn't read, or do, of what this build does.
pub fn unread_by(version: &Version) -> Vec<&'static str> {
    CHANGES
        .iter()
        .filter(|change| Version::parse(change.since).is_some_and(|since| since > *version))
        .map(|change| change.words)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::{Outcome, decide};

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    fn release(tag: &str) -> Release {
        Release {
            version: version(tag),
            tag: tag.into(),
            page: String::new(),
            assets: Vec::new(),
            notes: String::new(),
        }
    }

    fn tag_of(
        releases: &[Release],
        current: &str,
        ran_before: Option<&str>,
    ) -> Result<(String, bool), String> {
        earlier(
            releases,
            &version(current),
            Channel::Stable,
            ran_before,
            |_| Ok(1),
        )
        .map(|earlier| (earlier.release.tag, earlier.ran_here))
    }

    #[test]
    fn the_version_that_ran_here_comes_before_the_newest_older_one() {
        let releases = ["v1.9.9", "v1.9.8", "v1.9.7", "v1.9.6"].map(release);
        assert_eq!(
            tag_of(&releases, "1.9.9", Some("v1.9.6")),
            Ok(("v1.9.6".into(), true))
        );
        assert_eq!(
            tag_of(&releases, "1.9.9", None),
            Ok(("v1.9.8".into(), false))
        );
        // One no longer listed, or not older: the newest older one.
        for gone in ["v1.8.0", "v1.9.9", "v2.0.0"] {
            assert_eq!(
                tag_of(&releases, "1.9.9", Some(gone)),
                Ok(("v1.9.8".into(), false)),
                "{gone}"
            );
        }
        assert_eq!(tag_of(&releases, "1.9.6", None), Err(NONE.into()));
        assert_eq!(tag_of(&[], "1.9.9", None), Err(NONE.into()));
    }

    #[test]
    fn a_stable_build_goes_back_to_a_nightly_only_if_it_ran_here() {
        let releases = ["v1.9.8", "v1.9.9-nightly.20261225.1"].map(release);
        assert_eq!(
            tag_of(&releases, "1.9.9", None),
            Ok(("v1.9.8".into(), false))
        );
        assert_eq!(
            tag_of(&releases, "1.9.9", Some("v1.9.9-nightly.20261225.1")),
            Ok(("v1.9.9-nightly.20261225.1".into(), true))
        );
        assert_eq!(
            tag_of(&releases, "1.9.9-nightly.20261226.1", None),
            Ok(("v1.9.9-nightly.20261225.1".into(), false))
        );
    }

    #[test]
    fn a_release_that_cant_be_installed_here_says_why_and_goes_no_further_back() {
        let releases = ["v1.9.8", "v1.9.7", "v1.9.6"].map(release);
        let only = |tag: &'static str| {
            move |release: &Release| {
                if release.tag == tag {
                    Ok(7_u64)
                } else {
                    Err(format!("{} isn't signed", release.tag))
                }
            }
        };
        let from = |ran, size: &dyn Fn(&Release) -> Result<u64, String>| {
            earlier(&releases, &version("1.9.9"), Channel::Stable, ran, size)
        };
        assert_eq!(
            from(None, &only("v1.9.7")),
            Err("v1.9.8 isn't signed".into())
        );
        let found = from(Some("v1.9.6"), &only("v1.9.8")).unwrap();
        assert_eq!((found.release.tag.as_str(), found.size), ("v1.9.8", 7));
        assert!(!found.ran_here);
    }

    /// The version that ran before is noted once the newer one runs: an
    /// update that failed starts the same one again, with the same words.
    #[test]
    fn only_a_newer_version_notes_the_one_it_came_from() {
        let came = |tag: &str, current| came_from(Some(tag.into()), &version(current));
        assert_eq!(came("v1.9.8", "1.9.9").as_deref(), Some("v1.9.8"));
        assert_eq!(came("v1.9.8", "1.9.8"), None);
        assert_eq!(came("v1.9.9", "1.9.8"), None);
        assert_eq!(came("not a version", "1.9.9"), None);
        assert_eq!(came_from(None, &version("1.9.9")), None);
    }

    #[test]
    fn a_build_from_source_goes_back_to_nothing() {
        assert_eq!(
            earlier(
                &[release("v1.9.8")],
                &version("1.9.9"),
                Channel::Development,
                None,
                |_| Ok(1)
            ),
            Err(FROM_SOURCE.into())
        );
    }

    /// Someone who changes the list can't pass an old release off as an
    /// update: only the question here names one.
    #[test]
    fn an_older_release_is_never_an_update() {
        let releases = ["v1.9.8", "v1.9.7"].map(release);
        assert_eq!(
            decide(&releases, &version("1.9.9"), Channel::Stable, true, None),
            Outcome::UpToDate
        );
    }

    #[test]
    fn what_an_older_version_doesnt_read_is_told() {
        assert!(CHANGES.iter().all(|c| Version::parse(c.since).is_some()));
        assert_eq!(unread_by(&version("1.9.7")).len(), 8);
        let by = unread_by(&version("1.9.8"));
        assert_eq!(by.len(), 7);
        assert!(by.iter().any(|words| words.contains("Stalking")));
        assert!(by.iter().any(|words| words.contains("App Lock")));
        assert!(unread_by(&version("1.9.9")).is_empty());
    }
}
