//! Many people moved between a server's voice channels, each to their own:
//! those of a role, teams by chance, and places saved to go back to, as Move
//! People shows before anything goes; and the time set to bring them back.
//! It moves nobody by itself: [`Action::MoveEach`] does, from a click or as
//! the time the user set comes.

use super::{picks::Ways, *};
use crate::chat::Permission;

/// How late bringing everyone back may be and still go by itself, in
/// milliseconds: later, as after this computer slept, it's asked about.
const LATE: u64 = 60_000;
const MINUTE: u64 = 60_000;
/// What Later adds, in minutes.
pub const LATER_MINUTES: u64 = 5;

const ROOM_GONE: &str = "Nobody was brought back: that voice channel is gone.";
const MAY_NOT: &str = "Nobody was brought back: you can't move members there any more.";
const NOBODY: &str = "Nobody is left to bring back.";
const AWAY: &str = "Nobody was brought back yet: that server's voice channels aren't here now.";
const GOING: &str = "People are still being moved. Try again in a moment.";

/// How long the computer sleeps, at least, for a time that came meanwhile
/// to be asked about: who is where may be old.
const NAP: std::time::Duration = std::time::Duration::from_secs(5);

/// A voice channel of a server, as Move People lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrowdRoom {
    pub room: String,
    pub name: String,
    pub people: usize,
    /// Its user limit, or 0 without one.
    pub limit: usize,
    /// This account may move people into it.
    pub open: bool,
}

/// What becomes of someone who'd be moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    Goes,
    /// They're there already.
    There,
    /// That channel is closed to them.
    Closed,
}

/// Someone in voice, where they are now and where they'd go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seat {
    pub who: Picked,
    pub name: String,
    pub to: String,
    pub fate: Fate,
}

/// What moving people each to their own channel would do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seating {
    pub seats: Vec<Seat>,
    /// How many of them aren't in voice.
    pub away: usize,
    /// How many of the channels are gone.
    pub gone: usize,
}

/// How a crowd is divided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Teams {
    /// In so many teams.
    Count(usize),
    /// In teams of so many at most.
    Size(usize),
}

impl Teams {
    /// How many teams `people` make: dealt one each in turn, their sizes
    /// differ by one at most.
    pub fn of(self, people: usize) -> usize {
        match self {
            Self::Count(count) => count.max(1),
            Self::Size(size) => people.div_ceil(size.max(1)).max(1),
        }
    }
}

/// Puts `people` in an order of chance, the same one for the same `seed`.
pub fn shuffle(people: &mut [Picked], seed: Option<u64>) {
    use rand::{SeedableRng, seq::SliceRandom};
    let mut chance = rand::rngs::StdRng::seed_from_u64(seed.unwrap_or_else(rand::random));
    people.shuffle(&mut chance);
}

/// The time set to bring people of a server back to one voice channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BringBack {
    pub to: String,
    /// The channel's name as it was set.
    pub name: String,
    /// When, in milliseconds since 1970.
    pub until: u64,
    /// The time passed without it: it waits for a click.
    pub late: bool,
    /// Who was sent away, each with the voice channel they went to: only
    /// those who went, once Discord has answered for all.
    sent: Vec<(String, String)>,
    /// Those of them Discord hasn't said it moved yet.
    waiting: HashSet<String>,
    /// Everyone in the channels they went to comes back, but this account,
    /// rather than they alone, wherever they are.
    everyone: bool,
    /// The clock when it was last looked at, to know of a sleep.
    looked: crate::clock::Look,
    account: Option<String>,
}

impl BringBack {
    /// How many minutes are left at `now`, the one going on counted.
    pub fn minutes(&self, now: u64) -> u64 {
        self.until.saturating_sub(now).div_ceil(MINUTE)
    }

    /// Whether it's `me`'s, for the server of `to`.
    fn is_for(&self, me: Option<&str>, to: &str) -> bool {
        self.account.as_deref() == me && server_of(&self.to) == server_of(to)
    }
}

