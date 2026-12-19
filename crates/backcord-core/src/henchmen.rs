//! Summon Henchmen, in the call's dock: the person's other saved accounts
//! join their voice channel, unmuted, to keep them company. Each signs in on
//! a gateway session of its own and only joins: it never connects to the
//! call's audio or video, so it hears, sees and sends nothing, and costs no
//! CPU, GPU or bandwidth beyond its gateway (`backcord_discord::alt_viewer`).
//! One not in the server joins it first by the server's Custom Invite Link,
//! or an invite the person's account makes; a captcha Discord asks for opens
//! in the browser for the person to solve, one at a time; the server's rules
//! are accepted and its onboarding answered at random, and questions for its
//! moderators are left to the person.
//! At most [`MOST_HENCHMEN`] come, 0.7 s apart, chosen in the button's
//! menu; each leaves once the person leaves voice, or stays there when the
//! menu says so.
//! A message's menu also has them react with every reaction it has, or
//! take those back ([`HenchAsk::React`]), summoned or not: each signs in
//! over REST alone (`backcord_discord::hench_react`), all at once.

/// The most summoned at once.
pub const MOST_HENCHMEN: usize = 20;

use crate::badge_farm::AltNote;

/// A henchman's profile, as read or as it's to be saved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HenchProfile {
    pub display_name: String,
    /// Its nickname in the server of the call, when read in one.
    pub nick: Option<String>,
    pub bio: String,
    pub pronouns: String,
    /// The server whose tag it wears, by id.
    pub tag: Option<String>,
    /// The tags it may wear: each server's id and tag.
    pub tags: Vec<(String, String)>,
}

/// What a henchman's profile becomes: the profile, and a new avatar if one
/// was picked (its MIME type and bytes).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HenchEdit {
    pub profile: HenchProfile,
    pub avatar: Option<(String, Vec<u8>)>,
    /// The profile as last read or saved: only what differs from it is
    /// written.
    pub before: Option<HenchProfile>,
}

/// One henchman's profile open in Edit Profile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileEditing {
    pub account: String,
    pub name: String,
    /// The server of the call, whose nickname it edits.
    pub guild: Option<String>,
    /// Read from Discord yet, or why not.
    pub loaded: Option<Result<(), String>>,
    pub draft: HenchEdit,
    pub busy: bool,
    pub saved: Option<Result<(), String>>,
}

/// What Summon Henchmen asks of Discord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HenchAsk {
    /// A henchman's profile, its nickname in `guild` too.
    ReadProfile {
        account: String,
        guild: Option<String>,
    },
    /// A henchman's profile changed.
    SaveProfile {
        account: String,
        guild: Option<String>,
        /// Boxed: the rest of the asks, and every other command, are small.
        edit: Box<HenchEdit>,
    },
    /// These saved accounts, by id, join the voice channel `channel` of
    /// the server `guild`, where this account is.
    Summon {
        /// Which summons this is, so answers from an older one are told
        /// apart.
        summons: u64,
        accounts: Vec<String>,
        guild: String,
        channel: String,
        /// They stay in the channel once this account leaves voice.
        stay: bool,
        /// They show their camera on, filming nothing.
        camera: bool,
        /// They go live with a 2 by 2 black picture at one frame a second.
        live: bool,
        /// Auto Voice Status, kept in a channel they're in apart.
        voice_status: Option<HenchStatus>,
    },
    /// Auto Voice Status for those there: kept, changed, or no longer.
    VoiceStatus(Option<HenchStatus>),
    /// They all leave the call and sign out.
    Dismiss,
    /// Their camera and stream turned on or off while they're there.
    Media { camera: bool, live: bool },
    /// The henchman `account` goes to the voice channel `channel` of the
    /// server `guild`, and stays there until called back.
    Move {
        account: String,
        guild: String,
        channel: String,
    },
    /// Those moved come back to follow this account.
    Recall,
    /// "React with all": each of these saved accounts adds every reaction
    /// the message `item` of the chat `room` has, all at once, or with
    /// `add` false takes them back.
    React {
        accounts: Vec<String>,
        room: String,
        item: String,
        add: bool,
    },
}

/// How one of them stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HenchAnswer {
    Status {
        /// The summons it came with: a henchman dismissed may still say
        /// it ended after the next summons began.
        summons: u64,
        account: String,
        note: AltNote,
    },
    Profile {
        account: String,
        result: Result<HenchProfile, String>,
    },
    Saved {
        account: String,
        result: Result<(), String>,
    },
    /// "React with all" started: `accounts` henchmen, one after another,
    /// each with the message's `emojis` reactions.
    Started {
        add: bool,
        accounts: u32,
        emojis: u32,
    },
    /// "React with all" ended: of the `accounts` asked, how many reacted
    /// (or took back) at least one of the message's `emojis`, and why the
    /// others didn't.
    Reacted {
        add: bool,
        accounts: u32,
        emojis: u32,
        tally: ReactTally,
    },
}

