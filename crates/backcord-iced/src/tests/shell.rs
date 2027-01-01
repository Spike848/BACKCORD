//! The window's frame and what's round it: the tray, notifications, links
//! a later start hands over, the window's own title bar and the zoom.

use std::sync::{Arc, Mutex};

use backcord_core::application::Navigation;
use iced::{
    Point,
    keyboard::{Key, key},
    window,
};
use iced_test::simulator::click;

use super::{change, interact, preview, shows, unread};
use crate::{
    app::{App, Message},
    desktop::{ABOUT, Heard, Tray, TrayChoice},
    settings::Section,
    shell::Event,
    window_bar,
};

/// A tray that keeps what it was told to show, there while `available`.
struct Kept {
    available: bool,
    shown: Arc<Mutex<Vec<bool>>>,
}

impl Tray for Kept {
    fn available(&self) -> bool {
        self.available
    }

    fn show(&self, shown: crate::desktop::TrayShown) {
        self.shown.lock().expect("shown").push(shown.unread);
    }
}

/// The window open, with a tray beside it; what the tray shows.
fn with_tray(app: &mut App, available: bool) -> Arc<Mutex<Vec<bool>>> {
    let shown = Arc::<Mutex<Vec<bool>>>::default();
    app.shell.tray = Some(Box::new(Kept {
        available,
        shown: Arc::clone(&shown),
    }));
    app.shell.window = Some(window::Id::unique());
    shown
}

fn heard(app: &mut App, heard: Heard) {
    let _ = app.update(Message::Shell(Event::Heard(heard)));
}

/// What the thread that writes files says is a notice of the window's.
#[test]
fn what_couldnt_be_kept_is_told_as_a_notice() {
    let (mut app, _folder) = preview();
    heard(&mut app, Heard::Notice("It couldn't be saved yet."));
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("It couldn't be saved yet.")
    );
}

/// The window draws its own title bar.
fn own_bar(app: &mut App) {
    app.shell.own_title_bar = true;
    crate::window_bar::fit_window(app);
}

#[test]
fn closing_with_a_tray_drops_the_window_and_the_tray_brings_it_back() {
    let (mut app, _folder) = preview();
    with_tray(&mut app, true);
    let first = app.shell.window.expect("the window");
    let _picture = super::a_picture_shown(&mut app);
    let _ = app.update(Message::Shell(Event::CloseRequested(first)));
    assert!(app.shell.window.is_none(), "closed to the tray");
    assert!(
        app.win.pictures.is_empty(),
        "every picture made for it went"
    );
    assert!(app.win.icons.is_empty(), "and every icon");
    assert!(app.shell.tray.is_some(), "still running");
    assert_eq!(app.shell.size, Some(app.shell.frame), "its size kept");
    heard(&mut app, Heard::Tray(TrayChoice::Open));
    assert!(
        app.shell.window.is_some_and(|id| id != first),
        "a new window"
    );
}

#[test]
fn a_lost_gpu_makes_the_windows_again_and_the_call_goes_on() {
    use crate::shell::{Back, Lost};
    let (mut app, _folder) = preview();
    with_tray(&mut app, true);
    let first = app.shell.window.expect("the window");
    let _ = app.open_settings(Section::Advanced);
    let in_call = app.client.state().voice.active();
    app.shell.minimized = true;
    app.shell.focused = false;
    app.shell.size = Some(iced::Size::new(900.0, 700.0));
    app.shell.frame = iced::Size::ZERO;
    heard(&mut app, Heard::GpuLost);
    assert_eq!(app.shell.window, Some(first), "a moment for the driver");
    let _ = app.update(Message::Shell(Event::CloseLost));
    assert!(app.shell.window.is_none(), "closed, so the GPU is let go");
    assert_eq!(
        app.shell.size,
        Some(iced::Size::new(900.0, 700.0)),
        "minimized, it keeps the size it had"
    );
    assert_eq!(
        app.shell.lost,
        Some(Lost {
            main: true,
            minimized: true,
            ..Lost::default()
        })
    );
    let _ = app.update(Message::Shell(Event::OpenLost));
    assert_eq!(app.shell.lost, None);
    let id = app.shell.window.expect("a window");
    assert_ne!(id, first, "a new one");
    let back = Back {
        minimized: true,
        focused: false,
    };
    assert_eq!(app.shell.back, Some(back));
    let _ = app.update(Message::Shell(Event::Opened(id)));
    assert!(!app.shell.focused, "minimized, nobody looks at it");
    assert_eq!(app.shell.back, None);
    assert!(app.win.settings.is_open(), "Settings stay");
    assert_eq!(app.client.state().voice.active(), in_call);
}

/// The words being written outlive the graphics card's driver, once and when
/// it's lost so often that BACKCORD starts again on the CPU.
#[test]
fn a_lost_gpu_keeps_the_words_being_written() {
    use backcord_core::application::Action;
    let (mut app, _folder) = preview();
    with_tray(&mut app, true);
    app.client
        .dispatch(Action::SetDraft("half a thought".into()));
    for loss in 1..=3 {
        heard(&mut app, Heard::GpuLost);
        assert_eq!(app.client.state().draft(), "half a thought", "loss {loss}");
        if loss == 3 {
            assert!(app.shell.tray.is_none(), "it quits, to start again");
            break;
        }
        let _ = app.update(Message::Shell(Event::CloseLost));
        assert!(app.shell.window.is_none());
        let _ = app.update(Message::Shell(Event::OpenLost));
        let id = app.shell.window.expect("a window");
        let _ = app.update(Message::Shell(Event::Opened(id)));
        assert_eq!(app.client.state().draft(), "half a thought", "back {loss}");
    }
}

#[test]
fn a_gpu_lost_in_the_tray_opens_no_window() {
    let (mut app, _folder) = preview();
    with_tray(&mut app, true);
    app.shell.window = None;
    let _ = app.update(Message::Shell(Event::CloseLost));
    let _ = app.update(Message::Shell(Event::OpenLost));
    assert!(app.shell.window.is_none());
}

#[test]
fn a_window_asked_for_while_the_card_is_away_opens_once_its_back() {
    let (mut app, _folder) = preview();
    with_tray(&mut app, true);
    app.shell.window = None;
    let _ = app.update(Message::Shell(Event::CloseLost));
    let _ = app.open_window();
    assert!(app.shell.window.is_none(), "no card to open it on yet");
    let _ = app.update(Message::Shell(Event::OpenLost));
    assert!(app.shell.window.is_some());
    let id = app.shell.window.expect("the window");
    let _ = app.update(Message::Shell(Event::Opened(id)));
    assert!(app.shell.focused);
}

#[test]
fn a_window_brought_back_isnt_long_minimized() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Shell(Event::Resized(iced::Size::ZERO)));
    let sized = app.shell.sized;
    assert!(app.long_minimized(sized));
    let size = iced::Size::new(900.0, 700.0);
    let _ = app.update(Message::Shell(Event::Resized(size)));
    assert!(!app.long_minimized(sized));
    // Minimized again, the first time's wait says nothing of it.
    let _ = app.update(Message::Shell(Event::Resized(iced::Size::ZERO)));
    assert!(!app.long_minimized(sized));
}

#[test]
fn a_window_on_another_display_has_its_own_scale() {
    let (mut app, _folder) = preview();
    app.shell.display_scale = Some(1.0);
    app.shell.monitor_scale = None;
    app.shell.zoom = 1.0;
    let near = |a: f32, b: f32| (a - b).abs() < 0.001;
    assert!(near(app.scale_in(None), app.device_scale()));
    assert!(near(app.scale_in(Some(1.5)), 1.5));
    app.shell.zoom = 1.25;
    assert!(near(app.scale_in(Some(2.0)), 2.5));
}

/// A theme being edited in Appearance, a colour changed: what the window
/// shows until it's saved or cancelled; and the colour it had.
fn editing_a_theme(app: &mut App) -> iced::Color {
    use crate::settings::{ThemeEvent, appearance_event};
    let before = app.theme.chat;
    let _ = app.open_settings(Section::Appearance);
    let _ = app.update(appearance_event(ThemeEvent::New));
    let chat = backcord_core::theme::Theme::NAMES
        .iter()
        .position(|name| *name == "chat")
        .expect("chat");
    let _ = app.update(appearance_event(ThemeEvent::Colour(chat, "#102030".into())));
    assert_eq!(app.theme.chat, crate::style::hex(0x102030), "shown at once");
    before
}

#[test]
fn closing_to_the_tray_lets_go_of_the_microphone_settings_and_the_videos() {
    use crate::call::{Event as Call, Popup};
    let (mut app, _folder) = preview();
    with_tray(&mut app, true);
    // In the preview's call, its stage shown, someone's camera on it.
    for _ in 0..2 {
        app.client
            .dispatch(backcord_core::application::Action::SelectRoom(
                "lounge".into(),
            ));
        let _ = app.sync();
    }
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    change(&mut app, move |state| {
        state.voice.participants[0].video = Some(camera);
    });
    assert!(feed.shown_at().is_some(), "made for its tile");
    let before = editing_a_theme(&mut app);
    // The input menu over Settings, its level measured.
    let _ = app.update(Message::Call(Call::Open(Popup::Input)));
    assert!(crate::call::metering(&app));
    let id = app.shell.window.expect("the window");
    let _ = app.update(Message::Shell(Event::CloseRequested(id)));
    assert!(app.shell.window.is_none(), "closed to the tray");
    assert!(!crate::call::metering(&app), "the microphone let go");
    assert_eq!(app.call.popup, None);
    assert!(!app.win.settings.is_open());
    assert_eq!(app.theme.chat, before, "the edited theme cancelled");
    assert_eq!(feed.shown_at(), None, "no frames made for nobody");
    assert!(!crate::call::stage::stage_shown(&app));
    // Back from the tray, the call's stage shows again.
    heard(&mut app, Heard::Tray(TrayChoice::Open));
    let id = app.shell.window.expect("a new window");
    let _ = app.update(Message::Shell(Event::Opened(id)));
    assert!(feed.shown_at().is_some(), "made again");
}

#[test]
fn the_trays_icon_is_made_once_after_the_window_opened() {
    let (mut app, _folder) = preview();
    with_tray(&mut app, true);
    let _ = app.update(Message::Shell(Event::StartTray));
    assert!(app.shell.tray.is_some(), "there already: it stays");
    app.shell.tray_due = true;
    let _ = app.quit();
    assert!(!app.shell.tray_due, "none comes after quitting");
    let _ = app.update(Message::Shell(Event::StartTray));
    assert!(app.shell.tray.is_none());
}

/// Memory was given back half a second after the window closed even with it
/// open again, which took the pages it was drawing with; and what a video in
/// a window of its own held stayed, as nothing gave it back once that closed.
#[test]
fn memory_is_given_back_once_no_window_needs_it() {
    let (mut app, _folder) = preview();
    with_tray(&mut app, true);
    let id = app.shell.window.expect("the window");
    let _ = app.update(Message::Shell(Event::CloseRequested(id)));
    heard(&mut app, Heard::Tray(TrayChoice::Open));
    assert!(!app.releases(), "it's open again");
    assert!(!app.shell.release_again);

    let id = app.shell.window.expect("the window again");
    let _ = app.update(Message::Shell(Event::CloseRequested(id)));
    let pip = window::Id::unique();
    app.playback.pip = Some(crate::pip::Pip {
        id: pip,
        size: iced::Size::new(480.0, 270.0),
        scale: None,
    });
    let closed = |app: &mut App, id| app.shell_event(Event::Closed(id)).units();
    assert!(app.releases(), "the window's goes though a video plays on");
    assert_eq!(closed(&mut app, id), 0, "the video is still there");
    assert!(app.shell.release_again);
    assert_eq!(closed(&mut app, pip), 1, "the last one: given back again");
    assert!(app.releases());
    assert_eq!(closed(&mut app, pip), 0, "once");
}

/// A pointer that rests on the tray's icon has the graphics made ready only
/// for a window that isn't there, and changes nothing else.
#[test]
fn a_pointer_on_the_trays_icon_readies_only_a_window_that_isnt_open() {
    let (mut app, _folder) = preview();
    with_tray(&mut app, true);
    assert!(!app.waits_for_window(), "it's open");
    let id = app.shell.window.expect("the window");
    let _ = app.update(Message::Shell(Event::CloseRequested(id)));
    assert!(app.waits_for_window());
    heard(&mut app, Heard::Tray(TrayChoice::Near));
    assert!(app.shell.window.is_none(), "nothing opens by itself");
    // The tests draw on the CPU, as a BACKCORD without a card does.
    assert_eq!(app.shell.ahead, 0, "no card to make ready");
    let _ = app.update(Message::Shell(Event::AheadOver(0)));
    // A lost card is waited for, and readied, by itself.
    app.shell.lost = Some(crate::shell::Lost::default());
    assert!(!app.waits_for_window());
}

