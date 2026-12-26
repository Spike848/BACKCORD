//! Security's Advanced protection: on Security's page, which a search for
//! its settings finds;
//! embeds from sites off the allowlist hidden until clicked; a camera,
//! microphone or screen sharing turned off refused with a notice, and
//! allowed for a while; unsafe links refused with a notice; and the
//! browser links open in kept in `layout.json`.

use std::sync::Arc;

use backcord_core::{
    application::Action,
    hardening::Device,
    voice::{CameraPhase, Command},
};

use super::{change, preview, shows};
use crate::{
    app::{App, Message},
    hardening::{Browser, Event, Global, Setting},
    settings::{Event as SettingsEvent, Pref, Section},
    window_bar,
};

/// Settings on Security, in a window tall enough for its page and its
/// Advanced protection.
fn open(app: &mut App) {
    app.shell.frame.height = 8000.0;
    window_bar::fit_window(app);
    let _ = app.update(Message::Settings(SettingsEvent::Open(Section::Security)));
}

fn set(app: &mut App, setting: Setting) {
    let _ = app.update(Message::Settings(SettingsEvent::Pref(Pref::Hardening(
        setting,
    ))));
}

/// Turns Block embeds from unknown sites on or off, as the page would.
fn block_embeds(app: &mut App, on: bool) {
    app.layout.prefs.block_embeds = Some(on);
    crate::hardening::apply(&app.layout.prefs);
}

/// The notice the window shows, if any.
fn notice(app: &App) -> Option<String> {
    app.client.state().notice.clone()
}