/// The henchmen of one "react with all", counted by what each did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReactTally {
    /// Reacted, or took back, at least once.
    pub reacted: u32,
    /// Can't see the chat: not in the server or the group.
    pub blind: u32,
    /// Reacted, but Discord refused some of its reactions.
    pub partly: u32,
    /// Discord refused every reaction it tried.
    pub refused: u32,
    /// Its login or Discord failed.
    pub failed: u32,
}

impl ReactTally {
    /// The notice when none of them reacted, saying why: the reason most
    /// of them had, the first listed on a tie; None when some reacted.
    pub fn why_none(&self) -> Option<&'static str> {
        if self.reacted > 0 {
            return None;
        }
        let reasons = [
            (
                self.blind,
                "No henchman reacted: none of them can see this channel.",
            ),
            (
                self.refused,
                "No henchman reacted: Discord refused their reactions.",
            ),
            (
                self.failed,
                "No henchman reacted: their logins didn't work; see the log.",
            ),
        ];
        reasons
            .into_iter()
            .rev()
            .filter(|(count, _)| *count > 0)
            .max_by_key(|(count, _)| *count)
            .map(|(_, why)| why)
    }
}

/// "React with all", asked before the saved accounts were listed: it goes
/// once they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HenchReact {
    pub item: String,
    pub add: bool,
    /// The saved accounts unticked in the button's menu, who don't come.
    pub skip: Vec<String>,
}

/// One of them, as the dock shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Henchman {
    pub account: String,
    pub name: String,
    pub note: AltNote,
}

/// Summon Henchmen's state: whether they're summoned, and each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HenchmenState {
    pub on: bool,
    /// The latest summons, counted up each time they're summoned.
    pub summons: u64,
    pub members: Vec<Henchman>,
    /// Summoned before the saved accounts were listed: they go once they are.
    pub pending: bool,
    /// The saved accounts left out of the summons, by id.
    pub skip: Vec<String>,
    /// They stay in the channel once the person leaves voice.
    pub stay: bool,
    /// They show their camera on, filming nothing.
    pub camera: bool,
    /// They go live with a 2 by 2 black picture at one frame a second.
    pub live: bool,
    /// Each keeps this account's Auto Voice Status in a channel it's in
    /// apart from it.
    pub voice_status: bool,
    /// A henchman's profile open in Edit Profile.
    pub editing: Option<ProfileEditing>,
    /// "React with all" waiting for the saved accounts to be listed.
    pub reacting: Option<HenchReact>,
    /// The notice last given of who came and who didn't
    /// ([`join_summary`]), so it's given again only as it changes.
    pub summary: Option<String>,
}

impl HenchmenState {
    /// How many are in the call now.
    pub fn in_call(&self) -> usize {
        self.members
            .iter()
            .filter(|member| matches!(member.note, AltNote::InCall(_)))
            .count()
    }

    /// The captcha page waiting for the person, if one does.
    pub fn captcha(&self) -> Option<&str> {
        self.members.iter().find_map(|member| match &member.note {
            AltNote::Captcha(_, page) => Some(page.as_str()),
            _ => None,
        })
    }
}

/// This account's Auto Voice Status, as henchmen keep it in channels of
/// their own: with custom emoji in Discord's form, and without.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HenchStatus {
    pub status: String,
    pub plain: String,
    /// The voice channels left alone, by id.
    pub excluded: Vec<String>,
}