#[test]
fn closing_without_a_tray_or_with_close_to_tray_off_quits() {
    let (mut app, _folder) = preview();
    with_tray(&mut app, false);
    let id = app.shell.window.expect("the window");
    let _ = app.update(Message::Shell(Event::CloseRequested(id)));
    assert!(app.shell.tray.is_none(), "quitting lets the tray go");

    let (mut app, _folder) = preview();
    with_tray(&mut app, true);
    app.layout.prefs.close_to_tray = Some(false);
    let id = app.shell.window.expect("the window");
    let _ = app.update(Message::Shell(Event::CloseRequested(id)));
    assert!(app.shell.tray.is_none());
}

#[test]
fn the_tray_shows_the_dot_for_a_mention_or_an_unread_dm_not_a_channel() {
    let (mut app, _folder) = preview();
    let shown = with_tray(&mut app, true);
    let last = |shown: &Arc<Mutex<Vec<bool>>>| *shown.lock().expect("shown").last().expect("shown");
    change(&mut app, |state| {
        for room in state.rooms.iter_mut().map(Arc::make_mut) {
            room.unread = 0;
            room.mentions = 0;
        }
    });
    assert!(!last(&shown));
    unread(&mut app, "games", 0);
    assert!(!last(&shown), "an unread channel isn't enough");
    unread(&mut app, "games", 1);
    assert!(last(&shown), "a mention is");
    unread(&mut app, "games", 0);
    unread(&mut app, "riley", 0);
    assert!(last(&shown), "so is an unread DM");
}

#[test]
fn the_taskbar_badge_counts_mentions_and_unread_dms_unless_turned_off() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        for room in state.rooms.iter_mut().map(Arc::make_mut) {
            room.unread = 0;
            room.mentions = 0;
        }
    });
    assert_eq!(app.shell.badge, Some(0));
    unread(&mut app, "games", 0);
    assert_eq!(app.shell.badge, Some(0), "an unread channel isn't counted");
    unread(&mut app, "games", 2);
    assert_eq!(app.shell.badge, Some(2), "its mentions are");
    change(&mut app, |state| {
        let riley = state
            .rooms
            .iter_mut()
            .map(Arc::make_mut)
            .find(|room| room.id == "riley")
            .expect("the DM");
        riley.unread = 3;
    });
    assert_eq!(app.shell.badge, Some(5), "and a DM's unread messages");
    let _ = app.open_settings(Section::Notifications);
    interact(&mut app, |ui| {
        ui.click("Enable Unread Message Badge").expect("the switch");
    });
    assert_eq!(app.layout.prefs.unread_badge, Some(false));
    assert_eq!(app.shell.badge, Some(0), "turned off");
    interact(&mut app, |ui| {
        ui.click("Enable Taskbar Flashing").expect("the switch");
    });
    assert_eq!(app.layout.prefs.taskbar_flashing, Some(false));
}

/// The taskbar said how many wait to whoever sat at a locked BACKCORD.
#[test]
fn app_lock_takes_the_taskbars_count_away_until_its_opened() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        for room in state.rooms.iter_mut().map(Arc::make_mut) {
            room.unread = 0;
            room.mentions = 0;
        }
    });
    unread(&mut app, "games", 2);
    assert_eq!(app.shell.badge, Some(2));
    app.layout.prefs.app_lock = Some(true);
    app.layout.prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    let _ = app.update(Message::AppLock(crate::app_lock::Event::LockNow));
    assert!(app.lock.locked);
    assert_eq!(app.shell.badge, Some(0), "locked");
    unread(&mut app, "games", 5);
    assert_eq!(app.shell.badge, Some(0), "nor what comes meanwhile");
    let _ = crate::app_lock::open(&mut app);
    assert_eq!(app.shell.badge, Some(5), "back once it's open");
}

#[test]
fn a_notification_click_opens_its_conversation_over_settings() {
    let (mut app, _folder) = preview();
    let before = editing_a_theme(&mut app);
    heard(&mut app, Heard::Opened("riley".into()));
    assert!(!app.win.settings.is_open());
    assert_eq!(app.theme.chat, before, "closed as their own button would");
    let state = app.client.state();
    assert_eq!(state.navigation, Navigation::DirectMessages);
    assert_eq!(state.selected.as_deref(), Some("riley"));
}

/// A click on the card of the conversation under a server's or a channel's
/// settings closed only the card: the settings still covered it.
#[test]
fn a_notification_click_closes_the_servers_and_the_channels_settings() {
    use backcord_core::{application::Action, backcord_discord::ready::permission};
    let general = "discord:10:11";
    let (mut app, _folder) = super::server::discord_server(
        permission::MANAGE_GUILD | permission::MANAGE_CHANNELS,
        |_, _| {},
    );
    app.client.dispatch(Action::OpenChat(general.into()));
    for open in [
        Action::OpenServerSettings("discord:10".into()),
        Action::OpenChannelSettings(general.into()),
    ] {
        app.client.dispatch(open);
        let _ = app.sync();
        assert!(crate::call::dm::screen_over(&app), "the settings cover it");
        heard(&mut app, Heard::Opened(general.into()));
        assert!(!crate::call::dm::screen_over(&app));
        assert_eq!(app.client.state().selected.as_deref(), Some(general));
    }
}

/// Each click on a notification counted as a try at leaving, and the third
/// closed the settings without what was written in them.
#[test]
fn notification_clicks_never_drop_a_servers_unsaved_settings() {
    use backcord_core::{
        application::{Action, SettingsText},
        backcord_discord::ready::permission,
        chat::{ServerProfile, ServerSettingsPage, SettingsSection},
    };
    let general = "discord:10:11";
    let (mut app, _folder) = super::server::discord_server(permission::MANAGE_GUILD, |_, _| {});
    app.client
        .dispatch(Action::OpenServerSettings("discord:10".into()));
    super::server::load(
        &mut app,
        SettingsSection::Profile,
        ServerSettingsPage::Profile(ServerProfile {
            name: "Test".into(),
            ..Default::default()
        }),
    );
    app.client.dispatch(Action::WriteServerSetting {
        field: SettingsText::Description,
        text: "Draft".into(),
    });
    for click in 1..=4 {
        heard(&mut app, Heard::Opened(general.into()));
        let state = app.client.state();
        assert_eq!(state.selected.as_deref(), Some(general), "open beneath");
        let settings = state.server_settings.as_ref().expect("still open");
        assert!(settings.changed(), "the draft is kept");
        assert_eq!((settings.nudge, settings.refused), (click, 0));
    }
}

#[test]
fn the_release_notification_opens_about() {
    let (mut app, _folder) = preview();
    heard(&mut app, Heard::Opened(ABOUT.into()));
    let settings = app.win.settings.get().expect("settings");
    assert_eq!(settings.section, Some(Section::About));
}

#[test]
fn a_later_start_hands_over_a_discord_link_and_not_another() {
    let (mut app, _folder) = preview();
    with_tray(&mut app, true);
    heard(
        &mut app,
        Heard::Launched {
            token: None,
            link: Some("https://example.com/somewhere".into()),
        },
    );
    assert!(app.shell.pending_link.is_none());
    // The preview isn't Discord: the link waits for Discord to be online.
    let link = "https://discord.com/channels/1/2";
    heard(
        &mut app,
        Heard::Launched {
            token: None,
            link: Some(link.into()),
        },
    );
    assert_eq!(app.shell.pending_link.as_deref(), Some(link));
}

#[test]
fn the_own_title_bar_names_the_place_and_its_inbox_lists_the_unreads() {
    let (mut app, _folder) = preview();
    let frame = app.shell.frame;
    own_bar(&mut app);
    assert_eq!(app.window.height, frame.height - window_bar::HEIGHT);
    let _ = app.update(Message::Rail(crate::rail::Event::Server("coop".into())));
    assert!(shows(&app, "Co-op crew"));
    unread(&mut app, "games", 2);
    assert!(!shows(&app, "Mentions"));
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    assert!(shows(&app, "Inbox"));
    assert!(shows(&app, "Mentions"));
    assert!(shows(&app, "#games"));
    // What comes while it's open shows in it.
    assert!(!shows(&app, "#general"));
    unread(&mut app, "general", 1);
    assert!(
        shows(&app, "#general"),
        "a new unread shows in the open inbox"
    );
    let _ = app.update(Message::Bar(window_bar::Event::InboxOpen("games".into())));
    assert_eq!(app.client.state().selected.as_deref(), Some("games"));
    assert!(app.inbox.is_none(), "opening a row closes it");
}

#[test]
fn under_the_own_title_bar_clicks_land_on_what_they_point_at() {
    let (mut app, _folder) = preview();
    own_bar(&mut app);
    interact(&mut app, |ui| {
        ui.click("games").expect("the games channel");
    });
    assert_eq!(app.client.state().selected.as_deref(), Some("games"));
    // Just above the bar's foot is the bar, not the content under it.
    interact(&mut app, |ui| {
        ui.point_at(Point::new(300.0, window_bar::HEIGHT - 2.0));
        ui.simulate(click());
    });
    assert_eq!(app.client.state().selected.as_deref(), Some("games"));
}

#[test]
fn back_and_forward_follow_the_conversations_visited_outside_settings() {
    let (mut app, _folder) = preview();
    let first = app.client.state().selected.clone();
    interact(&mut app, |ui| {
        ui.click("games").expect("the games channel");
    });
    let _ = app.update(Message::Bar(window_bar::Event::Back));
    assert_eq!(app.client.state().selected, first);
    let _ = app.open_settings(Section::Appearance);
    let _ = app.update(Message::Bar(window_bar::Event::Forward));
    assert_eq!(
        app.client.state().selected,
        first,
        "not while Settings shows"
    );
    let _ = app.close_settings();
    let _ = app.update(Message::Bar(window_bar::Event::Forward));
    assert_eq!(app.client.state().selected.as_deref(), Some("games"));
}

#[test]
fn ctrl_and_plus_zoom_in_ctrl_and_zero_back_and_the_room_shrinks() {
    let (mut app, _folder) = preview();
    let width = app.window.width;
    let plus = Key::Character("=".into());
    let _ = app.update(Message::Shell(Event::Zoom(
        plus,
        key::Physical::Code(key::Code::Equal),
    )));
    assert!((app.shell.zoom - 1.05).abs() < 0.001, "{}", app.shell.zoom);
    assert!((app.window.width - width / 1.05).abs() < 0.5);
    let kept = crate::layout::Layout::read(app.client.root()).zoom;
    assert_eq!(kept, Some(app.shell.zoom), "the level kept");
    let zero = Key::Character("0".into());
    let _ = app.update(Message::Shell(Event::Zoom(
        zero,
        key::Physical::Code(key::Code::Digit0),
    )));
    assert!((app.shell.zoom - 1.0).abs() < 0.001);
    assert!((app.window.width - width).abs() < 0.5);
}

#[test]
fn a_saved_zoom_too_large_for_the_window_comes_down_to_its_room() {
    let folder = tempfile::tempdir_in(super::local()).expect("test folder");
    std::fs::write(folder.path().join("layout.json"), r#"{"zoom": 1.8}"#).expect("the layout");
    let mut app = super::start(&folder, true);
    // The window opens at its size in the desktop's pixels.
    assert!((app.shell.zoom - 1.8).abs() < 0.001);
    let opened = app.shell.frame;
    assert!((opened.width * 1.8 - 1120.0).abs() < 0.5, "{opened:?}");
    let _ = app.update(Message::Shell(Event::Resized(opened)));
    // 1120 by 760 pixels hold the 800 by 560 layout at most 1.357 times.
    assert!(
        (app.shell.zoom - 760.0 / 560.0).abs() < 0.001,
        "{}",
        app.shell.zoom
    );
    assert!(app.shell.frame.width >= 800.0 && app.shell.frame.height >= 559.9);
    // Only at the start: a level stepped to later is the window's own.
    let _ = app.update(Message::Shell(Event::Resized(iced::Size::new(
        830.0, 560.0,
    ))));
    assert!((app.shell.zoom - 760.0 / 560.0).abs() < 0.001);
    let kept = crate::layout::Layout::read(folder.path()).zoom;
    assert_eq!(kept, Some(1.8), "the saved level stays for a larger screen");
}

/// iced tells an opened window's size twice; the second, in the units of the
/// zoom it opened with, was taken for a smaller window, and the pickers
/// opened away from their button.
#[test]
fn a_size_told_twice_as_the_zoom_comes_down_is_the_same_window() {
    let folder = tempfile::tempdir_in(super::local()).expect("test folder");
    std::fs::write(folder.path().join("layout.json"), r#"{"zoom": 1.8}"#).expect("the layout");
    let mut app = super::start(&folder, true);
    let opened = app.shell.frame;
    let _ = app.update(Message::Shell(Event::Resized(opened)));
    let fitted = app.shell.frame;
    let _ = app.update(Message::Shell(Event::Resized(opened)));
    assert!(
        (app.shell.frame.width - fitted.width).abs() < 0.5
            && (app.shell.frame.height - fitted.height).abs() < 0.5,
        "{:?} after {fitted:?}",
        app.shell.frame
    );
    // The next is the window's own.
    let _ = app.update(Message::Shell(Event::Resized(iced::Size::new(
        840.0, 570.0,
    ))));
    assert_eq!(app.shell.frame, iced::Size::new(840.0, 570.0));
}

#[test]
fn ctrl_and_the_wheel_zoom_and_nothing_scrolls() {
    use iced::mouse;
    let (mut app, _folder) = preview();
    let scrolled = app.timeline.from_end;
    interact(&mut app, |ui| {
        ui.point_at(iced::Point::new(600.0, 300.0));
        ui.simulate([
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(
                iced::keyboard::Modifiers::CTRL,
            )),
            iced::Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
            }),
            // A touchpad's 30 px is half a step: nothing yet.
            iced::Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -30.0 },
            }),
        ]);
    });
    assert!((app.shell.zoom - 1.05).abs() < 0.001, "{}", app.shell.zoom);
    assert_eq!(app.timeline.from_end, scrolled, "the timeline stays put");
}

