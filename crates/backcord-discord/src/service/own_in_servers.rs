//! Deletes this account's own messages in one server, those an
//! [`OwnFilter`] takes: "Delete my messages in servers". Discord's search
//! finds them, and each one is checked again here, its author first, before
//! it's deleted on its own; there's no other way a message goes from here.
//! Requests share [`wipe_turn`] with Delete all DMs, and every wait Discord
//! asks for is waited in full. See docs/discord/messages.md.

use std::{
    collections::HashSet,
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{Result, bail};
use serde_json::Value;

use super::{
    Discord, PURGE_GAP, PURGE_PATIENCE, Purge, indexing_wait, purge_pause, purge_wait, slowed,
    wipe_turn,
};
use crate::{api::Searched, own_filter::OwnFilter, search};

/// About how many messages a server's search finds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OwnCount {
    pub messages: u64,
    /// Discord hasn't indexed the whole server, so there may be more.
    pub incomplete: bool,
    /// The newest one found: what's sent after the count is newer, whatever
    /// this computer's clock says.
    pub newest: Option<u64>,
}

/// What [`Discord::delete_own_matching`] did in a server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnDone {
    pub deleted: u32,
    /// Those Discord wouldn't delete, and the channels they're in.
    pub refused: u32,
    pub refused_in: Vec<String>,
    /// Those that were gone already.
    pub gone: u32,
    /// The search may not have found them all.
    pub incomplete: bool,
}

/// The session is another account's, or nobody's, by now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnotherAccount;

impl std::fmt::Display for AnotherAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Another account is signed in.")
    }
}

impl std::error::Error for AnotherAccount {}

/// Discord was still preparing a server's search after every try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StillIndexing;

impl std::fmt::Display for StillIndexing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Discord is still indexing these messages. Try again in a few minutes.")
    }
}

impl std::error::Error for StillIndexing {}

/// The messages a page of search results is about: each group's hit, or
/// its first message.
fn hits(page: &Value) -> impl Iterator<Item = &Value> {
    page["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|group| {
            let found = group.as_array()?;
            found
                .iter()
                .find(|message| message["hit"] == true)
                .or_else(|| found.first())
        })
}

fn id(message: &Value) -> Option<u64> {
    message["id"].as_str()?.parse().ok()
}

impl Discord {
    /// Fails unless the session is `user`'s.
    fn is_still(&self, user: &str) -> Result<()> {
        if self.snapshots.borrow().user_id.as_deref() == Some(user) {
            Ok(())
        } else {
            Err(AnotherAccount.into())
        }
    }

