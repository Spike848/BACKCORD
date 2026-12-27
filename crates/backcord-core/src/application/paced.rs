//! Bulk actions on many picked things go to Discord as paced jobs
//! ([`DiscordCommand::Paced`]): the messages picked with Ctrl deleted, the
//! people picked in voice moved, muted, deafened or disconnected, Voice
//! Chat Utilities' "… All", Mute All Servers. A banner says how far the one going on is, with
//! Stop, and the notice after it how many went and why the rest didn't.

use super::*;
use crate::chat::{MemberChange, Muting, NotificationChange, PacedKind, PacedStep};

/// The paced job going on, as its banner shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PacedRun {
    pub kind: PacedKind,
    pub done: usize,
    pub failed: usize,
    pub total: usize,
}

/// How many reasons a job's notice lists for the steps that failed.
const REASONS_SHOWN: usize = 3;

/// The step of a paced job `command` would be, and its kind: a Discord
/// message's deletion, a change to a member made from a menu, which no
/// dialog waits on, or a server muted or unmuted.
pub fn paced_step(command: &Command) -> Option<(PacedKind, PacedStep)> {
    match command {
        Command::Delete { room, item, scrub } if Network::of(room) == Network::Discord => Some((
            PacedKind::Delete,
            PacedStep::Delete {
                room: room.clone(),
                item: item.clone(),
                scrub: *scrub,
            },
        )),
        Command::Discord(DiscordCommand::Member {
            server,
            user,
            change,
        }) => {
            let kind = match change {
                MemberChange::Move(Some(_)) => PacedKind::Move,
                MemberChange::Move(None)
                | MemberChange::ServerMute(_)
                | MemberChange::ServerDeafen(_)
                | MemberChange::Role { .. }
                | MemberChange::Timeout { until_ms: None, .. } => PacedKind::Members,
                _ => return None,
            };
            Some((
                kind,
                PacedStep::Member {
                    server: server.clone(),
                    user: user.clone(),
                    change: change.clone(),
                },
            ))
        }
        Command::Discord(DiscordCommand::Notifications {
            place,
            change: change @ NotificationChange::Mute(_),
            ..
        }) if discord::parse_server(place).is_some() => Some((
            PacedKind::Servers,
            PacedStep::Notify {
                server: place.clone(),
                change: *change,
            },
        )),
        _ => None,
    }
}

/// The notice that says how a job went: how many of its steps went, and
/// the reasons the rest didn't, the commonest first.
fn summary(
    kind: PacedKind,
    done: usize,
    total: usize,
    failures: &[String],
    stopped: bool,
) -> String {
    let what = match kind {
        PacedKind::Delete => "messages deleted",
        PacedKind::Move => "members moved",
        PacedKind::Members => "members changed",
        PacedKind::Servers => "servers changed",
    };
    let mut reasons: Vec<(&str, usize)> = Vec::new();
    for why in failures {
        match reasons.iter_mut().find(|(seen, _)| *seen == why.as_str()) {
            Some((_, count)) => *count += 1,
            None => reasons.push((why, 1)),
        }
    }
    reasons.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let mut listed: Vec<String> = reasons
        .iter()
        .take(REASONS_SHOWN)
        .map(|(why, count)| match count {
            1 => (*why).to_owned(),
            count => format!("{why} (×{count})"),
        })
        .collect();
    if reasons.len() > REASONS_SHOWN {
        listed.push("…".to_owned());
    }
    let stop = if stopped { "Stopped: " } else { "" };
    if listed.is_empty() {
        format!("{stop}{done} of {total} {what}.")
    } else {
        format!(
            "{stop}{done} of {total} {what}. Not done: {}",
            listed.join("; ")
        )
    }
}

