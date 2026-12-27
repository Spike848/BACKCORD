//! A server's Events dialog, and making a server.

use super::*;
use crate::chat::{
    EventsAnswer, EventsCommand, NewServerAnswer, NewServerCommand, TemplatePreview,
};

/// `discord_server` with two events: Bob's in the Lounge, and Alice's
/// somewhere else.
fn with_events() -> Application {
    use backcord_discord::ready;
    let mut app = discord_server();
    change_server(&mut app, |server| {
        server.put_events(
            [
                serde_json::json!({"id": "50", "name": "Quiz", "status": 1,
                    "scheduled_start_time": "2030-01-01T10:00:00+00:00", "entity_type": 2,
                    "channel_id": "15", "creator_id": "2", "user_count": 4}),
                serde_json::json!({"id": "51", "name": "Picnic", "status": 2,
                    "scheduled_start_time": "2030-01-02T10:00:00+00:00",
                    "scheduled_end_time": "2030-01-02T12:00:00+00:00", "entity_type": 3,
                    "entity_metadata": {"location": "Park"}, "creator_id": "1"}),
            ]
            .iter()
            .filter_map(ready::ScheduledEvent::parse)
            .collect(),
        );
    });
    app
}

#[track_caller]
fn events_command(effects: &[Effect]) -> &EventsCommand {
    match effects {
        [Effect::Backend(Command::Discord(DiscordCommand::Events(command)))] => command,
        _ => panic!("expected an events command"),
    }
}

#[test]
fn the_events_dialog_lists_a_servers_events_and_asks_for_their_counts() {
    let mut app = with_events();
    let effects = app.dispatch(Action::Events(EventsAction::Open("discord:10".into())));
    assert_eq!(
        events_command(&effects),
        &EventsCommand::Load { guild: "10".into() }
    );
    let events = app.server_events("discord:10");
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].room.as_deref(), Some("discord:10:15"));
    assert_eq!((events[1].kind, events[1].active), (EVENT_EXTERNAL, true));
    assert!(app.state.events_dialog.as_ref().unwrap().loading);
    app.apply(Event::Events(EventsAnswer::Loaded {
        guild: "10".into(),
        result: Ok(()),
    }));
    assert!(!app.state.events_dialog.as_ref().unwrap().loading);

    // Interested goes as a link's button does.
    let effects = app.dispatch(Action::Events(EventsAction::ToggleInterest("50".into())));
    match effects.as_slice() {
        [
            Effect::Backend(Command::Discord(DiscordCommand::SetEventInterest {
                preview,
                interested,
            })),
        ] => {
            assert!(*interested);
            assert_eq!(
                (preview.event.as_str(), preview.guild.as_str()),
                ("50", "10")
            );
        }
        _ => panic!("expected the interest command"),
    }
    assert!(
        app.dispatch(Action::Events(EventsAction::ToggleInterest("50".into())))
            .is_empty(),
        "one at a time"
    );
    app.apply(Event::EventInterestSet {
        event: "50".into(),
        interested: true,
        result: Ok(()),
    });
    assert_eq!(app.state.events_dialog.as_ref().unwrap().marking, None);

    // Who's interested.
    let effects = app.dispatch(Action::Events(EventsAction::Users("50".into())));
    assert!(
        matches!(events_command(&effects), EventsCommand::Users { event, .. } if event == "50")
    );
    app.apply(Event::Events(EventsAnswer::Users {
        event: "50".into(),
        result: Ok(vec![crate::chat::EventPerson {
            id: "2".into(),
            name: "Bob".into(),
            avatar: String::new(),
        }]),
    }));
    assert!(matches!(
        &app.state.events_dialog.as_ref().unwrap().page,
        EventsPage::Users { people: Some(people), .. } if people.len() == 1
    ));
}

#[test]
fn the_backend_stopping_ends_the_events_dialogs_waits() {
    let mut app = with_events();
    app.dispatch(Action::Events(EventsAction::Open("discord:10".into())));
    app.dispatch(Action::Events(EventsAction::ToggleInterest("50".into())));
    app.stopped();
    let dialog = app.state.events_dialog.as_ref().unwrap();
    assert!(!dialog.loading && !dialog.busy && dialog.marking.is_none());
    assert_eq!(dialog.error.as_deref(), Some(STOPPED));
}

