//! The plug-ins of `settings/pages/compose_extras_page.rs` and `compose_extras.rs`.

use std::sync::Arc;

use backcord_core::application::Action;

use super::{
    a_picture_shown, at_top, bring, change, interact, long_history, preview, scroll_up, shows,
};
use crate::{
    app::{App, Message},
    compose_extras::{self, Event as ComposeExtrasEvent},
    composer::{Event as Write, Writing},
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        compose_extras_page::{self, ComposeExtras, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::ComposeExtras(setting)));
}

/// A message goes through the window with nothing to do, so what follows
/// each message runs.
fn settle(app: &mut App) {
    let _ = app.update(Message::Nothing);
}

/// Opens the conversation `room`.
fn go(app: &mut App, room: &str) {
    app.client.dispatch(Action::Open(room.to_owned()));
    let _ = app.sync();
    settle(app);
    settle(app);
}

/// The open conversation's newest message made one of someone else's that
/// says `body`, under a new item; returns the item.
fn says(app: &mut App, item: &str, body: &str) -> String {
    change(app, |state| {
        let messages = Arc::make_mut(&mut state.messages);
        let mut message = (**messages.last().expect("a message")).clone();
        message.item = item.to_owned();
        message.id = item.to_owned();
        message.body = body.to_owned();
        message.own = false;
        message.author = "Riley".into();
        message.sender = "discord:61".into();
        message.reply = None;
        message.attachments = Vec::new();
        message.reactions = Vec::new();
        message.timestamp = backcord_core::clock::now_ms() / 1000;
        messages.push(Arc::new(message));
    });
    settle(app);
    item.to_owned()
}

/// #general of the Discord server "Test", where files can go.
fn in_general() -> (App, tempfile::TempDir) {
    let (mut app, folder) = super::server::discord_server(
        backcord_core::backcord_discord::ready::permission::ATTACH_FILES,
        |_, _| {},
    );
    app.client.dispatch(Action::Navigate(
        backcord_core::application::Navigation::Server("discord:10".into()),
    ));
    app.client
        .dispatch(Action::SelectRoom("discord:10:11".into()));
    app.client.apply(backcord_core::chat::Event::Timeline {
        room: "discord:10:11".into(),
        messages: Vec::new(),
    });
    let _ = app.sync();
    (app, folder)
}

/// A DM of the preview, and a channel of a server.
fn rooms(app: &App) -> (String, String) {
    let rooms = &app.client.state().rooms;
    let direct = rooms
        .iter()
        .find(|room| room.direct && room.has_text())
        .expect("a DM");
    let channel = rooms
        .iter()
        .find(|room| !room.direct && !room.voice && room.has_text())
        .expect("a channel");
    (direct.id.clone(), channel.id.clone())
}

/// Each is a card of Plugins in its section, off as it starts, and its
/// switch is kept.
#[test]
fn the_compose_extras_page_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for plugin in ComposeExtras::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert_eq!(
            compose_extras_page::is_on(&app.layout.prefs, plugin),
            plugin == ComposeExtras::ReadingPlace
        );
        assert_eq!(
            PluginGroup::of(&Pref::ComposeExtras(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        set(&mut app, Setting::On(plugin, true));
        assert!(compose_extras_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(stored(&folder)["mq2_on"][plugin.key()], true);
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        compose_extras_page::is_on(&kept.prefs, ComposeExtras::JsonTree),
        "after a restart"
    );
    // Their settings are written in their dialogs and kept.
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::ComposeExtras(
        ComposeExtras::GifConverter,
    )))));
    assert!(shows(&app, "FRAMES A SECOND, AT MOST"));
    set(
        &mut app,
        Setting::Text(compose_extras_page::GIF_FPS, "20".into()),
    );
    assert_eq!(stored(&folder)["mq2_text"]["gif_fps"], "20");
    set(
        &mut app,
        Setting::Text(compose_extras_page::GIF_FPS, String::new()),
    );
    assert!(stored(&folder)["mq2_text"].get("gif_fps").is_none());
}

