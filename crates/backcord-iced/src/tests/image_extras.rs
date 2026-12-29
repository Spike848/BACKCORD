//! The plug-ins of `settings/pages/image_extras_page.rs` and `image_extras.rs`.

use std::sync::Arc;

use backcord_core::application::{Action, Navigation};
use backcord_core::chat::{ChatMessage, Command, Delivery, UploadStage};
use backcord_core::image_extras::{GifProvider, Mark, Sheet};

use super::{preview, shows};
use crate::{
    app::{App, Message},
    image_extras::Event as ImageExtrasEvent,
    image_markup::Event as Markup,
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        image_extras_page::{self, ImageExtras, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::ImageExtras(setting)));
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
fn the_image_extras_page_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in ImageExtras::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert_eq!(
            image_extras_page::is_on(&app.layout.prefs, plugin),
            plugin == ImageExtras::UploadDetails,
            "{plugin:?}"
        );
        assert_eq!(
            PluginGroup::of(&Pref::ImageExtras(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(image_extras_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mq1_on"][plugin.key()], true);
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        image_extras_page::is_on(&kept.prefs, ImageExtras::ImageLens),
        "after a restart"
    );
    // The gear's dialogs list what each does.
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::ImageExtras(
        ImageExtras::FakeMessages,
    )))));
    assert!(shows(&app, "COMMANDS"));
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::ImageExtras(
        ImageExtras::GifProvider,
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
    super::server::no_app_commands(&mut app);
    assert_eq!(enter(&mut app, "/fake not yet"), ["/fake not yet"]);
    set(&mut app, Setting::On(ImageExtras::FakeMessages, true));
    assert!(enter(&mut app, "/fake I never said this").is_empty());
    let state = app.client.state();
    assert_eq!(state.messages.len(), 3);
    let fake = &state.messages[2];
    assert!(backcord_core::image_extras::is_fake(&fake.item));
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
    set(&mut app, Setting::On(ImageExtras::FakeMessages, false));
    assert_eq!(app.client.state().messages.len(), 3);
}

