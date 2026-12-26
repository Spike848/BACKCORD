//! Deleting many of this account's messages one after another, within Discord's
//! limits, and reading a whole history for Export Chat.

use super::*;

/// What [`Discord::delete_own_messages`] has done so far: the messages it
/// deleted, and those it found but Discord wouldn't delete.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Purged {
    pub deleted: u32,
    pub skipped: u32,
}

/// What one run of [`Discord::purge_kind`] did: what it deleted and
/// skipped, the newest message it read (the next run reads only those
/// after it), and whether it read all it was to read rather than stopping
/// early.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KindPurged {
    pub done: Purged,
    pub newest: Option<String>,
    pub whole: bool,
}

/// The pause [`Discord::delete_own_messages`] takes after each deletion,
/// beyond any wait Discord's limits ask for; the wait after a 429 or a
/// failure of Discord's own; and how many of those, or of Discord's
/// "still indexing", it takes in a row before giving up.
pub(super) const PURGE_GAP: Duration = Duration::from_millis(250);
const PURGE_BACKOFF: Duration = Duration::from_secs(5);
pub(super) const PURGE_PATIENCE: u32 = 12;

/// How far apart Delete all DMs' requests go, over all its chats: 40 a
/// second of the 50 Discord allows an account on all routes together, the
/// rest being the window's. Each chat's own limits come on top.
const WIPE_PACE: Duration = Duration::from_millis(25);

/// Waits for the turn of Delete all DMs' next request, and first, until
/// `stop`, while Discord refused many lately: with a few more, BACKCORD
/// would stop every request, the window's too.
pub(super) async fn wipe_turn(api: &Api, stop: &std::sync::atomic::AtomicBool) {
    while api.often_refused() && !stop.load(std::sync::atomic::Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    static NEXT: Mutex<Option<Instant>> = Mutex::new(None);
    let at = {
        let mut next = NEXT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        let at = next.map_or(now, |next| next.max(now));
        *next = Some(at + WIPE_PACE);
        at
    };
    tokio::time::sleep_until(at.into()).await;
}

/// A message a search for this account's own found.
struct OwnHit {
    id: u64,
    channel: String,
    author: String,
    kind: u64,
}

/// The messages of a page of search results: each group's hit, or its
/// only message.
fn own_hits(page: &Value) -> Vec<OwnHit> {
    page["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|group| {
            let found = group.as_array()?;
            let message = found
                .iter()
                .find(|message| message["hit"] == true)
                .or_else(|| found.first())?;
            Some(OwnHit {
                id: message["id"].as_str()?.parse().ok()?,
                channel: message["channel_id"].as_str()?.to_owned(),
                author: message["author"]["id"].as_str()?.to_owned(),
                kind: message["type"].as_u64().unwrap_or_default(),
            })
        })
        .collect()
}

/// Whether a request failed for now only: Discord limited it, after
/// [`crate::api`] tried again, or failed on its side.
pub(super) fn slowed(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<crate::api::Refused>()
        .is_some_and(|refused| refused.rate_limited() || refused.0.is_server_error())
        || error.to_string().contains("slow down")
}

/// How long a purge waits after `error` before it asks again: all Discord
/// asked for, and at least [`PURGE_BACKOFF`].
pub(super) fn purge_wait(error: &anyhow::Error) -> Duration {
    crate::api::slow_down(error)
        .unwrap_or_default()
        .max(PURGE_BACKOFF)
}

/// How long a purge waits for Discord to index messages: all it asked for,
/// `seconds`, and one more for the fraction cut off them.
pub(super) fn indexing_wait(seconds: Option<u64>) -> Duration {
    seconds
        .filter(|seconds| *seconds > 0)
        .map_or(SEARCH_RETRY, |seconds| {
            Duration::from_secs(seconds.saturating_add(1))
        })
}

/// Waits `wait`, however long, or until `stop`.
pub(super) async fn purge_pause(wait: Duration, stop: &std::sync::atomic::AtomicBool) {
    let mut left = wait;
    while !left.is_zero() && !stop.load(std::sync::atomic::Ordering::Relaxed) {
        let step = left.min(PURGE_GAP);
        tokio::time::sleep(step).await;
        left = left.saturating_sub(step);
    }
}

