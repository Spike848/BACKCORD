//! Long words, Italian's or a person's own, in little room: the kit's pieces
//! and the settings card in the smallest window BACKCORD lays out in, which
//! is also what a larger one leaves at 200% zoom.

use iced::{Element, Rectangle, Settings, Size, widget::Id};
use iced_test::{Simulator, selector::Candidate};

use backcord_core::{
    application::{Action, DmScreen, Navigation},
    backcord_discord::ready::permission,
    chat::{
        Event as CoreEvent, JoinMethod, ListedMember, ModViewMessage, ModViewMessages, RoleDetail,
        RoleMember, ServerRoles, ServerSettingsPage, SettingsSection,
    },
};
use backcord_iced_kit::i18n;

use super::{
    install_fonts, interact, preview,
    server::{discord_server, load, open_settings},
    shows,
};
use crate::{
    app::{App, Message},
    controls::{Kind, action, choices_within},
    settings::{Event, Section},
};

/// The smallest window, less its title bar.
const SMALLEST: Size = Size::new(800.0, 528.0);

/// What a piece's press sends here; nothing is pressed.
fn pressed() -> Message {
    Message::Settings(Event::CopyVersion)
}

/// Every line of words `ui` shows over the last dim (a settings card's),
/// with where it is.
fn words(ui: &mut Simulator<'_, Message>) -> Vec<(String, Rectangle)> {
    let dimmed = Id::new(crate::controls::DIMMED);
    let mut found = Vec::new();
    let _ = ui.find(|candidate: Candidate<'_>| {
        match candidate {
            Candidate::Text {
                content, bounds, ..
            } if !content.trim().is_empty() => found.push((content.to_owned(), bounds)),
            Candidate::Container { id: Some(id), .. } if *id == dimmed => found.clear(),
            _ => {}
        }
        None::<()>
    });
    found
}

/// What `view` shows in a column `room` wide, none of it past its sides.
fn within(view: Element<'_, Message>, room: f32) -> Vec<(String, Rectangle)> {
    let view: Element<'_, Message> = iced::widget::container(view).width(room).into();
    let mut ui = Simulator::with_size(Settings::default(), Size::new(room + 400.0, 600.0), view);
    let found = words(&mut ui);
    for (content, bounds) in &found {
        assert!(
            bounds.x >= -0.5 && bounds.x + bounds.width <= room + 0.5,
            "{content:?} at {bounds:?} in {room}"
        );
    }
    found
}

/// The table's longest Italian labels that fit a button at all.
fn long_italian() -> Vec<&'static str> {
    include_str!("../../../backcord-iced-kit/src/i18n.tsv")
        .lines()
        .filter_map(|line| line.split('\t').nth(1))
        .filter(|italian| (32..48).contains(&italian.chars().count()))
        .take(40)
        .collect()
}

#[test]
fn a_long_label_ends_in_dots_inside_its_button() {
    let (app, _folder) = preview();
    let labels = long_italian();
    assert!(!labels.is_empty());
    for label in labels {
        let button = action(app.look().theme, label, Kind::Plain, Some(pressed()));
        let shown = within(button.into(), 140.0);
        assert_eq!(shown.len(), 1, "{shown:?}");
        assert!(shown[0].0.ends_with('…'), "{shown:?}");
    }
}

#[test]
fn a_long_switch_keeps_its_new_tag() {
    let (app, _folder) = preview();
    let label = "Riproduci le emoji animate anche quando la finestra non è in primo piano";
    let switch = backcord_iced_kit::form::switch(label, true, Some(pressed()))
        .fresh(true)
        .view(app.look());
    let shown = within(switch, 280.0);
    let tag = shown
        .iter()
        .find(|(content, _)| content == "NEW")
        .expect("its tag");
    assert!(tag.1.width > 10.0 && tag.1.height < 30.0, "{shown:?}");
}

#[test]
fn a_row_of_choices_keeps_to_a_narrow_column() {
    let (app, _folder) = preview();
    let options = ["Predefinito", "Compatto", "Accogliente", "Personalizzato"];
    // None chosen too, as the composer's formats have it.
    for current in [0, usize::MAX] {
        let row = choices_within(app.look().theme, &options, current, 600.0, |_| pressed());
        let shown = within(row, 260.0);
        for option in options {
            assert!(
                shown.iter().any(|(content, _)| content == option),
                "{option} in {shown:?}"
            );
        }
    }
}

#[test]
fn a_long_heading_wraps() {
    let (app, _folder) = preview();
    let heading = backcord_iced_kit::form::heading(
        app.look().theme,
        "CHI PUÒ AGGIUNGERTI COME AMICO SENZA CHIEDERE",
    );
    let shown = within(heading, 140.0);
    assert!(shown[0].1.height > 24.0, "{shown:?}");
}

