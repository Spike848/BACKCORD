//! Settings' search finds everything there is by its name, in English and
//! Italian, whatever the page it's on; by the words people use and with
//! slips of the fingers; and goes to it.

use std::time::{Duration, Instant};

use backcord_iced_kit::i18n;
use iced::Rectangle;

use super::{change, interact, present, preview, shows};
use crate::{
    app::{App, Message},
    layout::InputMode,
    settings::{Event, Platform, Section, Settings},
};

/// The preview with a Discord account linked, whose pages have the most,
/// and Settings open in a window tall enough for a whole page.
fn open() -> (App, tempfile::TempDir) {
    let (mut app, folder) = preview();
    change(&mut app, |state| state.discord_linked = true);
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::Settings(Event::Open(Section::Account)));
    (app, folder)
}

/// What the search waits for next; none once it has all.
fn awaits(app: &App) -> Option<String> {
    app.win.settings.get().and_then(Settings::awaits)
}

/// Every page the search looks among laid out, as they are one by one a
/// moment after Settings open.
pub(super) fn gather(app: &mut App) {
    loop {
        let _ = app.update(Message::Settings(Event::Gather));
        if awaits(app).is_none() {
            break;
        }
    }
}

fn search(app: &mut App, words: &str) {
    let _ = app.update(Message::Settings(Event::Search(words.into())));
}

fn section(app: &App) -> Option<Section> {
    app.win.settings.get().map(Settings::section)
}

/// Every page, every setting its page lays out and every plug-in card is
/// found by its own name; each plug-in by its name in the other language
/// too.
fn all_are_found(app: &App) {
    let index = crate::settings::index(Default::default(), app.ctx());
    let others = i18n::others();
    let mut lost = Vec::new();
    for (page, title, _) in crate::settings::pages() {
        // Those the column doesn't list here aren't offered.
        if index.finds(page) && !index.find(title).pages.iter().any(|(_, one)| *one == page) {
            lost.push(format!("page {title}"));
        }
    }
    let rows = index.rows();
    assert!(rows.len() > 200, "only {} settings", rows.len());
    for row in rows {
        let found = index.find(&row.label);
        if !found
            .rows
            .iter()
            .any(|(_, one)| one.section == row.section && one.label == row.label)
        {
            lost.push(format!("{:?}: {}", row.section, row.label));
        }
    }
    let cards = index.cards();
    assert_eq!(
        cards.len(),
        crate::settings::plugin_switches(app.ctx()).len()
    );
    for card in cards {
        for name in std::iter::once(card.name.as_str()).chain(others(&card.name)) {
            if !index
                .find(name)
                .cards
                .iter()
                .any(|(_, one)| one.name == card.name)
            {
                lost.push(format!("plug-in {}, as {name}", card.name));
            }
        }
    }
    assert!(lost.is_empty(), "not found: {lost:#?}");
}

#[test]
fn every_page_setting_and_plugin_is_found_by_its_name() {
    let (app, _folder) = open();
    all_are_found(&app);
}

#[test]
fn every_page_setting_and_plugin_is_found_by_its_italian_name() {
    let (app, _folder) = open();
    let _italian = i18n::italian_here();
    all_are_found(&app);
}

/// The pages whose settings come with the account's data, once each opens:
/// the search has them before.
const AWAITED: &[Section] = &[
    Section::Account,
    Section::PasswordSecurity,
    Section::Devices,
    Section::FamilyCenter,
    Section::DataPrivacy,
    Section::Privacy,
    Section::ActivityPrivacy,
    Section::Connections,
];

/// What a page here hasn't, and one of a BACKCORD that runs has: its
/// updater's switches, and the emails Discord sends.
const NOT_HERE: &[&str] = &[
    "Check for updates automatically",
    "Update nightlies",
    "EMAIL NOTIFICATIONS",
];

