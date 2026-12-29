//! Themes' From a picture and Share theme: a picture becomes a theme seen at
//! once and kept only by Save, and a theme goes out as a code or a picture
//! and comes back the same.

use backcord_core::theme::{self as palette, share};

use super::{
    bring, interact, present, preview,
    settings::{open, stored, tall},
};
use crate::{
    app::{App, Message},
    settings::{
        Event, Section, ThemeEvent, appearance_event, from_picture::Event as Picture,
        share_theme::Event as Share,
    },
};

fn picture(event: Picture) -> Message {
    appearance_event(ThemeEvent::Picture(event))
}

fn sharing(event: Share) -> Message {
    appearance_event(ThemeEvent::Share(event))
}

/// The preview on Discord Phoenix, a plain theme, with a background of its
/// own in `colours`, in stripes, and Themes open.
fn with_background(colours: &[[u8; 3]]) -> (App, tempfile::TempDir) {
    let (mut app, folder) = preview();
    assert!(app.choose_theme("discord"));
    let mut picture = image::RgbImage::new(60, 60);
    for (_, y, pixel) in picture.enumerate_pixels_mut() {
        *pixel = image::Rgb(colours[y as usize * colours.len() / 60]);
    }
    let file = folder.path().join("sunset.png");
    picture.save(&file).expect("a picture");
    app.layout.prefs.backdrop = Some(file.to_string_lossy().into_owned());
    open(&mut app, Section::Appearance);
    (app, folder)
}

/// Whether a message brings a picture read.
fn is_read(message: &Message) -> bool {
    matches!(
        message,
        Message::Settings(Event::Theme(ThemeEvent::Picture(Picture::Read(..))))
    )
}

/// Asks for a theme from the background and waits for it.
fn from_background(app: &mut App) {
    let task = app.update(picture(Picture::Background));
    bring(app, task, is_read);
}

/// The number of the last ask for a theme.
fn asked(app: &App) -> u64 {
    app.win.settings.get().expect("open").theme_ask
}

#[test]
fn a_picture_makes_a_theme_seen_at_once_and_kept_only_by_save() {
    super::install_fonts();
    let (mut app, folder) = with_background(&[[20, 60, 200], [20, 60, 200], [210, 40, 30]]);
    let before = app.theme.accent;
    interact(&mut app, |ui| {
        ui.click("From a picture").expect("its button");
    });
    from_background(&mut app);
    let blue = app.theme.accent;
    assert_ne!(blue, before, "at once");
    assert!(blue.b > blue.r, "most of it is blue: {blue:?}");
    assert!(present(&app, "THE PICTURE'S COLOURS") && !present(&app, "START FROM"));
    assert!(app.themes.custom.is_empty(), "nothing kept yet");
    // Another of its colours, and light: the theme is made again.
    let _ = app.update(picture(Picture::Seed(1)));
    assert!(app.theme.accent.r > app.theme.accent.b);
    let _ = app.update(appearance_event(ThemeEvent::Dark(false)));
    assert!(!app.theme.dark && app.theme.chat.r > 0.8);
    let _ = app.update(appearance_event(ThemeEvent::Cancel));
    assert_eq!(app.theme.accent, before, "Cancel puts it back");
    assert!(app.themes.custom.is_empty());
    from_background(&mut app);
    let _ = app.update(appearance_event(ThemeEvent::Save));
    assert_eq!(app.themes.custom.len(), 1);
    assert_eq!(app.theme.accent, blue);
    assert_eq!(stored(&folder)["theme"], "custom:1");
}

/// Use it as the background too: the picture goes behind the window as the
/// theme is saved, not before.
#[test]
fn the_picture_becomes_the_background_only_when_asked_and_saved() {
    super::install_fonts();
    let (mut app, _folder) = with_background(&[[20, 60, 200]]);
    let before = app.layout.prefs.backdrop.clone().expect("a background");
    from_background(&mut app);
    let _ = app.update(picture(Picture::Under(true)));
    assert_eq!(app.layout.prefs.backdrop.as_ref(), Some(&before));
    let task = app.update(appearance_event(ThemeEvent::Save));
    bring(&mut app, task, |message| {
        matches!(message, Message::Backdrop(_))
    });
    let now = app.layout.prefs.backdrop.clone().expect("a background");
    assert_ne!(now, before, "a copy of BACKCORD's own");
    assert!(std::path::Path::new(&now).exists());
}

