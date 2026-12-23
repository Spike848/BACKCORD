//! The plug-ins of `settings/pages/mq1_plugins.rs` and `mq1.rs`.

use std::sync::Arc;

use backcord_core::application::{Action, Navigation};
use backcord_core::chat::{ChatMessage, Command, Delivery, UploadStage};
use backcord_core::mq1::{GifProvider, Mark, Sheet};

use super::{preview, shows};
use crate::{
    app::{App, Message},
    mq1::Event as Mq1Event,
    mq1_markup::Event as Markup,
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        mq1_plugins::{self, Mq1, Setting},
    },
};

fn open(app: &mut App, section: Section) {
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(app);
    let _ = app.update(Message::Settings(Event::Open(section)));
}

fn stored(folder: &tempfile::TempDir) -> serde_json::Value {
    crate::layout::flush(folder.path());
    std::fs::read(folder.path().join("layout.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn set(app: &mut App, setting: Setting) {
    let _ = app.settings_apply(Event::Pref(Pref::Mq1(setting)));
}

fn said(item: &str, sender: &str, body: &str) -> ChatMessage {
    ChatMessage {
        id: item.into(),
        item: item.into(),
        author: sender.to_uppercase(),
        sender: sender.into(),
        body: body.into(),
        ..ChatMessage::default()
    }
}

/// #general of the Discord server "Test", showing these messages.
fn in_general(messages: Vec<ChatMessage>) -> (App, tempfile::TempDir) {
    let (mut app, folder) = super::server::discord_server(
        backcord_core::backcord_discord::ready::permission::ATTACH_FILES,
        |_, _| {},
    );
    app.client
        .dispatch(Action::Navigate(Navigation::Server("discord:10".into())));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    show(&mut app, messages);
    (app, folder)
}

fn show(app: &mut App, messages: Vec<ChatMessage>) {
    app.client.apply(backcord_core::chat::Event::Timeline {
        room: "discord:10:11".into(),
        messages: messages.into_iter().map(Arc::new).collect(),
    });
    let _ = app.sync();
}

/// What's written in the composer, and Enter: the messages that went.
fn enter(app: &mut App, text: &str) -> Vec<String> {
    crate::composer::replace_text(
        app,
        crate::composer::Writing::Draft,
        text.into(),
        text.chars().count(),
    );
    app.client.sent.clear();
    let _ = app.update(Message::Write(crate::composer::Event::Field(
        crate::composer::Writing::Draft,
        crate::field::Event::Send,
    )));
    app.client
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Send { body, .. } => Some(body.clone()),
            _ => None,
        })
        .collect()
}

/// Each is a card of Plugins in its section, off as it starts, and its
/// switch is kept.
#[test]
fn the_mq1_plugins_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in Mq1::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert_eq!(
            mq1_plugins::is_on(&app.layout.prefs, plugin),
            plugin == Mq1::UploadDetails,
            "{plugin:?}"
        );
        assert_eq!(
            PluginGroup::of(&Pref::Mq1(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(mq1_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mq1_on"][plugin.key()], true);
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        mq1_plugins::is_on(&kept.prefs, Mq1::ImageLens),
        "after a restart"
    );
    // The gear's dialogs list what each does.
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mq1(
        Mq1::FakeMessages,
    )))));
    assert!(shows(&app, "COMMANDS"));
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mq1(
        Mq1::GifProvider,
    )))));
    assert!(shows(&app, "TENOR API KEY"));
}