#[test]
fn pictures_play_while_nobody_uses_backcord_but_not_with_reduce_motion() {
    use std::sync::atomic::Ordering;

    use crate::away::{Event as Away, LAST_USE, QUIET};
    let (mut app, _folder) = preview();
    app.layout.prefs.animate = crate::layout::Animate::Always;
    assert!(crate::pictures::plays(&app));
    // Used a moment ago: the check waits on.
    LAST_USE.store(super::now_ms(), Ordering::Relaxed);
    let _ = app.update(Message::Away(Away::Check));
    assert!(!app.away.inactive);
    // Quiet for longer than QUIET: Discord hears, and pictures play on, as
    // in Discord, which stops them only out of focus.
    let quiet = super::now_ms() - QUIET.as_millis() as u64 - 1000;
    LAST_USE.store(quiet, Ordering::Relaxed);
    let _ = app.update(Message::Away(Away::Check));
    assert!(app.away.inactive);
    assert!(crate::pictures::plays(&app));
    let _ = app.update(Message::Away(Away::Used));
    assert!(!app.away.inactive);
    app.layout.prefs.animate = crate::layout::Animate::Focused;
    assert!(crate::pictures::plays(&app));
    app.shell.focused = false;
    assert!(!crate::pictures::plays(&app));
    app.shell.focused = true;
    app.layout.prefs.reduce_motion = Some(true);
    assert!(!crate::pictures::plays(&app));
}

#[test]
fn a_middle_click_under_the_own_title_bar_scrolls_only_as_the_pointer_moves() {
    use iced::mouse::{Button, Event as Mouse};
    use iced_test::selector::Candidate;
    let (mut app, _folder) = preview();
    own_bar(&mut app);
    // A history long enough to scroll.
    interact(&mut app, |ui| {
        ui.click(iced::widget::Id::new(crate::composer::COMPOSER))
            .expect("the composer");
        for line in 0..40 {
            ui.typewrite(&format!("message {line}"));
            ui.tap_key(Key::Named(key::Named::Enter));
        }
    });
    let at = Point::new(600.0, 400.0);
    let start = std::time::Instant::now();
    let frame = |ms: u64| {
        iced::Event::Window(window::Event::RedrawRequested(
            start + std::time::Duration::from_millis(ms),
        ))
    };
    let offset = |ui: &mut iced_test::Simulator<'_, Message>| {
        ui.find(|candidate: Candidate<'_>| match candidate {
            Candidate::Scrollable {
                id: Some(id),
                translation,
                ..
            } if *id == iced::widget::Id::new(crate::timeline::TIMELINE) => Some(translation.y),
            _ => None,
        })
        .expect("the timeline")
    };
    let mut ui = iced_test::Simulator::with_size(Default::default(), app.shell.frame, app.view());
    let end = offset(&mut ui);
    ui.point_at(at);
    // A pointer that hasn't moved scrolls nothing...
    ui.simulate([
        iced::Event::Mouse(Mouse::ButtonPressed(Button::Middle)),
        iced::Event::Mouse(Mouse::CursorMoved { position: at }),
        frame(0),
        frame(100),
    ]);
    assert_eq!(offset(&mut ui), end, "still");
    // ...and letting go of a press that didn't drag leaves it running, so
    // the pointer moved up scrolls up.
    ui.simulate([iced::Event::Mouse(Mouse::ButtonReleased(Button::Middle))]);
    let up = at - iced::Vector::new(0.0, 100.0);
    ui.point_at(up);
    ui.simulate([
        iced::Event::Mouse(Mouse::CursorMoved { position: up }),
        frame(116),
        frame(132),
    ]);
    let now = offset(&mut ui);
    assert!(now < end, "scrolled up from {end} to {now}");
}

/// A press on the title bar moves the window once the pointer goes 3 px,
/// wherever in the window the move lands: a quick drag leaves the bar's
/// few pixels at once. A release disarms it, so no move with the button
/// up drags.
#[test]
fn a_title_bar_press_drags_from_anywhere_and_a_release_disarms_it() {
    use crate::window_bar::Event as Bar;
    use iced::Point;
    let (mut app, _folder) = preview();
    own_bar(&mut app);
    app.shell.window = Some(iced::window::Id::unique());
    let send = |app: &mut App, event| app.update(Message::Bar(event)).units();
    assert_eq!(
        send(&mut app, Bar::Moved(Point::new(200.0, 300.0))),
        0,
        "not pressed"
    );
    send(&mut app, Bar::Press);
    assert_eq!(send(&mut app, Bar::Moved(Point::new(200.0, 12.0))), 0);
    // The next move is already far below the bar.
    assert!(
        send(&mut app, Bar::Moved(Point::new(200.0, 300.0))) > 0,
        "drags"
    );
    assert!(app.bar_drag.armed.is_none());
    send(&mut app, Bar::Press);
    send(&mut app, Bar::Release);
    assert!(app.bar_drag.armed.is_none());
    send(&mut app, Bar::Moved(Point::new(200.0, 12.0)));
    assert_eq!(
        send(&mut app, Bar::Moved(Point::new(400.0, 300.0))),
        0,
        "released"
    );
}

#[test]
fn the_monitors_scale_is_the_base_where_it_differs_from_the_windows() {
    let (mut app, _folder) = preview();
    let id = iced::window::Id::unique();
    app.shell.window = Some(id);
    app.shell.zoom = 1.25;
    app.shell.display_scale = Some(1.5);
    assert_eq!(app.window_factor(), 1.25, "the window's scale alone");
    assert_eq!(app.device_scale(), 1.875);
    // Held to the primary display's 150% on a 100% one, as Windows'
    // HIGHDPIAWARE setting holds it.
    let _ = app.update(Message::Shell(crate::shell::Event::MonitorScaled(
        id,
        Some(1.0),
    )));
    assert!((app.window_factor() - 1.25 / 1.5).abs() < 1e-6);
    assert_eq!(app.device_scale(), 1.25);
    let _ = app.update(Message::Shell(crate::shell::Event::MonitorScaled(id, None)));
    assert_eq!(app.device_scale(), 1.875, "none names the window's again");
}

#[test]
fn the_windows_size_and_maximizing_are_kept_for_the_next_start() {
    use iced::Size;

    use crate::layout::Placement;
    let (mut app, folder) = preview();
    // The window says its size, then whether that was maximizing.
    let sized = |app: &mut App, width, height, maximized| {
        let _ = app.update(Message::Shell(Event::Resized(Size::new(width, height))));
        let sized = app.shell.sized;
        let _ = app.update(Message::Bar(window_bar::Event::State(
            maximized, false, sized,
        )));
    };
    let placement = |width, height, maximized| {
        Some(Placement {
            width,
            height,
            position: None,
            maximized,
        })
    };
    sized(&mut app, 1300.0, 900.0, false);
    assert_eq!(app.layout.placement, placement(1300, 900, false));
    // Maximized, it keeps the size it goes back to.
    sized(&mut app, 1920.0, 1080.0, true);
    assert_eq!(app.layout.placement, placement(1300, 900, true));
    assert_eq!(app.shell.size, Some(Size::new(1300.0, 900.0)));
    // A window opening maximized is asked its state at the size it's made
    // with and answers once it has the screen's: that answer isn't of the
    // size it has now, so the size to go back to stands.
    let asked = app.shell.sized;
    let _ = app.update(Message::Shell(Event::Resized(Size::new(1920.0, 1080.0))));
    let _ = app.update(Message::Bar(window_bar::Event::State(false, false, asked)));
    assert_eq!(app.layout.placement, placement(1300, 900, true));
    assert_eq!(app.shell.size, Some(Size::new(1300.0, 900.0)));
    // The next start opens as this one was left, its layout zoomed.
    crate::layout::flush(folder.path());
    let mut next = super::start(&folder, true);
    assert_eq!(next.layout.placement, placement(1300, 900, true));
    next.shell.zoom = 1.25;
    next.place_as_kept();
    assert_eq!(next.shell.size, Some(Size::new(1040.0, 720.0)));
    assert!(next.shell.maximized);
    // The test display's size stands, and nothing is kept of it.
    let mut fixed = super::start(&folder, true);
    fixed.shell.fixed_size = true;
    fixed.place_as_kept();
    assert_eq!(fixed.shell.size, None);
    sized(&mut fixed, 1000.0, 700.0, false);
    assert_eq!(fixed.layout.placement, placement(1300, 900, true));
}

#[test]
fn the_windows_place_is_kept_where_the_desktop_says_it() {
    use iced::Size;

    let (mut app, folder) = preview();
    let id = window::Id::unique();
    app.shell.window = Some(id);
    let sized = |app: &mut App, width, height, maximized, full| {
        let _ = app.update(Message::Shell(Event::Resized(Size::new(width, height))));
        let sized = app.shell.sized;
        let _ = app.update(Message::Bar(window_bar::Event::State(
            maximized, full, sized,
        )));
    };
    let at = |app: &mut App, id, at| {
        let _ = app.update(Message::Shell(Event::At(id, at)));
    };
    let kept = |app: &App| app.layout.placement.and_then(|kept| kept.position);
    sized(&mut app, 1300.0, 900.0, false, false);
    // A desktop that says no place: none is kept, and the next window is
    // made showing, where the desktop puts it.
    at(&mut app, id, None);
    assert_eq!(kept(&app), None);
    assert!(app.window_settings().visible);
    at(&mut app, id, Some([200, 120]));
    assert_eq!(kept(&app), Some([200, 120]));
    // Another window's place isn't this one's.
    at(&mut app, window::Id::unique(), Some([7, 7]));
    assert_eq!(kept(&app), Some([200, 120]));
    // Maximized, the desktop says none, and the place it goes back to
    // stands with its size.
    sized(&mut app, 1920.0, 1080.0, true, false);
    at(&mut app, id, None);
    let placement = app.layout.placement.expect("kept");
    assert_eq!(
        (placement.width, placement.height, placement.position),
        (1300, 900, Some([200, 120]))
    );
    assert!(placement.maximized);
    // Full screen, the monitor's corner isn't where the window was.
    sized(&mut app, 1920.0, 1080.0, false, true);
    at(&mut app, id, Some([0, 0]));
    assert_eq!(kept(&app), Some([200, 120]));
    // Moved while it's a window again, it's there.
    sized(&mut app, 1300.0, 900.0, false, false);
    at(&mut app, id, Some([-1400, 60]));
    assert_eq!(kept(&app), Some([-1400, 60]));
    // The next start's window is made hidden, to be shown once it's put
    // there.
    crate::layout::flush(folder.path());
    let mut next = super::start(&folder, true);
    next.place_as_kept();
    assert_eq!(next.shell.position, Some([-1400, 60]));
    assert!(!next.window_settings().visible);
}

#[test]
fn the_preview_says_nothing_of_a_connection() {
    let (mut app, _folder) = preview();
    let _ = app.sync();
    assert!(app.client.sent.is_empty(), "no backend to send to");
    assert_eq!(app.client.state().notice, None);
}

/// A report put off builds the view again as it comes: one that goes sooner
/// calls it off, and the last of a scroll still comes.
#[test]
fn a_report_that_goes_calls_off_the_one_put_off() {
    let (mut app, _folder) = preview();
    std::thread::sleep(crate::client::REPORT_EVERY);
    let _ = app.report();
    assert!(app.reporting.is_none(), "it went");
    let _due = app.report();
    let due = app.reporting.clone().expect("too soon after: put off");
    let _ = app.report();
    assert!(!due.is_aborted(), "still the one put off");
    std::thread::sleep(crate::client::REPORT_EVERY);
    let _ = app.report();
    assert!(app.reporting.is_none() && due.is_aborted(), "called off");
}

#[test]
fn a_conversation_is_read_only_while_the_window_is_in_front() {
    let (mut app, _folder) = preview();
    let id = app.shell.window.expect("the window");
    // The timeline's next report, once the last one is old enough.
    let report = |app: &mut App| {
        std::thread::sleep(crate::client::REPORT_EVERY);
        app.reporting = None;
        let _ = app.report();
    };
    report(&mut app);
    assert!(app.client.state().reading, "the newest message is in view");
    // Behind another window, what comes stays unread.
    let _ = app.update(Message::Shell(Event::Focused(id, false)));
    assert!(!app.client.state().reading);
    // The timeline's own reports say the same while it's behind.
    report(&mut app);
    assert!(!app.client.state().reading);
    let _ = app.update(Message::Shell(Event::Focused(id, true)));
    assert!(app.client.state().reading, "in front again, it's read");
    // Reading earlier messages, coming to the front reads nothing.
    let _ = app.update(Message::Shell(Event::Focused(id, false)));
    app.timeline.at_end = false;
    let _ = app.update(Message::Shell(Event::Focused(id, true)));
    assert!(!app.client.state().reading);
}