#[test]
fn a_recurring_events_rsvp_picker_answers_for_its_series_or_one_occurrence() {
    use crate::chat::RsvpStep;
    let mut app = with_events();
    change_server(&mut app, |server| {
        let mut events = (*server.events).clone();
        events[0].repeat = backcord_discord::scheduled_event::Repeat::Weekly;
        server.put_events(events);
    });
    app.dispatch(Action::Events(EventsAction::Open("discord:10".into())));
    // Interested opens the picker, "I am interested in...".
    assert!(
        app.dispatch(Action::Events(EventsAction::ToggleInterest("50".into())))
            .is_empty()
    );
    let ask = app
        .state
        .events_dialog
        .as_ref()
        .unwrap()
        .rsvp
        .clone()
        .unwrap();
    assert!(ask.interested && ask.event == "50");
    let occurrence = app.server_events("discord:10")[0].occurrence_id();
    // Only this event.
    let effects = app.dispatch(Action::Events(EventsAction::Rsvp(Some(false))));
    assert_eq!(
        events_command(&effects),
        &EventsCommand::Rsvp {
            guild: "10".into(),
            event: "50".into(),
            steps: vec![RsvpStep::Occurrence {
                id: occurrence.clone(),
                answer: Some(true)
            }],
        }
    );
    let dialog = app.state.events_dialog.as_ref().unwrap();
    assert!(dialog.rsvp.is_none() && dialog.marking.as_deref() == Some("50"));
    app.apply(Event::Events(EventsAnswer::Rsvp {
        event: "50".into(),
        result: Ok(()),
    }));
    assert_eq!(app.state.events_dialog.as_ref().unwrap().marking, None);
    // Interested in the series, Mark as Not Interested for this one only.
    change_server(&mut app, |server| {
        let mut events = (*server.events).clone();
        events[0].mine = true;
        server.put_events(events);
    });
    app.dispatch(Action::Events(EventsAction::NotInterested("50".into())));
    assert!(
        !app.state
            .events_dialog
            .as_ref()
            .unwrap()
            .rsvp
            .as_ref()
            .unwrap()
            .interested
    );
    let effects = app.dispatch(Action::Events(EventsAction::Rsvp(Some(false))));
    assert!(matches!(
        events_command(&effects),
        EventsCommand::Rsvp { steps, .. }
            if steps == &[RsvpStep::Occurrence { id: occurrence.clone(), answer: Some(false) }]
    ));
    app.apply(Event::Events(EventsAnswer::Rsvp {
        event: "50".into(),
        result: Ok(()),
    }));
    // Not interested in all of them drops the series and the occurrence's answer.
    change_server(&mut app, |server| {
        let mut events = (*server.events).clone();
        events[0].occurrence = Some(false);
        server.put_events(events);
    });
    app.dispatch(Action::Events(EventsAction::NotInterested("50".into())));
    let effects = app.dispatch(Action::Events(EventsAction::Rsvp(Some(true))));
    assert!(matches!(
        events_command(&effects),
        EventsCommand::Rsvp { steps, .. }
            if steps == &[RsvpStep::Series(false), RsvpStep::Occurrence { id: occurrence, answer: None }]
    ));
    // Closing the picker sends nothing.
    app.apply(Event::Events(EventsAnswer::Rsvp {
        event: "50".into(),
        result: Ok(()),
    }));
    app.dispatch(Action::Events(EventsAction::ToggleInterest("50".into())));
    assert!(
        app.dispatch(Action::Events(EventsAction::Rsvp(None)))
            .is_empty()
    );
    assert!(app.state.events_dialog.as_ref().unwrap().rsvp.is_none());
}

/// `with_events`, where this account manages events and Quiz, in the
/// Lounge, is under way (`active`) or not.
fn hosting(active: bool) -> Application {
    use backcord_discord::ready::permission;
    let mut app = with_events();
    app.state.discord_user = Some("1".into());
    change_server(&mut app, |server| {
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
            "permissions": permission::MANAGE_EVENTS.to_string()}),
        );
        let mut events = (*server.events).clone();
        events[0].status = if active { 2 } else { 1 };
        server.put_events(events);
    });
    app
}

#[test]
fn a_host_is_told_their_event_is_coming_and_starts_it_from_there() {
    let mut app = hosting(false);
    let start = app.server_events("discord:10")[0].start;
    let prompt = |app: &Application, now| {
        app.event_prompt("discord:10", now)
            .map(|(event, due)| (event.id.clone(), due))
    };
    assert_eq!(prompt(&app, start - EVENT_UPCOMING - 60), None);
    assert_eq!(prompt(&app, start - 60), Some(("50".into(), false)));
    assert_eq!(prompt(&app, start + 60), Some(("50".into(), true)));
    let effects = app.dispatch(Action::Events(EventsAction::StartFromPrompt {
        server: "discord:10".into(),
        event: "50".into(),
    }));
    assert_eq!(
        events_command(&effects),
        &EventsCommand::Status {
            guild: "10".into(),
            event: "50".into(),
            status: 2,
            ask: app.event_asks,
        }
    );
    // Pressed again before it starts, it asks nothing more; refused, it says
    // why and can be pressed again.
    let press = |app: &mut Application| {
        app.dispatch(Action::Events(EventsAction::StartFromPrompt {
            server: "discord:10".into(),
            event: "50".into(),
        }))
    };
    assert!(press(&mut app).is_empty());
    app.apply(Event::Events(EventsAnswer::Changed {
        guild: "10".into(),
        event: Some("50".into()),
        ask: app.event_asks,
        result: Err("no".into()),
    }));
    assert_eq!(app.state.notice.as_deref(), Some("no"));
    assert_eq!(press(&mut app).len(), 1);
    app.dispatch(Action::Events(EventsAction::DismissPrompt("50".into())));
    assert_eq!(prompt(&app, start + 60), None);
    // Only this start's: the next of a recurring one asks again.
    app.state.event_prompts_dismissed = vec![("50".into(), start - 7 * 86_400)];
    assert_eq!(prompt(&app, start + 60), Some(("50".into(), true)));
    // Without Manage Events there's none.
    let app = with_events();
    assert_eq!(prompt(&app, start + 60), None);
}