/// After `error`, waits until a page can be asked for again, or until `stop`:
/// as long as [`purge_wait`] says, and [`PURGE_PATIENCE`] times in a row. The
/// error comes back when asking again wouldn't help, or didn't.
async fn wait_to_read_again(
    error: anyhow::Error,
    waits: &mut u32,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<()> {
    if !slowed(&error) || *waits >= PURGE_PATIENCE {
        return Err(error);
    }
    *waits += 1;
    purge_pause(purge_wait(&error), stop).await;
    Ok(())
}

/// What came of asking to delete one message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Purge {
    Deleted,
    /// It was gone already.
    Gone,
    /// Discord won't delete it, nor, with `channel_too`, any other in its
    /// channel: an archived thread, or one no longer open to this account.
    Refused {
        channel_too: bool,
    },
    /// The purge was stopped first.
    Stopped,
}

/// What Discord's no to one deletion means; none when it's not about that
/// message.
fn purge_refusal(error: &anyhow::Error) -> Option<Purge> {
    if !refused_here(error) {
        return None;
    }
    if error
        .downcast_ref::<crate::api::Refused>()
        .is_some_and(crate::api::Refused::gone)
    {
        return Some(Purge::Gone);
    }
    // "Missing Access", "Missing Permissions" and "Thread is archived".
    let channel_too = matches!(crate::api::code(error), Some(50001 | 50013 | 50083));
    Some(Purge::Refused { channel_too })
}

/// Whether Discord refused one deletion for that message alone: a system
/// message, one in an archived thread or a channel no longer open to this
/// account.
pub(super) fn refused_here(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<crate::api::Refused>()
        .is_some_and(|refused| {
            refused.0.is_client_error() && !refused.rate_limited() && refused.0.as_u16() != 401
        })
}

/// What a failed request means to a job that goes through many chats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setback {
    /// Discord refused this chat: the job goes on to the next.
    Chat,
    /// Discord wants the account verified first: the job ends.
    Account,
    /// Discord failed on its side: the same again, later, and if it goes on,
    /// it may be this chat alone.
    Server,
    /// No connection, Discord's limits, or a login refused, which may be by
    /// mistake (`api::login_refused`): the same again, later.
    Later,
}

pub fn setback(error: &anyhow::Error) -> Setback {
    match error
        .downcast_ref::<crate::api::DiscordError>()
        .map(|error| error.code)
    {
        // "You need to verify your account" and "You are opening direct
        // messages too fast".
        Some(40002) => return Setback::Account,
        Some(40003) => return Setback::Later,
        _ => {}
    }
    match error.downcast_ref::<crate::api::Refused>() {
        Some(refused) if refused.0.is_server_error() => Setback::Server,
        Some(refused) if refused.0.as_u16() == 401 || refused.rate_limited() => Setback::Later,
        Some(_) => Setback::Chat,
        None => Setback::Later,
    }
}

impl Discord {
    /// Export Chat: a channel's or DM's messages as Discord sends them,
    /// asked for [`crate::api::EXPORT_PAGE`] at a time, each page before the
    /// last one's oldest, within Discord's limits; a 429,
    /// or a failure of Discord's own, waits as [`purge_wait`] says and goes
    /// again, up to [`PURGE_PATIENCE`] times in a row. It takes the `most` newest, or
    /// all, and none older than the snowflake `since`. Each page goes to
    /// `take` as it comes, newest first, so none stays in memory; a failure
    /// of its ends it. Gives how many came; `stop` ends it after the page
    /// going on, with none.
    pub async fn export_history(
        &self,
        channel: &str,
        most: Option<usize>,
        since: Option<u64>,
        stop: &std::sync::atomic::AtomicBool,
        take: &mut (dyn FnMut(Vec<Value>) -> Result<()> + Send),
    ) -> Result<Option<usize>> {
        use std::sync::atomic::Ordering;
        let mut found = 0;
        let mut before: Option<String> = None;
        let mut waits = 0;
        loop {
            if stop.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let wanted = most.map_or(crate::api::EXPORT_PAGE, |most| {
                most.saturating_sub(found).min(crate::api::EXPORT_PAGE)
            });
            if wanted == 0 {
                break;
            }
            let mut page = match self
                .api
                .messages_before(channel, before.as_deref(), wanted)
                .await
            {
                Ok(page) => {
                    waits = 0;
                    page
                }
                Err(error) => {
                    wait_to_read_again(error, &mut waits, stop).await?;
                    continue;
                }
            };
            let whole = page.len() >= wanted;
            let older = page.iter().position(|value| {
                let id = value["id"].as_str().and_then(|id| id.parse::<u64>().ok());
                matches!((id, since), (Some(id), Some(since)) if id < since)
            });
            if let Some(at) = older {
                page.truncate(at);
            }
            // Newest first, so the last is the oldest.
            let oldest = page
                .last()
                .and_then(|value| value["id"].as_str())
                .map(str::to_owned);
            if !page.is_empty() {
                found += page.len();
                take(page)?;
            }
            match oldest {
                Some(oldest) if whole && older.is_none() => before = Some(oldest),
                _ => break,
            }
        }
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        Ok(Some(found))
    }