#[test]
fn what_this_device_used_is_kept_for_the_next_start() {
    use backcord_core::{
        application::{Action, StickerUse},
        chat::Sticker,
    };
    let folder = tempfile::tempdir_in(super::local()).expect("test folder");
    let mut app = super::start(&folder, true);
    let wave = Sticker {
        id: "7".into(),
        name: "Wave".into(),
        format: 1,
        picture: "https://stickers.example/7.png".into(),
        usable: true,
    };
    app.client
        .app
        .remember_reaction_uses([("🦀".to_owned(), 4)].into());
    app.client
        .app
        .remember_sticker_favorites(vec![wave.clone()]);
    app.client.app.remember_sticker_uses(vec![StickerUse {
        sticker: wave.clone(),
        uses: 3,
    }]);
    // The preview's servers are nobody's; an account's last channels are kept.
    change(&mut app, |state| {
        state.preview = false;
        state.account = Some("@ann:example.org".into());
    });
    app.client.dispatch(Action::SelectRoom("games".into()));
    let _ = app.sync();
    let Navigation::Server(server) = app.client.state().navigation.clone() else {
        panic!("games is a server's channel");
    };
    crate::layout::flush(folder.path());
    let mut next = super::start(&folder, false);
    // Signing out forgets the last channels; the backend an account signing
    // in starts has them back.
    next.client.app.remember_channels(Default::default());
    next.client.started = true;
    let _ = next.sync();
    let core = &next.client.app;
    assert_eq!(core.reaction_uses().get("🦀"), Some(&4));
    assert_eq!(core.sticker_favorites(), std::slice::from_ref(&wave));
    assert_eq!(
        core.sticker_uses(),
        [StickerUse {
            sticker: wave,
            uses: 3
        }]
    );
    assert_eq!(
        core.last_channels().get(&server).map(String::as_str),
        Some("games"),
        "a click on the server opens where it was left"
    );
}

#[test]
fn a_zoom_step_that_changes_nothing_still_shows_the_level() {
    let (mut app, _folder) = preview();
    let zero = Key::Character("0".into());
    let _ = app.update(Message::Shell(Event::Zoom(
        zero,
        key::Physical::Code(key::Code::Digit0),
    )));
    assert!((app.shell.zoom - 1.0).abs() < 0.001);
    assert!(shows(&app, "100%"), "where the zoom stands");
}

#[test]
fn ctrl_and_the_wheel_zoom_on_the_sign_in_screen_too() {
    use iced::mouse;
    let folder = tempfile::tempdir_in(super::local()).expect("test folder");
    let mut app = super::start(&folder, false);
    interact(&mut app, |ui| {
        ui.point_at(iced::Point::new(600.0, 300.0));
        ui.simulate([
            iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(
                iced::keyboard::Modifiers::CTRL,
            )),
            iced::Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
            }),
        ]);
    });
    assert!((app.shell.zoom - 1.05).abs() < 0.001, "{}", app.shell.zoom);
}

#[test]
fn ctrl_k_waits_while_a_masked_link_asks_before_it_opens() {
    let (mut app, _folder) = preview();
    app.leaving = Some("https://example.org".into());
    let _ = app.update(Message::Switcher(crate::switcher::Event::Toggle));
    assert_eq!(app.client.state().switcher, None);
    app.leaving = None;
    let _ = app.update(Message::Switcher(crate::switcher::Event::Toggle));
    assert!(app.client.state().switcher.is_some());
}

#[test]
fn a_window_opened_again_goes_back_to_the_messages_it_was_closed_on() {
    let (mut app, _folder) = preview();
    super::long_history(&mut app, 80);
    super::scroll_up(&mut app, 900.0);
    let (item, into) = super::at_top(&app);
    // Closed, as to the tray: where it was read is kept.
    let id = app.shell.window.expect("the window");
    let _ = app.update(Message::Shell(Event::Closed(id)));
    assert_eq!(app.timeline.left_at, Some((item.clone(), into)));
    // The next window's list starts at its end and says where it is.
    app.shell.window = Some(window::Id::unique());
    super::scroll_up(&mut app, 1.0);
    assert_eq!(app.timeline.left_at, None);
    assert!(!app.timeline.at_end, "not read to the end");
    let (back, offset) = super::at_top(&app);
    assert_eq!(back, item);
    assert!(
        (offset - into).abs() < 0.5,
        "{offset} px into it, was {into} px"
    );
}

/// The inbox's Friend Alerts list Relationship Notifier's alerts, the
/// newest first, with what happened; Clear empties them.
#[test]
fn the_inbox_lists_friend_alerts_until_they_are_cleared() {
    use backcord_core::relationship_alerts::{RelationshipAlert, Removal};
    let (mut app, _folder) = preview();
    own_bar(&mut app);
    let alert = |removal, name: &str| RelationshipAlert {
        removal,
        id: name.to_lowercase(),
        name: name.into(),
        avatar: None,
        at: 1_700_000_000_000,
        offline: false,
    };
    app.client.app.state.relationship_alerts = vec![
        alert(Removal::Unfriended, "Annie"),
        alert(Removal::Server, "Co-op crew"),
    ];
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    assert!(shows(&app, "Friend Alerts"));
    assert!(!shows(&app, "Removed you as a friend."));
    let _ = app.update(Message::Bar(window_bar::Event::InboxTab(
        window_bar::Tab::FriendAlerts,
    )));
    assert!(shows(&app, "Annie"));
    assert!(shows(&app, "Removed you as a friend."));
    assert!(shows(
        &app,
        "You were removed from this server, or it was deleted."
    ));
    let _ = app.update(Message::Bar(window_bar::Event::InboxClearAlerts));
    assert!(app.client.state().relationship_alerts.is_empty());
    assert!(shows(
        &app,
        "When a friend removes you, a friend request ends, or you're removed from a group DM or a server, it shows up here."
    ));
}

/// The inbox's Bookmarks lists the bookmarked messages, the newest first,
/// one gone with Discord's word for it; Remove Bookmark takes one away.
#[test]
fn the_inbox_lists_bookmarks_until_they_are_removed() {
    use backcord_core::chat::{Bookmark, InboxMessage};
    let (mut app, _folder) = preview();
    own_bar(&mut app);
    let room = app.client.state().rooms[0].id.clone();
    app.client.app.state.bookmarks.list = vec![
        Bookmark {
            room: room.clone(),
            item: "d:7".into(),
            saved_at: 2,
            due_at: None,
            message: Some(InboxMessage {
                id: "7".into(),
                room: room.clone(),
                author: "Annie".into(),
                text: "Concert tickets go on sale Friday".into(),
                ..InboxMessage::default()
            }),
        },
        Bookmark {
            room,
            item: "d:5".into(),
            saved_at: 1,
            due_at: None,
            message: None,
        },
    ];
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    assert!(shows(&app, "Bookmarks"));
    let _ = app.update(Message::Bar(window_bar::Event::InboxTab(
        window_bar::Tab::Bookmarks,
    )));
    assert!(shows(&app, "Annie"));
    assert!(shows(&app, "A message you bookmarked could not be found."));
    let _ = app.update(Message::Bar(window_bar::Event::InboxUnbookmark(
        "d:5".into(),
    )));
    assert!(!shows(&app, "A message you bookmarked could not be found."));
    let _ = app.update(Message::Bar(window_bar::Event::InboxUnbookmark(
        "d:7".into(),
    )));
    assert!(app.client.state().bookmarks.list.is_empty());
    assert!(shows(
        &app,
        "Right-click any message and pick Bookmark Message. Find it here, for your eyes only."
    ));
}

/// A long list of bookmarks builds only the cards near the view, and loads
/// only their pictures; a card's height moves those after it.
#[test]
fn only_the_bookmarks_near_the_view_are_built() {
    use backcord_core::chat::{Bookmark, InboxMessage};
    let (mut app, _folder) = preview();
    own_bar(&mut app);
    let room = app.client.state().rooms[0].id.clone();
    let saved = |n: u32| Bookmark {
        room: room.clone(),
        item: format!("d:{n}"),
        saved_at: 1,
        due_at: None,
        message: Some(InboxMessage {
            id: n.to_string(),
            room: room.clone(),
            author: format!("Person {n}"),
            avatar: Some(format!("https://example.test/{n}.png")),
            text: "Concert tickets".into(),
            ..InboxMessage::default()
        }),
    };
    app.client.app.state.bookmarks.list = (0..200).map(saved).collect();
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    let _ = app.update(Message::Bar(window_bar::Event::InboxTab(
        window_bar::Tab::Bookmarks,
    )));
    assert!(shows(&app, "Person 0") && shows(&app, "Person 1"));
    assert!(!super::present(&app, "Person 100"));
    assert!(!super::present(&app, "Person 199"));
    let wanted = window_bar::inbox_pictures(&app);
    assert!(wanted.contains(&"https://example.test/0.png".to_owned()));
    assert!(wanted.len() < 40, "{}", wanted.len());
    // At its end, however far past it the list says it is.
    app.inbox.as_mut().expect("open").saved_offset = 1e6;
    assert!(super::present(&app, "Person 199"));
    assert!(!super::present(&app, "Person 0"));
    let wanted = window_bar::inbox_pictures(&app);
    assert!(wanted.contains(&"https://example.test/199.png".to_owned()));
    // The first drawn taller than the view: the fourth is far from it.
    app.inbox.as_mut().expect("open").saved_offset = 0.0;
    assert!(super::present(&app, "Person 3"));
    let tall = vec![(crate::app::key("d:0"), 5_000.0)];
    let _ = app.update(Message::Bar(window_bar::Event::InboxMeasured(tall)));
    assert!(super::present(&app, "Person 0"));
    assert!(!super::present(&app, "Person 3"));
}

/// The Unreads closed, or another tab in their place, ask about no more
/// chats; the Mentions are still waited for, whatever shows.
#[test]
fn leaving_the_unreads_stops_asking_about_their_chats() {
    use backcord_core::application::Action;
    let (mut app, _folder) = preview();
    own_bar(&mut app);
    let load = |mentions| Action::LoadInbox {
        mentions,
        everyone: true,
        roles: true,
        all_servers: true,
    };
    let tab = |tab| Message::Bar(window_bar::Event::InboxTab(tab));
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    app.client.dispatch(load(false));
    let _ = app.sync();
    assert!(app.client.state().inbox.loading, "waited for");
    let _ = app.update(tab(window_bar::Tab::Bookmarks));
    assert!(!app.client.state().inbox.loading);
    let _ = app.update(tab(window_bar::Tab::Unreads));
    app.client.dispatch(load(false));
    let _ = app.update(Message::Bar(window_bar::Event::CloseInbox));
    assert!(!app.client.state().inbox.loading);
    app.client.dispatch(load(true));
    let _ = app.sync();
    assert!(app.client.state().inbox.loading, "the Mentions");
}

/// The inbox's rows as they were made: every server's channels gone through
/// for each change, and all the rooms for each message.
fn rows_as_they_were(app: &App, tab: window_bar::Tab) -> Vec<window_bar::InboxRow> {
    use window_bar::{InboxRow, Tab};
    let state = app.client.state();
    let servers: std::collections::HashMap<&str, &backcord_core::chat::ChatServer> = state
        .servers
        .iter()
        .flat_map(|server| {
            let channels = server.channels.iter();
            channels.map(move |channel| (channel.as_str(), &**server))
        })
        .collect();
    let row = |id: &str, room: &backcord_core::chat::ChatRoom| {
        let server = servers.get(room.id.as_str());
        InboxRow {
            id: id.to_owned(),
            name: if room.direct {
                room.name.clone()
            } else {
                format!("#{}", room.name)
            },
            avatar_name: server.map_or(room.name.clone(), |server| server.name.clone()),
            place: server.map(|server| server.name.clone()).unwrap_or_default(),
            picture: if room.direct {
                room.avatar.clone()
            } else {
                server.and_then(|server| server.icon.clone())
            },
            mentions: room.mentions,
            direct: room.direct,
        }
    };
    let find = |id: &str| state.rooms.iter().find(|room| room.id == id);
    match tab {
        Tab::Bookmarks | Tab::Reminders => state
            .saved_messages(tab == Tab::Reminders)
            .into_iter()
            .map(|bookmark| match find(&bookmark.room) {
                Some(room) => row(&bookmark.item, room),
                None => InboxRow {
                    id: bookmark.item.clone(),
                    name: String::new(),
                    avatar_name: String::new(),
                    place: String::new(),
                    picture: None,
                    mentions: 0,
                    direct: false,
                },
            })
            .collect(),
        Tab::Mentions => {
            let mut seen = std::collections::HashSet::new();
            let messages = state.inbox.messages.iter();
            messages
                .filter(|message| seen.insert(message.room.as_str()))
                .filter_map(|message| Some(row(&message.room, find(&message.room)?)))
                .collect()
        }
        Tab::Unreads => state
            .rooms
            .iter()
            .filter(|room| !room.request && !room.unlisted)
            .filter(|room| room.mentions > 0 || (room.unread > 0 && !room.muted))
            .take(backcord_core::chat::INBOX_ROOMS)
            .map(|room| row(&room.id, room))
            .collect(),
        _ => Vec::new(),
    }
}

