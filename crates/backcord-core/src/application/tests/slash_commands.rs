//! Writing and sending an app's command.

use super::*;

/// A Discord server channel open, "discord:10:21", with Bob to mention.
pub(super) fn in_discord_channel() -> (Application, String) {
    use backcord_discord::{
        ready::{Channel, Server},
        service::{Snapshot, Status},
    };
    let mut app = connected();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        servers: vec![MarkedServer::from(Server {
            id: "10".into(),
            name: "Test".into(),
            // Alice's, so she may use every command.
            owner_id: Some("1".into()),
            text_channels: vec![Channel {
                id: "21".into(),
                name: "general".into(),
                ..Default::default()
            }],
            ..Default::default()
        })],
        ..Default::default()
    }));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom("discord:10:21".into()));
    let room = "discord:10:21".to_owned();
    app.apply(Event::Timeline {
        room: room.clone(),
        messages: timeline(vec![]),
    });
    app.apply(Event::Members {
        room: room.clone(),
        readers: None,
        members: Ok(vec![member("2", "Bob")]),
    });
    (app, room)
}

/// A command index in Discord's shape: Status Bot's commands, and a
/// user-installed app's that only DMs take.
fn command_index() -> Arc<crate::chat::CommandIndex> {
    let index = serde_json::json!({
        "version": "1",
        "applications": [
            {"id": "500", "name": "Status Bot", "description": "", "icon": "abc", "flags": "0"},
            {"id": "600", "name": "Notes", "description": "", "icon": null, "flags": "0"}
        ],
        "application_commands": [
            {"id": "501", "application_id": "500", "version": "1", "type": 1,
             "name": "ping", "description": "Pong", "default_member_permissions": null},
            {"id": "502", "application_id": "500", "version": "1", "type": 1,
             "name": "echo", "description": "Says it back", "default_member_permissions": null,
             "options": [
                {"type": 3, "name": "text", "description": "What to say", "required": true},
                {"type": 4, "name": "times", "description": "How often", "min_value": 1, "max_value": 5}
             ]},
            {"id": "503", "application_id": "500", "version": "1", "type": 1,
             "name": "config", "description": "Settings", "default_member_permissions": null,
             "options": [
                {"type": 1, "name": "set", "description": "Sets one", "options": [
                    {"type": 5, "name": "on", "description": "On or off", "required": true}
                ]},
                {"type": 1, "name": "get", "description": "Shows one"}
             ]},
            {"id": "504", "application_id": "500", "version": "1", "type": 3,
             "name": "Quote", "description": "", "default_member_permissions": null},
            {"id": "601", "application_id": "600", "version": "1", "type": 1,
             "name": "note", "description": "Keeps a note", "default_member_permissions": null,
             "integration_types": [1], "contexts": [1, 2]}
        ]
    });
    Arc::new(crate::chat::CommandIndex::parse(&index, false))
}

#[test]
fn typing_a_slash_offers_commands_that_fit_the_channel() {
    let (mut app, room) = in_discord_channel();
    let fetches = |effects: &[Effect]| {
        effects
            .iter()
            .filter(|effect| {
                matches!(effect, Effect::Backend(Command::Discord(DiscordCommand::CommandIndex { room: at })) if at == "discord:10:21")
            })
            .count()
    };
    // Nothing is asked before a `/`.
    assert_eq!(fetches(&app.dispatch(Action::SetDraft("hi".into()))), 0);
    app.dispatch(Action::SetDraft(String::new()));
    assert_eq!(fetches(&app.dispatch(Action::SetDraft("/".into()))), 1);
    assert_eq!(
        app.command_heading(&app.command_rows()),
        "Loading commands…"
    );
    app.apply(Event::CommandIndex {
        room: room.clone(),
        index: Ok(command_index()),
    });
    // Slash commands only, a subcommand each on its own, in the index's order; the
    // DM-only command and the message command stay out.
    let names = |app: &Application| -> Vec<String> {
        app.command_rows()
            .into_iter()
            .filter(|row| !row.built_in)
            .map(|row| row.name)
            .collect()
    };
    assert_eq!(names(&app), ["ping", "echo", "config set", "config get"]);
    // Discord's built-in commands follow, in its order.
    let built_in: Vec<String> = app
        .command_rows()
        .into_iter()
        .filter(|row| row.built_in)
        .map(|row| row.name)
        .collect();
    assert_eq!(
        built_in,
        [
            "shrug",
            "tableflip",
            "unflip",
            "tts",
            "me",
            "spoiler",
            "nick"
        ]
    );
    let first = &app.command_rows()[0];
    assert_eq!(first.app, "Status Bot");
    assert!(
        first
            .icon
            .as_deref()
            .is_some_and(|icon| icon.contains("/app-icons/500/abc.webp"))
    );
    // Typing narrows them, without asking again.
    assert_eq!(fetches(&app.dispatch(Action::SetDraft("/e".into()))), 0);
    assert_eq!(names(&app), ["echo"]);
    // As Discord's fuzzy search: a word typed for each of the name's, and
    // from three letters on, some skipped.
    app.dispatch(Action::SetDraft("/c s".into()));
    assert_eq!(names(&app), ["config set"]);
    app.dispatch(Action::SetDraft("/cfgs".into()));
    assert_eq!(names(&app), ["config set"]);
    app.dispatch(Action::SetDraft("/ec".into()));
    assert_eq!(names(&app), ["echo"]);
    // Escape closes the picker until the `/` goes.
    app.dispatch(Action::CloseCommand(false));
    assert!(app.command_rows().is_empty());
    app.dispatch(Action::SetDraft(String::new()));
    assert_eq!(fetches(&app.dispatch(Action::SetDraft("/".into()))), 0);
    assert_eq!(names(&app).len(), 4);
    // Once Discord says the server's commands changed, the next `/` asks.
    app.dispatch(Action::SetDraft(String::new()));
    app.apply(Event::CommandIndexChanged {
        guild: Some("10".into()),
    });
    assert_eq!(fetches(&app.dispatch(Action::SetDraft("/".into()))), 1);
    // Picking one writes it: its options show, and the `/word` is gone.
    app.apply(Event::CommandIndex {
        room,
        index: Ok(command_index()),
    });
    app.dispatch(Action::SetDraft("/conf".into()));
    app.dispatch(Action::PickCommand(0));
    let command = app.state.command_draft().expect("a command is written");
    assert_eq!(command.name, "config set");
    assert_eq!(command.options.len(), 1);
    assert_eq!(app.state.draft(), "");
    // A boolean offers True and False.
    let values: Vec<String> = app.command_rows().into_iter().map(|row| row.name).collect();
    assert_eq!(values, ["True", "False"]);
    app.dispatch(Action::PickCommand(1));
    let Some(Effect::Backend(Command::Discord(DiscordCommand::RunCommand(run)))) =
        app.dispatch(Action::Send).into_iter().next()
    else {
        panic!("the command runs");
    };
    assert_eq!(
        run.options,
        serde_json::json!([{"type": 1, "name": "set", "options": [
            {"type": 5, "name": "on", "value": false}
        ]}])
    );
    assert_eq!(run.application, "500");
    assert_eq!(run.command["id"], "503");
    assert!(app.state.command_draft().is_none());
}