/// Whether the computer slept between two looks at its clock.
fn slept(before: crate::clock::Look, now: crate::clock::Look) -> bool {
    let since = now.0.saturating_sub(before.0);
    since.saturating_sub(now.1.saturating_sub(before.1)) >= NAP
}

/// How long from `now` until one of the times `until` comes or, while their
/// minutes show (`shown`), one of those is another, in milliseconds. Unseen,
/// it wakes a minute before too: only a sleep since then counts.
pub fn bring_back_wait(until: &[u64], now: u64, shown: bool) -> u64 {
    let waits = until.iter().map(|until| match until.saturating_sub(now) {
        0 => 1000,
        left if shown => (left - 1) % MINUTE + 1,
        left if left > MINUTE => left - MINUTE,
        left => left,
    });
    waits.min().unwrap_or(MINUTE)
}

fn server_of(room: &str) -> Option<&str> {
    discord::parse_room(room).map(|(server, _)| server)
}

impl AppState {
    /// The times set to bring people back, one for each server.
    pub fn bring_backs(&self) -> impl Iterator<Item = &BringBack> {
        self.bring_back
            .iter()
            .filter(|back| back.account == self.discord_user)
    }
}

impl Application {
    /// The voice channels of the server of `place`, in its list's order.
    pub fn crowd_rooms(&self, place: &str) -> Vec<CrowdRoom> {
        let ways = Ways::new(self, place);
        let rooms: HashMap<&str, &Arc<ChatRoom>> = self
            .state
            .rooms
            .iter()
            .filter(|room| room.voice)
            .map(|room| (room.id.as_str(), room))
            .collect();
        ways.channels
            .iter()
            .map(|way| {
                let known = rooms.get(way.room.as_str());
                CrowdRoom {
                    room: way.room.clone(),
                    name: way.name.clone(),
                    people: known.map_or(0, |room| room.people.len()),
                    limit: known.map_or(0, |room| room.voice_limit as usize),
                    open: self.may(&way.room, Permission::MoveMembers),
                }
            })
            .collect()
    }

    /// Whether the voice channel `place` offers Move People: this account
    /// may move those in it, and its server has another to move them to.
    pub fn moves_people(&self, place: &str) -> bool {
        self.may(place, Permission::MoveMembers)
            && self
                .crowd_rooms(place)
                .iter()
                .any(|room| room.open && room.room != place)
    }

    /// Everyone in voice in the server of `place`, or in its voice channel
    /// `room` alone, in the channel list's order; this account too.
    pub fn crowd(&self, place: &str, room: Option<&str>) -> Vec<(Picked, &chat::VoicePerson)> {
        let server = server_of(place);
        self.state
            .rooms
            .iter()
            .filter(|known| {
                known.voice
                    && server.is_some()
                    && server_of(&known.id) == server
                    && room.is_none_or(|room| known.id == room)
            })
            .flat_map(|known| {
                known.people.iter().map(move |person| {
                    let who = Picked {
                        place: known.id.clone(),
                        user: person.id.clone(),
                    };
                    (who, person)
                })
            })
            .collect()
    }

    /// Those of `crowd` who hold any of `roles`, @everyone's being the
    /// server's own id, and how many are left out as their roles aren't
    /// known. Discord isn't asked for them.
    pub fn with_roles(&self, crowd: Vec<Picked>, roles: &[String]) -> (Vec<Picked>, usize) {
        let server = crowd.first().and_then(|first| server_of(&first.place));
        if server.is_some_and(|server| roles.iter().any(|role| role == server)) {
            return (crowd, 0);
        }
        let mut unknown = 0;
        let mut held = Vec::new();
        for one in crowd {
            match self.known_roles(&one.place, &one.user) {
                Some(own) if own.iter().any(|role| roles.contains(role)) => held.push(one),
                Some(_) => {}
                None => unknown += 1,
            }
        }
        (held, unknown)
    }