/// On an account of thousands of channels each tab lists the same rows as
/// when all of them were gone through, and as chats answer one by one the
/// messages of the others stay as they were laid out.
#[test]
fn the_inbox_lists_the_same_rows_without_going_through_every_channel() {
    use backcord_core::{
        application::AppState,
        chat::{Bookmark, InboxMessage},
    };
    use window_bar::Tab;
    let (mut app, _folder) = super::search_speed::crowded();
    own_bar(&mut app);
    let picked = ["discord:@me:7", "discord:g3:3-5", "discord:g299:299-66"].map(str::to_owned);
    let said = |id: usize, room: &str| InboxMessage {
        id: id.to_string(),
        room: room.into(),
        author: "Annie".into(),
        text: format!("message {id}"),
        ..InboxMessage::default()
    };
    let mark = |state: &mut AppState, mentions: bool| {
        for room in &mut state.rooms {
            let at = picked.iter().position(|id| *id == room.id);
            let room = Arc::make_mut(room);
            room.unread = u64::from(at.is_some());
            room.mentions = u64::from(at == Some(1));
        }
        state.inbox.mentions = mentions;
        state.inbox.loading = false;
        // Two in one of the rooms.
        let rooms = picked.iter().chain(&picked[..1]).enumerate();
        state.inbox.messages = rooms.map(|(id, room)| said(id, room)).collect();
        let elsewhere = "discord:gone:1".to_owned();
        let saved = picked.iter().chain([&elsewhere]).enumerate();
        state.bookmarks.list = saved
            .map(|(id, room)| Bookmark {
                room: room.clone(),
                item: format!("d:{id}"),
                saved_at: 1,
                due_at: None,
                message: Some(said(id, room)),
            })
            .collect();
    };
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    for (tab, count) in [
        (Tab::Unreads, 3),
        (Tab::Mentions, 3),
        (Tab::Bookmarks, 4),
        (Tab::Reminders, 0),
        (Tab::FriendAlerts, 0),
    ] {
        mark(&mut app.client.app.state, tab == Tab::Mentions);
        app.inbox.as_mut().expect("open").tab = tab;
        window_bar::inbox_sync(&mut app);
        let was = rows_as_they_were(&app, tab);
        let inbox = app.inbox.as_ref().expect("open");
        assert_eq!(inbox.rows, was, "{tab:?}");
        assert_eq!(inbox.rows.len(), count, "{tab:?}");
        assert_eq!(inbox.bodies.len(), inbox.messages.len(), "{tab:?}");
    }
    // Each message shown has its text, one edited its new one.
    mark(&mut app.client.app.state, false);
    app.inbox.as_mut().expect("open").tab = Tab::Unreads;
    window_bar::inbox_sync(&mut app);
    let messages = &mut app.client.app.state.inbox.messages;
    messages[1].text = "edited since".into();
    messages.remove(0);
    messages.push(said(9, &picked[2]));
    let now = messages.clone();
    window_bar::inbox_sync(&mut app);
    let inbox = app.inbox.as_ref().expect("open");
    assert_eq!(inbox.messages, now);
    let link = crate::theme::rgb(app.theme.mention);
    for message in &now {
        let anew = crate::markdown::parse(&message.text, &[], link, &message.id, |_| false);
        let laid = &inbox.bodies[&message.id];
        assert_eq!(*laid, anew, "{}", message.id);
    }
    assert_eq!(inbox.bodies.len(), now.len());
}

/// Bookmark Folders: a folder made in the inbox takes a bookmark, and shows
/// that one alone; deleted, its bookmark stays among all of them.
#[test]
fn the_inboxs_bookmarks_go_in_folders() {
    use crate::bookmark_shelf::{Event, choose};
    use backcord_core::chat::{Bookmark, InboxMessage};
    let (mut app, _folder) = preview();
    // After the start, which sets it as `layout.json` has it.
    backcord_core::extras::set_bookmark_folders(true);
    own_bar(&mut app);
    let room = app.client.state().rooms[0].id.clone();
    let saved = |id: &str, author: &str| Bookmark {
        room: room.clone(),
        item: format!("d:{id}"),
        saved_at: 1,
        due_at: None,
        message: Some(InboxMessage {
            id: id.into(),
            room: room.clone(),
            author: author.into(),
            text: "Concert tickets".into(),
            ..InboxMessage::default()
        }),
    };
    app.client.app.state.bookmarks.list = vec![saved("7", "Annie"), saved("5", "Zed")];
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    let _ = app.update(Message::Bar(window_bar::Event::InboxTab(
        window_bar::Tab::Bookmarks,
    )));
    let shelf = |event| Message::Bar(window_bar::Event::Shelf(event));
    let _ = app.update(shelf(Event::Naming(true)));
    let _ = app.update(shelf(Event::Name("Concerts".into())));
    let _ = app.update(shelf(Event::Make));
    assert!(shows(&app, "Concerts"));
    let _ = app.update(shelf(Event::Place("d:7".into())));
    let menu = app.win.menu.take().expect("the folders");
    assert!(menu.rows.iter().any(|row| row.label == "Concerts"));
    let _ = choose(&mut app, "d:7".into(), "in:Concerts");
    let _ = app.update(shelf(Event::Folder(Some("Concerts".into()))));
    assert!(shows(&app, "Annie"));
    assert!(!shows(&app, "Zed"));
    let _ = app.update(shelf(Event::Delete));
    assert!(shows(&app, "Annie") && shows(&app, "Zed"));
    assert!(app.client.state().bookmarks.shelf.folders.is_empty());
    backcord_core::extras::set_bookmark_folders(false);
}

/// The inbox's Reminders lists the reminders, the soonest due first, each
/// saying when it's due; Snooze Reminder offers Discord's times, Mark
/// Complete takes one away, and Custom... asks for a day and time.
#[test]
fn the_inbox_lists_reminders_to_snooze_or_complete() {
    use backcord_core::chat::{Bookmark, InboxMessage};
    let (mut app, _folder) = preview();
    own_bar(&mut app);
    let room = app.client.state().rooms[0].id.clone();
    let now = backcord_core::clock::now_ms();
    let saved = |item: &str, due_at: Option<u64>| Bookmark {
        room: room.clone(),
        item: item.into(),
        saved_at: 1,
        due_at,
        message: None,
    };
    app.client.app.state.bookmarks.list = vec![
        Bookmark {
            message: Some(InboxMessage {
                id: "7".into(),
                room: room.clone(),
                author: "Annie".into(),
                text: "Concert tickets go on sale Friday".into(),
                ..InboxMessage::default()
            }),
            ..saved("d:7", Some(now + 2 * 3_600_000 + 30_000))
        },
        saved("d:5", Some(now - 600_000)),
        saved("d:6", None),
    ];
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    let _ = app.update(Message::Bar(window_bar::Event::InboxTab(
        window_bar::Tab::Reminders,
    )));
    assert!(shows(&app, "Annie"));
    assert!(shows(&app, "Due in 2h 00m"));
    assert!(shows(&app, "Due 10m ago"));
    assert!(shows(
        &app,
        "A message you set a reminder for could not be found."
    ));
    assert!(!shows(&app, "A message you bookmarked could not be found."));

    // Snooze Reminder: Discord's times, tomorrow at 9:00 chosen.
    let _ = app.update(Message::Bar(window_bar::Event::InboxSnooze("d:5".into())));
    let labels: Vec<String> = app
        .win
        .menu
        .as_ref()
        .expect("the times")
        .rows
        .iter()
        .map(|row| row.label.to_string())
        .collect();
    assert_eq!(
        labels,
        [
            "in 30m",
            "in 1h",
            "in 4h",
            "Tomorrow at 9:00am",
            "Monday at 9:00am",
            "Custom..."
        ]
    );
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(3)));
    assert!(app.win.menu.is_none());
    let snoozed = app.client.state().reminder("d:5").and_then(|r| r.due_at);
    assert!(snoozed.is_some_and(|due| due > now), "{snoozed:?}");
    assert!(!shows(&app, "Due 10m ago"));

    // Mark Complete.
    let _ = app.update(Message::Bar(window_bar::Event::InboxComplete("d:7".into())));
    assert!(!shows(&app, "Annie"));
    assert!(app.client.state().reminder("d:7").is_none());

    // Custom...: a day and time, checked, then set.
    let _ = app.update(Message::Bar(window_bar::Event::InboxSnooze("d:5".into())));
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(5)));
    assert!(shows(&app, "Set Custom Reminder"));
    let custom = |event| Message::Dialog(crate::dialogs::Event::Reminder(event));
    let _ = app.update(custom(crate::reminders::Event::Date("2099-06-01".into())));
    let _ = app.update(custom(crate::reminders::Event::Time("25:00".into())));
    let _ = app.update(custom(crate::reminders::Event::Set));
    assert!(shows(
        &app,
        "Enter a date as YYYY-MM-DD and a time as HH:MM."
    ));
    let _ = app.update(custom(crate::reminders::Event::Time("09:30".into())));
    let _ = app.update(custom(crate::reminders::Event::Set));
    assert!(!shows(&app, "Set Custom Reminder"));
    let due = app.client.state().reminder("d:5").and_then(|r| r.due_at);
    assert!(
        due.is_some_and(|due| due > now + 365 * 86_400_000),
        "{due:?}"
    );
    // Escape closes it without a change.
    let _ = app.update(Message::Bar(window_bar::Event::InboxSnooze("d:5".into())));
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(5)));
    let _ = app.update(Message::Key(
        iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
        iced::keyboard::Modifiers::default(),
    ));
    assert!(!shows(&app, "Set Custom Reminder"));
    assert_eq!(
        app.client.state().reminder("d:5").and_then(|r| r.due_at),
        due
    );
}

/// The inbox's Mentions: Discord's filters ask for what they tick and stay
/// in `layout.json`, an empty list says what Discord's does, and marking
/// the top item read takes the newest mention off, here and on Discord.
#[test]
fn the_inbox_mentions_filter_and_mark_their_top_one_read() {
    use backcord_core::chat::{Command, DiscordCommand, InboxMessage};
    let (mut app, _folder) = preview();
    own_bar(&mut app);
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    assert!(shows(&app, "You're all caught up!"));
    let _ = app.update(Message::Bar(window_bar::Event::InboxTab(
        window_bar::Tab::Mentions,
    )));
    app.client.app.state.inbox.loading = false;
    let _ = app.update(Message::Nothing);
    assert!(shows(&app, "You made it through everything!"));
    assert!(shows(
        &app,
        "Whenever someone mentions you it will be saved here for 7 days."
    ));
    let _ = app.update(Message::Bar(window_bar::Event::InboxFilters));
    assert!(shows(&app, "Include @everyone mentions"));
    assert!(shows(&app, "Include @role mentions"));
    assert!(shows(&app, "Include all servers"));
    let _ = app.update(Message::Bar(window_bar::Event::InboxFilter(
        window_bar::MentionFilter::Everyone,
    )));
    let asked = app.client.sent.iter().rev().find_map(|sent| match sent {
        Command::Discord(DiscordCommand::Inbox {
            mentions: true,
            filter,
            ..
        }) => Some(filter.clone()),
        _ => None,
    });
    let asked = asked.expect("the mentions asked for again");
    assert!(!asked.everyone && asked.roles, "{asked:?}");
    assert!(!app.layout.mention_filters.everyone);
    let kept = crate::layout::Layout::read(app.client.root()).mention_filters;
    assert!(!kept.everyone && kept.roles && kept.all_servers);
    let _ = app.update(Message::Bar(window_bar::Event::InboxFilters));
    assert!(!shows(&app, "Include all servers"));

    let room = app.client.state().rooms[0].id.clone();
    // Message text is drawn as rich text; the authors tell them apart.
    let mention = |id: &str, author: &str| InboxMessage {
        id: id.into(),
        room: room.clone(),
        author: author.into(),
        text: "a mention".into(),
        ..InboxMessage::default()
    };
    app.client.app.state.inbox.messages = vec![mention("9", "Annie"), mention("8", "Bruno")];
    app.client.app.state.inbox.loading = false;
    window_bar::inbox_sync(&mut app);
    assert!(shows(&app, "Annie"));
    // A click goes to the message, not only to its conversation.
    let clicked: Vec<Message> = {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        ui.click("Annie").expect("the mention");
        ui.into_messages().collect()
    };
    assert!(clicked.iter().any(|message| matches!(
        message,
        Message::Bar(window_bar::Event::InboxJump(to, item)) if *to == room && item == "d:9"
    )));
    let _ = app.update(Message::Bar(window_bar::Event::InboxMarkTopRead));
    assert!(!shows(&app, "Annie"));
    assert!(shows(&app, "Bruno"));
    assert!(app.client.sent.iter().any(|sent| matches!(
        sent,
        Command::Discord(DiscordCommand::DeleteRecentMention { message }) if message == "9"
    )));
    // The X on one takes that one off.
    let _ = app.update(Message::Bar(window_bar::Event::InboxDismiss("8".into())));
    assert!(!shows(&app, "Bruno"));
}