#[test]
fn nothing_else_changes_while_an_event_is_being_changed() {
    let mut app = hosting(false);
    app.dispatch(Action::Events(EventsAction::Open("discord:10".into())));
    let start = || Action::Events(EventsAction::Start("50".into()));
    assert_eq!(app.dispatch(start()).len(), 1);
    assert!(app.dispatch(start()).is_empty(), "sent once");
    // The answer puts the list back: a form opened now would go with it.
    app.dispatch(Action::Events(EventsAction::Edit("50".into())));
    let page = |app: &Application| app.state.events_dialog.as_ref().unwrap().page.clone();
    assert_eq!(page(&app), EventsPage::List);
    app.apply(Event::Events(EventsAnswer::Changed {
        guild: "10".into(),
        event: Some("50".into()),
        ask: app.event_asks,
        result: Err("no".into()),
    }));
    let dialog = app.state.events_dialog.as_ref().unwrap();
    assert_eq!(dialog.error.as_deref(), Some("no"));
    assert_eq!(app.state.notice, None, "the dialog says it");
    app.dispatch(Action::Events(EventsAction::Edit("50".into())));
    assert!(matches!(page(&app), EventsPage::Form(_)));
}

#[test]
fn switching_calls_from_an_event_under_way_leaves_at_once() {
    let mut app = hosting(true);
    app.state.voice.phase = crate::voice::Phase::Connected;
    app.state.voice.room = Some("discord:10:15".into());
    let other = Arc::new(ChatRoom {
        id: "discord:10:16".into(),
        voice: true,
        ..(*app.state.rooms[0]).clone()
    });
    app.state.rooms.push(other);
    app.state.switch_voice = Some("discord:10:16".into());
    assert!(matches!(
        app.dispatch(Action::ConfirmVoiceSwitch).as_slice(),
        [
            Effect::Backend(Command::Voice(crate::voice::Command::Leave)),
            Effect::Backend(Command::Voice(crate::voice::Command::Join(room))),
        ] if room == "discord:10:16"
    ));
    assert!(app.state.end_event.is_none(), "nothing asked");
}

/// Call Sleep Timer, Leave when alone and Auto Disconnect leave without the
/// question, which nobody may be there to answer: the call used to go on
/// behind it. The event isn't ended.
#[test]
fn a_call_that_leaves_by_itself_asks_nothing_and_ends_no_event() {
    let in_event = || {
        let mut app = hosting(true);
        app.state.voice.phase = crate::voice::Phase::Connected;
        app.state.voice.room = Some("discord:10:15".into());
        app
    };
    let only_leaves = |effects: &[Effect]| {
        matches!(
            effects,
            [Effect::Backend(Command::Voice(
                crate::voice::Command::Leave
            ))]
        )
    };
    let mut app = in_event();
    assert!(only_leaves(&app.dispatch(Action::LeaveCallByItself)));
    assert!(app.state.end_event.is_none());
    // Asked already, by a leave by hand nobody answered.
    let mut app = in_event();
    app.dispatch(Action::Voice(crate::voice::Command::Leave));
    assert!(app.state.end_event.is_some());
    assert!(only_leaves(&app.dispatch(Action::LeaveCallByItself)));
    assert!(app.state.end_event.is_none());
    // Auto Disconnect.
    let mut app = in_event();
    let config = VoiceAutomations {
        leave_for: vec!["9".into()],
        ..Default::default()
    };
    app.run_voice_automations(&config, 0);
    let mut room = preview_room("discord:10:15", "Lounge", false, 3);
    room.voice = true;
    room.people = vec![crate::chat::VoicePerson {
        id: "9".into(),
        ..Default::default()
    }];
    app.state.rooms.push(Arc::new(room));
    let effects = app.run_voice_automations(&config, 1);
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Voice(crate::voice::Command::Leave))
    )));
    assert!(app.state.end_event.is_none());
}

#[test]
fn a_host_leaving_their_event_under_way_is_asked_whether_to_end_it() {
    let mut app = hosting(true);
    app.state.voice.phase = crate::voice::Phase::Connected;
    app.state.voice.room = Some("discord:10:15".into());
    assert!(
        app.dispatch(Action::Voice(crate::voice::Command::Leave))
            .is_empty()
    );
    assert_eq!(
        app.state.end_event,
        Some(EndEventAsk {
            server: "discord:10".into(),
            event: "50".into()
        })
    );
    // Staying keeps the call.
    assert!(
        app.dispatch(Action::Events(EventsAction::EndOnLeave(None)))
            .is_empty()
    );
    assert!(app.state.end_event.is_none());
    app.dispatch(Action::Voice(crate::voice::Command::Leave));
    let effects = app.dispatch(Action::Events(EventsAction::EndOnLeave(Some(true))));
    assert!(matches!(
        effects.as_slice(),
        [
            Effect::Backend(Command::Discord(DiscordCommand::Events(
                EventsCommand::Status { status: 3, .. }
            ))),
            Effect::Backend(Command::Voice(crate::voice::Command::Leave)),
        ]
    ));
    // "No, just disconnect" only leaves.
    app.dispatch(Action::Voice(crate::voice::Command::Leave));
    let effects = app.dispatch(Action::Events(EventsAction::EndOnLeave(Some(false))));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Voice(
            crate::voice::Command::Leave
        ))]
    ));
}

#[test]
fn an_event_this_account_awaits_tells_it_has_started() {
    let mut app = with_events();
    change_server(&mut app, |server| {
        let mut events = (*server.events).clone();
        events[0].mine = true;
        events[0].creator = Some("Bob".into());
        server.put_events(events);
    });
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    let server = Arc::make_mut(&mut snapshot.servers[0].server);
    let mut events = (*server.events).clone();
    events[0].status = 2;
    server.put_events(events);
    let alerts: Vec<_> = app
        .apply(discord_event(snapshot))
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Notify(alert) => Some(alert),
            _ => None,
        })
        .collect();
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].body, "\"Quiz\" with Bob. Join in!");
    assert!(alerts[0].title.starts_with("Your event is starting in "));
    assert!(alerts[0].event && alerts[0].room == "discord:10:15");
}

