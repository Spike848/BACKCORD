//! Several people picked at once with Ctrl, whom one menu acts on
//! together: in a voice channel's list or a server's member list.

use super::*;
use crate::chat::Permission;

/// Someone picked, with the place their menu acts in: the voice channel
/// that lists them, or the channel whose member list shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picked {
    pub place: String,
    pub user: String,
}

/// Everyone picked, in the order they were, each once: hundreds, when a
/// whole event's voice channels are picked, so whether someone is among them
/// is known without going through them all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picks {
    list: Vec<Picked>,
    users: HashSet<String>,
}

impl std::ops::Deref for Picks {
    type Target = [Picked];

    fn deref(&self) -> &[Picked] {
        &self.list
    }
}

impl Picks {
    pub fn has(&self, user: &str) -> bool {
        self.users.contains(user)
    }

    pub(super) fn clear(&mut self) {
        self.list.clear();
        self.users.clear();
    }

    /// Picks someone, or lets them go if picked.
    fn toggle(&mut self, pick: Picked) {
        if self.users.remove(&pick.user) {
            self.list.retain(|known| known.user != pick.user);
        } else {
            self.users.insert(pick.user.clone());
            self.list.push(pick);
        }
    }

    /// Picks these, each once, and nobody else.
    fn set(&mut self, picks: Vec<Picked>) {
        self.clear();
        for pick in picks {
            if self.users.insert(pick.user.clone()) {
                self.list.push(pick);
            }
        }
    }
}

/// What moving several people to one voice channel does.
pub struct GroupMove {
    /// One for each who goes.
    pub moves: Vec<Action>,
    /// The names of those who may not go there.
    pub refused: Vec<String>,
}

/// What a menu of several people offers, of what each one's own offers:
/// what acts on each the same, and none of what's about one person (their
/// profile, a message or a call, a note, a nickname, their roles, an ID).
const TOGETHER: [MenuChoice; 18] = [
    MenuChoice::Mention,
    MenuChoice::AddFriend,
    MenuChoice::Unfriend,
    MenuChoice::Ignore,
    MenuChoice::Unignore,
    MenuChoice::Block,
    MenuChoice::Unblock,
    MenuChoice::LocalMute,
    MenuChoice::SoundboardMute,
    MenuChoice::BypassEffects,
    MenuChoice::MoveTo,
    MenuChoice::ServerMute,
    MenuChoice::ServerDeafen,
    MenuChoice::Disconnect,
    MenuChoice::Timeout,
    MenuChoice::RemoveTimeout,
    MenuChoice::Kick,
    MenuChoice::Ban,
];

/// What a menu of several people offers when only some of them have it in
/// their own menus, acting on those: a friend request to those who aren't
/// friends yet, and unfriending those who are.
const ANY_OF: [MenuChoice; 2] = [MenuChoice::AddFriend, MenuChoice::Unfriend];

/// What a menu of several people offers for those of them in voice, once
/// all of these have it: one who left voice doesn't take it from the rest.
const IN_VOICE: [MenuChoice; 5] = [
    MenuChoice::LocalMute,
    MenuChoice::SoundboardMute,
    MenuChoice::BypassEffects,
    MenuChoice::MoveTo,
    MenuChoice::Disconnect,
];

impl Application {
    /// Picks someone along with the rest, or lets them go if picked; one
    /// from another server than those picked starts the picking anew.
    pub(super) fn pick(&mut self, place: String, user: String) -> Vec<Effect> {
        let server = self.pick_server(&place);
        let first = self.state.picked.first().map(|first| first.place.clone());
        if first.is_some_and(|first| first != place && self.pick_server(&first) != server) {
            self.state.picked.clear();
        }
        self.state.picked.toggle(Picked { place, user });
        vec![]
    }

    /// Picks these people alone, as a box over them or Pick everyone here
    /// does; of several servers', those of the last one's.
    pub(super) fn pick_these(&mut self, mut picks: Vec<Picked>) -> Vec<Effect> {
        fn server(pick: &Picked) -> Option<&str> {
            discord::parse_room(&pick.place).map(|(server, _)| server)
        }
        if let Some(last) = picks.last().cloned() {
            picks.retain(|pick| server(pick) == server(&last));
        }
        self.state.picked.set(picks);
        vec![]
    }

    /// The Discord server a place is in, by its id.
    fn pick_server(&self, place: &str) -> Option<String> {
        #[cfg(feature = "discord")]
        return self
            .discord_place(place)
            .map(|(server, _, _)| server.id.clone());
        #[cfg(not(feature = "discord"))]
        {
            let _ = place;
            None
        }
    }