#[test]
fn the_settings_card_gives_a_small_window_its_margin() {
    use crate::settings::{margin, narrow};
    assert_eq!(margin(Size::new(1920.0, 1040.0)), 72.0);
    assert!(!narrow(Size::new(1920.0, 1040.0)));
    assert_eq!(margin(SMALLEST), 12.0);
    assert!(narrow(SMALLEST));
}

/// A list scrolled up whose rows all fit once the window grew is at its end,
/// and builds them all: iced reports nothing of it.
#[test]
fn a_timeline_that_fits_once_the_window_grew_is_at_its_end() {
    let (mut app, _folder) = super::preview();
    app.shell.frame.height = 20000.0;
    crate::window_bar::fit_window(&mut app);
    super::redraw(&app);
    let laid = app.timeline.floor.get();
    assert!(app.timeline.total_height() <= laid, "all of it fits");
    app.timeline.height = 200.0;
    app.timeline.from_end = 150.0;
    app.timeline.at_end = false;
    let _ = app.update(crate::app::Message::Report);
    assert!(app.timeline.at_end);
    assert_eq!(app.timeline.in_view(0.0), (0, app.timeline.messages.len()));
}

/// The pages with the most in a row, in the smallest window.
#[test]
fn settings_words_stay_in_the_smallest_window() {
    let (mut app, _folder) = preview();
    app.shell.frame = SMALLEST;
    crate::window_bar::fit_window(&mut app);
    for section in [
        Section::Appearance,
        Section::Voice,
        Section::Notifications,
        Section::Accessibility,
        Section::Messages,
        Section::About,
        Section::Help,
    ] {
        let _ = app.update(Message::Settings(Event::Open(section)));
        let _ = app.sync();
        interact(&mut app, |ui| {
            let shown = words(ui);
            assert!(!shown.is_empty(), "{section:?}");
            // The card's right edge, 12 px in.
            let past: Vec<_> = shown
                .into_iter()
                .filter(|(_, bounds)| bounds.x + bounds.width > SMALLEST.width - 12.0)
                .collect();
            assert!(past.is_empty(), "{section:?}: {past:?}");
        });
    }
}

/// The window at its smallest.
fn small(app: &mut App) {
    app.shell.frame = SMALLEST;
    crate::window_bar::fit_window(app);
    let _ = app.sync();
}

/// `app` at its smallest in Italian: `label`'s Italian shows, and no words
/// in view are past the window's sides or left no room at all by what's
/// beside them.
fn fits_in_italian(app: &mut App, screen: &str, label: Option<&'static str>) {
    small(app);
    let _italian = i18n::italian_here();
    let _ = app.sync();
    interact(app, |ui| {
        let mut said = Vec::new();
        let mut wrong = Vec::new();
        let _ = ui.find(|candidate: Candidate<'_>| {
            if let Candidate::Text {
                content,
                bounds,
                visible_bounds,
                ..
            } = candidate
            {
                said.push(content.to_owned());
                let reads = content.chars().filter(|c| c.is_alphanumeric()).count() > 2;
                let across = bounds.x >= -0.5 && bounds.x + bounds.width <= SMALLEST.width + 0.5;
                let down = bounds.y >= 0.0 && bounds.y < SMALLEST.height;
                let squeezed = bounds.width < 1.0 && across && down;
                if reads && (squeezed || visible_bounds.is_some() && !across) {
                    wrong.push((content.to_owned(), bounds));
                }
            }
            None::<()>
        });
        assert!(!said.is_empty(), "{screen}");
        if let Some(label) = label {
            let italian = i18n::tr(label);
            assert_ne!(italian, label, "{label:?} has its Italian");
            assert!(
                said.iter().any(|words| words == italian),
                "{screen}: no {italian:?} in {said:?}"
            );
        }
        assert!(wrong.is_empty(), "{screen}: {wrong:#?}");
    });
}

#[test]
fn a_test_reads_italian_while_it_asks_to_and_english_after() {
    assert_eq!(i18n::tr("Search"), "Search");
    {
        let _italian = i18n::italian_here();
        assert_eq!(i18n::language(), i18n::Language::Italian);
        assert_eq!(i18n::tr("Search"), "Cerca");
        assert_eq!(i18n::t("2 minutes ago"), "2 minuti fa");
    }
    assert_eq!(i18n::tr("Search"), "Search");
}

#[test]
fn the_homes_screens_fit_the_smallest_window_in_italian() {
    let (mut app, _folder) = preview();
    fits_in_italian(&mut app, "a channel", None);
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    fits_in_italian(&mut app, "a DM", Some("Local only"));
    for (screen, label) in [
        (DmScreen::Friends, Some("All")),
        (DmScreen::Requests, Some("All")),
        (DmScreen::Shop, None),
    ] {
        app.client
            .dispatch(Action::Navigate(Navigation::DirectMessages));
        app.client.dispatch(Action::OpenDmScreen(screen));
        fits_in_italian(&mut app, &format!("{screen:?}"), label);
    }
    let _ = app.update(Message::Bar(crate::window_bar::Event::Inbox));
    fits_in_italian(&mut app, "the inbox", Some("Unreads"));
}