/// Auto Code Block wraps code pasted in the composer, names its language,
/// and leaves prose, Paste as Plain Text and a block left open alone.
#[test]
fn code_pasted_goes_in_a_block_with_its_language() {
    const CODE: &str = "fn main() {\n    let mut count = Some(1);\n    println!(\"{count:?}\");\n}";
    let (mut app, _folder) = preview();
    let paste = |app: &mut App, text: &str, plain: bool| {
        let _ = app.update(Message::Write(Write::Pasted(
            Writing::Draft,
            Some(text.to_owned()),
            plain,
        )));
        let written = app.composer.draft.text();
        app.composer.draft.reset("");
        written
    };
    assert_eq!(paste(&mut app, CODE, false), CODE, "off");
    set(&mut app, Setting::On(ComposeExtras::AutoCodeBlock, true));
    assert_eq!(paste(&mut app, CODE, false), format!("```rs\n{CODE}\n```"));
    assert_eq!(paste(&mut app, CODE, true), CODE, "as plain text");
    let prose = "See you at eight,\nbring the cards.";
    assert_eq!(paste(&mut app, prose, false), prose);
    // In a block left open, the code is code already.
    let _ = app.update(Message::Write(Write::Pasted(
        Writing::Draft,
        Some("```rs\n".to_owned()),
        true,
    )));
    let _ = app.update(Message::Write(Write::Pasted(
        Writing::Draft,
        Some(CODE.to_owned()),
        false,
    )));
    assert_eq!(app.composer.draft.text(), format!("```rs\n{CODE}"));
}

/// Remember Reading Position keeps the message read as a conversation is
/// left scrolled up, goes back to it when it opens again, and forgets a
/// place whose message is gone.
#[test]
fn a_conversation_left_scrolled_up_is_gone_back_to() {
    let (mut app, folder) = preview();
    let (direct, channel) = rooms(&app);
    go(&mut app, &channel);
    let there = app.client.state().messages[0].item.clone();
    go(&mut app, &direct);
    set(&mut app, Setting::On(ComposeExtras::ReadingPlace, true));
    settle(&mut app);
    // Read up in a long history, then leave.
    long_history(&mut app, 80);
    settle(&mut app);
    assert!(app.layout.prefs.mq2_places.is_empty(), "at the end");
    scroll_up(&mut app, 1500.0);
    settle(&mut app);
    let (read, _) = at_top(&app);
    go(&mut app, &channel);
    assert_eq!(
        app.layout.prefs.mq2_places,
        [(direct.clone(), read.clone())]
    );
    assert_eq!(
        stored(&folder)["mq2_places"],
        serde_json::json!([[direct, read]])
    );
    // The place of a conversation is where it opens, after a restart too.
    let kept = crate::layout::Layout::read(folder.path());
    assert_eq!(kept.prefs.mq2_places.len(), 1);
    go(&mut app, &direct);
    app.layout.prefs.mq2_places = vec![(channel.clone(), there.clone())];
    go(&mut app, &channel);
    assert_eq!(
        app.client
            .state()
            .jump
            .as_ref()
            .map(|(item, _)| item.as_str()),
        Some(there.as_str())
    );
    // One whose message is gone is forgotten, with no notice.
    go(&mut app, &direct);
    app.layout.prefs.mq2_places = vec![(channel.clone(), "gone".into())];
    go(&mut app, &channel);
    settle(&mut app);
    assert_eq!(app.client.state().notice, None);
    assert!(app.layout.prefs.mq2_places.is_empty());
    // Off, a conversation opens as it always did.
    set(&mut app, Setting::On(ComposeExtras::ReadingPlace, false));
    go(&mut app, &direct);
    app.layout.prefs.mq2_places = vec![(channel.clone(), there)];
    go(&mut app, &channel);
    assert_eq!(app.client.state().jump, None);
}

