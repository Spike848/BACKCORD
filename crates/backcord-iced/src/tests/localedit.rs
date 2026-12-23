//! Status Alerts and Local Edits: their cards in Plugins start off, a
//! person chosen from their menu is kept with their events, and an edit
//! written in Local Edits' dialog is kept, listed and removed.

use backcord_core::{
    backcord_discord::localedit::{self as edits, Edit, Kind},
    localedit_status as status,
};

use super::{interact, preview, shows};
use crate::{
    app::Message,
    settings::{
        Event, Extra, Pref, Section,
        localedit::{Field, Setting, Target, open_status},
    },
};

fn stored(folder: &tempfile::TempDir) -> serde_json::Value {
    serde_json::from_slice(&{
        crate::layout::flush(folder.path());
        std::fs::read(folder.path().join("layout.json")).expect("the layout")
    })
    .expect("json")
}

fn set(app: &mut crate::app::App, setting: Setting) {
    let _ = app.update(Message::Settings(Event::Pref(Pref::LocalEdit(setting))));
}

#[test]
fn status_alerts_keep_the_people_chosen_and_their_events() {
    let (mut app, folder) = preview();
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    // Their cards are in Plugins, each off and in a section.
    let switches = crate::settings::plugin_switches(app.ctx());
    for name in ["Status Alerts", "Local Edits"] {
        let card = switches
            .iter()
            .find(|switch| switch.name == name)
            .unwrap_or_else(|| panic!("{name}'s card"));
        assert!(!card.on, "{name} starts off");
        assert!(crate::settings::PluginGroup::of(&card.flip).is_some());
    }
    assert_eq!(app.layout.prefs.status_alerts, None, "off unless turned on");
    assert_eq!(app.layout.prefs.local_edits, None, "off unless turned on");
    set(&mut app, Setting::StatusOn(true));
    assert_eq!(stored(&folder)["status_alerts"], true);

    // Status alerts…, from someone's menu: they're chosen, for everything,
    // and the settings open on them.
    let _ = open_status(&mut app, "424242");
    assert_eq!(
        app.layout.prefs.status_alert_people["424242"].1,
        status::EVERY
    );
    assert!(shows(&app, "Comes online"));
    assert!(shows(&app, "Changes custom status"));
    assert!(!shows(&app, "FOR EVERY FRIEND"), "friends only once chosen");
    interact(&mut app, |ui| {
        ui.click("Goes offline").expect("the switch");
    });
    assert_eq!(
        app.layout.prefs.status_alert_people["424242"].1,
        status::EVERY & !status::OFFLINE
    );
    assert_eq!(
        stored(&folder)["status_alert_people"]["424242"][1],
        status::EVERY & !status::OFFLINE
    );
    interact(&mut app, |ui| {
        ui.click("All my friends").expect("the switch");
    });
    assert!(shows(&app, "FOR EVERY FRIEND"));
    assert_eq!(app.layout.prefs.status_alerts_friends, Some(true));
    assert_eq!(
        app.layout.prefs.status_alerts_dnd, None,
        "quiet unless chosen"
    );
    interact(&mut app, |ui| {
        ui.click("No alerts while I'm in Do Not Disturb")
            .expect("the switch");
    });
    assert_eq!(stored(&folder)["status_alerts_dnd"], false);
    set(&mut app, Setting::StatusCooldown("45s".into()));
    assert_eq!(stored(&folder)["status_alerts_cooldown"], "45");
    interact(&mut app, |ui| {
        ui.click("Remove").expect("the button");
    });
    assert!(app.layout.prefs.status_alert_people.is_empty());
    assert!(shows(
        &app,
        "Nobody yet. Right-click someone and choose Status alerts…"
    ));
    set(&mut app, Setting::StatusOn(false));
    assert_eq!(stored(&folder)["status_alerts"], false);
}