/// Fake Messages' commands put a message, a reaction and a tag in the
/// chat without sending anything, and /fakeclear takes them away.
#[test]
fn fake_messages_show_here_and_send_nothing() {
    let (mut app, _folder) = in_general(vec![
        said("e:1", "ann", "first"),
        said("e:2", "bob", "second"),
    ]);
    // Off, the command is a message like any other.
    assert_eq!(enter(&mut app, "/fake not yet"), ["/fake not yet"]);
    set(&mut app, Setting::On(Mq1::FakeMessages, true));
    assert!(enter(&mut app, "/fake I never said this").is_empty());
    let state = app.client.state();
    assert_eq!(state.messages.len(), 3);
    let fake = &state.messages[2];
    assert!(backcord_core::mq1::is_fake(&fake.item));
    assert_eq!(fake.body, "I never said this");
    assert_eq!(app.composer.draft.text(), "", "the composer is emptied");
    assert!(enter(&mut app, "/fakereact 👍 7").is_empty());
    let state = app.client.state();
    assert_eq!(
        state.messages[1].reactions[0].count, 7,
        "on the last real one"
    );
    assert_eq!(state.messages[1].reactions[0].key, "👍");
    // What Discord says next keeps them.
    show(
        &mut app,
        vec![
            said("e:1", "ann", "first"),
            said("e:2", "bob", "second"),
            said("e:3", "ann", "third"),
        ],
    );
    let items: Vec<String> = app
        .client
        .state()
        .messages
        .iter()
        .map(|message| message.body.clone())
        .collect();
    assert_eq!(items, ["first", "second", "I never said this", "third"]);
    assert!(enter(&mut app, "/fakeclear").is_empty());
    let state = app.client.state();
    assert_eq!(state.messages.len(), 3);
    assert!(state.messages[1].reactions.is_empty());
    // Turned off, the fakes go with it.
    assert!(enter(&mut app, "/fake once more").is_empty());
    assert_eq!(app.client.state().messages.len(), 4);
    set(&mut app, Setting::On(Mq1::FakeMessages, false));
    assert_eq!(app.client.state().messages.len(), 3);
}

/// Image Commands' /img becomes a picture's link, which goes as the
/// message; a reaction GIF's answer comes into the composer.
#[test]
fn image_commands_send_a_pictures_link() {
    let (mut app, _folder) = in_general(vec![said("e:1", "ann", "first")]);
    app.client.gone = true;
    assert_eq!(
        enter(&mut app, "/img meme drake | a | b"),
        ["/img meme drake | a | b"]
    );
    set(&mut app, Setting::On(Mq1::ImageCommands, true));
    assert_eq!(
        enter(&mut app, "/img meme drake | tabs | spaces"),
        ["https://api.memegen.link/images/drake/tabs/spaces.png"]
    );
    // Nothing to caption without a picture replied to: it stays written.
    assert!(enter(&mut app, "/img caption so true").is_empty());
    assert!(enter(&mut app, "/img nonsense").is_empty());
    let _ = app.update(Message::Mq1(Mq1Event::ImageCame(
        "discord:10:11".into(),
        "there there".into(),
        Ok("https://nekos.best/api/v2/pat/1.gif".into()),
    )));
    assert_eq!(
        app.composer.draft.text(),
        "there there\nhttps://nekos.best/api/v2/pat/1.gif"
    );
    // The caret goes after the link, counted in bytes, past accents.
    let _ = app.update(Message::Mq1(Mq1Event::ImageCame(
        "discord:10:11".into(),
        "perché 😂".into(),
        Ok("https://nekos.best/api/v2/pat/1.gif".into()),
    )));
    let text = app.composer.draft.text();
    assert_eq!(app.composer.draft.caret(), text.len());
    assert!(
        text.starts_with("there there\n") && text.contains("perché 😂\n"),
        "what was written meanwhile stays: {text}"
    );
}

