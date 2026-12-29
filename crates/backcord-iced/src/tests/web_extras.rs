//! The plugins of `settings/pages/web_extras_page.rs` and `web_extras.rs`.

use super::{change, preview, shows, text_height};
use crate::{
    app::{App, Message},
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        web_extras_page::{self, Setting, WebExtras},
    },
    web_extras::Event as WebExtrasEvent,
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
    let _ = app.settings_apply(Event::Pref(Pref::WebExtras(setting)));
}

/// Each is a card of Plugins in its group, off as it starts, and its
/// switch is kept; each card's gear opens its dialog. Hide My Eyes and
/// YouTube Ad Block aren't turned on here: they're the whole process's,
/// and the other tests' cameras and videos would see them.
#[test]
fn the_web_extras_page_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    assert!(!backcord_core::hide_eyes::on());
    assert!(!backcord_core::youtube_ad_block::on());
    for plugin in WebExtras::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!web_extras_page::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::WebExtras(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        if matches!(plugin, WebExtras::PagePreview | WebExtras::BrowserShare) {
            set(&mut app, Setting::On(plugin, true));
            assert!(web_extras_page::is_on(&app.layout.prefs, plugin));
            assert_eq!(stored(&folder)["mr2_on"][plugin.key()], true);
        }
        let _ = app.update(Message::Settings(Event::Extra(Some(Extra::WebExtras(
            plugin,
        )))));
        assert!(shows(&app, plugin.about()), "{plugin:?}'s dialog");
        let _ = app.update(Message::Settings(Event::Extra(None)));
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        web_extras_page::is_on(&kept.prefs, WebExtras::PagePreview),
        "after a restart"
    );
    set(&mut app, Setting::On(WebExtras::PagePreview, false));

    // Share to a Browser, in the same test as it sets the process's
    // server: its key made as it was turned on, its link in its dialog;
    // New Link makes another, which is kept; a password and a port too.
    let config = backcord_core::browser_share::get().expect("serving from the next share");
    assert_eq!(config.key.len(), 32, "a key made as it was turned on");
    assert_eq!(
        stored(&folder)["mr2_text"][web_extras_page::SHARE_KEY],
        config.key.as_str()
    );
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::WebExtras(
        WebExtras::BrowserShare,
    )))));
    let key = web_extras_page::text_of(&app.layout.prefs, web_extras_page::SHARE_KEY).to_owned();
    let link = web_extras_page::share_link(&app.layout.prefs).expect("a link");
    assert!(link.ends_with(&format!(":8787/s/{key}")), "{link}");
    assert!(shows(&app, &link));
    assert!(shows(&app, "Copy Link"));
    let _ = app.update(Message::WebExtras(WebExtrasEvent::NewKey));
    let new = web_extras_page::text_of(&app.layout.prefs, web_extras_page::SHARE_KEY).to_owned();
    assert_ne!(new, key);
    assert_eq!(
        stored(&folder)["mr2_text"][web_extras_page::SHARE_KEY],
        new.as_str()
    );
    set(
        &mut app,
        Setting::Text(web_extras_page::SHARE_PORT, "9100".into()),
    );
    set(
        &mut app,
        Setting::Text(web_extras_page::SHARE_PASSWORD, "pw".into()),
    );
    let config = backcord_core::browser_share::get().unwrap();
    assert_eq!((config.port, config.password.as_str()), (9100, "pw"));
    let link = web_extras_page::share_link(&app.layout.prefs).expect("a link");
    assert!(link.ends_with(&format!(":9100/s/{new}")), "{link}");
    assert!(shows(&app, &link));
    set(
        &mut app,
        Setting::Text(web_extras_page::SHARE_PORT, "nope".into()),
    );
    assert_eq!(backcord_core::browser_share::get(), None);
    assert!(shows(&app, "The port isn't a number from 1 to 65535."));
    set(&mut app, Setting::On(WebExtras::BrowserShare, false));
    assert_eq!(backcord_core::browser_share::get(), None);
}

