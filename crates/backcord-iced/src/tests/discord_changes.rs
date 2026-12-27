//! What Discord changed, in Settings: it lists what BACKCORD noticed, marks
//! what came since it was last open, and clears.

use backcord_core::backcord_discord::changes;
use backcord_iced_kit::i18n;

use super::{install_fonts, present, preview, settings::open};
use crate::{
    app::{App, Message},
    settings::{Event, Section, discord_changes},
};

/// Whether the page marks the change named `detail` new.
fn is_new(app: &App, detail: &str) -> bool {
    let looked = app.win.settings.get().expect("Settings").changes_looked;
    changes::list()
        .iter()
        .any(|change| change.what.detail() == detail && change.first > looked)
}

#[test]
fn the_page_lists_marks_and_clears_what_changed() {
    install_fonts();
    changes::on_this_thread_alone();
    let (mut app, _folder) = preview();
    open(&mut app, Section::DiscordChanges);
    assert!(present(&app, "Nothing noticed so far."));
    assert!(!present(&app, "Copy Report"));

    changes::event("GUILD_TELEPORT_START");
    // Come back to later, it's new since the page was open.
    open(&mut app, Section::Help);
    std::thread::sleep(std::time::Duration::from_millis(5));
    changes::event_with(
        "GUILD_TELEPORT_END",
        &serde_json::json!({"guild_id": "1", "states": [{"user_id": "2"}]}),
    );
    open(&mut app, Section::DiscordChanges);
    assert!(present(&app, "New event") && present(&app, "GUILD_TELEPORT_START"));
    assert!(present(&app, "GUILD_TELEPORT_END") && is_new(&app, "GUILD_TELEPORT_END"));
    // Its fields and their types, two levels deep, and none of their values.
    let fields = "guild_id: text, states: list, states[]: object, states[].user_id: text";
    assert!(present(&app, &i18n::tf("Fields: {}", &[fields.to_owned()])));
    // Opened once more, it isn't new any longer.
    std::thread::sleep(std::time::Duration::from_millis(5));
    open(&mut app, Section::Help);
    open(&mut app, Section::DiscordChanges);
    assert!(present(&app, "GUILD_TELEPORT_END") && !is_new(&app, "GUILD_TELEPORT_END"));

    let _ = app.update(Message::Settings(Event::DiscordChanges(
        discord_changes::Event::Copy,
    )));
    assert_eq!(changes::list().len(), 2, "copying takes nothing away");
    let _ = app.update(Message::Settings(Event::DiscordChanges(
        discord_changes::Event::Clear,
    )));
    assert!(changes::list().is_empty());
    assert!(present(&app, "Nothing noticed so far."));
}

#[test]
fn every_title_has_its_italian() {
    use changes::{Shape, What};
    let field = |found| What::Field {
        place: String::new(),
        field: String::new(),
        wanted: Shape::Text,
        found,
    };
    for what in [
        What::Event(String::new()),
        What::Opcode(0),
        What::VoiceOpcode(0),
        What::Unreadable(String::new()),
        field(Shape::Missing),
        field(Shape::Number),
        What::Refused {
            route: String::new(),
            status: 404,
            code: None,
        },
        What::Kind {
            of: String::new(),
            number: 0,
        },
    ] {
        assert!(i18n::known(what.title()), "{}", what.title());
    }
}