/// Image Commands' /img becomes a picture's link, which goes as the
/// message; a reaction GIF's answer comes into the composer.
#[test]
fn image_commands_send_a_pictures_link() {
    let (mut app, _folder) = in_general(vec![said("e:1", "ann", "first")]);
    // Before the backend goes: its end drops what it was asked for.
    super::server::no_app_commands(&mut app);
    app.client.gone = true;
    assert_eq!(
        enter(&mut app, "/img meme drake | a | b"),
        ["/img meme drake | a | b"]
    );
    set(&mut app, Setting::On(ImageExtras::ImageCommands, true));
    assert_eq!(
        enter(&mut app, "/img meme drake | tabs | spaces"),
        ["https://api.memegen.link/images/drake/tabs/spaces.png"]
    );
    // Nothing to caption without a picture replied to: it stays written.
    assert!(enter(&mut app, "/img caption so true").is_empty());
    assert!(enter(&mut app, "/img nonsense").is_empty());
    let _ = app.update(Message::ImageExtras(ImageExtrasEvent::ImageCame(
        "discord:10:11".into(),
        "there there".into(),
        Ok("https://nekos.best/api/v2/pat/1.gif".into()),
    )));
    assert_eq!(
        app.composer.draft.text(),
        "there there\nhttps://nekos.best/api/v2/pat/1.gif"
    );
    // The caret goes after the link, counted in bytes, past accents.
    let _ = app.update(Message::ImageExtras(ImageExtrasEvent::ImageCame(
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
    set(&mut app, Setting::On(ImageExtras::UploadDetails, false));
    let _ = app.shell_sync();
    assert_eq!(
        crate::image_extras::upload_detail(&app.layout.prefs, &message),
        None,
        "off"
    );
    assert!(!app.title(window).starts_with('↑'));
    set(&mut app, Setting::On(ImageExtras::UploadDetails, true));
    let _ = app.shell_sync();
    assert_eq!(
        crate::image_extras::upload_detail(&app.layout.prefs, &message),
        None,
        "nothing went yet"
    );
    std::thread::sleep(std::time::Duration::from_millis(400));
    show(&mut app, vec![going(50)]);
    let _ = app.shell_sync();
    let detail = crate::image_extras::upload_detail(&app.layout.prefs, &message).expect("its pace");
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
    assert_eq!(crate::image_extras::lens(&app.layout.prefs), None);
    set(&mut app, Setting::On(ImageExtras::ImageLens, true));
    assert_eq!(
        crate::image_extras::lens(&app.layout.prefs),
        Some((3.0, 220.0))
    );
    set(
        &mut app,
        Setting::Text(image_extras_page::LENS_ZOOM, "5".into()),
    );
    set(
        &mut app,
        Setting::Text(image_extras_page::LENS_SIZE, "9000".into()),
    );
    assert_eq!(
        crate::image_extras::lens(&app.layout.prefs),
        Some((5.0, 600.0))
    );
    assert_eq!(stored(&folder)["mq1_text"]["lens_zoom"], "5");

    set(&mut app, Setting::On(ImageExtras::GifProvider, true));
    assert_eq!(
        crate::image_extras::gif_searched(&app.layout.prefs),
        Some("Klipy")
    );
    set(
        &mut app,
        Setting::Text(image_extras_page::GIF_FROM, "tenor".into()),
    );
    assert_eq!(
        backcord_core::image_extras::gif_provider(),
        None,
        "no key yet"
    );
    set(
        &mut app,
        Setting::Text(image_extras_page::TENOR_KEY, "k-1".into()),
    );
    assert_eq!(
        backcord_core::image_extras::gif_provider(),
        Some((GifProvider::Tenor, "k-1".into()))
    );
    assert_eq!(
        crate::image_extras::gif_searched(&app.layout.prefs),
        Some("Tenor")
    );
    // The picker's button: Giphy has no key, so back to Discord's.
    let _ = app.update(Message::ImageExtras(ImageExtrasEvent::GifNext));
    assert_eq!(backcord_core::image_extras::gif_provider(), None);
    assert_eq!(
        image_extras_page::text_of(&app.layout.prefs, image_extras_page::GIF_FROM),
        ""
    );
    set(&mut app, Setting::On(ImageExtras::GifProvider, false));
    assert_eq!(crate::image_extras::gif_searched(&app.layout.prefs), None);

    assert!(!backcord_core::image_extras::odd_images());
    set(&mut app, Setting::On(ImageExtras::OddImages, true));
    assert!(backcord_core::image_extras::odd_images());
    assert_eq!(
        backcord_core::chat::preview_limit("logo.svg"),
        Some(backcord_core::image_extras::ODD_IMAGE_LIMIT)
    );
}

/// A waiting file dragged along the tray goes in that place, and a press
/// that doesn't move it still reaches its tile's buttons.
#[test]
fn a_waiting_file_dragged_goes_where_it_is_let_go() {
    use iced::{Point, mouse};
    crate::tests::install_fonts();
    let (mut app, folder) = in_general(Vec::new());
    let files = ["one.txt", "two.txt", "three.txt"].map(|name| {
        let path = folder.path().join(name);
        std::fs::write(&path, name).expect("a file");
        path
    });
    // The first twice: each has its own tile.
    let staged = vec![
        files[0].clone(),
        files[1].clone(),
        files[2].clone(),
        files[0].clone(),
    ];
    app.client.dispatch(Action::Stage(staged));
    let _ = app.sync();
    let names = |app: &App| -> Vec<String> {
        let staged = app.client.state().staged();
        staged.iter().map(|file| file.name.clone()).collect()
    };
    let drag = |app: &mut App, name: &str, onto: &str| {
        super::interact(app, |ui| {
            let mut middle = |name: &str| {
                let seen = ui.find(name).expect("its tile").visible_bounds();
                let seen = seen.expect("in view");
                Point::new(seen.center_x(), seen.center_y())
            };
            let (from, to) = (middle(name), middle(onto));
            ui.point_at(from);
            ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
                mouse::Button::Left,
            ))]);
            ui.point_at(to);
            ui.simulate([
                iced::Event::Mouse(mouse::Event::CursorMoved { position: to }),
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ]);
        });
    };
    assert_eq!(names(&app), ["one.txt", "two.txt", "three.txt", "one.txt"]);
    drag(&mut app, "two.txt", "three.txt");
    assert_eq!(names(&app), ["one.txt", "three.txt", "two.txt", "one.txt"]);
    drag(&mut app, "two.txt", "three.txt");
    assert_eq!(names(&app), ["one.txt", "two.txt", "three.txt", "one.txt"]);
    // Let go where it was, nothing changes.
    drag(&mut app, "two.txt", "two.txt");
    assert_eq!(names(&app), ["one.txt", "two.txt", "three.txt", "one.txt"]);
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
    set(&mut app, Setting::On(ImageExtras::ImageMarkup, true));
    assert!(shows(&app, "Crop and Draw…"));
    let markup = |app: &mut App, event: Markup| {
        let _ = app.update(Message::ImageExtras(ImageExtrasEvent::Markup(event)));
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
    let shown = app.image_extras.markup.as_ref().expect("open");
    assert_eq!(shown.marks.len(), 2, "a click marks nothing");
    assert_eq!(shown.marks[0].mark, Mark::Crop);
    markup(&mut app, Markup::Undo);
    assert_eq!(
        app.image_extras.markup.as_ref().expect("open").marks.len(),
        1
    );
    // Turned, the marks go with the picture; Rotate three times more, back.
    markup(&mut app, Markup::Rotate);
    let shown = app.image_extras.markup.as_ref().expect("open");
    assert_eq!(shown.turn.quarters, 1);
    assert_eq!(
        (shown.marks[0].from, shown.marks[0].to),
        ((1.0, 0.0), (0.0, 0.5))
    );
    for _ in 0..3 {
        markup(&mut app, Markup::Rotate);
    }
    let shown = app.image_extras.markup.as_ref().expect("open");
    assert_eq!(shown.turn, Default::default());
    assert_eq!(
        (shown.marks[0].from, shown.marks[0].to),
        ((0.0, 0.0), (0.5, 1.0))
    );
    // Saved: the cut picture is where the original was.
    let marks = app
        .image_extras
        .markup
        .as_ref()
        .expect("open")
        .marks
        .clone();
    let written = Sheet::open(&picture)
        .expect("read")
        .with(&marks)
        .save(&folder.path().join("out"), "shot.png")
        .expect("written");
    assert_eq!(Sheet::open(&written).expect("read").size(), (100, 100));
    markup(&mut app, Markup::Saved(picture, Some(written.clone())));
    assert!(app.image_extras.markup.is_none());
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

/// Edit Image draws its small copy off the window's thread: the last one
/// asked for shows, and an earlier one that comes late doesn't.
#[test]
fn edit_image_draws_off_the_windows_thread_and_shows_the_last() {
    let (mut app, folder) = in_general(Vec::new());
    let picture = Sheet::blank(200, 100)
        .save(folder.path(), "shot.png")
        .expect("a picture");
    app.client.dispatch(Action::Stage(vec![picture.clone()]));
    let _ = app.sync();
    let _ = crate::image_markup::update(&mut app, Markup::Open(false, 0));
    let copy = Some(Arc::new(Sheet::blank(200, 100)));
    let first = crate::image_markup::update(&mut app, Markup::Opened(picture, copy));
    assert!(shows(&app, "Loading…"), "not there and then");
    let last = crate::image_markup::update(&mut app, Markup::Rotate);
    let drawn = |message: &Message| {
        matches!(
            message,
            Message::ImageExtras(ImageExtrasEvent::Markup(Markup::Redrawn(..)))
        )
    };
    super::bring(&mut app, first, drawn);
    assert!(shows(&app, "Loading…"), "it's the one from before the turn");
    super::bring(&mut app, last, drawn);
    assert!(!shows(&app, "Loading…"));
    // Turned again, a drag over the copy from before would mark it askew.
    let turned = crate::image_markup::update(&mut app, Markup::Rotate);
    let drag = Markup::Drawn((0.0, 0.0), (0.5, 0.5));
    let _ = crate::image_markup::update(&mut app, drag.clone());
    let marks = |app: &App| app.image_extras.markup.as_ref().expect("open").marks.len();
    assert_eq!(marks(&app), 0);
    super::bring(&mut app, turned, drawn);
    let _ = crate::image_markup::update(&mut app, drag);
    assert_eq!(marks(&app), 1);
}

/// What's written in Modify Attachment and not saved goes with the picture
/// Edit Image makes, and is there again when Edit Image is closed.
#[test]
fn editing_a_picture_keeps_what_modify_attachment_had_written() {
    use crate::modify_attachment::Event as Modify;
    let (mut app, folder) = in_general(Vec::new());
    let picture = Sheet::blank(200, 100)
        .save(folder.path(), "shot.png")
        .expect("a picture");
    app.client.dispatch(Action::Stage(vec![picture.clone()]));
    let _ = app.sync();
    let markup = |app: &mut App, event: Markup| {
        let _ = app.update(Message::ImageExtras(ImageExtrasEvent::Markup(event)));
    };
    for event in [
        Modify::Open(false, 0),
        Modify::Name("holiday.png".into()),
        Modify::Description("Us at the beach".into()),
    ] {
        let _ = app.update(Message::ModifyAttachment(event));
    }
    markup(&mut app, Markup::Open(false, 0));
    assert!(app.modify_attachment.is_none(), "Edit Image takes over");
    markup(&mut app, Markup::Close);
    let back = app.modify_attachment.as_ref().expect("back");
    assert_eq!(
        (back.name.as_str(), back.description.as_str()),
        ("holiday.png", "Us at the beach")
    );
    assert_eq!(app.client.state().staged()[0].description, "", "not saved");
    markup(&mut app, Markup::Open(false, 0));
    let shown = app.image_extras.markup.as_ref().expect("open");
    assert_eq!(shown.name, "holiday.png", "what Save names it after");
    let written = Sheet::blank(100, 100)
        .save(&folder.path().join("out"), &shown.name)
        .expect("written");
    markup(&mut app, Markup::Saved(picture, Some(written.clone())));
    assert!(app.modify_attachment.is_none(), "done");
    let staged = app.client.state().staged();
    assert_eq!(staged[0].path, written);
    assert_eq!(staged[0].name, "holiday.png");
    assert_eq!(staged[0].description, "Us at the beach");
}

/// A ZIP password typed before Edit Image is still there after it, on the
/// edited picture: it was dropped, and the picture went unencrypted.
#[test]
fn editing_a_picture_keeps_the_zip_password_typed() {
    use crate::modify_attachment::Event as Modify;
    let (mut app, folder) = in_general(Vec::new());
    let sheet = |name: &str| {
        Sheet::blank(200, 100)
            .save(folder.path(), name)
            .expect("a picture")
    };
    let (picture, other) = (sheet("shot.png"), sheet("other.png"));
    app.client
        .dispatch(Action::Stage(vec![other, picture.clone()]));
    let _ = app.sync();
    for event in [
        Modify::Open(false, 1),
        Modify::Name("holiday.png".into()),
        Modify::ZipPassword("correct horse".into()),
    ] {
        let _ = app.update(Message::ModifyAttachment(event));
    }
    let markup = |app: &mut App, event: Markup| {
        let _ = app.update(Message::ImageExtras(ImageExtrasEvent::Markup(event)));
    };
    markup(&mut app, Markup::Open(false, 1));
    assert!(app.modify_attachment.is_none(), "Edit Image takes over");
    let written = Sheet::blank(100, 100)
        .save(&folder.path().join("out"), "holiday.png")
        .expect("written");
    markup(&mut app, Markup::Saved(picture, Some(written.clone())));
    let again = app.modify_attachment.as_ref().expect("open again");
    assert_eq!(again.zip_password, "correct horse");
    assert_eq!((again.index, again.name.as_str()), (1, "holiday.png"));
    // Its file is the edited one: Encrypt as ZIP packs that.
    let _ = app.update(Message::ModifyAttachment(Modify::Zip));
    let staged = app.client.state().staged();
    assert_eq!(staged[1].path, written);
    assert!(staged[1].packing.is_some());
    assert!(staged[0].packing.is_none());
}

/// A message of #general with a picture, as Discord has it.
fn with_a_picture(item: &str, name: &str) -> ChatMessage {
    ChatMessage {
        can_reply: true,
        attachments: vec![backcord_core::chat::Attachment {
            name: name.into(),
            image: true,
            dimensions: Some((200, 100)),
            url: Some("https://cdn.example.com/shot.png".into()),
            ..Default::default()
        }],
        ..said(item, "sam", "look")
    }
}

/// Draw and Reply is in the menu of a still picture of the chat with Image
/// Markup on; the drawn picture waits in the composer as a reply to its
/// message, covered as that was, and nothing is sent.
#[test]
fn a_chats_picture_is_drawn_on_and_answers_its_message() {
    use crate::menus::MenuAct;
    let mut covered = with_a_picture("i1", "shot.png");
    covered.attachments[0].spoiler = true;
    let mut moving = with_a_picture("i2", "cat.gif");
    moving.attachments[0].gif = Some(Default::default());
    let (mut app, folder) = in_general(vec![covered, moving]);
    let acts = |app: &App, item: &str| {
        let mut rows = Vec::new();
        crate::image_markup::media_row(app, &mut rows, item, 0);
        rows.into_iter().map(|row| row.act).collect::<Vec<_>>()
    };
    assert!(acts(&app, "i1").is_empty(), "off");
    set(&mut app, Setting::On(ImageExtras::ImageMarkup, true));
    assert_eq!(acts(&app, "i1"), [MenuAct::DrawAndReply]);
    assert!(acts(&app, "i2").is_empty(), "a GIF would stop");
    app.client.sent.clear();
    // Its picture is asked for only as the task runs, which here it doesn't.
    let _ = crate::image_viewer::media_act(&mut app, MenuAct::DrawAndReply, "i1".into(), 0);
    assert!(shows(&app, "Draw and Reply"));
    let source = app.image_extras.markup.as_ref().expect("open").path.clone();
    std::fs::create_dir_all(source.parent().expect("a folder")).expect("made");
    std::fs::write(&source, b"fetched").expect("written");
    let markup = |app: &mut App, event: Markup| {
        let _ = app.update(Message::ImageExtras(ImageExtrasEvent::Markup(event)));
    };
    let copy = Some(Arc::new(Sheet::blank(200, 100)));
    markup(&mut app, Markup::Opened(source.clone(), copy));
    markup(&mut app, Markup::Drawn((0.1, 0.1), (0.9, 0.9)));
    // One that can't go stays in the dialog, with what was drawn.
    let missing = folder.path().join("missing.png");
    markup(&mut app, Markup::Saved(source.clone(), Some(missing)));
    let shown = app.image_extras.markup.as_ref().expect("still open");
    assert_eq!(shown.marks.len(), 1);
    assert!(shown.note.is_some());
    assert!(app.client.state().compose().is_none(), "no reply yet");
    let written = Sheet::blank(200, 100)
        .save(&folder.path().join("out"), "shot.png")
        .expect("written");
    markup(
        &mut app,
        Markup::Saved(source.clone(), Some(written.clone())),
    );
    assert!(app.image_extras.markup.is_none());
    assert!(!source.exists(), "what was fetched is gone");
    let state = app.client.state();
    assert_eq!(state.staged().len(), 1);
    assert_eq!(state.staged()[0].path, written);
    assert!(state.staged()[0].spoiler, "covered as the first");
    assert!(matches!(
        state.compose(),
        Some(backcord_core::application::Compose::Reply { item, .. }) if item == "i1"
    ));
    assert!(
        !app.client
            .sent
            .iter()
            .any(|command| matches!(command, Command::Send { .. })),
        "it waits for Enter"
    );
}

/// Closed, or closed before its picture came, nothing fetched stays.
#[test]
fn a_picture_not_drawn_on_leaves_nothing_behind() {
    let (mut app, _folder) = in_general(vec![with_a_picture("i1", "shot.png")]);
    set(&mut app, Setting::On(ImageExtras::ImageMarkup, true));
    let fetched = |path: &std::path::Path| {
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
        std::fs::write(path, b"fetched").expect("written");
    };
    let _ = crate::image_markup::update(&mut app, Markup::Draw("i1".into(), 0));
    let early = app.image_extras.markup.as_ref().expect("open").path.clone();
    fetched(&early);
    let _ = crate::image_markup::update(&mut app, Markup::Close);
    assert!(!early.exists());
    fetched(&early);
    let _ = crate::image_markup::update(&mut app, Markup::Opened(early.clone(), None));
    assert!(!early.exists(), "it came late");
    assert!(app.client.state().compose().is_none());
    assert!(app.client.state().staged().is_empty());
}