#[test]
fn the_paying_pages_fit_the_smallest_window_in_italian() {
    let (mut app, _folder) = preview();
    for (section, label) in [
        (Section::Nitro, None),
        (Section::Subscriptions, Some("Subscriptions")),
        (Section::Billing, Some("Payment History")),
    ] {
        let _ = app.update(Message::Settings(Event::Open(section)));
        fits_in_italian(&mut app, &format!("{section:?}"), label);
    }
}

/// Keybinds' list of shortcuts, and Advanced with Storage counted and its
/// longest question asked.
#[test]
fn the_shortcuts_and_storage_fit_the_smallest_window_in_italian() {
    use crate::settings::storage::{Event as Storage, Part, Taken};
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Settings(Event::Open(Section::Keybinds)));
    fits_in_italian(&mut app, "Keybinds", Some("KEYBOARD SHORTCUTS"));
    let _ = app.update(Message::Settings(Event::Open(Section::Advanced)));
    for event in [
        Storage::Counted(Taken::default(), false),
        Storage::Ask(Part::Chats),
    ] {
        let _ = app.update(Message::Settings(Event::Storage(event)));
    }
    fits_in_italian(&mut app, "Storage", Some("Recent chats and profiles"));
}

/// Advanced's Settings sync with settings to take and to choose.
#[test]
fn settings_sync_fits_the_smallest_window_in_italian() {
    use crate::settings::backup;
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Settings(Event::Open(Section::Advanced)));
    let sample = backup::Event::Shared(backup::shared::sample());
    let _ = app.update(Message::Settings(Event::Backup(sample)));
    fits_in_italian(&mut app, "Settings sync", Some("Use the other's"));
}

/// Performance's Memory with its Details open, and a time the window stopped
/// answering, never seen to end.
#[test]
fn memory_and_hangs_fit_the_smallest_window_in_italian() {
    use crate::settings::usage::Event as Usage;
    use backcord_core::{
        backcord_discord::startup::{Part, Step as Started},
        hang_watch::{Hang, Step},
        held::Row,
        slow_frames::{Cost, Day},
    };
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Settings(Event::Open(Section::Performance)));
    let hang = Hang {
        path: "hang-20260101-101112.txt".into(),
        began: 1_767_262_272,
        ms: 12_345,
        over: false,
        step: Step::Message,
        kind: "Timeline".into(),
    };
    let causes = [
        "Waiting for the graphics card",
        "Handing over to the graphics card",
        "A message: PersonMenuOpenedInAnotherWindow",
        "Unexplained",
        "Others",
    ];
    let cost = Cost {
        times: 12_345,
        total: 1_234_567,
        worst: 1_999,
    };
    let day = Day {
        day: "2026-12-29".into(),
        build: "BACKCORD 1.9.9-nightly.20261229.12 (0123456789, 2026-12-29)".into(),
        card: "NVIDIA GeForce RTX 4090 Laptop GPU".into(),
        rate: 240,
        frames: 12_345_678,
        late: 1_234_567,
        stuck: 1_234,
        worst: 1_999,
        causes: causes.map(|name| (name.to_owned(), cost)).into(),
    };
    for event in [
        Usage::Hangs(vec![hang]),
        Usage::Slow(vec![day]),
        Usage::Details,
    ] {
        let _ = app.update(Message::Settings(Event::Usage(event)));
    }
    let parts = [
        Part::Sync,
        Part::Settings,
        Part::Window,
        Part::FirstFrame,
        Part::Connect,
        Part::Hello,
        Part::Account,
        Part::Servers,
        Part::Fonts,
        Part::Graphics,
        Part::Saved,
        Part::Chat,
    ];
    let steps = parts.into_iter().enumerate().map(|(at, part)| Started {
        part,
        from: (at < 8).then_some(at as u64 * 1_000),
        to: at as u64 * 1_000 + 900,
    });
    let steps = Usage::Started(steps.collect());
    let _ = app.update(Message::Settings(Event::Usage(steps)));
    let settings = app.win.settings.get_mut().expect("open");
    settings.usage.all_moved();
    settings.usage.rows = std::sync::Arc::new(vec![
        Row::sum("Process", "Private memory", 400_000_000),
        Row::new("Pictures", "Decoded pictures", 90_000_000, 1_200),
        Row::new("Discord", "Servers", 12_000_000, 100),
        Row::sum("Graphics card", "Held by the renderer", 80_000_000),
    ]);
    fits_in_italian(&mut app, "This start", Some("THIS START"));
    fits_in_italian(&mut app, "What moves", Some("WHAT MOVES"));
    fits_in_italian(&mut app, "Memory", Some("MEMORY"));
    fits_in_italian(&mut app, "Slow frames", Some("SLOW FRAMES"));
    fits_in_italian(&mut app, "Hangs", Some("WHEN IT STOPPED ANSWERING"));
}

