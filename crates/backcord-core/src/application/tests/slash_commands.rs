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
    assert_eq!(names(&app), ["echo", "config set", "config get", "ping"]);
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
    assert!(asks(&mut app, Action::PickCommand(0)));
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