impl Application {
    /// `effects` with Discord's deletions and menu changes to members
    /// gathered into paced jobs, one for each kind; a job of one goes as
    /// it was. The rest go as they are.
    pub fn pace(&mut self, effects: Vec<Effect>) -> Vec<Effect> {
        let mut rest = Vec::new();
        let mut jobs: Vec<(PacedKind, Vec<(PacedStep, Effect)>)> = Vec::new();
        for effect in effects {
            let step = match &effect {
                Effect::Backend(command) => paced_step(command),
                _ => None,
            };
            let Some((kind, step)) = step else {
                rest.push(effect);
                continue;
            };
            match jobs.iter_mut().find(|(of, _)| *of == kind) {
                Some((_, steps)) => steps.push((step, effect)),
                None => jobs.push((kind, vec![(step, effect)])),
            }
        }
        for (kind, mut steps) in jobs {
            if steps.len() == 1 {
                rest.extend(steps.pop().map(|(_, effect)| effect));
                continue;
            }
            let steps: Vec<PacedStep> = steps.into_iter().map(|(step, _)| step).collect();
            self.state.paced_jobs += 1;
            self.state.paced.get_or_insert(PacedRun {
                kind,
                done: 0,
                failed: 0,
                total: steps.len(),
            });
            rest.push(Effect::Backend(Command::Discord(DiscordCommand::Paced {
                kind,
                steps,
            })));
        }
        rest
    }

    /// Deletes those of `items` this account may delete without asking,
    /// as Shift does, paced.
    pub(super) fn delete_many_now(&mut self, items: Vec<String>) -> Vec<Effect> {
        let mut effects = Vec::new();
        for item in items {
            effects.extend(self.delete_now(item));
        }
        self.pace(effects)
    }

    /// The Discord servers Mute All Servers mutes for good, or with
    /// `Muting::Off` unmutes: those not so already. One muted only for a
    /// while is muted for good too.
    pub fn servers_to_mute(&self, muting: Muting) -> Vec<String> {
        self.state
            .servers
            .iter()
            .filter(|server| Network::of(&server.id) == Network::Discord)
            .filter(|server| {
                let known = self.notifications(&server.id);
                let muted = known.map_or(server.muted, |own| own.muted);
                match muting {
                    Muting::Off => muted,
                    _ => !muted || known.is_some_and(|own| own.muted_until.is_some()),
                }
            })
            .map(|server| server.id.clone())
            .collect()
    }

    /// Stop on the banner: the job going on stops, and those waiting.
    pub(super) fn stop_paced(&self) -> Vec<Effect> {
        if self.state.paced.is_none() {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::StopPaced))]
    }

    /// How far the job going on is.
    pub(super) fn paced_progress(
        &mut self,
        kind: PacedKind,
        done: usize,
        failed: usize,
        total: usize,
    ) {
        self.state.paced = Some(PacedRun {
            kind,
            done,
            failed,
            total,
        });
    }

    /// A job ended: the notice says how it went, and the banner goes once
    /// none is left.
    pub(super) fn paced_done(
        &mut self,
        kind: PacedKind,
        done: usize,
        total: usize,
        failures: &[String],
        stopped: bool,
    ) {
        self.state.paced_jobs = self.state.paced_jobs.saturating_sub(1);
        if self.state.paced_jobs == 0 {
            self.state.paced = None;
        }
        // Those waiting when Stop came end with nothing done: the notice
        // keeps telling of the one that ran.
        if stopped && done == 0 && self.state.notice.is_some() {
            return;
        }
        self.state.notice = Some(summary(kind, done, total, failures, stopped));
    }
}

