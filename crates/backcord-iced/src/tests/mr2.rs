//! The plugins of `settings/pages/mr2_plugins.rs` and `mr2.rs`.

use super::{change, preview, shows, text_height};
use crate::{
    app::{App, Message},
    mr2::Event as Mr2Event,
    settings::{
        Event, Extra, PluginGroup, Pref, Section,
        mr2_plugins::{self, Mr2, Setting},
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
    let _ = app.settings_apply(Event::Pref(Pref::Mr2(setting)));
}

/// Each is a card of Plugins in its group, off as it starts, and its
/// switch is kept; each card's gear opens its dialog. Hide My Eyes and
/// YouTube Ad Block aren't turned on here: they're the whole process's,
/// and the other tests' cameras and videos would see them.
#[test]
fn the_mr2_plugins_start_off_and_keep_their_switches() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    assert!(!backcord_core::mr2_eyes::on());
    assert!(!backcord_core::mr2_youtube::on());
    for plugin in Mr2::ALL {
        let _ = app.update(Message::Settings(Event::PluginSearch(plugin.name().into())));
        assert!(shows(&app, plugin.name()), "{plugin:?}");
        assert!(!mr2_plugins::is_on(&app.layout.prefs, plugin));
        assert_eq!(
            PluginGroup::of(&Pref::Mr2(Setting::On(plugin, true))),
            Some(plugin.group())
        );
        if matches!(plugin, Mr2::PagePreview | Mr2::BrowserShare) {
            set(&mut app, Setting::On(plugin, true));
            assert!(mr2_plugins::is_on(&app.layout.prefs, plugin));
            assert_eq!(stored(&folder)["mr2_on"][plugin.key()], true);
        }
        let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mr2(plugin)))));
        assert!(shows(&app, plugin.about()), "{plugin:?}'s dialog");
        let _ = app.update(Message::Settings(Event::Extra(None)));
    }
    let kept = crate::layout::Layout::read(folder.path());
    assert!(
        mr2_plugins::is_on(&kept.prefs, Mr2::PagePreview),
        "after a restart"
    );
    set(&mut app, Setting::On(Mr2::PagePreview, false));

    // Share to a Browser, in the same test as it sets the process's
    // server: its key made as it was turned on, its link in its dialog;
    // New Link makes another, which is kept; a password and a port too.
    let config = backcord_core::mr2_webshare::get().expect("serving from the next share");
    assert_eq!(config.key.len(), 32, "a key made as it was turned on");
    assert_eq!(
        stored(&folder)["mr2_text"][mr2_plugins::SHARE_KEY],
        config.key.as_str()
    );
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::Mr2(
        Mr2::BrowserShare,
    )))));
    let key = mr2_plugins::text_of(&app.layout.prefs, mr2_plugins::SHARE_KEY).to_owned();
    let link = mr2_plugins::share_link(&app.layout.prefs).expect("a link");
    assert!(link.ends_with(&format!(":8787/s/{key}")), "{link}");
    assert!(shows(&app, &link));
    assert!(shows(&app, "Copy Link"));
    let _ = app.update(Message::Mr2(Mr2Event::NewKey));
    let new = mr2_plugins::text_of(&app.layout.prefs, mr2_plugins::SHARE_KEY).to_owned();
    assert_ne!(new, key);
    assert_eq!(
        stored(&folder)["mr2_text"][mr2_plugins::SHARE_KEY],
        new.as_str()
    );
    set(
        &mut app,
        Setting::Text(mr2_plugins::SHARE_PORT, "9100".into()),
    );
    set(
        &mut app,
        Setting::Text(mr2_plugins::SHARE_PASSWORD, "pw".into()),
    );
    let config = backcord_core::mr2_webshare::get().unwrap();
    assert_eq!((config.port, config.password.as_str()), (9100, "pw"));
    let link = mr2_plugins::share_link(&app.layout.prefs).expect("a link");
    assert!(link.ends_with(&format!(":9100/s/{new}")), "{link}");
    assert!(shows(&app, &link));
    set(
        &mut app,
        Setting::Text(mr2_plugins::SHARE_PORT, "nope".into()),
    );
    assert_eq!(backcord_core::mr2_webshare::get(), None);
    assert!(shows(&app, "The port isn't a number from 1 to 65535."));
    set(&mut app, Setting::On(Mr2::BrowserShare, false));
    assert_eq!(backcord_core::mr2_webshare::get(), None);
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
        crate::mr2::links(&message),
        ["https://blog.example.com/post"]
    );
    assert_eq!(
        crate::mr2::address("http://a.example/x"),
        "https://a.example/x"
    );
    set(&mut app, Setting::On(Mr2::PagePreview, true));
    crate::mr2::set_read(
        "https://blog.example.com/post",
        backcord_core::mr2_page::PagePreview {
            title: "A Post".into(),
            site: "The Blog".into(),
            description: "What it's about.".into(),
            paragraphs: vec!["The first paragraph.".into()],
            picture: None,
        },
    );
    let _ = app.update(Message::Mr2(Mr2Event::Preview(
        "https://blog.example.com/post".into(),
    )));
    assert!(
        !crate::mr2::reading("https://blog.example.com/post"),
        "closed"
    );
    let _ = app.update(Message::Mr2(Mr2Event::Preview(
        "https://blog.example.com/post".into(),
    )));
    assert!(
        crate::mr2::reading("https://blog.example.com/post"),
        "asked again"
    );
    set(&mut app, Setting::On(Mr2::PagePreview, false));
}

/// The cards under a message made of what its author wrote: a page's title
/// and a torrent's name with no spaces ran out of theirs.
#[test]
fn a_page_cards_and_a_magnet_cards_long_words_break_in_them() {
    let (mut app, _folder) = preview();
    set(&mut app, Setting::On(Mr2::PagePreview, true));
    app.layout.prefs.magnet_cards = Some(true);
    let (title, name) = ("t".repeat(300), "n".repeat(300));
    let link = "https://blog.example.com/long";
    let body = format!("{link} magnet:?xt=urn:btih:ABC123&dn={name}");
    change(&mut app, |state| {
        let messages = std::sync::Arc::make_mut(&mut state.messages);
        let message = messages.last_mut().expect("a message");
        std::sync::Arc::make_mut(message).body = body;
    });
    crate::mr2::set_read(
        link,
        backcord_core::mr2_page::PagePreview {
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
    set(&mut app, Setting::On(Mr2::PagePreview, false));
}

/// A chat window leaves Share to a Browser to the main window.
#[test]
fn a_chat_window_leaves_the_browser_share_off() {
    let mut layout = crate::layout::Layout::default();
    // In a chat window, the server isn't set either.
    layout
        .prefs
        .mr2_on
        .insert(Mr2::BrowserShare.key().into(), true);
    layout
        .prefs
        .mr2_on
        .insert(Mr2::PagePreview.key().into(), true);
    crate::chatwin::set_child(Some("room"));
    let layout = crate::chatwin::layout(layout);
    crate::chatwin::set_child(None);
    assert!(!mr2_plugins::is_on(&layout.prefs, Mr2::BrowserShare));
    assert!(mr2_plugins::is_on(&layout.prefs, Mr2::PagePreview));
}