/// A place whose messages wouldn't load stays; one left for the newest
/// messages while they loaded doesn't bring the conversation back to it.
#[test]
fn a_place_left_for_the_newest_messages_is_forgotten() {
    use backcord_core::chat::{Direction, Event as CoreEvent, History};
    let (mut app, _folder) = preview();
    let (direct, channel) = rooms(&app);
    go(&mut app, &direct);
    set(&mut app, Setting::On(ComposeExtras::ReadingPlace, true));
    settle(&mut app);
    let far = vec![(channel.clone(), "far".to_owned())];
    app.layout.prefs.mq2_places.clone_from(&far);
    // Its messages are asked for, as the preview alone never does.
    let opens = |app: &mut App| {
        app.client.dispatch(Action::Open(channel.clone()));
        app.client.app.state.preview = false;
        settle(app);
        assert!(app.client.app.seeks(), "on its way");
    };
    opens(&mut app);
    app.client.apply(CoreEvent::HistoryLoaded {
        room: channel.clone(),
        direction: Direction::Around,
        history: History::Failed,
    });
    settle(&mut app);
    app.client.app.state.preview = true;
    go(&mut app, &direct);
    assert_eq!(app.layout.prefs.mq2_places, far, "they wouldn't load");
    opens(&mut app);
    app.client.dispatch(Action::JumpToPresent);
    settle(&mut app);
    app.client.app.state.preview = true;
    go(&mut app, &direct);
    assert!(app.layout.prefs.mq2_places.is_empty(), "left at the end");
}

/// JSON Tree shows a message's json block as a tree under it, whose
/// objects fold and unfold at a click.
#[test]
fn a_json_block_shows_as_a_tree_that_folds() {
    let (mut app, _folder) = preview();
    says(
        &mut app,
        "mq2-json",
        "here:\n```json\n{\"user\": {\"name\": \"Sam\"}, \"count\": 3}\n```",
    );
    assert!(!shows(&app, "{…} 1 key"), "off");
    set(&mut app, Setting::On(ComposeExtras::JsonTree, true));
    assert!(shows(&app, "\"user\":") && shows(&app, "{…} 1 key"));
    assert!(shows(&app, "\"count\":") && shows(&app, "3"));
    assert!(!shows(&app, "\"name\":"), "folded as it starts");
    interact(&mut app, |ui| {
        ui.click("{…} 1 key").expect("the folded object");
    });
    assert!(shows(&app, "\"name\":") && shows(&app, "\"Sam\""));
    // What isn't JSON has no tree.
    says(&mut app, "mq2-json-2", "```json\n{nope\n```");
    assert!(shows(&app, "\"name\":"), "the first one's stays");
}

/// LaTeX Preview draws the formulas between dollars under the message.
#[test]
fn a_formula_between_dollars_shows_as_an_equation() {
    let (mut app, _folder) = preview();
    says(
        &mut app,
        "mq2-math",
        "so $$\\frac{a}{b} + \\alpha^2$$ holds",
    );
    assert!(!shows(&app, " + α"), "off");
    set(&mut app, Setting::On(ComposeExtras::MathPreview, true));
    assert!(shows(&app, " + α") && shows(&app, "2"));
}

/// BUZZ! is in a DM's + menu and sends a buzz; a buzz from someone else
/// there shakes the window and says who sent it, not twice in a moment.
#[test]
fn a_buzz_is_sent_from_a_dm_and_one_received_shakes_the_window() {
    let (mut app, _folder) = preview();
    let (direct, channel) = rooms(&app);
    set(&mut app, Setting::On(ComposeExtras::Buzz, true));
    go(&mut app, &channel);
    let _ = app.update(Message::Write(Write::PlusMenu));
    assert!(!shows(&app, "BUZZ!"), "not in a server's channel");
    app.win.menu = None;
    go(&mut app, &direct);
    let _ = app.update(Message::Write(Write::PlusMenu));
    assert!(shows(&app, "BUZZ!"));
    interact(&mut app, |ui| {
        ui.click("BUZZ!").expect("the row");
    });
    settle(&mut app);
    let state = app.client.state();
    let last = state.messages.last().expect("the buzz");
    assert_eq!((last.body.as_str(), last.own), (compose_extras::BUZZ, true));
    assert!(
        app.compose_extras.buzzed.is_none(),
        "one's own shakes nothing"
    );
    // Someone else's.
    says(&mut app, "mq2-buzz", compose_extras::BUZZ);
    assert!(app.compose_extras.buzzed.is_some());
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("Riley sent you a BUZZ!")
    );
    // The window moves from where it is, and ends there.
    let _ = app.update(Message::ComposeExtras(ComposeExtrasEvent::BuzzAt(Some(
        iced::Point::new(40.0, 30.0),
    ))));
    assert!(app.compose_extras.shake.is_some());
    for _ in 0..40 {
        let _ = app.update(Message::ComposeExtras(ComposeExtrasEvent::BuzzStep));
    }
    assert!(app.compose_extras.shake.is_none(), "it ends");
    // Another at once is told nothing more.
    change(&mut app, |state| state.notice = None);
    says(&mut app, "mq2-buzz-2", compose_extras::BUZZ);
    assert_eq!(app.client.state().notice, None);
}

