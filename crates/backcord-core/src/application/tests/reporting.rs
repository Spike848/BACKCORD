//! Reporting a message or a person to Discord: the menu Discord sends is
//! walked as it says, and the report goes back as the menu names it.

use serde_json::{Value, json};

use super::*;
use crate::application::{
    ReportDialog, ReportElementKind, ReportInput, ReportMenu, ReportOffer, ReportProblem,
    ReportRemedy, ReportStage, ReportStep, ReportTarget,
};
use crate::chat::{ReportAnswer, ReportAsk};

const GENERAL: &str = "discord:10:11";

fn element(name: &str, kind: &str, data: Value, submit: bool) -> Value {
    json!({"name": name, "type": kind, "data": data, "should_submit_data": submit,
           "skip_if_unlocalized": false, "is_localized": true})
}

fn node(id: u32, header: &str, rest: Value) -> Value {
    let mut node = json!({"id": id, "key": header, "header": header, "subheader": null, "info": null,
        "children": [], "elements": [], "button": null, "report_type": null,
        "is_multi_select_required": false, "is_auto_submit": false});
    for (key, value) in rest.as_object().unwrap() {
        node[key] = value.clone();
    }
    node
}

/// A menu in the shape docs.discord.food gives: a question whose choices
/// lead to a checkbox node and an automatic one, a checkbox node, a
/// dropdown, and a text node that submits.
fn menu(kind: &str) -> Value {
    let nodes = [
        node(
            1,
            "What's going on?",
            json!({
                "children": [["Abusive", 2], ["Spam", 3], ["Else", 4]],
                "elements": [element(&format!("{kind}_preview"), &format!("{kind}_preview"), Value::Null, false)],
            }),
        ),
        node(
            2,
            "How?",
            json!({
                "elements": [element("kinds", "checkbox",
                    json!([["harassment", "Harassment", "Insults"], ["hate", "Hate"]]), true)],
                "button": {"type": "next", "target": 5}, "is_multi_select_required": true,
            }),
        ),
        node(
            3,
            "Spam",
            json!({
                "report_type": format!("{kind}_spam"), "is_auto_submit": true,
                "button": {"type": "submit", "target": null},
            }),
        ),
        node(
            4,
            "About",
            json!({
                "elements": [element("topic", "dropdown",
                    json!({"title": "Topic", "options": [{"value": "scam", "label": "A scam"}]}), true)],
                "button": {"type": "next", "target": 5},
            }),
        ),
        node(
            5,
            "More",
            json!({
                "elements": [element("details", "free_text",
                    json!({"title": "More", "rows": 3, "character_limit": 8, "pattern": null}), true)],
                "button": {"type": "submit", "target": null}, "report_type": format!("{kind}_report"),
            }),
        ),
        node(
            90,
            "Thanks",
            json!({
                "elements": [
                    element("success", "success", Value::Null, false),
                    element("block_users", "block_users", Value::Null, false),
                    element("ignore_users", "ignore_users", Value::Null, false),
                    element("delete_message", "delete_message", Value::Null, false),
                    element("mute_users", "mute_users", Value::Null, false),
                ],
                "button": {"type": "done", "target": null},
            }),
        ),
        node(
            91,
            "Failed",
            json!({"elements": [element("fail", "fail", Value::Null, false)],
            "button": {"type": "cancel", "target": null}}),
        ),
    ];
    json!({
        "name": kind, "variant": "3", "version": "1.0", "postback_url": format!("/api/reporting/{kind}"),
        "root_node_id": 1, "success_node_id": 90, "fail_node_id": 91,
        "nodes": nodes.iter().map(|node| (node["id"].to_string(), node.clone())).collect::<serde_json::Map<_, _>>(),
    })
}

/// Alice reads #general, where Bob's "d:103" and her own "d:104" are.
fn reading() -> Application {
    let mut app = discord_server();
    app.dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.dispatch(Action::SelectRoom(GENERAL.into()));
    app.apply(window(GENERAL, chat::Direction::Latest, true));
    let from = |item: &str, own: bool, user: &str| ChatMessage {
        sender: discord::sender_id(user),
        ..message(item, own)
    };
    app.apply(Event::Timeline {
        room: GENERAL.into(),
        messages: timeline(vec![from("d:103", false, "77"), from("d:104", true, "1")]),
    });
    app
}

fn report(app: &mut Application, input: ReportInput) -> Vec<Effect> {
    app.dispatch(Action::Report(input))
}

fn walk(app: &Application) -> &crate::application::ReportWalk {
    match &app.state.report.as_ref().expect("open").stage {
        ReportStage::Walking(walk) => walk,
        other => panic!("not walking: {other:?}"),
    }
}