/// With nothing typed after the `/`, the commands Discord's settings say
/// were used lately come first, the most used first, and a command sent here
/// counts too.
#[test]
fn the_commands_used_lately_come_first() {
    let (mut app, room) = in_discord_channel();
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room,
        index: Ok(command_index()),
    });
    let names = |app: &Application| -> Vec<String> {
        app.command_rows()
            .into_iter()
            .filter(|row| !row.built_in)
            .map(|row| row.name)
            .collect()
    };
    let now = crate::clock::now_ms();
    let uses = |total, recent: Vec<u64>| chat::PlaceUses { total, recent };
    app.apply(Event::CommandsUsed(Ok(vec![
        // Discord's keys: a command's id, and one with its server after it.
        ("503".into(), uses(2, vec![now - 1000])),
        ("502:10".into(), uses(9, vec![now - 2000, now - 1000])),
    ])));
    // They're in a section of their own, and in their app's too.
    let sections = |app: &Application| -> Vec<(String, String)> {
        app.command_rows()
            .into_iter()
            .filter(|row| !row.built_in)
            .map(|row| (row.section, row.name))
            .collect()
    };
    let listed = |section: &str, names: &[&str]| -> Vec<(String, String)> {
        names
            .iter()
            .map(|name| (section.to_owned(), (*name).to_owned()))
            .collect()
    };
    let mut expected = listed(FREQUENT_SECTION, &["echo", "config set", "config get"]);
    expected.extend(listed("500", &["ping", "echo", "config set", "config get"]));
    assert_eq!(sections(&app), expected);
    let last = app.command_rows().pop().expect("the built-in ones");
    assert_eq!(last.section, BUILT_IN_SECTION);
    // Typing ranks by the name again.
    app.dispatch(Action::SetDraft("/p".into()));
    assert_eq!(names(&app), ["ping"]);
    app.dispatch(Action::PickCommand(0));
    app.dispatch(Action::Send);
    for _ in 0..30 {
        app.dispatch(Action::SetDraft("/ping".into()));
        app.dispatch(Action::PickCommand(0));
        app.dispatch(Action::Send);
    }
    app.dispatch(Action::SetDraft("/".into()));
    assert_eq!(names(&app)[0], "ping");
}

#[test]
fn a_command_with_missing_required_options_does_not_send() {
    let (mut app, room) = in_discord_channel();
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room: room.clone(),
        index: Ok(command_index()),
    });
    app.dispatch(Action::SetDraft("/echo".into()));
    app.dispatch(Action::PickCommand(0));
    let runs = |effects: Vec<Effect>| {
        effects
            .into_iter()
            .filter(|effect| {
                matches!(
                    effect,
                    Effect::Backend(Command::Discord(DiscordCommand::RunCommand(_)))
                )
            })
            .count()
    };
    let errors = |app: &Application| -> Vec<Option<String>> {
        let command = app.state.command_draft().expect("still written");
        app.state.option_errors(command)
    };
    // Nothing is wrong before Enter; then the empty required option says so.
    assert_eq!(errors(&app), [None, None]);
    assert_eq!(runs(app.dispatch(Action::Send)), 0);
    assert_eq!(errors(&app), [Some("Required".into()), None]);
    // The composer writes the focused option, lines and all (Shift+Enter),
    // as Discord takes them; Tab moves on.
    app.dispatch(Action::SetDraft("hi\nthere".into()));
    app.dispatch(Action::FocusCommandOption(1));
    assert_eq!(app.state.draft(), "");
    app.dispatch(Action::SetDraft("9".into()));
    assert_eq!(errors(&app), [None, Some("Must be at most 5".into())]);
    assert_eq!(runs(app.dispatch(Action::Send)), 0);
    app.dispatch(Action::SetDraft("two".into()));
    assert_eq!(errors(&app), [None, Some("Must be a whole number".into())]);
    // Back on the first option, its text is there to change.
    app.dispatch(Action::FocusCommandOption(0));
    assert_eq!(app.state.draft(), "hi\nthere");
    app.dispatch(Action::FocusCommandOption(1));
    app.dispatch(Action::SetDraft("3".into()));
    let Some(Effect::Backend(Command::Discord(DiscordCommand::RunCommand(run)))) =
        app.dispatch(Action::Send).into_iter().next()
    else {
        panic!("the command runs");
    };
    assert_eq!(
        run.options,
        serde_json::json!([
            {"type": 3, "name": "text", "value": "hi\nthere"},
            {"type": 4, "name": "times", "value": 3}
        ])
    );
    assert_eq!(run.room, room);
    assert!(run.target.is_none() && run.files.is_empty());
    assert_eq!(app.state.draft(), "");
}

/// A person named in a text option reached the app as the letters typed,
/// and an emoji as its name.
#[test]
fn a_text_option_names_people_and_emoji_as_a_message_does() {
    let (mut app, room) = in_discord_channel();
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room,
        index: Ok(command_index()),
    });
    let mut said = |text: &str| {
        app.dispatch(Action::SetDraft("/echo".into()));
        app.dispatch(Action::PickCommand(0));
        app.dispatch(Action::SetDraft(text.into()));
        app.dispatch(Action::Send)
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::RunCommand(run))) => {
                    Some(run.options[0]["value"].clone())
                }
                _ => None,
            })
            .expect("the command runs")
    };
    assert_eq!(said("thank @Bob :sob:"), "thank <@2> 😭");
    assert_eq!(said("`@Bob` a@Bob"), "`@Bob` a@Bob");
}

#[test]
fn a_sent_command_shows_until_its_answer_and_a_failed_one_retries() {
    let (mut app, room) = in_discord_channel();
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room: room.clone(),
        index: Ok(command_index()),
    });
    let send = |effects: Vec<Effect>| -> String {
        effects
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::RunCommand(run))) => {
                    Some(run.nonce)
                }
                _ => None,
            })
            .expect("the command runs")
    };
    let rows = |app: &Application| -> Vec<(String, chat::Delivery)> {
        app.state
            .messages
            .iter()
            .filter(|message| message.item.starts_with("c:"))
            .map(|message| (message.body.clone(), message.delivery))
            .collect()
    };
    app.dispatch(Action::SetDraft("/ping".into()));
    app.dispatch(Action::PickCommand(0));
    let effects = app.dispatch(Action::Send);
    let nonce = send(effects);
    assert_eq!(
        rows(&app),
        [("Sending command…".into(), chat::Delivery::Sent)]
    );
    assert_eq!(app.state.messages.last().unwrap().author, "Status Bot");
    // A timeline that comes keeps it; the answer, naming the interaction,
    // takes its place.
    app.apply(Event::InteractionCreated {
        nonce,
        id: "900".into(),
    });
    app.apply(Event::Timeline {
        room: room.clone(),
        messages: timeline(vec![message("d:1", true)]),
    });
    assert_eq!(rows(&app).len(), 1);
    app.apply(Event::Timeline {
        room,
        messages: timeline(vec![
            message("d:1", true),
            ChatMessage {
                interaction: Some("900".into()),
                ..message("d:2", false)
            },
        ]),
    });
    assert!(rows(&app).is_empty());
    assert_eq!(app.state.messages.len(), 2);

    // A failed one says why, and Retry sends it again with a new nonce.
    app.dispatch(Action::SetDraft("/ping".into()));
    app.dispatch(Action::PickCommand(0));
    let effects = app.dispatch(Action::Send);
    let nonce = send(effects);
    app.apply(Event::InteractionFailed {
        nonce: nonce.clone(),
        reason: "The app didn't answer.".into(),
    });
    assert_eq!(
        rows(&app),
        [("The app didn't answer.".into(), chat::Delivery::Failed)]
    );
    let item = format!("c:{nonce}");
    let effects = app.dispatch(Action::Retry(item));
    let again = send(effects);
    assert_ne!(again, nonce);
    assert_eq!(rows(&app)[0].1, chat::Delivery::Sent);
    // Answered without a message, as with a form, it goes too.
    app.apply(Event::InteractionSucceeded(again));
    assert!(rows(&app).is_empty());
    // Cancel lets a failed one go.
    app.dispatch(Action::SetDraft("/ping".into()));
    app.dispatch(Action::PickCommand(0));
    let effects = app.dispatch(Action::Send);
    let nonce = send(effects);
    app.apply(Event::InteractionSettled(nonce.clone()));
    assert_eq!(rows(&app)[0].1, chat::Delivery::Failed);
    app.dispatch(Action::CancelSend(format!("c:{nonce}")));
    assert!(rows(&app).is_empty());
}

#[test]
fn a_sent_command_keeps_hidden_blocked_messages_to_bring_back() {
    let (mut app, room) = in_discord_channel();
    app.dispatch(Action::HideBlocked(true));
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room: room.clone(),
        index: Ok(command_index()),
    });
    app.apply(Event::Timeline {
        room,
        messages: timeline(vec![
            ChatMessage {
                blocked: true,
                ..message("d:1", false)
            },
            message("d:2", false),
        ]),
    });
    let items = |app: &Application| -> Vec<String> {
        app.state
            .messages
            .iter()
            .map(|message| message.item.chars().take(2).collect())
            .collect()
    };
    assert_eq!(items(&app), ["d:"]);
    app.dispatch(Action::SetDraft("/ping".into()));
    app.dispatch(Action::PickCommand(0));
    app.dispatch(Action::Send);
    assert_eq!(items(&app), ["d:", "c:"]);
    // Showing blocked messages again brings them back, the row kept.
    app.dispatch(Action::HideBlocked(false));
    assert_eq!(items(&app), ["d:", "d:", "c:"]);
}