/// Every setting the search finds is on the page it leads to.
#[test]
fn every_result_is_on_its_page() {
    let (app, _folder) = open();
    let platform = Platform {
        autostart: Some(false),
    };
    let index = crate::settings::index(platform, app.ctx());
    let mut pages = std::collections::HashMap::new();
    let mut lost = Vec::new();
    for row in index.rows() {
        if AWAITED.contains(&row.section) || NOT_HERE.contains(&row.label.as_str()) {
            continue;
        }
        let page = pages
            .entry(row.section)
            .or_insert_with(|| crate::settings::laid_out(row.section, platform, app.ctx()));
        if !page.contains(&row.label) {
            lost.push(format!("{} on {:?}", row.label, row.section));
        }
    }
    assert!(lost.is_empty(), "found, but not there: {lost:#?}");
}

/// What a page has only at times is found only then: nothing to go back to
/// in a BACKCORD built here, no start at sign-in where there's none, no
/// translation before a translator is chosen and has its key, nothing of the
/// overlay's while it's off but its switch.
#[test]
fn what_a_page_hasnt_now_isnt_found() {
    let (mut app, _folder) = open();
    let labels = |app: &App, platform: Platform| -> Vec<String> {
        crate::settings::index(platform, app.ctx())
            .rows()
            .into_iter()
            .map(|row| row.label)
            .collect()
    };
    let has = |labels: &[String], label: &str| labels.iter().any(|one| one == label);
    let without = labels(&app, Platform::default());
    for label in [
        "Go back one version",
        "Go back if a new version doesn't start",
        "Try another BACKCORD",
        "Check for updates",
        "Start when you sign in",
        "Translate before sending",
        "Voice Widget",
        "Show text chat notifications",
        "Stream Proof",
    ] {
        assert!(!has(&without, label), "{label}");
    }
    assert!(has(&without, "Enable Streamer Mode"));
    let widget = crate::settings::index(Platform::default(), app.ctx()).find("widget");
    assert!(
        widget
            .rows
            .iter()
            .any(|(_, row)| row.label == "Enable Overlay"),
        "what turns it on is found by it"
    );
    app.layout.prefs.translator = Some(2);
    app.layout.prefs.deepl_key = Some("abc:fx".into());
    app.layout.overlay.enabled = true;
    app.layout.prefs.stream_proof = Some(false);
    let platform = Platform {
        autostart: Some(true),
    };
    let with = labels(&app, platform);
    for label in [
        "Start when you sign in",
        "Translate before sending",
        "Voice Widget",
        "Show text chat notifications",
        "Stream Proof",
    ] {
        assert!(has(&with, label), "{label}");
    }
    for label in ["Enable Streamer Mode", "Local Blur", "Blackout Stream"] {
        assert!(!has(&with, label), "{label} while Stream Proof is off");
    }
}

/// So for the settings another one shows on Themes, Voice and Security:
/// found once they're there, and no more once they aren't; Voice's advanced
/// settings, laid out again with it, stay found and stay advanced.
#[test]
fn what_a_setting_shows_under_it_is_found_as_it_comes_and_goes() {
    let (mut app, _folder) = open();
    app.layout.prefs.avatar_neon = Some(false);
    app.layout.prefs.proxy_on = Some(false);
    app.layout.voice.input_mode = InputMode::VoiceActivity;
    app.layout.voice.attenuation = None;
    app.layout.voice.stream_attenuation = None;
    gather(&mut app);
    let settings = |app: &App| app.win.settings.get().expect("open").searched_rows();
    let row = |app: &App, page: Section, label: &str| {
        settings(app)
            .into_iter()
            .find(|row| row.section == page && row.label == label)
    };
    let before = settings(&app);
    type Turn = fn(&mut App, bool);
    let turns: [(Section, &str, Turn); 4] = [
        (Section::Appearance, "Avatar neon intensity", |app, on| {
            app.layout.prefs.avatar_neon = Some(on);
        }),
        (Section::Security, "PROXY ADDRESS", |app, on| {
            app.layout.prefs.proxy_on = Some(on);
        }),
        (Section::Voice, "PUSH TO TALK KEYBIND", |app, on| {
            app.layout.voice.input_mode = if on {
                InputMode::PushToTalk
            } else {
                InputMode::VoiceActivity
            };
        }),
        (Section::Voice, "When others speak", |app, on| {
            app.layout.voice.stream_attenuation = on.then_some(40);
        }),
    ];
    for (page, label, turn) in turns {
        assert!(row(&app, page, label).is_none(), "{label}: off");
        turn(&mut app, true);
        search(&mut app, label);
        assert!(awaits(&app).is_some(), "{label}: its page comes again");
        gather(&mut app);
        assert!(row(&app, page, label).is_some(), "{label}: on");
        let limiter = row(&app, Section::Voice, "Voice pitch (semitones)");
        assert!(limiter.is_some_and(|row| row.advanced), "{label}");
        turn(&mut app, false);
        search(&mut app, "");
        gather(&mut app);
        assert_eq!(settings(&app), before, "{label}: all as it was");
    }
}

