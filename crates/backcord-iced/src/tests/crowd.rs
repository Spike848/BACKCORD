//! Move People's dialog and the time to bring people back (`crowd.rs`).

use std::sync::Arc;

use backcord_core::{
    application::{Action, Navigation, Picked},
    backcord_discord::cache::SavedSeats,
    chat::{
        Command, DiscordCommand, Event as CoreEvent, MemberChange, PacedKind, PacedStep,
        VoicePerson,
    },
};

use super::shows;
use crate::{
    app::{App, Message},
    crowd::{self, Event, Whom},
    settings::channel_extras_page::ChannelExtras,
};

const LOUNGE: &str = "discord:10:12";
const DEN: &str = "discord:10:13";

/// The server "Test" as Alice, who may move members, sees it: Dave of the
/// Crew, Cara and `more` others in the Lounge with this account.
fn in_voice(more: usize) -> (App, tempfile::TempDir) {
    crate::tests::install_fonts();
    let (mut app, folder) = super::preview();
    app.client.app = backcord_core::application::member_server(&["30"]);
    app.client.app.state.preview = true;
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    super::change(&mut app, |state| {
        state.discord_online = true;
        let lounge = state
            .rooms
            .iter_mut()
            .find(|room| room.id == LOUNGE)
            .expect("the Lounge");
        let others = (0..more).map(|one| (format!("{}", 5000 + one), format!("Person {one}")));
        let people = std::iter::once(("3".to_owned(), "Cara".to_owned())).chain(others);
        Arc::make_mut(lounge)
            .people
            .extend(people.map(|(id, name)| VoicePerson {
                id,
                name,
                ..Default::default()
            }));
    });
    app.shell.frame.height = 1800.0;
    crate::window_bar::fit_window(&mut app);
    app.client.sent.clear();
    (app, folder)
}

fn tell(app: &mut App, event: Event) {
    let _ = app.update(Message::Crowd(event));
}

/// Whom Discord was asked to move, and where.
fn moved(app: &App) -> Vec<(String, String)> {
    let mut moved = Vec::new();
    for command in &app.client.sent {
        let Command::Discord(DiscordCommand::Paced { steps, .. }) = command else {
            continue;
        };
        for step in steps {
            if let PacedStep::Member {
                user,
                change: MemberChange::Move(Some(to)),
                ..
            } = step
            {
                moved.push((user.clone(), to.clone()));
            }
        }
    }
    moved
}

fn one(user: &str, to: &str) -> (String, String) {
    (user.to_owned(), to.to_owned())
}

#[test]
fn those_of_a_role_go_to_one_channel_once_move_is_pressed() {
    let (mut app, _folder) = in_voice(0);
    let _ = crowd::open(&mut app, LOUNGE);
    assert!(shows(&app, "Move people"));
    assert!(shows(&app, "Nobody yet."));
    tell(&mut app, Event::Whom(Whom::Everywhere));
    tell(&mut app, Event::Role("20".into()));
    tell(&mut app, Event::To(DEN.into()));
    assert!(shows(&app, "→ Den"));
    assert!(shows(&app, "Move 1 person"));
    assert!(moved(&app).is_empty(), "nobody goes before Move");
    // Left where they are, then not.
    tell(&mut app, Event::Hold("4".into()));
    assert!(shows(&app, "Stays"));
    tell(&mut app, Event::Move);
    assert!(moved(&app).is_empty(), "nobody is left to go");
    tell(&mut app, Event::Hold("4".into()));
    tell(&mut app, Event::Move);
    assert_eq!(moved(&app), [one("4", DEN)]);
    assert!(app.crowd.shown.is_none());
    assert_eq!(app.client.state().bring_backs().count(), 0, "not asked for");
}

#[test]
fn teams_by_chance_leave_out_this_account_and_those_held() {
    // Dave, Cara and four others: held, Cara leaves five for two teams.
    let (mut app, _folder) = in_voice(4);
    let _ = crowd::open(&mut app, LOUNGE);
    tell(&mut app, Event::Tab(1));
    tell(&mut app, Event::Hold("3".into()));
    assert!(shows(&app, "Team 2"));
    assert!(!shows(&app, "Team 3"));
    tell(&mut app, Event::Shuffle);
    tell(&mut app, Event::Move);
    // The first team's channel is the Lounge, where they are already.
    let moved = moved(&app);
    assert_eq!(moved.len(), 2, "{moved:?}");
    assert!(
        moved
            .iter()
            .all(|(user, to)| to == DEN && user != "3" && user != "1")
    );
}