#[test]
fn a_user_option_takes_a_pasted_mention_and_asks_discord_for_names() {
    let (mut app, room) = in_discord_channel();
    let index = serde_json::json!({
        "version": "1",
        "applications": [{"id": "500", "name": "Status Bot", "flags": "0"}],
        "application_commands": [
            {"id": "505", "application_id": "500", "version": "1", "type": 1,
             "name": "kick", "description": "Kicks", "default_member_permissions": null,
             "options": [{"type": 6, "name": "who", "description": "Who", "required": true}]}
        ]
    });
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room,
        index: Ok(Arc::new(crate::chat::CommandIndex::parse(&index, false))),
    });
    app.dispatch(Action::SetDraft("/kick ".into()));
    assert!(app.state.command_draft().is_some());
    // A name the list doesn't have is asked of Discord, once.
    let searched = |effects: &[Effect]| {
        effects.iter().any(|effect| {
            matches!(effect,
                Effect::Backend(Command::Discord(DiscordCommand::SearchMembers { query, .. })) if query == "Car")
        })
    };
    assert!(searched(&app.dispatch(Action::SetDraft("Car".into()))));
    app.dispatch(Action::SetDraft("Ca".into()));
    assert!(!searched(&app.dispatch(Action::SetDraft("Car".into()))));
    // A mention pasted in names someone BACKCORD didn't list.
    app.dispatch(Action::SetDraft("<@140000000000000099>".into()));
    let command = app.state.command_draft().unwrap();
    assert_eq!(app.state.option_errors(command), [None]);
    let run = app
        .dispatch(Action::Send)
        .into_iter()
        .find_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::RunCommand(run))) => Some(run),
            _ => None,
        })
        .expect("it runs");
    assert_eq!(run.options[0]["value"], "140000000000000099");
}

/// An option its app completes asks as it takes the composer and at each
/// change, says when the app has nothing, and shows choices in the account's
/// language where the app gives them.
#[test]
fn an_option_its_app_completes_asks_at_once_and_says_when_nothing_matches() {
    let (mut app, room) = in_discord_channel();
    let index = serde_json::json!({
        "version": "1",
        "applications": [
            {"id": "500", "name": "Status Bot", "description": "", "icon": null, "flags": "0"}
        ],
        "application_commands": [
            {"id": "505", "application_id": "500", "version": "1", "type": 1,
             "name": "find", "description": "Finds", "default_member_permissions": null,
             "options": [
                {"type": 3, "name": "what", "description": "What", "required": true,
                 "autocomplete": true},
                {"type": 3, "name": "where", "description": "Where", "choices": [
                    {"name": "Casa", "value": "home"},
                    {"name": "Work", "value": "work"}
                ]}
             ]}
        ]
    });
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room,
        index: Ok(Arc::new(crate::chat::CommandIndex::parse(&index, false))),
    });
    let asked = |effects: Vec<Effect>| -> Option<String> {
        effects.into_iter().find_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::Autocomplete(run))) => Some(run.nonce),
            _ => None,
        })
    };
    let names = |app: &Application| -> Vec<String> {
        app.command_rows().into_iter().map(|row| row.name).collect()
    };
    app.dispatch(Action::SetDraft("/find".into()));
    let nonce = asked(app.dispatch(Action::PickCommand(0))).expect("asked before any typing");
    assert!(!app.state.no_options_match(), "not answered yet");
    app.apply(Event::AutocompleteChoices {
        nonce,
        choices: serde_json::json!([]),
    });
    assert!(app.state.no_options_match());
    let nonce = asked(app.dispatch(Action::SetDraft("a".into()))).expect("asked as typed");
    assert!(!app.state.no_options_match());
    app.apply(Event::AutocompleteChoices {
        nonce,
        choices: serde_json::json!([
            {"name": "apple", "name_localized": "mela", "value": "apple"}
        ]),
    });
    assert_eq!(names(&app), ["mela"]);
    app.dispatch(Action::PickCommand(0));
    // With nothing required left, the optional ones are offered.
    assert_eq!(names(&app), ["where"]);
    app.dispatch(Action::PickCommand(0));
    assert_eq!(names(&app), ["Casa", "Work"]);
    app.dispatch(Action::SetDraft("cas".into()));
    assert_eq!(names(&app), ["Casa"]);
    // A value chosen isn't asked about.
    assert_eq!(asked(app.dispatch(Action::FocusCommandOption(0))), None);
}

/// What a send gives the backend, among its effects.
fn sent(effects: Vec<Effect>) -> Option<(String, chat::SendOptions)> {
    effects.into_iter().find_map(|effect| match effect {
        Effect::Backend(Command::Send { body, options, .. }) => Some((body, options)),
        _ => None,
    })
}

/// What the app answered for one option may go by another's value: it's
/// asked again once that changed, and only then.
#[test]
fn an_option_changed_asks_again_for_what_goes_by_it() {
    let (mut app, room) = in_discord_channel();
    let index = serde_json::json!({
        "version": "1",
        "applications": [
            {"id": "500", "name": "Status Bot", "description": "", "icon": null, "flags": "0"}
        ],
        "application_commands": [
            {"id": "505", "application_id": "500", "version": "1", "type": 1,
             "name": "find", "description": "Finds", "default_member_permissions": null,
             "options": [
                {"type": 3, "name": "city", "description": "City", "autocomplete": true},
                {"type": 3, "name": "street", "description": "Street", "autocomplete": true}
             ]}
        ]
    });
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room,
        index: Ok(Arc::new(crate::chat::CommandIndex::parse(&index, false))),
    });
    app.dispatch(Action::SetDraft("/find".into()));
    // Whether `action` asked the app, which then answers.
    let asks = |app: &mut Application, action: Action| {
        let nonce = app
            .dispatch(action)
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::Autocomplete(run))) => {
                    Some(run.nonce)
                }
                _ => None,
            });
        let Some(nonce) = nonce else {
            return false;
        };
        app.apply(Event::AutocompleteChoices {
            nonce,
            choices: serde_json::json!([]),
        });
        true
    };
    assert!(!asks(&mut app, Action::PickCommand(0)), "none is written");
    assert!(asks(&mut app, Action::FocusCommandOption(0)));
    assert!(asks(&mut app, Action::FocusCommandOption(1)));
    assert!(!asks(&mut app, Action::FocusCommandOption(0)), "kept");
    assert!(asks(&mut app, Action::SetDraft("Rome".into())));
    assert!(
        asks(&mut app, Action::FocusCommandOption(1)),
        "another city"
    );
    assert!(!asks(&mut app, Action::FocusCommandOption(0)), "its own");
}

/// Discord's built-in commands: the picker lists them after the apps',
/// and Enter sends what Discord's client sends for each, or changes the
/// nickname.
#[test]
fn built_in_commands_send_what_discord_sends() {
    let (mut app, room) = in_discord_channel();
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room,
        index: Ok(command_index()),
    });
    app.dispatch(Action::SetDraft("/shr".into()));
    let rows = app.command_rows();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].built_in);
    assert_eq!(rows[0].name, "shrug");
    assert_eq!(rows[0].description, r"Appends ¯\_(ツ)_/¯ to your message.");
    assert_eq!(app.command_heading(&rows), "BUILT-IN");
    // Picking one writes its name, the picker closed.
    app.dispatch(Action::PickCommand(0));
    assert_eq!(app.state.draft(), "/shrug ");
    assert!(app.state.slash_query().is_none());
    assert!(app.state.command_draft().is_none());
    let send = |app: &mut Application, text: &str| {
        app.dispatch(Action::SetDraft(text.into()));
        let sent = sent(app.dispatch(Action::Send));
        if let Some((body, _)) = &sent {
            app.apply(Event::SendResult {
                room: "discord:10:21".into(),
                body: body.clone(),
                result: Ok(()),
            });
        }
        sent
    };
    let (body, options) = send(&mut app, "/shrug fine").expect("it sends");
    assert_eq!(body, r"fine ¯\_(ツ)_/¯");
    assert!(!options.tts);
    assert_eq!(send(&mut app, "/tableflip").unwrap().0, "(╯°□°)╯︵ ┻━┻");
    // Any other message goes trimmed, its emoji's names as the emoji.
    let (body, _) = send(&mut app, " so :sob: `:sob:`\n").expect("it sends");
    assert_eq!(body, "so 😭 `:sob:`");
    assert_eq!(
        send(&mut app, "/unflip calm").unwrap().0,
        "calm ┬─┬ノ( º _ ºノ)"
    );
    assert_eq!(send(&mut app, "/me waves").unwrap().0, "_waves_");
    assert_eq!(send(&mut app, "/spoiler it ends").unwrap().0, "||it ends||");
    let (body, options) = send(&mut app, "/tts hello").unwrap();
    assert_eq!((body.as_str(), options.tts), ("hello", true));
    // One that needs a message sends nothing without it.
    assert!(send(&mut app, "/me").is_none());
    assert_eq!(app.state.draft(), "/me");
    // /nick changes this account's nickname in the server.
    app.dispatch(Action::SetDraft("/nick Ally".into()));
    let effects = app.dispatch(Action::Send);
    assert!(effects.iter().any(|effect| matches!(effect,
        Effect::Backend(Command::Discord(DiscordCommand::OwnNickname { server, user, nick }))
            if server == "discord:10" && user == "1" && nick == "Ally")));
    assert_eq!(app.state.draft(), "");
}