/// Bulk Actions' deletions: the word to type is over its button, which
/// left it no room beside it, and a paused run's two answers.
#[test]
fn the_deletions_fit_the_smallest_window_in_italian() {
    use crate::settings::Extra;
    use backcord_core::application::{CountedServer, ServerCounts, ServerWipeInput, ServersRun};
    let (mut app, _folder) = preview();
    app.layout.prefs.bulk_actions = Some(true);
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::BulkActions))));
    let server = "discord:7";
    let state = &mut app.client.app.state;
    state.preview = false;
    state.discord_online = true;
    state.discord_user = Some("1".into());
    state.servers = [std::sync::Arc::new(backcord_core::chat::ChatServer {
        id: server.into(),
        name: "The Club of the Very Long and Winding Name".into(),
        discord: true,
        ..Default::default()
    })]
    .into_iter()
    .collect();
    state.wipe_servers.picked = vec![server.into()];
    // Its command goes nowhere.
    let _ = app
        .client
        .app
        .dispatch(Action::WipeServers(ServerWipeInput::Count));
    let form = &mut app.client.app.state.wipe_servers;
    let ask = form.count.as_ref().expect("a count").ask;
    form.count = Some(ServerCounts {
        ask,
        done: 1,
        messages: 1234,
        counted: vec![CountedServer {
            server: server.into(),
            before_id: 9,
        }],
        ended: true,
        ..ServerCounts::default()
    });
    assert!(form.ready());
    app.client.app.state.preview = true;
    fits_in_italian(&mut app, "the count", Some("Delete these messages"));
    app.client.app.state.wipe_servers.run = Some(ServersRun {
        total: 2,
        done: 1,
        ended: true,
        error: Some("No connection.".into()),
        ..ServersRun::default()
    });
    fits_in_italian(&mut app, "a paused run", Some("Go on now"));
}

/// A server's member with a long name.
fn mallory() -> ListedMember {
    ListedMember {
        person: RoleMember {
            id: "50".into(),
            name: "Mallory of the Very Long and Winding Name".into(),
            username: Some("mallory_with_a_long_username".into()),
            avatar: String::new(),
        },
        roles: vec!["20".into()],
        joined: backcord_core::clock::now_ms() - 3 * 86_400_000,
        timed_out_until: 0,
        unusual_dms: true,
        spammer: false,
        quarantined: false,
        pending: false,
        bypassed: false,
        joined_by: JoinMethod::Invite("abc123".into()),
        bot: false,
    }
}

/// #general of a server where this account may do what the pages ask for.
fn moderated() -> (App, tempfile::TempDir) {
    let (mut app, folder) = discord_server(
        permission::KICK_MEMBERS
            | permission::MANAGE_GUILD
            | permission::MANAGE_ROLES
            | permission::MANAGE_CHANNELS,
        |server, _| {
            server.put_role(
                &serde_json::json!({"id": "20", "name": "Mods", "position": 1,
                "color": 0x3498db, "permissions": "0"}),
            );
        },
    );
    app.client.app.state.selected = Some("discord:10:11".into());
    let _ = app.sync();
    (app, folder)
}

#[test]
fn a_servers_pages_fit_the_smallest_window_in_italian() {
    let (mut app, _folder) = moderated();
    fits_in_italian(&mut app, "a server's channel", None);

    let (mut app, _folder) = moderated();
    open_settings(&mut app);
    // The settings' row, drawn after the channel list's own Members.
    interact(&mut app, |ui| {
        let row = words(ui)
            .into_iter()
            .rfind(|(content, _)| content == "Members")
            .expect("Members");
        ui.point_at(row.1.center());
        let _ = ui.simulate(iced_test::simulator::click());
    });
    load(
        &mut app,
        SettingsSection::Members,
        ServerSettingsPage::Members {
            members: vec![mallory()],
            total: Some(400),
        },
    );
    fits_in_italian(&mut app, "Members", Some("Recent Members"));
}

#[test]
fn the_role_editor_has_the_page_to_itself_in_the_smallest_window() {
    let (mut app, _folder) = moderated();
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Roles").expect("Roles");
    });
    let role = |id: &str, name: &str, position: i64| RoleDetail {
        id: id.into(),
        name: name.into(),
        position,
        ..Default::default()
    };
    load(
        &mut app,
        SettingsSection::Roles,
        ServerSettingsPage::Roles(ServerRoles {
            roles: vec![
                role("20", "Crew", 2),
                role("30", "Helpers", 1),
                role("10", "@everyone", 0),
            ],
            role_styles: true,
            ..Default::default()
        }),
    );
    interact(&mut app, |ui| {
        ui.click("Crew").expect("Crew's row");
    });
    assert!(shows(&app, "Helpers") && shows(&app, "Back"));
    fits_in_italian(&mut app, "a role's Display", Some("Permissions"));
    assert!(!shows(&app, "Helpers"), "the roles give way to the editor");
    assert!(shows(&app, "Back"), "the way back to them stays");
    interact(&mut app, |ui| {
        ui.click("Permissions").expect("its tab");
    });
    fits_in_italian(&mut app, "a role's Permissions", Some("Permissions"));
}

