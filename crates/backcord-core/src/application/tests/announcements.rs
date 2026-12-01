//! Discord's announcement channels: Publish's question and Follow's dialog.

use super::*;
use backcord_discord::ready::permission;

const NEWS: &str = "discord:10:12";

/// #news as an announcement channel, with Mods (hers) given `bits`.
fn announcements(bits: u64) -> Application {
    let mut app = discord_server();
    change_server(&mut app, |server| {
        for channel in &mut server.text_channels {
            channel.announcement = channel.id == "12";
        }
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 2,
                                "permissions": bits.to_string()}),
        );
    });
    app
}

#[test]
fn follow_offers_the_channels_this_account_manages_webhooks_in() {
    let mut app = announcements(permission::KICK_MEMBERS);
    assert!(app.is_announcement(NEWS) && !app.is_announcement("discord:10:11"));
    app.dispatch(Action::Follow(FollowAction::Open("discord:10:11".into())));
    assert!(app.state.follow.is_none(), "not an announcement channel");
    app.dispatch(Action::Follow(FollowAction::Open(NEWS.into())));
    assert_eq!(app.state.follow.as_ref().unwrap().name, "news");
    assert!(app.follow_servers().is_empty(), "no webhooks anywhere");
    app.dispatch(Action::Follow(FollowAction::Server("discord:10".into())));
    assert!(app.state.follow.as_ref().unwrap().server.is_none());

    let mut app = announcements(permission::MANAGE_WEBHOOKS);
    app.dispatch(Action::Follow(FollowAction::Open(NEWS.into())));
    let servers = app.follow_servers();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].id, "discord:10");
    assert!(
        app.follow_channels("discord:10")
            .iter()
            .any(|channel| channel.id == "discord:10:11")
    );
    assert!(
        app.dispatch(Action::Follow(FollowAction::Confirm))
            .is_empty(),
        "nothing chosen"
    );
    app.dispatch(Action::Follow(FollowAction::Server("discord:10".into())));
    app.dispatch(Action::Follow(FollowAction::Channel(
        "discord:10:99".into(),
    )));
    assert!(
        app.state.follow.as_ref().unwrap().into.is_none(),
        "not offered"
    );
    app.dispatch(Action::Follow(FollowAction::Channel(
        "discord:10:11".into(),
    )));
    assert!(matches!(
        app.dispatch(Action::Follow(FollowAction::Confirm)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::FollowAnnouncements { room, into }))]
            if room == NEWS && into == "discord:10:11"
    ));
    app.dispatch(Action::Follow(FollowAction::Close));
    assert!(app.state.follow.is_some(), "waits for Discord");
    app.apply(Event::FollowedAnnouncements(Err("Too many".into())));
    assert_eq!(
        app.state.follow.as_ref().unwrap().error.as_deref(),
        Some("Too many")
    );
    app.dispatch(Action::Follow(FollowAction::Confirm));
    app.apply(Event::FollowedAnnouncements(Ok(())));
    assert!(app.state.follow.as_ref().unwrap().followed);
    app.dispatch(Action::Follow(FollowAction::Close));
    assert!(app.state.follow.is_none());
}

#[test]
fn publish_asks_then_sends_the_message_id_and_closes_once_published() {
    let mut app = announcements(permission::MANAGE_MESSAGES);
    app.dispatch(Action::Publish(PublishAction::Ask("d:500".into())));
    assert!(app.state.publish.is_none(), "no such message");
    app.state.publish = Some(PublishDialog {
        item: "d:500".into(),
        room: NEWS.into(),
        sending: false,
        error: None,
    });
    assert!(matches!(
        app.dispatch(Action::Publish(PublishAction::Confirm)).as_slice(),
        [Effect::Backend(Command::Discord(DiscordCommand::Publish { room, message }))]
            if room == NEWS && message == "500"
    ));
    assert!(
        app.dispatch(Action::Publish(PublishAction::Confirm))
            .is_empty(),
        "once"
    );
    app.apply(Event::Published(Err("Sorry, something went wrong.".into())));
    assert!(app.state.publish.as_ref().unwrap().error.is_some());
    app.dispatch(Action::Publish(PublishAction::Confirm));
    app.apply(Event::Published(Ok(())));
    assert!(app.state.publish.is_none());
}