    /// What everyone picked has in their own menus that acts on them all,
    /// in the order of the first one's, or of the first in voice; nothing
    /// for fewer than two.
    pub fn picked_choices(&self) -> Vec<MenuChoice> {
        if self.state.picked.len() < 2 {
            return vec![];
        }
        let each = self.each_ones();
        let Some((_, lead)) = each.iter().find(|(in_voice, _)| *in_voice).or(each.first()) else {
            return vec![];
        };
        let mut choices: Vec<MenuChoice> = lead
            .iter()
            .copied()
            .filter(|choice| TOGETHER.contains(choice))
            .filter(|choice| {
                ANY_OF.contains(choice)
                    || each.iter().all(|(in_voice, own)| {
                        own.contains(choice) || (!in_voice && IN_VOICE.contains(choice))
                    })
            })
            .filter(|choice| {
                *choice != MenuChoice::MoveTo || !self.picked_move_targets().is_empty()
            })
            .collect();
        // A friend request, or an unfriending, for those it suits, though
        // the first picked isn't among them: after Mention, as in each
        // one's own menu.
        for choice in ANY_OF {
            if !choices.contains(&choice) && each.iter().any(|(_, own)| own.contains(&choice)) {
                let at = choices
                    .iter()
                    .position(|choice| *choice == MenuChoice::Mention)
                    .map_or(0, |at| at + 1);
                choices.insert(at, choice);
            }
        }
        choices
    }

    /// Those picked whose own menus offer `choice`: whom a friend request
    /// or an unfriending of them all goes to.
    pub fn picked_with(&self, choice: MenuChoice) -> Vec<Picked> {
        self.state
            .picked
            .iter()
            .zip(self.each_ones())
            .filter(|(_, (_, own))| own.contains(&choice))
            .map(|(pick, _)| pick.clone())
            .collect()
    }

    /// Of everyone picked, in their order, whether they're in voice and what
    /// their own menu offers that a menu of several may: where they are now,
    /// or were picked if they're in no voice. Where each is and where
    /// they may go is worked out once for them all.
    fn each_ones(&self) -> Vec<(bool, Vec<MenuChoice>)> {
        let picked = &self.state.picked;
        let Some(first) = picked.first() else {
            return vec![];
        };
        let there = self.voices(&first.place);
        #[cfg(feature = "discord")]
        let mut ways = Ways::new(self, &first.place);
        picked
            .iter()
            .map(|pick| {
                let room = there.get(pick.user.as_str()).map(|(room, _)| *room);
                let in_voice = room.is_some();
                #[cfg(feature = "discord")]
                {
                    let place = room.unwrap_or(pick.place.as_str());
                    if self.is_member_place(place, &pick.user) {
                        let among = Some((&mut ways, in_voice));
                        return (
                            in_voice,
                            self.member_choices_among(place, &pick.user, among),
                        );
                    }
                    if in_voice {
                        return (in_voice, self.voice_person_choices(place, &pick.user));
                    }
                }
                (in_voice, self.state.person_choices(&pick.user))
            })
            .collect()
    }

    /// The voice channels everyone picked may be moved to, by room id and
    /// name: those in voice, but for who is there already.
    pub fn picked_move_targets(&self) -> Vec<(String, String)> {
        self.targets_of(&self.state.picked, |group, ways, at| {
            group.iter().all(|now| {
                ways.channels[at].room == now.place || ways.open(&now.place, &now.user, at)
            })
        })
    }

    /// Moves everyone picked to the voice channel `to`, each as their own
    /// menu's Move to would.
    pub fn move_picked(&self, to: &str) -> Vec<Action> {
        self.move_group(&self.state.picked, to).moves
    }

    /// Someone picked where they are now: where they were picked, or the
    /// voice channel of that server they went to since.
    pub fn picked_now(&self, pick: &Picked) -> Picked {
        self.in_voice(std::slice::from_ref(pick))
            .pop()
            .map_or_else(|| pick.clone(), |(now, _)| now)
    }

    /// Those of `group` who are in voice, where each is now, in their order.
    /// It goes through the server's voice channels once, however many they
    /// are.
    pub fn in_voice(&self, group: &[Picked]) -> Vec<(Picked, &chat::VoicePerson)> {
        let Some(first) = group.first() else {
            return vec![];
        };
        let there = self.voices(&first.place);
        group
            .iter()
            .filter_map(|pick| {
                let (room, person) = there.get(pick.user.as_str())?;
                let now = Picked {
                    place: (*room).to_owned(),
                    user: pick.user.clone(),
                };
                Some((now, *person))
            })
            .collect()
    }

