//! Reporting a message or a person: the rows that offer it, and the
//! dialog walking the menu Discord sent, to the report sent and what more
//! the success offers.

use std::sync::Arc;

use backcord_core::{
    application::{Action, Navigation},
    chat::{
        ChatMessage, Command, DiscordCommand, Event as CoreEvent, RelationshipChange, ReportAnswer,
        ReportAsk,
    },
};
use iced::Point;
use serde_json::{Value, json};

use super::{change, interact, server::discord_server, shows};
use crate::{
    app::{App, Message},
    menus::{Event as MenuEvent, MenuAct},
};

const SERVER: &str = "discord:10";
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

/// A message menu as Discord sends one: a question, a checkbox node that
/// needs a choice, a node with a text that submits, and the success and
/// fail nodes.
fn menu() -> Value {
    let nodes = [
        node(
            1,
            "What's going on?",
            json!({
                "children": [["Abusive or harmful", 2]],
                "elements": [element("message_preview", "message_preview", Value::Null, false),
                             element("breadcrumbs", "breadcrumbs", Value::Null, false)],
            }),
        ),
        node(
            2,
            "How is it abusive?",
            json!({
                "subheader": "Select all that apply.",
                "elements": [element("kinds", "checkbox",
                    json!([["harassment", "Harassment", "Insults, bullying or threats"], ["hate", "Hate speech"]]), true),
                    element("breadcrumbs", "breadcrumbs", Value::Null, false)],
                "button": {"type": "next", "target": 5}, "is_multi_select_required": true,
            }),
        ),
        node(
            5,
            "Tell us more",
            json!({
                "elements": [element("details", "free_text",
                    json!({"title": "Anything else?", "placeholder": "Type here", "rows": 4, "character_limit": 200}), true)],
                "button": {"type": "submit", "target": null}, "report_type": "message_report",
            }),
        ),
        node(
            90,
            "Thanks for reporting",
            json!({
                "subheader": "Our Safety team reviews every report.",
                "elements": [element("success", "success", Value::Null, false),
                    element("block_users", "block_users", Value::Null, false),
                    element("ignore_users", "ignore_users", Value::Null, false),
                    element("delete_message", "delete_message", Value::Null, false)],
                "button": {"type": "done", "target": null},
            }),
        ),
        node(
            91,
            "Something went wrong",
            json!({"elements": [element("fail", "fail", Value::Null, false)],
            "button": {"type": "cancel", "target": null}}),
        ),
    ];
    json!({
        "name": "message", "variant": "3", "version": "1.0", "postback_url": "/api/reporting/message",
        "root_node_id": 1, "success_node_id": 90, "fail_node_id": 91,
        "nodes": nodes.iter().map(|node| (node["id"].to_string(), node.clone())).collect::<serde_json::Map<_, _>>(),
    })
}

/// Alice reads #general, where Bob's "d:103" and her own "d:104" are.
fn reading() -> (App, tempfile::TempDir) {
    let (mut app, folder) = discord_server(0, |_, _| {});
    app.client
        .dispatch(Action::Navigate(Navigation::Server(SERVER.into())));
    app.client.dispatch(Action::SelectRoom(GENERAL.into()));
    let said = |item: &str, own: bool, user: &str| {
        Arc::new(ChatMessage {
            item: item.into(),
            id: item.into(),
            author: if own { "Alice" } else { "Bob" }.into(),
            sender: backcord_core::discord::sender_id(user),
            body: format!("Text of {item}"),
            own,
            timestamp: 1,
            can_react: true,
            can_reply: true,
            ..Default::default()
        })
    };
    change(&mut app, |state| {
        state.messages = Arc::new(vec![said("d:103", false, "77"), said("d:104", true, "1")]);
    });
    (app, folder)
}

fn labels(app: &App) -> Vec<String> {
    app.win
        .menu
        .as_ref()
        .expect("a menu")
        .rows
        .iter()
        .map(|row| row.label.to_string())
        .collect()
}

fn reported(app: &App) -> Vec<&ReportAsk> {
    app.client
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Discord(DiscordCommand::Report(ask)) => Some(ask),
            _ => None,
        })
        .collect()
}