#[test]
fn a_local_edit_is_written_listed_and_removed() {
    let (mut app, folder) = preview();
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    set(&mut app, Setting::EditsOn(true));
    assert_eq!(stored(&folder)["local_edits"], true);
    // A role of its own id, as the other tests share the kept edits.
    let role = "990000000000000017";
    app.layout.prefs.localedit_target = Some(Target {
        kind: Kind::Role,
        id: role.into(),
        edit: Edit {
            was: "Mods".into(),
            server: "990000000000000001".into(),
            ..Edit::default()
        },
    });
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::LocalEdits))));
    assert!(shows(&app, "ROLE: Mods"));
    assert!(shows(&app, "Local name") && shows(&app, "Local colour"));
    assert!(!shows(&app, "Local icon (picture link)"), "a server's");
    set(&mut app, Setting::Edit(Field::Name, "Sheriffs".into()));
    set(&mut app, Setting::Edit(Field::Colour, "#ff8800".into()));
    // Written, not kept yet: nothing is saved or shown until Save.
    assert!(
        edits::get(Kind::Role, role).is_none(),
        "a draft until saved"
    );
    assert!(shows(&app, "Save"));
    set(&mut app, Setting::EditSave);
    let kept = edits::get(Kind::Role, role).expect("kept");
    assert_eq!(
        (kept.name.as_str(), kept.rgb()),
        ("Sheriffs", Some(0x00ff_8800))
    );
    assert!(shows(&app, "Role · Mods → Sheriffs, #ff8800"));
    // Reset: Discord's again, and nothing kept of it.
    interact(&mut app, |ui| {
        ui.click("Reset").expect("the button");
    });
    assert!(edits::get(Kind::Role, role).is_none());
    assert!(!shows(&app, "Role · Mods → Sheriffs, #ff8800"));
    // Written again, then removed from the list.
    set(&mut app, Setting::Edit(Field::Name, "Sheriffs".into()));
    interact(&mut app, |ui| {
        ui.click("Save").expect("the button");
    });
    assert!(edits::get(Kind::Role, role).is_some());
    set(&mut app, Setting::EditRemove(Kind::Role, role.into()));
    assert!(edits::get(Kind::Role, role).is_none());
    assert_eq!(app.layout.prefs.localedit_target, None);
    set(&mut app, Setting::EditsOn(false));
    assert_eq!(stored(&folder)["local_edits"], false);
}

#[test]
fn a_servers_icon_takes_a_picture_file_and_refuses_another_kind() {
    let (mut app, _folder) = preview();
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    let server = "990000000000000023";
    app.layout.prefs.localedit_target = Some(Target {
        kind: Kind::Server,
        id: server.into(),
        edit: Edit {
            was: "Guild".into(),
            server: server.into(),
            ..Edit::default()
        },
    });
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::LocalEdits))));
    assert!(shows(&app, "Local icon (picture link)"));
    assert!(shows(&app, "Choose a picture file…"));
    let place = (Kind::Server, server.to_owned());
    set(
        &mut app,
        Setting::Picked(
            Field::Icon,
            place.clone(),
            Some("/tmp/bc-n4-notes.txt".into()),
        ),
    );
    assert!(edits::get(Kind::Server, server).is_none(), "not a picture");
    set(&mut app, Setting::Picked(Field::Icon, place.clone(), None));
    // A picture chosen for a place no longer edited isn't this one's.
    set(
        &mut app,
        Setting::Picked(
            Field::Banner,
            (Kind::Channel, server.to_owned()),
            Some("/tmp/bc-n4-banner.webp".into()),
        ),
    );
    assert!(edits::get(Kind::Server, server).is_none(), "another's");
    set(
        &mut app,
        Setting::Picked(Field::Banner, place, Some("/tmp/bc-n4-banner.webp".into())),
    );
    let kept = edits::get(Kind::Server, server).expect("kept at once");
    assert_eq!(kept.banner, "file:///tmp/bc-n4-banner.webp");
    assert!(edits::local_file(&kept.banner).is_some());
    set(&mut app, Setting::EditRemove(Kind::Server, server.into()));
    assert!(edits::get(Kind::Server, server).is_none());
}