/// A mention in a thread the sidebar doesn't list shows with the thread's
/// name, or "Thread" when Discord never told it, and marking the top one
/// read passes over one with no card, of a server left.
#[test]
fn the_inbox_shows_mentions_in_threads_the_sidebar_does_not_list() {
    use backcord_core::{
        backcord_discord::ready,
        chat::{Command, DiscordCommand, InboxMessage},
    };
    let (mut app, _folder) = super::server::discord_server(0, |server, _| {
        let known = ready::server(&serde_json::json!({
            "id": "10", "owner_id": "99", "properties": {"name": "Test"},
            "roles": [{"id": "10", "name": "@everyone", "position": 0, "permissions": "0"}],
            "channels": [{"id": "11", "type": 0, "name": "general", "position": 0}],
            "threads": [{"id": "45", "type": 11, "name": "Dark mode", "parent_id": "11",
                         "guild_id": "10", "last_message_id": "45", "message_count": 1,
                         "thread_metadata": {"archived": true, "locked": false}}],
        }))
        .expect("the thread");
        server.threads.extend(known.threads);
    });
    own_bar(&mut app);
    let thread = "discord:10:45";
    let rooms = &app.client.state().rooms;
    assert!(!rooms.iter().any(|room| room.id == thread));
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    let _ = app.update(Message::Bar(window_bar::Event::InboxTab(
        window_bar::Tab::Mentions,
    )));
    let mention = |id: &str, room: &str, author: &str| InboxMessage {
        id: id.into(),
        room: room.into(),
        author: author.into(),
        text: "a mention".into(),
        ..InboxMessage::default()
    };
    app.client.app.state.inbox.messages = vec![
        mention("9", "discord:77:1", "Carla"),
        mention("8", thread, "Annie"),
        mention("7", "discord:10:46", "Bruno"),
    ];
    app.client.app.state.inbox.loading = false;
    window_bar::inbox_sync(&mut app);
    assert!(shows(&app, "#Dark mode") && shows(&app, "Annie"));
    assert!(shows(&app, "Thread") && shows(&app, "Bruno"));
    assert!(!shows(&app, "Carla"));
    let _ = app.update(Message::Bar(window_bar::Event::InboxMarkTopRead));
    assert!(!shows(&app, "Annie"));
    assert!(shows(&app, "Bruno"));
    let read: Vec<&str> = app
        .client
        .sent
        .iter()
        .filter_map(|sent| match sent {
            Command::Discord(DiscordCommand::DeleteRecentMention { message }) => {
                Some(message.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(read, ["8"]);
}

/// The inbox's For You lists what Discord's notification center holds; a
/// click on a friend request reads it and opens the requests, and the X
/// takes one away.
#[test]
fn the_inbox_lists_for_you_and_goes_where_each_is_about() {
    use backcord_core::{application::DmScreen, chat::ForYou};
    let (mut app, _folder) = preview();
    own_bar(&mut app);
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    let _ = app.update(Message::Bar(window_bar::Event::InboxTab(
        window_bar::Tab::ForYou,
    )));
    assert!(shows(
        &app,
        "Friend requests, events and other news meant for you show up here."
    ));
    let item = |id: &str, kind: &str, body: &str| ForYou {
        id: id.into(),
        kind: kind.into(),
        body: body.into(),
        name: "Carol".into(),
        ..ForYou::default()
    };
    app.client.app.state.for_you.value = Some(vec![
        item("2", "friend_request_pending", "Carol sent you a request."),
        item("1", "system_demo", "Welcome to For You."),
    ]);
    assert!(shows(&app, "Carol sent you a request."));
    let _ = app.update(Message::Bar(window_bar::Event::InboxForYouRemove(
        "1".into(),
    )));
    assert!(!shows(&app, "Welcome to For You."));
    let _ = app.update(Message::Bar(window_bar::Event::InboxForYou("2".into())));
    assert!(app.inbox.is_none());
    assert_eq!(crate::friends::dm_screen(&app), Some(DmScreen::Requests));
    let items = app.client.state().for_you.value.as_ref();
    assert!(items.is_some_and(|items| items[0].read));
}

/// The inbox's Mark all as read asks Discord's question first: Escape
/// takes the question away and leaves the inbox; Mark As Read marks.
#[test]
fn the_inbox_asks_before_marking_everything_read() {
    let (mut app, _folder) = preview();
    own_bar(&mut app);
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    let _ = app.update(Message::Bar(window_bar::Event::AskMarkAllRead));
    assert!(shows(&app, "Mark all as read?"));
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        iced::keyboard::Modifiers::default(),
    ));
    assert!(!shows(&app, "Mark all as read?"));
    assert!(app.inbox.is_some(), "the inbox stays");
    let _ = app.update(Message::Bar(window_bar::Event::AskMarkAllRead));
    let _ = app.update(Message::Bar(window_bar::Event::AnswerMarkAllRead(true)));
    assert!(!shows(&app, "Mark all as read?"));
    assert!(
        app.client
            .state()
            .rooms
            .iter()
            .all(|room| room.direct || room.unread == 0 || room.muted),
        "marked read"
    );
}

/// Channel tabs open from a channel's menu across the own title bar, follow
/// where one goes, and close back to the place's name; Recently Closed
/// opens one again, and `layout.json` keeps them.
#[test]
fn channel_tabs_open_follow_and_close_in_the_title_bar() {
    use crate::tabs::Event as Tabs;
    let (mut app, folder) = preview();
    own_bar(&mut app);
    let texts: Vec<(String, String)> = app
        .client
        .state()
        .rooms
        .iter()
        .filter(|room| room.has_text() && !room.direct)
        .map(|room| (room.id.clone(), room.name.clone()))
        .take(3)
        .collect();
    let [
        (first, first_name),
        (second, second_name),
        (third, third_name),
    ] = &texts[..]
    else {
        panic!("three channels in the preview");
    };
    let _ = app.update(Message::Bar(window_bar::Event::Tabs(Tabs::OpenNew(
        first.clone(),
    ))));
    let _ = app.update(Message::Bar(window_bar::Event::Tabs(Tabs::OpenNew(
        second.clone(),
    ))));
    assert_eq!(
        app.client.state().selected.as_deref(),
        Some(second.as_str())
    );
    let tabs = &app.layout.channel_tabs;
    assert!(tabs.shown());
    assert!(shows(&app, first_name) && shows(&app, second_name));
    // Escape closes Recently Closed.
    let _ = app.update(Message::Bar(window_bar::Event::Tabs(Tabs::Popout)));
    assert!(app.tabs_popout);
    let _ = app.escape();
    assert!(!app.tabs_popout);
    // Going somewhere puts it in the tab in front.
    app.client
        .dispatch(backcord_core::application::Action::SwitchTo(third.clone()));
    let _ = app.sync();
    assert!(shows(&app, third_name));
    assert!(
        app.layout
            .channel_tabs
            .open
            .iter()
            .all(|tab| tab.room != *second)
    );
    // Ctrl+W closes it; the tab before comes to the front. Recently Closed,
    // open over them, goes with the last of them.
    let _ = app.update(Message::Bar(window_bar::Event::Tabs(Tabs::Popout)));
    let _ = app.update(Message::Bar(window_bar::Event::Tabs(Tabs::CloseActive)));
    assert!(!app.layout.channel_tabs.shown(), "one tab is none");
    assert!(!app.tabs_popout, "not to come back with the next tabs");
    assert_eq!(app.layout.channel_tabs.closed.first(), Some(third));
    let _ = app.update(Message::Bar(window_bar::Event::Tabs(Tabs::Popout)));
    assert!(!app.tabs_popout || !app.layout.channel_tabs.shown());
    let _ = app.update(Message::Bar(window_bar::Event::Tabs(Tabs::Reopen(0))));
    assert!(app.layout.channel_tabs.shown());
    assert_eq!(app.client.state().selected.as_deref(), Some(third.as_str()));
    let layout = {
        crate::layout::flush(folder.path());
        serde_json::from_slice::<serde_json::Value>(
            &std::fs::read(folder.path().join("layout.json")).expect("the layout"),
        )
        .expect("JSON")
    };
    assert_eq!(
        layout["channel_tabs"]["open"].as_array().map(Vec::len),
        Some(2)
    );
}

/// A tab dragged over another takes its place, the one in front staying so;
/// pinned tabs keep before the others; `layout.json` has the order.
#[test]
fn channel_tabs_go_in_the_order_they_are_dragged_to() {
    use crate::tabs::Event as Tabs;
    use iced_test::selector::Candidate;
    let (mut app, folder) = preview();
    own_bar(&mut app);
    let texts: Vec<(String, String)> = app
        .client
        .state()
        .rooms
        .iter()
        .filter(|room| room.has_text() && !room.direct)
        .map(|room| (room.id.clone(), room.name.clone()))
        .take(3)
        .collect();
    let tabs = |event| Message::Bar(window_bar::Event::Tabs(event));
    app.client
        .dispatch(backcord_core::application::Action::SwitchTo(
            texts[0].0.clone(),
        ));
    let _ = app.sync();
    for (room, _) in &texts[1..] {
        let _ = app.update(tabs(Tabs::OpenNew(room.clone())));
    }
    let order = |app: &App| -> Vec<String> {
        let open = &app.layout.channel_tabs.open;
        open.iter().map(|tab| tab.room.clone()).collect()
    };
    let ids: Vec<String> = texts.iter().map(|(room, _)| room.clone()).collect();
    assert_eq!(order(&app), ids);
    // The first dragged past the last, in the bar.
    interact(&mut app, |ui| {
        let mut place = |name: &str| {
            ui.find(|candidate: Candidate<'_>| match &candidate {
                Candidate::Text { content, .. } if *content == name => candidate
                    .visible_bounds()
                    .filter(|bounds| bounds.y < window_bar::HEIGHT)
                    .map(|bounds| bounds.center()),
                _ => None,
            })
            .expect("a tab")
        };
        let (from, to) = (place(&texts[0].1), place(&texts[2].1));
        let position = Point::new(to.x + 20.0, to.y);
        ui.point_at(from);
        ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
            iced::mouse::Button::Left,
        ))]);
        ui.point_at(position);
        ui.simulate([
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
        ]);
    });
    let dragged = [ids[1].clone(), ids[2].clone(), ids[0].clone()];
    assert_eq!(order(&app), dragged);
    let front = |app: &App| app.layout.channel_tabs.active_room().map(str::to_owned);
    assert_eq!(front(&app), Some(ids[2].clone()), "still in front");
    crate::layout::flush(folder.path());
    let kept: serde_json::Value = serde_json::from_slice(
        &std::fs::read(folder.path().join("layout.json")).expect("the layout"),
    )
    .expect("JSON");
    assert_eq!(kept["channel_tabs"]["open"][2]["room"], ids[0].as_str());
    // One pinned stays first, whatever is dragged where.
    let _ = app.update(tabs(Tabs::TogglePin(2)));
    let pinned = [ids[0].clone(), ids[1].clone(), ids[2].clone()];
    assert_eq!(order(&app), pinned);
    let _ = app.update(tabs(Tabs::Move(2, 0)));
    assert_eq!(
        order(&app),
        [ids[0].clone(), ids[2].clone(), ids[1].clone()]
    );
    let _ = app.update(tabs(Tabs::Move(0, 2)));
    assert_eq!(order(&app)[0], ids[0]);
    assert_eq!(front(&app), Some(ids[2].clone()));
}

/// Stream Proof's button is on the own title bar, before the Inbox, unless
/// Extra Features put it elsewhere; under the desktop's title bar it's on
/// the header.
#[test]
fn stream_proofs_button_sits_on_the_title_bar_by_the_inbox() {
    use crate::stream_proof::{CHAT_BAR, HEADER_BAR, TITLE_BAR, location};
    let (mut app, _folder) = preview();
    own_bar(&mut app);
    let bar_presses = |app: &App| -> Vec<Message> {
        let frame = app.shell.frame;
        let mut ui = iced_test::Simulator::with_size(Default::default(), frame, app.view());
        let mut x = frame.width - 400.0;
        while x < frame.width - 110.0 {
            ui.point_at(Point::new(x, window_bar::HEIGHT / 2.0));
            let _ = ui.simulate(click());
            x += 4.0;
        }
        ui.into_messages().collect()
    };
    let toggles = |messages: &[Message]| {
        messages
            .iter()
            .any(|message| matches!(message, Message::Bar(window_bar::Event::StreamProof)))
    };
    let pressed = bar_presses(&app);
    assert!(toggles(&pressed), "on the bar by default");
    assert!(
        pressed
            .iter()
            .any(|message| matches!(message, Message::Bar(window_bar::Event::Inbox))),
        "beside the Inbox"
    );
    assert!(!app.stream_proof.active);
    let _ = app.update(Message::Bar(window_bar::Event::StreamProof));
    assert!(app.stream_proof.active, "a press turns it on");
    let _ = app.update(Message::Bar(window_bar::Event::StreamProof));
    assert!(!app.stream_proof.active, "and off");
    let prefs = &mut app.layout.prefs;
    assert_eq!(location(prefs, true), Some(TITLE_BAR));
    assert_eq!(
        location(prefs, false),
        Some(HEADER_BAR),
        "no bar of its own"
    );
    prefs.stream_proof_location = Some(CHAT_BAR);
    assert_eq!(location(prefs, true), Some(CHAT_BAR));
    assert!(!toggles(&bar_presses(&app)), "gone from the bar");
    app.layout.prefs.stream_proof = Some(false);
    assert_eq!(location(&app.layout.prefs, true), None);
}

