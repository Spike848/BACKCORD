//! The later risky plug-ins' wiring: their settings handed to the Discord
//! side and the core, and the buttons of Friends Remover, Relationship
//! Pruner, Group Kicker and Purge Messages, each started once the word
//! shown is typed, with Stop while one works.

use backcord_core::application::{VoiceAutomations, set_voice_automations};
use backcord_core::backcord_discord::service::automate::{self, MassJob, Rotator};
use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, Task};

use super::risky_plugins::{Risky, is_on};
use super::wipe_dms::confirmed;
use crate::controls::{Kind, action};
use crate::{app::Message, ctx::Ctx, form, layout::Prefs};

/// A mass action's button.
#[derive(Clone, Debug)]
pub enum Mass {
    /// Friends Remover's, and Relationship Pruner's friends.
    RemoveFriends(Risky),
    LeaveServers,
    KickGroup,
    Purge,
    Stop,
}

/// The statuses Status While Active may wear.
const STATUSES: [&str; 3] = ["dnd", "idle", "invisible"];

fn text<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.risky_text.get(key).map_or("", String::as_str)
}

fn ids(prefs: &Prefs, key: &str) -> Vec<String> {
    automate::parse_ids(text(prefs, key))
}

/// A setting as written, or `default` while it's empty.
fn or(prefs: &Prefs, key: &str, default: &str) -> String {
    let written = text(prefs, key).trim();
    if written.is_empty() { default } else { written }.to_owned()
}

/// Says yes: yes, sì, true or 1.
fn yes(text: &str) -> bool {
    matches!(
        text.trim().to_lowercase().as_str(),
        "yes" | "y" | "si" | "sì" | "true" | "1"
    )
}

/// Hands the Discord side and the core these plug-ins as `prefs` has them.
pub fn apply(prefs: &Prefs) {
    let on = |risky| is_on(prefs, risky);
    automate::configure(|config| {
        config.anti_group = on(Risky::AntiGroup).then(|| ids(prefs, "anti_group_spared"));
        config.hops = if on(Risky::HopOn) {
            automate::parse_hops(text(prefs, "hop_on_rules"))
        } else {
            Vec::new()
        };
        config.rotator = if on(Risky::Rotator) {
            Rotator {
                bios: automate::parse_list(text(prefs, "rotator_bios")),
                pronouns: automate::parse_list(text(prefs, "rotator_pronouns")),
                names: automate::parse_list(text(prefs, "rotator_names")),
                nicks: automate::parse_list(text(prefs, "rotator_nicks")),
                nick_servers: ids(prefs, "rotator_nick_servers"),
                minutes: text(prefs, "rotator_minutes")
                    .trim()
                    .parse()
                    .unwrap_or(10)
                    .max(automate::ROTATOR_MIN_MINUTES),
                avatars: automate::parse_list(text(prefs, "rotator_avatars")),
            }
        } else {
            Rotator::default()
        };
        config.claim = on(Risky::AutoClaim).then(|| automate::Claim {
            servers: ids(prefs, "auto_claim_servers"),
            command: or(prefs, "auto_claim_command", "!voice-claim"),
        });
        config.recent_ban = on(Risky::RecentBan).then(|| automate::RecentBan {
            ban: or(prefs, "recent_ban_command", "!voice-ban"),
            kick: or(prefs, "recent_kick_command", "!voice-kick"),
        });
        config.share_ban = on(Risky::ShareBan).then(|| automate::ShareBan {
            people: ids(prefs, super::risky_plugins::SHARE_BAN_PEOPLE),
            prefix: or(prefs, "share_ban_prefix", "!vb"),
            command: or(prefs, "share_ban_command", "!voice-ban"),
        });
        config.shares = if on(Risky::SharePerms) {
            automate::parse_shares(text(prefs, "share_permissions_grants"))
        } else {
            Vec::new()
        };
    });
    let status = text(prefs, "status_in_voice").trim().to_lowercase();
    set_voice_automations(VoiceAutomations {
        ask_to_mute: on(Risky::AskToMute),
        leave_for: if on(Risky::AutoDisconnect) {
            ids(prefs, "auto_disconnect_people")
        } else {
            Vec::new()
        },
        mute_after: if on(Risky::AutoMute) {
            text(prefs, "auto_mute_minutes")
                .trim()
                .parse()
                .unwrap_or(10)
        } else {
            0
        },
        mute_for_strangers: on(Risky::AutoMute) && yes(text(prefs, "auto_mute_strangers")),
        exit_sound: Some(text(prefs, "exit_sound").trim().to_owned())
            .filter(|sound| on(Risky::ExitSounds) && !sound.is_empty()),
        follow_majority: on(Risky::FollowMajority),
        status_in_voice: on(Risky::StatusInVoice).then(|| {
            if STATUSES.contains(&status.as_str()) {
                status
            } else {
                "dnd".to_owned()
            }
        }),
        follow_me: if on(Risky::FollowMe) {
            ids(prefs, super::risky_plugins::FOLLOW_ME_PEOPLE)
        } else {
            Vec::new()
        },
        anchor: ids(prefs, super::risky_plugins::ANCHOR_PERSON)
            .into_iter()
            .next()
            .filter(|_| on(Risky::Anchor)),
    });
    backcord_core::backcord_discord::client::set_fake_video(on(Risky::FakeCamera));
}