/// Whether `notice` is a job's summary that all of it went, such as "3 of 3
/// members moved." or a deletion that came to its end: nothing to warn about.
pub fn all_went(notice: &str) -> bool {
    if notice.starts_with("Delete all DMs done: ")
        || notice.starts_with("Delete my messages in servers done: ")
        || notice
            .strip_prefix("Bulk Actions: ")
            .and_then(|rest| rest.strip_suffix(" done"))
            .is_some_and(|done| done.parse::<usize>().is_ok())
    {
        return true;
    }
    let mut words = notice.split(' ');
    let (Some(done), Some("of"), Some(total)) = (words.next(), words.next(), words.next()) else {
        return false;
    };
    done == total && done.parse::<usize>().is_ok() && !notice.contains(": ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_job_that_went_whole_has_nothing_to_warn_of() {
        assert!(all_went(&summary(PacedKind::Move, 3, 3, &[], false)));
        assert!(!all_went(&summary(PacedKind::Move, 2, 3, &[], true)));
        let failures = ["Missing Permissions".to_owned()];
        assert!(!all_went(&summary(
            PacedKind::Delete,
            2,
            3,
            &failures,
            false
        )));
        assert!(!all_went("Unknown Message"));
        assert!(all_went("Delete all DMs done: 12 messages deleted"));
        assert!(all_went(
            "Delete my messages in servers done: 2 messages deleted"
        ));
        assert!(!all_went(
            "Delete my messages in servers stopped: 2 messages deleted"
        ));
        assert!(all_went("Bulk Actions: 4 done"));
        assert!(!all_went("Bulk Actions: 4 done, 1 failed"));
    }

    #[test]
    fn the_notice_says_how_many_went_and_why_the_rest_did_not() {
        assert_eq!(
            summary(PacedKind::Delete, 250, 250, &[], false),
            "250 of 250 messages deleted."
        );
        let failures = [
            "Missing Permissions".to_owned(),
            "Unknown Message".to_owned(),
            "Missing Permissions".to_owned(),
        ];
        assert_eq!(
            summary(PacedKind::Move, 7, 10, &failures, false),
            "7 of 10 members moved. Not done: Missing Permissions (×2); Unknown Message"
        );
        assert_eq!(
            summary(PacedKind::Delete, 3, 9, &[], true),
            "Stopped: 3 of 9 messages deleted."
        );
    }

    #[test]
    fn servers_muted_together_go_as_one_job_and_a_channel_as_it_was() {
        let mut app = Application::default();
        let mute = |place: &str| {
            Effect::Backend(Command::Discord(DiscordCommand::Notifications {
                place: place.into(),
                change: NotificationChange::Mute(Muting::Always),
                flags: None,
            }))
        };
        let sent = app.pace(vec![
            mute("discord:10"),
            mute("discord:10:11"),
            mute("discord:50"),
        ]);
        assert!(matches!(
            sent.as_slice(),
            [
                Effect::Backend(Command::Discord(DiscordCommand::Notifications { place, .. })),
                Effect::Backend(Command::Discord(DiscordCommand::Paced {
                    kind: PacedKind::Servers,
                    steps,
                })),
            ] if place == "discord:10:11" && steps.len() == 2
        ));
        app.paced_done(PacedKind::Servers, 2, 2, &[], false);
        assert_eq!(app.state.notice.as_deref(), Some("2 of 2 servers changed."));
    }

    #[test]
    fn deletions_and_moves_go_as_paced_jobs_and_a_lone_one_as_it_was() {
        let mut app = Application::default();
        let delete = |id: u32| {
            Effect::Backend(Command::Delete {
                room: "discord:10:11".into(),
                item: format!("d:{id}"),
                scrub: false,
            })
        };
        let moved = |user: &str| {
            Effect::Backend(Command::Discord(DiscordCommand::Member {
                server: "discord:10".into(),
                user: user.into(),
                change: MemberChange::Move(Some("discord:10:13".into())),
            }))
        };
        let effects: Vec<Effect> = (0..250).map(delete).chain([moved("2")]).collect();
        let paced = app.pace(effects);
        let [
            Effect::Backend(Command::Discord(DiscordCommand::Paced { kind, steps })),
            Effect::Backend(Command::Discord(DiscordCommand::Member { .. })),
        ] = paced.as_slice()
        else {
            panic!("not paced");
        };
        assert_eq!((*kind, steps.len()), (PacedKind::Delete, 250));
        assert_eq!(app.state.paced.as_ref().map(|run| run.total), Some(250));
        let paced = app.pace(vec![moved("2"), moved("3"), moved("4")]);
        assert!(matches!(
            paced.as_slice(),
            [Effect::Backend(Command::Discord(DiscordCommand::Paced { kind: PacedKind::Move, steps }))] if steps.len() == 3
        ));
        assert_eq!(app.state.paced_jobs, 2);
        app.paced_done(PacedKind::Delete, 250, 250, &[], false);
        assert!(app.state.paced.is_some(), "the moves are still to go");
        app.paced_done(PacedKind::Move, 3, 3, &[], false);
        assert!(app.state.paced.is_none());
        assert_eq!(app.state.notice.as_deref(), Some("3 of 3 members moved."));
    }
}