/// The folder was looked for on the window's thread, which waited for a
/// disk asleep or another computer's.
#[test]
fn a_picture_saved_to_image_folder_looks_for_it_off_the_windows_thread() {
    let (mut app, folder) = preview();
    a_picture_shown(&mut app);
    let pictures = folder.path().join("pictures");
    set(&mut app, Setting::On(ComposeExtras::ImageFolder, true));
    let _ = app.update(Message::ComposeExtras(ComposeExtrasEvent::FolderPicked(
        Some(pictures.clone()),
    )));
    let save = |app: &mut App| {
        compose_extras::menu_act(app, "save/0", Some("i0".into()), iced::Task::none())
    };
    let notice = |app: &App| app.client.state().notice.clone();
    let before = notice(&app);
    let asked = save(&mut app);
    assert_eq!(notice(&app), before, "nothing is known yet");
    bring(&mut app, asked, |message| {
        matches!(
            message,
            Message::ComposeExtras(ComposeExtrasEvent::FolderSave(item, 0, None)) if item == "i0"
        )
    });
    assert_eq!(
        notice(&app).as_deref(),
        Some("Image Folder's folder isn't there: choose it again in its settings.")
    );
    std::fs::create_dir(&pictures).expect("the folder");
    let asked = save(&mut app);
    bring(&mut app, asked, |message| {
        matches!(
            message,
            Message::ComposeExtras(ComposeExtrasEvent::FolderSave(_, 0, Some(path)))
                if *path == pictures.join("a.png")
        )
    });
}

/// Image Folder's row in the + menu opens its dialog on the folder
/// chosen; a picture clicked there goes with the next message.
#[test]
fn image_folder_shows_a_folders_pictures_and_attaches_one() {
    let (mut app, folder) = in_general();
    let pictures = folder.path().join("pictures");
    std::fs::create_dir(&pictures).expect("the folder");
    let picture = pictures.join("cat.png");
    image::RgbaImage::from_pixel(8, 8, image::Rgba([10, 200, 10, 255]))
        .save(&picture)
        .expect("a picture");
    set(&mut app, Setting::On(ComposeExtras::ImageFolder, true));
    let _ = app.update(Message::Write(Write::PlusMenu));
    assert!(shows(&app, "Image Folder"));
    interact(&mut app, |ui| {
        ui.click("Image Folder").expect("the row");
    });
    assert!(compose_extras::open(&app.compose_extras));
    assert!(shows(&app, "Choose the folder whose pictures show here."));
    // The folder chosen is kept and listed.
    let _ = app.update(Message::ComposeExtras(ComposeExtrasEvent::FolderPicked(
        Some(pictures.clone()),
    )));
    assert_eq!(
        stored(&folder)["mq2_text"]["folder"],
        pictures.display().to_string()
    );
    assert!(shows(&app, "Looking in the folder…"));
    let listed = compose_extras::pictures_in(&pictures);
    assert_eq!(listed.as_deref().map(<[_]>::len), Ok(1));
    let _ = app.update(Message::ComposeExtras(ComposeExtrasEvent::FolderListed(
        pictures.clone(),
        listed,
    )));
    assert!(!shows(&app, "Looking in the folder…"));
    assert!(shows(&app, pictures.display().to_string().as_str()));
    let _ = app.update(Message::ComposeExtras(ComposeExtrasEvent::FolderChoose(
        picture.clone(),
    )));
    assert!(!compose_extras::open(&app.compose_extras));
    let staged = app.client.state().staged();
    assert_eq!(staged.len(), 1);
    assert_eq!(staged[0].path, picture);
    // An empty folder says so.
    let empty = folder.path().join("empty");
    std::fs::create_dir(&empty).expect("the folder");
    let _ = app.update(Message::ComposeExtras(ComposeExtrasEvent::FolderOpen));
    let _ = app.update(Message::ComposeExtras(ComposeExtrasEvent::FolderPicked(
        Some(empty.clone()),
    )));
    let _ = app.update(Message::ComposeExtras(ComposeExtrasEvent::FolderListed(
        empty.clone(),
        compose_extras::pictures_in(&empty),
    )));
    assert!(shows(
        &app,
        "No PNG, JPEG, GIF or WebP pictures in this folder."
    ));
    let _ = app.update(Message::ComposeExtras(ComposeExtrasEvent::FolderClose));
    assert!(!compose_extras::open(&app.compose_extras));
}