    /// What moving each of `group`, all of one server, to the voice channel
    /// beside them would do, from wherever each is now.
    pub fn seating(&self, group: &[(Picked, String)]) -> Seating {
        let mut seating = Seating::default();
        let Some((first, _)) = group.first() else {
            return seating;
        };
        let everyone = self.voices(&first.place);
        let mut ways = Ways::new(self, &first.place);
        let places: HashMap<String, usize> = ways
            .channels
            .iter()
            .enumerate()
            .map(|(at, way)| (way.room.clone(), at))
            .collect();
        let mut gone: HashSet<&str> = HashSet::new();
        for (pick, to) in group {
            let Some(at) = places.get(to).copied() else {
                gone.insert(to);
                continue;
            };
            let Some((room, person)) = everyone.get(pick.user.as_str()) else {
                seating.away += 1;
                continue;
            };
            let fate = if *room == to.as_str() {
                Fate::There
            } else if ways.open(room, &pick.user, at) {
                Fate::Goes
            } else {
                Fate::Closed
            };
            seating.seats.push(Seat {
                who: Picked {
                    place: (*room).to_owned(),
                    user: pick.user.clone(),
                },
                name: person.name.clone(),
                to: to.clone(),
                fate,
            });
        }
        seating.gone = gone.len();
        seating
    }

    /// Has those `sent` away, each with the voice channel they're being
    /// moved to, or `everyone` in those channels by then, brought back to
    /// `to` at `until`, in place of any time set for that server before.
    pub fn set_bring_back(
        &mut self,
        to: &str,
        until: u64,
        sent: Vec<(String, String)>,
        everyone: bool,
    ) {
        let Some(name) = self
            .state
            .rooms
            .iter()
            .find(|room| room.id == to)
            .map(|room| room.name.clone())
        else {
            return;
        };
        // This account and the henchmen go by themselves.
        let waiting = {
            let ways = Ways::new(self, to);
            let asked = sent.iter().filter(|(user, _)| ways.moved_by_request(user));
            asked.map(|(user, _)| user.clone()).collect()
        };
        let back = BringBack {
            to: to.to_owned(),
            name,
            until,
            late: false,
            sent,
            waiting,
            everyone,
            looked: crate::clock::look(),
            account: self.state.discord_user.clone(),
        };
        self.cancel_bring_back(to);
        self.state.bring_back.push(back);
    }

    /// Discord moved those in `went`.
    pub(super) fn sent_away(&mut self, went: &[chat::PacedStep]) {
        let went: HashSet<(&str, &str)> = went
            .iter()
            .filter_map(|step| match step {
                chat::PacedStep::Member {
                    user,
                    change: chat::MemberChange::Move(Some(to)),
                    ..
                } => Some((user.as_str(), to.as_str())),
                _ => None,
            })
            .collect();
        let me = self.state.discord_user.as_deref();
        let own = self.state.bring_back.iter_mut();
        for back in own.filter(|back| back.account.as_deref() == me) {
            for (user, to) in &back.sent {
                if went.contains(&(user.as_str(), to.as_str())) {
                    back.waiting.remove(user);
                }
            }
        }
    }

    /// Nobody is being moved any more: those Discord didn't move, refused or
    /// stopped before their turn, aren't brought back, nor is a channel's
    /// everyone where nobody went. A time set for nobody goes.
    pub(super) fn settle_bring_backs(&mut self) {
        self.state.bring_back.retain_mut(|back| {
            let waiting = std::mem::take(&mut back.waiting);
            back.sent.retain(|(user, _)| !waiting.contains(user));
            !back.sent.is_empty()
        });
    }

    /// Nobody of the server of `to` is brought back any more.
    pub fn cancel_bring_back(&mut self, to: &str) {
        let me = self.state.discord_user.as_deref();
        self.state.bring_back.retain(|back| !back.is_for(me, to));
    }

    /// No time set holds any more: the account was left.
    pub fn forget_bring_backs(&mut self) {
        self.state.bring_back.clear();
    }

