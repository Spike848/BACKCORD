//! Settings: opened and closed as a popup, the column of pages and its
//! search, and what's kept across a restart.

use super::{change, interact, local, present, preview, shows, start};
use crate::{
    app::{
        App, Message,
        layers::{Layer, Popup},
    },
    settings::{Event, Section},
};

/// Settings on a section, in a window tall enough to show its whole page.
pub(super) fn open(app: &mut App, section: Section) {
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(app);
    let _ = app.update(Message::Settings(Event::Open(section)));
}

/// Whether a message brings the Clips Gallery's clips.
pub(super) fn clips_listed(message: &Message) -> bool {
    matches!(
        message,
        Message::Settings(Event::Clips(crate::settings::ClipsEvent::Listed(..)))
    )
}

pub(super) fn stored(folder: &tempfile::TempDir) -> serde_json::Value {
    serde_json::from_slice(&{
        crate::layout::flush(folder.path());
        std::fs::read(folder.path().join("layout.json")).expect("the layout")
    })
    .expect("JSON")
}

/// A video's download starts from a message, with Settings closed, and says
/// how it went; and a file chosen as they closed is still taken.
#[test]
fn what_was_waited_for_is_kept_with_settings_closed() {
    let (mut app, folder) = preview();
    let _ = app.update(Message::Settings(Event::VideoDownloaded(Err(
        "gone".to_owned()
    ))));
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("Couldn't download the video: gone")
    );
    let _ = app.update(Message::Settings(Event::SoundPadPicked(vec![
        "horn.mp3".into(),
    ])));
    assert_eq!(stored(&folder)["soundpad_sounds"][0], "horn.mp3");
    // Export Friends' file is written off the window's thread.
    let saved = "Saved 2 friends to friends.csv";
    let _ = app.update(Message::Settings(Event::FriendsWritten(saved.into())));
    assert_eq!(app.client.state().notice.as_deref(), Some(saved));
    // Not a theme: the notice says so, as the page would.
    let _ = app.update(Message::Settings(Event::Theme(
        crate::settings::ThemeEvent::Imported(Some(("notes.json".into(), "{}".into()))),
    )));
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("This file is not a BACKCORD theme.")
    );
    assert!(app.win.settings.get().is_none());
}

/// A feature's dialog goes with the page it was over, and Bulk Actions'
/// lists with Settings, however they close: a notification's click closes
/// them under the dialog.
#[test]
fn a_features_dialog_goes_with_its_page_and_with_settings() {
    use crate::settings::Extra;
    let (mut app, _folder) = preview();
    let bulk = || Message::Settings(Event::Extra(Some(Extra::BulkActions)));
    open(&mut app, Section::Extras);
    let _ = app.update(bulk());
    assert!(app.client.state().mass_actions.is_some());
    // As the command palette goes to another page.
    let _ = app.open_settings(Section::Voice);
    let shown = app.win.settings.get().expect("Settings");
    assert_eq!(shown.extra_open(), None);
    assert!(app.client.state().mass_actions.is_none());

    open(&mut app, Section::Extras);
    let _ = app.update(bulk());
    let _ = app.close_settings();
    assert!(app.client.state().mass_actions.is_none());
}

/// Settings open moving, once: their motion starts as they open, stays
/// through what's done in them, and turns to closing as they close, the
/// Settings closed kept, taking nothing, until they've been drawn going.
#[test]
fn settings_open_and_close_as_a_popup() {
    let (mut app, _folder) = preview();
    assert!(app.popups_moving().is_empty());
    open(&mut app, Section::Account);
    let opening = app.popups_moving();
    assert_eq!(opening.len(), 1, "Settings' motion");
    assert!(!opening[0].1, "opening");
    open(&mut app, Section::Appearance);
    assert_eq!(
        app.popups_moving(),
        opening,
        "the same motion, not a new one"
    );
    let _ = app.update(Message::Settings(Event::Close));
    assert!(app.win.settings.get().is_none(), "closed");
    assert!(app.win.settings.leaving().is_some(), "drawn going");
    assert_eq!(app.popups_moving(), [(opening[0].0, true)], "closing");
    // Escape is the window's again while they go.
    assert!(app.layers().all(|layer| layer != Layer::Settings));
    let _ = app.update(Message::PopupGone(Popup::Layer(Layer::Settings)));
    assert!(app.win.settings.leaving().is_none(), "gone");
    assert!(app.popups_moving().is_empty());
}