/// The entries of the list of those kept that `mass` goes by which aren't
/// an ID, as a name is: whoever they mean wouldn't be kept.
fn unread<'p>(prefs: &'p Prefs, mass: &Mass) -> Vec<&'p str> {
    let key = match mass {
        Mass::RemoveFriends(_) => "friends_keep",
        Mass::LeaveServers => "servers_keep",
        Mass::KickGroup | Mass::Purge | Mass::Stop => return Vec::new(),
    };
    text(prefs, key)
        .split(|c: char| matches!(c, ',' | ';') || c.is_whitespace())
        .filter(|entry| !entry.is_empty())
        .filter(|entry| {
            // A mention, as copied, is its ID.
            let id = entry.trim_matches(['<', '@', '!', '>']);
            automate::parse_ids(id) != [id]
        })
        .collect()
}

/// Says which entries of the list aren't IDs.
fn unread_note(entries: &[&str]) -> String {
    let entries = entries.join(", ");
    t(format!(
        "Not an ID in the list to keep: {entries}. It starts once each one is."
    ))
}

/// The friends a removal takes: all but those kept.
fn friends(state: &backcord_core::application::AppState, prefs: &Prefs) -> Vec<String> {
    let keep = ids(prefs, "friends_keep");
    state
        .friends
        .iter()
        .map(|friend| friend.id.clone())
        .filter(|id| !keep.contains(id))
        .collect()
}

/// The Discord servers Relationship Pruner leaves: all but those kept.
fn servers(state: &backcord_core::application::AppState, prefs: &Prefs) -> Vec<String> {
    let keep = ids(prefs, "servers_keep");
    state
        .servers
        .iter()
        .filter(|server| server.discord)
        .filter_map(|server| backcord_core::discord::parse_server(&server.id))
        .filter(|id| !keep.iter().any(|kept| kept == id))
        .map(str::to_owned)
        .collect()
}

/// The members of the group Group Kicker empties, this account aside.
fn group_size(state: &backcord_core::application::AppState, prefs: &Prefs) -> u64 {
    let group = text(prefs, "group_kicker_id").trim();
    state
        .rooms
        .iter()
        .find(|room| {
            room.direct
                && backcord_core::discord::parse_room(&room.id).is_some_and(|(_, id)| id == group)
        })
        .map_or(0, |room| room.members.saturating_sub(1))
}

fn purge_count(prefs: &Prefs) -> usize {
    text(prefs, "purge_count")
        .trim()
        .parse::<usize>()
        .unwrap_or(0)
        .min(automate::PURGE_MOST)
}

/// Starts a mass action, once its word is typed, or stops the one going on.
pub fn run(app: &mut crate::app::App, mass: Mass) -> Task<Message> {
    let typed = app
        .win
        .settings
        .get()
        .is_some_and(|settings| confirmed(&settings.mass_word));
    if !matches!(mass, Mass::Stop) && !typed {
        return Task::none();
    }
    let prefs = &app.layout.prefs;
    let state = app.client.state();
    let entries = unread(prefs, &mass);
    if !entries.is_empty() {
        return Task::done(Message::RiskyNotice(unread_note(&entries)));
    }
    let job = match mass {
        Mass::Stop => {
            automate::stop_mass();
            return Task::none();
        }
        Mass::RemoveFriends(risky) if is_on(prefs, risky) => {
            MassJob::RemoveFriends(friends(state, prefs))
        }
        Mass::LeaveServers if is_on(prefs, Risky::RelationshipPruner) => {
            MassJob::LeaveServers(servers(state, prefs))
        }
        Mass::KickGroup if is_on(prefs, Risky::GroupKicker) => {
            let group = text(prefs, "group_kicker_id").trim();
            if group.is_empty() {
                return Task::none();
            }
            MassJob::KickGroup(group.to_owned())
        }
        Mass::Purge if is_on(prefs, Risky::PurgeMessages) => {
            let channel = text(prefs, "purge_channel").trim();
            if channel.is_empty() || purge_count(prefs) == 0 {
                return Task::none();
            }
            MassJob::Purge {
                channel: channel.to_owned(),
                count: purge_count(prefs),
            }
        }
        _ => return Task::none(),
    };
    // The next one asks for the word again.
    if let Some(settings) = app.win.settings.get_mut() {
        settings.mass_word.clear();
    }
    let notice = if automate::start_mass(job) {
        "Started: see its settings for how it goes."
    } else {
        "Nothing to do, or another is still going."
    };
    Task::done(Message::RiskyNotice(tr(notice).to_owned()))
}

