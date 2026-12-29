//! Reply Chain: followed back through what's loaded, then asked of Discord
//! one at a time.

use super::*;
use crate::application::{ChainTop, ReplyChainInput};

const ROOM: &str = "discord:10:11";

fn answers(item: &str, to: Option<&str>) -> ChatMessage {
    ChatMessage {
        reply: to.map(|to| chat::Reply {
            author: "Bob".into(),
            avatar: None,
            body: String::new(),
            emoji: Vec::new(),
            item: (!to.is_empty()).then(|| to.to_owned()),
            color: None,
            tag: None,
        }),
        ..message(item, false)
    }
}

fn opened(messages: Vec<ChatMessage>) -> Application {
    let mut app = discord_server();
    app.state.discord_online = true;
    app.dispatch(Action::Open(ROOM.into()));
    app.apply(Event::Timeline {
        room: ROOM.into(),
        messages: messages.into_iter().map(Arc::new).collect(),
    });
    app
}

fn asked(effects: &[Effect]) -> Vec<String> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Backend(Command::Discord(DiscordCommand::LinkedMessage { room, id })) => {
                assert_eq!(room, ROOM);
                Some(id.clone())
            }
            _ => None,
        })
        .collect()
}

fn came(app: &mut Application, id: u64, to: Option<&str>) -> Vec<String> {
    let found = answers(&format!("d:{id}"), to);
    asked(&app.apply(Event::LinkedMessage {
        id: id.to_string(),
        result: Ok(Some(Box::new(found))),
    }))
}

fn shown(app: &Application) -> Vec<&str> {
    let chain = app.state.reply_chain.as_ref().expect("a chain");
    chain
        .messages()
        .map(|message| message.item.as_str())
        .collect()
}

fn top(app: &Application) -> &ChainTop {
    &app.state.reply_chain.as_ref().expect("a chain").top
}

fn open(app: &mut Application, item: &str) -> Vec<String> {
    asked(&app.dispatch(Action::ReplyChain(ReplyChainInput::Open(item.into()))))
}

#[test]
fn a_chain_is_followed_through_what_is_loaded_then_asked_for_one_at_a_time() {
    let mut app = opened(vec![
        answers("d:500", Some("d:400")),
        answers("d:510", None),
        answers("d:520", Some("d:500")),
        answers("d:530", Some("d:520")),
        answers("d:540", Some("d:510")),
        answers("d:550", Some("d:530")),
    ]);
    assert_eq!(open(&mut app, "d:520"), ["400"], "the first not loaded");
    assert_eq!(shown(&app), ["d:500", "d:520", "d:530", "d:550"]);
    assert_eq!(*top(&app), ChainTop::Loading("400".into()));
    assert_eq!(came(&mut app, 400, Some("d:300")), ["300"], "then the next");
    assert!(came(&mut app, 300, None).is_empty());
    assert_eq!(*top(&app), ChainTop::Start);
    let whole = ["d:300", "d:400", "d:500", "d:520", "d:530", "d:550"];
    assert_eq!(shown(&app), whole);
    // It comes again with its pictures: in its place, and asks nothing.
    assert!(came(&mut app, 400, Some("d:300")).is_empty());
    assert_eq!(shown(&app), whole);
    // An answer written meanwhile joins it.
    let mut messages: Vec<_> = app.state.messages.iter().cloned().collect();
    messages.push(Arc::new(answers("d:560", Some("d:520"))));
    app.apply(Event::Timeline {
        room: ROOM.into(),
        messages,
    });
    assert_eq!(shown(&app).last(), Some(&"d:560"));
    // Another conversation has none.
    app.dispatch(Action::Open("discord:10:12".into()));
    assert!(app.state.reply_chain.is_none());
}

#[test]
fn a_long_chain_waits_to_be_told_to_go_on() {
    let mut app = opened(vec![answers("d:1000", Some("d:999"))]);
    let mut next = open(&mut app, "d:1000");
    let mut count = 0;
    while let [id] = &next[..] {
        count += 1;
        assert!(count <= 50, "no more than the cap");
        let id: u64 = id.parse().unwrap();
        next = came(&mut app, id, Some(&format!("d:{}", id - 1)));
    }
    assert_eq!((count, top(&app)), (50, &ChainTop::More));
    let more = app.dispatch(Action::ReplyChain(ReplyChainInput::More));
    assert_eq!(asked(&more), ["949"]);
}

#[test]
fn what_is_gone_or_did_not_come_says_so() {
    let mut app = opened(vec![
        answers("d:500", Some("")),
        answers("d:510", Some("d:400")),
    ]);
    assert!(open(&mut app, "d:500").is_empty());
    assert_eq!(*top(&app), ChainTop::Gone);
    assert_eq!(open(&mut app, "d:510"), ["400"]);
    app.apply(Event::LinkedMessage {
        id: "400".into(),
        result: Err("Missing Access".into()),
    });
    assert_eq!(*top(&app), ChainTop::Failed);
    let again = app.dispatch(Action::ReplyChain(ReplyChainInput::More));
    assert_eq!(asked(&again), ["400"]);
    app.apply(Event::LinkedMessage {
        id: "400".into(),
        result: Ok(None),
    });
    assert_eq!(*top(&app), ChainTop::Gone);
    app.dispatch(Action::ReplyChain(ReplyChainInput::Close));
    assert!(app.state.reply_chain.is_none());
}