/// An app's command of the same name is the app's when typed, as in
/// Discord's client, and the built-in's when picked from its section.
#[test]
fn an_apps_command_of_a_built_in_name_comes_first() {
    let (mut app, room) = in_discord_channel();
    let index = serde_json::json!({
        "version": "1",
        "applications": [{"id": "500", "name": "Status Bot", "flags": "0"}],
        "application_commands": [
            {"id": "506", "application_id": "500", "version": "1", "type": 1,
             "name": "shrug", "description": "Shrugs back", "default_member_permissions": null,
             "options": [{"type": 3, "name": "text", "description": "What"}]}
        ]
    });
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room,
        index: Ok(Arc::new(crate::chat::CommandIndex::parse(&index, false))),
    });
    app.dispatch(Action::SetDraft("/shrug ".into()));
    assert_eq!(
        app.state
            .command_draft()
            .map(|command| command.name.as_str()),
        Some("shrug")
    );
    // The first closes the options to add, listed on their own.
    app.dispatch(Action::CloseCommand(false));
    app.dispatch(Action::CloseCommand(false));
    app.dispatch(Action::SetDraft("/shr".into()));
    let rows: Vec<(String, bool)> = app
        .command_rows()
        .into_iter()
        .map(|row| (row.name, row.built_in))
        .collect();
    assert_eq!(rows, [("shrug".into(), false), ("shrug".into(), true)]);
    assert_eq!(app.command_heading(&app.command_rows()), "COMMANDS");
    app.dispatch(Action::PickCommand(1));
    app.dispatch(Action::SetDraft("/shrug hi".into()));
    assert!(app.state.command_draft().is_none());
    assert_eq!(
        sent(app.dispatch(Action::Send)).unwrap().0,
        r"hi ¯\_(ツ)_/¯"
    );
}

/// In #general with `/echo` being written, its text option holding `text`.
fn writing_echo(app: &mut Application, room: &str, text: &str) {
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room: room.to_owned(),
        index: Ok(command_index()),
    });
    app.dispatch(Action::SetDraft("/echo".into()));
    app.dispatch(Action::PickCommand(0));
    app.dispatch(Action::SetDraft(text.into()));
    assert!(app.state.command_draft().is_some());
}

/// The room's draft, kept or changed in another window, showed as the text
/// of the option being written.
#[test]
fn a_draft_that_comes_leaves_a_command_being_written_alone() {
    let (mut app, room) = in_discord_channel();
    writing_echo(&mut app, &room, "");
    app.apply(Event::Draft {
        room: room.clone(),
        body: "Saved earlier".into(),
    });
    assert_eq!(app.state.draft(), "");
    app.apply(Event::DraftElsewhere {
        room,
        was: String::new(),
        body: "Written elsewhere".into(),
    });
    assert_eq!(app.state.draft(), "");
    assert!(app.state.command_draft().is_some());
}

/// Undo with a command being written put the message in its option, where
/// the next Tab lost it.
#[test]
fn a_message_taken_back_takes_the_place_of_a_command() {
    let (mut app, room) = in_discord_channel();
    app.dispatch(Action::SetDraft("Oops".into()));
    app.dispatch(Action::Sendguard(SendguardAct::Hold(
        std::time::SystemTime::now() + std::time::Duration::from_secs(5),
    )));
    let id = app.sendguard_held()[0].id;
    writing_echo(&mut app, &room, "hi");
    app.dispatch(Action::Sendguard(SendguardAct::Undo(id)));
    assert!(app.state.command_draft().is_none());
    assert_eq!(app.state.draft(), "Oops");
    assert_eq!(sent(app.dispatch(Action::Send)).unwrap().0, "Oops");
}

/// `@silent` alone went as an empty message, which Discord refuses.
#[test]
fn silent_alone_sends_nothing() {
    let (mut app, _room) = in_discord_channel();
    for alone in ["@silent", "@silent  "] {
        app.dispatch(Action::SetDraft(alone.into()));
        assert!(sent(app.dispatch(Action::Send)).is_none());
        assert!(app.state.sending.is_none());
        assert_eq!(app.state.draft(), alone, "it stays to be finished");
    }
    app.dispatch(Action::SetDraft("@silent hi".into()));
    let (body, options) = sent(app.dispatch(Action::Send)).expect("with words it goes");
    assert_eq!(body, "hi");
    assert!(options.silent);
}

/// Of two apps' commands of one name, the name and a space took the last,
/// though the picker lit the first.
#[test]
fn a_name_two_apps_share_picks_the_one_listed_first() {
    let (mut app, room) = in_discord_channel();
    let command = |id: &str, app: &str| {
        serde_json::json!({"id": id, "application_id": app, "version": "1", "type": 1,
                           "name": "play", "description": "Plays",
                           "default_member_permissions": null,
                           "options": [{"type": 3, "name": "song", "description": "Which"}]})
    };
    let index = serde_json::json!({
        "version": "1",
        "applications": [
            {"id": "500", "name": "First", "flags": "0"},
            {"id": "600", "name": "Second", "flags": "0"}
        ],
        "application_commands": [command("501", "500"), command("601", "600")]
    });
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room,
        index: Ok(Arc::new(crate::chat::CommandIndex::parse(&index, false))),
    });
    app.dispatch(Action::SetDraft("/play".into()));
    let first = app.command_rows()[0].app.clone();
    app.dispatch(Action::PickCommand(0));
    let lit = app.state.command_draft().expect("picked").id();
    // The first closes the options to add, listed on their own.
    app.dispatch(Action::CloseCommand(false));
    app.dispatch(Action::CloseCommand(false));
    app.dispatch(Action::SetDraft("/play ".into()));
    let typed = app.state.command_draft().expect("typed").id();
    assert_eq!(first, "First");
    assert_eq!(typed, lit);
}

/// The list offered "Élite" and "Émile" for a name in small letters, which
/// Enter then refused; and of names apart only by case, the one written goes.
#[test]
fn an_options_names_match_in_any_case_and_alphabet() {
    let (mut app, room) = in_discord_channel();
    app.apply(Event::Members {
        room: room.clone(),
        readers: None,
        members: Ok(vec![
            member("200000000000000002", "Émile"),
            member("200000000000000003", "Bob"),
            member("200000000000000004", "bob"),
        ]),
    });
    let index = serde_json::json!({
        "version": "1",
        "applications": [{"id": "500", "name": "Status Bot", "flags": "0"}],
        "application_commands": [
            {"id": "507", "application_id": "500", "version": "1", "type": 1,
             "name": "rank", "description": "Ranks", "default_member_permissions": null,
             "options": [
                {"type": 3, "name": "level", "description": "Which", "required": true,
                 "choices": [{"name": "Élite", "value": "e"}]},
                {"type": 6, "name": "who", "description": "Whom", "required": true}
             ]}
        ]
    });
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room,
        index: Ok(Arc::new(crate::chat::CommandIndex::parse(&index, false))),
    });
    for (who, id) in [
        ("émile", "200000000000000002"),
        ("bob", "200000000000000004"),
        ("BOB", "200000000000000003"),
    ] {
        app.dispatch(Action::SetDraft("/rank".into()));
        app.dispatch(Action::PickCommand(0));
        app.dispatch(Action::SetDraft("élite".into()));
        app.dispatch(Action::FocusCommandOption(1));
        app.dispatch(Action::SetDraft(who.into()));
        let run = app
            .dispatch(Action::Send)
            .into_iter()
            .find_map(|effect| match effect {
                Effect::Backend(Command::Discord(DiscordCommand::RunCommand(run))) => Some(run),
                _ => None,
            })
            .expect("the command runs");
        assert_eq!(run.options[0]["value"], "e");
        assert_eq!(run.options[1]["value"], id, "{who}");
    }
}