/// A plug-in's dialog goes by itself as it's closed, but with Settings,
/// and only with them, as they close under it.
#[test]
fn a_dialog_in_settings_closing_goes_with_them_and_leaves_nothing() {
    use crate::settings::Extra;
    use crate::widgets::{come, ghost, motion};
    let (mut app, _folder) = preview();
    let bulk = |open: bool| Message::Settings(Event::Extra(open.then_some(Extra::BulkActions)));
    open(&mut app, Section::Extras);
    let _ = app.update(bulk(true));
    // It moves here, as in the window.
    come::set_arrivals(true);
    motion::set_reduce_motion(false);
    // From frame to frame on a clock of its own: on a busy machine, or as
    // the drawing waits for another test's corners, more time than the
    // dialog takes to go passed between two.
    let mut now = std::time::Instant::now();
    // How much of the dialog is drawn going after a frame.
    let mut after_frame = |app: &App, came_in: bool| {
        now += std::time::Duration::from_millis(16);
        motion::hold_time(Some(now));
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let mut frame = || {
            let redraw = iced::window::Event::RedrawRequested(std::time::Instant::now());
            ui.simulate([iced::Event::Window(redraw)]);
            let _ = super::drawn(&mut ui);
        };
        frame();
        if came_in {
            now += std::time::Duration::from_millis(600);
            motion::hold_time(Some(now));
            frame();
        }
        ghost::still_open("settings-extra", 0, now)
    };
    assert_eq!(after_frame(&app, true), 0.0, "open");
    let _ = app.update(bulk(false));
    assert!(after_frame(&app, false) > 0.0, "closed alone, it goes");
    let _ = app.update(bulk(true));
    assert_eq!(after_frame(&app, true), 0.0, "open again");
    let _ = app.update(Message::Settings(Event::Close));
    assert!(app.win.settings.leaving().is_some(), "drawn going");
    for _ in 0..3 {
        assert_eq!(after_frame(&app, false), 0.0, "in Settings alone");
    }
    let _ = app.update(Message::PopupGone(Popup::Layer(Layer::Settings)));
    assert_eq!(after_frame(&app, false), 0.0, "nothing after them");
    motion::hold_time(None);
}

/// Settings opened again as they close are the new ones, opening: the
/// ones going go at once.
#[test]
fn settings_opened_again_as_they_close_open_anew() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    let _ = app.update(Message::Settings(Event::Close));
    open(&mut app, Section::Appearance);
    assert!(app.win.settings.leaving().is_none());
    let moving = app.popups_moving();
    assert_eq!(moving.len(), 1);
    assert!(!moving[0].1, "opening");
}

#[test]
fn preferences_are_kept_across_a_restart() {
    let (mut app, folder) = preview();
    // The newest message sent at a time of its own, as Discord's are.
    change(&mut app, |state| {
        let mut messages = (*state.messages).clone();
        let last = messages.last_mut().expect("a message");
        let mut message = (**last).clone();
        message.timestamp = 1_790_000_000;
        *last = std::sync::Arc::new(message);
        state.messages = std::sync::Arc::new(messages);
    });
    open(&mut app, Section::Messages);
    interact(&mut app, |ui| {
        ui.click("12-hour").expect("the clock");
    });
    interact(&mut app, |ui| {
        ui.click("Show seconds").expect("the switch");
    });
    interact(&mut app, |ui| {
        ui.click("Collapse long messages").expect("the switch");
    });
    interact(&mut app, |ui| {
        ui.click("Large").expect("the text size");
    });
    assert!(app.layout.prefs.twelve_hour_clock && app.layout.prefs.clock_seconds);
    // The timeline's times follow at once: 9:41:05 PM, say.
    let time = &app.timeline.looks.last().expect("a message").time;
    assert!(
        time.matches(':').count() == 2 && (time.ends_with("AM") || time.ends_with("PM")),
        "{time}"
    );
    open(&mut app, Section::Notifications);
    interact(&mut app, |ui| {
        ui.click("Show desktop notifications").expect("the switch");
    });
    open(&mut app, Section::Advanced);
    interact(&mut app, |ui| {
        ui.click("Developer Mode").expect("the switch");
    });
    let again = start(&folder, true);
    let prefs = &again.layout.prefs;
    assert!(prefs.twelve_hour_clock && prefs.clock_seconds);
    assert!(again.layout.collapse_long && again.layout.developer_mode);
    assert_eq!(prefs.text_size, Some(2));
    assert_eq!(prefs.notifications, Some(false));
    // `layout.json` keeps them under the keys older versions wrote.
    let layout = stored(&folder);
    assert_eq!(layout["twelve_hour_clock"], true);
    assert_eq!(layout["notifications"], false);
}