#[test]
fn events_are_made_and_changed_by_those_who_may() {
    use backcord_discord::ready::permission;
    let mut app = with_events();
    app.state.discord_user = Some("1".into());
    app.dispatch(Action::Events(EventsAction::Open("discord:10".into())));
    // Without Create Events, nothing can be made or changed.
    app.dispatch(Action::Events(EventsAction::New));
    assert_eq!(
        app.state.events_dialog.as_ref().unwrap().page,
        EventsPage::List
    );
    assert!(
        app.dispatch(Action::Events(EventsAction::Start("50".into())))
            .is_empty()
    );

    change_server(&mut app, |server| {
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
            "permissions": (permission::CREATE_EVENTS).to_string()}),
        );
    });
    // Her own event, but not Bob's.
    let mine = app.server_events("discord:10")[1].clone();
    let bobs = app.server_events("discord:10")[0].clone();
    assert!(app.may_manage_event("discord:10", &mine));
    assert!(!app.may_manage_event("discord:10", &bobs));
    // Ending one somewhere else asks first.
    assert!(
        app.dispatch(Action::Events(EventsAction::End("51".into())))
            .is_empty()
    );
    assert_eq!(
        app.state.events_dialog.as_ref().unwrap().page,
        EventsPage::End("51".into())
    );
    let effects = app.dispatch(Action::Events(EventsAction::ConfirmEnd));
    assert_eq!(
        events_command(&effects),
        &EventsCommand::Status {
            guild: "10".into(),
            event: "51".into(),
            status: 3,
            ask: app.event_asks,
        }
    );
    app.apply(Event::Events(EventsAnswer::Changed {
        guild: "10".into(),
        event: Some("51".into()),
        ask: app.event_asks,
        result: Ok(()),
    }));

    // A new one, somewhere else: it needs a location and an end.
    app.dispatch(Action::Events(EventsAction::New));
    let field =
        |app: &mut Application, field| app.dispatch(Action::Events(EventsAction::Field(field)));
    field(&mut app, EventField::Kind(EVENT_EXTERNAL));
    field(&mut app, EventField::Name("Games night".into()));
    assert!(app.dispatch(Action::Events(EventsAction::Save)).is_empty());
    assert_eq!(
        app.state.events_dialog.as_ref().unwrap().error.as_deref(),
        Some("Enter a location for the event.")
    );
    field(&mut app, EventField::Location("Ann's place".into()));
    assert!(app.dispatch(Action::Events(EventsAction::Save)).is_empty());
    field(&mut app, EventField::StartDate("2031-05-01".into()));
    field(&mut app, EventField::StartTime("20:00".into()));
    field(&mut app, EventField::EndDate("2031-05-01".into()));
    field(&mut app, EventField::EndTime("19:00".into()));
    assert!(app.dispatch(Action::Events(EventsAction::Save)).is_empty());
    assert_eq!(
        app.state.events_dialog.as_ref().unwrap().error.as_deref(),
        Some("The end time must be after the start time.")
    );
    field(&mut app, EventField::EndTime("23:00".into()));
    // Event Frequency's words go by the start's day, Thursday the 1st.
    let EventsPage::Form(form) = &app.state.events_dialog.as_ref().unwrap().page else {
        panic!("expected the form");
    };
    let words: Vec<String> = chat::EventRepeat::ALL
        .iter()
        .map(|&repeat| form.repeat_words(repeat))
        .collect();
    assert_eq!(
        words[1..5],
        [
            "Weekly on Thursday",
            "Every other Thursday",
            "Monthly on the first Thursday",
            "Annually on May 1"
        ]
    );
    field(&mut app, EventField::Repeat(chat::EventRepeat::Monthly));
    let effects = app.dispatch(Action::Events(EventsAction::Save));
    let EventsCommand::Save {
        guild,
        event,
        draft,
        ..
    } = events_command(&effects)
    else {
        panic!("expected a save");
    };
    assert_eq!((guild.as_str(), event.as_deref()), ("10", None));
    assert_eq!(draft.location.as_deref(), Some("Ann's place"));
    assert_eq!(draft.end.unwrap() - draft.start, 3 * 3600);
    assert_eq!(draft.channel, None);
    assert_eq!(draft.repeat, chat::EventRepeat::Monthly);
    app.apply(Event::Events(EventsAnswer::Changed {
        guild: "10".into(),
        event: None,
        ask: app.event_asks,
        result: Ok(()),
    }));
    assert_eq!(
        app.state.events_dialog.as_ref().unwrap().page,
        EventsPage::List
    );

    // Editing her own fills the form; deleting asks first. An answer to
    // what an earlier dialog asked leaves the form.
    app.dispatch(Action::Events(EventsAction::Back));
    app.dispatch(Action::Events(EventsAction::Edit("51".into())));
    app.apply(Event::Events(EventsAnswer::Changed {
        guild: "10".into(),
        event: None,
        ask: app.event_asks,
        result: Ok(()),
    }));
    assert!(matches!(
        &app.state.events_dialog.as_ref().unwrap().page,
        EventsPage::Form(form) if form.location == "Park" && form.editing.as_deref() == Some("51")
    ));
    app.dispatch(Action::Events(EventsAction::Back));
    app.dispatch(Action::Events(EventsAction::AskDelete("51".into())));
    let effects = app.dispatch(Action::Events(EventsAction::Delete));
    assert_eq!(
        events_command(&effects),
        &EventsCommand::Delete {
            guild: "10".into(),
            event: "51".into(),
            ask: app.event_asks,
        }
    );
}

