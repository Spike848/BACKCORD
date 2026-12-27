//! The small plug-ins of `chat_extras.rs`.

use backcord_core::application::{Action, Navigation};
use iced::{
    keyboard::{self, key},
    widget::Id,
};

use super::{interact, preview, shows};
use crate::{
    app::{App, Message},
    composer::COMPOSER,
    settings::{
        Event as SettingsEvent, Extra,
        chat_extras_page::{self as settings, Switch},
    },
};

fn turn_on(app: &mut App, switch: Switch) {
    app.layout.prefs.mp1_on.insert(switch.key().into(), true);
}

/// `written` typed in the composer, and Enter.
fn enter(app: &mut App, written: &str) {
    interact(app, |ui| {
        ui.click(Id::new(COMPOSER)).expect("the composer");
        ui.typewrite(written);
        ui.tap_key(keyboard::Key::Named(key::Named::Enter));
    });
}

/// Enter in the composer, as it stands.
fn enter_again(app: &mut App) {
    let _ = app.update(Message::Write(crate::composer::Event::Field(
        crate::composer::Writing::Draft,
        crate::field::Event::Send,
    )));
}

fn sent(app: &App, body: &str) -> usize {
    app.client
        .state()
        .messages
        .iter()
        .filter(|message| message.body == body)
        .count()
}

/// #general of the Discord server "Test".
fn in_general() -> (App, tempfile::TempDir) {
    let (mut app, folder) = super::server::discord_server(
        backcord_core::backcord_discord::ready::permission::ATTACH_FILES,
        |_, _| {},
    );
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    app.client.apply(backcord_core::chat::Event::Timeline {
        room: "discord:10:11".into(),
        messages: Vec::new(),
    });
    let _ = app.sync();
    (app, folder)
}

/// The switches whose state the rows of every window read (`chat_extras::set_shared`).
fn shared(switch: Switch) -> bool {
    matches!(
        switch,
        Switch::Zalgo | Switch::HideEmbedLinks | Switch::TenorGif
    )
}

#[test]
fn double_send_guard_asks_before_the_same_message_goes_twice() {
    let (mut app, _folder) = preview();
    // Off, the same text goes as often as it's sent.
    enter(&mut app, "off twice");
    enter(&mut app, "off twice");
    assert_eq!(sent(&app, "off twice"), 2);
    turn_on(&mut app, Switch::DoubleSend);
    enter(&mut app, "hello twice");
    assert_eq!(sent(&app, "hello twice"), 1);
    enter(&mut app, "hello twice");
    assert!(shows(&app, "Send it again?"));
    assert_eq!(sent(&app, "hello twice"), 1, "held back");
    // Enter over the question isn't yes: a second Enter is how it happens.
    let _ = app.update(Message::Key(
        keyboard::Key::Named(key::Named::Enter),
        keyboard::Modifiers::default(),
    ));
    assert_eq!(sent(&app, "hello twice"), 1);
    // Edit: back in the composer, as written.
    interact(&mut app, |ui| {
        ui.click("Edit").expect("Edit");
    });
    assert!(app.sendguard.ask.is_none());
    assert_eq!(app.client.state().draft(), "hello twice");
    // Asked while earlier messages are read, the list isn't taken to be at
    // its end: it hasn't moved. (Its rows all fit here, which would be.)
    app.timeline.floor = Default::default();
    app.timeline.at_end = false;
    app.timeline.from_end = 120.0;
    enter_again(&mut app);
    assert!(app.sendguard.ask.is_some(), "asked again");
    assert!(!app.timeline.at_end);
    assert_eq!(app.timeline.from_end, 120.0);
    interact(&mut app, |ui| {
        ui.click("Send Anyway").expect("Send Anyway");
    });
    assert!(app.sendguard.ask.is_none());
    assert_eq!(sent(&app, "hello twice"), 2);
    // Another text passes unasked.
    enter(&mut app, "something else");
    assert_eq!(sent(&app, "something else"), 1);
}