#[test]
fn a_channels_permissions_fit_the_smallest_window_in_italian() {
    let (mut app, _folder) = moderated();
    super::channel_settings::open(&mut app);
    app.client.apply(CoreEvent::ChannelLoaded {
        room: "discord:10:11".into(),
        result: Ok(Default::default()),
    });
    let _ = app.sync();
    interact(&mut app, |ui| {
        ui.click("Permissions").expect("Permissions");
    });
    fits_in_italian(&mut app, "Permissions", Some("Channel Permissions"));
}

#[test]
fn copying_a_channels_rights_fits_the_smallest_window_in_italian() {
    let (mut app, _folder) = super::copy_rights::permissions();
    interact(&mut app, |ui| {
        ui.click("Copy to Other Channels…").expect("its button");
    });
    fits_in_italian(&mut app, "Copy to Other Channels", Some("Add to Theirs"));
}

#[test]
fn mod_view_fits_the_smallest_window_in_italian() {
    let (mut app, _folder) = moderated();
    app.client.dispatch(Action::OpenModView {
        place: "discord:10:11".into(),
        user: "50".into(),
    });
    app.client.apply(CoreEvent::ModViewLoaded {
        server: "discord:10".into(),
        user: "50".into(),
        member: Ok(Some(mallory())),
        messages: Ok(ModViewMessages {
            total: 1,
            recent: vec![ModViewMessage {
                room: "discord:10:11".into(),
                item: "e:5".into(),
                body: "a message much longer than the window is wide ".repeat(4),
                time: "12:00".into(),
                files: 0,
            }],
        }),
    });
    fits_in_italian(&mut app, "Mod View", Some("Mod View"));
}

/// `app` at its smallest: the topmost dialog shows each of `labels` whole,
/// its buttons and what went wrong, with nothing scrolled.
fn foot_in_sight(app: &mut App, dialog: &str, labels: &[&str]) {
    small(app);
    interact(app, |ui| {
        let dimmed = Id::new(crate::controls::DIMMED);
        let window = Rectangle::with_size(SMALLEST);
        let mut seen: Vec<(String, Rectangle)> = Vec::new();
        let _ = ui.find(|candidate: Candidate<'_>| {
            match candidate {
                Candidate::Text {
                    content,
                    visible_bounds: Some(shown),
                    ..
                } => {
                    if let Some(shown) = shown.intersection(&window) {
                        seen.push((content.to_owned(), shown));
                    }
                }
                Candidate::Container { id: Some(id), .. } if *id == dimmed => seen.clear(),
                _ => {}
            }
            None::<()>
        });
        for label in labels {
            assert!(
                seen.iter()
                    .any(|(content, shown)| content == label && shown.height > 10.0),
                "{dialog}: no {label:?} in {seen:?}"
            );
        }
    });
}

/// A dialog's parts over its foot: laid out as one column while there's
/// room, and in a short window the foot whole at its end.
#[test]
fn a_dialogs_foot_stays_in_a_short_window() {
    use iced::widget::{column, container, text};
    let parts = |count: usize| {
        (0..count).fold(column![], |parts, at| {
            parts.push(text(format!("part {at}")).size(14))
        })
    };
    let foot = || text("the foot").size(14);
    let shown = |view: Element<'_, Message>| {
        let view: Element<'_, Message> = container(view).width(300).max_height(200).into();
        let mut ui = Simulator::with_size(Settings::default(), Size::new(400.0, 400.0), view);
        words(&mut ui)
    };
    install_fonts();
    let plain = shown(parts(3).push(foot()).spacing(12).padding(20).into());
    let footed = shown(crate::dialog::footed(parts(3), foot(), 12.0, 20.0));
    assert_eq!(footed.len(), 4);
    for (plain, footed) in plain.iter().zip(&footed) {
        assert_eq!(plain.0, footed.0);
        assert!((plain.1.y - footed.1.y).abs() < 0.5, "{plain:?} {footed:?}");
        assert!((plain.1.x - footed.1.x).abs() < 0.5, "{plain:?} {footed:?}");
    }
    let long = shown(crate::dialog::footed(parts(30), foot(), 12.0, 20.0));
    let (_, foot) = long.last().expect("the foot");
    assert!(
        foot.height > 10.0 && foot.y + foot.height <= 180.5,
        "{foot:?}"
    );
}