/// A colour changed by hand stays as the picture's others are tried, and
/// each text reads on its grounds.
#[test]
fn what_was_changed_by_hand_stays_and_every_text_reads() {
    super::install_fonts();
    let (mut app, _folder) = with_background(&[[240, 220, 20], [30, 200, 60]]);
    from_background(&mut app);
    let chat = palette::Theme::NAMES
        .iter()
        .position(|name| *name == "chat")
        .expect("chat");
    let own = ThemeEvent::Colour(chat, "#101010".into());
    let _ = app.update(appearance_event(own));
    let _ = app.update(picture(Picture::Seed(1)));
    assert_eq!(crate::theme::rgb(app.theme.chat), 0x10_10_10);
    for dark in [true, false] {
        let _ = app.update(appearance_event(ThemeEvent::Cancel));
        from_background(&mut app);
        let _ = app.update(appearance_event(ThemeEvent::Dark(dark)));
        for ink in [app.theme.text, app.theme.secondary, app.theme.link] {
            let ratio = crate::theme::contrast(ink, app.theme.chat);
            assert!(ratio >= crate::theme::READS, "{dark}: {ratio}");
        }
    }
}

/// The texts not chosen by hand are moved to read on a ground that was.
#[test]
fn texts_read_on_a_ground_changed_by_hand_and_one_chosen_stays() {
    super::install_fonts();
    let (mut app, _folder) = with_background(&[[240, 220, 20], [30, 200, 60]]);
    from_background(&mut app);
    let _ = app.update(appearance_event(ThemeEvent::Dark(true)));
    let change = |app: &mut App, name: &str, code: &str| {
        let index = palette::Theme::NAMES
            .iter()
            .position(|known| *known == name);
        let index = index.expect("a colour");
        let _ = app.update(appearance_event(ThemeEvent::Colour(index, code.into())));
    };
    change(&mut app, "chat", "#4a4a4a");
    change(&mut app, "secondary", "#808080");
    // Twice: what was kept the first time is kept the second.
    for seed in [1, 0] {
        let _ = app.update(picture(Picture::Seed(seed)));
        assert_eq!(crate::theme::rgb(app.theme.chat), 0x4a_4a_4a);
        assert_eq!(crate::theme::rgb(app.theme.secondary), 0x80_80_80);
        for ink in [app.theme.text, app.theme.muted, app.theme.link] {
            let ratio = crate::theme::contrast(ink, app.theme.chat);
            assert!(ratio >= crate::theme::READS, "{ratio}");
        }
    }
}

/// A picture still being read as Themes is left opens nothing elsewhere.
#[test]
fn a_picture_read_after_themes_was_left_opens_no_editor() {
    super::install_fonts();
    let (mut app, _folder) = with_background(&[[20, 60, 200]]);
    let before = app.theme.accent;
    let late = app.update(picture(Picture::Background));
    open(&mut app, Section::Voice);
    bring(&mut app, late, is_read);
    assert!(app.win.settings.get().expect("open").editor.is_none());
    assert_eq!(app.theme.accent, before);
}

/// A shared theme all of one colour hides no button: Cancel is seen.
#[test]
fn a_shared_theme_can_not_hide_its_cancel() {
    let (mut app, _folder) = preview();
    assert!(app.choose_theme("discord"));
    open(&mut app, Section::Appearance);
    let before = app.theme.accent;
    let mut theme = palette::DISCORD;
    for index in 0..palette::Theme::NAMES.len() {
        *theme.colour_mut(index).expect("a colour") = palette::Colour::rgb(0);
    }
    let custom = palette::Custom {
        id: String::new(),
        name: "Nero".into(),
        base: "discord",
        theme,
    };
    let look = serde_json::json!({});
    let shared = std::sync::Arc::new(share::Shared { custom, look });
    let ask = asked(&app);
    let _ = app.update(sharing(Share::Brought(ask, Ok(shared))));
    let ratio = crate::theme::contrast(app.theme.text, app.theme.button_default);
    assert!(ratio >= crate::theme::READS, "{ratio}");
    let _ = app.update(appearance_event(ThemeEvent::Cancel));
    assert_eq!(app.theme.accent, before);
}