/// Every key the core tags has its tag in Settings' pages.
#[test]
fn every_tagged_setting_has_its_tag() {
    let pages = [
        include_str!("../settings/pages/mod.rs"),
        include_str!("../settings/pages/about.rs"),
        include_str!("../settings/pages/account.rs"),
        include_str!("../settings/pages/advanced.rs"),
        include_str!("../settings/pages/discord.rs"),
        include_str!("../settings/pages/games.rs"),
        include_str!("../settings/pages/messages.rs"),
        include_str!("../settings/pages/notifications.rs"),
    ]
    .concat();
    for tag in &backcord_core::new_tags::NEW {
        assert!(
            pages.contains(&format!("self.fresh(\"{}\")", tag.key)),
            "{}",
            tag.key
        );
    }
}

#[test]
fn a_layout_key_of_the_wrong_kind_loses_only_itself() {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    std::fs::write(
        folder.path().join("layout.json"),
        r#"{"theme": "backdoor", "collapse_long": "yes", "members_hidden": true}"#,
    )
    .expect("the layout");
    let app = start(&folder, true);
    assert_eq!(app.theme.id, "backdoor");
    assert!(app.layout.members_hidden);
    assert!(!app.layout.collapse_long);
}

#[test]
fn edit_profile_from_settings_closes_them_under_the_editor() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| state.discord_user = Some("42".into()));
    open(&mut app, Section::Account);
    let _ = app.update(Message::Settings(Event::EditProfile));
    assert!(
        app.client.state().profile_editor.is_some(),
        "the editor opens"
    );
    assert!(app.win.settings.get().is_none(), "Settings close under it");
}

/// Account folds its three pages under it in the column, unfolds showing
/// Account Info, and a search finds a page by its name.
#[test]
fn account_folds_its_pages_and_a_search_finds_them() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    assert!(shows(&app, "Password & Security"));
    assert!(shows(&app, "Account Status"));
    let _ = app.update(Message::Settings(Event::FoldAccount));
    assert!(!present(&app, "Password & Security"), "folded away");
    let _ = app.update(Message::Settings(Event::FoldAccount));
    assert!(shows(&app, "Password & Security"), "unfolded");
    interact(&mut app, |ui| {
        ui.click("Password & Security").expect("its row");
    });
    assert_eq!(
        app.win
            .settings
            .get()
            .map(crate::settings::Settings::section),
        Some(Section::PasswordSecurity)
    );
    assert!(shows(&app, "YubiKey"), "the preview's security key");
    assert!(!present(&app, "CURRENT DEVICE"), "on their own page");
    let _ = app.update(Message::Settings(Event::Search("status".into())));
    assert!(shows(&app, "Account Status"));
    assert!(!present(&app, "Themes"));
}

/// The column has what's used most first, what's alike together and billing
/// last, then What's New and the way out.
#[test]
fn the_column_goes_from_what_is_used_most_to_billing() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    let mut above = 0.0;
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    for row in [
        "User Settings",
        "Password & Security",
        "Account Status",
        "Devices",
        "Connections",
        "Authorized Apps",
        "Family Center",
        "App Settings",
        "Themes",
        "Chat",
        "Notifications",
        "Voice & Video",
        "Keybinds",
        "Language",
        "Accessibility",
        "Performance",
        "Advanced",
        "PLUGINS",
        "Plugins",
        "Privacy & Security",
        "Security",
        "Data & Privacy",
        "Streamer Mode",
        "Services & Privacy",
        "Games & Clips",
        "Game Overlay",
        "Clips",
        "BACKCORD",
        "Updates",
        "Help",
        "Billing Settings",
        "Nitro",
        "Server Boost",
        "Subscriptions",
        "Gift Inventory",
        "Billing",
        "What's New",
        "Back to sign in",
    ] {
        // The column's own, left of the page, under the last one: a name can
        // be a page's title or be in the window behind too.
        let found = ui.find(
            |candidate: iced_test::selector::Candidate<'_>| match candidate {
                iced_test::selector::Candidate::Text {
                    content,
                    visible_bounds: Some(bounds),
                    ..
                } if content == row && bounds.y > above && (72.0..320.0).contains(&bounds.x) => {
                    Some(bounds)
                }
                _ => None,
            },
        );
        above = found.unwrap_or_else(|_| panic!("{row} in its place")).y;
    }
    drop(ui);
    interact(&mut app, |ui| {
        ui.click("What's New").expect("its row");
    });
    assert_eq!(
        app.win
            .settings
            .get()
            .map(crate::settings::Settings::section),
        Some(Section::About)
    );
}