/// Voice's advanced settings are known for that with the mode on as the
/// search looks: turned off since, a result still turns it on.
#[test]
fn an_advanced_setting_is_reached_with_the_mode_turned_off_since() {
    let (mut app, _folder) = open();
    app.layout.prefs.voice_advanced = Some(true);
    gather(&mut app);
    app.layout.prefs.voice_advanced = Some(false);
    search(&mut app, "stereo widener");
    let _ = app.update(Message::Settings(Event::FindFirst));
    assert_eq!(section(&app), Some(Section::Voice));
    assert!(app.layout.prefs.voice_advanced());
    assert!(present(&app, "Stereo widener"));
}

/// With Settings open all along, what a setting shows or hides is found, or
/// no more, once it changes: its page alone is laid out again, and words
/// already typed find it too.
#[test]
fn a_setting_that_comes_or_goes_is_found_as_it_does() {
    let (mut app, _folder) = open();
    gather(&mut app);
    let finds = |app: &App, label: &str| {
        let settings = app.win.settings.get().expect("open");
        settings.found_rows().iter().any(|row| row == label)
    };
    let turn = |app: &mut App| {
        let _ = app.update(Message::Settings(Event::Open(Section::Overlay)));
        interact(app, |ui| {
            ui.click("Enable Overlay").expect("the switch");
        });
    };
    let order = |app: &App| app.win.settings.get().expect("open").searched_rows();
    let before = order(&app);
    search(&mut app, "voice widget");
    assert!(!finds(&app, "Voice Widget"), "off");
    assert_eq!(awaits(&app), None, "nothing changed");
    search(&mut app, "");

    turn(&mut app);
    assert!(app.layout.overlay.enabled);
    assert_eq!(awaits(&app).as_deref(), Some("Page(Overlay)"));
    search(&mut app, "voice widget");
    gather(&mut app);
    assert!(finds(&app, "Voice Widget"), "on");
    search(&mut app, "avatar size");
    assert!(finds(&app, "Avatar Size"), "what else the page has now");
    search(&mut app, "");

    turn(&mut app);
    gather(&mut app);
    for label in ["Voice Widget", "Avatar Size"] {
        search(&mut app, label);
        assert!(!finds(&app, label), "{label} leads to nothing");
    }
    assert_eq!(order(&app), before, "all as it was");

    // A translator counts once its key is there, whoever writes it.
    let label = "Translate before sending";
    app.layout.prefs.translator = Some(2);
    search(&mut app, label);
    assert_eq!(
        awaits(&app).as_deref(),
        Some("Page(Language)"),
        "its key's field came"
    );
    gather(&mut app);
    assert!(!finds(&app, label), "no key yet");
    app.layout.prefs.deepl_key = Some("abc:fx".into());
    search(&mut app, label);
    gather(&mut app);
    assert!(finds(&app, label));
    app.layout.prefs.translator = None;
    search(&mut app, label);
    gather(&mut app);
    assert!(!finds(&app, label));
}

