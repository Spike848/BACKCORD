//! Member Export's members: every member of a server this account can
//! get, not only the member list's loaded rows, as Backy Scanner's Export
//! and analyse takes them too. The collecting is
//! [`backcord_discord::member_harvest`]'s; this keeps the connection it
//! asks through, how far it got, Stop, and a run stopped to carry on from.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use backcord_discord::{
    member_harvest::{Found, Harvest},
    service::Discord,
};

use crate::{
    activity_host::on_runtime,
    chat::{ChatMember, Role},
};

/// The account's connection, once Discord started.
static SERVICE: Mutex<Option<Discord>> = Mutex::new(None);
static STOP: AtomicBool = AtomicBool::new(false);
/// How many were found, of about how many, while it runs.
static PROGRESS: Mutex<Option<(usize, Option<u64>)>> = Mutex::new(None);
/// The last run stopped before the end, by server, which the next run of
/// that server carries on from.
static KEPT: Mutex<Option<(String, Harvest)>> = Mutex::new(None);

/// Discord started: collections ask through `discord`.
pub(crate) fn serve(discord: Discord) {
    *SERVICE.lock().unwrap_or_else(|p| p.into_inner()) = Some(discord);
}

/// The account is unlinked, switched or closed: its connection is let go
/// of, which kept its session going, and a collection running stops.
pub(crate) fn leave() {
    STOP.store(true, Ordering::Relaxed);
    *SERVICE.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

/// How many members were found so far, of about how many, while a
/// collection runs.
pub fn progress() -> Option<(usize, Option<u64>)> {
    *PROGRESS.lock().unwrap_or_else(|p| p.into_inner())
}

/// Stops collecting: those found so far are exported, and the next run of
/// the same server carries on.
pub fn stop() {
    STOP.store(true, Ordering::Relaxed);
}

/// What a collection found.
#[derive(Clone, Debug, Default)]
pub struct Collected {
    pub members: Vec<ChatMember>,
    /// How many members Discord says the server has, roughly.
    pub total: Option<u64>,
    /// Whether nothing was left to ask, rather than stopped.
    pub finished: bool,
    /// Whether names were searched, rather than the moderators' list.
    pub by_name: bool,
    /// Searches that went unanswered.
    pub missed: usize,
}

impl Collected {
    /// How many of the server's members weren't found, as far as its count
    /// says.
    pub fn gap(&self) -> u64 {
        self.total
            .unwrap_or_default()
            .saturating_sub(self.members.len() as u64)
    }
}

/// Every member of `guild` this account can get, carrying on from a run
/// stopped; `channel`, one of its channels, has its member list's rows
/// asked for too.
pub async fn collect(guild: String, channel: Option<String>) -> Result<Collected, String> {
    let discord = SERVICE
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
        .ok_or_else(|| "Discord isn't connected.".to_owned())?;
    STOP.store(false, Ordering::Relaxed);
    let total = discord.member_count(&guild);
    *PROGRESS.lock().unwrap_or_else(|p| p.into_inner()) = Some((0, total));
    let mut harvest = match KEPT.lock().unwrap_or_else(|p| p.into_inner()).take() {
        Some((kept, harvest)) if kept == guild => harvest,
        _ => Harvest::new(),
    };
    let collected = on_runtime(async move {
        let progress = move |harvest: &Harvest| {
            *PROGRESS.lock().unwrap_or_else(|p| p.into_inner()) = Some((harvest.len(), total));
        };
        discord
            .collect_members(&guild, channel.as_deref(), &mut harvest, &STOP, &progress)
            .await;
        let members = harvest
            .members()
            .into_iter()
            .map(|found| chat_member(&discord, &guild, found))
            .collect();
        let collected = Collected {
            members,
            total,
            finished: harvest.finished(),
            by_name: harvest.by_name,
            missed: harvest.missed,
        };
        if !collected.finished {
            *KEPT.lock().unwrap_or_else(|p| p.into_inner()) = Some((guild, harvest));
        }
        Ok(collected)
    })
    .await;
    *PROGRESS.lock().unwrap_or_else(|p| p.into_inner()) = None;
    collected
}

/// A member found, as Member Export saves a member list's.
fn chat_member(discord: &Discord, guild: &str, found: Found) -> ChatMember {
    ChatMember {
        avatar: Some(discord.avatar(Some(guild), &found.id)),
        bot: found.bot,
        name: found.name().to_owned(),
        username: (!found.username.is_empty()).then(|| found.username.clone()),
        roles: Arc::from(found.roles),
        id: found.id,
        role: Role::Member,
        decoration: None,
        nameplate: None,
        style: None,
        group: None,
        group_icon: None,
        role_icon: None,
        presence: None,
        color: None,
        activity: None,
        activities: Default::default(),
        timed_out_until: None,
        tag: None,
        boosting_since: None,
    }
}