/// The names these pages had before still find them.
#[test]
fn old_names_find_the_new_pages() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::About);
    for (old, new) in [
        ("messages", "Chat"),
        ("stream proof", "Streamer Mode"),
        ("privacy & safety", "Data & Privacy"),
        ("appearance", "Themes"),
        ("game activity", "Registered Games"),
    ] {
        let _ = app.update(Message::Settings(Event::Search(old.into())));
        // Registered Games is left out of the preview.
        assert_eq!(present(&app, new), new != "Registered Games", "{old}");
    }
}

/// The column's head: a name that draws nothing gives way to the username,
/// and one with a display name style is drawn in it.
#[test]
fn the_columns_head_never_loses_the_name_and_draws_its_style() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Voice);
    change(&mut app, |state| {
        state.account_name = Some("\u{3164}\u{200b}".into());
        state.account_username = Some("alice.b".into());
    });
    assert!(shows(&app, "alice.b"));
    // One in a style is drawn as a picture: no plain words of it are left in
    // the head.
    let head = |app: &App| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        ui.find(
            |candidate: iced_test::selector::Candidate<'_>| match candidate {
                iced_test::selector::Candidate::Text {
                    content: "Alice",
                    visible_bounds: Some(bounds),
                    ..
                } if bounds.y < 160.0 && (72.0..340.0).contains(&bounds.x) => Some(bounds),
                _ => None,
            },
        )
        .is_ok()
    };
    change(&mut app, |state| state.account_name = Some("Alice".into()));
    assert!(head(&app));
    change(&mut app, |state| {
        state.account_style = Some(backcord_core::chat::NameStyle::new(
            11,
            2,
            &[0xff_00_00, 0x00_00_ff],
        ));
    });
    assert!(!head(&app), "in its style");
}

/// Advanced shows what the pictures kept on disk take, the sizes they may
/// take, and Clear, which has nothing to clear in the preview.
#[test]
fn advanced_shows_the_picture_cache_and_its_sizes() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Advanced);
    for words in [
        "PICTURE CACHE",
        "256 MB",
        "512 MB",
        "4 GB",
        "0 MB in 0 files",
        "Clear cache",
    ] {
        assert!(shows(&app, words), "{words}");
    }
}