/// In #general with an index of one command, `/book`, which needs a city and
/// may take a room and a note.
fn with_book() -> (Application, String) {
    let (mut app, room) = in_discord_channel();
    let index = serde_json::json!({
        "version": "1",
        "applications": [{"id": "500", "name": "Travel Agent", "flags": "0"}],
        "application_commands": [
            {"id": "508", "application_id": "500", "version": "1", "type": 1,
             "name": "book", "description": "Books", "default_member_permissions": null,
             "options": [
                {"type": 3, "name": "city", "description": "Where", "required": true},
                {"type": 4, "name": "room", "description": "Which room"},
                {"type": 3, "name": "note", "description": "Anything else"}
             ]}
        ]
    });
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room: room.clone(),
        index: Ok(Arc::new(crate::chat::CommandIndex::parse(&index, false))),
    });
    (app, room)
}

/// The options a run command carries, by name.
fn given(effects: Vec<Effect>) -> Option<Vec<(String, serde_json::Value)>> {
    let run = effects.into_iter().find_map(|effect| match effect {
        Effect::Backend(Command::Discord(DiscordCommand::RunCommand(run))) => Some(run),
        _ => None,
    })?;
    let options = run.options.as_array()?.iter();
    Some(
        options
            .map(|option| {
                let name = option["name"].as_str().unwrap_or_default();
                (name.to_owned(), option["value"].clone())
            })
            .collect(),
    )
}

/// The optional options wait behind "+N more": typed for there, picked, and
/// taken off again with Backspace, which goes back option by option.
#[test]
fn optional_options_are_added_and_taken_off() {
    let (mut app, _room) = with_book();
    let row = app.command_rows().remove(0);
    assert_eq!((row.required, row.optional), (vec!["city".to_owned()], 2));
    app.dispatch(Action::SetDraft("/book".into()));
    app.dispatch(Action::PickCommand(0));
    let stops = |app: &Application| app.state.command_draft().expect("written").stops();
    let focused = |app: &Application| app.state.command_draft().expect("written").focused;
    let names = |app: &Application| -> Vec<String> {
        app.command_rows().into_iter().map(|row| row.name).collect()
    };
    assert_eq!((focused(&app), stops(&app)), (0, vec![0, 3]));
    app.dispatch(Action::SetDraft("Rome".into()));
    app.dispatch(Action::FocusCommandOption(3));
    assert_eq!(names(&app), ["room", "note"]);
    assert_eq!(app.command_heading(&app.command_rows()), "OPTIONS");
    // Words that find none run nothing.
    app.dispatch(Action::SetDraft("zzz".into()));
    assert!(names(&app).is_empty());
    assert_eq!(given(app.dispatch(Action::Send)), None);
    app.dispatch(Action::SetDraft("no".into()));
    assert_eq!(names(&app), ["note"]);
    app.dispatch(Action::PickCommand(0));
    assert_eq!((focused(&app), stops(&app)), (2, vec![0, 2, 3]));
    assert_eq!(app.state.draft(), "");
    // Backspace takes it off, then goes back to the first, whose text stays.
    app.dispatch(Action::CloseCommand(true));
    assert_eq!((focused(&app), stops(&app)), (0, vec![0, 3]));
    assert_eq!(app.state.draft(), "Rome");
    // A name and its colon add it too.
    app.dispatch(Action::FocusCommandOption(3));
    app.dispatch(Action::SetDraft("room:".into()));
    assert_eq!((focused(&app), app.state.draft()), (1, ""));
    app.dispatch(Action::SetDraft("7".into()));
    assert_eq!(
        given(app.dispatch(Action::Send)),
        Some(vec![
            ("city".into(), "Rome".into()),
            ("room".into(), 7.into())
        ])
    );
    // From the first, empty, the command's name comes back.
    app.dispatch(Action::SetDraft("/book ".into()));
    app.dispatch(Action::CloseCommand(true));
    assert!(app.state.command_draft().is_none());
    assert_eq!(app.state.draft(), "/book");
}

/// A whole command pasted fills each option it names; one without names goes
/// to the first, as before.
#[test]
fn a_whole_command_pasted_fills_its_options() {
    let (mut app, _room) = with_book();
    app.dispatch(Action::SetDraft(
        "/book city: New York note:late, at: 9 room: 4".into(),
    ));
    assert_eq!(
        given(app.dispatch(Action::Send)),
        Some(vec![
            ("city".into(), "New York".into()),
            ("room".into(), 4.into()),
            ("note".into(), "late, at: 9".into()),
        ])
    );
    // A required one left out takes the composer.
    app.dispatch(Action::SetDraft("/book room: 4".into()));
    let command = app.state.command_draft().expect("written");
    assert_eq!((command.focused, &*command.options[1].text), (0, "4"));
    app.dispatch(Action::CloseCommand(false));
    app.dispatch(Action::SetDraft("/book Rome by train".into()));
    assert_eq!(app.state.draft(), "Rome by train");
}

/// A command half written waits in its channel as another is opened, and one
/// may be written there meanwhile.
#[test]
fn each_channel_keeps_its_command() {
    let (mut app, room) = with_book();
    app.dispatch(Action::SetDraft("/book Rome".into()));
    let serial = app.state.command_draft().expect("written").serial;
    app.state.selected = Some("discord:10:99".into());
    assert!(app.state.command_draft().is_none());
    assert!(app.state.command_started(serial).is_some());
    app.state.selected = Some(room);
    let command = app.state.command_draft().expect("still there");
    assert_eq!(
        (command.serial, &*command.options[0].text),
        (serial, "Rome")
    );
    assert_eq!(app.state.draft(), "Rome");
}

/// #general, "discord:10:21", open with its thread "discord:10:30", and what
/// opens either as itself, its messages in.
fn with_thread() -> Application {
    use backcord_discord::{
        ready::{Channel, Server, Thread},
        service::{Snapshot, Status},
    };
    let mut app = connected();
    app.apply(discord_event(Snapshot {
        status: Status::Online,
        user_id: Some("1".into()),
        servers: vec![MarkedServer::from(Server {
            id: "10".into(),
            name: "Test".into(),
            owner_id: Some("1".into()),
            text_channels: vec![Channel {
                id: "21".into(),
                name: "general".into(),
                ..Default::default()
            }],
            threads: vec![Channel {
                id: "30".into(),
                name: "Plans".into(),
                parent: Some("21".into()),
                thread: Some(Box::new(Thread {
                    joined: true,
                    ..Default::default()
                })),
                ..Default::default()
            }],
            ..Default::default()
        })],
        ..Default::default()
    }));
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    go(&mut app, CHANNEL);
    app
}

const CHANNEL: &str = "discord:10:21";
const THREAD: &str = "discord:10:30";

fn go(app: &mut Application, room: &str) {
    app.dispatch(Action::Open(room.into()));
    assert_eq!(app.state.selected.as_deref(), Some(room));
    app.apply(Event::Timeline {
        room: room.into(),
        messages: timeline(vec![]),
    });
}