/// Toggle Stream Proof's keybind turns it on and off, in a call or not, as
/// Discord's Toggle Streamer Mode.
#[test]
fn stream_proofs_keybind_turns_it_on_and_off() {
    let (mut app, _folder) = preview();
    let toggle = |app: &mut App| {
        let count = app.keybinds.count;
        let _ = app.update(Message::Keybinds(
            count,
            crate::keybinds::Told::Toggled(backcord_core::keybinds::Action::ToggleStreamProof),
        ));
    };
    assert!(!app.stream_proof.active);
    toggle(&mut app);
    assert!(app.stream_proof.active, "on, out of a call");
    toggle(&mut app);
    assert!(!app.stream_proof.active, "and off");
}

/// A notifier that keeps the titles it showed and the conversations it was
/// told were read.
#[derive(Default)]
struct Noted {
    shown: Arc<Mutex<Vec<String>>>,
    read: Arc<Mutex<Vec<String>>>,
}

/// What [`Noted`] was told of all notifications, in place of a conversation.
const CLEARED: &str = "everything";

impl crate::desktop::Notifier for Noted {
    fn show(&self, alert: backcord_core::chat::Alert, _text: bool, _long: bool) {
        self.shown.lock().expect("shown").push(alert.title);
    }

    fn read(&self, room: &str) {
        self.read.lock().expect("read").push(room.to_owned());
    }

    fn rung(&self, room: &str) {
        self.read.lock().expect("read").push(format!("call {room}"));
    }

    fn clear(&self) {
        self.read.lock().expect("read").push(CLEARED.to_owned());
    }
}

#[test]
fn the_taskbars_menu_names_the_latest_dms_and_none_while_they_hide() {
    use crate::jump_list::places;
    let (app, _folder) = preview();
    let state = app.client.state();
    let latest = places(state, &[], true);
    assert!(latest.contains(&"riley"));
    assert!(places(state, &[], false).is_empty(), "with none opened too");
    let visited = ["games".to_owned()];
    let after = places(state, &visited, true);
    assert_eq!(after[0], "games");
    assert_ne!(after, latest, "so the menu is written again");
    // One gone since leaves its row to another.
    let gone = ["left".to_owned(), "games".to_owned()];
    assert_eq!(places(state, &gone, true), after);
}

#[test]
fn automatic_lets_go_of_the_zoom_chosen_by_hand() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Shell(Event::ZoomStep(
        backcord_core::zoom::Step::Out,
    )));
    assert!(app.layout.zoom.is_some());
    let _ = app.update(Message::Shell(Event::ZoomAutomatic));
    assert_eq!(app.layout.zoom, None);
    assert_eq!(app.shell.zoom, crate::access::system_zoom());
}

#[test]
fn the_test_notification_shows_with_notifications_off_and_says_how_it_went() {
    use crate::settings::NoticeTest;
    let (mut app, _folder) = preview();
    let _ = app.open_settings(Section::Notifications);
    let went = |app: &App| app.win.settings.get().and_then(|open| open.notice_test);
    app.shell.notifier = None;
    let _ = app.update(Message::Shell(Event::TestNotification));
    assert_eq!(went(&app), Some(NoticeTest::Missing));
    let (shown, _read) = noted(&mut app);
    app.layout.prefs.notifications = Some(false);
    let _ = app.update(Message::Shell(Event::TestNotification));
    assert_eq!(went(&app), Some(NoticeTest::Sent));
    assert_eq!(*shown.lock().expect("shown"), ["BACKCORD"]);
}

/// What a [`Noted`] keeps, shared with the test.
type Notes = Arc<Mutex<Vec<String>>>;

fn noted(app: &mut App) -> (Notes, Notes) {
    let noted = Noted::default();
    let kept = (Arc::clone(&noted.shown), Arc::clone(&noted.read));
    app.shell.notifier = Some(Box::new(noted));
    kept
}

/// A message alert for `room`, as the core raises one.
fn message_alert(room: &str) -> backcord_core::chat::Alert {
    backcord_core::chat::Alert {
        room: room.into(),
        title: "Riley".into(),
        body: "Are you coming tonight?".into(),
        picture: None,
        call: false,
        mention: false,
        relationship: false,
        friend: None,
        event: false,
        notice: None,
        english_body: false,
    }
}

#[test]
fn a_conversations_notification_goes_once_it_is_read() {
    let (mut app, _folder) = preview();
    let (shown, read) = noted(&mut app);
    app.shell.focused = false;
    change(&mut app, |state| {
        for room in state.rooms.iter_mut().map(Arc::make_mut) {
            room.unread = 0;
            room.mentions = 0;
        }
    });
    let _ = app.alert(message_alert("riley"));
    assert_eq!(*shown.lock().expect("shown"), ["Riley"]);
    let _ = app.sync();
    assert!(
        read.lock().expect("read").is_empty(),
        "not before it was seen unread"
    );
    unread(&mut app, "riley", 0);
    assert!(read.lock().expect("read").is_empty());
    change(&mut app, |state| {
        for room in state.rooms.iter_mut().map(Arc::make_mut) {
            room.unread = 0;
            room.mentions = 0;
        }
    });
    assert_eq!(*read.lock().expect("read"), ["riley"]);
    assert!(app.shell.notified.is_empty());
}

/// A ringing call's notification stays while it rings, and goes as it's
/// answered elsewhere or given up.
#[test]
fn a_calls_notification_goes_once_it_stops_ringing() {
    let (mut app, _folder) = preview();
    let (shown, read) = noted(&mut app);
    app.shell.focused = false;
    let ring = |app: &mut App, rings: bool| {
        change(app, |state| {
            for room in state.rooms.iter_mut().filter(|room| room.id == "riley") {
                Arc::make_mut(room).incoming = rings;
            }
            state.list_changes += 1;
        });
    };
    ring(&mut app, true);
    let _ = app.alert(backcord_core::chat::Alert {
        call: true,
        ..message_alert("riley")
    });
    assert_eq!(*shown.lock().expect("shown"), ["Riley"]);
    let _ = app.sync();
    assert!(read.lock().expect("read").is_empty(), "it rings");
    ring(&mut app, false);
    assert_eq!(*read.lock().expect("read"), ["call riley"]);
    assert!(app.shell.rung.is_empty());
}

/// An invitation to speak on a stage: a desktop notification behind, a card
/// in front of another channel, nothing in front of the stage; a click shows
/// the stage; and it goes once answered, or once the stage is in front.
/// Focus Mode holds it back, and App Lock tells nothing of it.
#[test]
fn an_invitation_to_speak_notifies_until_its_answered() {
    let (mut app, _folder) =
        super::calls::on_stage(&[("1", "Alice", true, false), ("2", "Bob", false, false)]);
    let (shown, read) = noted(&mut app);
    let room = "discord:10:14";
    let invitation = format!("{}{room}", crate::desktop::INVITED);
    let invited = |app: &mut App, at: Option<u64>| {
        let mut voice = app.client.state().voice.clone();
        let me = &mut voice.participants[0];
        (me.audience, me.requested_to_speak) = (at.is_none(), at);
        app.client.apply(backcord_core::chat::Event::Voice(voice));
        let _ = app.shell_sync();
    };
    let count = |notes: &Notes| notes.lock().expect("notes").len();
    app.shell.window = Some(window::Id::unique());
    app.shell.focused = false;
    invited(&mut app, Some(5));
    assert_eq!(*shown.lock().expect("shown"), ["You're invited to speak."]);
    invited(&mut app, Some(5));
    assert_eq!((count(&shown), count(&read)), (1, 0), "once, and it stays");
    invited(&mut app, None);
    assert_eq!(*read.lock().expect("read"), [invitation.as_str()]);

    // Clicked with another channel open.
    let elsewhere = || backcord_core::application::Action::Open("discord:10:11".into());
    app.client.dispatch(elsewhere());
    invited(&mut app, Some(7));
    assert_eq!((count(&shown), count(&read)), (2, 1));
    heard(&mut app, Heard::Opened(invitation.clone()));
    assert_eq!(app.client.state().selected.as_deref(), Some(room));
    assert!(!app.client.state().voice_chat, "the stage, not its chat");
    app.shell.focused = true;
    let _ = app.shell_sync();
    assert_eq!(count(&read), 2, "the stage is in front");

    // In front: nothing over the stage, a card over another channel.
    invited(&mut app, None);
    invited(&mut app, Some(9));
    assert!(app.shell.notices.rooms().is_empty());
    invited(&mut app, None);
    app.client.dispatch(elsewhere());
    invited(&mut app, Some(11));
    assert_eq!(app.shell.notices.rooms(), [invitation.as_str()]);
    invited(&mut app, None);
    assert!(app.shell.notices.rooms().is_empty(), "taken back");
    assert_eq!(count(&shown), 2, "no desktop notification in front");

    app.shell.focused = false;
    app.layout.prefs.focus_mode = true;
    invited(&mut app, Some(13));
    assert_eq!(count(&shown), 2, "Focus Mode");
    app.layout.prefs.focus_mode = false;
    invited(&mut app, None);
    app.lock.locked = true;
    invited(&mut app, Some(15));
    assert_eq!(
        shown.lock().expect("shown").last().map(String::as_str),
        Some("BACKCORD"),
        "App Lock"
    );
    assert!(app.shell.invited.is_none());
    // Unlocked, one that still stands is told, and goes once answered.
    let _ = crate::app_lock::open(&mut app);
    assert_eq!(
        shown.lock().expect("shown").last().map(String::as_str),
        Some("You're invited to speak.")
    );
    assert_eq!(app.shell.invited.as_deref(), Some(room));
    invited(&mut app, None);
    assert!(app.shell.invited.is_none());
    let told = count(&shown);
    app.lock.locked = true;
    let _ = crate::app_lock::open(&mut app);
    assert_eq!(count(&shown), told, "none stands");
}

#[test]
fn a_window_closed_while_minimized_comes_back_as_it_was() {
    use iced::Size;
    for maximized in [false, true] {
        let (mut app, _folder) = preview();
        with_tray(&mut app, true);
        let sized = |app: &mut App, size, maximized| {
            let _ = app.update(Message::Shell(Event::Resized(size)));
            let sized = app.shell.sized;
            let _ = app.update(Message::Bar(window_bar::Event::State(
                maximized, false, sized,
            )));
        };
        sized(&mut app, Size::new(1300.0, 900.0), false);
        if maximized {
            sized(&mut app, Size::new(1920.0, 1080.0), true);
        }
        sized(&mut app, Size::ZERO, false);
        let _ = app.drop_window();
        assert_eq!(app.shell.size, Some(Size::new(1300.0, 900.0)));
        assert_eq!(app.shell.maximized, maximized);
    }
}

/// App Lock takes every notification away, a call's and a friend request's
/// with their names too, and the cards in the window.
#[test]
fn app_lock_takes_every_notification_away() {
    let (mut app, _folder) = preview();
    let (_shown, read) = noted(&mut app);
    app.shell.window = Some(window::Id::unique());
    app.shell.focused = true;
    change(&mut app, |state| state.selected = Some("games".into()));
    app.client.notify(message_alert("riley"));
    let _ = app.shell_sync();
    assert_eq!(app.shell.notices.rooms(), ["riley"]);
    app.layout.prefs.app_lock = Some(true);
    app.layout.prefs.app_lock_password_hash = backcord_core::security::lock_hash("open sesame");
    let _ = app.update(Message::AppLock(crate::app_lock::Event::LockNow));
    assert!(app.lock.locked);
    assert!(app.shell.notices.rooms().is_empty());
    assert!(read.lock().expect("read").contains(&CLEARED.to_owned()));
}

/// The account left takes its notifications with it: their buttons would
/// answer as the next one.
#[test]
fn an_account_left_takes_its_notifications_with_it() {
    let (mut app, _folder) = preview();
    let (_shown, read) = noted(&mut app);
    app.shell.window = Some(window::Id::unique());
    app.shell.focused = true;
    change(&mut app, |state| state.selected = Some("games".into()));
    app.client.notify(message_alert("riley"));
    let _ = app.shell_sync();
    assert_eq!(app.shell.notices.rooms(), ["riley"]);
    let generation = app.backend_generation;
    app.take_in(
        generation,
        vec![backcord_core::chat::Event::AccountSwitched {
            restart: false,
            failed: None,
        }],
    );
    assert!(app.shell.notices.rooms().is_empty());
    assert!(read.lock().expect("read").contains(&CLEARED.to_owned()));
}