#[test]
fn an_edit_keeps_the_repeat_rule_unless_it_or_the_start_changed() {
    let mut app = hosting(false);
    change_server(&mut app, |server| {
        let mut events = (*server.events).clone();
        events[0].repeat = backcord_discord::scheduled_event::Repeat::Daily;
        server.put_events(events);
    });
    app.dispatch(Action::Events(EventsAction::Open("discord:10".into())));
    // Saves event 50 with a change, answering "Edit all Events" with yes.
    let mut saved = |change: EventField| {
        app.dispatch(Action::Events(EventsAction::Edit("50".into())));
        app.dispatch(Action::Events(EventsAction::Field(change)));
        app.dispatch(Action::Events(EventsAction::Save));
        let effects = app.dispatch(Action::Events(EventsAction::Save));
        let EventsCommand::Save { draft, .. } = events_command(&effects) else {
            panic!("expected a save");
        };
        let keeps = draft.keep_repeat;
        app.apply(Event::Events(EventsAnswer::Changed {
            guild: "10".into(),
            event: Some("50".into()),
            ask: app.event_asks,
            result: Ok(()),
        }));
        keeps
    };
    assert!(saved(EventField::Name("Big quiz".into())));
    assert!(!saved(EventField::StartDate("2030-01-05".into())));
    assert!(!saved(EventField::Repeat(chat::EventRepeat::Weekly)));
}

#[test]
fn a_new_events_kind_lets_go_of_a_channel_of_the_other_kind() {
    let mut app = hosting(false);
    change_server(&mut app, |server| {
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
            "permissions": (backcord_discord::ready::permission::CREATE_EVENTS
                | backcord_discord::ready::permission::MANAGE_EVENTS).to_string()}),
        );
    });
    app.dispatch(Action::Events(EventsAction::Open("discord:10".into())));
    app.dispatch(Action::Events(EventsAction::New));
    let field =
        |app: &mut Application, field| app.dispatch(Action::Events(EventsAction::Field(field)));
    let room = |app: &Application| match &app.state.events_dialog.as_ref().unwrap().page {
        EventsPage::Form(form) => form.room.clone(),
        _ => panic!("expected the form"),
    };
    let lounge = "discord:10:14".to_owned();
    field(&mut app, EventField::Room(lounge.clone()));
    field(&mut app, EventField::Kind(EVENT_VOICE));
    field(&mut app, EventField::Kind(EVENT_EXTERNAL));
    assert_eq!(room(&app), Some(lounge), "a voice channel suits both");
    field(&mut app, EventField::Kind(EVENT_STAGE));
    assert_eq!(room(&app), None, "the Lounge is no stage");
}

#[test]
fn a_new_event_waits_for_a_change_on_its_way() {
    let mut app = hosting(false);
    change_server(&mut app, |server| {
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
            "permissions": (backcord_discord::ready::permission::CREATE_EVENTS
                | backcord_discord::ready::permission::MANAGE_EVENTS).to_string()}),
        );
    });
    app.dispatch(Action::Events(EventsAction::Open("discord:10".into())));
    let effects = app.dispatch(Action::Events(EventsAction::Start("50".into())));
    assert_eq!(effects.len(), 1);
    // The answer puts the list back: a form opened before it would go.
    let form = |app: &Application| {
        matches!(
            app.state.events_dialog.as_ref().unwrap().page,
            EventsPage::Form(_)
        )
    };
    app.dispatch(Action::Events(EventsAction::New));
    assert!(!form(&app));
    app.apply(Event::Events(EventsAnswer::Changed {
        guild: "10".into(),
        event: Some("50".into()),
        ask: app.event_asks,
        result: Ok(()),
    }));
    app.dispatch(Action::Events(EventsAction::New));
    assert!(form(&app));
}

#[test]
fn a_new_event_goes_through_location_info_and_review() {
    let mut app = hosting(false);
    app.dispatch(Action::Events(EventsAction::Open("discord:10".into())));
    change_server(&mut app, |server| {
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
            "permissions": (backcord_discord::ready::permission::CREATE_EVENTS
                | backcord_discord::ready::permission::MANAGE_EVENTS).to_string()}),
        );
    });
    app.dispatch(Action::Events(EventsAction::New));
    let step = |app: &Application| match &app.state.events_dialog.as_ref().unwrap().page {
        EventsPage::Form(form) => form.step,
        _ => panic!("expected the form"),
    };
    app.dispatch(Action::Events(EventsAction::Next));
    assert_eq!(step(&app), 0, "a channel first");
    assert_eq!(
        app.state.events_dialog.as_ref().unwrap().error.as_deref(),
        Some("Choose a channel for the event.")
    );
    app.dispatch(Action::Events(EventsAction::Field(EventField::Room(
        "discord:10:15".into(),
    ))));
    app.dispatch(Action::Events(EventsAction::Next));
    assert_eq!(step(&app), 1);
    app.dispatch(Action::Events(EventsAction::Next));
    assert_eq!(step(&app), 1, "a topic next");
    app.dispatch(Action::Events(EventsAction::Field(EventField::Name(
        "Quiz".into(),
    ))));
    app.dispatch(Action::Events(EventsAction::Next));
    assert_eq!(step(&app), 2);
    app.dispatch(Action::Events(EventsAction::Back));
    assert_eq!(step(&app), 1, "Back goes a step back");
}