/// Upload Details times a message's files as they go: how fast and how
/// long is left under it, and the share sent in the window's title.
#[test]
fn upload_details_say_how_fast_the_files_go() {
    let going = |percent: u8| {
        let mut message = said("t:1", "me", "");
        message.own = true;
        message.delivery = Delivery::Sending;
        message.upload = Some(UploadStage::Uploading { percent });
        message.attachments = vec![backcord_core::chat::Attachment {
            name: "film.mkv".into(),
            size: Some(4_000_000),
            image: false,
            dimensions: None,
            preview: None,
            preview_failed: false,
            placeholder: None,
            shown_size: None,
            placement: Default::default(),
            spoiler: false,
            video: false,
            gif: None,
            url: None,
            description: None,
            ..Default::default()
        }];
        message
    };
    let (mut app, _folder) = in_general(vec![going(0)]);
    let window = app.shell.window.expect("its window");
    let _ = app.shell_sync();
    let message = app.client.state().messages[0].clone();
    set(&mut app, Setting::On(Mq1::UploadDetails, false));
    let _ = app.shell_sync();
    assert_eq!(
        crate::mq1::upload_detail(&app.layout.prefs, &message),
        None,
        "off"
    );
    assert!(!app.title(window).starts_with('↑'));
    set(&mut app, Setting::On(Mq1::UploadDetails, true));
    let _ = app.shell_sync();
    assert_eq!(
        crate::mq1::upload_detail(&app.layout.prefs, &message),
        None,
        "nothing went yet"
    );
    std::thread::sleep(std::time::Duration::from_millis(400));
    show(&mut app, vec![going(50)]);
    let _ = app.shell_sync();
    let detail = crate::mq1::upload_detail(&app.layout.prefs, &message).expect("its pace");
    assert!(
        detail.contains("/s, ") && detail.ends_with(" left"),
        "{detail}"
    );
    assert!(
        app.title(window).starts_with("↑ 50% · "),
        "{}",
        app.title(window)
    );
    assert!(shows(&app, &detail), "under the message");
    // Sent, it's forgotten.
    show(&mut app, vec![said("e:9", "me", "")]);
    let _ = app.shell_sync();
    assert!(!app.title(window).starts_with('↑'));
}

/// Image Lens reads its settings, held to what's allowed, and GIF
/// Provider tells the core who to ask only with a key written.
#[test]
fn the_lens_and_the_gif_provider_read_their_settings() {
    let (mut app, folder) = preview();
    assert_eq!(crate::mq1::lens(&app.layout.prefs), None);
    set(&mut app, Setting::On(Mq1::ImageLens, true));
    assert_eq!(crate::mq1::lens(&app.layout.prefs), Some((3.0, 220.0)));
    set(&mut app, Setting::Text(mq1_plugins::LENS_ZOOM, "5".into()));
    set(
        &mut app,
        Setting::Text(mq1_plugins::LENS_SIZE, "9000".into()),
    );
    assert_eq!(crate::mq1::lens(&app.layout.prefs), Some((5.0, 600.0)));
    assert_eq!(stored(&folder)["mq1_text"]["lens_zoom"], "5");

    set(&mut app, Setting::On(Mq1::GifProvider, true));
    assert_eq!(crate::mq1::gif_searched(&app.layout.prefs), Some("Klipy"));
    set(
        &mut app,
        Setting::Text(mq1_plugins::GIF_FROM, "tenor".into()),
    );
    assert_eq!(backcord_core::mq1::gif_provider(), None, "no key yet");
    set(
        &mut app,
        Setting::Text(mq1_plugins::TENOR_KEY, "k-1".into()),
    );
    assert_eq!(
        backcord_core::mq1::gif_provider(),
        Some((GifProvider::Tenor, "k-1".into()))
    );
    assert_eq!(crate::mq1::gif_searched(&app.layout.prefs), Some("Tenor"));
    // The picker's button: Giphy has no key, so back to Discord's.
    let _ = app.update(Message::Mq1(Mq1Event::GifNext));
    assert_eq!(backcord_core::mq1::gif_provider(), None);
    assert_eq!(
        mq1_plugins::text_of(&app.layout.prefs, mq1_plugins::GIF_FROM),
        ""
    );
    set(&mut app, Setting::On(Mq1::GifProvider, false));
    assert_eq!(crate::mq1::gif_searched(&app.layout.prefs), None);

    assert!(!backcord_core::mq1::odd_images());
    set(&mut app, Setting::On(Mq1::OddImages, true));
    assert!(backcord_core::mq1::odd_images());
    assert_eq!(
        backcord_core::chat::preview_limit("logo.svg"),
        Some(backcord_core::mq1::ODD_IMAGE_LIMIT)
    );
}