/// Advanced's Settings Backup: Export and Import settings; a backup read
/// lists what it changes, old and new, and Apply writes it; a file that
/// isn't one says so.
#[test]
fn a_settings_backup_shows_what_it_changes_and_applies() {
    use crate::settings::backup;
    let (mut app, folder) = preview();
    open(&mut app, Section::Advanced);
    for words in ["SETTINGS BACKUP", "Export settings", "Import settings"] {
        assert!(shows(&app, words), "{words}");
    }
    let made = tempfile::tempdir_in(super::local()).expect("a folder");
    std::fs::write(made.path().join("layout.json"), r#"{"compact": true}"#).expect("a layout");
    let file = backup::export(made.path()).expect("exported").to_string();
    let restore = backup::read(folder.path(), file.as_bytes()).expect("a backup");
    let count = restore.changes.len();
    let read = |read| Message::Settings(Event::Backup(backup::Event::Read(Some(read))));
    let _ = app.update(read(Ok(std::sync::Arc::new(restore))));
    let settings = if count == 1 { "setting" } else { "settings" };
    assert!(shows(&app, &format!("{count} {settings} will change:")));
    assert!(shows(&app, "Compact: Default → On"));
    assert!(shows(
        &app,
        "Apply restarts BACKCORD to use them, leaving any call."
    ));
    interact(&mut app, |ui| {
        ui.click("Apply").expect("Apply");
    });
    assert_eq!(stored(&folder)["compact"], serde_json::json!(true));
    let kept = backup::copies::list(folder.path());
    let undo = backup::copies::undoes(&kept).expect("an import can be undone");
    assert_eq!(undo.why, backup::copies::Why::Restore);
    assert!(
        app.win
            .settings
            .get()
            .is_none_or(|settings| settings.backup.restore.is_none())
    );
    let _ = app.update(read(
        backup::read(folder.path(), b"not a backup").map(std::sync::Arc::new),
    ));
    open(&mut app, Section::Advanced);
    assert!(shows(&app, "This file isn't a BACKCORD settings backup."));
}

/// A section's Reset copies the settings first: Advanced lists the copy, and
/// Undo asks, then puts back what was reset. Locked, none of it is taken.
#[test]
fn a_reset_is_undone_from_advanced_but_not_under_the_lock() {
    use crate::{free_layout, settings::backup};
    let (mut app, folder) = preview();
    let _ = app.update(Message::FreeLayout(free_layout::Event::RailRight(true)));
    let _ = app.update(Message::FreeLayout(free_layout::Event::Reset));
    assert_ne!(
        stored(&folder)["ui_rail_right"],
        serde_json::json!(true),
        "reset"
    );
    backup::copies::finish();
    open(&mut app, Section::Advanced);
    let kept = backup::copies::list(folder.path());
    let undo = backup::copies::undoes(&kept).expect("it can be undone");
    let event = |event| Message::Settings(Event::Backup(event));
    let _ = app.update(event(backup::Event::Listed(kept)));
    assert!(shows(&app, "Copy the settings every day"));
    interact(&mut app, |ui| {
        ui.click("Undo the last reset").expect("Undo");
    });
    assert!(shows(
        &app,
        &format!("Put back the settings of {}?", undo.when())
    ));
    assert!(shows(&app, "Restore and restart"));

    for asked in [
        backup::Event::Apply,
        backup::Event::PutBack,
        backup::Event::Ask(Some((undo, backup::copies::Why::Undo))),
    ] {
        assert!(crate::app_lock::refuses(&event(asked)));
    }
    let task = app.update(event(backup::Event::PutBack));
    super::bring(&mut app, task, |message| {
        matches!(
            message,
            Message::Settings(Event::Backup(backup::Event::Restored(Ok(()))))
        )
    });
    assert_eq!(stored(&folder)["ui_rail_right"], serde_json::json!(true));
}

/// Check the copies says under each what it brings back, and restores none.
#[test]
fn the_copies_are_checked_from_advanced() {
    use crate::settings::backup::{self, copies};
    let (mut app, folder) = preview();
    crate::layout::store(folder.path(), "zoom", 1.25);
    copies::before_reset(folder.path());
    copies::finish();
    open(&mut app, Section::Advanced);
    assert!(!shows(&app, "Check the copies"), "none listed yet");
    let event = |event| Message::Settings(Event::Backup(event));
    let kept = copies::list(folder.path());
    let _ = app.update(event(backup::Event::Listed(kept)));
    interact(&mut app, |ui| {
        ui.click("Check the copies").expect("Check the copies");
    });
    assert!(shows(&app, "Checking the copies…"));
    let mut checks = copies::check_all(folder.path());
    assert_eq!(checks.len(), 1);
    let Ok(checked) = &mut checks[0].1 else {
        panic!("it opens: {checks:?}");
    };
    checked.settings = 214;
    checked.missing = 2;
    checked.unread = vec!["Compact".into()];
    let _ = app.update(event(backup::Event::Checked(checks)));
    let found =
        "Opens: 214 settings · Not read any more: Compact · 2 pictures or sounds are missing";
    assert!(shows(&app, found));
    assert!(shows(&app, "Check the copies"));
}

/// Settings' sections fold: a page's under its heading, up to the next
/// heading, and the column's groups under their names. What's folded is
/// kept in layout.json, and a search shows every section open.
#[test]
fn settings_sections_fold_kept_and_open_in_a_search() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Messages);
    assert!(shows(&app, "Show seconds"));
    interact(&mut app, |ui| {
        ui.click("CLOCK").expect("the heading");
    });
    assert_eq!(app.layout.prefs.folded_settings, ["messages/CLOCK"]);
    assert!(!shows(&app, "Show seconds"), "folded shut");
    assert!(
        shows(&app, "DATE FORMAT"),
        "the next heading's section stays"
    );
    assert!(shows(&app, "SHOW SPOILER CONTENT"), "the next group stays");
    assert_eq!(
        stored(&folder)["folded_settings"],
        serde_json::json!(["messages/CLOCK"])
    );
    let kept = crate::layout::Layout::read(folder.path());
    assert_eq!(
        kept.prefs.folded_settings,
        ["messages/CLOCK"],
        "after a restart"
    );

    // A search opens it while it's on.
    let _ = app.update(Message::Settings(Event::Search("mess".into())));
    assert!(shows(&app, "Show seconds"), "open during the search");
    let _ = app.update(Message::Settings(Event::Search(String::new())));
    assert!(!shows(&app, "Show seconds"), "folded again after it");

    // The column's groups fold under their names.
    assert!(shows(&app, "Family Center"));
    interact(&mut app, |ui| {
        ui.click("User Settings").expect("the group's name");
    });
    assert!(!shows(&app, "Family Center"), "the group folded");
    assert!(
        app.layout
            .prefs
            .folded_settings
            .contains(&crate::settings::nav_key("User Settings"))
    );
    let _ = app.update(Message::Settings(Event::Search("family".into())));
    assert!(shows(&app, "Family Center"), "found by the search");
    let _ = app.update(Message::Settings(Event::Search(String::new())));

    // Both unfold again with a click.
    interact(&mut app, |ui| {
        ui.click("User Settings").expect("the group's name");
    });
    interact(&mut app, |ui| {
        ui.click("CLOCK").expect("the heading");
    });
    assert!(app.layout.prefs.folded_settings.is_empty());
    assert!(shows(&app, "Family Center") && shows(&app, "Show seconds"));
}