/// With a command half written in a thread open as itself, the thread opened
/// beside its channel showed the option's text as its message, and Enter
/// posted it.
#[test]
fn an_options_text_is_never_a_threads_message_beside() {
    let mut app = with_thread();
    go(&mut app, THREAD);
    writing_echo(&mut app, THREAD, "secret");
    assert_eq!(app.state.draft_in(THREAD), "", "no draft of the thread's");
    go(&mut app, CHANNEL);
    app.dispatch(Action::OpenAside(THREAD.into()));
    app.apply(Event::Timeline {
        room: THREAD.into(),
        messages: timeline(vec![]),
    });
    // The command goes on beside, its option's text never a message.
    assert_eq!(app.state.aside_draft(), "secret");
    let effects = app.dispatch(Action::SetAsideDraft("secrets".into()));
    assert!(saved(&effects).is_none(), "nothing on disk");
    assert_eq!(app.state.draft_in(THREAD), "");
    // A message kept there meanwhile waits behind it.
    app.dispatch(Action::KeepDraft {
        room: THREAD.into(),
        body: "See you there".into(),
    });
    assert_eq!(app.state.aside_draft(), "secrets");
    app.dispatch(Action::CloseAside);
    go(&mut app, THREAD);
    let command = app.state.command_draft().expect("still written");
    assert_eq!(command.options[0].text, "secrets");
    assert_eq!(app.state.draft(), "secrets");
    // The command stopped, the message is there to send.
    app.dispatch(Action::CloseCommand(false));
    assert!(app.state.command_draft().is_none());
    assert_eq!(app.state.draft(), "See you there");
    assert_eq!(
        sent(app.dispatch(Action::Send)).expect("sent").0,
        "See you there"
    );
}

/// Nor is it a scheduled message's text, a new thread's first message, or a
/// draft kept on disk.
#[test]
fn an_options_text_is_taken_for_no_other_message() {
    let (mut app, room) = in_discord_channel();
    writing_echo(&mut app, &room, "");
    let effects = app.dispatch(Action::SetDraft("secret".into()));
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::SaveDraft { .. }))),
        "nothing on disk"
    );
    assert!(app.state.drafts.values().all(String::is_empty));
    app.dispatch(Action::Schedule(ScheduleAction::Open));
    let dialog = app.state.scheduled.dialog.as_ref().expect("the dialog");
    assert_eq!(dialog.text, "");
}

/// "/ping" went in the option being written.
#[test]
fn use_command_takes_the_place_of_the_command_being_written() {
    let (mut app, room) = in_discord_channel();
    writing_echo(&mut app, &room, "hi");
    app.dispatch(Action::SlashQuery("ping".into()));
    assert!(app.state.command_draft().is_none());
    assert_eq!(app.state.draft(), "/ping");
    assert_eq!(app.state.slash_query(), Some("ping"));
}

/// The options to add list on their own once nothing is missing: one Escape
/// closed them and threw the filled command away.
#[test]
fn escape_closes_the_options_to_add_before_the_command() {
    let (mut app, _room) = with_book();
    let fill = |app: &mut Application| {
        app.dispatch(Action::SetDraft("/book Rome".into()));
        app.dispatch(Action::FocusCommandOption(3));
        app.dispatch(Action::SetDraft("no".into()));
        assert_eq!(app.command_rows().len(), 1);
        app.dispatch(Action::CloseCommand(false));
        assert!(app.command_rows().is_empty(), "the list is closed");
        assert_eq!(app.state.draft(), "", "with what was typed for it");
        assert!(app.state.command_draft().is_some());
    };
    fill(&mut app);
    // Typing there lists them again.
    app.dispatch(Action::SetDraft("r".into()));
    assert_eq!(app.command_rows().len(), 1);
    app.dispatch(Action::CloseCommand(false));
    assert_eq!(
        given(app.dispatch(Action::Send)),
        Some(vec![("city".into(), "Rome".into())])
    );
    fill(&mut app);
    app.dispatch(Action::CloseCommand(false));
    assert!(app.state.command_draft().is_none());
    assert_eq!(app.state.draft(), "");
}

/// A command written whole while the commands loaded, its channel left and
/// opened again, went as a message at Enter.
#[test]
fn a_draft_with_a_slash_is_read_again_as_its_channel_opens() {
    let come = |app: &mut Application| {
        app.apply(Event::CommandIndex {
            room: CHANNEL.into(),
            index: Ok(command_index()),
        });
    };
    let picked = |app: &Application| {
        let command = app.state.command_draft().expect("picked");
        assert_eq!((&*command.name, app.state.draft()), ("echo", "a song"));
    };
    // The commands come while another channel is open: they're let go, and
    // asked for again as it's back.
    let mut app = with_thread();
    app.dispatch(Action::SetDraft("/".into()));
    app.dispatch(Action::SetDraft("/echo a song".into()));
    go(&mut app, THREAD);
    come(&mut app);
    assert!(app.state.app_commands.index(CHANNEL).is_none());
    go(&mut app, CHANNEL);
    assert!(app.state.app_commands.loading(CHANNEL));
    come(&mut app);
    picked(&app);
    // They come once it's back, Enter waiting for them.
    let mut app = with_thread();
    app.dispatch(Action::SetDraft("/".into()));
    app.dispatch(Action::SetDraft("/echo a song".into()));
    go(&mut app, THREAD);
    go(&mut app, CHANNEL);
    assert!(sent(app.dispatch(Action::Send)).is_none());
    come(&mut app);
    picked(&app);
    // Kept on disk since the last start.
    let mut app = with_thread();
    app.apply(Event::Draft {
        room: CHANNEL.into(),
        body: "/echo a song".into(),
    });
    assert!(app.state.app_commands.loading(CHANNEL));
    assert!(sent(app.dispatch(Action::Send)).is_none());
    come(&mut app);
    picked(&app);
}

/// #general open with its thread beside, `text` in the thread's composer.
fn writing_beside(text: &str) -> Application {
    let mut app = with_thread();
    app.dispatch(Action::OpenAside(THREAD.into()));
    app.apply(Event::Timeline {
        room: THREAD.into(),
        messages: timeline(vec![]),
    });
    app.dispatch(Action::SetAsideDraft(text.into()));
    app
}

/// The command run among `effects`: its room and its options.
fn ran_in(effects: Vec<Effect>) -> Option<(String, serde_json::Value)> {
    effects.into_iter().find_map(|effect| match effect {
        Effect::Backend(Command::Discord(DiscordCommand::RunCommand(run))) => {
            Some((run.room, run.options))
        }
        _ => None,
    })
}

/// The rooms whose commands `effects` ask for.
fn asks_for_commands(effects: &[Effect]) -> Vec<&str> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::CommandIndex { room })) => {
                Some(room.as_str())
            }
            _ => None,
        })
        .collect()
}

/// The commands of `room` come.
fn commands_come(app: &mut Application, room: &str) {
    app.apply(Event::CommandIndex {
        room: room.into(),
        index: Ok(command_index()),
    });
}

fn beside(action: Action) -> Action {
    Action::CommandBeside(Box::new(action))
}