    /// Everyone in voice in the server of `place`, by their id, with the
    /// voice channel they're in; of a channel in no server, those in it.
    pub(super) fn voices(&self, place: &str) -> HashMap<&str, (&str, &chat::VoicePerson)> {
        let server = discord::parse_room(place).map(|(server, _)| server);
        self.state
            .rooms
            .iter()
            .filter(|room| {
                room.voice
                    && (room.id == place
                        || (server.is_some()
                            && discord::parse_room(&room.id).map(|(server, _)| server) == server))
            })
            .flat_map(|room| {
                room.people
                    .iter()
                    .map(move |person| (person.id.as_str(), (room.id.as_str(), person)))
            })
            .collect()
    }

    /// The voice channels of their server where `suits` holds of those of
    /// `group` in voice, where each is now, and that not all of them are in
    /// already; by room id and name, in the channel list's order.
    fn targets_of(
        &self,
        group: &[Picked],
        suits: impl Fn(&[Picked], &mut Ways<'_>, usize) -> bool,
    ) -> Vec<(String, String)> {
        let Some(first) = group.first() else {
            return vec![];
        };
        let there: Vec<Picked> = self
            .in_voice(group)
            .into_iter()
            .map(|(now, _)| now)
            .collect();
        let mut ways = Ways::new(self, &first.place);
        let mut targets = Vec::new();
        for at in 0..ways.channels.len() {
            let away = there.iter().any(|now| now.place != ways.channels[at].room);
            if away && suits(&there, &mut ways, at) {
                targets.push(ways.channels[at].target());
            }
        }
        targets
    }

    /// The voice channels at least one of `group` may be moved to, by room
    /// id and name: where they may be dropped, dragged together.
    pub fn group_move_targets(&self, group: &[Picked]) -> Vec<(String, String)> {
        self.targets_of(group, |group, ways, at| {
            group.iter().any(|now| ways.open(&now.place, &now.user, at))
        })
    }

    /// Moves `group` to the voice channel `to`, from wherever each is now:
    /// those there already stay, unless others are being moved, who may be
    /// among them; those who left voice are passed over, and those who may
    /// not go are named.
    pub fn move_group(&self, group: &[Picked], to: &str) -> GroupMove {
        self.move_all(group.iter().map(|pick| (pick, to)))
    }

    /// Moves each of `group`, all of one server, to the voice channel beside
    /// them, as [`Self::move_group`] does to one for them all; one that's
    /// gone takes nobody.
    pub fn move_each(&self, group: &[(Picked, String)]) -> GroupMove {
        self.move_all(group.iter().map(|(pick, to)| (pick, to.as_str())))
    }

    fn move_all<'b>(&self, group: impl Iterator<Item = (&'b Picked, &'b str)>) -> GroupMove {
        let mut going = GroupMove {
            moves: Vec::new(),
            refused: Vec::new(),
        };
        let mut group = group.peekable();
        let Some(&(first, _)) = group.peek() else {
            return going;
        };
        let everyone = self.voices(&first.place);
        let mut ways = Ways::new(self, &first.place);
        for (pick, to) in group {
            let (Some(at), Some((room, person))) = (
                ways.channels.iter().position(|channel| channel.room == to),
                everyone.get(pick.user.as_str()),
            ) else {
                continue;
            };
            let now = Picked {
                place: (*room).to_owned(),
                user: pick.user.clone(),
            };
            let there = now.place == to;
            if there && (!self.moves_going() || !ways.moved_by_request(&now.user)) {
                continue;
            }
            if there || ways.open(&now.place, &now.user, at) {
                going.moves.push(ways.going(now, to));
            } else {
                going.refused.push(person.name.clone());
            }
        }
        going
    }

    /// Asks Discord to move those of `people` it's asked for, together, to
    /// the voice channel `to`; this account and the henchmen, who move by
    /// themselves, go by [`GroupMove::moves`].
    pub(super) fn move_people(&self, people: &[Picked], to: &str) -> Vec<Effect> {
        self.ask_moves(self.move_group(people, to))
    }

    /// As [`Self::move_people`], each to the voice channel beside them.
    pub(super) fn move_people_each(&self, people: &[(Picked, String)]) -> Vec<Effect> {
        self.ask_moves(self.move_each(people))
    }