/// With Reduce motion on, Animation speed can't be chosen.
#[test]
fn animation_speed_waits_while_motion_is_reduced() {
    super::install_fonts();
    let (mut app, _folder) = preview();
    open(&mut app, Section::Appearance);
    tall(&mut app);
    app.layout.prefs.reduce_motion = Some(true);
    interact(&mut app, |ui| {
        ui.click("Quick").expect("the choice");
    });
    assert_eq!(app.layout.prefs.motion_speed, None);
    app.layout.prefs.reduce_motion = None;
    interact(&mut app, |ui| {
        ui.click("Quick").expect("the choice");
    });
    assert_eq!(app.layout.prefs.motion_speed, Some(2));
    backcord_iced_kit::widgets::motion::set_speed(
        backcord_iced_kit::widgets::motion::Speed::Normal,
    );
}

#[test]
fn a_grey_picture_keeps_the_accent_and_a_late_one_is_let_go_of() {
    super::install_fonts();
    let (mut app, _folder) = with_background(&[[90, 90, 90], [200, 200, 200]]);
    let accent = app.theme.accent;
    let late = app.update(picture(Picture::Background));
    from_background(&mut app);
    assert_eq!(app.theme.accent, accent);
    let note = "This picture is grey, so the theme keeps the main colour you had. Change it below.";
    assert!(present(&app, note));
    // Renamed since: the one asked for before doesn't take its place.
    let _ = app.update(appearance_event(ThemeEvent::Name("Mine".into())));
    bring(&mut app, late, is_read);
    let _ = app.update(appearance_event(ThemeEvent::Save));
    assert_eq!(app.themes.custom[0].name, "Mine");
}

/// A shared theme opens in the editor, and only Save adds it and sets its
/// look.
#[test]
fn a_shared_theme_is_seen_first_and_kept_with_its_look_by_save() {
    super::install_fonts();
    let (mut app, folder) = preview();
    assert!(app.choose_theme("discord"));
    open(&mut app, Section::Appearance);
    let gold = palette::find("premium-gold").expect("a theme");
    let custom = palette::Custom {
        id: "custom:9".into(),
        name: "Oro".into(),
        base: gold.id,
        theme: gold.theme,
    };
    let code = share::code(&custom, &serde_json::json!({ "round": 30 }));
    let png = crate::settings::share_theme::card(&custom, &code).expect("a picture");
    let file = folder.path().join("oro.png");
    std::fs::write(&file, &png).expect("written");
    let before = app.theme.accent;
    let give = |app: &mut App| {
        let read = crate::settings::share_theme::in_file(&file);
        let shared = read.expect("read back from its picture");
        let ask = asked(app);
        let _ = app.update(sharing(Share::Brought(ask, Ok(shared))));
    };
    give(&mut app);
    assert_ne!(app.theme.accent, before, "seen");
    assert!(app.themes.custom.is_empty() && app.layout.prefs.round.is_none());
    let _ = app.update(appearance_event(ThemeEvent::Cancel));
    assert_eq!(app.theme.accent, before);
    assert!(app.layout.prefs.round.is_none(), "nothing of it stays");
    give(&mut app);
    let _ = app.update(appearance_event(ThemeEvent::Save));
    assert_eq!(app.themes.custom[0].name, "Oro");
    assert_eq!(app.themes.custom[0].theme, gold.theme);
    assert_eq!(app.layout.prefs.round, Some(30));
    assert_eq!(stored(&folder)["round"], 30);
    // What isn't one says so and opens nothing.
    let why = "That theme's code is cut short or was changed.";
    let ask = asked(&app);
    let _ = app.update(sharing(Share::Brought(ask, Err(why))));
    assert!(app.win.settings.get().expect("open").editor.is_none());
    assert!(present(&app, why));
    backcord_iced_kit::renderer::set_rounds(100);
}

/// The picture reads back at its size and shown at half of it, for a theme
/// with every colour its own.
#[test]
fn a_shared_picture_reads_back_scaled_down_too() {
    let mut theme = palette::DISCORD;
    for index in 0..palette::Theme::NAMES.len() {
        let colour = palette::Colour::rgb((index as u32).wrapping_mul(0x9e_37_79) & 0xff_ff_ff);
        *theme.colour_mut(index).expect("a colour") = colour;
    }
    let custom = palette::Custom {
        id: "custom:1".into(),
        name: "Un nome lungo abbastanza da andare a capo due volte".into(),
        base: "discord",
        theme,
    };
    let code = share::code(&custom, &serde_json::json!({ "corners": 50 }));
    let png = crate::settings::share_theme::card(&custom, &code).expect("a picture");
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("theme.png");
    std::fs::write(&file, &png).expect("written");
    let whole = image::load_from_memory(&png).expect("a PNG");
    let read = |why: &str| {
        let shared = crate::settings::share_theme::in_file(&file).expect(why);
        assert_eq!(shared.custom.theme, theme, "{why}");
        assert_eq!(shared.look["corners"], 50, "{why}");
    };
    read("at its size");
    whole
        .thumbnail(whole.width() / 2, whole.height() / 2)
        .save(&file)
        .expect("written");
    read("at half its size");
    std::fs::write(&file, &code).expect("written");
    read("as a text file");
}