/// The chat beside a server's member list, in a window 1000 wide.
#[test]
fn a_polls_vote_keeps_its_words_in_a_narrow_chat() {
    let (app, _folder) = super::polls::with_poll(false);
    let _italian = i18n::italian_here();
    let message = app.client.state().messages.last().expect("the poll");
    let mut poll = message.poll.clone().expect("the poll");
    poll.expiry = Some(app.ctx().minute + 23 * 3600);
    for across in [239.0, 600.0] {
        let view = crate::polls::view(app.ctx(), message, &poll, across);
        let shown = within(view, across);
        for label in ["Mostra risultati", "Vota"] {
            assert!(
                shown.iter().any(|(content, _)| content == label),
                "{label} in {across}: {shown:?}"
            );
        }
    }
}

#[test]
fn a_long_polls_post_stays_in_the_smallest_window() {
    use backcord_core::application::PollEdit;
    let (mut app, _folder) = super::writing::in_general(permission::SEND_POLLS);
    app.client.app.state.discord_online = true;
    app.client.dispatch(Action::OpenPollDraft);
    for _ in 0..8 {
        app.client.dispatch(Action::EditPoll(PollEdit::AddAnswer));
    }
    let draft = app.client.state().poll_draft.as_ref().expect("the poll");
    assert_eq!(draft.answers.len(), 10);
    foot_in_sight(&mut app, "a poll", &["Cancel", "Post"]);
}

#[test]
fn a_long_forms_submit_stays_in_the_smallest_window() {
    let (mut app, _folder) = preview();
    let fields: Vec<_> = (0..5)
        .map(|at| {
            serde_json::json!({"type": 1, "components": [{"type": 4, "style": 2,
                "custom_id": format!("f{at}"), "label": format!("Question {at}")}]})
        })
        .collect();
    app.client
        .apply(CoreEvent::InteractionModal(serde_json::json!({
            "id": "42", "channel_id": "7", "guild_id": "10", "custom_id": "report",
            "application": {"id": "3"}, "title": "Report", "components": fields
        })));
    let form = app.client.state().interaction_modal.as_ref();
    assert_eq!(form.expect("the form").fields.len(), 5);
    foot_in_sight(&mut app, "an app's form", &["Cancel", "Submit"]);
}

#[test]
fn a_bans_answer_stays_in_the_smallest_window() {
    use backcord_core::application::{PersonAsk, PersonDialog};
    let (mut app, _folder) = moderated();
    app.client.app.state.person_dialog = Some(PersonDialog {
        user: "50".into(),
        name: "Mallory".into(),
        ask: PersonAsk::Ban,
        location: "ContextMenu",
        text: Some(String::new()),
        saving: false,
        error: Some("Discord said no.".into()),
        server: Some("discord:10".into()),
        choice: 0,
        length: String::new(),
        others: Vec::new(),
        pending: 0,
        done: Vec::new(),
    });
    foot_in_sight(&mut app, "a ban", &["Discord said no.", "Cancel", "Ban"]);
}

#[test]
fn the_custom_statuss_save_stays_under_its_presets() {
    use crate::status::Event as StatusEvent;
    let (mut app, _folder) = preview();
    app.layout.prefs.status_presets_on = Some(true);
    app.layout.prefs.status_presets = (0..20).map(|at| (None, format!("status {at}"))).collect();
    super::change(&mut app, |state| state.discord_user = Some("42".into()));
    let _ = app.update(Message::Status(StatusEvent::CustomStatus));
    foot_in_sight(&mut app, "the custom status", &["Cancel", "Save"]);
}

#[test]
fn the_cameras_preview_keeps_its_answer_in_the_smallest_window() {
    let (mut app, _folder) = preview();
    app.client.dispatch(Action::SelectRoom("lounge".into()));
    let _ = app.sync();
    let _ = crate::call::update(&mut app, crate::call::Event::Camera);
    app.client.app.state.voice.cameras = vec![backcord_core::voice::Device {
        id: "1".into(),
        name: "Webcam".into(),
    }];
    let labels = ["Cancel", "Turn On Camera"];
    foot_in_sight(&mut app, "the camera's preview", &labels);
}

#[test]
fn a_sounds_form_keeps_its_buttons_in_the_smallest_window() {
    use backcord_core::{
        application::{SettingsPage, SoundInput},
        chat::ServerSound,
    };
    let (mut app, _folder) = discord_server(permission::CREATE_GUILD_EXPRESSIONS, |_, _| {});
    open_settings(&mut app);
    interact(&mut app, |ui| {
        ui.click("Soundboard").expect("Soundboard");
    });
    load(
        &mut app,
        SettingsSection::Soundboard,
        ServerSettingsPage::Soundboard(Vec::new()),
    );
    app.client.apply(CoreEvent::SoundsLoaded {
        server: "discord:10".into(),
        result: Ok(vec![ServerSound {
            id: "7".into(),
            name: "bell".into(),
            volume: 100,
            emoji: None,
            emoji_id: None,
            user_id: Some("1".into()),
            user: None,
        }]),
    });
    let _ = app.sync();
    assert!(super::tabs_to(&app, "Preview sound: bell"));
    let edit = crate::server_settings::Event::Sound(SoundInput::Edit("7".into()));
    let _ = app.update(Message::ServerSettings(edit));
    let settings = app.client.app.state.server_settings.as_mut();
    let Some(SettingsPage::Soundboard(page)) = settings.and_then(|open| open.page.as_mut()) else {
        panic!("not Soundboard");
    };
    assert!(page.form.is_some());
    page.error = Some("Discord didn't take the sound, and says why at length. ".repeat(4));
    foot_in_sight(&mut app, "a sound's form", &["Never mind", "Save"]);
}