    fn ask_moves(&self, going: GroupMove) -> Vec<Effect> {
        if !self.state.discord_online {
            return vec![];
        }
        going
            .moves
            .into_iter()
            .filter_map(|action| match action {
                Action::ChangeMember {
                    place,
                    user,
                    change,
                } => {
                    let (server, _) = discord::parse_room(&place)?;
                    Some(Effect::Backend(Command::Discord(DiscordCommand::Member {
                        server: discord::server_id(server),
                        user,
                        change,
                    })))
                }
                _ => None,
            })
            .collect()
    }

    /// The name a dialog gives someone picked.
    fn picked_name(&self, pick: &Picked) -> String {
        self.voice_person(&pick.place, &pick.user)
            .map(|person| person.name.clone())
            .or_else(|| self.state.person(&pick.user).map(|person| person.name))
            .unwrap_or_else(|| pick.user.clone())
    }

    /// Opens the dialog asking `ask` of everyone picked whom this account
    /// may ask it of: a timeout, a kick or a ban, as each one's own menu
    /// allows it, or an unfriending or a block. Its answer acts on them all.
    pub(super) fn ask_picked(&mut self, ask: PersonAsk) -> Vec<Effect> {
        let picked = self.state.picked.to_vec();
        let asked: Vec<Picked> = match ask {
            #[cfg(feature = "discord")]
            PersonAsk::Timeout | PersonAsk::Kick | PersonAsk::Ban => picked
                .into_iter()
                .filter(|pick| self.member_ask_allowed(&pick.place, &pick.user, ask))
                .collect(),
            PersonAsk::Unfriend => self.picked_with(MenuChoice::Unfriend),
            PersonAsk::Block => picked
                .into_iter()
                .filter(|pick| self.state.relation(&pick.user) != Relation::Me)
                .collect(),
            _ => return vec![],
        };
        let Some((first, rest)) = asked.split_first() else {
            return vec![];
        };
        let effects = match ask {
            PersonAsk::Unfriend | PersonAsk::Block => {
                self.ask_person(first.user.clone(), ask, "ContextMenu")
            }
            _ => self.ask_member(first.place.clone(), first.user.clone(), ask),
        };
        let names: Vec<String> = asked.iter().map(|pick| self.picked_name(pick)).collect();
        if let Some(dialog) = self
            .state
            .person_dialog
            .as_mut()
            .filter(|_| !rest.is_empty())
        {
            dialog.others = rest.iter().map(|pick| pick.user.clone()).collect();
            dialog.name = together(&names);
        }
        effects
    }
}

/// A voice channel people may be moved to, with what this account may do
/// there.
#[cfg_attr(
    not(feature = "discord"),
    allow(
        dead_code,
        reason = "only Discord has voice channels to move people to"
    )
)]
pub(super) struct Way {
    pub(super) room: String,
    pub(super) name: String,
    /// It may join it, and may move others there.
    connect: bool,
    movable: bool,
    #[cfg(feature = "discord")]
    channel: String,
}

impl Way {
    fn target(&self) -> (String, String) {
        (self.room.clone(), self.name.clone())
    }
}

/// Where people of a server may be moved, as [`Application::move_targets`]
/// says for one, worked out once for each channel, and for those who hold
/// the same roles: a crowd's worth takes a moment.
pub(super) struct Ways<'a> {
    core: &'a Application,
    me: String,
    pub(super) channels: Vec<Way>,
    /// The channels people may be moved from.
    from: HashMap<String, bool>,
    /// Whether those holding these roles may join a channel by themselves.
    #[cfg(feature = "discord")]
    joins: HashMap<(usize, Arc<[String]>), bool>,
}

impl<'a> Ways<'a> {
    pub(super) fn new(core: &'a Application, place: &str) -> Self {
        let ways = Self {
            core,
            me: String::new(),
            channels: Vec::new(),
            from: HashMap::new(),
            #[cfg(feature = "discord")]
            joins: HashMap::new(),
        };
        #[cfg(feature = "discord")]
        if let Some((server, _, me)) = core.discord_place(place) {
            let channels = server
                .voice_channels
                .iter()
                .map(|channel| {
                    let room = discord::room_id(&server.id, &channel.id);
                    Way {
                        connect: core.may(&room, Permission::Connect),
                        movable: core.may(&room, Permission::MoveMembers),
                        name: channel.name.clone(),
                        channel: channel.id.clone(),
                        room,
                    }
                })
                .collect();
            return Self {
                me: me.to_owned(),
                channels,
                ..ways
            };
        }
        let _ = place;
        ways
    }