/// The notice once every henchman summoned is in the call or kept out of
/// it: how many came, and who didn't and why. None while some are still on
/// their way, when all came, or when none is there or refused (all gone).
/// `full`: the call's channel is at its user limit as this account sees
/// it, which tells why Discord said nothing.
pub fn join_summary(members: &[Henchman], full: bool) -> Option<String> {
    use crate::badge_farm::JoinRefusal;
    let settled = members.iter().all(|member| {
        matches!(
            member.note,
            AltNote::InCall(_) | AltNote::Refused(..) | AltNote::Ended(_)
        )
    });
    let came = members
        .iter()
        .filter(|member| matches!(member.note, AltNote::InCall(_)))
        .count();
    let refused = members
        .iter()
        .any(|member| matches!(member.note, AltNote::Refused(..)));
    if !settled || came == members.len() || (came == 0 && !refused) {
        return None;
    }
    // Those kept out, by why, in order of why.
    fn put<'a>(groups: &mut Vec<(String, Vec<&'a str>)>, why: String, name: &'a str) {
        match groups.iter_mut().find(|(seen, _)| *seen == why) {
            Some((_, names)) => names.push(name),
            None => groups.push((why, vec![name])),
        }
    }
    let mut groups: Vec<(String, Vec<&str>)> = Vec::new();
    for why in [
        JoinRefusal::Full,
        JoinRefusal::NoPermission,
        JoinRefusal::NotInServer,
        JoinRefusal::NoAnswer,
    ] {
        for member in members {
            if let AltNote::Refused(_, said) = member.note {
                let said = if said == JoinRefusal::NoAnswer && full {
                    JoinRefusal::Full
                } else {
                    said
                };
                if said == why {
                    put(&mut groups, why.reason().to_owned(), &member.name);
                }
            }
        }
    }
    for member in members {
        if let AltNote::Ended(Some(why)) = &member.note {
            put(&mut groups, why.clone(), &member.name);
        }
    }
    let groups: Vec<String> = groups
        .into_iter()
        .map(|(why, names)| format!("{}: {why}", names.join(", ")))
        .collect();
    Some(format!(
        "{came} of {} henchmen joined; {}",
        members.len(),
        groups.join("; ")
    ))
}

/// Colonize: the henchmen `accounts` shared out among the voice channels
/// `channels` in turn, so each has as many as the next, give or take one.
pub fn colonies(accounts: &[String], channels: &[String]) -> Vec<(String, String)> {
    if channels.is_empty() {
        return vec![];
    }
    accounts
        .iter()
        .enumerate()
        .map(|(place, account)| (account.clone(), channels[place % channels.len()].clone()))
        .collect()
}

/// The saved accounts `accounts` summoned, by id, `me` and those in
/// `skip` left out, at most [`MOST_HENCHMEN`]; and whether some chosen
/// were left out for that.
pub fn chosen<'a>(
    accounts: impl IntoIterator<Item = &'a str>,
    me: &str,
    skip: &[String],
) -> (Vec<&'a str>, bool) {
    let mut picked: Vec<&str> = accounts
        .into_iter()
        .filter(|account| *account != me && !skip.iter().any(|skipped| skipped == account))
        .collect();
    let over = picked.len() > MOST_HENCHMEN;
    picked.truncate(MOST_HENCHMEN);
    (picked, over)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::badge_farm::JoinRefusal;

    fn member(name: &str, note: AltNote) -> Henchman {
        Henchman {
            account: name.to_owned(),
            name: name.to_owned(),
            note,
        }
    }

    #[test]
    fn says_who_came_and_why_the_others_didnt() {
        let came = |name: &str| member(name, AltNote::InCall(name.to_owned()));
        let refused = |name: &str, why| member(name, AltNote::Refused(name.to_owned(), why));
        // Still on their way: nothing yet.
        let waiting = [came("a"), member("b", AltNote::Connecting)];
        assert_eq!(join_summary(&waiting, false), None);
        // All in: nothing to say.
        assert_eq!(join_summary(&[came("a"), came("b")], false), None);
        // All gone: their own notices say why.
        let gone = [member("a", AltNote::Ended(None))];
        assert_eq!(join_summary(&gone, false), None);
        let some = [
            came("a"),
            refused("b", JoinRefusal::NoAnswer),
            refused("c", JoinRefusal::NoPermission),
            refused("d", JoinRefusal::NoAnswer),
            member(
                "e",
                AltNote::Ended(Some("e isn't in this server".to_owned())),
            ),
        ];
        assert_eq!(
            join_summary(&some, false).as_deref(),
            Some(
                "1 of 5 henchmen joined; c: no permission; b, d: Discord didn't let them in; \
                 e: e isn't in this server"
            )
        );
        // The call at its user limit tells why Discord said nothing.
        assert_eq!(
            join_summary(&some[..4], true).as_deref(),
            Some("1 of 4 henchmen joined; b, d: channel full; c: no permission")
        );
    }

    #[test]
    fn at_most_twenty_come_and_not_those_skipped() {
        let ids: Vec<String> = (0..24).map(|n| n.to_string()).collect();
        let (picked, over) = chosen(ids.iter().map(String::as_str), "0", &["3".to_owned()]);
        let twenty: Vec<String> = (1..=21)
            .filter(|n| *n != 3)
            .map(|n| n.to_string())
            .collect();
        assert_eq!(picked, twenty);
        assert!(over);
        let (picked, over) = chosen(["0", "1", "2"], "0", &[]);
        assert_eq!(picked, ["1", "2"]);
        assert!(!over);
    }
}