/// Page Preview's button shows under a message's web links once it's on,
/// and a page read shows as a card that closes.
#[test]
fn page_preview_offers_links_and_shows_their_card() {
    let (mut app, _folder) = preview();
    let body = "look https://blog.example.com/post and https://discord.com/x";
    let message = backcord_core::chat::ChatMessage {
        body: body.into(),
        ..Default::default()
    };
    assert_eq!(
        crate::web_extras::links(&message),
        ["https://blog.example.com/post"]
    );
    assert_eq!(
        crate::web_extras::address("http://a.example/x"),
        "https://a.example/x"
    );
    set(&mut app, Setting::On(WebExtras::PagePreview, true));
    crate::web_extras::set_read(
        "https://blog.example.com/post",
        backcord_core::page_preview::PagePreview {
            title: "A Post".into(),
            site: "The Blog".into(),
            description: "What it's about.".into(),
            paragraphs: vec!["The first paragraph.".into()],
            picture: None,
        },
    );
    let _ = app.update(Message::WebExtras(WebExtrasEvent::Preview(
        "https://blog.example.com/post".into(),
    )));
    assert!(
        !crate::web_extras::reading("https://blog.example.com/post"),
        "closed"
    );
    let _ = app.update(Message::WebExtras(WebExtrasEvent::Preview(
        "https://blog.example.com/post".into(),
    )));
    assert!(
        crate::web_extras::reading("https://blog.example.com/post"),
        "asked again"
    );
    set(&mut app, Setting::On(WebExtras::PagePreview, false));
    assert!(
        !crate::web_extras::reading("https://blog.example.com/post"),
        "off, no page is kept"
    );
}

/// The cards under a message made of what its author wrote: a page's title
/// and a torrent's name with no spaces ran out of theirs.
#[test]
fn a_page_cards_and_a_magnet_cards_long_words_break_in_them() {
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(WebExtras::PagePreview, true));
    app.layout.prefs.magnet_cards = Some(true);
    let (title, name) = ("t".repeat(300), "n".repeat(300));
    let link = "https://blog.example.com/long";
    let body = format!("{link} magnet:?xt=urn:btih:ABC123&dn={name}");
    change(&mut app, |state| {
        let messages = std::sync::Arc::make_mut(&mut state.messages);
        let message = messages.last_mut().expect("a message");
        std::sync::Arc::make_mut(message).body = body;
    });
    crate::web_extras::set_read(
        link,
        backcord_core::page_preview::PagePreview {
            title: title.clone(),
            site: "The Blog".into(),
            description: String::new(),
            paragraphs: vec!["The first paragraph.".into()],
            picture: None,
        },
    );
    for words in [title, name] {
        let tall = text_height(&app, &words);
        assert!(tall > 30.0, "on more lines than one, {tall}");
    }
    set(&mut app, Setting::On(WebExtras::PagePreview, false));
}

/// A chat window leaves Share to a Browser to the main window.
#[test]
fn a_chat_window_leaves_the_browser_share_off() {
    let mut layout = crate::layout::Layout::default();
    // In a chat window, the server isn't set either.
    layout
        .prefs
        .mr2_on
        .insert(WebExtras::BrowserShare.key().into(), true);
    layout
        .prefs
        .mr2_on
        .insert(WebExtras::PagePreview.key().into(), true);
    crate::chatwin::set_child(Some("room"));
    let layout = crate::chatwin::layout(layout);
    crate::chatwin::set_child(None);
    assert!(!web_extras_page::is_on(
        &layout.prefs,
        WebExtras::BrowserShare
    ));
    assert!(web_extras_page::is_on(
        &layout.prefs,
        WebExtras::PagePreview
    ));
}