    /// [`LATER_MINUTES`] more until those of the server of `to` are brought
    /// back, from `now` if the time has passed.
    pub fn later_bring_back(&mut self, to: &str, now: u64) {
        let me = self.state.discord_user.as_deref();
        for back in &mut self.state.bring_back {
            if back.is_for(me, to) {
                back.until = back.until.max(now) + LATER_MINUTES * MINUTE;
                back.late = false;
                back.looked = crate::clock::look();
            }
        }
    }

    /// Bring back now: whom to move and where, and the time set goes. When
    /// nobody can go it stays, waiting for a click, with a notice that says
    /// why, unless its channel is gone.
    pub fn bring_back_now(&mut self, to: &str) -> Vec<(Picked, String)> {
        let group = self.bring_back_group(to);
        if !group.is_empty() {
            self.cancel_bring_back(to);
        }
        group
    }

    /// Whom [`Self::bring_back_now`] would move and where, the time set
    /// kept.
    pub fn bring_back_group(&mut self, to: &str) -> Vec<(Picked, String)> {
        if !self.moves_going() {
            self.settle_bring_backs();
        }
        let me = self.state.discord_user.as_deref();
        let mut own = self.state.bring_back.iter();
        let found = own
            .position(|back| back.is_for(me, to))
            .filter(|_| self.state.discord_online);
        let Some(at) = found else {
            return vec![];
        };
        let back = &self.state.bring_back[at];
        if !back.waiting.is_empty() {
            self.state.notice = Some(GOING.into());
            return vec![];
        }
        match self.brought_back(back) {
            Ok(group) => group,
            Err(why) => {
                if why == ROOM_GONE {
                    self.state.bring_back.remove(at);
                } else {
                    self.state.bring_back[at].late = true;
                }
                self.state.notice = Some(why.into());
                vec![]
            }
        }
    }

    /// Each time set that has come by `now` waits for a click, as Preview
    /// Group Moves has it: nobody goes before the user has seen who would.
    pub fn hold_bring_backs(&mut self, now: u64) {
        let me = self.state.discord_user.as_deref();
        for back in &mut self.state.bring_back {
            if back.account.as_deref() == me && now >= back.until {
                back.late = true;
            }
        }
    }

    /// Whom to move and where, for each time set that has come by `now`, as
    /// the clock reads `look`. One that passed more than [`LATE`] ago, or
    /// came as the computer slept or while Discord is out of reach, waits for
    /// a click instead; one whose people are still on their way, for them.
    pub fn bring_back_due(
        &mut self,
        now: u64,
        look: crate::clock::Look,
    ) -> Vec<Vec<(Picked, String)>> {
        if !self.moves_going() {
            self.settle_bring_backs();
        }
        let online = self.state.discord_online;
        let me = self.state.discord_user.as_deref();
        let mut due = Vec::new();
        for back in &mut self.state.bring_back {
            if back.late || back.account.as_deref() != me {
                continue;
            }
            let slept = slept(std::mem::replace(&mut back.looked, look), look);
            if now < back.until {
                continue;
            }
            back.late = !online || slept || now >= back.until + LATE;
            if !back.late && back.waiting.is_empty() {
                due.push(back.to.clone());
            }
        }
        due.iter().map(|to| self.bring_back_now(to)).collect()
    }

    /// Whom `back` moves now, or why nobody.
    fn brought_back(&self, back: &BringBack) -> Result<Vec<(Picked, String)>, &'static str> {
        let ways = Ways::new(self, &back.to);
        let listed = self
            .state
            .rooms
            .iter()
            .any(|room| room.id == back.to && room.voice);
        if ways.channels.is_empty() {
            return Err(AWAY);
        }
        if !ways.channels.iter().any(|way| way.room == back.to) {
            return Err(ROOM_GONE);
        }
        if !listed {
            return Err(AWAY);
        }
        if !self.may(&back.to, Permission::MoveMembers) {
            return Err(MAY_NOT);
        }
        let me = self.state.discord_user.as_deref();
        let chosen: HashSet<&str> = back
            .sent
            .iter()
            .map(|(user, to)| if back.everyone { to } else { user }.as_str())
            .collect();
        let group: Vec<(Picked, String)> = self
            .crowd(&back.to, None)
            .into_iter()
            .map(|(who, _)| who)
            .filter(|who| {
                if back.everyone {
                    chosen.contains(who.place.as_str()) && Some(who.user.as_str()) != me
                } else {
                    chosen.contains(who.user.as_str())
                }
            })
            .filter(|who| who.place != back.to)
            .map(|who| (who, back.to.clone()))
            .collect();
        if group.is_empty() {
            return Err(NOBODY);
        }
        Ok(group)
    }
}