    /// Deletes every message this account sent in a server, with `guild`,
    /// or in the DM `channel`, one after another, newest first: Cancella
    /// tutto. Discord's search finds them, a page at a time, each page
    /// older than the last one's oldest, so a message it still lists after
    /// its deletion doesn't come back. Each deletion waits for Discord's
    /// limits and [`PURGE_GAP`] more; a 429, or Discord still indexing,
    /// waits and goes again, up to [`PURGE_PATIENCE`] times in a row. What
    /// Discord refuses to delete (a system message, one in an archived
    /// thread) is skipped, and where it takes no deletion at all, so is the
    /// rest there without asking. `progress` hears the count after each one, and
    /// `stop` ends it after the deletion going on.
    pub async fn delete_own_messages(
        &self,
        guild: Option<&str>,
        channel: &str,
        stop: &std::sync::atomic::AtomicBool,
        progress: &(dyn Fn(Purged) + Send + Sync),
    ) -> Result<Purged> {
        use std::sync::atomic::Ordering;
        let Some(me) = self.snapshots.borrow().user_id.clone() else {
            bail!("BACKCORD doesn't know this account yet.");
        };
        let mut done = Purged::default();
        let mut older_than: Option<u64> = None;
        let (mut attempts, mut waits) = (0, 0);
        let mut closed: HashSet<String> = HashSet::new();
        loop {
            if stop.load(Ordering::Relaxed) {
                return Ok(done);
            }
            let mut params = vec![("author_id", me.clone())];
            if guild.is_some() {
                params.push(("include_nsfw", "true".to_owned()));
            }
            if let Some(id) = older_than {
                params.push(("max_id", id.to_string()));
            }
            let page = match self
                .api
                .search(guild, channel, &params, search::Sort::Newest, 0, attempts)
                .await
            {
                Ok(crate::api::Searched::Page(page)) => {
                    attempts = 0;
                    waits = 0;
                    page
                }
                Ok(crate::api::Searched::Indexing(seconds)) => {
                    attempts += 1;
                    if attempts > PURGE_PATIENCE {
                        bail!(
                            "Discord is still indexing these messages. Try again in a few minutes."
                        );
                    }
                    purge_pause(indexing_wait(seconds), stop).await;
                    continue;
                }
                Err(error) if slowed(&error) && waits < PURGE_PATIENCE => {
                    waits += 1;
                    purge_pause(purge_wait(&error), stop).await;
                    continue;
                }
                Err(error) => return Err(error),
            };
            let hits = own_hits(&page);
            let Some(oldest) = hits.iter().map(|hit| hit.id).min() else {
                return Ok(done);
            };
            older_than = Some(oldest);
            for hit in hits {
                if hit.author != me || !matches!(hit.kind, 0 | 19) || closed.contains(&hit.channel)
                {
                    done.skipped += 1;
                    continue;
                }
                match self
                    .purge_message(&hit.channel, &hit.id.to_string(), stop)
                    .await?
                {
                    Purge::Stopped => return Ok(done),
                    Purge::Deleted => done.deleted += 1,
                    Purge::Gone => {}
                    Purge::Refused { channel_too } => {
                        done.skipped += 1;
                        if channel_too {
                            closed.insert(hit.channel);
                        }
                    }
                }
                progress(done);
                tokio::time::sleep(PURGE_GAP).await;
            }
        }
    }