/// The window tall enough that Appearance's switches under the eleven
/// theme cards are in view, as opening a page sizes it.
pub(super) fn tall(app: &mut App) {
    app.shell.frame = iced::Size::new(2200.0, 4400.0);
    app.window = app.shell.frame;
}

/// Advanced's Storage counts nothing until asked, then each part; what
/// doesn't come back is asked about, and only it goes.
#[test]
fn storage_counts_when_asked_and_asks_before_deleting() {
    use crate::settings::storage::{Event as Storage, Part};
    let (mut app, folder) = preview();
    let report = folder.path().join("crash-1.txt");
    std::fs::write(&report, "why").expect("a report");
    // Not the clips of whoever runs this.
    app.layout.clips.folder = Some(folder.path().join("no-clips"));
    std::fs::write(folder.path().join("kept.json"), "{}").expect("a file");
    open(&mut app, Section::Advanced);
    tall(&mut app);
    let said = |event| Message::Settings(Event::Storage(event));
    let counted = |message: &Message| {
        matches!(
            message,
            Message::Settings(Event::Storage(Storage::Counted(..)))
        )
    };
    assert!(shows(&app, "STORAGE"));
    assert!(!shows(&app, "Log, crash and hang reports"));
    let task = app.update(said(Storage::Count));
    assert!(shows(&app, "Counting…"));
    // The kinds of pictures come after the sizes; one read before the last
    // says nothing.
    let kinds = backcord_core::media_cache::Kinds::default();
    let read = |app: &App| app.win.settings.get().expect("open").storage.kinds;
    super::bring(&mut app, task, counted);
    let _ = app.update(said(Storage::Kinds(0, kinds)));
    assert_eq!(read(&app), None);
    let _ = app.update(said(Storage::Kinds(1, kinds)));
    assert_eq!(read(&app), Some(kinds));
    assert!(shows(&app, "Log, crash and hang reports"));
    assert!(shows(&app, "Count again"));
    let question = "Delete the crash and hang reports and the slow frames noted? They don't come back, and they help find out why BACKCORD closed or stopped answering.";
    assert!(!shows(&app, question));
    let _ = app.update(said(Storage::Ask(Part::Logs)));
    assert!(shows(&app, question));
    assert!(report.exists(), "only asked");
    let _ = app.update(said(Storage::Cancel));
    assert!(!shows(&app, question));
    let task = app.update(said(Storage::Clean(Part::Logs)));
    super::bring(&mut app, task, counted);
    assert_eq!(read(&app), Some(kinds), "another part's Clean keeps them");
    assert!(!report.exists());
    assert!(folder.path().join("kept.json").exists());
}