/// To an Activity, the line under the title says where in Italian too, the
/// names as they are.
#[test]
fn an_activitys_invite_says_where_in_italian() {
    let (mut app, _folder) = moderated();
    super::change(&mut app, |state| {
        state.invite = Some(backcord_core::application::InviteDialog {
            server: "Search".into(),
            room: "discord:10:14".into(),
            channel: "Lounge".into(),
            voice: true,
            activity: Some("1".into()),
            ..Default::default()
        });
    });
    assert!(shows(&app, "Lounge in Search"));
    let _italian = i18n::italian_here();
    let _ = app.sync();
    assert!(shows(&app, "Lounge su Search"));
}

/// The buttons under words they'd leave no room, beside short ones.
#[test]
fn a_button_goes_under_words_it_leaves_no_room() {
    let (app, _folder) = preview();
    let theme = app.look().theme;
    let line = |room: f32| {
        let button = action(theme, "Rivendica con gli Orb", Kind::Plain, Some(pressed()));
        let view = backcord_iced_kit::form::beside(
            backcord_iced_kit::form::note(theme, "Parole che si leggono accanto al pulsante."),
            button,
        );
        let shown = within(view, room);
        assert_eq!(shown.len(), 2, "{shown:?}");
        (shown[0].1, shown[1].1)
    };
    let (words, button) = line(600.0);
    assert!(button.x > words.x && button.y < words.y + words.height);
    let (words, button) = line(200.0);
    assert!(button.y >= words.y + words.height, "{words:?} {button:?}");
}

/// With no room for both, what opens beside the chat takes its place, and
/// the profile leaves the DM be.
#[test]
fn a_panel_never_leaves_the_chat_a_sliver() {
    use crate::conversation::{CHAT_LEAST, chat_left, chat_right, side_alone, side_width};
    let (mut app, _folder) = preview();
    app.show_roster(false);
    small(&mut app);
    assert!(side_alone(app.window.width, &app.layout));
    assert!(chat_right(&app) - chat_left(&app) >= CHAT_LEAST - 0.5);
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    let _ = app.sync();
    assert!(!crate::profile::panel_shown(&app));
    assert_eq!(side_width(&app), 0.0);
    app.shell.frame = Size::new(900.0, 600.0);
    crate::window_bar::fit_window(&mut app);
    let _ = app.sync();
    assert!(crate::profile::panel_shown(&app), "there's room again");
}

/// The members left the chat 200 px, whose composer had no field: with no
/// room for both the list waits for its button, then lies over the chat.
#[test]
fn the_member_list_lies_over_a_chat_with_no_room_beside_it() {
    use crate::conversation::{chat_left, chat_right, side_width};
    let (mut app, _folder) = preview();
    app.show_roster(false);
    assert!(crate::header::members_shown(&app) && side_width(&app) > 0.0);
    small(&mut app);
    assert!(!crate::header::members_shown(&app));
    assert!(chat_right(&app) - chat_left(&app) > 400.0, "all the chat's");
    let toggle = || Message::Members(crate::members::Event::Toggle);
    let _ = app.update(toggle());
    assert!(crate::header::members_shown(&app));
    assert_eq!(side_width(&app), 0.0, "over it, not beside it");
    let _ = app.update(toggle());
    assert!(!crate::header::members_shown(&app));
    // Where there's room it's as it was left there.
    let _ = app.update(Message::Shell(crate::shell::Event::Resized(Size::new(
        1200.0, 700.0,
    ))));
    assert!(crate::header::members_shown(&app) && side_width(&app) > 0.0);
    assert!(!app.roster.lines.is_empty(), "with its rows");
    // Minimized, it's the same list as the window comes back.
    let _ = app.update(Message::Shell(crate::shell::Event::Resized(Size::ZERO)));
    assert!(crate::header::members_shown(&app));
    // A zoom that leaves it no room, and back.
    let zoom = |app: &mut App, step| {
        let _ = app.update(Message::Shell(crate::shell::Event::ZoomStep(step)));
    };
    let _ = app.update(Message::Shell(crate::shell::Event::Resized(Size::new(
        1200.0, 900.0,
    ))));
    while crate::header::members_shown(&app) {
        let level = app.shell.zoom;
        zoom(&mut app, backcord_core::zoom::Step::In);
        assert!(app.shell.zoom > level, "zoomed all the way");
    }
    let _ = app.sync();
    assert!(app.roster.lines.is_empty());
    while !crate::header::members_shown(&app) {
        zoom(&mut app, backcord_core::zoom::Step::Out);
    }
    assert!(!app.roster.lines.is_empty(), "with its rows again");
}