#[cfg(all(test, feature = "discord"))]
mod tests {
    use super::*;
    use crate::application::member_server as server;
    use crate::chat::{DiscordCommand, MemberChange, VoicePerson};

    const LOUNGE: &str = "discord:10:12";
    const DEN: &str = "discord:10:13";
    const VAULT: &str = "discord:10:14";

    /// Someone in the voice channel `room`, and nowhere else; in none, they
    /// left.
    fn sits(app: &mut Application, room: &str, user: &str) {
        for known in &mut app.state.rooms {
            let known = Arc::make_mut(known);
            known.people.retain(|person| person.id != user);
            if known.id == room {
                known.people.push(VoicePerson {
                    id: user.into(),
                    name: format!("Name {user}"),
                    ..Default::default()
                });
            }
        }
    }

    fn picked(user: &str) -> Picked {
        Picked {
            place: LOUNGE.into(),
            user: user.into(),
        }
    }

    fn crowd(app: &Application, room: Option<&str>) -> Vec<Picked> {
        let crowd = app.crowd(LOUNGE, room).into_iter();
        crowd.map(|(who, _)| who).collect()
    }

    fn users(people: &[Picked]) -> Vec<&str> {
        let mut users: Vec<&str> = people.iter().map(|one| one.user.as_str()).collect();
        users.sort_unstable();
        users
    }

    #[test]
    fn a_role_finds_its_people_and_says_whose_roles_arent_known() {
        let mut app = server(&["30"]);
        sits(&mut app, DEN, "3");
        sits(&mut app, LOUNGE, "7");
        sits(&mut app, DEN, "555");
        let with = |app: &Application, room: Option<&str>, roles: &[&str]| {
            let roles: Vec<String> = roles.iter().map(|role| (*role).to_owned()).collect();
            let (held, unknown) = app.with_roles(crowd(app, room), &roles);
            (users(&held).join(" "), unknown)
        };
        // Cara is one of the Leads, Dave of the Crew, Hal has no role.
        assert_eq!(with(&app, None, &["40"]), ("3".into(), 1));
        assert_eq!(with(&app, None, &["40", "20"]), ("3 4".into(), 1));
        assert_eq!(with(&app, Some(LOUNGE), &["40", "20"]), ("4".into(), 0));
        assert_eq!(with(&app, None, &[]), (String::new(), 1));
        // @everyone's is everyone, known or not.
        assert_eq!(with(&app, None, &["10"]), ("1 3 4 555 7".into(), 0));
    }