fn submitted(effects: Vec<Effect>) -> Option<(String, String, Value)> {
    match <[_; 1]>::try_from(effects).ok()? {
        [
            Effect::Backend(Command::Discord(DiscordCommand::Report(ReportAsk::Submit {
                postback,
                kind,
                body,
                ..
            }))),
        ] => Some((postback, kind, body)),
        _ => None,
    }
}

fn open_message(app: &mut Application) {
    let effects = app.dispatch(Action::AskReportMessage("d:103".into()));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Report(ReportAsk::Menu(kind))))]
            if kind == "message"
    ));
    app.apply(Event::Report(ReportAnswer::Menu {
        kind: "message".into(),
        result: Ok(menu("message")),
    }));
}

#[test]
fn only_what_another_person_sent_can_be_reported() {
    let mut app = reading();
    assert!(app.state.may_report_message("d:103"));
    assert!(!app.state.may_report_message("d:104"), "her own");
    assert!(!app.state.may_report_message("d:999"), "not shown");
    assert!(
        app.dispatch(Action::AskReportMessage("d:104".into()))
            .is_empty()
    );
    assert!(app.state.report.is_none());
    assert!(app.state.may_report_user("77"));
    assert!(!app.state.may_report_user("1"), "herself");
    assert!(!app.state.may_report_user("@bob:matrix.org"), "not Discord");
    assert!(
        app.dispatch(Action::AskReportUser {
            user: "1".into(),
            profile: false
        })
        .is_empty()
    );
    assert!(
        !connected().state.may_report_message("d:103"),
        "not on Discord"
    );
}

#[test]
fn the_message_report_walks_the_menu_and_sends_what_it_names() {
    let mut app = reading();
    open_message(&mut app);
    let dialog = app.state.report.clone().unwrap();
    assert_eq!(dialog.name, "Bob");
    assert_eq!(walk(&app).path, [1]);
    assert_eq!(walk(&app).node().unwrap().header, "What's going on?");

    // Abusive: a checkbox node that needs a choice before it goes on.
    report(&mut app, ReportInput::Choose(0));
    assert_eq!(walk(&app).path, [1, 2]);
    assert!(report(&mut app, ReportInput::Next).is_empty());
    assert_eq!(walk(&app).problem, Some(ReportProblem::AtLeastOne));
    assert_eq!(walk(&app).path, [1, 2]);
    // A choice the node doesn't have changes nothing.
    report(
        &mut app,
        ReportInput::Toggle {
            element: "kinds".into(),
            name: "other".into(),
        },
    );
    assert!(walk(&app).answer("kinds").is_empty());
    for name in ["harassment", "hate", "hate"] {
        report(
            &mut app,
            ReportInput::Toggle {
                element: "kinds".into(),
                name: name.into(),
            },
        );
    }
    assert_eq!(walk(&app).answer("kinds"), ["harassment"]);
    report(&mut app, ReportInput::Next);
    assert_eq!(walk(&app).path, [1, 2, 5]);
    assert_eq!(walk(&app).problem, None);

    // Back drops what the node it leaves had answered.
    report(&mut app, ReportInput::Back);
    assert_eq!(walk(&app).path, [1, 2]);
    report(&mut app, ReportInput::Back);
    assert_eq!(walk(&app).path, [1]);
    assert!(walk(&app).answer("kinds").is_empty());
    assert!(report(&mut app, ReportInput::Back).is_empty());
    assert_eq!(walk(&app).path, [1], "the root stays");
    report(&mut app, ReportInput::Choose(0));
    report(
        &mut app,
        ReportInput::Toggle {
            element: "kinds".into(),
            name: "harassment".into(),
        },
    );
    report(&mut app, ReportInput::Next);

    // The text is cut to the limit the menu says, and goes in trimmed.
    report(
        &mut app,
        ReportInput::Text {
            element: "details".into(),
            text: "  too long a text".into(),
        },
    );
    assert_eq!(walk(&app).answer("details"), ["  too lo"]);
    assert!(
        report(&mut app, ReportInput::Next).is_empty(),
        "this node submits"
    );
    let (postback, kind, body) = submitted(report(&mut app, ReportInput::Submit)).expect("sent");
    assert_eq!(
        (postback.as_str(), kind.as_str()),
        ("/api/reporting/message", "message")
    );
    assert_eq!(
        body,
        json!({
            "version": "1.0", "variant": "3", "name": "message", "language": "en",
            "breadcrumbs": [1, 2, 5],
            "elements": {"kinds": ["harassment"], "details": ["too lo"]},
            "channel_id": "11", "message_id": "103",
        })
    );
    assert_eq!(walk(&app).step, ReportStep::Sending);
    assert!(report(&mut app, ReportInput::Submit).is_empty(), "once");
    assert!(
        report(&mut app, ReportInput::Back).is_empty(),
        "not while it goes"
    );

    // An earlier dialog's report going isn't this one's.
    app.apply(Event::Report(ReportAnswer::Sent {
        ask: 0,
        result: Ok(()),
    }));
    assert_eq!(walk(&app).step, ReportStep::Sending);
    // Discord takes it: the success node shows, with what more to do.
    app.apply(Event::Report(ReportAnswer::Sent {
        ask: 1,
        result: Ok(()),
    }));
    assert_eq!(walk(&app).step, ReportStep::Sent);
    assert_eq!(walk(&app).node().unwrap().header, "Thanks");
    assert_eq!(
        app.state.report_offer(ReportRemedy::Block),
        ReportOffer::Open
    );
    assert_eq!(
        app.state.report_offer(ReportRemedy::Ignore),
        ReportOffer::Open
    );
    assert_eq!(
        app.state.report_offer(ReportRemedy::DeleteMessage),
        ReportOffer::No,
        "not hers to delete"
    );
    assert!(report(&mut app, ReportInput::Remedy(ReportRemedy::DeleteMessage)).is_empty());
    let effects = report(&mut app, ReportInput::Remedy(ReportRemedy::Block));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Relationship {
            user, change: chat::RelationshipChange::Block, ..
        }))] if user == "77"
    ));
    assert_eq!(
        app.state.report_offer(ReportRemedy::Block),
        ReportOffer::Taken
    );
    assert!(
        report(&mut app, ReportInput::Remedy(ReportRemedy::Block)).is_empty(),
        "once"
    );
    report(&mut app, ReportInput::Close);
    assert!(app.state.report.is_none());
}