/// The words people type, in either language, with accents and slips.
#[test]
fn plain_words_find_what_they_mean() {
    let (app, _folder) = open();
    let index = crate::settings::index(Default::default(), app.ctx());
    let card = |words: &str, names: &[&str]| {
        let found = index.find(words);
        assert!(
            found
                .cards
                .iter()
                .any(|(_, card)| names.contains(&card.name.as_str())),
            "{words}: {:?}",
            found.cards
        );
    };
    let deletes = [
        "Bulk Actions",
        "Auto Delete",
        "Quick Delete",
        "Clean Delete",
        "Purge Messages",
    ];
    card("font", &["Font Loader"]);
    card("carattere", &["Font Loader"]);
    card("cancella messaggi", &deletes);
    card("cancella i messaggi", &deletes);
    card("delete messages", &deletes);
    let on = |words: &str, section: Section| {
        let found = index.find(words);
        assert!(found.score(section) > 0, "{words}: {found:?}");
    };
    for words in [
        "rumore",
        "noise",
        "rumroe",
        "RUMÒRE",
        "riduzione del rumore",
    ] {
        on(words, Section::Voice);
    }
    for words in ["overlay", "ovelray", "Overlay di gioco"] {
        on(words, Section::Overlay);
    }
    for words in ["notifiche", "notifche", "notifications", "notificatons"] {
        on(words, Section::Notifications);
    }
    on("scorciatoie", Section::Keybinds);
    on("tema", Section::Appearance);
    on("lingua", Section::Language);
    let nothing = index.find("zzqx");
    assert!(nothing.pages.is_empty() && nothing.rows.is_empty() && nothing.cards.is_empty());
}

/// A plug-in shows under Plugins with the page it's on, and a click or
/// Enter goes to its card: the page it's at home on, or Plugins with its
/// section unfolded, the card lit.
#[test]
fn a_search_goes_to_a_plugins_card() {
    let (mut app, _folder) = open();
    app.layout.prefs.folded_plugin_groups = vec!["writing".into()];
    gather(&mut app);
    search(&mut app, "send queue");
    assert!(shows(&app, "Send Queue"));
    let _ = app.update(Message::Settings(Event::FindFirst));
    assert_eq!(section(&app), Some(Section::Extras));
    assert!(app.layout.prefs.folded_plugin_groups.is_empty());
    let _ = app.update(Message::Settings(Event::Landed(Rectangle {
        x: 24.0,
        y: 300.0,
        width: 200.0,
        height: 20.0,
    })));
    assert!(present(&app, "Send Queue"), "under its light");

    let index = crate::settings::index(Default::default(), app.ctx());
    let mut homes = Vec::new();
    for card in index.cards() {
        let Some(home) = card
            .home
            .filter(|home| index.finds(*home) && !homes.contains(home))
        else {
            continue;
        };
        homes.push(home);
        let name = card.name.clone();
        let _ = app.update(Message::Settings(Event::FindCard(card)));
        assert_eq!(section(&app), Some(home), "{name}");
        assert!(present(&app, &name), "{name} on {home:?}");
    }
    assert!(homes.len() > 4, "only on {homes:?}");
}

/// The sound maker's button is an icon in each sound's row: a search for it
/// opens Notifications at the first sound's.
#[test]
fn a_search_for_the_sound_maker_goes_to_the_first_sound() {
    use iced_runtime::user_interface::{Cache, UserInterface};
    let (mut app, _folder) = open();
    gather(&mut app);
    for words in ["crea un suono", "make a sound"] {
        let _ = app.update(Message::Settings(Event::Open(Section::Account)));
        search(&mut app, words);
        let rows = app.win.settings.get().expect("open").found_rows();
        assert!(
            rows.iter().any(|row| row == "Make a sound"),
            "{words}: {rows:?}"
        );
        let _ = app.update(Message::Settings(Event::FindFirst));
        assert_eq!(section(&app), Some(Section::Notifications), "{words}");
    }
    let mut renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::Font::with_name("Fira Sans"),
            iced::Pixels(16.0),
            None,
        ),
    )
    .expect("a renderer");
    let mut ui = UserInterface::build(app.view(), app.shell.frame, Cache::default(), &mut renderer);
    let mut at = |words: &str| {
        crate::settings::met("settings-page", words, |reveal| {
            ui.operate(&renderer, reveal);
        })
        .unwrap_or_else(|| panic!("{words} isn't on the page"))
        .1
    };
    let words = crate::settings::lands_on(Section::Notifications, "Make a sound".to_owned());
    assert_eq!(words, "Someone joins the call");
    let first = at(&words);
    assert!(at("SOUNDS").y < first.y, "in the list");
    assert!(first.y < at("Someone leaves the call").y, "its first");
}

