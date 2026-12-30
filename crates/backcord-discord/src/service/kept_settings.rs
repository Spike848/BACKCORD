//! The servers' own settings (`GET /guilds/{id}`) lately asked for, for the
//! pages of a server's settings that each show a part of them: one page's
//! answer serves the next, rather than each asking for the same.
//!
//! What Discord's client keeps the same way, by its gateway: a server's go as
//! soon as Discord says they changed (GUILD_UPDATE), as this account changes
//! them, and all of them in a new session or when news may have gone by
//! unseen. An answer asked for before any of these isn't kept, as it may
//! predate the change. Only while connected, when that news comes; see
//! [`crate::service::Discord::guild_settings_lately`]. In memory only, and
//! gone with the account's session.

use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use tokio::sync::broadcast;

use super::Live;
use crate::server_settings::GuildSettings;

/// For how long an answer is given again at most, whatever came since.
const KEPT_FOR: Duration = Duration::from_secs(300);
/// How many servers' are kept; the oldest goes.
const SERVERS: usize = 4;

/// The settings kept. Shared by the clones of [`crate::service::Discord`].
#[derive(Clone, Default)]
pub(super) struct KeptSettings(Arc<Mutex<Held>>);

#[derive(Default)]
struct Held {
    /// How many times anything was dropped, which an answer on its way since
    /// before then is told by.
    drops: u64,
    /// Oldest first.
    servers: Vec<(String, Instant, GuildSettings)>,
}

/// When an answer was asked for, for [`KeptSettings::keep`].
#[derive(Clone, Copy)]
pub(super) struct Asked(u64);

/// A change of a server's settings on its way: what's kept of them goes as
/// it ends, however it ends.
pub(super) struct Changing {
    kept: KeptSettings,
    guild: String,
}

impl Drop for Changing {
    fn drop(&mut self) {
        self.kept.forget(&self.guild);
    }
}

impl KeptSettings {
    /// Keeps settings, dropping them as the gateway says.
    pub(super) fn watching(mut live: broadcast::Receiver<Live>) -> Self {
        let kept = Self::default();
        let watched = kept.clone();
        tokio::spawn(async move {
            loop {
                match live.recv().await {
                    Ok(event) => watched.heard(&event),
                    // A change may have gone by unseen.
                    Err(broadcast::error::RecvError::Lagged(_)) => watched.clear(),
                    Err(broadcast::error::RecvError::Closed) => return,
                }
            }
        });
        kept
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Drops what `event` puts out of date.
    fn heard(&self, event: &Live) {
        match event {
            Live::ServerSettings { guild, .. } => self.forget(guild),
            // Told as a new session begins, whose news before it is lost.
            Live::CommandIndexStale(crate::commands::Stale::Before(_)) => self.clear(),
            _ => {}
        }
    }

    pub(super) fn forget(&self, guild: &str) {
        let mut held = self.held();
        held.drops += 1;
        held.servers.retain(|(known, ..)| known != guild);
    }

    fn clear(&self) {
        let mut held = self.held();
        held.drops += 1;
        held.servers.clear();
    }

    /// A change of `guild`'s settings begins; it's over once this is dropped.
    #[must_use]
    pub(super) fn changing(&self, guild: &str) -> Changing {
        Changing {
            kept: self.clone(),
            guild: guild.to_owned(),
        }
    }

    /// To be had before asking for settings [`Self::keep`] is to keep.
    pub(super) fn asking(&self) -> Asked {
        Asked(self.held().drops)
    }

    /// Keeps `settings`, unless something was dropped since they were asked.
    pub(super) fn keep(&self, guild: &str, settings: &GuildSettings, asked: Asked) {
        let mut held = self.held();
        if held.drops != asked.0 {
            return;
        }
        held.servers.retain(|(known, ..)| known != guild);
        held.servers
            .push((guild.to_owned(), Instant::now(), settings.clone()));
        if held.servers.len() > SERVERS {
            held.servers.remove(0);
        }
    }

    /// `guild`'s settings, if they're kept.
    pub(super) fn get(&self, guild: &str) -> Option<GuildSettings> {
        self.held()
            .servers
            .iter()
            .find(|(known, at, _)| known == guild && at.elapsed() < KEPT_FOR)
            .map(|(.., settings)| settings.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(tier: u8) -> GuildSettings {
        GuildSettings {
            premium_tier: tier,
            ..Default::default()
        }
    }

    fn changed(guild: &str) -> Live {
        Live::ServerSettings {
            guild: guild.to_owned(),
            settings: Box::new(settings(3)),
        }
    }

    #[test]
    fn settings_are_kept_until_discord_says_they_changed() {
        let kept = KeptSettings::default();
        assert_eq!(kept.get("1"), None);
        kept.keep("1", &settings(1), kept.asking());
        kept.keep("2", &settings(2), kept.asking());
        assert_eq!(kept.get("1"), Some(settings(1)));
        kept.heard(&changed("1"));
        assert_eq!(kept.get("1"), None, "asked for again");
        assert_eq!(kept.get("2"), Some(settings(2)), "another server's stay");
        kept.heard(&Live::CommandIndexStale(crate::commands::Stale::User));
        assert!(kept.get("2").is_some());
        kept.heard(&Live::CommandIndexStale(crate::commands::Stale::Before(
            Instant::now(),
        )));
        assert_eq!(kept.get("2"), None, "a new session");
    }

    #[test]
    fn an_answer_older_than_a_change_is_not_kept() {
        let kept = KeptSettings::default();
        let asked = kept.asking();
        kept.heard(&changed("1"));
        kept.keep("1", &settings(1), asked);
        assert_eq!(kept.get("1"), None);
    }

    #[test]
    fn this_accounts_own_change_drops_them_as_it_ends() {
        let kept = KeptSettings::default();
        let changing = kept.changing("1");
        // Asked for and answered while the change is still on its way.
        kept.keep("1", &settings(1), kept.asking());
        assert!(kept.get("1").is_some());
        drop(changing);
        assert_eq!(kept.get("1"), None);
    }

    #[test]
    fn only_the_newest_servers_stay_each_once() {
        let kept = KeptSettings::default();
        for guild in 0..=SERVERS {
            let guild = guild.to_string();
            kept.keep(&guild, &settings(1), kept.asking());
            kept.keep(&guild, &settings(2), kept.asking());
        }
        assert_eq!(kept.get("0"), None);
        assert_eq!(kept.get("1"), Some(settings(2)));
        assert_eq!(kept.held().servers.len(), SERVERS);
    }

    #[tokio::test]
    async fn settings_go_when_news_was_missed_or_heard() {
        let (live, heard) = broadcast::channel(2);
        let kept = KeptSettings::watching(heard);
        kept.keep("1", &settings(1), kept.asking());
        live.send(changed("1")).expect("it listens");
        for _ in 0..100 {
            tokio::task::yield_now().await;
        }
        assert_eq!(kept.get("1"), None, "heard");
        kept.keep("1", &settings(1), kept.asking());
        // More than the channel holds before it's listened to.
        for _ in 0..5 {
            live.send(changed("2")).expect("it listens");
        }
        for _ in 0..100 {
            tokio::task::yield_now().await;
        }
        assert_eq!(kept.get("1"), None, "missed");
    }
}