    /// Deletes every message this account sent in the DM `channel`, for
    /// Delete all DMs: it reads the whole history, newest first, where
    /// [`Self::delete_own_messages`] searches, as the search's index misses
    /// some and its limits are tighter. Requests wait for Discord's limits
    /// and [`WIPE_PACE`] alone, so many chats can go at once.
    pub async fn sweep_own_messages(
        &self,
        channel: &str,
        stop: &std::sync::atomic::AtomicBool,
        progress: &(dyn Fn(Purged) + Send + Sync),
    ) -> Result<Purged> {
        use std::sync::atomic::Ordering;
        let Some(me) = self.snapshots.borrow().user_id.clone() else {
            bail!("BACKCORD doesn't know this account yet.");
        };
        let mut done = Purged::default();
        let mut before: Option<String> = None;
        let (mut waits, mut failures) = (0, 0);
        loop {
            wipe_turn(&self.api, stop).await;
            if stop.load(Ordering::Relaxed) {
                return Ok(done);
            }
            let page = match self
                .api
                .messages_before(channel, before.as_deref(), crate::api::EXPORT_PAGE)
                .await
            {
                Ok(page) => {
                    waits = 0;
                    page
                }
                Err(error) => {
                    wait_to_read_again(error, &mut waits, stop).await?;
                    continue;
                }
            };
            let Some(oldest) = page
                .iter()
                .filter_map(|message| message["id"].as_str()?.parse::<u64>().ok())
                .min()
            else {
                return Ok(done);
            };
            before = Some(oldest.to_string());
            for message in &page {
                // Of the messages Discord writes in someone's name, it
                // deletes a pin's notice and a poll's result.
                let deletable = matches!(message["type"].as_u64().unwrap_or(0), 0 | 6 | 19 | 46);
                if !deletable || message["author"]["id"].as_str() != Some(me.as_str()) {
                    continue;
                }
                let Some(id) = message["id"].as_str() else {
                    continue;
                };
                wipe_turn(&self.api, stop).await;
                match self.purge_message(channel, id, stop).await {
                    Ok(Purge::Stopped) => return Ok(done),
                    Ok(Purge::Deleted) => {
                        failures = 0;
                        done.deleted += 1;
                    }
                    Ok(Purge::Gone) => {}
                    Ok(Purge::Refused { .. }) => done.skipped += 1,
                    // One message Discord always fails on doesn't keep the
                    // older ones; several in a row are Discord's own trouble.
                    Err(error) if setback(&error) == Setback::Server && failures < 2 => {
                        failures += 1;
                        done.skipped += 1;
                    }
                    Err(error) => return Err(error),
                }
                progress(done);
            }
        }
    }