/// GIF Converter's row is in the + menu; the GIF made of a picture has
/// its name and goes with the next message, and a failure is said.
#[test]
fn gif_converter_makes_a_gif_and_attaches_it() {
    let (mut app, folder) = in_general();
    let _ = app.update(Message::Write(Write::PlusMenu));
    assert!(!shows(&app, "Convert to GIF"), "off");
    app.win.menu = None;
    set(&mut app, Setting::On(ComposeExtras::GifConverter, true));
    let _ = app.update(Message::Write(Write::PlusMenu));
    assert!(shows(&app, "Convert to GIF"));
    app.win.menu = None;
    let picture = folder.path().join("photo.png");
    image::RgbaImage::from_pixel(40, 20, image::Rgba([10, 20, 200, 255]))
        .save(&picture)
        .expect("a picture");
    let made = compose_extras::gif_of(&picture, 480, 15).expect("a GIF");
    assert_eq!(
        made.file_name().and_then(|name| name.to_str()),
        Some("photo.gif")
    );
    assert!(std::fs::read(&made).expect("its file").starts_with(b"GIF8"));
    let room = app.client.state().selected.clone().expect("a room open");
    let _ = app.update(Message::ComposeExtras(ComposeExtrasEvent::GifMade(
        room.clone(),
        Ok(made.clone()),
    )));
    let staged = app.client.state().staged();
    assert_eq!(staged.len(), 1);
    assert_eq!(staged[0].name, "photo.gif");
    std::fs::remove_dir_all(made.parent().expect("its folder")).ok();
    let _ = app.update(Message::ComposeExtras(ComposeExtrasEvent::GifMade(
        room,
        Err("This file is neither a picture nor a video BACKCORD can read.".into()),
    )));
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("This file is neither a picture nor a video BACKCORD can read.")
    );
    assert!(!app.compose_extras.converting);
}

/// GIF Converter: the GIF goes to the conversation its file dialog was
/// opened in, not to the one open once the file is chosen.
#[test]
fn a_converted_gif_goes_where_its_file_dialog_was_opened() {
    use iced::futures::StreamExt;
    let (mut app, folder) = in_general();
    let picture = folder.path().join("photo.png");
    image::RgbaImage::from_pixel(8, 8, image::Rgba([10, 20, 200, 255]))
        .save(&picture)
        .expect("a picture");
    let task = compose_extras::update(
        &mut app,
        ComposeExtrasEvent::GifPicked("discord:10:99".into(), Some(picture)),
    );
    let mut actions = iced_runtime::task::into_stream(task).expect("a task");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let (room, made) = runtime
        .block_on(async {
            while let Some(action) = actions.next().await {
                if let iced_runtime::Action::Output(Message::ComposeExtras(
                    ComposeExtrasEvent::GifMade(room, made),
                )) = action
                {
                    return Some((room, made));
                }
            }
            None
        })
        .expect("the GIF made");
    assert_eq!(room, "discord:10:99");
    let made = made.expect("a GIF");
    std::fs::remove_dir_all(made.parent().expect("its folder")).ok();
}

fn pasted(app: &mut App, which: Writing, text: &str) {
    let _ = app.update(Message::Write(Write::Pasted(
        which,
        Some(text.to_owned()),
        false,
    )));
}