#[test]
fn a_node_that_submits_on_arriving_does_and_a_refusal_can_be_gone_back_from() {
    let mut app = reading();
    open_message(&mut app);
    let effects = report(&mut app, ReportInput::Choose(1));
    let (_, _, body) = submitted(effects).expect("Spam submits as it's reached");
    assert_eq!(body["breadcrumbs"], json!([1, 3]));
    assert_eq!(body["elements"], json!({}));
    app.apply(Event::Report(ReportAnswer::Sent {
        ask: 1,
        result: Err("rate limited".into()),
    }));
    assert_eq!(walk(&app).step, ReportStep::Refused);
    assert_eq!(walk(&app).node().unwrap().header, "Failed");
    assert_eq!(
        walk(&app).problem,
        Some(ReportProblem::Refused("rate limited".into()))
    );
    assert!(
        report(&mut app, ReportInput::Choose(0)).is_empty(),
        "choices wait for Back"
    );
    report(&mut app, ReportInput::Back);
    assert_eq!(walk(&app).step, ReportStep::Asking);
    assert_eq!(walk(&app).path, [1, 3]);
    // An answer that comes with nothing on its way is left.
    app.apply(Event::Report(ReportAnswer::Sent {
        ask: 1,
        result: Ok(()),
    }));
    assert_eq!(walk(&app).step, ReportStep::Asking);
}

#[test]
fn a_dropdown_must_be_answered_and_takes_only_its_options() {
    let mut app = reading();
    open_message(&mut app);
    report(&mut app, ReportInput::Choose(2));
    assert!(report(&mut app, ReportInput::Next).is_empty());
    assert_eq!(walk(&app).problem, Some(ReportProblem::Choose));
    report(
        &mut app,
        ReportInput::Pick {
            element: "topic".into(),
            value: "nothing".into(),
        },
    );
    assert!(walk(&app).answer("topic").is_empty());
    report(
        &mut app,
        ReportInput::Pick {
            element: "topic".into(),
            value: "scam".into(),
        },
    );
    report(&mut app, ReportInput::Next);
    assert_eq!(walk(&app).path, [1, 4, 5]);
    let (_, _, body) = submitted(report(&mut app, ReportInput::Submit)).unwrap();
    assert_eq!(
        body["elements"],
        json!({"topic": ["scam"]}),
        "an empty text isn't sent"
    );
}