/// Keybinds lists the window's own shortcuts, and its search keeps those
/// that match by what they do or by their keys.
#[test]
fn keybinds_lists_the_keyboard_shortcuts_and_searches_them() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Keybinds);
    tall(&mut app);
    for words in [
        "KEYBOARD SHORTCUTS",
        "Toggle QuickSwitcher",
        "Open Soundboard",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    let search = |query: &str| Message::Settings(Event::ShortcutSearch(query.into()));
    let _ = app.update(search("ctrl k"));
    assert!(shows(&app, "Toggle QuickSwitcher"));
    assert!(!shows(&app, "Open Soundboard"));
    let _ = app.update(search("zzqx"));
    assert!(shows(&app, "No shortcut matches your search."));
}

/// Enter opens a page found by its own name or another it goes by, with no
/// setting found on it, whatever the accents and capitals.
#[test]
fn enter_in_the_search_opens_a_page_by_its_name() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    for (query, section) in [
        ("connections", Section::Connections),
        ("  ACCÓUNT  statús ", Section::AccountStatus),
        ("redeem", Section::GiftInventory),
        // The page of that name before a setting that only mentions it.
        ("privacy", Section::DataPrivacy),
    ] {
        let _ = app.update(Message::Settings(Event::Search(query.into())));
        let _ = app.update(Message::Settings(Event::FindFirst));
        assert_eq!(
            app.win
                .settings
                .get()
                .map(crate::settings::Settings::section),
            Some(section),
            "{query}"
        );
    }
    let _ = app.update(Message::Settings(Event::Search("zzqx".into())));
    let _ = app.update(Message::Settings(Event::FindFirst));
    assert!(shows(&app, "No results"));
}

/// "Reset this page" asks, then puts the page's own settings back and takes
/// their keys out of the file; another page's stay, as does what the page
/// says stays.
#[test]
fn a_page_is_reset_once_asked_and_leaves_the_others_alone() {
    use crate::settings::Pref;
    let (mut app, folder) = preview();
    let set = |app: &mut App, pref| {
        let _ = app.update(Message::Settings(Event::Pref(pref)));
    };
    open(&mut app, Section::Messages);
    set(&mut app, Pref::Compact(true));
    set(&mut app, Pref::Reactions(false));
    set(&mut app, Pref::CollapseLong(true));
    set(&mut app, Pref::ReplyPing(false));
    set(&mut app, Pref::FocusMode(true));
    app.layout.prefs.learned_words = vec!["backcord".into()];
    assert_eq!(stored(&folder)["show_reactions"], false);
    let press = |app: &mut App, label: &'static str| {
        interact(app, |ui| {
            ui.click(label).expect("its button");
        });
    };
    let foot = |app: &mut App| {
        // The whole page in view, to its last button.
        app.shell.frame.height = 9000.0;
        crate::window_bar::fit_window(app);
    };
    foot(&mut app);
    press(&mut app, "Reset this page");
    assert!(app.layout.prefs.compact, "it asks first");
    press(&mut app, "Cancel");
    assert!(app.layout.prefs.compact && shows(&app, "Reset this page"));
    press(&mut app, "Reset this page");
    press(&mut app, "Reset");
    let prefs = &app.layout.prefs;
    assert!(!prefs.compact && prefs.reactions.is_none() && prefs.reply_ping.is_none());
    assert!(!app.layout.collapse_long);
    assert!(prefs.focus_mode, "Notifications' own");
    assert_eq!(prefs.learned_words, ["backcord"]);
    let kept = stored(&folder);
    for key in ["compact", "show_reactions", "collapse_long", "reply_ping"] {
        assert!(kept[key].is_null(), "{key}");
    }
    assert_eq!(kept["focus_mode"], true);

    for page in [Section::Notifications, Section::Accessibility] {
        open(&mut app, page);
        assert!(present(&app, "Reset this page"), "{page:?}");
    }
    // Asked and left there, the question is gone on coming back.
    let ask = Event::AskPageReset(Some(Section::Notifications));
    let asked = |app: &App| {
        let settings = app.win.settings.get().expect("Settings");
        settings.page_reset
    };
    open(&mut app, Section::Notifications);
    let _ = app.update(Message::Settings(ask));
    assert_eq!(asked(&app), Some(Section::Notifications));
    open(&mut app, Section::Messages);
    open(&mut app, Section::Notifications);
    assert_eq!(asked(&app), None);
    // So for Storage's Delete and a custom plug-in's Remove.
    let logs = crate::settings::storage::Event::Ask(crate::settings::storage::Part::Logs);
    let leaving = Event::PluginLeaving(Some("mine".into()));
    for (page, question) in [
        (Section::Advanced, Event::Storage(logs)),
        (Section::Extras, leaving),
    ] {
        open(&mut app, page);
        let _ = app.update(Message::Settings(question));
        let asks = |app: &App| {
            let settings = app.win.settings.get().expect("Settings");
            settings.storage.asking.is_some() || settings.plugin_leaving.is_some()
        };
        assert!(asks(&app), "{page:?}");
        open(&mut app, Section::Messages);
        assert!(!asks(&app), "{page:?}: left");
    }
    let _ = app.update(Message::Settings(Event::ResetPage(Section::Notifications)));
    assert!(!app.layout.prefs.focus_mode);
    let motion = crate::settings::accessibility::Setting::Motion(1);
    set(&mut app, Pref::Access(motion));
    let _ = app.update(Message::Settings(Event::ResetPage(Section::Accessibility)));
    assert_eq!(app.layout.prefs.reduce_motion, None);
    // A page with no reset loses nothing.
    set(&mut app, Pref::FocusMode(true));
    let _ = app.update(Message::Settings(Event::ResetPage(Section::Advanced)));
    assert!(app.layout.prefs.focus_mode);
}