/// Themes in a folder: each theme file is a tile, a click tries it on the
/// window without keeping it, and another click keeps it with its look.
#[test]
fn a_folders_themes_are_tried_and_kept_by_clicks() {
    use crate::settings::{
        appearance::Ways,
        theme_gallery::{self, Event as Gallery},
    };
    super::install_fonts();
    let (mut app, folder) = preview();
    assert!(app.choose_theme("discord"));
    let themes = folder.path().join("themes");
    std::fs::create_dir(&themes).expect("a folder");
    let put = |name: &str, text: &str| std::fs::write(themes.join(name), text).expect("a file");
    put(
        "b.JSON",
        r##"{"name": "Sea", "colours": {"chat": "#101820", "accent": "#33aaff"},
            "appearance": {"corners": 40}}"##,
    );
    put(
        "a.json",
        r##"[{"name": "One", "colours": {"chat": "#202020"}},
            {"name": "Two", "colours": {"chat": "#303030"}}]"##,
    );
    put("words.json", "no theme");
    put("other.json", r#"{"version": 1}"#);
    put("sea.txt", r##"{"colours": {"chat": "#101820"}}"##);
    let gallery = |event| appearance_event(ThemeEvent::Folder(event));
    let trying = |app: &App| app.win.settings.get().expect("open").gallery.trying();

    open(&mut app, Section::Appearance);
    tall(&mut app);
    let _ = app.update(appearance_event(ThemeEvent::Ways(Ways::Folder)));
    let found = std::sync::Arc::new(theme_gallery::read(&themes));
    // One of an ask since given up on doesn't show.
    let ask = app.win.settings.get().expect("open").theme_ask;
    let _ = app.update(gallery(Gallery::Found(ask + 1, Some(found.clone()))));
    assert!(!present(&app, "Sea"));
    let _ = app.update(gallery(Gallery::Found(ask, Some(found))));
    assert!(["One", "Two", "Sea"].iter().all(|name| present(&app, name)));

    // Tried: on the window at once, kept nowhere.
    let (before, had) = (app.theme.accent, stored(&folder)["theme"].clone());
    let _ = app.update(gallery(Gallery::Press(2)));
    assert_eq!(app.theme.accent, crate::style::hex(0x33_aa_ff));
    assert!(app.themes.custom.is_empty());
    assert_eq!(stored(&folder)["theme"], had);
    assert!(present(&app, "Click again to keep it"));
    // Another, then one's own again.
    let _ = app.update(gallery(Gallery::Press(0)));
    assert_eq!(crate::theme::rgb(app.theme.chat), 0x20_20_20);
    let _ = app.update(gallery(Gallery::Stop));
    assert_eq!((app.theme.accent, trying(&app)), (before, None));
    // Leaving the page lets go of it too.
    let _ = app.update(gallery(Gallery::Press(2)));
    open(&mut app, Section::Accessibility);
    assert_eq!((app.theme.accent, trying(&app)), (before, None));

    // Kept by another click, with the look beside its colours.
    open(&mut app, Section::Appearance);
    let _ = app.update(gallery(Gallery::Press(2)));
    let task = app.update(gallery(Gallery::Press(2)));
    bring(&mut app, task, |message| {
        matches!(
            message,
            Message::Settings(Event::Theme(ThemeEvent::Folder(Gallery::Kept(..))))
        )
    });
    assert_eq!(app.themes.custom.len(), 1);
    assert_eq!(app.themes.custom[0].name, "Sea");
    assert_eq!(app.theme.accent, crate::style::hex(0x33_aa_ff));
    assert_eq!(app.layout.prefs.corners, Some(40));
    assert_eq!(stored(&folder)["theme"], "custom:1");
    assert_eq!(trying(&app), None);
    backcord_iced_kit::renderer::set_corners(u32::from(crate::layout::CORNERS));
}
