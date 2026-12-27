//! Voice Alerts, Anti Mod and Typing Alerts, in Plugins: notifications
//! BACKCORD raises on this device alone from what Discord already sends
//! it (voice states and typing), each off unless the window turns it on.
//! Nothing is sent to Discord for them.

use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Voice Alerts: who notifies as they join, leave or move between voice
/// channels: every friend while `friends`, and the people listed, by
/// Discord user id. With `together`, those listed notify once as they are
/// all in voice, not each time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoiceAlerts {
    pub friends: bool,
    pub people: Vec<String>,
    pub together: Option<Together>,
}

/// Where the people listed count as together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Together {
    /// All in one voice channel.
    #[default]
    SameChannel,
    /// Each in any voice channel this account sees.
    Anywhere,
}

impl VoiceAlerts {
    /// Whether it tells of `user`, who is a friend or not, each time.
    pub fn wants(&self, user: &str, friend: bool) -> bool {
        if self.people.iter().any(|id| id == user) {
            self.together.is_none()
        } else {
            self.friends && friend
        }
    }

    /// Whether the people listed are all together, by the voice channel
    /// `channel` says each is in; never while it tells of them each time.
    pub fn gathered<'a>(&self, channel: impl Fn(&str) -> Option<&'a str>) -> bool {
        let Some(together) = self.together else {
            return false;
        };
        let mut channels = self.people.iter().map(|person| channel(person));
        let Some(Some(first)) = channels.next() else {
            return false;
        };
        channels.all(|other| match together {
            Together::SameChannel => other == Some(first),
            Together::Anywhere => other.is_some(),
        })
    }
}

static VOICE: RwLock<Option<VoiceAlerts>> = RwLock::new(None);
/// Anti Mod: someone who may moderate the server arriving in the voice
/// channel this account is in notifies, with the mention's sound.
static ANTI_MOD: AtomicBool = AtomicBool::new(false);
/// Typing Alerts: the names, in lower case, whose typing notifies.
static TYPING: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Sets Voice Alerts: none turns it off.
pub fn set_voice_alerts(alerts: Option<VoiceAlerts>) {
    *VOICE
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = alerts;
}

/// Voice Alerts as set; none while it's off (and in tests, so the others
/// aren't told of anything).
pub fn voice_alerts() -> Option<VoiceAlerts> {
    if cfg!(test) {
        return None;
    }
    VOICE
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

pub fn set_anti_mod(on: bool) {
    ANTI_MOD.store(on, Ordering::Relaxed);
}

pub fn anti_mod() -> bool {
    !cfg!(test) && ANTI_MOD.load(Ordering::Relaxed)
}

/// Sets Typing Alerts' names from a list written apart by commas; an
/// empty one turns it off.
pub fn set_typing_alerts(names: &str) {
    *TYPING
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = typing_names(names);
}

/// Typing Alerts' names, in lower case; empty while it's off.
pub fn typing_alerts() -> Vec<String> {
    if cfg!(test) {
        return Vec::new();
    }
    TYPING
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// The names written apart by commas, trimmed and in lower case.
pub fn typing_names(written: &str) -> Vec<String> {
    written
        .split(',')
        .map(|name| name.trim().to_lowercase())
        .filter(|name| !name.is_empty())
        .collect()
}

/// Those of `now` who weren't typing `before` and whom `watched` (in
/// lower case) names, as they're written.
pub fn started_typing(before: &[String], now: &[String], watched: &[String]) -> Vec<String> {
    if watched.is_empty() {
        return Vec::new();
    }
    now.iter()
        .filter(|name| !before.contains(name))
        .filter(|name| watched.contains(&name.to_lowercase()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_alerts_tell_of_friends_or_the_people_listed() {
        let alerts = VoiceAlerts {
            friends: true,
            people: vec!["7".into()],
            together: None,
        };
        assert!(alerts.wants("1", true));
        assert!(alerts.wants("7", false));
        assert!(!alerts.wants("2", false));
        let listed_only = VoiceAlerts {
            friends: false,
            ..alerts
        };
        assert!(!listed_only.wants("1", true));
        assert!(listed_only.wants("7", true));
    }

    #[test]
    fn people_listed_are_together_in_one_channel_or_anywhere() {
        let mut alerts = VoiceAlerts {
            friends: true,
            people: vec!["7".into(), "8".into()],
            together: None,
        };
        let one = |_: &str| Some("a");
        let two = |id: &str| Some(if id == "7" { "a" } else { "b" });
        let alone = |id: &str| (id == "7").then_some("a");
        assert!(!alerts.gathered(one), "told of each time");
        assert!(alerts.wants("7", true));
        alerts.together = Some(Together::default());
        assert!(!alerts.wants("7", true), "only once they're all there");
        assert!(alerts.wants("1", true), "other friends as before");
        assert!(alerts.gathered(one));
        assert!(!alerts.gathered(two) && !alerts.gathered(alone));
        alerts.together = Some(Together::Anywhere);
        assert!(alerts.gathered(one) && alerts.gathered(two));
        assert!(!alerts.gathered(alone));
        alerts.people.clear();
        assert!(!alerts.gathered(one), "nobody listed");
    }

    #[test]
    fn typing_alerts_tell_of_the_names_listed_once_as_they_start() {
        let watched = typing_names(" Alice , BOB,, ");
        assert_eq!(watched, ["alice", "bob"]);
        let now = vec!["alice".to_owned(), "Bob".to_owned(), "Carol".to_owned()];
        assert_eq!(started_typing(&[], &now, &watched), ["alice", "Bob"]);
        assert_eq!(
            started_typing(&["Bob".to_owned()], &now, &watched),
            ["alice"]
        );
        assert!(started_typing(&[], &now, &[]).is_empty());
    }
}