#[test]
fn saved_places_say_who_is_missing_and_put_the_rest_back() {
    let (mut app, _folder) = in_voice(0);
    let _ = crowd::open(&mut app, LOUNGE);
    tell(&mut app, Event::Tab(2));
    let seat = |user: &str, channel: &str| (user.to_owned(), channel.to_owned());
    let saved = |server: &str, name: &str| SavedSeats {
        server: server.into(),
        name: name.into(),
        at: 1_700_000_000_000,
        seats: vec![seat("4", "13"), seat("3", "98"), seat("55", "13")],
        steps: None,
    };
    let kept = vec![saved("10", "Raid"), saved("20", "Elsewhere")];
    tell(&mut app, Event::Read(Some(kept)));
    assert!(shows(&app, "Raid"));
    assert!(!shows(&app, "Elsewhere"), "another server's");
    tell(&mut app, Event::Choose("Raid".into()));
    assert!(shows(&app, "Not in voice now: 1."));
    assert!(shows(&app, "Voice channels that are gone: 1."));
    // A name taken isn't written over.
    tell(&mut app, Event::Name(" Raid ".into()));
    tell(&mut app, Event::Save);
    assert!(shows(
        &app,
        "There are places saved with that name already."
    ));
    tell(&mut app, Event::Move);
    assert_eq!(moved(&app), [one("4", DEN)]);
}

#[test]
fn a_banner_counts_until_they_are_brought_back_and_cancel_ends_it() {
    let (mut app, _folder) = in_voice(0);
    let send = |app: &mut App| {
        let _ = crowd::open(app, LOUNGE);
        tell(app, Event::Role("20".into()));
        tell(app, Event::Back(true));
        tell(app, Event::Move);
    };
    send(&mut app);
    assert!(shows(&app, "Back to Lounge in 10 min"));
    assert!(crowd::subscription(&app).is_some());
    tell(&mut app, Event::BackLater(LOUNGE.into()));
    assert!(shows(&app, "Back to Lounge in 15 min"));
    // Closing BACKCORD says it ends with it, once.
    assert!(crowd::holds_close(&mut app));
    assert!(!crowd::holds_close(&mut app));
    tell(&mut app, Event::BackCancel(LOUNGE.into()));
    assert_eq!(app.client.state().bring_backs().count(), 0);
    assert!(
        crowd::subscription(&app).is_none(),
        "nothing runs without one"
    );
    assert!(!crowd::holds_close(&mut app));
    // Another account's window has none of it.
    send(&mut app);
    assert_eq!(app.client.state().bring_backs().count(), 1);
    app.account_left();
    assert_eq!(app.client.state().bring_backs().count(), 0);
}

/// The last job ended, with these moved, each to where it was asked.
fn ended(app: &mut App, went: &[(&str, &str)]) {
    app.client.apply(CoreEvent::ChangesMade {
        went: went
            .iter()
            .map(|(user, to)| PacedStep::Member {
                server: "discord:10".into(),
                user: (*user).into(),
                change: MemberChange::Move(Some((*to).into())),
            })
            .collect(),
        failed: Vec::new(),
    });
    app.client.apply(CoreEvent::PacedDone {
        kind: PacedKind::Move,
        done: went.len(),
        total: went.len(),
        failures: Vec::new(),
        stopped: false,
        jobs: 1,
    });
}

/// Everyone in the channels used comes back, but not strangers in one that
/// nobody was sent to, though someone absent had their place there.
#[test]
fn nobody_comes_back_from_a_channel_nobody_was_sent_to() {
    const VAULT: &str = "discord:10:14";
    let (mut app, _folder) = in_voice(0);
    let sits = |app: &mut App, to: &str, id: &str| {
        super::change(app, |state| {
            for room in &mut state.rooms {
                let room = Arc::make_mut(room);
                room.people.retain(|person| person.id != id);
                if room.id == to {
                    room.people.push(VoicePerson {
                        id: id.into(),
                        name: id.into(),
                        ..Default::default()
                    });
                }
            }
        });
    };
    let _ = crowd::open(&mut app, LOUNGE);
    tell(&mut app, Event::Tab(2));
    let seat = |user: &str, channel: &str| (user.to_owned(), channel.to_owned());
    let raid = SavedSeats {
        server: "10".into(),
        name: "Raid".into(),
        at: 1_700_000_000_000,
        seats: vec![seat("4", "13"), seat("55", "14")],
        steps: None,
    };
    tell(&mut app, Event::Read(Some(vec![raid])));
    tell(&mut app, Event::Choose("Raid".into()));
    tell(&mut app, Event::Back(true));
    tell(&mut app, Event::BackAll(true));
    tell(&mut app, Event::Move);
    ended(&mut app, &[("4", DEN)]);
    sits(&mut app, DEN, "4");
    sits(&mut app, DEN, "5000");
    sits(&mut app, VAULT, "5001");
    app.client.sent.clear();
    tell(&mut app, Event::BackNow(LOUNGE.into()));
    assert_eq!(moved(&app), [one("4", LOUNGE), one("5000", LOUNGE)]);
    assert_eq!(app.client.state().bring_backs().count(), 0);
}