#[test]
fn wrong_channel_guard_asks_right_after_the_chat_changed() {
    let (mut app, _folder) = preview();
    turn_on(&mut app, Switch::WrongChannel);
    // In the chat BACKCORD opened on, nothing is asked.
    enter(&mut app, "where I was");
    assert_eq!(sent(&app, "where I was"), 1);
    let state = app.client.state();
    let other = state
        .rooms
        .iter()
        .find(|room| Some(&room.id) != state.selected.as_ref() && !room.voice && !room.direct)
        .map(|room| (room.id.clone(), room.name.clone()))
        .expect("another channel");
    app.client.dispatch(Action::SelectRoom(other.0.clone()));
    let _ = app.sync();
    assert_eq!(
        app.client.state().selected.as_deref(),
        Some(other.0.as_str())
    );
    enter(&mut app, "for the other chat");
    assert!(shows(&app, "Send it here?"));
    assert!(shows(
        &app,
        &format!(
            "You've just changed chat: this message would go to {}.",
            other.1
        )
    ));
    assert_eq!(sent(&app, "for the other chat"), 0);
    interact(&mut app, |ui| {
        ui.click("Send Anyway").expect("Send Anyway");
    });
    assert_eq!(sent(&app, "for the other chat"), 1);
    // Once a message went here, the chat is the one meant.
    enter(&mut app, "and another");
    assert_eq!(sent(&app, "and another"), 1);
}

#[test]
fn repeated_messages_fold_into_a_line_that_a_click_opens() {
    let (mut app, _folder) = preview();
    enter(&mut app, "spam spam");
    enter(&mut app, "Spam Spam");
    assert!(!shows(&app, "Repeated:"), "off");
    turn_on(&mut app, Switch::CollapseRepeats);
    assert!(shows(&app, "Repeated:"));
    interact(&mut app, |ui| {
        ui.click("Repeated:").expect("the folded line");
    });
    assert!(!shows(&app, "Repeated:"), "shown whole");
    // Another text after it isn't a repeat.
    enter(&mut app, "something new");
    assert!(!shows(&app, "Repeated:"));
}

#[test]
fn auto_spoiler_marks_the_pictures_attached_and_leaves_the_rest() {
    let (mut app, folder) = in_general();
    assert!(
        app.client.state().can_mark_spoilers(),
        "Discord has spoilers"
    );
    let file = |name: &str| {
        let path = folder.path().join(name);
        std::fs::write(&path, b"data").expect("a file");
        path
    };
    app.client.dispatch(Action::Stage(vec![file("off.png")]));
    let _ = app.sync();
    assert!(!app.client.state().staged()[0].spoiler, "off");
    turn_on(&mut app, Switch::AutoSpoiler);
    app.client.dispatch(Action::Stage(vec![
        file("cat.png"),
        file("notes.txt"),
        file("clip.mp4"),
    ]));
    let _ = app.sync();
    let marked: Vec<bool> = app
        .client
        .state()
        .staged()
        .iter()
        .map(|file| file.spoiler)
        .collect();
    assert_eq!(
        marked,
        [false, true, false, true],
        "only what was just attached"
    );
    // Its button takes the mark off, and it stays off.
    app.client.dispatch(Action::ToggleSpoiler(1));
    let _ = app.sync();
    assert!(!app.client.state().staged()[1].spoiler);
    // Every file, and only in age-restricted channels: not here.
    app.layout
        .prefs
        .mp1_on
        .insert(settings::SPOILER_ALL.into(), true);
    app.layout
        .prefs
        .mp1_text
        .insert(settings::SPOILER_WHERE.into(), "2".into());
    app.client.dispatch(Action::Stage(vec![file("more.txt")]));
    let _ = app.sync();
    assert!(!app.client.state().staged()[4].spoiler);
}