/// The best match first: a page of that very name above those that only
/// have a setting like it.
#[test]
fn results_come_best_first() {
    let (mut app, _folder) = open();
    gather(&mut app);
    search(&mut app, "notifications");
    let mut at = Vec::new();
    interact(&mut app, |ui| {
        for words in ["Notifications", "Plugins", "Search the plugins too"] {
            let row = ui.find(words).expect("its row");
            at.push(row.visible_bounds().expect("in view").y);
        }
    });
    assert!(at.is_sorted(), "{at:?}");
}

/// What a page shows only when asked for is opened as the search goes to
/// it: Voice's advanced settings, Themes' More options.
#[test]
fn the_search_unfolds_what_it_goes_to() {
    let (mut app, _folder) = open();
    gather(&mut app);
    for (words, page) in [
        ("stereo widener", Section::Voice),
        ("corner roundness", Section::Appearance),
    ] {
        search(&mut app, words);
        let _ = app.update(Message::Settings(Event::FindFirst));
        assert_eq!(section(&app), Some(page), "{words}");
    }
    assert!(app.layout.prefs.voice_advanced());
    assert_ne!(app.win.settings.get().expect("open").more, 0);
}

/// The pages come one a message, words typed before the last finding what's
/// there by then; they stay when the search is cleared, and are laid out
/// again in another language and when Settings open again.
#[test]
fn the_pages_come_one_at_a_time_and_stay() {
    let (mut app, _folder) = open();
    let gather_one = |app: &mut App| {
        let _ = app.update(Message::Settings(Event::Gather));
        awaits(app)
    };
    assert_eq!(awaits(&app), None, "nothing as they open");
    let first = gather_one(&mut app).expect("a page to come");
    let second = gather_one(&mut app).expect("another");
    assert_ne!(first, second);
    search(&mut app, "send queue");
    assert!(!shows(&app, "Send Queue"), "its page is still to come");
    gather(&mut app);
    assert!(shows(&app, "Send Queue"), "the same words find it now");
    search(&mut app, "");
    assert_eq!(awaits(&app), None);
    search(&mut app, "send queue");
    assert_eq!(awaits(&app), None, "kept, so nothing is laid out again");
    assert!(shows(&app, "Send Queue"));
    {
        let _italian = i18n::italian_here();
        assert!(gather_one(&mut app).is_some(), "begun anew in Italian");
        gather(&mut app);
    }
    assert!(gather_one(&mut app).is_some(), "and in English");
    let _ = app.close_settings();
    let _ = app.update(Message::Settings(Event::Gather));
    let _ = app.update(Message::Settings(Event::Open(Section::Account)));
    assert!(gather_one(&mut app).is_some(), "gone with Settings");
}

/// Laid out together in one message, the pages bring what they do one a
/// message, in the same order, and words already typed find it.
#[test]
fn the_pages_laid_out_together_bring_the_same() {
    let rows = |app: &App| {
        let settings = app.win.settings.get().expect("open");
        settings.searched_rows()
    };
    let (mut apart, _folder) = open();
    gather(&mut apart);
    let (mut together, _folder) = open();
    let _ = together.update(Message::Settings(Event::Gather));
    assert!(awaits(&together).is_some(), "only begun");
    search(&mut together, "send queue");
    assert!(!shows(&together, "Send Queue"), "its page is still to come");
    let _ = together.gather_search(Duration::MAX);
    assert_eq!(awaits(&together), None, "all in one message");
    assert!(shows(&together, "Send Queue"));
    assert_eq!(rows(&together), rows(&apart));
}

/// What's folded under Themes' More options isn't made while it's closed, but
/// the search finds it all the same.
#[test]
fn whats_under_more_options_is_listed_while_closed() {
    let (app, _folder) = open();
    let names = crate::settings::laid_out(Section::Appearance, Default::default(), app.ctx());
    // The first shows, the others only with More options open.
    for label in ["Main colour", "Links", "Lines"] {
        assert!(
            names.iter().any(|name| name == label),
            "{label} isn't listed: {names:?}"
        );
    }
}