/// The thread beside and its channel each write a command of their own, from
/// their own list, and each runs in its own room.
#[test]
fn a_command_beside_runs_in_its_thread_and_the_channel_keeps_its_own() {
    let mut app = writing_beside("");
    // Both lists load at once: neither takes the other's answer away.
    let effects = app.dispatch(Action::SetDraft("/".into()));
    assert_eq!(asks_for_commands(&effects), [CHANNEL]);
    let effects = app.dispatch(Action::SetAsideDraft("/".into()));
    assert_eq!(asks_for_commands(&effects), [THREAD]);
    commands_come(&mut app, CHANNEL);
    assert!(app.state.app_commands.loading(THREAD));
    commands_come(&mut app, THREAD);
    assert!(app.state.app_commands.index(CHANNEL).is_some(), "kept");
    app.dispatch(Action::SetDraft("/pi".into()));
    app.dispatch(Action::SetAsideDraft("/ech".into()));
    assert_eq!(app.state.slash_query(), Some("pi"));
    assert_eq!(app.state.slash_query_in(THREAD), Some("ech"));
    assert_eq!(app.command_rows()[0].name, "ping");
    assert_eq!(app.command_rows_in(THREAD)[0].name, "echo");
    // Escape in the thread's closes its list alone.
    app.dispatch(beside(Action::CloseCommand(false)));
    assert_eq!(app.state.slash_query_in(THREAD), None);
    assert_eq!(app.state.slash_query(), Some("pi"));
    app.dispatch(Action::SetAsideDraft(String::new()));
    app.dispatch(Action::SetAsideDraft("/ech".into()));
    // A command in each, with its own text.
    app.dispatch(Action::SetDraft("/echo here".into()));
    app.dispatch(beside(Action::PickCommand(0)));
    app.dispatch(Action::SetAsideDraft("there".into()));
    assert_eq!(app.state.draft(), "here");
    assert_eq!(app.state.aside_draft(), "there");
    assert_eq!(app.state.draft_in(THREAD), "", "no draft of the thread's");
    app.dispatch(beside(Action::FocusCommandOption(1)));
    app.dispatch(beside(Action::SetCommandOption {
        index: 1,
        value: "2".into(),
    }));
    let focused = |app: &Application, room: &str| {
        let command = app.state.command_draft_in(room).expect("written");
        (command.focused, command.options[1].text.clone())
    };
    assert_eq!(focused(&app, THREAD), (1, "2".to_owned()));
    assert_eq!(focused(&app, CHANNEL), (0, String::new()));
    // Enter beside runs it in the thread; Undo Send holds none.
    let (room, options) = ran_in(app.dispatch(Action::Sendguard(SendguardAct::HoldAside(
        std::time::SystemTime::now() + std::time::Duration::from_secs(5),
    ))))
    .expect("it ran");
    assert!(app.sendguard_held().is_empty());
    assert_eq!(room, THREAD);
    assert_eq!(options[0]["value"], "there");
    assert_eq!(options[1]["value"], 2);
    assert!(app.state.command_draft_in(THREAD).is_none());
    // It shows as sending among the thread's messages alone.
    let sending = |messages: &[Arc<ChatMessage>]| {
        let mut rows = messages.iter();
        rows.any(|message| message.item.starts_with("c:"))
    };
    let aside = app.state.aside.as_ref().expect("beside");
    assert!(sending(&aside.messages));
    assert!(!sending(&app.state.messages));
    // A timeline that comes keeps the row.
    app.apply(Event::Timeline {
        room: THREAD.into(),
        messages: timeline(vec![message("d:1", false)]),
    });
    let aside = app.state.aside.as_ref().expect("beside");
    assert!(sending(&aside.messages));
    assert_eq!(aside.messages.len(), 2);
    // The channel's own command is as it was, and runs there.
    assert_eq!(app.state.draft(), "here");
    let (room, options) = ran_in(app.dispatch(Action::Send)).expect("it ran");
    assert_eq!(room, CHANNEL);
    assert_eq!(options[0]["value"], "here");
}

/// A command half written beside waits with its thread, closed or opened in
/// full.
#[test]
fn a_command_beside_waits_with_its_thread() {
    let mut app = writing_beside("/");
    commands_come(&mut app, THREAD);
    app.dispatch(Action::SetAsideDraft("/echo secret".into()));
    app.dispatch(Action::CloseAside);
    assert_eq!(app.state.aside_draft(), "");
    assert_eq!(app.state.draft(), "", "none of the channel's");
    app.dispatch(Action::OpenAside(THREAD.into()));
    assert_eq!(app.state.aside_draft(), "secret");
    app.dispatch(Action::ExpandAside);
    assert_eq!(app.state.selected.as_deref(), Some(THREAD));
    let command = app.state.command_draft().expect("still written");
    assert_eq!((&*command.name, app.state.draft()), ("echo", "secret"));
}

/// Put whole in the composer beside before its commands came, a command was
/// posted for all to read: it waits for them, and is picked as they come.
#[test]
fn a_command_put_whole_beside_waits_for_the_commands() {
    let mut app = writing_beside("");
    let effects = app.dispatch(Action::SetAsideDraft("/echo secret".into()));
    assert_eq!(asks_for_commands(&effects), [THREAD]);
    let effects = app.dispatch(Action::SendAside);
    assert!(asks_for_commands(&effects).is_empty() && sent(effects).is_none());
    commands_come(&mut app, THREAD);
    let command = app.state.command_draft_in(THREAD).expect("picked");
    assert_eq!(
        (&*command.name, app.state.aside_draft()),
        ("echo", "secret")
    );
    assert!(app.state.command_draft().is_none());
    // A draft kept with its `/` is read again as its thread shows beside.
    let mut app = with_thread();
    app.dispatch(Action::KeepDraft {
        room: THREAD.into(),
        body: "/echo secret".into(),
    });
    let effects = app.dispatch(Action::OpenAside(THREAD.into()));
    assert_eq!(asks_for_commands(&effects), [THREAD]);
    commands_come(&mut app, THREAD);
    assert!(app.state.command_draft_in(THREAD).is_some());
}

/// The same in the channel's own composer: put whole there before its
/// commands came, a command was posted for all to read.
#[test]
fn a_command_put_whole_in_the_channel_waits_for_the_commands() {
    let (mut app, room) = in_discord_channel();
    let effects = app.dispatch(Action::SetDraft("/echo secret".into()));
    assert_eq!(asks_for_commands(&effects), [CHANNEL]);
    assert!(app.dispatch(Action::Send).is_empty());
    commands_come(&mut app, &room);
    let command = app.state.command_draft().expect("picked");
    assert_eq!((&*command.name, app.state.draft()), ("echo", "secret"));

    // What names no command goes once they're here, a path at once.
    let (mut app, room) = in_discord_channel();
    app.dispatch(Action::SetDraft("/nothing here".into()));
    assert!(app.dispatch(Action::Send).is_empty());
    commands_come(&mut app, &room);
    let (body, _) = sent(app.dispatch(Action::Send)).expect("no command");
    assert_eq!(body, "/nothing here");
    let (mut app, _room) = in_discord_channel();
    app.dispatch(Action::SetDraft("/etc/hosts is wrong".into()));
    assert!(sent(app.dispatch(Action::Send)).is_some(), "a path");
}

/// With a room's commands gone and not on their way, Enter on `/ping`
/// posted it for all to read: it asks for them, in either composer.
#[test]
fn enter_asks_for_commands_that_went() {
    let mut app = writing_beside("/ping");
    app.dispatch(Action::SetDraft("/ping".into()));
    app.state.app_commands = Default::default();
    let effects = app.dispatch(Action::Send);
    assert_eq!(asks_for_commands(&effects), [CHANNEL]);
    assert!(sent(effects).is_none());
    let effects = app.dispatch(Action::SendAside);
    assert_eq!(asks_for_commands(&effects), [THREAD]);
    assert!(sent(effects).is_none());
    // Discord refuses them: the text isn't held for ever.
    app.apply(Event::CommandIndex {
        room: CHANNEL.into(),
        index: Err("no".into()),
    });
    let (body, _) = sent(app.dispatch(Action::Send)).expect("sent");
    assert_eq!(body, "/ping");
    // Nor is anything asked for offline.
    app.state.app_commands = Default::default();
    app.state.discord_online = false;
    assert!(asks_for_commands(&app.dispatch(Action::SendAside)).is_empty());
}

/// Discord says the server's commands changed while both lists are open:
/// each is asked for again.
#[test]
fn both_open_lists_are_asked_for_again_as_the_commands_change() {
    let mut app = writing_beside("/ping");
    commands_come(&mut app, THREAD);
    app.dispatch(Action::SetDraft("/ping".into()));
    commands_come(&mut app, CHANNEL);
    let effects = app.apply(Event::CommandIndexChanged {
        guild: Some("10".into()),
    });
    let mut asked = asks_for_commands(&effects);
    asked.sort_unstable();
    assert_eq!(asked, [CHANNEL, THREAD]);
    assert!(sent(app.dispatch(Action::SendAside)).is_none());
}

/// The commands of a room that shows no more, coming late, threw out those
/// of one on screen.
#[test]
fn late_commands_of_a_closed_room_leave_those_shown() {
    let mut app = writing_beside("/");
    commands_come(&mut app, THREAD);
    app.dispatch(Action::SetDraft("/".into()));
    commands_come(&mut app, CHANNEL);
    let closed = "discord:10:99";
    assert!(app.ask_commands_in(closed).is_some());
    commands_come(&mut app, closed);
    let commands = &app.state.app_commands;
    assert!(commands.index(CHANNEL).is_some() && commands.index(THREAD).is_some());
    assert!(commands.index(closed).is_none());
}