/// Two plugin cards side by side in the smallest window broke their names
/// inside words.
#[test]
fn plugin_cards_are_one_to_a_row_in_the_smallest_window() {
    use iced_test::selector::Candidate;
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    let lefts = |app: &mut App, size: Size| {
        app.shell.frame = size;
        crate::window_bar::fit_window(app);
        let _ = app.sync();
        let mut found = Vec::new();
        interact(app, |ui| {
            let _ = ui.find(|candidate: Candidate<'_>| {
                if let Candidate::Text {
                    content, bounds, ..
                } = candidate
                    && [
                        "Message Logger",
                        "Stream Proof",
                        "Permissions Viewer",
                        "View Icons",
                    ]
                    .contains(&content)
                {
                    found.push(bounds.x as i32);
                }
                None::<()>
            });
        });
        found.sort_unstable();
        found.dedup();
        found.len()
    };
    assert!(
        lefts(&mut app, Size::new(1200.0, 800.0)) >= 2,
        "two to a row"
    );
    assert_eq!(lefts(&mut app, SMALLEST), 1);
}

#[test]
fn the_search_box_gives_way_to_the_name_until_its_used() {
    let (mut app, _folder) = preview();
    app.searching.text.clear();
    app.searching.focused = false;
    let (idle, over) = crate::search::box_width(&app.searching, 60.0, 160.0);
    assert!(idle < 40.0 && !over, "its icon alone");
    let (roomy, over) = crate::search::box_width(&app.searching, 400.0, 160.0);
    assert!(roomy > 200.0 && !over);
    app.searching.text = "rules".into();
    let (used, over) = crate::search::box_width(&app.searching, 60.0, 160.0);
    assert!(used >= 160.0 && over, "in the buttons' room");
}

/// The first steps, whole in the smallest window: each step's words within
/// it, its buttons in sight.
#[test]
fn the_first_steps_fit_the_smallest_window() {
    use crate::first_steps::Event as Step;
    let (mut app, _folder) = preview();
    for (title, button) in [
        ("Choose your look", "Next"),
        ("What others see", "Next"),
        ("How you speak in calls", "Next"),
        ("Find any function here", "Done"),
    ] {
        // The preview never shows them by itself, and puts them away.
        let step = app.first_steps.take().unwrap_or_default();
        app.first_steps = Some(step);
        fits_in_italian(&mut app, title, Some(title));
        foot_in_sight(&mut app, title, &[button]);
        if let Some(shown) = app.first_steps.as_mut() {
            shown.go_on();
        }
    }
    let _ = app.update(Message::FirstSteps(Step::Skip));
    assert!(app.first_steps.is_none());
}

/// A page of buttons in a small window, one of them cut to its room: the
/// search still finds where it is on the page, and one that shows the whole
/// label goes first.
#[test]
fn a_cut_button_is_found_in_a_small_window() {
    use iced::widget::{Space, column, container, scrollable};
    use iced_runtime::user_interface::{Cache, UserInterface};

    const LONG: &str = "Delete every message I wrote in the servers I left";
    let (app, _folder) = preview();
    let mut renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::Font::with_name("Fira Sans"),
            iced::Pixels(16.0),
            None,
        ),
    )
    .expect("a renderer");
    let mut met = |rooms: &[f32]| {
        let page = rooms
            .iter()
            .fold(column![Space::new().height(700.0)], |page, room| {
                let button = action(app.look().theme, LONG, Kind::Plain, Some(pressed()));
                page.push(container(button).max_width(*room))
            });
        let view: Element<'_, Message> = scrollable(page).id(Id::new("page")).height(300.0).into();
        let mut ui = UserInterface::build(view, SMALLEST, Cache::default(), &mut renderer);
        crate::settings::met("page", LONG, |reveal| ui.operate(&renderer, reveal)).expect("on it")
    };
    let (whole, cut) = met(&[160.0]);
    assert!(!whole, "its button had no room for it");
    assert!(cut.y >= 700.0 && cut.width <= 160.0, "{cut:?}");
    let (whole, first) = met(&[700.0]);
    assert!(whole && first.y >= 700.0, "{first:?}");
    let (whole, later) = met(&[160.0, 700.0]);
    assert!(whole && later.y > first.y, "{later:?}");
}

/// Settings' results, with a plug-in's page after its name, end inside
/// their column.
#[test]
fn a_searchs_results_fit_the_smallest_window() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Settings(Event::Open(Section::Account)));
    super::settings_search::gather(&mut app);
    for words in ["messag", "notif", "a"] {
        let _ = app.update(Message::Settings(Event::Search(words.into())));
        fits_in_italian(&mut app, words, None);
    }
}