#[test]
fn embed_and_animation_commands_rewrite_what_enter_sends() {
    let (mut app, _folder) = in_general();
    // Before the backend goes: its end drops what it was asked for.
    super::server::no_app_commands(&mut app);
    app.client.gone = true;
    let send = |app: &mut App, text: &str| -> Vec<String> {
        crate::composer::replace_text(
            app,
            crate::composer::Writing::Draft,
            text.into(),
            text.chars().count(),
        );
        app.client.sent.clear();
        enter_again(app);
        app.client
            .sent
            .iter()
            .filter_map(|command| match command {
                backcord_core::chat::Command::Send { body, .. } => Some(body.clone()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        send(&mut app, "/animate one | two"),
        ["/animate one | two"],
        "off: as written"
    );
    assert!(crate::chat_extras::subscription(&app).is_none());
    turn_on(&mut app, Switch::AnimatedMessages);
    turn_on(&mut app, Switch::EmbedLinks);
    assert_eq!(
        send(&mut app, "/animate one | two | three"),
        ["one"],
        "the first frame goes"
    );
    assert!(
        crate::chat_extras::subscription(&app).is_some(),
        "the rest follow"
    );
    app.layout.prefs.mp1_text.insert(
        settings::EMBED_HOST.0.into(),
        "https://example.test/embed".into(),
    );
    let embed = send(&mut app, "/embed Hello | World")
        .pop()
        .expect("the hidden link");
    assert!(embed.starts_with("||\u{200b}||"));
    assert!(
        embed.ends_with(" https://example.test/embed?title=Hello&description=World&color=000000")
    );
}

#[test]
fn an_animation_edits_its_message_frame_by_frame() {
    let (mut app, _folder) = preview();
    turn_on(&mut app, Switch::AnimatedMessages);
    let mut text = "/animate one | two | three".to_owned();
    crate::chat_extras::rewrite(&mut app, &mut text);
    assert_eq!(text, "one");
    // A step before the message is there waits for it.
    let _ = app.update(Message::ChatExtras(crate::chat_extras::Event::Step));
    enter(&mut app, &text);
    assert_eq!(sent(&app, "one"), 1);
    let _ = app.update(Message::ChatExtras(crate::chat_extras::Event::Step));
    assert_eq!((sent(&app, "one"), sent(&app, "two")), (0, 1));
    assert!(crate::chat_extras::subscription(&app).is_some());
    let _ = app.update(Message::ChatExtras(crate::chat_extras::Event::Step));
    assert_eq!((sent(&app, "two"), sent(&app, "three")), (0, 1));
    assert!(
        crate::chat_extras::subscription(&app).is_none(),
        "its last frame ends it"
    );
    assert!(app.client.state().edit().is_none(), "no edit field opened");
    // Another plug-in's signature under the first frame: the message is
    // still found.
    let mut text = "/animate uno | due".to_owned();
    crate::chat_extras::rewrite(&mut app, &mut text);
    let signed = format!("{text} ~ signed");
    crate::chat_extras::going(&mut app, &signed);
    enter(&mut app, &signed);
    let _ = app.update(Message::ChatExtras(crate::chat_extras::Event::Step));
    assert_eq!((sent(&app, &signed), sent(&app, "due")), (0, 1));
    // An older message saying its first frame is left alone while the new
    // one isn't there yet (held by Undo Send, say), and the new one is
    // edited once it is.
    let mut text = "/animate three | four".to_owned();
    crate::chat_extras::rewrite(&mut app, &mut text);
    let _ = app.update(Message::ChatExtras(crate::chat_extras::Event::Step));
    assert_eq!((sent(&app, "three"), sent(&app, "four")), (1, 0));
    enter(&mut app, &text);
    let _ = app.update(Message::ChatExtras(crate::chat_extras::Event::Step));
    assert_eq!((sent(&app, "three"), sent(&app, "four")), (1, 1));
}

#[test]
fn each_card_turns_on_and_each_gear_opens_its_settings() {
    let (mut app, folder) = preview();
    let _ = app.update(Message::Settings(SettingsEvent::Open(
        crate::settings::Section::Extras,
    )));
    // Each card is found by its name, and its switch turns it on, kept.
    for switch in Switch::ALL {
        let name = switch.card().0;
        let _ = app.update(Message::Settings(SettingsEvent::PluginSearch(name.into())));
        assert!(shows(&app, name), "{name}");
        // What every test's rows read stays off: the others run beside this.
        if shared(switch) {
            continue;
        }
        let _ = app.update(Message::Settings(SettingsEvent::Pref(
            crate::settings::Pref::ChatExtras(settings::Setting::Flip(switch, true)),
        )));
        assert!(switch.on(&app.layout.prefs), "{switch:?}");
    }
    crate::layout::flush(folder.path());
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        Switch::ALL
            .into_iter()
            .all(|switch| shared(switch) || switch.on(&kept.prefs)),
        "after a restart"
    );
    for (switch, shown) in [
        (Switch::CollapseRepeats, "A REPEAT WITHIN THIS MANY SECONDS"),
        (Switch::EmbedLinks, "EMBED GENERATOR"),
        (Switch::AnimatedMessages, "MILLISECONDS BETWEEN STEPS"),
        (Switch::StickerSize, "STICKERS IN CHAT"),
        (
            Switch::DoubleSend,
            "THE SAME MESSAGE WITHIN THIS MANY SECONDS",
        ),
        (Switch::WrongChannel, "SECONDS AFTER CHANGING CHAT"),
        (Switch::Zalgo, "MOST ACCENTS KEPT ON ONE LETTER"),
        (Switch::HiddenEmoji, "EMOJI TO HIDE"),
        (Switch::AutoSpoiler, "MARK AS SPOILERS"),
    ] {
        assert!(switch.card().2, "{switch:?} has a gear");
        let _ = app.update(Message::Settings(SettingsEvent::Extra(Some(
            Extra::ChatExtras(switch),
        ))));
        assert!(shows(&app, shown), "{switch:?}: {shown}");
    }
}

#[test]
fn hidden_links_and_zalgo_change_the_text_laid_out() {
    use backcord_core::chat::Embed;
    let embeds = [Embed {
        url: "https://example.com/article".into(),
        title: "An article".into(),
        ..Embed::default()
    }];
    let lay = |text: &str| crate::markdown::parse(text, &[], 0, "item", |_| true);
    let mut body = lay("read this https://example.com/article now");
    crate::chat_extras::drop_embed_links(&mut body, &embeds);
    assert_eq!(body.plain(), "read this  now");
    // Only the link: nothing is left to show.
    let mut body = lay("https://example.com/article");
    crate::chat_extras::drop_embed_links(&mut body, &embeds);
    assert!(body.plain().trim().is_empty());
    // A masked link says something of its own, and another address has no
    // embed: both stay.
    let written = "[the article](https://example.com/article) and https://example.org/other";
    let mut body = lay(written);
    let before = body.plain();
    crate::chat_extras::drop_embed_links(&mut body, &embeds);
    assert_eq!(body.plain(), before);

    let mut body = lay("**h\u{300}\u{301}\u{302}\u{303}i** there");
    crate::chat_extras::tame_body(&mut body, 1);
    assert_eq!(body.plain(), "h\u{300}i there");
}

#[test]
fn reply_from_search_starts_the_reply_in_the_results_chat() {
    let (mut app, _folder) = preview();
    enter(&mut app, "find me");
    let state = app.client.state();
    let room = state.selected.clone().expect("a chat");
    let item = state
        .messages
        .iter()
        .find(|message| message.body == "find me")
        .expect("the message")
        .item
        .clone();
    // On until turned off.
    assert!(crate::chat_extras::search_reply(app.ctx(), &room, &item).is_some());
    app.layout.prefs.mp1_on.insert("search_reply".into(), false);
    assert!(
        crate::chat_extras::search_reply(app.ctx(), &room, &item).is_none(),
        "off: no Reply on a result"
    );
    turn_on(&mut app, Switch::SearchReply);
    let reply = crate::chat_extras::search_reply(app.ctx(), &room, &item).expect("Reply");
    let _ = app.update(reply);
    assert!(
        matches!(
            app.client.state().compose(),
            Some(backcord_core::application::Compose::Reply { item: replied, .. }) if *replied == item
        ),
        "replying to it"
    );
}

#[test]
fn a_sticker_picked_waits_over_the_composer_until_sent() {
    use backcord_core::chat::{Command, DiscordCommand, Event, Sticker, StickerCollection};
    let (mut app, _folder) = in_general();
    app.client
        .apply(Event::StickerPacks(Ok(vec![StickerCollection {
            id: "1".into(),
            name: "Wumpus".into(),
            stickers: vec![Sticker {
                id: "7".into(),
                name: "Party".into(),
                format: 1,
                picture: "https://cdn.discordapp.com/stickers/7.png?size=96".into(),
                usable: true,
            }],
        }])));
    let sticker_sent = |app: &App| {
        app.client.sent.iter().any(|command| {
            matches!(
                command,
                Command::Discord(DiscordCommand::SendSticker { id, .. }) if id == "7"
            )
        })
    };
    let pick = |app: &mut App| {
        let _ = crate::picker::open_picker(
            app,
            crate::picker::Target::Composer,
            crate::picker::Tab::Stickers,
        );
        let index = (0..16)
            .find(|index| {
                app.win
                    .picker
                    .get()
                    .and_then(|picker| picker.sticker_at(*index))
                    .is_some_and(|(id, ..)| id == "7")
            })
            .expect("the sticker's tile");
        let _ = app.update(Message::Picker(crate::picker::Event::Pick(index)));
    };
    turn_on(&mut app, Switch::StickerPreview);
    pick(&mut app);
    assert!(!sticker_sent(&app), "it waits");
    assert!(!app.win.picker.is_open());
    assert_eq!(
        app.composer
            .chat_extras_sticker
            .as_ref()
            .map(|sticker| sticker.name.as_str()),
        Some("Party")
    );
    assert!(shows(&app, "Party"), "over the composer");
    // The X takes it away; picked again, Enter sends it.
    let _ = app.update(Message::ChatExtras(crate::chat_extras::Event::DropSticker));
    assert!(app.composer.chat_extras_sticker.is_none());
    pick(&mut app);
    enter_again(&mut app);
    assert!(sticker_sent(&app));
    assert!(app.composer.chat_extras_sticker.is_none());
    // Off, a pick goes at once.
    app.layout.prefs.mp1_on.clear();
    app.client.sent.clear();
    pick(&mut app);
    assert!(sticker_sent(&app));
}