    #[test]
    fn the_seating_says_who_goes_who_may_not_and_what_is_gone() {
        let mut app = server(&["30"]);
        sits(&mut app, LOUNGE, "3");
        sits(&mut app, DEN, "7");
        let group: Vec<(Picked, String)> = [
            ("3", VAULT),
            ("4", VAULT),
            ("7", DEN),
            ("6", DEN),
            ("1", "discord:10:99"),
        ]
        .map(|(user, to)| (picked(user), to.to_owned()))
        .into();
        let seating = app.seating(&group);
        let fates: Vec<(&str, Fate)> = seating
            .seats
            .iter()
            .map(|seat| (seat.who.user.as_str(), seat.fate))
            .collect();
        assert_eq!(
            fates,
            [("3", Fate::Goes), ("4", Fate::Closed), ("7", Fate::There)]
        );
        assert_eq!((seating.away, seating.gone), (1, 1));
        // Moved, only those who may go are asked for, each to their own.
        app.state.discord_online = true;
        let going = app.move_each(&group);
        assert_eq!(going.moves.len(), 1);
        assert_eq!(going.refused.len(), 1);
        let mut group = group;
        group[1].1 = DEN.into();
        let asked: Vec<(String, MemberChange)> = app
            .dispatch(Action::MoveEach(group))
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::Member {
                    user, change, ..
                })) => Some((user, change)),
                _ => None,
            })
            .collect();
        assert_eq!(
            asked,
            [
                ("3".to_owned(), MemberChange::Move(Some(VAULT.into()))),
                ("4".to_owned(), MemberChange::Move(Some(DEN.into()))),
            ]
        );
    }

    #[test]
    fn move_people_is_offered_to_who_may_move_them() {
        assert!(server(&["30"]).moves_people(LOUNGE));
        assert!(!server(&["20"]).moves_people(LOUNGE));
        let rooms = server(&["30"]).crowd_rooms(LOUNGE);
        let names: Vec<&str> = rooms.iter().map(|room| room.name.as_str()).collect();
        assert_eq!(names, ["Lounge", "Den", "Vault"]);
        assert_eq!(rooms[0].people, 2);
    }

    #[test]
    fn teams_differ_by_one_at_most_and_chance_keeps_everyone() {
        assert_eq!(Teams::Count(3).of(10), 3);
        assert_eq!(Teams::Count(0).of(10), 1);
        assert_eq!(Teams::Size(4).of(10), 3);
        assert_eq!(Teams::Size(4).of(0), 1);
        let people: Vec<Picked> = (0..1000).map(|at| picked(&at.to_string())).collect();
        let dealt = |seed| {
            let mut dealt = people.clone();
            shuffle(&mut dealt, Some(seed));
            dealt
        };
        assert_eq!(dealt(1), dealt(1));
        assert_ne!(dealt(1), dealt(2));
        assert_eq!(users(&dealt(1)), users(&people), "nobody lost or doubled");
        let teams = Teams::Count(7).of(1000);
        let mut sizes = vec![0; teams];
        for at in 0..1000 {
            sizes[at % teams] += 1;
        }
        let (least, most) = (sizes.iter().min(), sizes.iter().max());
        assert_eq!((least, most), (Some(&142), Some(&143)));
    }

    /// Alice, who may move members, sends Cara and Hal to Den, to be back in
    /// the Lounge at 600,000.
    fn away() -> Application {
        let mut app = server(&["30"]);
        app.state.discord_online = true;
        for user in ["3", "7"] {
            sits(&mut app, DEN, user);
        }
        app.set_bring_back(LOUNGE, 600_000, sent(&["3", "7"]), false);
        app.apply(Event::ChangesMade {
            went: ["3", "7"].map(to_den).into(),
            failed: Vec::new(),
        });
        app
    }

    fn sent(users: &[&str]) -> Vec<(String, String)> {
        users
            .iter()
            .map(|user| ((*user).to_owned(), DEN.to_owned()))
            .collect()
    }

    fn to_den(user: &str) -> chat::PacedStep {
        chat::PacedStep::Member {
            server: "discord:10".into(),
            user: user.into(),
            change: MemberChange::Move(Some(DEN.into())),
        }
    }

    /// A clock that ran so many seconds, and of them awake.
    fn look(ran: u64, awake: u64) -> crate::clock::Look {
        (
            std::time::Duration::from_secs(ran),
            std::time::Duration::from_secs(awake),
        )
    }

    fn due(app: &mut Application, now: u64) -> Vec<String> {
        for back in &mut app.state.bring_back {
            back.looked = look(0, 0);
        }
        let due = app.bring_back_due(now, look(0, 0));
        due.into_iter()
            .flatten()
            .map(|(who, to)| {
                assert_eq!(to, LOUNGE);
                who.user
            })
            .collect()
    }

    #[test]
    fn those_moved_come_back_when_the_time_set_comes() {
        let mut app = away();
        let minutes = |app: &Application, now| app.state.bring_backs().next().unwrap().minutes(now);
        assert_eq!([0, 1, 540_000].map(|now| minutes(&app, now)), [10, 10, 1]);
        assert!(due(&mut app, 599_999).is_empty());
        // Hal left voice; Dave, in the Lounge all along, isn't one of them.
        sits(&mut app, "", "7");
        assert_eq!(due(&mut app, 600_010), ["3"]);
        assert_eq!(app.state.bring_backs().count(), 0, "once");
        assert!(due(&mut app, 600_020).is_empty());
        // Everyone in the rooms used, this account aside.
        sits(&mut app, DEN, "6");
        sits(&mut app, DEN, "1");
        app.set_bring_back(LOUNGE, 700_000, sent(&["1"]), true);
        assert_eq!(due(&mut app, 700_000), ["3", "6"]);
    }

    /// Stop, or Discord's refusal, left some where they were: they aren't
    /// brought back, nor is anybody before the job has ended.
    #[test]
    fn only_those_discord_moved_come_back() {
        let ended = |app: &mut Application, went: &[&str], failed: &[&str]| {
            app.apply(Event::ChangesMade {
                went: went.iter().copied().map(to_den).collect(),
                failed: failed.iter().copied().map(to_den).collect(),
            });
            app.apply(Event::PacedDone {
                kind: chat::PacedKind::Move,
                done: went.len(),
                total: 2,
                failures: Vec::new(),
                stopped: true,
                jobs: 1,
            });
        };
        let going = || {
            let mut app = server(&["30"]);
            app.state.discord_online = true;
            sits(&mut app, LOUNGE, "3");
            for user in ["3", "4"] {
                app.dispatch(Action::ChangeMember {
                    place: LOUNGE.into(),
                    user: user.into(),
                    change: MemberChange::Move(Some(DEN.into())),
                });
            }
            app.set_bring_back(LOUNGE, 600_000, sent(&["3", "4"]), false);
            app
        };
        let mut app = going();
        sits(&mut app, DEN, "3");
        assert!(due(&mut app, 600_000).is_empty(), "still being moved");
        assert!(app.bring_back_now(LOUNGE).is_empty());
        assert_eq!(app.state.notice.as_deref(), Some(GOING));
        // The two were asked for in two jobs.
        ended(&mut app, &["3"], &[]);
        ended(&mut app, &[], &["4"]);
        // Dave goes there later, by himself.
        sits(&mut app, DEN, "4");
        assert_eq!(due(&mut app, 600_010), ["3"]);
        let mut app = going();
        ended(&mut app, &[], &["3"]);
        ended(&mut app, &[], &["4"]);
        assert_eq!(app.state.bring_backs().count(), 0, "nobody went");
    }

    #[test]
    fn a_time_that_came_as_the_computer_slept_is_asked_about() {
        let mut app = away();
        app.state.bring_back[0].looked = look(0, 0);
        // A sleep that ended before it doesn't count.
        assert!(app.bring_back_due(500_000, look(400, 100)).is_empty());
        assert!(!app.state.bring_back[0].late);
        assert!(app.bring_back_due(610_000, look(510, 180)).is_empty());
        assert!(app.state.bring_back[0].late);
        assert_eq!(app.bring_back_now(LOUNGE).len(), 2);
    }

    #[test]
    fn a_time_set_can_wait_longer_go_now_or_not_at_all() {
        let mut app = away();
        app.later_bring_back(LOUNGE, 0);
        assert!(due(&mut app, 600_000).is_empty());
        assert_eq!(app.bring_back_now(DEN).len(), 2, "named by its server");
        assert_eq!(app.state.bring_backs().count(), 0);
        let mut app = away();
        app.cancel_bring_back(LOUNGE);
        assert!(due(&mut app, 600_000).is_empty());
        assert_eq!(app.state.notice, None);
        // Another account doesn't see it.
        let mut app = away();
        app.state.discord_user = Some("2".into());
        assert_eq!(app.state.bring_backs().count(), 0);
        assert!(due(&mut app, 600_000).is_empty());
        assert!(app.bring_back_now(LOUNGE).is_empty());
        app.cancel_bring_back(LOUNGE);
        assert_eq!(app.state.bring_back.len(), 1, "nor touches it");
        app.forget_discord();
        assert!(app.state.bring_back.is_empty());
    }

    /// With Preview Group Moves on: who would go is known, and the time set
    /// goes only once they do.
    #[test]
    fn held_it_waits_for_a_click_and_looking_keeps_it() {
        let mut app = away();
        app.hold_bring_backs(599_999);
        assert!(!app.state.bring_back[0].late);
        app.hold_bring_backs(600_000);
        assert!(app.state.bring_back[0].late);
        assert!(due(&mut app, 600_000).is_empty());
        assert_eq!(app.bring_back_group(LOUNGE).len(), 2);
        assert_eq!(app.state.bring_backs().count(), 1);
        assert_eq!(app.bring_back_now(LOUNGE).len(), 2);
        assert_eq!(app.state.bring_backs().count(), 0);
    }

    #[test]
    fn past_its_time_or_offline_it_waits_for_a_click() {
        let mut app = away();
        assert!(due(&mut app, 600_000 + LATE).is_empty(), "slept past it");
        assert!(app.state.bring_backs().all(|back| back.late));
        assert!(due(&mut app, 900_000).is_empty());
        app.later_bring_back(LOUNGE, 900_000);
        assert_eq!(due(&mut app, 1_200_000).len(), 2);
        let mut app = away();
        app.state.discord_online = false;
        assert!(due(&mut app, 600_000).is_empty());
        assert!(app.bring_back_now(LOUNGE).is_empty());
        app.state.discord_online = true;
        assert_eq!(app.bring_back_now(LOUNGE).len(), 2);
    }

    #[test]
    fn a_channel_gone_or_a_permission_lost_brings_nobody_back_and_says_so() {
        let mut app = away();
        app.state.bring_back[0].to = "discord:10:99".into();
        assert!(due(&mut app, 600_000).is_empty());
        assert_eq!(app.state.notice.as_deref(), Some(ROOM_GONE));
        assert_eq!(app.state.bring_backs().count(), 0);
        // Not listed yet, as after connecting again: it waits for a click.
        let mut app = away();
        let rooms = app.state.rooms.clone();
        app.state.rooms.retain(|room| room.id != LOUNGE);
        assert!(due(&mut app, 600_000).is_empty());
        assert_eq!(app.state.notice.as_deref(), Some(AWAY));
        assert!(app.state.bring_backs().all(|back| back.late));
        app.state.rooms = rooms;
        assert_eq!(app.bring_back_now(LOUNGE).len(), 2);
        let mut app = away();
        let mut plain = server(&["20"]);
        plain.state.discord_online = true;
        plain.state.bring_back = std::mem::take(&mut app.state.bring_back);
        assert!(due(&mut plain, 600_000).is_empty());
        assert_eq!(plain.state.notice.as_deref(), Some(MAY_NOT));
        assert!(plain.state.bring_backs().all(|back| back.late));
        let mut app = away();
        for user in ["3", "7"] {
            sits(&mut app, "", user);
        }
        assert!(due(&mut app, 600_000).is_empty());
        assert_eq!(app.state.notice.as_deref(), Some(NOBODY));
    }

    #[test]
    fn it_wakes_for_the_hour_and_for_minutes_only_while_they_show() {
        assert_eq!(bring_back_wait(&[600_000], 0, false), 540_000);
        assert_eq!(bring_back_wait(&[600_000], 540_000, false), 60_000);
        assert_eq!(bring_back_wait(&[600_000], 0, true), 60_000);
        assert_eq!(bring_back_wait(&[600_000], 10_000, true), 50_000);
        assert_eq!(bring_back_wait(&[600_000, 90_000], 0, false), 30_000);
        assert_eq!(bring_back_wait(&[600_000], 599_999, true), 1);
    }
}