/// Settings' search lists the settings that go by the words typed under
/// their page, and Enter opens the first one's page.
#[test]
fn a_search_finds_settings_by_other_words_and_goes_to_them() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Account);
    let _ = app.update(Message::Settings(Event::Search("autostart".into())));
    assert!(present(&app, "Advanced"));
    assert!(shows(&app, "Start when you sign in"));
    let _ = app.update(Message::Settings(Event::FindFirst));
    let section = |app: &App| {
        app.win
            .settings
            .get()
            .map(crate::settings::Settings::section)
    };
    assert_eq!(section(&app), Some(Section::Advanced));
    let _ = app.update(Message::Settings(Event::Search("colorblind".into())));
    assert!(shows(&app, "Saturation"));
    let _ = app.update(Message::Settings(Event::Search("krisp".into())));
    let _ = app.update(Message::Settings(Event::FindPlugins));
    assert_eq!(section(&app), Some(Section::Extras));
    // One of Voice's advanced settings turns them on, or its page
    // wouldn't have it; where it is lights up a moment.
    let _ = app.update(Message::Settings(Event::Find(
        Section::Voice,
        "Voice gate".to_owned(),
    )));
    assert_eq!(section(&app), Some(Section::Voice));
    assert!(app.layout.prefs.voice_advanced());
    assert!(present(&app, "Voice gate"));
    let _ = app.update(Message::Settings(Event::Landed(iced::Rectangle {
        x: 0.0,
        y: 80.0,
        width: 100.0,
        height: 20.0,
    })));
    assert!(present(&app, "Voice gate"), "under its light");
}

#[test]
fn ctrl_and_comma_opens_settings_and_leaves_them_open() {
    let (mut app, _folder) = preview();
    let press = || Message::Shortcut(crate::shortcuts::Shortcut::Settings);
    assert!(app.win.settings.get().is_none());
    let _ = app.update(press());
    assert!(app.win.settings.get().is_some(), "opened");
    open(&mut app, Section::Messages);
    let _ = app.update(press());
    let settings = app.win.settings.get().expect("still open");
    assert_eq!(settings.section(), Section::Messages);
}

/// Settings would open behind it.
#[test]
fn ctrl_and_comma_does_nothing_under_a_dialog() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Switcher(crate::switcher::Event::Toggle));
    assert!(app.dialog_holds_keys());
    let _ = app.update(Message::Shortcut(crate::shortcuts::Shortcut::Settings));
    assert!(app.win.settings.get().is_none());
}