#[test]
fn an_event_being_written_is_held_back_once_as_its_dialog_closes() {
    let mut app = hosting(false);
    let act = |app: &mut Application, action| {
        app.dispatch(Action::Events(action));
    };
    let form = |app: &Application| {
        let dialog = app.state.events_dialog.as_ref();
        dialog.is_some_and(|dialog| matches!(dialog.page, EventsPage::Form(_)))
    };
    let name = |name: &str| EventsAction::Field(EventField::Name(name.into()));
    act(&mut app, EventsAction::Open("discord:10".into()));
    act(&mut app, EventsAction::Edit("50".into()));
    assert!(form(&app));
    act(&mut app, EventsAction::Back);
    assert!(!form(&app), "nothing was written");

    act(&mut app, EventsAction::Edit("50".into()));
    act(&mut app, name("Quiz"));
    act(&mut app, EventsAction::Back);
    assert!(form(&app));
    assert_eq!(
        app.state.events_dialog.as_ref().unwrap().error.as_deref(),
        Some("What you wrote isn't sent yet. Try again to drop it.")
    );
    act(&mut app, name("Quiz night"));
    act(&mut app, EventsAction::Close);
    assert!(form(&app), "held again after another change");
    act(&mut app, EventsAction::Close);
    assert!(app.state.events_dialog.is_none());
}

#[test]
fn an_event_discord_refuses_comes_back_after_its_dialog_closed() {
    let mut app = hosting(false);
    let act = |app: &mut Application, action| app.dispatch(Action::Events(action));
    let open = |app: &mut Application| act(app, EventsAction::Open("discord:10".into()));
    let form = |app: &Application| match app.state.events_dialog.as_ref().map(|open| &open.page) {
        Some(EventsPage::Form(form)) => Some(form.name.clone()),
        _ => None,
    };
    let answer = |app: &mut Application, result| {
        app.apply(Event::Events(EventsAnswer::Changed {
            guild: "10".into(),
            event: Some("50".into()),
            ask: app.event_asks,
            result,
        }));
    };
    let send = |app: &mut Application| {
        open(app);
        act(app, EventsAction::Edit("50".into()));
        act(
            app,
            EventsAction::Field(EventField::Name("Quiz night".into())),
        );
        assert_eq!(act(app, EventsAction::Save).len(), 1);
    };
    // Closed as it went: refused, the next opening shows it again.
    send(&mut app);
    act(&mut app, EventsAction::Close);
    assert!(app.state.events_dialog.is_none());
    answer(&mut app, Err("No.".into()));
    assert!(app.state.events_dialog.is_none(), "nothing opens by itself");
    open(&mut app);
    assert_eq!(form(&app).as_deref(), Some("Quiz night"));
    let error = |app: &Application| app.state.events_dialog.as_ref().unwrap().error.clone();
    assert_eq!(error(&app).as_deref(), Some("No."));
    // Back at the list as the answer comes, it returns there.
    assert_eq!(act(&mut app, EventsAction::Save).len(), 1);
    act(&mut app, EventsAction::Close);
    open(&mut app);
    assert_eq!(form(&app), None);
    answer(&mut app, Err("Still no.".into()));
    assert_eq!(form(&app).as_deref(), Some("Quiz night"));
    // Still showing, it stays with the error, and nothing is kept twice.
    assert_eq!(act(&mut app, EventsAction::Save).len(), 1);
    answer(&mut app, Err("No again.".into()));
    assert_eq!(form(&app).as_deref(), Some("Quiz night"));
    assert!(app.state.event_sent.is_empty());
    // Taken, it goes.
    assert_eq!(act(&mut app, EventsAction::Save).len(), 1);
    act(&mut app, EventsAction::Close);
    answer(&mut app, Ok(()));
    assert!(app.state.event_sent.is_empty());
    open(&mut app);
    assert_eq!(form(&app), None);
}

#[test]
fn each_event_sent_waits_for_its_own_answer() {
    let mut app = hosting(false);
    let act = |app: &mut Application, action| app.dispatch(Action::Events(action));
    let form = |app: &Application| match app.state.events_dialog.as_ref().map(|open| &open.page) {
        Some(EventsPage::Form(form)) => Some(form.name.clone()),
        _ => None,
    };
    let error = |app: &Application| app.state.events_dialog.as_ref().unwrap().error.clone();
    let answer = |app: &mut Application, ask, result| {
        app.apply(Event::Events(EventsAnswer::Changed {
            guild: "10".into(),
            event: Some("50".into()),
            ask,
            result,
        }));
    };
    // Sends the event 50 with another name and closes; the request's number.
    let send = |app: &mut Application, name: &str| {
        act(app, EventsAction::Open("discord:10".into()));
        act(app, EventsAction::Edit("50".into()));
        act(app, EventsAction::Field(EventField::Name(name.into())));
        let effects = act(app, EventsAction::Save);
        let EventsCommand::Save { ask, .. } = events_command(&effects) else {
            panic!("expected a save");
        };
        let ask = *ask;
        act(app, EventsAction::Close);
        ask
    };
    // Both refused, both come back, each with its text and why.
    let first = send(&mut app, "First");
    let second = send(&mut app, "Second");
    assert_ne!(first, second);
    answer(&mut app, second, Err("Not the second.".into()));
    answer(&mut app, first, Err("Not the first.".into()));
    act(&mut app, EventsAction::Open("discord:10".into()));
    assert_eq!(form(&app).as_deref(), Some("First"));
    assert_eq!(error(&app).as_deref(), Some("Not the first."));
    // Dropped on purpose, the other shows.
    act(&mut app, EventsAction::Back);
    if form(&app).as_deref() == Some("First") {
        act(&mut app, EventsAction::Back);
    }
    assert_eq!(form(&app).as_deref(), Some("Second"));
    assert_eq!(error(&app).as_deref(), Some("Not the second."));
    act(&mut app, EventsAction::Close);
    act(&mut app, EventsAction::Close);
    assert!(app.state.events_dialog.is_none() && app.state.event_sent.is_empty());

    // Another request about the same event is refused: the edit still waits.
    let edit = send(&mut app, "Third");
    app.state.notice = None;
    let effects = app.dispatch(Action::Events(EventsAction::StartFromPrompt {
        server: "discord:10".into(),
        event: "50".into(),
    }));
    let EventsCommand::Status { ask: start, .. } = events_command(&effects) else {
        panic!("expected a start");
    };
    answer(&mut app, *start, Err("Not now.".into()));
    assert_eq!(app.state.notice.as_deref(), Some("Not now."));
    assert_eq!(app.state.event_starting, None);
    act(&mut app, EventsAction::Open("discord:10".into()));
    assert_eq!(form(&app), None, "the edit wasn't refused");
    // Nor does the edit's answer end what the dialog asks now.
    let effects = act(&mut app, EventsAction::Start("50".into()));
    let EventsCommand::Status { ask: start, .. } = events_command(&effects) else {
        panic!("expected a start");
    };
    answer(&mut app, edit, Err("Not the third.".into()));
    assert!(app.state.events_dialog.as_ref().unwrap().busy);
    assert_eq!(form(&app), None, "it waits for the other's answer");
    answer(&mut app, *start, Ok(()));
    assert_eq!(form(&app).as_deref(), Some("Third"));
    assert_eq!(error(&app).as_deref(), Some("Not the third."));
}