#[test]
fn a_message_is_reported_through_the_menu_discord_sent() {
    let (mut app, _folder) = reading();
    // Her own message isn't offered; Bob's is, in red, and opens the dialog.
    let _ = crate::menus::open_menu(&mut app, 1, Point::new(400.0, 300.0));
    assert!(!labels(&app).contains(&"Report Message".to_owned()));
    let _ = crate::menus::open_menu(&mut app, 0, Point::new(400.0, 300.0));
    let at = labels(&app)
        .iter()
        .position(|label| label == "Report Message")
        .expect("another person's message offers it");
    assert!(app.win.menu.as_ref().unwrap().rows[at].danger);
    assert_eq!(
        app.win.menu.as_ref().unwrap().rows[at].act,
        MenuAct::ReportMessage
    );
    let _ = app.update(Message::Menu(MenuEvent::Choose(at)));
    assert_eq!(reported(&app), [&ReportAsk::Menu("message".into())]);
    assert!(shows(&app, "Report Message"));
    assert!(shows(&app, "Loading…"));

    // Discord's menu is what the dialog asks.
    app.client.apply(CoreEvent::Report(ReportAnswer::Menu {
        kind: "message".into(),
        result: Ok(menu()),
    }));
    let _ = app.sync();
    assert!(shows(&app, "What's going on?"));
    assert!(shows(&app, "Text of d:103"), "the message reported, quoted");
    interact(&mut app, |ui| {
        ui.click("Abusive or harmful").expect("the choice");
    });
    assert!(shows(&app, "How is it abusive?"));
    assert!(shows(&app, "Select all that apply."));
    assert!(shows(&app, "Insults, bullying or threats"));
    assert!(shows(&app, "REPORT CATEGORY"));
    interact(&mut app, |ui| {
        ui.click("Next").expect("Next");
    });
    assert!(
        shows(&app, "Choose at least one option."),
        "the node needs a choice"
    );
    interact(&mut app, |ui| {
        ui.click("Harassment").expect("a checkbox");
        ui.click("Next").expect("Next");
    });
    assert!(shows(&app, "Tell us more"));
    assert!(shows(&app, "Anything else?"));
    assert!(shows(&app, "200 left"));
    assert!(shows(
        &app,
        "By submitting this report you confirm that it is truthful and made in good faith. Please follow our Community Guidelines and do not submit false or duplicate reports."
    ));
    interact(&mut app, |ui| {
        ui.click("Type here").expect("the text field");
        ui.typewrite("rude");
    });
    assert!(shows(&app, "196 left"));
    interact(&mut app, |ui| {
        ui.click("Submit Report").expect("Submit Report");
    });
    let [
        _,
        ReportAsk::Submit {
            postback,
            kind,
            body,
            ..
        },
    ] = reported(&app).as_slice()
    else {
        panic!("sent: {:?}", reported(&app));
    };
    assert_eq!(
        (postback.as_str(), kind.as_str()),
        ("/api/reporting/message", "message")
    );
    assert_eq!(
        *body,
        json!({
            "version": "1.0", "variant": "3", "name": "message", "language": "en",
            "breadcrumbs": [1, 2, 5],
            "elements": {"kinds": ["harassment"], "details": ["rude"]},
            "channel_id": "11", "message_id": "103",
        })
    );
    assert!(shows(&app, "Sending…"));

    // Discord took it: the success node, with what more can be done.
    app.client.apply(CoreEvent::Report(ReportAnswer::Sent {
        ask: 1,
        result: Ok(()),
    }));
    let _ = app.sync();
    assert!(shows(&app, "Thanks for reporting"));
    assert!(shows(&app, "MORE YOU CAN DO"));
    assert!(shows(&app, "Ignore Bob"));
    assert!(!shows(&app, "Delete Message"), "not hers to delete");
    interact(&mut app, |ui| {
        ui.click("Block Bob").expect("Block");
    });
    assert!(app.client.sent.iter().any(|command| matches!(
        command,
        Command::Discord(DiscordCommand::Relationship { user, change: RelationshipChange::Block, .. })
            if user == "77"
    )));
    assert!(shows(&app, "Blocked"));
    interact(&mut app, |ui| {
        ui.click("Done").expect("Done");
    });
    assert!(app.client.state().report.is_none());
}

#[test]
fn a_menu_that_did_not_come_says_so_and_escape_closes_the_dialog() {
    let (mut app, _folder) = reading();
    app.client
        .dispatch(Action::AskReportMessage("d:103".into()));
    let _ = app.sync();
    app.client.apply(CoreEvent::Report(ReportAnswer::Menu {
        kind: "message".into(),
        result: Err("Discord is busy".into()),
    }));
    let _ = app.sync();
    assert!(shows(&app, "Couldn't open the report form."));
    assert!(shows(&app, "Discord is busy"));
    let _ = app.update(Message::Key(
        iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
        Default::default(),
    ));
    assert!(app.client.state().report.is_none());
}

#[test]
fn a_persons_menu_reports_them_and_their_profiles_menu_reports_the_profile() {
    let (mut app, _folder) = reading();
    let _ = crate::person_menu::open_person_menu(
        &mut app,
        "77",
        Point::new(300.0, 200.0),
        crate::person_menu::CONTEXT_MENU,
    );
    crate::menu_folds::unfold_all(&mut app);
    assert!(
        labels(&app).contains(&"Report User".to_owned()),
        "{:?}",
        labels(&app)
    );
    assert!(!labels(&app).contains(&"Report User Profile".to_owned()));
    let at = labels(&app)
        .iter()
        .position(|label| label == "Report User")
        .unwrap();
    let _ = app.update(Message::Menu(MenuEvent::Choose(at)));
    assert_eq!(reported(&app), [&ReportAsk::Menu("user".into())]);
    assert!(shows(&app, "Report User"));
    let _ = app.update(Message::ReportDialog(crate::report::Event::Close));
    assert!(app.client.state().report.is_none());

    let _ = crate::person_menu::open_person_menu(
        &mut app,
        "77",
        Point::new(300.0, 200.0),
        crate::person_menu::PROFILE_OVERFLOW,
    );
    crate::menu_folds::unfold_all(&mut app);
    assert!(labels(&app).contains(&"Report User Profile".to_owned()));
    let at = labels(&app)
        .iter()
        .position(|label| label == "Report User Profile")
        .unwrap();
    let _ = app.update(Message::Menu(MenuEvent::Choose(at)));
    assert!(shows(&app, "Report User Profile"));
    // Herself isn't offered.
    let _ = app.update(Message::ReportDialog(crate::report::Event::Close));
    let _ = crate::person_menu::open_person_menu(
        &mut app,
        "1",
        Point::new(300.0, 200.0),
        crate::person_menu::CONTEXT_MENU,
    );
    if app.win.menu.is_some() {
        assert!(!labels(&app).contains(&"Report User".to_owned()));
    }
}
