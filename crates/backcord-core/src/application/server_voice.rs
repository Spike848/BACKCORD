//! Server mutes and deafens this account asked for, shown before Discord
//! says them back: someone's menu ticks at once, and the red mark comes at
//! once too. They're kept beside what Discord says, never written over it,
//! so a refusal only drops them and what Discord says shows again.

use std::time::{Duration, Instant};

use super::*;
use crate::chat::{MemberChange, PacedStep};

/// How long one Discord took waits for the voice state that says so, before
/// what Discord last said shows again.
const SAID_BACK: Duration = Duration::from_secs(5);

/// How long one waits for Discord's answer, should none ever come.
const ANSWERED: Duration = Duration::from_secs(60);

/// A server mute or deafen on its way.
struct Asked {
    /// The server's id, as [`crate::discord::server_id`] makes it.
    server: String,
    user: String,
    deafen: bool,
    on: bool,
    at: Instant,
    /// Discord's voice state said so already, before it answered.
    said: bool,
    /// When Discord took it.
    took: Option<Instant>,
}

impl Asked {
    /// Whether it still shows: unanswered, or taken and not yet said back,
    /// each for a while.
    fn shows(&self) -> bool {
        match self.took {
            None => self.at.elapsed() < ANSWERED,
            Some(took) => took.elapsed() < SAID_BACK,
        }
    }

    fn is(&self, server: &str, user: &str, change: &MemberChange) -> bool {
        kind(change) == Some((self.deafen, self.on)) && self.server == server && self.user == user
    }
}

/// Whether `change` deafens rather than mutes, and whether it does or undoes
/// it; none for any other change.
fn kind(change: &MemberChange) -> Option<(bool, bool)> {
    match change {
        MemberChange::ServerMute(on) => Some((false, *on)),
        MemberChange::ServerDeafen(on) => Some((true, *on)),
        _ => None,
    }
}

/// Those on their way, the latest of each kind for each person.
#[derive(Default)]
pub struct AskedVoice(Vec<Asked>);

impl AskedVoice {
    /// What this account asked of `user` in the server of the channel
    /// `room`, while it's on its way: whether it mutes (or deafens) them.
    pub fn of(&self, room: &str, user: &str, deafen: bool) -> Option<bool> {
        if self.0.is_empty() {
            return None;
        }
        let guild = guild(room)?;
        self.0
            .iter()
            .find(|asked| {
                asked.deafen == deafen
                    && asked.user == user
                    && asked.shows()
                    && crate::discord::parse_server(&asked.server) == Some(guild)
            })
            .map(|asked| asked.on)
    }

    /// Whether a mark of a server mute (or deafen) shows for `user`, whom
    /// Discord says `said` of. One just given shows at once. One just taken
    /// away stays until Discord says so: only then is it known whether they
    /// muted themselves too, which shows in grey.
    pub fn marked(&self, room: &str, user: &str, deafen: bool, said: bool) -> bool {
        said || self.of(room, user, deafen) == Some(true)
    }

    #[cfg(feature = "discord")]
    pub(super) fn ask(&mut self, server: &str, user: &str, change: &MemberChange) {
        let Some((deafen, on)) = kind(change) else {
            return;
        };
        self.0.retain(|asked| {
            !(asked.deafen == deafen && asked.server == server && asked.user == user)
        });
        self.0.push(Asked {
            server: server.to_owned(),
            user: user.to_owned(),
            deafen,
            on,
            at: Instant::now(),
            said: false,
            took: None,
        });
    }

    /// Never went, or Discord refused it.
    pub(super) fn refused(&mut self, server: &str, user: &str, change: &MemberChange) {
        self.0.retain(|asked| !asked.is(server, user, change));
    }

    /// Discord answered: those it took wait for the voice state that says
    /// so, and what it said before shows again for those it refused.
    pub(super) fn answered(&mut self, went: &[PacedStep], failed: &[PacedStep], now: Instant) {
        if self.0.is_empty() {
            return;
        }
        for step in went {
            if let PacedStep::Member {
                server,
                user,
                change,
            } = step
                && let Some(asked) = self.0.iter_mut().find(|one| one.is(server, user, change))
            {
                asked.took = Some(now);
            }
        }
        for step in failed {
            if let PacedStep::Member {
                server,
                user,
                change,
            } = step
            {
                self.refused(server, user, change);
            }
        }
    }

    /// A job ended: those it stopped before get no answer.
    pub(super) fn job_over(&mut self) {
        self.0.retain(|asked| asked.took.is_some());
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    /// Lets go those Discord took and now says itself, as `rooms` show, and
    /// those it took a while ago and says nothing of. Someone no longer in
    /// voice in the server has none.
    pub(super) fn said(&mut self, rooms: &[Arc<ChatRoom>], now: Instant) {
        self.0.retain_mut(|asked| {
            let Some(of) = crate::discord::parse_server(&asked.server) else {
                return false;
            };
            let there = rooms
                .iter()
                .filter(|room| room.voice && guild(&room.id) == Some(of))
                .flat_map(|room| &room.people)
                .find(|person| person.id == asked.user);
            there.is_some_and(|person| {
                let said = if asked.deafen {
                    person.server_deafened
                } else {
                    person.server_muted
                };
                asked.said |= said == asked.on;
                asked.took.is_none_or(|took| {
                    !asked.said && now.saturating_duration_since(took) < SAID_BACK
                })
            })
        });
    }
}

/// The Discord server's own id in a channel's room id, or in the server's.
fn guild(place: &str) -> Option<&str> {
    crate::discord::parse_server(place)
        .or_else(|| crate::discord::parse_room(place).map(|(guild, _)| guild))
}