#[test]
fn one_event_of_a_series_is_changed_canceled_and_restored_and_the_series_asks() {
    let mut app = hosting(false);
    change_server(&mut app, |server| {
        let mut events = (*server.events).clone();
        events[0].repeat = backcord_discord::scheduled_event::Repeat::Weekly;
        events[0].end = Some("2030-01-01T11:00:00+00:00".into());
        server.put_events(events);
    });
    app.dispatch(Action::Events(EventsAction::Open("discord:10".into())));
    let start = app.server_events("discord:10")[0].start;
    let second = start + 7 * 86_400;

    // Cancel this Event asks, then skips that one alone.
    app.dispatch(Action::Events(EventsAction::Series("50".into())));
    app.dispatch(Action::Events(EventsAction::CancelOccurrence {
        event: "50".into(),
        original: second,
    }));
    let effects = app.dispatch(Action::Events(EventsAction::ConfirmCancel));
    assert_eq!(
        events_command(&effects),
        &EventsCommand::Occurrence {
            guild: "10".into(),
            event: "50".into(),
            original: second,
            change: Some(chat::OccurrenceChange {
                canceled: true,
                ..chat::OccurrenceChange::default()
            }),
            ask: app.event_asks,
        }
    );
    app.apply(Event::Events(EventsAnswer::Changed {
        guild: "10".into(),
        event: Some("50".into()),
        ask: app.event_asks,
        result: Ok(()),
    }));
    assert_eq!(
        app.state.events_dialog.as_ref().unwrap().page,
        EventsPage::Series("50".into())
    );

    // Restore puts a canceled one back.
    change_server(&mut app, |server| {
        server.put_exception(
            "50",
            backcord_discord::scheduled_event::Exception {
                id: chat::occurrence_id(second),
                canceled: true,
                ..Default::default()
            },
            false,
        );
    });
    let listed = crate::application::occurrences(&app.server_events("discord:10")[0], 3);
    assert!(listed[1].canceled && !listed[0].canceled);
    let effects = app.dispatch(Action::Events(EventsAction::Restore {
        event: "50".into(),
        original: second,
    }));
    assert!(matches!(
        events_command(&effects),
        EventsCommand::Occurrence { change: None, original, .. } if *original == second
    ));
    app.apply(Event::Events(EventsAnswer::Changed {
        guild: "10".into(),
        event: Some("50".into()),
        ask: app.event_asks,
        result: Ok(()),
    }));

    // Edit this Event changes only its times.
    app.dispatch(Action::Events(EventsAction::EditOccurrence {
        event: "50".into(),
        original: second,
    }));
    let (date, _) = local_date_time(second);
    app.dispatch(Action::Events(EventsAction::Field(EventField::StartTime(
        "23:30".into(),
    ))));
    app.dispatch(Action::Events(EventsAction::Field(EventField::EndDate(
        date,
    ))));
    app.dispatch(Action::Events(EventsAction::Field(EventField::EndTime(
        "23:45".into(),
    ))));
    let effects = app.dispatch(Action::Events(EventsAction::Save));
    let EventsCommand::Occurrence {
        original,
        change: Some(change),
        ..
    } = events_command(&effects)
    else {
        panic!("expected one occurrence's change");
    };
    assert_eq!(*original, second);
    assert!(!change.canceled && change.end.unwrap() - change.start.unwrap() == 15 * 60);
    app.apply(Event::Events(EventsAnswer::Changed {
        guild: "10".into(),
        event: Some("50".into()),
        ask: app.event_asks,
        result: Ok(()),
    }));

    // Edit all Events in this Series asks before it saves.
    app.dispatch(Action::Events(EventsAction::Edit("50".into())));
    assert!(app.dispatch(Action::Events(EventsAction::Save)).is_empty());
    assert!(matches!(
        &app.state.events_dialog.as_ref().unwrap().page,
        EventsPage::Form(form) if form.confirming
    ));
    let effects = app.dispatch(Action::Events(EventsAction::Save));
    assert!(matches!(
        events_command(&effects),
        EventsCommand::Save { event: Some(event), .. } if event == "50"
    ));
}