    /// Whether `user` is a henchman summoned, who goes anywhere by itself.
    fn henchman(&self, user: &str) -> bool {
        let id = super::rooms::network_id(user);
        let henchmen = &self.core.state.henchmen;
        henchmen.on && henchmen.members.iter().any(|member| member.account == id)
    }

    /// Whether Discord is asked to move `user`, rather than they going.
    pub(super) fn moved_by_request(&self, user: &str) -> bool {
        user != self.me && !self.henchman(user)
    }

    /// Whether `user`, in the voice channel `from`, may go to any other.
    #[cfg(feature = "discord")]
    pub(super) fn any(&mut self, from: &str, user: &str) -> bool {
        (0..self.channels.len()).any(|at| self.open(from, user, at))
    }

    /// Whether `user`, in the voice channel `from`, may go to the channel
    /// `at` this place of the list.
    pub(super) fn open(&mut self, from: &str, user: &str, at: usize) -> bool {
        let Some(way) = self.channels.get(at) else {
            return false;
        };
        if way.room == from {
            return false;
        }
        if self.henchman(user) {
            return true;
        }
        if user == self.me {
            return way.connect;
        }
        if !way.movable {
            return false;
        }
        let connect = way.connect;
        let core = self.core;
        let movable = match self.from.get(from) {
            Some(movable) => *movable,
            None => {
                let movable = core.may(from, Permission::MoveMembers);
                self.from.insert(from.to_owned(), movable);
                movable
            }
        };
        movable && (connect || self.joins(from, user, at))
    }

    /// Whether `user` may join the channel `at` this place by themselves.
    #[cfg(feature = "discord")]
    fn joins(&mut self, from: &str, user: &str, at: usize) -> bool {
        use backcord_discord::ready::permission::CONNECT;
        let core = self.core;
        let Some((server, _, _)) = core.discord_place(from) else {
            return false;
        };
        let Some(channel) = server.channel(&self.channels[at].channel) else {
            return false;
        };
        let channel = channel.channel;
        let roles = core.member_roles(from, user);
        let may =
            |roles: &[String]| server.channel_permissions(channel, user, roles) & CONNECT != 0;
        // The owner, and someone the channel names, go by more than roles.
        let named = server
            .channel_overwrites(channel)
            .iter()
            .any(|overwrite| overwrite.member && overwrite.id == user);
        if named || server.owner_id.as_deref() == Some(user) {
            return may(&roles);
        }
        *self
            .joins
            .entry((at, roles))
            .or_insert_with_key(|(_, roles)| may(roles))
    }

    #[cfg(not(feature = "discord"))]
    fn joins(&mut self, _: &str, _: &str, _: usize) -> bool {
        false
    }

    /// What moving someone to `to` does, as [`Application::move_to`].
    fn going(&self, now: Picked, to: &str) -> Action {
        if self.henchman(&now.user) {
            return Action::Henchmen(super::HenchInput::Move {
                account: super::rooms::network_id(&now.user).to_owned(),
                room: to.to_owned(),
            });
        }
        if now.user == self.me {
            return Action::RequestJoinVoice(to.to_owned());
        }
        Action::ChangeMember {
            place: now.place,
            user: now.user,
            change: chat::MemberChange::Move(Some(to.to_owned())),
        }
    }
}

/// Several names in a dialog's words: up to three, then how many more.
pub(super) fn together(names: &[String]) -> String {
    match names {
        [first, second, third, rest @ ..] if !rest.is_empty() => {
            format!("{first}, {second}, {third} +{}", rest.len())
        }
        _ => names.join(", "),
    }
}

#[cfg(all(test, feature = "discord"))]
mod tests {
    use super::*;
    use crate::application::member_server as server;
    use crate::chat::DiscordCommand;

    const GENERAL: &str = "discord:10:11";
    const LOUNGE: &str = "discord:10:12";

    fn pick(app: &mut Application, place: &str, user: &str) {
        app.dispatch(Action::Pick {
            place: place.into(),
            user: user.into(),
        });
    }