/// Laying the pages out for their names draws no icon, copies no picture
/// and plays none.
#[test]
fn the_pages_laid_out_for_the_search_make_no_picture() {
    use backcord_core::chat::{Picture, Pixels};
    let (mut app, _folder) = open();
    let held = |app: &App| {
        (
            app.ctx().look.icons.held(),
            app.win.pictures.scaled.borrow().len(),
            app.win.pictures.previews.borrow().is_empty(),
            crate::perf::fits_in_view(),
        )
    };
    let before = held(&app);
    gather(&mut app);
    assert_eq!(held(&app), before);
    let picture = std::sync::Arc::new(Picture {
        width: 128,
        height: 128,
        rgba: Pixels::new(128, 128, vec![200; 128 * 128 * 4]),
        ..Default::default()
    });
    let copy = || {
        let ctx = app.ctx();
        ctx.fit(&picture, 32, 32, true)
            .or_else(|| ctx.fit_here(&picture, 32, 32, true))
            .or_else(|| ctx.fit_now(&picture, 32, 32))
    };
    crate::form::listing(false, || assert!(copy().is_none()));
    assert!(copy().is_some(), "as ever in a page that shows");
}

/// What a view of Settings' heavier pages costs, built alone and laid out over
/// the one before as the window does it, beside a light page's. Plugins'
/// layout is what laying out only the cards in view could save at most.
#[test]
#[ignore = "measures what Settings' pages cost; run it by name with --ignored --nocapture"]
fn settings_pages_cost() {
    use iced::advanced::renderer::Headless as _;
    use iced_runtime::user_interface::{Cache, UserInterface};
    let (mut app, _folder) = preview();
    let made = iced::Renderer::new(iced::Font::with_name("Fira Sans"), iced::Pixels(16.0), None);
    let mut renderer = iced::futures::executor::block_on(made).expect("a renderer");
    let middle = |mut times: Vec<Duration>| {
        times.sort();
        times[times.len() / 2]
    };
    for (page, words) in [
        (Section::Account, ""),
        (Section::Messages, ""),
        (Section::Voice, ""),
        (Section::Appearance, ""),
        (Section::Extras, ""),
        (Section::Extras, "zzzz"),
    ] {
        let _ = app.update(Message::Settings(Event::Open(page)));
        let _ = app.update(Message::Settings(Event::PluginSearch(words.into())));
        let mut cache = Cache::default();
        let (mut built, mut laid) = (Vec::new(), Vec::new());
        for _ in 0..60 {
            let started = Instant::now();
            let view = app.view();
            built.push(started.elapsed());
            let started = Instant::now();
            let ui = UserInterface::build(view, app.shell.frame, cache, &mut renderer);
            laid.push(started.elapsed());
            cache = ui.into_cache();
        }
        println!(
            "{page:?} {words:?} (median): built {:?}, laid out {:?}",
            middle(built),
            middle(laid)
        );
    }
}

/// What each page costs the window's thread as it's laid out for the
/// search, and what a word typed does with all of them there.
#[test]
#[ignore = "measures what the search's pages cost; run it by name with --ignored --nocapture"]
fn search_pages_cost() {
    let (mut app, _folder) = open();
    let mut times: Vec<(Duration, String)> = Vec::new();
    let mut next = "the pages' names".to_owned();
    loop {
        let started = Instant::now();
        let _ = app.update(Message::Settings(Event::Gather));
        times.push((started.elapsed(), next));
        match awaits(&app) {
            Some(part) => next = part,
            None => break,
        }
    }
    let whole: Duration = times.iter().map(|(took, _)| *took).sum();
    times.sort_by_key(|(took, _)| std::cmp::Reverse(*took));
    for (took, part) in &times {
        println!("{took:>12.2?}  {part}");
    }
    println!("{whole:>12.2?}  all {} of them", times.len());
    let started = Instant::now();
    search(&mut app, "messages");
    println!("{:>12.2?}  a word typed", started.elapsed());
}