/// A new thread's first message goes as its timeline comes; one that may be
/// an app's command waits there for the thread's commands instead.
#[test]
fn a_new_threads_first_message_goes_unless_it_may_be_a_command() {
    let start = |first: &str| {
        let mut app = with_thread();
        let mut form = super::threads::starting_thread(first);
        form.room = CHANNEL.into();
        app.state.new_thread = Some(form);
        let effects = app.apply(Event::ThreadStarted {
            room: CHANNEL.into(),
            result: Ok(THREAD.into()),
        });
        assert!(asks_for_commands(&effects).is_empty(), "not read yet");
        let effects = app.apply(Event::Timeline {
            room: THREAD.into(),
            messages: timeline(vec![]),
        });
        (app, effects)
    };
    let (_app, effects) = start("Hello");
    assert_eq!(sent(effects).expect("sent").0, "Hello");
    let (_app, effects) = start("/shrug hi");
    assert_eq!(sent(effects).expect("sent").0, r"hi ¯\_(ツ)_/¯");

    let (mut app, effects) = start("/echo hi");
    assert_eq!(asks_for_commands(&effects), [THREAD]);
    assert!(sent(effects).is_none());
    commands_come(&mut app, THREAD);
    let command = app.state.command_draft_in(THREAD).expect("picked");
    assert_eq!((&*command.name, app.state.aside_draft()), ("echo", "hi"));
}

/// What only looks like a command goes: a path at once, a word no command
/// has once they're here, and a built-in command as its message.
#[test]
fn text_with_a_slash_goes_beside_when_it_is_no_command() {
    let mut app = writing_beside("/etc/hosts is wrong");
    let (body, _) = sent(app.dispatch(Action::SendAside)).expect("a path");
    assert_eq!(body, "/etc/hosts is wrong");

    let mut app = writing_beside("/shrug hi");
    let (body, _) = sent(app.dispatch(Action::SendAside)).expect("a built-in one");
    assert_eq!(body, r"hi ¯\_(ツ)_/¯");

    let mut app = writing_beside("/nothing here");
    assert!(sent(app.dispatch(Action::SendAside)).is_none());
    commands_come(&mut app, THREAD);
    let (body, _) = sent(app.dispatch(Action::SendAside)).expect("no command");
    assert_eq!(body, "/nothing here");
}

/// In #general, "See you there" waiting as a message behind `/echo hi`.
fn with_a_message_behind() -> (Application, String) {
    let (mut app, room) = in_discord_channel();
    writing_echo(&mut app, &room, "hi");
    app.dispatch(Action::KeepDraft {
        room: room.clone(),
        body: "See you there".into(),
    });
    assert_eq!(app.state.draft(), "hi");
    (app, room)
}

fn saved(effects: &[Effect]) -> Option<&str> {
    effects.iter().rev().find_map(|effect| match effect {
        Effect::Backend(Command::SaveDraft { body, .. }) => Some(body.as_str()),
        _ => None,
    })
}

/// Use Command in place of a command cleared the message behind it too.
#[test]
fn a_message_behind_a_command_waits_behind_the_next() {
    // Picked, run, and the message is back.
    let (mut app, _room) = with_a_message_behind();
    let effects = app.dispatch(Action::SlashQuery("ping".into()));
    assert_eq!(app.state.draft(), "/ping");
    assert_eq!(saved(&effects), Some("See you there\n/ping"), "on disk");
    let effects = app.dispatch(Action::PickCommand(0));
    assert_eq!(app.state.command_draft().expect("picked").name, "ping");
    assert_eq!(saved(&effects), Some("See you there"));
    assert!(given(app.dispatch(Action::Send)).is_some());
    assert_eq!(app.state.draft(), "See you there");
    // Deleted instead.
    let (mut app, _room) = with_a_message_behind();
    app.dispatch(Action::SlashQuery("ping".into()));
    app.dispatch(Action::SetDraft(String::new()));
    assert_eq!(app.state.draft(), "See you there");
}

/// A bot's text command went in the option of the command being written.
#[test]
fn a_bot_command_takes_the_place_of_the_command_being_written() {
    let (mut app, room) = with_a_message_behind();
    app.dispatch(Action::AskAboutMessage {
        item: String::new(),
        ask: crate::application::MessageAsk::BotCommand("!warn <@2> ".into()),
    });
    assert!(app.state.command_draft().is_some(), "asked first");
    app.dispatch(Action::AnswerAboutMessage(true));
    assert!(app.state.command_draft().is_none());
    assert_eq!(app.state.draft(), "!warn <@2> ");
    let (body, _) = sent(app.dispatch(Action::Send)).expect("sent");
    assert_eq!(body.trim_end(), "!warn <@2>");
    app.apply(Event::SendResult {
        room,
        body,
        result: Ok(()),
    });
    assert_eq!(app.state.draft(), "See you there");
}

/// An app's name finds its commands, after those whose own name fits.
#[test]
fn an_apps_name_finds_its_commands() {
    let (mut app, _room) = with_book();
    let names = |app: &Application| -> Vec<String> {
        app.command_rows().into_iter().map(|row| row.name).collect()
    };
    app.dispatch(Action::SetDraft("/agen".into()));
    assert_eq!(names(&app), ["book"]);
    app.dispatch(Action::SetDraft("/t".into()));
    assert!(!names(&app).contains(&"book".to_owned()), "one letter");
    // "tr" is only the app's.
    app.dispatch(Action::SetDraft("/tr".into()));
    assert_eq!(names(&app), ["book"]);
}

/// The uses made here come back at the next start, for the same account.
#[test]
fn the_uses_made_here_come_back() {
    let (mut app, _room) = with_book();
    app.dispatch(Action::SetDraft("/book Rome".into()));
    app.dispatch(Action::Send);
    let kept = app.commands_used_here().to_vec();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].0, "508");
    let (mut next, _room) = with_book();
    assert_eq!(next.command_rows()[0].section, "500");
    next.restore_commands_used(&kept);
    assert_eq!(next.command_rows()[0].section, FREQUENT_SECTION);
    assert_eq!(next.commands_used_here(), kept);
}

/// What a command was used with is asked once, and again only after it
/// failed; a channel shows by its name.
#[test]
fn what_a_command_was_used_with_is_asked_once() {
    let (mut app, _room) = in_discord_channel();
    let asks = |app: &mut Application| {
        let effects = app.dispatch(Action::AskUsedOptions("d:5".into()));
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Backend(Command::UsedOptions { .. })))
    };
    assert!(app.state.used_options("d:5").is_none());
    assert!(asks(&mut app));
    assert_eq!(app.state.used_options("d:5"), Some(&None));
    assert!(!asks(&mut app), "on its way");
    app.apply(Event::UsedOptions {
        item: "d:5".into(),
        result: Err("no".into()),
    });
    assert!(asks(&mut app), "it failed");
    app.apply(Event::UsedOptions {
        item: "d:5".into(),
        result: Ok(vec![("who".into(), "@Bob".into())]),
    });
    assert!(!asks(&mut app));
    let used = app.state.used_options("d:5").expect("kept");
    assert_eq!(*used, Some(Ok(vec![("who".into(), "@Bob".into())])));
}

/// A command chosen in the App Launcher, over a message being written,
/// erased it, on disk too.
#[test]
fn a_command_from_the_launcher_keeps_the_message_being_written() {
    let (mut app, room) = in_discord_channel();
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room: room.clone(),
        index: Ok(command_index()),
    });
    let ping = app
        .slash_commands(&room, "ping")
        .into_iter()
        .next()
        .expect("the command");
    app.dispatch(Action::SetDraft("hello everyone".into()));
    let effects = app.dispatch(Action::LaunchCommand(ping));
    assert!(app.state.command_draft().is_some());
    assert!(!effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::SaveDraft { body, .. }) if body.is_empty()
    )));
    app.dispatch(Action::CloseCommand(true));
    assert!(app.state.command_draft().is_none());
    assert_eq!(app.state.draft(), "hello everyone");
}

/// A custom menu's text that starts with a slash but is no command took the
/// files waiting in the message box with it.
#[test]
fn words_with_a_slash_leave_the_composers_files_and_reply() {
    let (mut app, room) = in_discord_channel();
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room: room.clone(),
        index: Ok(command_index()),
    });
    app.dispatch(Action::SetDraft(String::new()));
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    app.dispatch(Action::Stage(vec![file.into()]));
    let staged = app.state.staged[&room].len();
    let effects = app.dispatch(Action::SendSlash {
        text: "/notacommand".into(),
        reply: None,
    });
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Backend(Command::Send { files, .. }) if files.is_empty()
    )));
    assert_eq!(app.state.staged[&room].len(), staged);
}