    #[test]
    fn picking_toggles_and_another_server_starts_anew() {
        let mut app = server(&["30"]);
        pick(&mut app, GENERAL, "4");
        pick(&mut app, GENERAL, "7");
        assert_eq!(app.state.picked.len(), 2);
        pick(&mut app, GENERAL, "7");
        assert_eq!(app.state.picked.len(), 1, "a second click lets go");
        pick(&mut app, "!room:test", "@bob:test");
        assert_eq!(app.state.picked.len(), 1, "elsewhere starts anew");
        app.dispatch(Action::ClearPicks);
        assert!(app.state.picked.is_empty());
    }

    #[test]
    fn several_get_what_acts_on_each_and_nothing_about_one() {
        let mut app = server(&["30"]);
        // Dave and Gus: Gus is an administrator, so no timeout.
        pick(&mut app, GENERAL, "4");
        pick(&mut app, GENERAL, "6");
        let choices = app.picked_choices();
        assert!(
            choices.ends_with(&[MenuChoice::Kick, MenuChoice::Ban]),
            "{choices:?}"
        );
        assert!(!choices.contains(&MenuChoice::Timeout));
        assert!(!choices.contains(&MenuChoice::Profile));
        assert!(!choices.contains(&MenuChoice::Roles));
        assert!(!choices.contains(&MenuChoice::CopyId));
        // One alone has no menu of several.
        app.dispatch(Action::ClearPicks);
        pick(&mut app, GENERAL, "4");
        assert!(app.picked_choices().is_empty());
    }

    /// A friend request and an unfriending show when any of them suits,
    /// and go to those it suits alone.
    #[test]
    fn a_friend_request_of_several_goes_to_those_not_friends() {
        let mut app = server(&["30"]);
        for user in ["4", "6", "3"] {
            pick(&mut app, GENERAL, user);
        }
        let choices = app.picked_choices();
        for choice in ANY_OF {
            let suited: Vec<String> = app
                .state
                .picked
                .clone()
                .iter()
                .filter(|pick| {
                    app.member_choices(&pick.place, &pick.user)
                        .contains(&choice)
                })
                .map(|pick| pick.user.clone())
                .collect();
            assert_eq!(choices.contains(&choice), !suited.is_empty(), "{choice:?}");
            let sent: Vec<String> = app
                .picked_with(choice)
                .into_iter()
                .map(|pick| pick.user)
                .collect();
            assert_eq!(sent, suited);
        }
    }