/// Image Markup opens from Modify Attachment, keeps the marks dragged,
/// and its saved picture takes the original's place among the files.
#[test]
fn image_markup_marks_a_waiting_picture_and_replaces_it() {
    let (mut app, folder) = in_general(Vec::new());
    let picture = Sheet::blank(200, 100)
        .save(folder.path(), "shot.png")
        .expect("a picture");
    let other = folder.path().join("notes.txt");
    std::fs::write(&other, "notes").expect("a file");
    app.client
        .dispatch(Action::Stage(vec![picture.clone(), other]));
    app.client.dispatch(Action::ModifyStaged {
        aside: false,
        index: 0,
        name: String::new(),
        description: "A blank sheet".into(),
        spoiler: false,
    });
    let _ = app.sync();
    assert!(app.client.state().staged()[0].image);
    // Off, Modify Attachment has no Crop and Draw.
    let _ = app.update(Message::ModifyAttachment(
        crate::modify_attachment::Event::Open(false, 0),
    ));
    assert!(!shows(&app, "Crop and Draw…"));
    assert!(shows(&app, "Crop and Rotate…"), "it still cuts and turns");
    set(&mut app, Setting::On(Mq1::ImageMarkup, true));
    assert!(shows(&app, "Crop and Draw…"));
    let markup = |app: &mut App, event: Markup| {
        let _ = app.update(Message::Mq1(Mq1Event::Markup(event)));
    };
    markup(&mut app, Markup::Open(false, 0));
    assert!(app.modify_attachment.is_none(), "its dialog takes over");
    assert!(shows(&app, "Image Markup"));
    markup(
        &mut app,
        Markup::Opened(picture.clone(), Some(Arc::new(Sheet::blank(200, 100)))),
    );
    assert!(shows(&app, "Mosaic"));
    markup(&mut app, Markup::Drawn((0.0, 0.0), (0.5, 1.0)));
    markup(&mut app, Markup::Tool(Mark::Frame));
    markup(&mut app, Markup::Drawn((0.1, 0.1), (0.4, 0.9)));
    markup(&mut app, Markup::Drawn((0.2, 0.2), (0.2, 0.2)));
    let shown = app.mq1.markup.as_ref().expect("open");
    assert_eq!(shown.marks.len(), 2, "a click marks nothing");
    assert_eq!(shown.marks[0].mark, Mark::Crop);
    markup(&mut app, Markup::Undo);
    assert_eq!(app.mq1.markup.as_ref().expect("open").marks.len(), 1);
    // Turned, the marks go with the picture; Rotate three times more, back.
    markup(&mut app, Markup::Rotate);
    let shown = app.mq1.markup.as_ref().expect("open");
    assert_eq!(shown.turn.quarters, 1);
    assert_eq!(
        (shown.marks[0].from, shown.marks[0].to),
        ((1.0, 0.0), (0.0, 0.5))
    );
    for _ in 0..3 {
        markup(&mut app, Markup::Rotate);
    }
    let shown = app.mq1.markup.as_ref().expect("open");
    assert_eq!(shown.turn, Default::default());
    assert_eq!(
        (shown.marks[0].from, shown.marks[0].to),
        ((0.0, 0.0), (0.5, 1.0))
    );
    // Saved: the cut picture is where the original was.
    let marks = app.mq1.markup.as_ref().expect("open").marks.clone();
    let written = Sheet::open(&picture)
        .expect("read")
        .with(&marks)
        .save(&folder.path().join("out"), "shot.png")
        .expect("written");
    assert_eq!(Sheet::open(&written).expect("read").size(), (100, 100));
    markup(&mut app, Markup::Saved(picture, Some(written.clone())));
    assert!(app.mq1.markup.is_none());
    let staged = app.client.state().staged();
    assert_eq!(staged.len(), 2);
    assert_eq!(staged[0].path, written);
    assert_eq!(staged[0].description, "A blank sheet", "it stays described");
    assert_eq!(staged[1].name, "notes.txt");
    // A marked picture that can't go leaves the original where it was.
    markup(&mut app, Markup::Open(false, 0));
    markup(
        &mut app,
        Markup::Opened(written.clone(), Some(Arc::new(Sheet::blank(100, 100)))),
    );
    markup(
        &mut app,
        Markup::Saved(written.clone(), Some(folder.path().join("missing.png"))),
    );
    let staged = app.client.state().staged();
    assert_eq!(staged.len(), 2);
    assert_eq!(staged[0].path, written);
    assert_eq!(staged[0].description, "A blank sheet");
    assert_eq!(staged[1].name, "notes.txt");
}