#[test]
fn a_time_set_goes_when_discord_moved_nobody() {
    let (mut app, _folder) = in_voice(0);
    let _ = crowd::open(&mut app, LOUNGE);
    tell(&mut app, Event::Role("20".into()));
    tell(&mut app, Event::Back(true));
    tell(&mut app, Event::Move);
    assert_eq!(app.client.state().bring_backs().count(), 1);
    ended(&mut app, &[]);
    assert_eq!(app.client.state().bring_backs().count(), 0);
}

#[test]
fn several_picked_are_whom_it_is_about() {
    let (mut app, _folder) = in_voice(3);
    for user in ["4", "3"] {
        app.client.dispatch(Action::Pick {
            place: LOUNGE.into(),
            user: user.into(),
        });
    }
    let _ = app.sync();
    let _ = crowd::open(&mut app, LOUNGE);
    assert!(shows(&app, "2 people picked"));
    // @everyone's, of those two.
    tell(&mut app, Event::Role("10".into()));
    tell(&mut app, Event::To(DEN.into()));
    tell(&mut app, Event::Move);
    let mut went = moved(&app);
    went.sort();
    assert_eq!(went, [one("3", DEN), one("4", DEN)]);
    assert!(app.client.state().picked.is_empty(), "the picking ends");
    let left = Picked {
        place: LOUNGE.into(),
        user: "5000".into(),
    };
    assert_eq!(app.client.app.picked_now(&left), left, "the rest stay");
}

/// `user` in the voice channel `to`, and nowhere else.
fn sits(app: &mut App, to: &str, user: &str) {
    super::change(app, |state| {
        for room in &mut state.rooms {
            let room = Arc::make_mut(room);
            room.people.retain(|person| person.id != user);
            if room.id == to {
                room.people.push(VoicePerson {
                    id: user.into(),
                    name: user.into(),
                    ..Default::default()
                });
            }
        }
    });
}

fn preview_moves(app: &mut App, on: bool) {
    let key = ChannelExtras::MovePreview.key().to_owned();
    app.layout.prefs.mq8b_on.insert(key, on);
}

fn picked(user: &str) -> Picked {
    Picked {
        place: LOUNGE.into(),
        user: user.into(),
    }
}

/// Off, a group goes at once, as before; on, it's shown who would go where,
/// and nobody does before Move, nor after Cancel. One alone always goes.
#[test]
fn a_group_is_asked_about_only_with_preview_group_moves_on() {
    let group = [picked("3"), picked("4")];
    let (mut app, _folder) = in_voice(0);
    let _ = crate::picks::move_people(&mut app, &group, DEN);
    assert!(app.crowd.shown.is_none());
    assert_eq!(moved(&app), [one("3", DEN), one("4", DEN)]);

    let (mut app, _folder) = in_voice(0);
    preview_moves(&mut app, true);
    app.client.dispatch(Action::PickThese(group.to_vec()));
    let _ = crate::picks::move_people(&mut app, &group, DEN);
    assert!(shows(&app, "Who goes where"));
    assert!(shows(&app, "Move 2 people"));
    assert!(!shows(&app, "By role"), "nothing else to choose");
    assert!(!shows(&app, "Bring them back later"));
    tell(&mut app, Event::Close);
    assert!(moved(&app).is_empty(), "nobody goes");
    assert_eq!(app.client.state().picked.len(), 2, "still picked");

    let _ = crate::picks::move_people(&mut app, &group, DEN);
    tell(&mut app, Event::Hold("3".into()));
    tell(&mut app, Event::Move);
    assert_eq!(moved(&app), [one("4", DEN)]);
    assert!(app.crowd.shown.is_none());
    assert!(app.client.state().picked.is_empty(), "the picking ends");

    ended(&mut app, &[("4", DEN)]);
    app.client.sent.clear();
    let _ = crate::picks::move_people(&mut app, &group[..1], DEN);
    assert!(app.crowd.shown.is_none(), "one alone isn't asked about");
    assert_eq!(moved(&app), [one("3", DEN)]);
}

/// However many they are, all of them go, though the list names a hundred.
#[test]
fn a_large_group_asked_about_goes_whole() {
    let (mut app, _folder) = in_voice(400);
    preview_moves(&mut app, true);
    let group: Vec<Picked> = (0..400)
        .map(|one| picked(&(5000 + one).to_string()))
        .collect();
    let _ = crate::picks::move_people(&mut app, &group, DEN);
    assert!(shows(&app, "And 300 more."));
    tell(&mut app, Event::Move);
    assert_eq!(moved(&app).len(), 400);
}