const CELLS: &str = "Name\tQty\r\nTea\t2\r\nCoffee\t12\r\n";
const OFFER: &str = "This looks like a table";

/// Paste Tables: cells go in as ever, then a click makes them a table; what's
/// typed after ends the offer.
#[test]
fn cells_pasted_are_offered_as_a_table() {
    let (mut app, _folder) = preview();
    pasted(&mut app, Writing::Draft, CELLS);
    assert!(app.composer.table.is_none(), "off");
    let plain = app.composer.draft.text();
    assert!(plain.contains("Coffee"));
    app.composer.draft.reset("");

    set(&mut app, Setting::On(ComposeExtras::PasteTables, true));
    pasted(
        &mut app,
        Writing::Draft,
        "See you at eight,\nbring the cards.",
    );
    assert!(!shows(&app, OFFER), "no table");
    compose_text(&mut app, "");
    pasted(&mut app, Writing::Draft, CELLS);
    assert_eq!(app.composer.draft.text(), plain, "pasted as ever");
    assert!(shows(&app, OFFER) && shows(&app, "Markdown Table"));
    interact(&mut app, |ui| {
        ui.click("Code Block").expect("Code Block");
    });
    let written = app.composer.draft.text();
    assert!(
        written.starts_with("```\nName    Qty\n------  ---\nTea       2\nCoffee   12\n```"),
        "{written:?}"
    );
    assert_eq!(app.client.state().draft(), written, "the core's too");
    assert!(!shows(&app, OFFER));

    // The X leaves the cells, and so does typing on.
    compose_text(&mut app, "");
    pasted(&mut app, Writing::Draft, CELLS);
    let _ = app.update(Message::ComposeExtras(ComposeExtrasEvent::Table(
        crate::table_paste::Event::Keep,
    )));
    assert_eq!(app.composer.draft.text(), plain);
    assert!(!shows(&app, OFFER));
    compose_text(&mut app, "");
    pasted(&mut app, Writing::Draft, CELLS);
    compose_text(&mut app, "something else");
    assert!(app.composer.table.is_none());

    // Without Markdown Tables this window would draw none.
    app.layout.prefs.markdown_tables = Some(false);
    compose_text(&mut app, "");
    pasted(&mut app, Writing::Draft, CELLS);
    assert!(shows(&app, "Code Block") && !shows(&app, "Markdown Table"));
}

fn compose_text(app: &mut App, text: &str) {
    crate::composer::replace_text(app, Writing::Draft, text.to_owned(), text.len());
}

fn answers(app: &mut App, event: crate::answer_tray::Event) {
    let _ = app.update(Message::ComposeExtras(ComposeExtrasEvent::Answers(event)));
}

fn gather(app: &mut App, item: &str) {
    let _ = compose_extras::menu_act(
        app,
        crate::answer_tray::ROW,
        Some(item.to_owned()),
        iced::Task::none(),
    );
}

/// Whether `item`'s menu has Answer Tray's row, and what it says.
fn answer_row(app: &App, item: &str) -> Option<String> {
    let said = app.client.state().message(item).expect("the message");
    crate::answer_tray::message_row(app, said).map(|row| row.label.to_string())
}

/// Two messages of others in #general, to answer.
fn two_asked() -> (App, tempfile::TempDir) {
    let (mut app, folder) = in_general();
    change(&mut app, |state| {
        let asked = |item: &str, author: &str, body: &str| {
            Arc::new(backcord_core::chat::ChatMessage {
                id: item.into(),
                item: item.into(),
                author: author.into(),
                sender: "discord:61".into(),
                body: body.into(),
                timestamp: 1,
                can_reply: true,
                ..Default::default()
            })
        };
        state.messages = Arc::new(vec![
            asked("a", "Riley", "Tonight?"),
            asked("b", "Sam", "Who asked @everyone?"),
        ]);
    });
    (app, folder)
}

const GENERAL: &str = "discord:10:11";