#[test]
fn an_event_goes_to_a_calendar_and_its_invite_links_to_it() {
    use backcord_discord::ready::permission;
    let mut app = hosting(false);
    change_server(&mut app, |server| {
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
            "permissions": (permission::MANAGE_EVENTS
                | permission::CREATE_INSTANT_INVITE
                | permission::VIEW_CHANNEL).to_string()}),
        );
    });
    app.dispatch(Action::Events(EventsAction::Open("discord:10".into())));
    let effects = app.dispatch(Action::Events(EventsAction::AddToCalendar(
        "50".into(),
        crate::application::CalendarSite::Google,
    )));
    assert!(matches!(
        effects.as_slice(),
        [Effect::OpenPage(page)] if page.starts_with("https://calendar.google.com/calendar/render?action=TEMPLATE&text=Quiz")
            && page.contains("&location=Discord%3A%20")
    ));
    let effects = app.dispatch(Action::Events(EventsAction::Invite("50".into())));
    assert!(app.state.events_dialog.is_none());
    // In the event's channel where this account may invite there, else
    // the server's, as an invite from its menu.
    let invite = app.state.invite.as_ref().expect("the invite dialog");
    let room = invite.room.clone();
    assert_eq!(invite.event.as_deref(), Some("50"));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::CreateInvite { room: asked, .. }))]
            if *asked == room
    ));
    app.apply(Event::InviteMade {
        room,
        ask: 1,
        result: Ok("abc".into()),
    });
    assert_eq!(
        app.state.invite.as_ref().unwrap().link.as_deref(),
        Some("https://discord.gg/abc?event=50")
    );
}

#[test]
fn a_template_looked_up_before_create_my_own_doesnt_take_over() {
    let mut app = discord_server();
    app.dispatch(Action::NewServer(NewServerAction::Open));
    app.dispatch(Action::NewServer(NewServerAction::Template(
        "hgM48av5Q69A".into(),
    )));
    app.dispatch(Action::NewServer(NewServerAction::CreateOwn));
    let dialog = app.state.new_server.as_ref().unwrap();
    assert!(dialog.looking_up.is_none());
    assert_eq!(dialog.step, NewServerStep::About);
}

#[test]
fn a_new_server_is_made_and_opens_once_it_lists() {
    let mut app = discord_server();
    app.dispatch(Action::NewServer(NewServerAction::Open));
    app.dispatch(Action::NewServer(NewServerAction::CreateOwn));
    app.dispatch(Action::NewServer(NewServerAction::About(false)));
    let dialog = app.state.new_server.as_ref().unwrap();
    assert_eq!(dialog.step, NewServerStep::Customize);
    app.dispatch(Action::NewServer(NewServerAction::Name("A".into())));
    assert!(
        app.dispatch(Action::NewServer(NewServerAction::Create))
            .is_empty(),
        "too short"
    );
    app.dispatch(Action::NewServer(NewServerAction::Name("Our place".into())));
    let effects = app.dispatch(Action::NewServer(NewServerAction::Create));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::NewServer(NewServerCommand::Create {
            name, template: None, ..
        })))] if name == "Our place"
    ));
    app.apply(Event::NewServer(NewServerAnswer::Created {
        result: Ok("77".into()),
    }));
    assert!(app.state.new_server.is_some(), "waits until it lists");
    let mut snapshot = backcord_discord::service::Snapshot::clone(app.discord.as_ref().unwrap());
    let made = backcord_discord::ready::server(&serde_json::json!({
        "id": "77", "owner_id": "1", "properties": {"name": "Our place"}, "channels": [],
    }))
    .unwrap();
    snapshot.servers.push(marked(made, &[]));
    app.apply(discord_event(snapshot));
    assert!(app.state.new_server.is_none());
    assert_eq!(
        app.state.navigation,
        Navigation::Server("discord:77".into())
    );
}

#[test]
fn a_template_link_previews_the_template_before_making_a_server() {
    let mut app = discord_server();
    let effects = app.dispatch(Action::OpenTemplateLink("hgM48av5Q69A".into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::NewServer(NewServerCommand::Template { code })))]
            if code == "hgM48av5Q69A"
    ));
    app.apply(Event::NewServer(NewServerAnswer::Template {
        code: "hgM48av5Q69A".into(),
        result: Ok(TemplatePreview {
            code: "hgM48av5Q69A".into(),
            name: "Friends & Family".into(),
            ..TemplatePreview::default()
        }),
    }));
    assert_eq!(
        app.state.new_server.as_ref().unwrap().step,
        NewServerStep::Template
    );
    app.dispatch(Action::NewServer(NewServerAction::Create));
    app.dispatch(Action::NewServer(NewServerAction::Name("Family".into())));
    let effects = app.dispatch(Action::NewServer(NewServerAction::Create));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::NewServer(NewServerCommand::Create {
            template: Some(code), ..
        })))] if code == "hgM48av5Q69A"
    ));
    // A code that can't be one says so.
    app.dispatch(Action::NewServer(NewServerAction::Close));
    app.dispatch(Action::NewServer(NewServerAction::Open));
    assert!(
        app.dispatch(Action::NewServer(NewServerAction::Template(
            "not a code".into()
        )))
        .is_empty()
    );
    assert!(app.state.new_server.as_ref().unwrap().error.is_some());
}