#[test]
fn a_message_that_failed_to_send_notifies_unless_its_conversation_is_in_front() {
    let (mut app, _folder) = preview();
    let (shown, _read) = noted(&mut app);
    app.shell.focused = true;
    let unsent = |room: &str| backcord_core::chat::Alert {
        title: "Your message failed to send!".into(),
        notice: Some(backcord_core::chat::OwnNotice::Unsent),
        ..message_alert(room)
    };
    let front = app.client.state().selected.clone().unwrap_or_default();
    let _ = app.alert(unsent(&front));
    assert!(shown.lock().expect("shown").is_empty());
    let elsewhere = if front == "riley" { "games" } else { "riley" };
    let _ = app.alert(unsent(elsewhere));
    assert_eq!(
        *shown.lock().expect("shown"),
        ["Your message failed to send!"]
    );
}

/// A reminder due for a message of the conversation in front tells all the
/// same: nothing in the conversation says it's due.
#[test]
fn a_reminder_tells_in_front_of_its_own_conversation() {
    let (mut app, _folder) = preview();
    app.shell.window = Some(window::Id::unique());
    app.shell.focused = true;
    change(&mut app, |state| state.selected = Some("games".into()));
    let _ = app.alert(backcord_core::chat::Alert {
        title: "Reminder Due".into(),
        notice: Some(backcord_core::chat::OwnNotice::Reminder),
        ..message_alert("games")
    });
    assert_eq!(app.shell.notices.rooms(), ["games"]);
    let _ = app.sync();
    assert_eq!(app.shell.notices.rooms(), ["games"], "it isn't a message");
}

/// No DM While Streaming holds a DM back under App Lock too, which hides
/// whose message it is; a server's still tells that something came.
#[test]
fn a_dm_waits_while_streaming_under_app_lock_too() {
    use backcord_core::{application::Action, voice::Command};
    let (mut app, _folder) = preview();
    let (shown, _read) = noted(&mut app);
    app.client
        .dispatch(Action::Voice(Command::Join("lounge".into())));
    app.layout.prefs.no_dm_while_streaming = Some(true);
    // Stream Proof would hold everything back.
    app.layout.prefs.stream_proof_quiet = Some(false);
    change(&mut app, |state| {
        for person in &mut state.voice.participants {
            person.streaming |= person.local;
        }
    });
    app.shell.focused = false;
    for locked in [false, true] {
        app.lock.locked = locked;
        app.client.notify(message_alert("riley"));
        let _ = app.shell_sync();
        assert!(shown.lock().expect("shown").is_empty(), "locked: {locked}");
    }
    app.client.notify(message_alert("games"));
    let _ = app.shell_sync();
    assert_eq!(*shown.lock().expect("shown"), ["BACKCORD"]);
}

/// In front on another conversation, a message that notifies shows as a
/// card in the corner, and clicking it opens its conversation; not for
/// the conversation in front, nor in Focus Mode.
#[test]
fn an_in_app_notification_shows_for_another_conversation_and_opens_it() {
    let (mut app, _folder) = preview();
    app.shell.window = Some(window::Id::unique());
    app.shell.focused = true;
    change(&mut app, |state| state.selected = Some("games".into()));
    app.client.notify(message_alert("games"));
    let _ = app.shell_sync();
    assert!(app.shell.notices.rooms().is_empty(), "it's being read");
    app.client.notify(message_alert("riley"));
    let _ = app.shell_sync();
    assert_eq!(app.shell.notices.rooms(), ["riley"]);
    assert!(shows(&app, "Are you coming tonight?"));
    let _ = app.update(Message::Shell(Event::Notice(crate::notices::Event::Open(
        1,
    ))));
    assert!(app.shell.notices.rooms().is_empty());
    assert_eq!(app.client.state().selected.as_deref(), Some("riley"));
    app.layout.prefs.focus_mode = true;
    app.client.notify(message_alert("games"));
    let _ = app.shell_sync();
    assert!(
        app.shell.notices.rooms().is_empty(),
        "Focus Mode holds it back"
    );
    // So does Stream Proof, unless told not to.
    app.layout.prefs.focus_mode = false;
    app.stream_proof.active = true;
    app.client.notify(message_alert("games"));
    let _ = app.shell_sync();
    assert!(
        app.shell.notices.rooms().is_empty(),
        "Stream Proof holds it back"
    );
    app.layout.prefs.stream_proof_quiet = Some(false);
    app.client.notify(message_alert("games"));
    let _ = app.shell_sync();
    assert_eq!(app.shell.notices.rooms(), ["games"]);
}

/// Under Settings nobody reads the open conversation: its messages show as
/// cards and stay unread until Settings close.
#[test]
fn the_open_conversation_under_settings_is_not_read() {
    let (mut app, _folder) = preview();
    app.shell.window = Some(window::Id::unique());
    app.shell.focused = true;
    change(&mut app, |state| state.selected = Some("games".into()));
    app.timeline.at_end = true;
    assert!(app.reads());
    app.client
        .dispatch(backcord_core::application::Action::Reading(true));
    let _ = app.open_settings(Section::Notifications);
    assert!(!app.reads());
    assert!(!app.client.state().reading, "the core heard");
    app.client.notify(message_alert("games"));
    let _ = app.shell_sync();
    assert_eq!(app.shell.notices.rooms(), ["games"]);
    app.timeline.at_end = true;
    let _ = app.close_settings();
    assert!(app.client.state().reading, "read again");
    assert!(app.shell.notices.rooms().is_empty(), "its card goes");
}

/// The taskbar flashes for a message behind other windows, but not while
/// Focus Mode, Stream Proof or Quiet Hours hold notifications back.
#[test]
fn the_taskbar_does_not_flash_while_notifications_are_held_back() {
    use crate::shell::flashes;
    assert!(flashes(false, false, false, true));
    assert!(!flashes(false, false, true, true), "held back");
    assert!(!flashes(true, false, false, true), "in front");
    assert!(!flashes(false, true, false, true), "a call rings");
    assert!(!flashes(false, false, false, false), "turned off");
}

/// Stream Proof's Hide Personal Information: dots for what Hide Personal
/// Info covers, while it's on and unless turned off.
#[test]
fn stream_proof_covers_personal_information() {
    let (mut app, _folder) = preview();
    assert!(!crate::hide_personal::covered(app.ctx()));
    app.stream_proof.active = true;
    assert!(crate::hide_personal::covered(app.ctx()));
    assert!(crate::hide_personal::streaming(app.ctx()));
    app.layout.prefs.stream_proof_private = Some(false);
    assert!(!crate::hide_personal::covered(app.ctx()));
}

/// Alone in a call for as long as Voice's "Leave when alone" says,
/// BACKCORD leaves it and says why; anyone joining starts the count again.
#[test]
fn a_call_left_alone_is_left_after_the_time_chosen() {
    let (mut app, _folder) = preview();
    app.shell.window = Some(window::Id::unique());
    app.layout.prefs.leave_alone_after = 5;
    change(&mut app, |state| {
        state.voice.phase = backcord_core::voice::Phase::Connected;
        state.voice.participants.clear();
    });
    let count = app.shell.alone.expect("alone");
    let _ = app.update(Message::Shell(Event::AloneWarning(count)));
    assert!(shows(
        &app,
        "BACKCORD leaves it in a minute unless someone joins."
    ));
    let _ = app.update(Message::Shell(Event::AloneLeave(count)));
    assert!(shows(
        &app,
        "It appears you've been by yourself in this call for more than 5 minutes."
    ));
    assert_eq!(app.shell.alone, None);
    // Off, nothing counts.
    app.layout.prefs.leave_alone_after = 0;
    change(&mut app, |state| {
        state.voice.phase = backcord_core::voice::Phase::Connected;
    });
    assert_eq!(app.shell.alone, None);
}

/// Game Mode slows moving pictures while a game plays and BACKCORD isn't in
/// front, and never holds them still: this account's own shown activity
/// turned it on, and froze every avatar behind another window.
#[test]
fn game_mode_slows_animations_while_a_game_plays_behind() {
    let (mut app, _folder) = preview();
    app.layout.prefs.animate = crate::layout::Animate::Always;
    app.shell.focused = false;
    assert!(crate::pictures::plays(&app));
    change(&mut app, |state| {
        state.discord_playing = Some(backcord_core::chat::Playing {
            name: "Factorio".into(),
            started_ms: None,
        });
    });
    assert!(crate::pictures::game_mode(&app));
    assert!(crate::pictures::plays(&app));
    app.shell.focused = true;
    assert!(!crate::pictures::game_mode(&app), "in front, it lifts");
    app.shell.focused = false;
    app.layout.prefs.game_mode = Some(false);
    assert!(!crate::pictures::game_mode(&app));
    backcord_iced_kit::widgets::set_game_mode(false);
}

/// A network that keeps BACKCORD from Discord is told of over the
/// conversation, with Reconnect; Discord out of reach otherwise isn't.
#[test]
fn a_network_without_the_internet_is_told_of_until_its_back() {
    use backcord_core::discord::{OFFLINE, SIGN_IN};
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    let say = |app: &mut App, online: bool, words: &str| {
        change(app, |state| {
            state.preview = false;
            state.online = online;
            state.account_status = Some(words.to_owned());
        });
    };
    say(&mut app, false, "Can't reach Discord. Reconnecting...");
    assert_eq!(crate::banners::offline(app.client.state()), None);
    say(&mut app, false, OFFLINE);
    assert_eq!(crate::banners::offline(app.client.state()), Some(OFFLINE));
    assert!(shows(&app, OFFLINE));
    assert!(shows(&app, "Reconnect"));
    assert!(!shows(&app, "Open sign-in page"));
    say(&mut app, false, SIGN_IN);
    assert!(shows(&app, "Open sign-in page"));
    say(&mut app, true, "Online");
    assert_eq!(crate::banners::offline(app.client.state()), None);
}

/// An update that's ready during a call waits for its end, and says so once.
#[test]
fn an_update_ready_during_a_call_waits_for_its_end() {
    use backcord_core::{application::Action, voice};
    let (mut app, _folder) = preview();
    assert!(!crate::updates::waits_for_call(&mut app), "no call");
    app.client.dispatch(Action::SelectRoom("lounge".into()));
    let _ = app.sync();
    assert!(crate::updates::waits_for_call(&mut app));
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some(crate::updates::AFTER_CALL)
    );
    app.client.dispatch(Action::DismissNotice);
    assert!(crate::updates::waits_for_call(&mut app));
    assert_eq!(app.client.state().notice, None, "said once");
    let _ = app.settle();
    assert!(app.update_waits, "still in the call");
    change(&mut app, |state| {
        state.voice.phase = voice::Phase::Disconnected;
    });
    let _ = app.settle();
    assert!(!app.update_waits, "it goes on");
}

/// Minimized, BACKCORD keeps its full speed while its overlay shows.
#[test]
fn the_overlay_keeps_the_full_speed_while_minimized() {
    let (mut app, _folder) = preview();
    app.shell.window = Some(window::Id::unique());
    app.shell.minimized = true;
    app.follow_shown();
    assert!(!app.shell.told_shown);
    app.overlay.id = Some(window::Id::unique());
    app.follow_shown();
    assert!(app.shell.told_shown);
    app.overlay.hidden = true;
    app.follow_shown();
    assert!(!app.shell.told_shown);
}

/// With every tab on, in Italian, none of the inbox's is cut: they scroll
/// sideways past the panel's width.
#[test]
fn the_inboxs_tabs_keep_their_words_whole() {
    use crate::settings::{
        Event as SettingsEvent, Pref,
        inbox_to_do_page::{InboxToDo, Setting},
    };
    use backcord_iced_kit::i18n;
    use iced_test::selector::Candidate;
    let (mut app, _folder) = preview();
    app.layout.prefs.keyword_notify = Some(true);
    let _ = app.settings_apply(SettingsEvent::Pref(Pref::InboxToDo(Setting::On(
        InboxToDo::Tasks,
        true,
    ))));
    let _ = app.update(Message::Bar(window_bar::Event::Inbox));
    let _italian = i18n::italian_here();
    let mut said = Vec::new();
    interact(&mut app, |ui| {
        let _ = ui.find(|candidate: Candidate<'_>| {
            if let Candidate::Text { content, .. } = candidate {
                said.push(content.to_owned());
            }
            None::<()>
        });
    });
    for tab in [
        "For You",
        "Unreads",
        "Mentions",
        "Bookmarks",
        "Reminders",
        "Friend Alerts",
        "Keywords",
        "To do",
    ] {
        let tab = i18n::tr(tab);
        assert!(said.iter().any(|words| words == tab), "{tab:?} in {said:?}");
    }
}

/// The inbox's cards say when as the chat does: the date in numbers, not an
/// English month.
#[test]
fn the_inbox_dates_as_the_chat_does() {
    use backcord_core::clock;
    let at = 1_700_000_000;
    let sent = crate::place_menus::sent(at, false);
    let now = clock::now_ms() / 1000;
    assert_eq!(sent, clock::sent(at, now, false, false));
    assert!(sent.contains("/2023 "), "{sent}");
    let _italian = backcord_iced_kit::i18n::italian_here();
    let yesterday = crate::place_menus::sent(now - 24 * 3600, false);
    assert!(yesterday.starts_with("Ieri"), "{yesterday}");
}