    #[test]
    fn a_kick_of_several_sends_each_and_waits_for_every_answer() {
        let mut app = server(&["30"]);
        pick(&mut app, GENERAL, "4");
        pick(&mut app, GENERAL, "6");
        // Cara is above her: left out of the kick.
        pick(&mut app, GENERAL, "3");
        app.dispatch(Action::AskPicked(PersonAsk::Kick));
        let dialog = app.state.person_dialog.clone().expect("the dialog");
        assert_eq!(dialog.others, ["6"]);
        assert_eq!(dialog.name, "Dave, Gus");
        let effects = app.dispatch(Action::AnswerPerson("raid".into()));
        let kicked: Vec<&str> = effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::Member { user, .. })) => {
                    Some(user.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(kicked, ["4", "6"]);
        app.apply(Event::PersonSaved(Ok(())));
        assert!(
            app.state.person_dialog.is_some(),
            "one answer still to come"
        );
        app.apply(Event::PersonSaved(Ok(())));
        assert!(app.state.person_dialog.is_none());
        assert!(app.state.picked.is_empty(), "done, the picking ends");
    }

    /// Pressed again after one of several failed, the button acted again on
    /// those already done.
    #[test]
    fn trying_again_leaves_alone_those_already_done() {
        let mut app = server(&["30"]);
        pick(&mut app, GENERAL, "4");
        pick(&mut app, GENERAL, "6");
        app.dispatch(Action::AskPicked(PersonAsk::Kick));
        assert_eq!(app.dispatch(Action::AnswerPerson(String::new())).len(), 2);
        let saved = |user: &str, result| Event::MemberSaved {
            user: user.into(),
            result,
        };
        app.apply(saved("4", Ok(())));
        app.apply(saved("6", Err("no".into())));
        let again = app.dispatch(Action::AnswerPerson(String::new()));
        assert!(matches!(
            again.as_slice(),
            [Effect::Backend(Command::Discord(DiscordCommand::Member { user, .. }))] if user == "6"
        ));
        app.apply(saved("6", Ok(())));
        assert!(app.state.person_dialog.is_none());
    }

    #[test]
    fn several_in_a_call_move_together_where_all_may_go() {
        let mut app = server(&["30"]);
        pick(&mut app, LOUNGE, "4");
        pick(&mut app, LOUNGE, "1");
        assert_eq!(
            app.picked_move_targets()
                .into_iter()
                .map(|(_, name)| name)
                .collect::<Vec<_>>(),
            ["Den"]
        );
        assert_eq!(app.move_picked("discord:10:13").len(), 2);
        assert!(
            app.move_picked("discord:10:14").is_empty(),
            "Vault is closed"
        );
    }

    /// A box, or Pick everyone here, picks its people at once, each one
    /// time, all of one server.
    #[test]
    fn many_are_picked_at_once_each_one_time() {
        let mut app = server(&["30"]);
        let one = |place: &str, user: &str| Picked {
            place: place.into(),
            user: user.into(),
        };
        app.dispatch(Action::PickThese(vec![
            one("!room:test", "@bob:test"),
            one(LOUNGE, "4"),
            one(LOUNGE, "1"),
            one("discord:10:13", "4"),
        ]));
        let users: Vec<&str> = app.state.picked.iter().map(|pick| &*pick.user).collect();
        assert_eq!(users, ["4", "1"]);
        assert!(app.state.picked.has("1") && !app.state.picked.has("@bob:test"));
        pick(&mut app, LOUNGE, "1");
        assert!(!app.state.picked.has("1"), "a click lets go");
    }

    /// A crowd of 1,000 over the server's channels: where they may go is
    /// what each one's own menu says, and it takes a few milliseconds.
    #[test]
    fn a_crowd_goes_where_each_ones_menu_says() {
        const DEN: &str = "discord:10:13";
        const VAULT: &str = "discord:10:14";
        let mut app = server(&["30"]);
        for (at, listed) in app
            .state
            .rooms
            .iter_mut()
            .filter(|room| room.voice)
            .enumerate()
        {
            let listed = std::sync::Arc::make_mut(listed);
            listed.people.extend((0..400).map(|one| chat::VoicePerson {
                id: format!("{}", 100_000 + at * 1000 + one),
                name: format!("P{at}-{one}"),
                ..Default::default()
            }));
        }
        let everyone: Vec<Picked> = app
            .state
            .rooms
            .iter()
            .filter(|room| room.voice)
            .flat_map(|room| {
                room.people.iter().map(|person| Picked {
                    place: room.id.clone(),
                    user: person.id.clone(),
                })
            })
            .collect();
        assert!(everyone.len() >= 1200, "{}", everyone.len());
        // A few in full, against the way for one.
        for pick in everyone.iter().step_by(97).chain(&everyone[..3]) {
            let of_one = app.group_move_targets(std::slice::from_ref(pick));
            assert_eq!(
                of_one,
                app.move_targets(&pick.place, &pick.user),
                "{pick:?}"
            );
        }
        let began = std::time::Instant::now();
        app.dispatch(Action::PickThese(everyone.clone()));
        let targets = app.group_move_targets(&everyone);
        let going = app.move_group(&everyone, DEN);
        let took = began.elapsed();
        println!("1,200 picked, their targets and their moves: {took:?}");
        // Their menu's choices too, each one's as their own menu says.
        let began = std::time::Instant::now();
        let choices = app.picked_choices();
        let menu = began.elapsed();
        println!("the menu of 1,200: {menu:?}");
        assert!(menu < std::time::Duration::from_secs(2), "{menu:?}");
        assert!(choices.contains(&MenuChoice::MoveTo), "{choices:?}");
        for (pick, (_, own)) in everyone.iter().zip(app.each_ones()).step_by(97) {
            let menu = app.member_choices(&pick.place, &pick.user);
            for choice in TOGETHER {
                assert_eq!(own.contains(&choice), menu.contains(&choice), "{pick:?}");
            }
        }
        // Wide, as other tests and a build without optimisation slow it.
        assert!(took < std::time::Duration::from_secs(1), "{took:?}");
        assert_eq!(targets.len(), 2, "{targets:?}");
        let there = everyone.iter().filter(|pick| pick.place == DEN).count();
        assert_eq!(going.moves.len(), everyone.len() - there);
        assert!(going.refused.is_empty());
        // The Vault is closed to all, whatever channel they're in.
        assert!(app.move_group(&everyone, VAULT).moves.is_empty());
    }

    /// Someone in the voice channel `room`, as Discord said since.
    fn arrives(app: &mut Application, room: &str, user: &str, name: &str) {
        for listed in &mut app.state.rooms {
            let listed = std::sync::Arc::make_mut(listed);
            listed.people.retain(|person| person.id != user);
            if listed.id == room {
                listed.people.push(crate::chat::VoicePerson {
                    id: user.into(),
                    name: name.into(),
                    ..Default::default()
                });
            }
        }
    }

    /// Who `moves` moves, and from where.
    fn moved(moves: &[Action]) -> Vec<(&str, &str)> {
        moves
            .iter()
            .filter_map(|action| match action {
                Action::ChangeMember { place, user, .. } => Some((place.as_str(), user.as_str())),
                _ => None,
            })
            .collect()
    }

    /// Someone picked who left voice, or went to another channel, doesn't take
    /// Move to and Disconnect from the menu of them all: they're for those
    /// in voice, wherever each is now.
    #[test]
    fn who_left_or_went_elsewhere_takes_no_choice_from_the_rest() {
        const DEN: &str = "discord:10:13";
        let mut app = server(&["30"]);
        arrives(&mut app, LOUNGE, "3", "Cara");
        arrives(&mut app, LOUNGE, "7", "Hal");
        // Hal first: who left doesn't set the menu's order either.
        for user in ["7", "4", "3"] {
            pick(&mut app, LOUNGE, user);
        }
        let voice = |app: &Application| {
            let choices = app.picked_choices();
            [MenuChoice::MoveTo, MenuChoice::Disconnect].map(|choice| choices.contains(&choice))
        };
        let targets = |app: &Application| -> Vec<String> {
            let targets = app.picked_move_targets();
            targets.into_iter().map(|(room, _)| room).collect()
        };
        assert_eq!(voice(&app), [true, true]);
        assert_eq!(targets(&app), [DEN]);
        arrives(&mut app, "", "7", "Hal");
        assert_eq!(voice(&app), [true, true], "Hal left voice");
        assert_eq!(targets(&app), [DEN]);
        // Cara in Den, both channels take whoever isn't in them already.
        arrives(&mut app, DEN, "3", "Cara");
        assert_eq!(voice(&app), [true, true], "Cara went to Den");
        let mut both = targets(&app);
        both.sort();
        assert_eq!(both, [LOUNGE, DEN]);
        assert_eq!(moved(&app.move_picked(DEN)), [(LOUNGE, "4")]);
        for user in ["3", "4"] {
            arrives(&mut app, "", user, "Gone");
        }
        assert_eq!(voice(&app), [false, false], "nobody is in voice");
    }

    /// Picked in different channels, all go to one: who is there stays, who
    /// may not go is named, and who went elsewhere since is found there.
    #[test]
    fn a_group_goes_from_wherever_each_is_and_names_who_may_not() {
        const DEN: &str = "discord:10:13";
        const VAULT: &str = "discord:10:14";
        let mut app = server(&["30"]);
        arrives(&mut app, LOUNGE, "3", "Cara");
        arrives(&mut app, DEN, "7", "Hal");
        for (place, user) in [(LOUNGE, "4"), (LOUNGE, "3"), (DEN, "7")] {
            pick(&mut app, place, user);
        }
        let group = app.state.picked.clone();
        let mut targets: Vec<String> = app
            .group_move_targets(&group)
            .into_iter()
            .map(|(room, _)| room)
            .collect();
        targets.sort();
        assert_eq!(targets, [LOUNGE, DEN, VAULT], "where any may go");
        // Hal is in Den already.
        let going = app.move_group(&group, DEN);
        assert_eq!(moved(&going.moves), [(LOUNGE, "4"), (LOUNGE, "3")]);
        assert!(going.refused.is_empty(), "{:?}", going.refused);
        // Vault takes Cara alone.
        let going = app.move_group(&group, VAULT);
        assert_eq!(moved(&going.moves), [(LOUNGE, "3")]);
        assert_eq!(going.refused, ["Dave", "Hal"]);
        // Cara went to Den since she was picked.
        arrives(&mut app, DEN, "3", "Cara");
        let going = app.move_group(&group, LOUNGE);
        assert_eq!(moved(&going.moves), [(DEN, "3"), (DEN, "7")]);
        assert!(going.refused.is_empty(), "{:?}", going.refused);
        // Hal left voice: no channel is closed to them, they're in none.
        arrives(&mut app, "", "7", "Hal");
        let going = app.move_group(&group, VAULT);
        assert_eq!(moved(&going.moves), [(DEN, "3")]);
        assert_eq!(going.refused, ["Dave"]);
    }
}