#[test]
fn a_person_is_reported_by_their_id_and_a_menu_of_another_kind_is_not_walked() {
    let mut app = reading();
    app.apply(Event::Report(ReportAnswer::Menu {
        kind: "user".into(),
        result: Ok(menu("user")),
    }));
    assert!(app.state.report.is_none(), "no dialog, no menu");
    let effects = app.dispatch(Action::AskReportUser {
        user: "77".into(),
        profile: true,
    });
    assert!(matches!(
        effects.as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Report(ReportAsk::Menu(kind))))] if kind == "user"
    ));
    // Late: the message menu, for a person's dialog.
    app.apply(Event::Report(ReportAnswer::Menu {
        kind: "message".into(),
        result: Ok(menu("message")),
    }));
    assert_eq!(
        app.state.report.as_ref().unwrap().stage,
        ReportStage::Loading
    );
    app.apply(Event::Report(ReportAnswer::Menu {
        kind: "user".into(),
        result: Ok(menu("user")),
    }));
    let (postback, kind, body) =
        submitted(report(&mut app, ReportInput::Choose(1))).expect("spam submits on arriving");
    assert_eq!(
        (postback.as_str(), kind.as_str()),
        ("/api/reporting/user", "user")
    );
    assert_eq!(
        body,
        json!({
            "version": "1.0", "variant": "3", "name": "user", "language": "en",
            "breadcrumbs": [1, 3], "elements": {}, "user_id": "77", "reported_user_id": "77",
        })
    );
    app.apply(Event::Report(ReportAnswer::Sent {
        ask: 1,
        result: Ok(()),
    }));
    assert_eq!(
        app.state.report_offer(ReportRemedy::DeleteMessage),
        ReportOffer::No,
        "no message"
    );
    assert!(matches!(
        report(&mut app, ReportInput::Remedy(ReportRemedy::Ignore)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Relationship {
            user, change: chat::RelationshipChange::Ignore, ..
        }))] if user == "77"
    ));
}

#[test]
fn a_menu_that_did_not_come_or_cannot_be_walked_says_so() {
    let mut app = reading();
    app.dispatch(Action::AskReportUser {
        user: "77".into(),
        profile: false,
    });
    app.apply(Event::Report(ReportAnswer::Menu {
        kind: "user".into(),
        result: Err("offline".into()),
    }));
    assert_eq!(
        app.state.report.as_ref().unwrap().stage,
        ReportStage::Failed("offline".into())
    );
    assert!(report(&mut app, ReportInput::Next).is_empty());
    report(&mut app, ReportInput::Close);
    // A menu with no success node isn't one.
    let mut broken = menu("user");
    broken["nodes"].as_object_mut().unwrap().remove("90");
    assert_eq!(ReportMenu::parse(&broken), None);
    app.dispatch(Action::AskReportUser {
        user: "77".into(),
        profile: false,
    });
    app.apply(Event::Report(ReportAnswer::Menu {
        kind: "user".into(),
        result: Ok(broken),
    }));
    assert!(matches!(
        app.state.report,
        Some(ReportDialog {
            stage: ReportStage::Failed(_),
            ..
        })
    ));
}

#[test]
fn the_menu_is_read_as_discord_sends_it() {
    let parsed = ReportMenu::parse(&menu("message")).expect("a menu");
    assert_eq!((parsed.root, parsed.success, parsed.fail), (1, 90, 91));
    let abuse = parsed.node(2).unwrap();
    assert!(abuse.multi_select_required);
    let ReportElementKind::Checkbox(choices) = &abuse.elements[0].kind else {
        panic!()
    };
    assert_eq!(choices[0].label, "Harassment");
    assert_eq!(choices[0].about.as_deref(), Some("Insults"));
    assert_eq!(choices[1].about, None);
    assert!(abuse.elements[0].submit);
    assert!(parsed.node(3).unwrap().auto_submit);
    assert_eq!(
        parsed.node(5).unwrap().report_type.as_deref(),
        Some("message_report")
    );
    // Children as objects, a numeric variant and an element of a type this
    // client doesn't know are read too.
    let mut odd = menu("message");
    odd["variant"] = json!(3);
    odd["nodes"]["1"]["children"] = json!([{"name": "Spam", "target_node_id": 3}]);
    odd["nodes"]["1"]["elements"] =
        json!([element("x", "widget_of_the_future", Value::Null, true)]);
    let odd = ReportMenu::parse(&odd).unwrap();
    assert_eq!(odd.variant, "3");
    assert_eq!(odd.node(1).unwrap().children, [("Spam".to_owned(), 3)]);
    assert_eq!(
        odd.node(1).unwrap().elements[0].kind,
        ReportElementKind::Other
    );
    let _ = ReportTarget::User {
        user: String::new(),
        profile: false,
    }
    .kind();
}

#[test]
fn a_persons_menu_offers_a_report_after_blocking() {
    let app = reading();
    let choices = app.state.person_choices("77");
    let at = |choice| choices.iter().position(|offered| *offered == choice);
    assert!(
        at(MenuChoice::ReportUser) > at(MenuChoice::Block),
        "{choices:?}"
    );
    assert!(
        !app.state
            .person_choices("1")
            .contains(&MenuChoice::ReportUser),
        "not herself"
    );
}