/// A mass action's word to type, `typed` so far, its buttons, and how the
/// last one goes or went.
pub(super) fn buttons<'a>(cx: &Ctx<'a>, typed: &str, risky: Risky) -> Vec<Element<'a, Message>> {
    let prefs = &cx.layout.prefs;
    let theme = cx.look.theme;
    let state = cx.state;
    let on = is_on(prefs, risky);
    let ready = on && confirmed(typed);
    let counted = |label: &'static str, count: usize, mass: Mass| -> Element<'a, Message> {
        action(
            theme,
            format!("{} ({count})", tr(label)),
            Kind::Danger,
            (ready && count > 0 && unread(prefs, &mass).is_empty())
                .then_some(Message::RiskyJob(super::risky_plugins::Job::Mass(mass))),
        )
        .into()
    };
    let mut shown: Vec<Element<'a, Message>> = match risky {
        Risky::FriendsRemover => vec![counted(
            "Remove Friends",
            friends(state, prefs).len(),
            Mass::RemoveFriends(risky),
        )],
        Risky::RelationshipPruner => vec![
            counted(
                "Remove Friends",
                friends(state, prefs).len(),
                Mass::RemoveFriends(risky),
            ),
            counted(
                "Leave Servers",
                servers(state, prefs).len(),
                Mass::LeaveServers,
            ),
        ],
        Risky::GroupKicker => vec![counted(
            "Kick Everyone",
            usize::try_from(group_size(state, prefs)).unwrap_or(0),
            Mass::KickGroup,
        )],
        Risky::PurgeMessages => vec![counted("Delete Messages", purge_count(prefs), Mass::Purge)],
        _ => return Vec::new(),
    };
    let mut asks: Vec<Element<'a, Message>> = Vec::new();
    // Each list with an entry that isn't an ID says so.
    let lists: &[Mass] = match risky {
        Risky::FriendsRemover => &[Mass::RemoveFriends(Risky::FriendsRemover)],
        Risky::RelationshipPruner => &[
            Mass::RemoveFriends(Risky::RelationshipPruner),
            Mass::LeaveServers,
        ],
        _ => &[],
    };
    for mass in lists {
        let entries = unread(prefs, mass);
        if !entries.is_empty() {
            asks.push(form::note_in(unread_note(&entries), theme.danger_text));
        }
    }
    asks.push(form::note(theme, tr("There's no undo.")));
    let word = tr("DELETE");
    asks.push(
        iced::widget::text_input(&t(format!("Type {word} to confirm")), typed)
            .on_input(|typed| Message::Settings(crate::settings::Event::MassWord(typed)))
            .padding(8)
            .size(14)
            .into(),
    );
    asks.append(&mut shown);
    let mut shown = asks;
    let progress = automate::mass_progress();
    if progress.running {
        shown.push(form::note(
            theme,
            format!(
                "{} {}/{} · {} {}",
                tr("Working:"),
                progress.done,
                progress.total,
                progress.failed,
                tr("refused")
            ),
        ));
        shown.push(
            action(
                theme,
                tr("Stop"),
                Kind::Plain,
                Some(Message::RiskyJob(super::risky_plugins::Job::Mass(
                    Mass::Stop,
                ))),
            )
            .into(),
        );
    } else if progress.total > 0 {
        shown.push(form::note(
            theme,
            format!(
                "{} {}/{} · {} {}",
                tr("Last time:"),
                progress.done,
                progress.total,
                progress.failed,
                tr("refused")
            ),
        ));
    }
    if !on {
        shown.push(form::note(theme, tr("Turn the plug-in on first.")));
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name in a list to keep would keep nobody: it's told, and nothing
    /// starts.
    #[test]
    fn an_entry_to_keep_that_isnt_an_id_is_told() {
        let mut prefs = Prefs::default();
        let friends = Mass::RemoveFriends(Risky::FriendsRemover);
        assert!(unread(&prefs, &friends).is_empty(), "an empty list");
        prefs.risky_text.insert(
            "friends_keep".into(),
            "123456789012345678, <@876543210987654321>\n111111111111111111".into(),
        );
        assert!(unread(&prefs, &friends).is_empty());
        prefs.risky_text.insert(
            "friends_keep".into(),
            "alice, 123456789012345678, 1234 bob".into(),
        );
        assert_eq!(unread(&prefs, &friends), ["alice", "1234", "bob"]);
        assert!(unread(&prefs, &Mass::LeaveServers).is_empty());
        assert!(unread(&prefs, &Mass::KickGroup).is_empty());
    }

    #[test]
    fn the_settings_reach_the_core_only_while_on() {
        let mut prefs = Prefs::default();
        prefs
            .risky_text
            .insert("status_in_voice".into(), "IDLE".into());
        prefs
            .risky_text
            .insert("auto_mute_strangers".into(), "sì".into());
        apply(&prefs);
        assert!(!backcord_core::application::voice_automations().any());
        prefs
            .risky_on
            .insert(Risky::StatusInVoice.key().into(), true);
        prefs.risky_on.insert(Risky::AutoMute.key().into(), true);
        apply(&prefs);
        let set = backcord_core::application::voice_automations();
        assert_eq!(set.status_in_voice.as_deref(), Some("idle"));
        assert_eq!(set.mute_after, 10);
        assert!(set.mute_for_strangers);
        set_voice_automations(VoiceAutomations::default());
    }
}