/// Answer Tray: messages gathered, answered and put in another order go as
/// one message, within the limit.
#[test]
fn messages_gathered_are_answered_in_one() {
    use crate::answer_tray::Event as Answers;
    let (mut app, _folder) = two_asked();
    assert_eq!(answer_row(&app, "a"), None, "off");
    set(&mut app, Setting::On(ComposeExtras::AnswerTray, true));
    assert_eq!(answer_row(&app, "a").as_deref(), Some("Add to Answer Tray"));
    gather(&mut app, "a");
    gather(&mut app, "b");
    assert_eq!(
        answer_row(&app, "a").as_deref(),
        Some("Remove from Answer Tray")
    );
    assert!(shows(&app, "Riley: Tonight?") && shows(&app, "Sam: Who asked @everyone?"));
    assert!(shows(&app, "Remove All"));

    // Nothing answered yet: nothing goes.
    answers(&mut app, Answers::Send(Writing::Draft));
    assert!(shows(&app, "Riley: Tonight?"));

    let typed = |item: &str, text: String| Answers::Typed(GENERAL.into(), item.into(), text);
    answers(&mut app, Answers::Moved(GENERAL.into(), 1, 0));
    answers(&mut app, typed("b", "x".repeat(2001)));
    answers(&mut app, Answers::Send(Writing::Draft));
    assert!(shows(&app, "Riley: Tonight?"), "too long to go");

    answers(&mut app, typed("b", "Not me".into()));
    answers(&mut app, typed("a", "At eight".into()));
    // What Send makes of it, the composer's own text last: a question
    // before sending would leave it there.
    compose_text(&mut app, "Bye");
    answers(&mut app, Answers::Send(Writing::Draft));
    // The message sent quotes "Riley: Tonight?" too: the tray is known by
    // its button, and by what the message's menu offers again.
    assert!(!shows(&app, "Remove All"), "the tray went");
    assert_eq!(answer_row(&app, "a").as_deref(), Some("Add to Answer Tray"));
    let state = app.client.state();
    let sent = state.messages.last().map(|last| last.body.clone());
    let expected = "> **Sam:** Who asked everyone?\nNot me\n> **Riley:** Tonight?\nAt eight\nBye";
    assert!(
        state.draft() == expected || sent.as_deref() == Some(expected),
        "{:?} {sent:?}",
        state.draft()
    );
}

/// What the chat covers isn't gathered, and one taken out again leaves no
/// tray.
#[test]
fn covered_messages_arent_gathered() {
    let (mut app, _folder) = two_asked();
    set(&mut app, Setting::On(ComposeExtras::AnswerTray, true));
    gather(&mut app, "a");
    assert!(shows(&app, "Riley: Tonight?"));
    gather(&mut app, "a");
    assert!(!shows(&app, "Riley: Tonight?"));
    change(&mut app, |state| {
        for message in Arc::make_mut(&mut state.messages) {
            Arc::make_mut(message).blocked = true;
        }
    });
    assert_eq!(answer_row(&app, "a"), None);
    gather(&mut app, "a");
    assert!(!shows(&app, "Riley: Tonight?"));
}

/// Beside the conversation, at its narrowest and in Italian, both bars keep
/// their words inside.
#[test]
fn the_bars_beside_the_chat_hold_their_italian_words() {
    use backcord_iced_kit::i18n;
    super::install_fonts();
    let (mut app, _folder) = super::threads::thread_beside();
    app.layout.aside_width = Some(320.0);
    set(&mut app, Setting::On(ComposeExtras::PasteTables, true));
    set(&mut app, Setting::On(ComposeExtras::AnswerTray, true));
    gather(&mut app, "t0");
    pasted(&mut app, Writing::Aside, CELLS);
    let _italian = i18n::italian_here();
    for words in ["Tabella Markdown", "Blocco di codice", "Rimuovi tutto"] {
        assert!(shows(&app, words), "{words}");
    }
    let window = app.shell.frame;
    let panel = iced::Rectangle::new(
        iced::Point::new(window.width - 320.0, 0.0),
        iced::Size::new(320.0, window.height),
    );
    let mut spilt = Vec::new();
    interact(&mut app, |ui| spilt = super::shop::spilling(ui, panel));
    spilt.retain(|words| {
        ["Tabella", "Blocco", "Rimuovi tutto", "Sembra", "Sam: "]
            .iter()
            .any(|ours| words.contains(ours))
    });
    assert!(spilt.is_empty(), "{spilt:#?}");
}