    /// The channels this account read that aren't in its lists, for Delete
    /// all DMs to find closed DMs among: Discord lists those nowhere, but
    /// READY's read states have them.
    pub async fn unlisted_reads(&self) -> Result<Vec<String>> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(Request::UnlistedReads(reply))
            .map_err(|_| anyhow!("Discord isn't connected. Restart BACKCORD and try again."))?;
        answer
            .await
            .context("Discord isn't connected yet. Try again in a moment.")
    }

    /// Whether `channel`, one of [`Self::unlisted_reads`], is a DM or
    /// group this account can still read, and which.
    pub async fn unlisted_dm(
        &self,
        channel: &str,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<Option<ready::Private>> {
        wipe_turn(&self.api, stop).await;
        match self.api.channel(channel).await {
            Ok(found) => Ok(ready::private_channel(&found)),
            Err(error) if setback(&error) == Setback::Chat => {
                // Discord blocks an address with too many of these.
                if error
                    .downcast_ref::<crate::api::Refused>()
                    .is_some_and(|refused| refused.0.as_u16() == 403)
                {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// The DM with `user` for Delete all DMs, and whether it had to be
    /// opened, to close again after. It waits while this account started as
    /// many DMs as [`Self::dm_with`] allows; none when `stop` came first.
    pub async fn dm_to_wipe(
        &self,
        user: &str,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<Option<(String, bool)>> {
        loop {
            if stop.load(std::sync::atomic::Ordering::Relaxed) {
                return Ok(None);
            }
            if let Some(dm) = self.listed_dm(user) {
                return Ok(Some((dm, false)));
            }
            let started = self.lock_new_dms().count(Instant::now());
            if started < NEW_DMS {
                return Ok(Some((self.dm_with(user).await?, true)));
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    /// Backy Scanner's selective purge: deletes the messages `listed`, by
    /// channel and id, one at a time as [`Discord::delete_own_messages`]
    /// deletes each, with Discord's limits and `gap` more between them.
    /// What Discord refuses to delete is skipped; what it no longer has
    /// counts as neither. `progress` hears the count after each one, with
    /// its id and whether it's gone, and `stop` ends it after the deletion
    /// going on.
    pub async fn delete_listed_messages(
        &self,
        listed: &[(String, String)],
        gap: Duration,
        stop: &std::sync::atomic::AtomicBool,
        progress: &(dyn Fn(Purged, &str, bool) + Send + Sync),
    ) -> Result<Purged> {
        let mut done = Purged::default();
        for (at, (channel, id)) in listed.iter().enumerate() {
            if at > 0 {
                tokio::time::sleep(gap).await;
            }
            let purge = self.purge_message(channel, id, stop).await?;
            match purge {
                Purge::Stopped => return Ok(done),
                Purge::Deleted => done.deleted += 1,
                Purge::Gone => {}
                Purge::Refused { .. } => done.skipped += 1,
            }
            progress(done, id, matches!(purge, Purge::Deleted | Purge::Gone));
        }
        Ok(done)
    }

    /// Solo media and Solo testo (`crate::purge_kind`): one run over the
    /// chat `channel` that deletes the messages that don't fit what it
    /// keeps, `keep`, as [`crate::purge_kind::due`] picks them, this
    /// account's own and with `others` everyone's. Without `after` it
    /// reads the whole history, newest first, a page of
    /// [`crate::api::EXPORT_PAGE`] at a time, each page before the last
    /// one's oldest; with `after`, the newest message an earlier run read,
    /// only those after it, oldest pages first. Each deletion goes as
    /// [`Discord::delete_listed_messages`]'s do, [`PURGE_GAP`] apart; a
    /// 429 or a failure of Discord's own while reading waits and asks again,
    /// up to [`PURGE_PATIENCE`] times in a row. `progress` hears the
    /// count after each deletion, and `stop` ends it after the deletion
    /// going on. Messages in a thread are the thread's channel's, so a run
    /// over a channel never reaches them. A link sent just now is left to the
    /// next run ([`crate::purge_kind::unsettled`]), which reads from it.
    pub async fn purge_kind(
        &self,
        channel: &str,
        keep: crate::purge_kind::Keep,
        after: Option<&str>,
        others: bool,
        stop: &std::sync::atomic::AtomicBool,
        progress: &(dyn Fn(Purged) + Send + Sync),
    ) -> Result<KindPurged> {
        use std::sync::atomic::Ordering;
        let Some(me) = self.snapshots.borrow().user_id.clone() else {
            bail!("BACKCORD doesn't know this account yet.");
        };
        let forward = after.is_some();
        let mut cursor = after.map(str::to_owned);
        let mut ran = KindPurged {
            newest: after.map(str::to_owned),
            ..KindPurged::default()
        };
        let mut waits = 0;
        // The oldest message left to the next run, which reads from there.
        let mut left: Option<u64> = None;
        loop {
            if stop.load(Ordering::Relaxed) {
                return Ok(ran);
            }
            let page = match &cursor {
                Some(id) if forward => self.api.messages(channel, Span::After(id)).await,
                before => {
                    self.api
                        .messages_before(channel, before.as_deref(), crate::api::EXPORT_PAGE)
                        .await
                }
            };
            let page = match page {
                Ok(page) => {
                    waits = 0;
                    page
                }
                Err(error) => {
                    wait_to_read_again(error, &mut waits, stop).await?;
                    continue;
                }
            };
            let ids: Vec<u64> = page
                .iter()
                .filter_map(|message| message["id"].as_str()?.parse().ok())
                .collect();
            let (Some(oldest), Some(newest)) = (ids.iter().min(), ids.iter().max()) else {
                ran.whole = true;
                return Ok(ran);
            };
            let known = ran
                .newest
                .as_deref()
                .and_then(|id| id.parse::<u64>().ok())
                .unwrap_or(0);
            let now = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or_default();
            left = page
                .iter()
                .filter(|message| crate::purge_kind::unsettled(message, now))
                .filter_map(|message| message["id"].as_str()?.parse().ok())
                .chain(left)
                .min();
            let read = known.max(*newest);
            let read = left.map_or(read, |id| read.min(id.saturating_sub(1)));
            if read != known {
                ran.newest = Some(read.to_string());
            }
            cursor = Some(if forward { newest } else { oldest }.to_string());
            for message in &page {
                if crate::purge_kind::unsettled(message, now)
                    || !crate::purge_kind::due(message, keep, &me, others)
                {
                    continue;
                }
                let Some(id) = message["id"].as_str() else {
                    continue;
                };
                match self.purge_message(channel, id, stop).await? {
                    Purge::Stopped => return Ok(ran),
                    Purge::Deleted => ran.done.deleted += 1,
                    Purge::Gone => {}
                    Purge::Refused { .. } => ran.done.skipped += 1,
                }
                progress(ran.done);
                tokio::time::sleep(PURGE_GAP).await;
            }
        }
    }

    /// Deletes one message as a purge does: a 429 or a failure of
    /// Discord's own waits as [`purge_wait`] says and goes again, up to
    /// [`PURGE_PATIENCE`] times.
    pub(super) async fn purge_message(
        &self,
        channel: &str,
        id: &str,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<Purge> {
        use std::sync::atomic::Ordering;
        let mut waits = 0;
        loop {
            if stop.load(Ordering::Relaxed) {
                return Ok(Purge::Stopped);
            }
            match self.api.delete_there(channel, id).await {
                Ok(()) => return Ok(Purge::Deleted),
                Err(error) if slowed(&error) && waits < PURGE_PATIENCE => {
                    waits += 1;
                    purge_pause(purge_wait(&error), stop).await;
                }
                Err(error) => {
                    let Some(refusal) = purge_refusal(&error) else {
                        return Err(error);
                    };
                    tracing::debug!(error = format!("{error:#}"), "skipped a message");
                    return Ok(refusal);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only Discord's answer about that one message gives a deletion up; a
    /// limit, a login refused or no connection is asked again.
    #[test]
    fn only_a_messages_own_refusal_ends_its_deletion() {
        let refused = |status: u16| {
            let status = reqwest::StatusCode::from_u16(status).unwrap();
            refused_here(
                &anyhow::Error::new(crate::api::Refused(status)).context("Discord refused"),
            )
        };
        assert!(refused(403) && refused(404));
        assert!(!refused(401) && !refused(429) && !refused(500));
        assert!(!refused_here(&anyhow!("Can't reach Discord.")));
    }

    /// One already gone isn't one Discord wouldn't delete, and an archived
    /// thread's refusal stands for the rest of its messages.
    #[test]
    fn a_gone_message_is_not_a_refused_one() {
        let refused = |status: u16, code: u64| {
            let status = reqwest::StatusCode::from_u16(status).unwrap();
            let error = anyhow::Error::new(crate::api::DiscordError {
                code,
                message: String::new(),
            });
            purge_refusal(&error.context(crate::api::Refused(status)))
        };
        assert_eq!(refused(404, 10008), Some(Purge::Gone));
        assert_eq!(
            refused(400, 50083),
            Some(Purge::Refused { channel_too: true })
        );
        assert_eq!(
            refused(403, 50021),
            Some(Purge::Refused { channel_too: false })
        );
        assert_eq!(refused(429, 0), None);
        assert_eq!(refused(500, 0), None);
    }

    /// A purge waits all Discord asks for, however long.
    #[test]
    fn a_purge_waits_all_that_discord_asks() {
        let hour = Duration::from_secs(3600);
        let error = anyhow::Error::new(crate::api::SlowDown(hour)).context("Discord refused");
        assert_eq!(purge_wait(&error), hour);
        assert_eq!(purge_wait(&anyhow!("slow down")), PURGE_BACKOFF);
        assert_eq!(indexing_wait(Some(300)), Duration::from_secs(301));
        assert_eq!(indexing_wait(Some(0)), SEARCH_RETRY);
        assert_eq!(indexing_wait(None), SEARCH_RETRY);
    }

    /// Reading a history gave up a minute into a longer limit, and Stop went
    /// unheard while it waited.
    #[tokio::test]
    async fn reading_waits_as_deleting_does_and_hears_stop() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let limited = || {
            let hour = Duration::from_secs(3600);
            anyhow::Error::new(crate::api::SlowDown(hour)).context("Discord asks to slow down")
        };
        let stop = AtomicBool::new(false);
        let mut waits = 0;
        {
            let waiting = wait_to_read_again(limited(), &mut waits, &stop);
            tokio::pin!(waiting);
            let early = tokio::time::timeout(PURGE_BACKOFF + PURGE_GAP * 2, &mut waiting).await;
            assert!(early.is_err(), "it waits past the usual pause");
            stop.store(true, Ordering::Relaxed);
            tokio::time::timeout(Duration::from_secs(5), waiting)
                .await
                .expect("Stop ends the wait")
                .unwrap();
        }
        assert_eq!(waits, 1);
        waits = PURGE_PATIENCE;
        assert!(
            wait_to_read_again(limited(), &mut waits, &stop)
                .await
                .is_err()
        );
        waits = 0;
        let refused = wait_to_read_again(anyhow!("no access"), &mut waits, &stop).await;
        assert!(refused.is_err() && waits == 0, "it isn't asked again");
    }
}