#[test]
fn advanced_protection_is_on_security_and_shows_its_groups() {
    let (mut app, _folder) = preview();
    let pages: Vec<&str> = crate::settings::pages().map(|page| page.1).collect();
    assert!(
        !pages.iter().any(|page| page.contains("Hardening")),
        "no page of its own"
    );
    // A search for its settings lands on Security.
    let security = crate::settings::pages()
        .find(|page| page.0 == Section::Security)
        .expect("Security")
        .1;
    let _ = app.update(Message::Settings(SettingsEvent::Open(Section::Account)));
    for query in ["firewall", "attachments", "camera", "hardening"] {
        let _ = app.update(Message::Settings(SettingsEvent::Search(query.into())));
        assert!(shows(&app, security), "{query}");
    }
    let _ = app.update(Message::Settings(SettingsEvent::Search("zzqx".into())));
    assert!(!shows(&app, security), "a search that finds nothing");
    let _ = app.update(Message::Settings(SettingsEvent::Search(String::new())));
    open(&mut app);
    for words in [
        "Use a proxy",
        "ADVANCED PROTECTION",
        "ATTACHMENTS AND EMBEDS",
        "Warn about suspicious attachments",
        "Block embeds from unknown sites",
        "Don't autoplay GIFs",
        "NETWORK PROTECTION",
        "Request firewall",
        "Record blocked events",
        "Security log",
        "Don't send typing status",
        "REQUEST LOG",
        "Record network requests",
        "MICROPHONE AND MEDIA",
        "Allow camera",
        "Allow microphone",
        "Allow screen sharing",
        "Block the microphone outside calls",
        "Release push-to-talk when BACKCORD loses focus",
        "PUSH-TO-TALK TIME LIMIT",
        "LINKS",
        "Block unsafe links",
        "OPEN LINKS IN",
        "Refresh installed browsers",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    // No switch for what a native client has nothing of.
    for words in ["User agent", "WebGL", "WebUSB", "Content Security Policy"] {
        assert!(!shows(&app, words), "{words}");
    }
    // The firewall's lists show once it's on, with their defaults.
    assert!(!shows(&app, "WILDCARD BLOCKLIST"));
    set(&mut app, Setting::Firewall(true));
    assert_eq!(app.layout.prefs.firewall, Some(true));
    for words in [
        "BLOCKED URLS",
        "ALLOWED URLS",
        "WILDCARD BLOCKLIST",
        "BLOCKED PATTERNS",
        "ALLOWED PATTERNS",
    ] {
        assert!(shows(&app, words), "{words}");
    }
}

#[test]
fn the_switches_that_overlap_are_backcords_own_settings() {
    let (mut app, _folder) = preview();
    open(&mut app);
    assert!(app.layout.prefs.suspicious_files.unwrap_or(true));
    let _ = app.update(Message::Settings(SettingsEvent::Pref(
        Pref::SuspiciousFiles(false),
    )));
    assert_eq!(app.layout.prefs.suspicious_files, Some(false));
    set(&mut app, Setting::NoAutoplayGifs(true));
    assert_eq!(app.layout.prefs.animate, crate::layout::Animate::Pointed);
    set(&mut app, Setting::NoAutoplayGifs(false));
    assert_eq!(app.layout.prefs.animate, crate::layout::Animate::Always);
}

/// A message whose only embed links to `url`.
fn with_embed(app: &mut App, url: &str) {
    let url = url.to_owned();
    change(app, move |state| {
        let mut message = (**state.messages.last().expect("a message")).clone();
        message.id = "card".into();
        message.item = "card".into();
        message.body = "Look at this".into();
        message.reply = None;
        message.reactions = Vec::new();
        message.embeds = vec![backcord_core::chat::Embed {
            title: "Trip notes".into(),
            url: url.clone(),
            sources: vec![url],
            ..Default::default()
        }];
        message.attachments = Vec::new();
        let mut messages = (*state.messages).clone();
        messages.push(Arc::new(message));
        state.messages = Arc::new(messages);
    });
}

#[test]
fn an_embed_from_an_unknown_site_hides_until_clicked_once() {
    let (mut app, _folder) = preview();
    with_embed(&mut app, "https://example.com/notes");
    assert!(shows(&app, "Trip notes"), "off unless turned on");
    block_embeds(&mut app, true);
    assert!(shows(&app, "Look at this"));
    assert!(shows(&app, "Embed from example.com hidden"));
    assert!(!shows(&app, "Trip notes"));
    let _ = app.update(Message::Hardening(Global::ShowEmbed("card".into(), 0)));
    assert!(shows(&app, "Trip notes"), "shown once clicked");
    block_embeds(&mut app, false);
}

#[test]
fn an_embed_from_an_allowed_site_shows() {
    let (mut app, _folder) = preview();
    block_embeds(&mut app, true);
    with_embed(&mut app, "https://www.youtube.com/watch?v=1");
    assert!(shows(&app, "Trip notes"));
    assert!(!shows(&app, "hidden"));
    block_embeds(&mut app, false);
}

#[test]
fn a_device_turned_off_is_refused_with_a_notice() {
    let (mut app, _folder) = preview();
    app.client.dispatch(Action::SelectRoom("lounge".into()));
    let _ = app.sync();
    assert!(app.client.state().voice.active(), "the preview joins");
    open(&mut app);
    set(&mut app, Setting::Allow(Device::Camera, false));
    assert_eq!(app.layout.prefs.allow_camera, Some(false));
    app.client.dispatch(Action::Voice(Command::Video(true)));
    let _ = app.sync();
    assert_eq!(notice(&app).as_deref(), Some(Device::Camera.refused()));
    assert_eq!(app.client.state().voice.camera_phase, CameraPhase::Off);
    set(&mut app, Setting::Allow(Device::Screen, false));
    app.client.dispatch(Action::Voice(Command::SwitchLive));
    let _ = app.sync();
    assert_eq!(notice(&app).as_deref(), Some(Device::Screen.refused()));
    // The microphone: voice messages and the mic test say why.
    assert!(crate::hardening::mic_refused(&app).is_none());
    let voice_message = || crate::voice_note::VoiceNote::Failed {
        room: "lounge".into(),
        from_file: false,
    };
    app.composer.voice = Some(voice_message());
    set(&mut app, Setting::Allow(Device::Microphone, false));
    assert!(app.composer.voice.is_none(), "the voice message stops");
    assert_eq!(
        crate::hardening::mic_refused(&app).as_deref(),
        Some(Device::Microphone.refused())
    );
    // Allowed for a while, the camera opens again.
    let _ = app.update(Message::Settings(SettingsEvent::Hardening(Event::Grant(
        Device::Camera,
        5,
    ))));
    assert!(shows(&app, "Revoke"));
    app.client.app.state.notice = None;
    app.client.dispatch(Action::Voice(Command::Video(true)));
    let _ = app.sync();
    assert_ne!(notice(&app).as_deref(), Some(Device::Camera.refused()));
    let _ = app.update(Message::Settings(SettingsEvent::Hardening(Event::Revoke(
        Device::Camera,
    ))));
    assert!(backcord_core::hardening::refusal(Device::Camera).is_some());
    // The microphone revoked: what it records stops too, on the tick the
    // revoke hands on.
    let _ = app.update(Message::Settings(SettingsEvent::Hardening(Event::Grant(
        Device::Microphone,
        5,
    ))));
    app.composer.voice = Some(voice_message());
    let _ = app.update(Message::Settings(SettingsEvent::Hardening(Event::Revoke(
        Device::Microphone,
    ))));
    let _ = app.update(Message::Hardening(Global::Tick));
    assert!(app.composer.voice.is_none(), "the voice message stops");
}

#[test]
fn the_microphone_can_be_blocked_outside_calls() {
    let (mut app, _folder) = preview();
    assert!(!app.client.state().voice.active());
    assert!(crate::hardening::mic_refused(&app).is_none());
    open(&mut app);
    set(&mut app, Setting::MicOutsideCalls(true));
    assert!(crate::hardening::mic_refused(&app).is_some());
    set(&mut app, Setting::MicOutsideCalls(false));
}

/// A voice message recorded already, waiting to go, was thrown away as the
/// microphone's permission ended.
#[test]
fn a_voice_message_made_already_outlives_the_microphones_permission() {
    use crate::voice_note::VoiceNote;
    let (mut app, folder) = preview();
    app.composer.voice = Some(VoiceNote::Recorded {
        room: "lounge".into(),
        path: folder.path().join("voice-message.ogg"),
        clip: backcord_core::chat::VoiceClip {
            duration_ms: 3_000,
            waveform: vec![100; 150],
        },
    });
    crate::hardening::stop_device(&mut app, Device::Microphone);
    assert!(app.composer.voice.is_some(), "it waits on");
}

/// Voice's sensitivity bar and mic test, open as a call ends, kept the
/// microphone open though it's blocked outside calls.
#[test]
fn voices_meter_stops_as_the_microphone_is_blocked() {
    let (mut app, _folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    let open_mic = |app: &App| {
        app.win
            .settings
            .get()
            .is_some_and(|settings| settings.voice.testing || settings.voice.gate.is_some())
    };
    let _ = app.update(Message::Settings(SettingsEvent::Open(Section::Voice)));
    let _ = app.update(Message::Settings(SettingsEvent::Voice(
        crate::settings::voice::Event::MicTest,
    )));
    assert!(open_mic(&app), "the test runs");
    app.layout.prefs.block_mic_outside_calls = Some(true);
    crate::hardening::apply(&app.layout.prefs);
    let _ = app.sync();
    assert!(!open_mic(&app), "blocked");
    // Nor does the page open it again.
    let _ = app.update(Message::Settings(SettingsEvent::Open(Section::Voice)));
    assert!(!open_mic(&app));
    app.layout.prefs.block_mic_outside_calls = None;
    crate::hardening::apply(&app.layout.prefs);
}

/// App Lock left Settings' mic test playing, and a camera's preview filming,
/// behind it; the meter doesn't open the microphone again meanwhile.
#[test]
fn what_opened_the_microphone_ends_as_the_lock_shuts() {
    let (mut app, _folder) = preview();
    let _volumes = crate::layout::tests::hold_volumes();
    let _ = app.update(Message::Settings(SettingsEvent::Open(Section::Voice)));
    let _ = app.update(Message::Settings(SettingsEvent::Voice(
        crate::settings::voice::Event::MicTest,
    )));
    app.layout.prefs.app_lock = Some(true);
    app.layout.prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    let _ = crate::app_lock::shut(&mut app);
    let _ = app.sync();
    let settings = app.win.settings.get().expect("Settings stay open");
    assert!(!settings.voice.testing);
    assert!(settings.voice.gate.is_none() && settings.voice.camera.is_none());
}

#[test]
fn an_unsafe_link_is_refused_with_a_notice() {
    let (mut app, _folder) = preview();
    crate::browser::open("javascript:alert(1)");
    assert!(crate::browser::refusal_waiting());
    let _ = app.update(Message::Hardening(Global::Tick));
    assert!(!crate::browser::refusal_waiting());
    assert!(notice(&app).is_some_and(|notice| notice.contains("files or scripts")));
    // A web page is opened (not on the test display), with no notice.
    crate::browser::open("https://example.com/");
    assert!(!crate::browser::refusal_waiting());
}

#[test]
fn the_browser_links_open_in_is_kept() {
    let (mut app, folder) = preview();
    open(&mut app);
    let path = std::env::current_exe().expect("the test's program");
    set(
        &mut app,
        Setting::Browser(Some(Browser {
            name: "Firefox".into(),
            path: path.clone(),
        })),
    );
    assert_eq!(app.layout.prefs.links_browser.as_deref(), Some("Firefox"));
    crate::layout::flush(folder.path());
    let kept: serde_json::Value = serde_json::from_slice(
        &std::fs::read(folder.path().join("layout.json")).expect("the layout"),
    )
    .expect("JSON");
    assert_eq!(kept["links_browser"], "Firefox");
    assert_eq!(kept["links_browser_path"], path.to_string_lossy().as_ref());
    set(&mut app, Setting::Browser(None));
    assert_eq!(app.layout.prefs.links_browser, None);
}

#[test]
fn the_request_log_shows_and_rules_what_it_saw() {
    use backcord_core::backcord_discord::firewall::Seen;
    let (mut app, _folder) = preview();
    open(&mut app);
    set(&mut app, Setting::RequestLog(true));
    let seen = |url: &str, blocked: bool| Seen {
        url: url.into(),
        method: Some("GET".into()),
        blocked,
        source: "Discord API",
        at: backcord_core::clock::now_ms(),
    };
    app.win
        .settings
        .get_mut()
        .expect("Settings open")
        .hardening
        .pin(
            vec![
                seen("https://discord.com/api/v9/science", true),
                seen("https://discord.com/api/v9/users/@me", false),
            ],
            Vec::new(),
        );
    assert!(shows(&app, "https://discord.com/api/v9/users/@me"));
    assert!(shows(&app, "Export filtered logs"));
    let _ = app.update(Message::Settings(SettingsEvent::Hardening(Event::State(2))));
    assert!(!shows(&app, "https://discord.com/api/v9/users/@me"));
    let _ = app.update(Message::Settings(SettingsEvent::Hardening(Event::Rule(
        "https://discord.com/api/v9/science".into(),
        crate::hardening::Exact::Allow,
    ))));
    assert_eq!(
        app.layout.prefs.firewall_allowed_urls.as_deref(),
        Some("https://discord.com/api/v9/science")
    );
    assert!(shows(&app, "Reset rule"));
    set(&mut app, Setting::RequestLog(false));
}
