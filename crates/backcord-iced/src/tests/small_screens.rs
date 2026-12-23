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
    interact, preview,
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