/// Bring back now shows who would come back, and the time set stays until
/// they do.
#[test]
fn bringing_back_is_asked_about_too() {
    let (mut app, _folder) = in_voice(0);
    let _ = crowd::open(&mut app, LOUNGE);
    // @everyone's: Dave and Cara.
    tell(&mut app, Event::Role("10".into()));
    tell(&mut app, Event::To(DEN.into()));
    tell(&mut app, Event::Back(true));
    tell(&mut app, Event::Move);
    ended(&mut app, &[("3", DEN), ("4", DEN)]);
    sits(&mut app, DEN, "3");
    sits(&mut app, DEN, "4");
    app.client.sent.clear();
    preview_moves(&mut app, true);
    tell(&mut app, Event::BackNow(LOUNGE.into()));
    assert!(moved(&app).is_empty());
    assert!(shows(&app, "Move 2 people"));
    tell(&mut app, Event::Close);
    assert_eq!(app.client.state().bring_backs().count(), 1);
    tell(&mut app, Event::BackNow(LOUNGE.into()));
    tell(&mut app, Event::Move);
    let mut went = moved(&app);
    went.sort();
    assert_eq!(went, [one("3", LOUNGE), one("4", LOUNGE)]);
    assert_eq!(app.client.state().bring_backs().count(), 0);
}

/// A plan's places load one after another, each shown first; closed between
/// two of them, it opens again at the next.
#[test]
fn a_plan_loads_its_places_one_after_another() {
    const VAULT: &str = "discord:10:14";
    let place = |name: &str, user: &str, channel: &str| SavedSeats {
        server: "10".into(),
        name: name.into(),
        at: 1_700_000_000_000,
        seats: vec![(user.into(), channel.into())],
        steps: None,
    };
    let kept = vec![
        place("Warm-up", "4", "13"),
        // The Vault is closed to Dave, but Cara, a Lead, may join it.
        place("Final", "3", "14"),
        SavedSeats {
            seats: Vec::new(),
            steps: Some(vec!["Warm-up".into(), "Final".into()]),
            ..place("Event night", "", "")
        },
    ];
    let (mut app, _folder) = in_voice(0);
    let _ = crowd::open(&mut app, LOUNGE);
    tell(&mut app, Event::Tab(2));
    tell(&mut app, Event::Read(Some(kept.clone())));
    assert!(!shows(&app, "Event night"), "a plan isn't places");
    tell(&mut app, Event::Tab(3));
    assert!(shows(&app, "Event night"));
    assert!(!shows(&app, "Warm-up"), "nor places a plan");
    tell(&mut app, Event::Choose("Event night".into()));
    assert!(shows(&app, "1. Warm-up"));
    assert!(shows(&app, "→ Den"));
    tell(&mut app, Event::Move);
    assert_eq!(moved(&app), [one("4", DEN)]);
    ended(&mut app, &[("4", DEN)]);
    sits(&mut app, DEN, "4");
    // The next is ready, and goes only once Move is pressed again.
    assert!(shows(&app, "→ Vault"));
    tell(&mut app, Event::Close);
    app.client.sent.clear();
    let _ = crowd::open(&mut app, LOUNGE);
    tell(&mut app, Event::Read(Some(kept)));
    assert!(shows(&app, "→ Vault"), "where it was");
    tell(&mut app, Event::Move);
    assert_eq!(moved(&app), [one("3", VAULT)]);
    assert!(shows(&app, "That was the plan's last step."));
    // Over, the dialog opens as it always did.
    tell(&mut app, Event::Close);
    let _ = crowd::open(&mut app, LOUNGE);
    assert!(shows(&app, "Choose one or more roles"));
}

#[test]
fn only_who_may_move_members_is_offered_it() {
    let (mut app, _folder) = in_voice(0);
    assert!(crate::picks::crowd_row(&app.client.app, LOUNGE).is_some());
    app.client.app = backcord_core::application::member_server(&[]);
    assert!(crate::picks::crowd_row(&app.client.app, LOUNGE).is_none());
    let _ = crowd::open(&mut app, LOUNGE);
    assert!(app.crowd.shown.is_none());
}

#[test]
fn escape_closes_an_open_list_then_the_dialog() {
    let (mut app, _folder) = in_voice(0);
    let _ = crowd::open(&mut app, LOUNGE);
    tell(&mut app, Event::List(crowd::List::Roles));
    let _ = crowd::escape(&mut app);
    assert!(app.crowd.shown.is_some());
    let _ = crowd::escape(&mut app);
    assert!(app.crowd.shown.is_none());
}
