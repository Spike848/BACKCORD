//! Saved replies with blanks (`crate::saved_replies`) as they're sent: from
//! the composer, from a notification, and from the `/` list.

use super::{composer_extras::discord_channel, *};
use crate::compose_plus::{Config, parse_commands, set};

fn replies(written: &str, blanks: bool) {
    set(Config {
        commands: parse_commands(written),
        blanks,
        ..Config::default()
    });
}

fn body(effects: Vec<Effect>) -> String {
    let Command::Send { body, .. } = send_command(effects) else {
        unreachable!()
    };
    body
}

#[test]
fn a_saved_reply_goes_once_its_blanks_are_filled() {
    let mut app = discord_channel();
    replies("ship = Hi {who}, {what} is on its way", true);
    app.dispatch(Action::SetDraft("/ship Ann".into()));
    assert!(app.dispatch(Action::Send).is_empty());
    assert_eq!(
        app.state.notice.as_deref(),
        Some("Fill in {what} first, or delete it.")
    );
    assert_eq!(app.state.draft(), "/ship Ann", "what's written stays");
    app.dispatch(Action::SetDraft("/ship Ann | your parcel".into()));
    assert_eq!(
        body(app.dispatch(Action::Send)),
        "Hi Ann, your parcel is on its way"
    );
    app.state.sending = None;
    // With the switch off, all of it goes as it always did.
    replies("ship = Hi {who}", false);
    app.dispatch(Action::SetDraft("/ship Ann".into()));
    assert_eq!(body(app.dispatch(Action::Send)), "Hi {who} Ann");
    set(Config::default());
}

#[test]
fn a_saved_reply_isnt_scheduled_with_a_blank_open() {
    let mut app = discord_channel();
    replies("ship = Hi {who}", true);
    app.dispatch(Action::SetDraft("/ship".into()));
    app.dispatch(Action::Schedule(ScheduleAction::Open));
    app.dispatch(Action::Schedule(ScheduleAction::Set));
    let dialog = app.state.scheduled.dialog.as_ref().expect("still open");
    assert_eq!(dialog.error, Some(crate::saved_replies::UNFILLED));
    app.dispatch(Action::Schedule(ScheduleAction::Text("/ship Ann".into())));
    app.dispatch(Action::Schedule(ScheduleAction::Set));
    assert!(app.state.scheduled.dialog.is_none(), "it's scheduled");
    set(Config::default());
}

/// From a notification there's no composer to fill it in: it says so there,
/// rather than vanishing.
#[test]
fn a_saved_reply_from_a_notification_says_what_it_misses() {
    let mut app = discord_channel();
    replies("ship = Hi {who}", true);
    let room = app.state.selected.clone().expect("a channel open");
    let reply = |text: &str| Action::ReplyFromNotification {
        room: room.clone(),
        text: text.into(),
    };
    let effects = app.dispatch(reply("/ship"));
    assert!(matches!(effects.as_slice(), [Effect::Notify(_)]));
    assert!(app.state.notice.is_some());
    assert_eq!(body(app.dispatch(reply("/ship Ann"))), "Hi Ann");
    set(Config::default());
}

#[test]
fn whom_a_reply_answers_the_channel_and_the_day_fill_themselves() {
    let mut app = discord_channel();
    replies("hi = {name} in {channel}: {date} {me}", true);
    app.state.account_name = None;
    let room = app.state.selected.clone().expect("a channel open");
    let filled = app.saved_reply(&room, "/hi").expect("a saved reply");
    assert_eq!(filled.open, ["name", "me"]);
    assert!(filled.text.contains("{name} in general: <t:"));
    app.dispatch(Action::Reply("d:5".into()));
    app.state.account_name = Some("Alice".into());
    let filled = app.saved_reply(&room, "/hi").expect("a saved reply");
    assert!(filled.open.is_empty(), "{filled:?}");
    assert!(filled.text.ends_with(":d> Alice"));
    // Discord's own command of that name goes first.
    replies("shrug = Hi {who}", true);
    assert!(app.saved_reply(&room, "/shrug").is_none());
    set(Config::default());
}

#[test]
fn the_slash_list_offers_saved_replies_last_while_their_blanks_are_on() {
    let mut app = discord_channel();
    let room = app.state.selected.clone().expect("a channel open");
    let saved = |app: &Application| -> Vec<(String, String)> {
        app.command_rows()
            .into_iter()
            .filter(|row| row.saved)
            .map(|row| (row.section, row.name))
            .collect()
    };
    let written = "ship = Hi {who}; brb = Back soon; sig = -- {text}; me = no";
    replies(written, false);
    app.dispatch(Action::SetDraft("/".into()));
    app.apply(Event::CommandIndex {
        room: room.clone(),
        index: Ok(Arc::new(crate::chat::CommandIndex::parse(
            &serde_json::json!({"applications": [], "application_commands": []}),
            false,
        ))),
    });
    assert!(saved(&app).is_empty(), "off");
    replies(written, true);
    let listed = |name: &str| (SAVED_SECTION.to_owned(), name.to_owned());
    assert_eq!(saved(&app), [listed("ship"), listed("brb"), listed("sig")]);
    assert!(app.command_rows().last().is_some_and(|row| row.saved));
    for (typed, drafted) in [
        ("/ship", "Hi {who}"),
        ("/brb", "Back soon"),
        ("/sig", "/sig "),
    ] {
        app.dispatch(Action::SetDraft(typed.into()));
        let rows = app.command_rows();
        let at = rows.iter().position(|row| row.saved).expect("offered");
        app.dispatch(Action::PickCommand(at));
        assert_eq!(app.state.draft_in(&room), drafted);
        assert!(app.state.slash_query_in(&room).is_none(), "the list closes");
    }
    set(Config::default());
}