/// With Show pages beside the chat, a link's page opens in a panel in the
/// members' place, only once it's asked for; it goes by its X, by Escape's
/// layer and with its room, and the page stays read.
#[test]
fn a_page_shows_beside_the_chat_and_goes_with_its_room() {
    let (mut app, _folder) = preview();
    app.shell.frame = iced::Size::new(1600.0, 900.0);
    crate::window_bar::fit_window(&mut app);
    app.client
        .dispatch(backcord_core::application::Action::Open("general".into()));
    let _ = app.sync();
    let link = "https://blog.example.com/beside";
    change(&mut app, |state| {
        let messages = std::sync::Arc::make_mut(&mut state.messages);
        let message = messages.last_mut().expect("a message");
        std::sync::Arc::make_mut(message).body = link.into();
    });
    let press = |app: &mut App| {
        let _ = app.update(Message::WebExtras(WebExtrasEvent::Beside(link.into())));
    };
    set(&mut app, Setting::On(WebExtras::PagePreview, true));
    press(&mut app);
    assert!(!crate::web_extras::beside(&app), "off until chosen");
    set(
        &mut app,
        Setting::Text(web_extras_page::PAGE_BESIDE, "on".into()),
    );
    assert!(shows(&app, "Preview Page: blog.example.com"));
    assert!(
        !crate::web_extras::reading(link),
        "nothing is asked for before a click"
    );
    press(&mut app);
    assert!(crate::web_extras::beside(&app) && crate::web_extras::reading(link));
    assert!(shows(&app, "Reading the page…"));
    assert!(!crate::header::members_shown(&app));
    assert_eq!(
        crate::conversation::side_width(&app),
        crate::thread::aside_width(&app)
    );
    crate::web_extras::set_read(
        link,
        backcord_core::page_preview::PagePreview {
            title: "A Post".into(),
            site: "Not the site".into(),
            description: "What it's about.".into(),
            paragraphs: (0..6).map(|at| format!("Paragraph {at}.")).collect(),
            picture: None,
        },
    );
    assert!(shows(&app, "blog.example.com"), "the link's own site");
    assert!(shows(&app, "A Post") && shows(&app, "Paragraph 5."));
    // The same link again closes it.
    press(&mut app);
    assert!(!crate::web_extras::beside(&app));
    press(&mut app);
    assert!(shows(&app, "A Post"), "read already");
    assert!(!crate::web_extras::reading(link));
    let _ = app.update(Message::WebExtras(WebExtrasEvent::CloseBeside));
    assert!(!crate::web_extras::beside(&app));
    // It goes with its room, and doesn't come back with it.
    press(&mut app);
    for room in ["games", "general"] {
        app.client
            .dispatch(backcord_core::application::Action::Open(room.into()));
        let _ = app.sync();
        crate::web_extras::settle(&app);
        assert!(!crate::web_extras::beside(&app), "{room}");
    }
    set(&mut app, Setting::On(WebExtras::PagePreview, false));
}

/// A link's menu has Preview Page with pages beside the chat alone.
#[test]
fn a_links_menu_has_preview_page_with_pages_beside() {
    use crate::menus::MenuAct;
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(WebExtras::PagePreview, true));
    let has = |app: &mut App, link: &str| {
        app.win.menu = Some(crate::menus::Menu::new(iced::Point::ORIGIN, Vec::new()));
        crate::menus::add_link_rows(app, link);
        crate::menu_folds::unfold_all(app);
        let menu = app.win.menu.take().expect("the menu");
        menu.rows.iter().any(|row| row.act == MenuAct::PreviewPage)
    };
    assert!(!has(&mut app, "https://example.org/"), "as it was");
    set(
        &mut app,
        Setting::Text(web_extras_page::PAGE_BESIDE, "on".into()),
    );
    assert!(has(&mut app, "https://example.org/"));
    assert!(!has(&mut app, "https://example.org/a.png"), "no page");
    set(&mut app, Setting::On(WebExtras::PagePreview, false));
}