    /// The newest page of `user`'s messages in `guild` before `max_id` that
    /// `pass` looks for; none when `stop` came first.
    async fn own_page(
        &self,
        guild: &str,
        user: &str,
        pass: &[(&'static str, String)],
        max_id: u64,
        stop: &AtomicBool,
    ) -> Result<Option<Value>> {
        let mut params = vec![
            ("author_id", user.to_owned()),
            ("include_nsfw", "true".to_owned()),
            ("max_id", max_id.to_string()),
        ];
        params.extend(pass.iter().cloned());
        let (mut attempts, mut waits) = (0, 0);
        loop {
            wipe_turn(&self.api, stop).await;
            if stop.load(Ordering::Relaxed) {
                return Ok(None);
            }
            self.is_still(user)?;
            match self
                .api
                .search(Some(guild), "", &params, search::Sort::Newest, 0, attempts)
                .await
            {
                Ok(Searched::Page(page)) => {
                    if !page["messages"].is_array() {
                        bail!("BACKCORD could not understand Discord's answer.");
                    }
                    return Ok(Some(page));
                }
                Ok(Searched::Indexing(seconds)) => {
                    attempts += 1;
                    if attempts > PURGE_PATIENCE {
                        return Err(StillIndexing.into());
                    }
                    purge_pause(indexing_wait(seconds), stop).await;
                }
                Err(error) if slowed(&error) && waits < PURGE_PATIENCE => {
                    waits += 1;
                    purge_pause(purge_wait(&error), stop).await;
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// About how many messages of `user`, this account, `filter` takes in
    /// `guild`, as Discord's search counts them: one with a file and a link
    /// counts twice when both are looked for. It deletes nothing. None when
    /// `stop` came first.
    pub async fn count_own(
        &self,
        guild: &str,
        user: &str,
        filter: &OwnFilter,
        stop: &AtomicBool,
    ) -> Result<Option<OwnCount>> {
        let mut count = OwnCount::default();
        for pass in filter.passes() {
            let Some(page) = self
                .own_page(guild, user, &pass, filter.max_id, stop)
                .await?
            else {
                return Ok(None);
            };
            count.messages = count
                .messages
                .saturating_add(page["total_results"].as_u64().unwrap_or_default());
            count.incomplete |= page["doing_deep_historical_index"] == true;
            count.newest = count.newest.max(hits(&page).filter_map(id).max());
        }
        Ok(Some(count))
    }

    /// Deletes the messages of `user`, this account, that `filter` takes in
    /// `guild`, one after another, newest first. Each page is older than the
    /// last one's oldest, so one the search still lists after its deletion
    /// doesn't come back. Once a channel says no for all of its messages,
    /// the rest of them aren't asked for. `progress` hears how many went,
    /// and `stop` ends it after the deletion going on.
    pub async fn delete_own_matching(
        &self,
        guild: &str,
        user: &str,
        filter: &OwnFilter,
        stop: &AtomicBool,
        progress: &(dyn Fn(u32) + Send + Sync),
    ) -> Result<OwnDone> {
        let mut done = OwnDone::default();
        let mut closed: HashSet<String> = HashSet::new();
        let passes = filter.passes();
        // What the first of two passes met, which the second may find too.
        let mut met: HashSet<u64> = HashSet::new();
        for pass in &passes {
            let mut older_than = filter.max_id;
            loop {
                let Some(page) = self.own_page(guild, user, pass, older_than, stop).await? else {
                    return Ok(done);
                };
                done.incomplete |= page["doing_deep_historical_index"] == true;
                let Some(oldest) = hits(&page).filter_map(id).min() else {
                    done.incomplete |= page["total_results"].as_u64().unwrap_or_default() > 0;
                    break;
                };
                if oldest >= older_than {
                    bail!("BACKCORD could not understand Discord's answer.");
                }
                older_than = oldest;
                for message in hits(&page) {
                    if !filter.matches(message, user) {
                        continue;
                    }
                    let (Some(number), Some(id), Some(channel)) = (
                        id(message),
                        message["id"].as_str(),
                        message["channel_id"].as_str(),
                    ) else {
                        continue;
                    };
                    if passes.len() > 1 && !met.insert(number) {
                        continue;
                    }
                    if closed.contains(channel) {
                        done.refused = done.refused.saturating_add(1);
                        continue;
                    }
                    wipe_turn(&self.api, stop).await;
                    self.is_still(user)?;
                    match self.purge_message(channel, id, stop).await? {
                        Purge::Stopped => return Ok(done),
                        Purge::Deleted => {
                            done.deleted = done.deleted.saturating_add(1);
                            progress(done.deleted);
                        }
                        Purge::Gone => done.gone = done.gone.saturating_add(1),
                        Purge::Refused { channel_too } => {
                            done.refused = done.refused.saturating_add(1);
                            if !done.refused_in.iter().any(|refused| refused == channel) {
                                done.refused_in.push(channel.to_owned());
                            }
                            if channel_too {
                                closed.insert(channel.to_owned());
                            }
                        }
                    }
                    purge_pause(PURGE_GAP, stop).await;
                }
            }
        }
        Ok(done)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_groups_hit_is_what_was_found() {
        let page = json!({"messages": [
            [{"id": "1"}, {"id": "2", "hit": true}],
            [{"id": "3"}],
            [],
        ]});
        assert_eq!(hits(&page).filter_map(id).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(hits(&json!({})).count(), 0);
    }
}
