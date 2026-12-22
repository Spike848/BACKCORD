//! People: a profile's More menu being the person's own and asking before
//! a block, the profile docked beside a DM and the header's button, the
//! friends list's tabs and search, its friend groups folding, requests
//! listing someone once, a blocked
//! person's message folded until asked, and View Reactions.

use std::sync::Arc;

use backcord_core::{
    application::{Action, DmScreen, Navigation, PersonAsk},
    chat::{ChatMessage, ChatRoom, Friend, FriendRequest, Presence, Reaction, RequestPreview},
    discord,
};
use iced::{
    Point,
    keyboard::{self, key},
};
use iced_test::{Simulator, simulator::click};

use super::{change, interact, last, preview, right_click, shows};
use crate::{
    app::{App, Message},
    friends, person_menu, profile,
};

/// Riley's message in the preview's #general.
const RILEYS: &str = "Yep. I should be free after dinner.";

/// One account's friend link goes as another is switched to.
#[test]
fn a_friend_link_is_its_accounts_alone() {
    let (mut app, _folder) = preview();
    app.client.app.state.discord_user = Some("1".into());
    friends::friends_sync(&mut app);
    app.friends.link = Some(Err("Made".into()));
    friends::friends_sync(&mut app);
    assert!(app.friends.link.is_some());
    app.client.app.state.discord_user = Some("2".into());
    friends::friends_sync(&mut app);
    assert!(app.friends.link.is_none());
}

/// The labels of the open menu's rows.
fn menu_rows(app: &App) -> Vec<String> {
    app.win
        .menu
        .as_ref()
        .expect("a menu")
        .rows
        .iter()
        .map(|row| row.label.to_string())
        .collect()
}

/// The DM home's screen open, with no conversation.
fn dm_screen(app: &mut App, screen: DmScreen) {
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    app.client.dispatch(Action::OpenDmScreen(screen));
    let _ = app.sync();
    assert_eq!(crate::friends::dm_screen(app), Some(screen));
}

fn friend(id: &str, name: &str, presence: Presence) -> Friend {
    Friend {
        id: id.into(),
        name: name.into(),
        decoration: None,
        nickname: None,
        avatar: None,
        presence: Some(presence),
        activity: None,
        activities: Default::default(),
        since: None,
    }
}

#[test]
fn a_profiles_more_menu_is_the_persons_own_and_asks_before_a_block() {
    let (mut app, _folder) = preview();
    // Alice, "1", has #general open; Dave, "4", is her friend there.
    app.client.app = backcord_core::application::member_server(&["30"]);
    change(&mut app, |_| {});
    let _ = crate::person_menu::open_person_menu(
        &mut app,
        "4",
        Point::new(300.0, 200.0),
        person_menu::CONTEXT_MENU,
    );
    crate::menu_folds::unfold_all(&mut app);
    let mut from_list = menu_rows(&app);
    assert!(from_list.iter().any(|row| row == "Block"));
    // A profile's menu reports the profile, not just the user.
    for row in from_list.iter_mut().filter(|row| *row == "Report User") {
        *row = "Report User Profile".into();
    }
    app.win.menu = None;
    let _ = app.update(Message::Profile(profile::Event::More("4".into())));
    crate::menu_folds::unfold_all(&mut app);
    assert_eq!(
        menu_rows(&app),
        from_list,
        "the same menu as a right click's"
    );
    // The fixture has no account, so its window is the sign-in screen: the
    // row is chosen as a click on it chooses it.
    let block = from_list
        .iter()
        .position(|row| row == "Block")
        .expect("Block");
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(block)));
    let dialog = app
        .client
        .state()
        .person_dialog
        .clone()
        .expect("Block asks first");
    assert_eq!(
        (dialog.user.as_str(), dialog.ask, dialog.location),
        ("4", PersonAsk::Block, person_menu::PROFILE_OVERFLOW)
    );
    let _ = app.person.focus(app.client.state());
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        app.window,
        crate::person_menu::view(&app.person, app.ctx()).expect("the question"),
    );
    assert!(ui.find("Block Dave?").is_ok());
    drop(ui);
    // Escape closes the question.
    let _ = app.update(Message::Key(
        keyboard::Key::Named(key::Named::Escape),
        keyboard::Modifiers::default(),
    ));
    assert!(app.client.state().person_dialog.is_none());
}

#[test]
fn the_friends_list_shows_those_around_or_all_and_its_search_narrows_it() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.friends = vec![
            friend("1", "Ann", Presence::Online),
            friend("2", "Bob", Presence::Offline),
            friend("3", "Bea", Presence::Idle),
        ];
    });
    dm_screen(&mut app, DmScreen::Friends);
    assert!(shows(&app, "Online \u{2014} 2"));
    assert!(shows(&app, "Ann") && shows(&app, "Bea"));
    assert!(!shows(&app, "Bob"), "offline friends wait for All");
    assert!(shows(&app, "Idle"), "a friend's presence in words");
    interact(&mut app, |ui| {
        ui.click("All").expect("the All tab");
    });
    assert!(shows(&app, "All Friends \u{2014} 3"));
    assert!(shows(&app, "Bob"));
    let _ = app.update(Message::Friends(friends::Event::Filter("b".into())));
    assert!(shows(&app, "All Friends \u{2014} 2"));
    assert!(!shows(&app, "Ann"));
    let _ = app.update(Message::Friends(friends::Event::Filter("zed".into())));
    assert!(shows(&app, "No friend's name matches that."));
    // Back to those around, the search cleared.
    let _ = app.update(Message::Friends(friends::Event::Filter(String::new())));
    let _ = app.update(Message::Friends(friends::Event::All(false)));
    assert!(shows(&app, "Online \u{2014} 2"));
}

/// Customize Friends List offers Phoenix's orders, Group Friends in Voice
/// and Create Friend Group; a group made there heads the list, folds away
/// under its heading, and is kept, edited and deleted.
#[test]
fn the_friends_list_keeps_friend_groups_that_fold() {
    let (mut app, folder) = preview();
    change(&mut app, |state| {
        state.friends = vec![
            friend("1", "Quill", Presence::Online),
            friend("2", "Zephyr", Presence::Online),
            friend("3", "Marlo", Presence::Online),
        ];
    });
    dm_screen(&mut app, DmScreen::Friends);
    assert!(shows(&app, "Online \u{2014} 3"));
    let _ = app.update(Message::Friends(friends::Event::Customize));
    assert_eq!(
        menu_rows(&app),
        [
            "Active Now",
            "Alphabetical",
            "Game",
            "Group Friends in Voice",
            "Create Friend Group"
        ]
    );
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(4)));
    assert!(app.friends.group.is_some(), "the dialog");
    assert!(shows(&app, "Create Friend Group"));
    let _ = app.update(Message::Friends(friends::Event::GroupName("Raid".into())));
    let _ = app.update(Message::Friends(friends::Event::GroupMember("2".into())));
    let _ = app.update(Message::Friends(friends::Event::SaveGroup));
    assert!(app.friends.group.is_none());
    let group = app.layout.friends_list.groups[0].clone();
    assert_eq!(
        (group.name.as_str(), group.users),
        ("Raid", vec!["2".to_owned()])
    );
    assert!(shows(&app, "Raid \u{2014} 1"));
    assert!(shows(&app, "Online \u{2014} 2"), "Zephyr only in the group");
    interact(&mut app, |ui| {
        ui.click("Raid \u{2014} 1").expect("the group's heading");
    });
    assert!(!shows(&app, "Zephyr"), "folded away");
    crate::layout::flush(folder.path());
    let stored: serde_json::Value = serde_json::from_slice(
        &std::fs::read(folder.path().join("layout.json")).expect("the layout"),
    )
    .expect("JSON");
    assert_eq!(stored["friends_list"]["groups"][0]["name"], "Raid");
    assert_eq!(
        stored["friends_list"]["collapsed"][0],
        format!("group:{}", group.id)
    );
    // Edit Group, then Delete Group.
    let _ = app.update(Message::Friends(friends::Event::EditGroup(group.id)));
    assert!(shows(&app, "Edit Friend Group"));
    let _ = app.update(Message::Friends(friends::Event::DeleteGroup));
    assert!(app.layout.friends_list.groups.is_empty());
    assert!(app.layout.friends_list.collapsed.is_empty());
    assert!(shows(&app, "Online \u{2014} 3"));
}

#[test]
fn requests_list_someone_once_with_their_message() {
    let (mut app, _folder) = preview();
    let request = |id: &str, name: &str, incoming, spam| FriendRequest {
        id: id.into(),
        name: name.into(),
        username: Some(format!("{}_", name.to_lowercase())),
        avatar: None,
        incoming,
        spam,
        since: None,
    };
    change(&mut app, |state| {
        // Lena asked to be friends and wrote too, Max was asked by this
        // account, and Sam's came as spam.
        state.friend_requests = vec![
            request("10", "Lena", true, false),
            request("11", "Max", false, false),
            request("12", "Sam", true, true),
        ];
        let template = (*state.rooms[0]).clone();
        state.rooms.push(Arc::new(ChatRoom {
            id: "discord:dm:10".into(),
            name: "Lena".into(),
            direct: true,
            request: true,
            person: Some("10".into()),
            category: discord::REQUESTS.into(),
            unread: 1,
            preview: Some(Box::new(RequestPreview {
                text: "Hi from Lena".into(),
                at: 1_700_000_000_000,
                own: false,
            })),
            ..template
        }));
    });
    // Lena's friend request and message are one request.
    assert_eq!(friends::waiting(app.client.state()), 1);
    dm_screen(&mut app, DmScreen::Requests);
    assert!(shows(&app, "Received: 1"));
    assert!(shows(&app, "Sent you a friend request and a message"));
    assert!(shows(&app, "Hi from Lena"));
    // One sent shows their username, as Discord's list does.
    assert!(shows(&app, "Sent: 1"));
    assert!(shows(&app, "max_"));
    // A right click on it opens their menu.
    interact(&mut app, |ui| {
        let row = ui.find("max_").expect("Max's row");
        ui.point_at(row.visible_bounds().expect("in view").center());
        ui.simulate([
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                iced::mouse::Button::Right,
            )),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Right,
            )),
        ]);
    });
    assert!(app.win.menu.is_some(), "Max's menu");
    let _ = app.update(Message::Menu(crate::menus::Event::Close));
    // Spam folds away until opened.
    assert!(shows(&app, "Spam: 1"));
    assert!(!shows(&app, "Maybe spam"));
    interact(&mut app, |ui| {
        ui.click("Spam: 1").expect("the spam heading");
    });
    assert!(shows(&app, "Maybe spam"));
}

#[test]
fn a_blocked_persons_message_shows_folded_until_asked() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let messages: Vec<Arc<ChatMessage>> = state
            .messages
            .iter()
            .map(|message| {
                let mut message = (**message).clone();
                message.blocked = message.body == RILEYS;
                Arc::new(message)
            })
            .collect();
        state.messages = Arc::new(messages);
    });
    assert!(!shows(&app, RILEYS));
    assert!(shows(&app, "Blocked message."));
    assert!(shows(&app, "Blocked user"));
    interact(&mut app, |ui| {
        ui.click("Show it").expect("Show it");
    });
    assert!(shows(&app, RILEYS));
    assert!(!shows(&app, "Blocked message."));
}

#[test]
fn view_reactions_opens_from_a_messages_menu_and_escape_closes_it() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let messages: Vec<Arc<ChatMessage>> = state
            .messages
            .iter()
            .map(|message| {
                let mut message = (**message).clone();
                if message.body == RILEYS {
                    message.reactions = vec![
                        Reaction {
                            key: "👍".into(),
                            count: 2,
                            mine: true,
                            ..Default::default()
                        },
                        Reaction {
                            key: "🎉".into(),
                            count: 5,
                            mine: false,
                            ..Default::default()
                        },
                    ];
                }
                Arc::new(message)
            })
            .collect();
        state.messages = Arc::new(messages);
    });
    interact(&mut app, |ui| right_click(ui, RILEYS));
    interact(&mut app, |ui| {
        ui.click("View Reactions").expect("View Reactions");
    });
    let window = app.client.state().reactions.as_ref().expect("the window");
    assert_eq!(window.key, "🎉", "the one most reacted with first");
    assert!(shows(&app, "Reactions"));
    // The counts in the window itself: the timeline's chips show them too.
    {
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            app.window,
            crate::reactions::view(&app.reactions, app.ctx()).expect("the window"),
        );
        assert!(
            ui.find("5").is_ok() && ui.find("2").is_ok(),
            "its tabs count them"
        );
    }
    let _ = app.update(Message::Key(
        keyboard::Key::Named(key::Named::Escape),
        keyboard::Modifiers::default(),
    ));
    assert!(app.client.state().reactions.is_none());
}

#[test]
fn the_header_shows_and_hides_the_profile_beside_a_dm_and_remembers_it() {
    let (mut app, folder) = preview();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    assert!(app.header.profile_available, "a one-to-one DM offers it");
    assert!(crate::profile::panel_shown(&app), "shown until hidden");
    assert!(shows(&app, "View Full Profile"));
    let _ = app.update(Message::Profile(profile::Event::TogglePanel));
    assert!(!crate::profile::panel_shown(&app));
    assert!(!shows(&app, "View Full Profile"));
    let layout: serde_json::Value = serde_json::from_slice(&{
        crate::layout::flush(folder.path());
        std::fs::read(folder.path().join("layout.json")).expect("the layout")
    })
    .expect("JSON");
    assert_eq!(layout["profile_panel_hidden"], true);
}

/// A left click on a one-to-one DM's name or avatar in the header opens
/// their card, as Discord's header does.
#[test]
fn the_dms_name_in_the_header_opens_their_card() {
    let (mut app, _folder) = preview();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    assert!(app.header.person.is_some());
    assert!(app.profiles.card.is_none());
    interact(&mut app, |ui| {
        // The header's is the highest name right of the sidebar.
        let mut name: Option<iced::Rectangle> = None;
        let _ = ui.find(|candidate: iced_test::selector::Candidate<'_>| {
            if let iced_test::selector::Candidate::Text {
                content,
                visible_bounds: Some(bounds),
                ..
            } = candidate
                && content == "Riley"
                && bounds.x > 300.0
                && name.is_none_or(|name| bounds.y < name.y)
            {
                name = Some(bounds);
            }
            None::<()>
        });
        let name = name.expect("the header's name");
        assert!(name.y < 2.0 * crate::header::HEIGHT, "{name:?}");
        ui.point_at(name.center());
        ui.simulate(click());
    });
    assert!(app.profiles.card.is_some(), "Riley's card");
}

#[test]
fn a_profile_theme_is_light_by_its_first_colour_as_in_discord() {
    use crate::profile::look::Inks;
    let (app, _folder) = preview();
    let inks = |first: u32| Inks::new(&app.theme, Some([first, 0]), iced::Color::BLACK);
    // Discord's client: light when 0.299 red, 0.587 green and 0.114 blue come
    // to at least half of full, whatever the second colour or the app's theme.
    assert!(inks(0xfde2e4).light, "a pale pink");
    assert!(inks(0x808080).light, "the middle grey");
    assert!(!inks(0x7f7f7f).light, "just under it");
    assert!(!inks(0x5865f2).light, "Discord's blurple");
    assert!(!inks(0xff0000).light, "red is dark");
    assert!(inks(0x00ff00).light, "green is light");
    // A light theme lies under 60% white and takes black text; a dark one
    // under 60% black and takes white.
    let near = |color: iced::Color, rgb: u32| {
        let [_, r, g, b] = rgb.to_be_bytes();
        let channels = color.into_rgba8();
        [r, g, b]
            .iter()
            .zip(channels)
            .all(|(want, got)| want.abs_diff(got) <= 1)
    };
    let light = Inks::new(&app.theme, Some([0xfde2e4, 0xff0000]), iced::Color::BLACK);
    assert!(near(light.end, 0xff9999));
    assert!(near(inks(0xff0000).start, 0x660000));
    assert_eq!(
        light.ink,
        iced::Color {
            a: 0.96,
            ..iced::Color::BLACK
        }
    );
    assert_eq!(
        inks(0xff0000).ink,
        iced::Color {
            a: 0.96,
            ..iced::Color::WHITE
        }
    );
}

#[test]
fn the_full_profiles_tabs_and_dates_are_discords() {
    use crate::profile::look::{Look, Tab};
    use backcord_core::{
        application::{AppState, ProfileView},
        chat::{Profile, ProfileFriend, ProfileServer},
    };
    let view = |id: &str| ProfileView {
        profile: Profile {
            id: id.into(),
            name: "Sam".into(),
            servers: vec![ProfileServer {
                id: "s".into(),
                name: "Server".into(),
                icon: None,
                banner: None,
                members: None,
                channels: 2,
                nick: None,
            }],
            friends: vec![ProfileFriend {
                id: "7".into(),
                name: "Bob".into(),
                avatar: None,
            }],
            created: Some("May 4, 2024".into()),
            joined: Some("Nov 5, 2026".into()),
            server_name: "Server".into(),
            // Discord said what they did lately: nothing.
            recent_came: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut state = AppState::default();
    state.discord_user = Some("42".into());
    // Sam, "7", is a friend since a day the friend list says; "9" is a bot.
    let since = |id: &str| Friend {
        // 2025-03-03 at noon UTC, in milliseconds.
        since: Some(1_741_003_200_000),
        ..friend(id, "Sam", Presence::Online)
    };
    state.friends = vec![since("7"), since("42")];
    let mut names = backcord_core::backcord_discord::message::Names::default();
    names.learn_user(&serde_json::json!({"id": "9", "username": "helper", "bot": true}));
    state.discord_names = Some(backcord_core::backcord_discord::service::SharedNames::new(
        std::sync::Arc::new(std::sync::RwLock::new(names)),
    ));
    let look =
        |view: &ProfileView| Look::new(&state, &std::sync::Arc::new(view.clone()), None, &[], 0);

    // Anyone else's card and full profile name what the account shares with
    // them, as the client words it, and when they became friends.
    let other = look(&view("7"));
    assert_eq!(other.mutual_friends, "1 Mutual Friend");
    assert_eq!(other.mutual_servers, "1 Mutual Server");
    assert_eq!(other.friends_label, "1 Mutual Friend");
    assert_eq!(other.servers_label, "1 Mutual Server");
    assert!(other.mutuals_known);
    assert_eq!(other.tabs, [Tab::Activity, Tab::Friends, Tab::Servers]);
    assert_eq!(other.friends_since, "Mar 3, 2025");
    assert!(!other.own);

    // The tabs say "Mutual Friends" till Discord has said, then "No Mutual
    // Friends" for none.
    let mut loading = view("7");
    loading.loading = true;
    let loading = look(&loading);
    assert!(!loading.mutuals_known);
    assert_eq!(loading.friends_label, "Mutual Friends");
    let mut none = view("7");
    none.profile.friends.clear();
    none.profile.servers.clear();
    let none = look(&none);
    assert_eq!(none.friends_label, "No Mutual Friends");
    assert_eq!(none.servers_label, "No Mutual Servers");
    // A profile Discord didn't give says nothing of who's shared.
    let mut failed = view("7");
    failed.note = Some("Discord didn't share the rest of this profile.".into());
    let failed = look(&failed);
    assert!(!failed.mutuals_known);
    assert_eq!(failed.friends_label, "Mutual Friends");

    // A bot's full profile has Mutual Servers alone, as the client's bot
    // profile does.
    let bot = look(&view("9"));
    assert!(bot.bot);
    assert_eq!(bot.tabs, [Tab::Activity, Tab::Servers]);
    assert_eq!(bot.friends_since, "");

    // Its own shares them with nobody, so its full profile has no mutual
    // tabs, but a Board; nor is anyone their own friend.
    let own = look(&view("42"));
    assert!(own.own);
    assert_eq!(own.tabs, [Tab::Board, Tab::Activity]);
    assert_eq!(own.friends_since, "");
}

#[test]
fn a_discord_dm_offers_add_friend_or_accept_in_its_opening() {
    let (mut app, _folder) = super::preview();
    let _ = app.update(crate::app::Message::Rail(crate::rail::Event::Dm(
        "riley".into(),
    )));
    let person = |app: &crate::app::App| {
        app.client
            .state()
            .selected_room()
            .and_then(|room| room.person.clone())
            .expect("a DM's person")
    };
    super::change(&mut app, |state| {
        let room = state
            .rooms
            .iter_mut()
            .map(std::sync::Arc::make_mut)
            .find(|room| room.id == "riley")
            .expect("Riley's DM");
        room.capabilities.dm_calls = true;
        state.discord_friends = Arc::from(Vec::<String>::new());
    });
    // The DM's opening offers it, not the header.
    assert_eq!(app.header.befriend, Some((person(&app), false)));
    let riley = person(&app);
    super::change(&mut app, |state| {
        state.friend_requests = vec![backcord_core::chat::FriendRequest {
            id: riley.clone(),
            name: "Riley".into(),
            username: None,
            avatar: None,
            incoming: true,
            spam: false,
            since: None,
        }];
    });
    assert_eq!(app.header.befriend, Some((riley.clone(), true)));
    super::change(&mut app, |state| {
        state.discord_friends = Arc::from(vec![riley.clone()]);
    });
    assert_eq!(app.header.befriend, None);
}

#[test]
fn a_cards_effect_plays_only_under_the_pointer_and_its_frame_shows() {
    use backcord_core::chat::{EffectLayer, ProfileEffect, ProfileFrameLayer};
    let (mut app, _folder) = preview();
    let user = app
        .client
        .state()
        .members
        .iter()
        .flatten()
        .flat_map(|members| members.iter())
        .find(|member| member.name == "Riley")
        .map(|member| member.id.clone())
        .expect("Riley in the preview");
    let _ = app.open_card(user, Point::new(400.0, 200.0));
    change(&mut app, |state| {
        state.profile_effects.push(Arc::new(ProfileEffect {
            sku: "9".into(),
            still: Some("effect-still".into()),
            layers: vec![EffectLayer {
                src: "effect-layer".into(),
                x: 0,
                y: 0,
                start: 0,
                duration: 2000,
                looped: false,
                loop_delay: 0,
            }],
        }));
        let profile = &mut state
            .profile
            .as_mut()
            .map(Arc::make_mut)
            .expect("open")
            .profile;
        profile.effect = Some("9".into());
        profile.frame = Arc::from(vec![ProfileFrameLayer {
            src: "frame-staple".into(),
            kind: "staple".into(),
            anchor: "top".into(),
            front: true,
        }]);
    });
    let wanted = |app: &App, url: &str| {
        crate::profile::profile_pictures(app.ctx())
            .iter()
            .any(|got| got == url)
    };
    assert!(wanted(&app, "effect-still"), "its still at rest");
    assert!(!wanted(&app, "effect-layer"), "no layers at rest");
    assert!(wanted(&app, "frame-staple"));
    let _ = app.update(Message::Profile(profile::Event::Pointed(true)));
    assert!(wanted(&app, "effect-layer"), "it plays under the pointer");
    let _ = app.update(Message::Profile(profile::Event::Pointed(false)));
    assert!(
        !wanted(&app, "effect-layer"),
        "and lets its layers go after"
    );
    // With effects and frames switched off, neither is asked for.
    change(&mut app, |state| {
        state.cosmetics.effects = false;
        state.cosmetics.frames = false;
    });
    assert!(!wanted(&app, "effect-still"));
    assert!(!wanted(&app, "frame-staple"));
}

/// A frame's pictures, magenta so the window's byte order doesn't matter:
/// a staple over the top that reaches past the card, and a border down its
/// sides behind it, as Dave's in the fake Discord.
fn wear_magenta_frame(
    state: &mut backcord_core::application::AppState,
) -> Arc<[backcord_core::chat::ProfileFrameLayer]> {
    use backcord_core::chat::{Picture, Pixels, ProfileFrameLayer};
    let magenta = |width: u32, height: u32| {
        Arc::new(Picture {
            width,
            height,
            rgba: Pixels::new(
                width,
                height,
                (0..width * height)
                    .flat_map(|_| [255, 0, 255, 255])
                    .collect(),
            ),
            animation: None,
        })
    };
    // 131 by 60: drawn a card's width across, it reaches some 45 px above.
    state
        .pictures
        .insert("frame:staple".into(), magenta(131, 60));
    state
        .pictures
        .insert("frame:border".into(), magenta(131, 20));
    Arc::from(vec![
        ProfileFrameLayer {
            src: "frame:border".into(),
            kind: "border".into(),
            anchor: "top".into(),
            front: false,
        },
        ProfileFrameLayer {
            src: "frame:staple".into(),
            kind: "staple".into(),
            anchor: "top".into(),
            front: true,
        },
    ])
}

/// Where the window draws magenta, in its own units: the bounds of it, or
/// none.
fn magenta_drawn(app: &App) -> Option<iced::Rectangle> {
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let (width, height, rgba) = super::drawn(&mut ui);
    let scale = width as f32 / app.shell.frame.width;
    let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (index, pixel) in rgba.chunks_exact(4).enumerate() {
        if pixel[0] > 240 && pixel[2] > 240 && pixel[1] < 20 {
            let (x, y) = ((index as u32 % width) as f32, (index as u32 / width) as f32);
            left = left.min(x);
            right = right.max(x + 1.0);
            top = top.min(y);
            bottom = bottom.max(y + 1.0);
        }
    }
    let _ = height;
    (left <= right).then(|| {
        iced::Rectangle::new(
            Point::new(left / scale, top / scale),
            iced::Size::new((right - left) / scale, (bottom - top) / scale),
        )
    })
}

/// The frame a person wears shows wherever Discord's client wears it: on
/// the card docked beside their DM, wholly inside its panel at every
/// window size and corner roundness, on the floating card and on the full
/// profile.
#[test]
fn a_frame_shows_beside_a_dm_on_the_card_and_on_the_full_profile() {
    let _corners = super::CORNERS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (mut app, _folder) = preview();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    assert!(crate::profile::panel_shown(&app));
    assert_eq!(magenta_drawn(&app), None, "nothing magenta without a frame");
    change(&mut app, |state| {
        let frame = wear_magenta_frame(state);
        Arc::make_mut(state.panel_profile.as_mut().expect("the panel"))
            .profile
            .frame = frame;
    });
    assert!(shows(&app, "View Full Profile"));
    for (width, height) in [(1120.0, 760.0), (900.0, 560.0), (1600.0, 1000.0)] {
        app.shell.frame = iced::Size::new(width, height);
        app.window = app.shell.frame;
        for percent in [0, u32::from(crate::layout::CORNERS), 200] {
            backcord_iced_kit::renderer::set_corners(percent);
            let at = format!("{width} by {height}, {percent}% corners");
            let drawn = magenta_drawn(&app).unwrap_or_else(|| panic!("{at}: the panel's frame"));
            let panel = width - crate::profile::PANEL_WIDTH;
            assert!(
                drawn.x >= panel - 0.5 && drawn.x + drawn.width <= width + 0.5,
                "{at}: inside the panel, {drawn:?}"
            );
            // Its sides 12 px past the card's, from the panel's own edge.
            assert!(
                drawn.x <= panel + 1.0,
                "{at}: at the panel's left, {drawn:?}"
            );
            assert!(
                drawn.height > 100.0,
                "{at}: down the card's sides, {drawn:?}"
            );
            // The staple's top reaches no higher than the panel's.
            let header = app.shell.frame.height - app.window.height + crate::header::HEIGHT;
            assert!(drawn.y >= header - 0.5, "{at}: under the header, {drawn:?}");
        }
    }
    backcord_iced_kit::renderer::set_corners(u32::from(crate::layout::CORNERS));
    app.shell.frame = iced::Size::new(1120.0, 760.0);
    app.window = app.shell.frame;

    // The floating card, with the panel hidden so only the card draws it.
    let _ = app.update(Message::Profile(profile::Event::TogglePanel));
    assert_eq!(magenta_drawn(&app), None);
    let user = app
        .client
        .state()
        .members
        .iter()
        .flatten()
        .flat_map(|members| members.iter())
        .find(|member| member.name == "Riley")
        .map(|member| member.id.clone())
        .expect("Riley in the preview");
    let _ = app.open_card(user, Point::new(400.0, 200.0));
    change(&mut app, |state| {
        let frame = wear_magenta_frame(state);
        let view = Arc::make_mut(state.profile.as_mut().expect("the card"));
        view.loading = false;
        view.profile.frame = frame;
    });
    let card = magenta_drawn(&app).expect("the card's frame");
    assert!(
        card.width > crate::profile::WIDTH,
        "past the card's sides: {card:?}"
    );

    // The full profile.
    let _ = app.update(Message::Profile(profile::Event::Enlarge(None, false)));
    assert!(
        app.client
            .state()
            .profile
            .as_ref()
            .is_some_and(|view| view.large)
    );
    change(&mut app, |state| {
        let frame = wear_magenta_frame(state);
        Arc::make_mut(state.profile.as_mut().expect("the full profile"))
            .profile
            .frame = frame;
    });
    assert!(magenta_drawn(&app).is_some(), "the full profile's frame");
}

#[test]
fn a_cards_frame_that_came_and_went_is_asked_for_again_as_it_shows() {
    use backcord_core::chat::{Event, Picture, ProfileFrameLayer};
    const FRAME: &str = "https://cdn.discordapp.com/assets/collectibles-shop/1/2/static";
    let (mut app, _folder) = preview();
    let user = app
        .client
        .state()
        .members
        .iter()
        .flatten()
        .flat_map(|members| members.iter())
        .find(|member| member.name == "Riley")
        .map(|member| member.id.clone())
        .expect("Riley in the preview");
    let framed = |state: &mut backcord_core::application::AppState| {
        state
            .profile
            .as_mut()
            .map(Arc::make_mut)
            .expect("open")
            .profile
            .frame = Arc::from(vec![ProfileFrameLayer {
            src: FRAME.into(),
            kind: "staple".into(),
            anchor: "top".into(),
            front: true,
        }]);
    };
    let _ = app.open_card(user.clone(), Point::new(400.0, 200.0));
    change(&mut app, framed);
    let _ = app.ask_now();
    assert!(app.client.app.picture_requested(FRAME), "asked for");
    // It comes, and goes with the card, before the window next asks.
    app.client.apply(Event::Picture {
        url: FRAME.into(),
        picture: Arc::new(Picture::default()),
    });
    let _ = app.update(Message::Profile(profile::Event::Close));
    assert!(
        !app.client.state().pictures.contains_key(FRAME),
        "let go of"
    );
    let _ = app.open_card(user, Point::new(400.0, 200.0));
    change(&mut app, framed);
    let _ = app.ask_now();
    assert!(app.client.app.picture_requested(FRAME), "asked for again");
}

#[test]
fn a_boosters_gem_in_the_member_list_says_since_when() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        for members in state.members.iter_mut().flatten() {
            for member in Arc::make_mut(members).iter_mut() {
                if member.name == "Riley" {
                    member.boosting_since = Some(1_700_000_000_000);
                }
            }
        }
    });
    app.show_roster(false);
    let mut ui = iced_test::Simulator::with_size(Default::default(), app.shell.frame, app.view());
    // The last "Riley" is the member list's; the gem follows the name.
    let name = ui
        .find(
            |candidate: iced_test::selector::Candidate<'_>| match candidate {
                iced_test::selector::Candidate::Text {
                    content: "Riley",
                    visible_bounds: Some(bounds),
                    ..
                } if bounds.x > app.window.width - 300.0 => Some(bounds),
                _ => None,
            },
        )
        .expect("Riley in the member list");
    let gem = Point::new(name.x + name.width + 11.0, name.center_y());
    // Its tooltip shows over the row.
    let over = iced::Rectangle::new(
        Point::new(name.x, name.y - 40.0),
        iced::Size::new(200.0, 36.0),
    );
    assert!(super::hover_draws(&mut ui, gem, over), "the gem's tooltip");
}

/// The member list's names, in order.
fn member_names(app: &App) -> Vec<String> {
    app.roster
        .lines
        .iter()
        .filter_map(|line| match line {
            crate::looks::MemberLine::Member(look) => Some(look.name.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_room_opened_during_the_member_lists_pause_shows_its_own_members() {
    let (mut app, _folder) = preview();
    app.show_roster(false);
    assert!(member_names(&app).iter().any(|name| name == "Riley"));
    // A change in this room's list, held for the pause...
    change(&mut app, |state| {
        for members in state.members.iter_mut().flatten() {
            Arc::make_mut(members)[0].name = "Changed".into();
        }
    });
    assert!(app.roster.waiting, "held for the pause");
    // ...then another room, with its own members, before it's over.
    change(&mut app, |state| {
        let other = state
            .rooms
            .iter()
            .find(|room| Some(&room.id) != state.selected.as_ref() && !room.direct)
            .map(|room| room.id.clone())
            .expect("another channel");
        state.selected = Some(other);
        let mut zed = state.members.iter().flatten().next().expect("members")[0].clone();
        zed.id = "zed".into();
        zed.name = "Zed".into();
        state.members = Some(Ok(Arc::new(vec![zed])));
    });
    assert_eq!(member_names(&app), ["Zed"], "the new room's, at once");
}

#[test]
fn the_member_list_says_what_its_waiting_for_or_why_its_empty() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| state.members = None);
    assert!(shows(&app, "Loading members..."));
    change(&mut app, |state| {
        state.members = Some(Ok(Arc::new(Vec::new())));
    });
    assert!(shows(&app, "No one else has joined yet."));
    assert!(!shows(&app, "Loading members..."));
}

#[test]
fn a_long_status_in_the_member_list_ends_in_an_ellipsis() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        for members in state.members.iter_mut().flatten() {
            for member in Arc::make_mut(members).iter_mut() {
                if member.name == "Riley" {
                    member.activity = Some(
                        "Out walking the dogs by the river until the rain comes back again".into(),
                    );
                }
            }
        }
    });
    app.show_roster(false);
    let right = app.window.width - 300.0;
    let mut ui = iced_test::Simulator::with_size(Default::default(), app.shell.frame, app.view());
    let cut = ui
        .find(
            |candidate: iced_test::selector::Candidate<'_>| match candidate {
                iced_test::selector::Candidate::Text {
                    content,
                    visible_bounds: Some(bounds),
                    ..
                } if bounds.x > right && content.starts_with("Out walking") => {
                    Some(content.to_owned())
                }
                _ => None,
            },
        )
        .expect("Riley's status in the member list");
    assert!(cut.ends_with('…'), "{cut:?}");
}

#[test]
fn a_note_typed_on_a_profile_is_kept_as_it_changes_without_enter() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| state.discord_user = Some("42".into()));
    let user = app
        .client
        .state()
        .members
        .iter()
        .flatten()
        .flat_map(|members| members.iter())
        .find(|member| member.name == "Riley")
        .map(|member| member.id.clone())
        .expect("Riley in the preview");
    let _ = app.open_card(user, Point::new(400.0, 200.0));
    // A Discord user's, whose notes Discord keeps.
    change(&mut app, |state| {
        state
            .profile
            .as_mut()
            .map(Arc::make_mut)
            .expect("the card")
            .profile
            .id = "77".into();
    });
    // The full profile, where the note is written.
    let _ = app.update(Message::Profile(profile::Event::Enlarge(None, false)));
    let _ = app.update(Message::Profile(profile::Event::Note(
        "met at RustConf".into(),
    )));
    // Another tab without Enter: the note went first.
    let _ = app.update(Message::Profile(profile::Event::Enlarge(
        Some(crate::profile::look::Tab::Activity),
        false,
    )));
    let state = app.client.state();
    let view = state.profile.as_ref().expect("the profile");
    assert_eq!(view.profile.note, "met at RustConf");
    // Someone else's profile starts from their own note, not that one.
    change(&mut app, |state| {
        let view = state
            .profile
            .as_mut()
            .map(Arc::make_mut)
            .expect("the profile");
        view.profile.id = "78".into();
        view.profile.note = String::new();
    });
    assert_eq!(app.profiles.note, "");
    let _ = app.update(Message::Profile(profile::Event::Enlarge(None, false)));
    let state = app.client.state();
    let view = state.profile.as_ref().expect("the profile");
    assert_eq!(
        view.profile.note, "",
        "nothing typed on them, nothing saved"
    );
}

#[test]
fn view_full_bio_shows_when_the_bio_is_taller_than_three_lines_as_laid_out() {
    let (mut app, _folder) = preview();
    let user = app
        .client
        .state()
        .members
        .iter()
        .flatten()
        .flat_map(|members| members.iter())
        .find(|member| member.name == "Riley")
        .map(|member| member.id.clone())
        .expect("Riley in the preview");
    let _ = app.open_card(user, Point::new(400.0, 200.0));
    let bio = |app: &mut App, bio: &str| {
        let bio = bio.to_owned();
        change(app, move |state| {
            state
                .profile
                .as_mut()
                .map(Arc::make_mut)
                .expect("the card")
                .profile
                .bio = bio;
        });
    };
    // Wide letters on one line: few by count, four lines as laid out.
    bio(&mut app, &"W".repeat(70));
    assert!(shows(&app, "View full bio"), "a long bio offers it");
    // Narrow ones: many by count, two lines as laid out.
    bio(&mut app, &"il ".repeat(40));
    assert!(!shows(&app, "View full bio"), "a bio that fits doesn't");
}

#[test]
fn a_hidden_member_list_keeps_no_lines_and_builds_them_again_when_shown() {
    let (mut app, _folder) = preview();
    app.show_roster(false);
    assert!(!app.roster.lines.is_empty(), "the list shows");
    let _ = app.update(Message::Members(crate::members::Event::Toggle));
    assert!(!crate::header::members_shown(&app));
    assert!(app.roster.lines.is_empty(), "hidden, its lines go");
    // The roster churns meanwhile: nothing is built.
    change(&mut app, |state| {
        for members in state.members.iter_mut().flatten() {
            let members = Arc::make_mut(members);
            let mut first = members[0].clone();
            first.id = "newcomer".into();
            first.name = "Aaron".into();
            members.insert(0, first);
        }
    });
    assert!(app.roster.lines.is_empty(), "nor while the roster changes");
    let _ = app.update(Message::Members(crate::members::Event::Toggle));
    assert!(
        app.roster.lines.iter().any(|line| matches!(
            line,
            crate::looks::MemberLine::Member(look) if look.name == "Aaron"
        )),
        "shown again, as the roster is now"
    );
}

#[test]
fn a_group_dm_lists_its_members() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let template = (*state.rooms[0]).clone();
        state.rooms.push(Arc::new(ChatRoom {
            id: "discord:dm:20".into(),
            name: "Riley, Sam".into(),
            direct: true,
            members: 3,
            person: None,
            category: String::new(),
            ..template
        }));
        state.navigation = Navigation::DirectMessages;
        state.selected = Some("discord:dm:20".into());
    });
    assert!(
        crate::header::members_shown(&app),
        "the group's list is open"
    );
    assert!(
        app.roster.lines.iter().any(|line| matches!(
            line,
            crate::looks::MemberLine::Member(look) if look.name == "Riley"
        )),
        "and lists its members"
    );
    assert!(shows(&app, "Riley"));
}

#[test]
fn the_member_list_counts_its_members_and_those_online_over_the_rows() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let template = (*state.rooms[0]).clone();
        state.rooms.push(Arc::new(ChatRoom {
            id: "discord:dm:20".into(),
            name: "Riley, Sam".into(),
            direct: true,
            members: 3,
            person: None,
            category: String::new(),
            ..template
        }));
        state.navigation = Navigation::DirectMessages;
        state.selected = Some("discord:dm:20".into());
        if let Some(Ok(members)) = state.members.as_mut() {
            let members = Arc::make_mut(members);
            let first = members[0].clone();
            *members = [
                ("1", Presence::Online),
                ("2", Presence::Idle),
                ("3", Presence::Offline),
            ]
            .into_iter()
            .map(|(id, presence)| backcord_core::chat::ChatMember {
                id: id.into(),
                name: format!("Person {id}"),
                presence: Some(presence),
                ..first.clone()
            })
            .collect();
        }
    });
    assert_eq!(app.client.state().member_counts(), Some((3, Some(2))));
    assert!(
        shows(&app, "Members \u{2014} 3 \u{b7} Online \u{2014} 2"),
        "the counts sit over the rows"
    );
}

#[test]
fn active_now_is_made_only_while_the_friends_screen_has_room_for_it() {
    let (mut app, _folder) = preview();
    let playing = backcord_core::chat::Activity {
        kind: backcord_core::chat::ActivityKind::Playing,
        name: "Stardew Valley".into(),
        details: None,
        state: None,
        party: None,
        party_id: None,
        application_id: Some("stardew".into()),
        buttons: Default::default(),
        session_id: None,
        joinable: false,
        start: None,
        end: None,
        large_image: None,
        large_text: None,
        small_image: None,
        small_text: None,
        url: None,
        link: None,
        emoji: None,
    };
    change(&mut app, |state| {
        let mut ann = friend("1", "Ann", Presence::Online);
        ann.activities = Arc::from([playing]);
        state.friends = vec![ann];
    });
    let width = |app: &mut App, width: f32| {
        let size = iced::Size::new(width, app.shell.frame.height);
        let _ = app.update(Message::Shell(crate::shell::Event::Resized(size)));
    };
    width(&mut app, 1500.0);
    dm_screen(&mut app, DmScreen::Friends);
    assert!(!app.active_now.is_empty(), "wide, Ann's card is made");
    width(&mut app, 1100.0);
    assert!(app.active_now.is_empty(), "too narrow to show, none is");
    assert!(!crate::active_now::active_now_minutes(&app));
    width(&mut app, 1500.0);
    assert!(!app.active_now.is_empty(), "wide again");
    // Zoomed in, the window has fewer units of room; zoomed back out, its
    // cards are made in the same step, not left out until a resize.
    let size = iced::Size::new(1500.0, 1000.0);
    let _ = app.update(Message::Shell(crate::shell::Event::Resized(size)));
    while app.window.width >= 1000.0 {
        let _ = app.zoom_step(backcord_core::zoom::Step::In);
    }
    assert!(app.active_now.is_empty(), "zoomed in, too narrow");
    let _ = app.zoom_step(backcord_core::zoom::Step::Reset);
    assert!(!app.active_now.is_empty(), "back at 100%, Ann's card");
}

#[test]
fn a_member_clicked_in_the_list_shows_their_card_until_a_click_outside() {
    let (mut app, _folder) = preview();
    // The last "Riley" is the member list's: the timeline comes before it.
    interact(&mut app, |ui| {
        let line = last(ui, "Riley");
        ui.point_at(line);
        ui.simulate(click());
    });
    let view = app.client.state().profile.as_ref().expect("the profile");
    assert_eq!(view.profile.name, "Riley");
    assert_eq!(
        app.profiles.card.as_ref().expect("the card").user,
        view.profile.id
    );
    // Their name on the card itself: the timeline and the list show it too.
    {
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            app.window,
            crate::profile::card_view(app.ctx()).expect("the card"),
        );
        assert!(ui.find("Riley").is_ok(), "on the card");
    }
    interact(&mut app, |ui| {
        ui.point_at(Point::new(500.0, 300.0));
        ui.simulate(click());
    });
    assert!(app.profiles.card.is_none());
    assert!(app.client.state().profile.is_none());
}

/// Riley, a friend, in Co-op crew's Party voice channel, with the window
/// wide enough for Active Now, on the Friends screen.
fn riley_in_party(app: &mut App) {
    change(app, |state| {
        state.friends = vec![friend("riley", "Riley", Presence::Online)];
        let party = state
            .rooms
            .iter_mut()
            .find(|room| room.id == "party-voice")
            .expect("the preview's Party");
        Arc::make_mut(party).people = vec![backcord_core::chat::VoicePerson {
            id: "riley".into(),
            name: "Riley".into(),
            ..Default::default()
        }];
    });
    let size = iced::Size::new(1500.0, app.shell.frame.height);
    let _ = app.update(Message::Shell(crate::shell::Event::Resized(size)));
    dm_screen(app, DmScreen::Friends);
}

#[test]
fn a_friends_voice_channel_clicked_on_the_friends_screen_goes_to_it() {
    let (mut app, _folder) = preview();
    riley_in_party(&mut app);
    interact(&mut app, |ui| {
        ui.click("Party — Co-op crew")
            .expect("Riley's voice channel");
    });
    let state = app.client.state();
    assert_eq!(state.navigation, Navigation::Server("coop".into()));
    assert_eq!(state.selected.as_deref(), Some("party-voice"));
}

/// Friends in Voice, off unless turned on: the friends list's In Voice,
/// with how many friends are in voice, lists each with the channel and
/// server, and a click joins them.
#[test]
fn friends_in_voice_lists_the_friends_in_voice_and_joins_them() {
    let (mut app, _folder) = preview();
    riley_in_party(&mut app);
    assert!(!shows(&app, "In Voice (1)"), "off unless turned on");
    app.layout.prefs.friends_in_voice = Some(true);
    assert!(shows(&app, "In Voice (1)"));
    interact(&mut app, |ui| {
        ui.click("In Voice (1)").expect("the button");
    });
    assert_eq!(menu_rows(&app), ["Riley"]);
    let row = &app.win.menu.as_ref().expect("its menu").rows[0];
    assert_eq!(row.subtitle.as_deref(), Some("Party — Co-op crew"));
    assert!(!row.disabled);
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(0)));
    let voice = &app.client.state().voice;
    assert_eq!(voice.room.as_deref(), Some("party-voice"), "joined");
    // In that call, her row can't join it again.
    assert!(friends::in_voice(&app)[0].disabled);
}

#[test]
fn a_voice_row_of_an_active_now_card_goes_to_its_channel() {
    let (mut app, _folder) = preview();
    riley_in_party(&mut app);
    assert!(!app.active_now.is_empty(), "Riley's card");
    interact(&mut app, |ui| {
        ui.click("Party").expect("the card's voice row");
    });
    let state = app.client.state();
    assert_eq!(state.navigation, Navigation::Server("coop".into()));
    assert_eq!(state.selected.as_deref(), Some("party-voice"));
}

#[test]
fn a_message_requests_time_today_follows_the_12_hour_clock() {
    let (mut app, _folder) = preview();
    app.layout.prefs.twelve_hour_clock = true;
    let now = backcord_core::clock::now_ms();
    change(&mut app, |state| {
        state.friend_requests = vec![FriendRequest {
            id: "10".into(),
            name: "Lena".into(),
            username: None,
            avatar: None,
            incoming: true,
            spam: false,
            since: None,
        }];
        let template = (*state.rooms[0]).clone();
        state.rooms.push(Arc::new(ChatRoom {
            id: "discord:dm:10".into(),
            name: "Lena".into(),
            direct: true,
            request: true,
            person: Some("10".into()),
            category: discord::REQUESTS.into(),
            preview: Some(Box::new(RequestPreview {
                text: "Hi from Lena".into(),
                at: now,
                own: false,
            })),
            ..template
        }));
    });
    dm_screen(&mut app, DmScreen::Requests);
    let seconds = now / 1000;
    let twelve = backcord_core::clock::time_on(seconds, true);
    assert!(shows(&app, &twelve), "{twelve}");
    assert!(!shows(&app, &backcord_core::clock::time_on(seconds, false)));
}

#[test]
fn the_full_profiles_tab_is_settled_as_it_opens() {
    let (mut app, _folder) = preview();
    let user = app
        .client
        .state()
        .members
        .iter()
        .flatten()
        .flat_map(|members| members.iter())
        .find(|member| member.name == "Riley")
        .map(|member| member.id.clone())
        .expect("Riley in the preview");
    app.client
        .dispatch(Action::ShowProfile { user, large: true });
    fn profile(
        state: &mut backcord_core::application::AppState,
    ) -> &mut backcord_core::chat::Profile {
        &mut state
            .profile
            .as_mut()
            .map(Arc::make_mut)
            .expect("the profile")
            .profile
    }
    // A Discord user's, with no board yet.
    change(&mut app, |state| profile(state).id = "77".into());
    assert!(shows(&app, "Activity") && !shows(&app, "Board"));
    // Their board comes with Discord's answer while Activity shows.
    change(&mut app, |state| {
        profile(state).widgets = vec![backcord_core::chat::ProfileWidget {
            title: "Favourite Games".into(),
            application: None,
            games: Vec::new(),
            lists_games: true,
        }];
    });
    assert!(shows(&app, "Board"), "the Board's tab comes");
    assert!(!shows(&app, "Favourite Games"), "Activity stays shown");
    let _ = app.update(Message::Profile(profile::Event::Tab(
        crate::profile::look::Tab::Board,
    )));
    assert!(shows(&app, "Favourite Games"));
}

#[test]
fn a_styled_name_on_the_card_opens_the_full_profile() {
    let (mut app, _folder) = preview();
    let user = app
        .client
        .state()
        .members
        .iter()
        .flatten()
        .flat_map(|members| members.iter())
        .find(|member| member.name == "Riley")
        .map(|member| member.id.clone())
        .expect("Riley in the preview");
    let _ = app.open_card(user, Point::new(400.0, 200.0));
    // Where the card's name is, drawn plain.
    let at = {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        last(&mut ui, "Riley")
    };
    change(&mut app, |state| {
        state
            .profile
            .as_mut()
            .map(Arc::make_mut)
            .expect("the card")
            .profile
            .style = Some(Arc::new(backcord_core::chat::NameStyle::new(
            1,
            0,
            &[0xff0000],
        )));
    });
    interact(&mut app, |ui| {
        ui.point_at(at);
        ui.simulate(click());
    });
    let view = app.client.state().profile.as_ref().expect("a profile");
    assert!(view.large, "the full profile");
}

/// Riley's id: someone in the preview's member list.
fn riley(app: &App) -> String {
    app.client
        .state()
        .members
        .iter()
        .flatten()
        .flat_map(|members| members.iter())
        .find(|member| member.name == "Riley")
        .map(|member| member.id.clone())
        .expect("Riley in the preview")
}

/// A press at `from`, the pointer moved to `to` and let go there.
fn drag_over(ui: &mut Simulator<'_, Message>, from: Point, to: Point) {
    use iced::mouse;
    ui.point_at(from);
    ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
        mouse::Button::Left,
    ))]);
    ui.point_at(to);
    ui.simulate([
        iced::Event::Mouse(mouse::Event::CursorMoved { position: to }),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ]);
}

/// Where the last text in view reading `text` is.
fn text_bounds(app: &App, text: &str) -> iced::Rectangle {
    let mut ui = Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let mut found = None;
    let _ = ui.find(|candidate: iced_test::selector::Candidate<'_>| {
        if let iced_test::selector::Candidate::Text {
            content,
            visible_bounds: Some(bounds),
            ..
        } = candidate
            && content == text
        {
            found = Some(bounds);
        }
        None::<()>
    });
    found.unwrap_or_else(|| panic!("{text:?} isn't in view"))
}

/// A drag across `line`, from its start to past its end, then Ctrl+C, as
/// the window runs them: the messages go to `update`, and the key, if
/// nothing in the view took it, to the window's keys. What that put on
/// the clipboard, and whether the view took the key.
fn select_and_copy(app: &mut App, line: iced::Rectangle) -> (Vec<String>, iced::event::Status) {
    let c = keyboard::Key::Character("c".into());
    let physical = key::Physical::Code(key::Code::KeyC);
    let (messages, status) = {
        let mut ui = Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        drag_over(
            &mut ui,
            Point::new(line.x + 0.5, line.center_y()),
            Point::new(line.x + line.width + 20.0, line.center_y()),
        );
        let status = ui.simulate([iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: c.clone(),
            modified_key: c.clone(),
            physical_key: physical,
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::CTRL,
            repeat: false,
            text: None,
        })])[0];
        (ui.into_messages().collect::<Vec<_>>(), status)
    };
    let mut written = Vec::new();
    for message in messages {
        written.extend(clipboard_writes(app.update(message)));
    }
    if status == iced::event::Status::Ignored {
        written.extend(clipboard_writes(app.update(Message::Pressed(
            c,
            keyboard::Modifiers::CTRL,
            physical,
            None,
        ))));
    }
    (written, status)
}

/// What a task the window's update returned writes to the clipboard.
fn clipboard_writes(task: iced::Task<Message>) -> Vec<String> {
    use iced::futures::StreamExt;
    let Some(mut actions) = iced_runtime::task::into_stream(task) else {
        return Vec::new();
    };
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let mut written = Vec::new();
    while let std::task::Poll::Ready(Some(action)) = actions.poll_next_unpin(&mut cx) {
        if let iced_runtime::Action::Clipboard(iced_runtime::clipboard::Action::Write {
            contents,
            ..
        }) = action
        {
            written.push(contents);
        }
    }
    written
}

#[test]
fn a_cards_username_selects_and_ctrl_c_copies_it_not_the_timelines_selection() {
    let (mut app, _folder) = preview();
    // Riley's message selected in the timeline first: a press on it, then
    // a drag along it once the window knows a selection is being made.
    let body = {
        let mut ui = Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        ui.find(RILEYS)
            .expect("Riley's message")
            .visible_bounds()
            .expect("in view")
    };
    interact(&mut app, |ui| {
        ui.point_at(Point::new(body.x + 1.0, body.center_y()));
        ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
            iced::mouse::Button::Left,
        ))]);
    });
    interact(&mut app, |ui| {
        let end = Point::new(body.x + body.width - 1.0, body.center_y());
        ui.point_at(end);
        ui.simulate([
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: end }),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
        ]);
    });
    assert!(
        crate::timeline::selection::copied_selection(&app).is_some(),
        "the timeline has a selection"
    );
    let _ = app.open_card(riley(&app), Point::new(400.0, 200.0));
    change(&mut app, |state| {
        let profile = &mut state
            .profile
            .as_mut()
            .map(Arc::make_mut)
            .expect("the card")
            .profile;
        profile.handle = "riley.dev".into();
        profile.pronouns = "they/them".into();
    });
    let line = text_bounds(&app, "riley.dev \u{2022}");
    let (copied, status) = select_and_copy(&mut app, line);
    assert_eq!(copied, ["riley.dev \u{2022}"]);
    assert_eq!(
        status,
        iced::event::Status::Captured,
        "the card's selection takes Ctrl+C"
    );
    assert!(app.profiles.card.is_some(), "the card stays open");
    assert!(
        crate::timeline::selection::copied_selection(&app).is_none(),
        "one thing is selected at a time"
    );
}

/// A press at `from`, then, once the window knows a selection is being
/// made, the pointer dragged to `to` and let go, as in the timeline.
fn drag_through(app: &mut App, from: Point, to: Point) {
    use iced::mouse;
    interact(app, |ui| {
        ui.point_at(from);
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))]);
    });
    interact(app, |ui| {
        ui.point_at(to);
        ui.simulate([
            iced::Event::Mouse(mouse::Event::CursorMoved { position: to }),
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ]);
    });
}

/// The line of text at `bounds` selected from its start to its end.
fn select_line(app: &mut App, bounds: iced::Rectangle) {
    drag_through(
        app,
        Point::new(bounds.x + 0.5, bounds.center_y()),
        Point::new(bounds.x + bounds.width - 1.0, bounds.center_y()),
    );
}

/// Ctrl+C that nothing in the view took, to the window's keys: what it
/// put on the clipboard.
fn ctrl_c(app: &mut App) -> Vec<String> {
    let c = keyboard::Key::Character("c".into());
    let physical = key::Physical::Code(key::Code::KeyC);
    clipboard_writes(app.update(Message::Pressed(
        c,
        keyboard::Modifiers::CTRL,
        physical,
        None,
    )))
}

#[test]
fn a_bio_selects_as_message_text_does_and_ctrl_c_or_its_menu_copies_it() {
    use iced::mouse;
    let (mut app, _folder) = preview();
    let _ = app.open_card(riley(&app), Point::new(400.0, 200.0));
    change(&mut app, |state| {
        let profile = &mut state
            .profile
            .as_mut()
            .map(Arc::make_mut)
            .expect("the card")
            .profile;
        profile.bio = "Plays **bass** \u{1f3b8}\nhttps://example.com/band".into();
    });
    // Its formatting and link shown, the selection copies their words.
    let words = "Plays bass \u{1f3b8}\nhttps://example.com/band";
    let bio = text_bounds(&app, words);
    let (first, second) = (bio.y + bio.height * 0.25, bio.y + bio.height * 0.75);
    // A press at its start, then a drag to the end of its last line once
    // the window knows a selection is being made, as in the timeline.
    drag_through(
        &mut app,
        Point::new(bio.x + 0.5, first),
        Point::new(bio.x + bio.width - 1.0, second),
    );
    assert!(!app.timeline.selecting, "letting go ends the drag");
    assert_eq!(ctrl_c(&mut app), [words]);
    // A right click on its link: Copy, Copy Text, then the link's own.
    interact(&mut app, |ui| {
        ui.point_at(Point::new(bio.x + 4.0, second));
        ui.simulate([
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Right)),
        ]);
    });
    assert_eq!(
        menu_rows(&app),
        ["Copy", "Copy Text", "Copy Link", "Open Link"]
    );
    let copy = app.update(Message::Menu(crate::menus::Event::Choose(0)));
    assert_eq!(clipboard_writes(copy), [words]);
    assert!(app.profiles.card.is_some(), "the card stays open");
    // A press on its blank space clears the selection: Copy Text is left.
    interact(&mut app, |ui| {
        ui.point_at(Point::new(
            bio.x + bio.width - 1.0,
            bio.y + bio.height + 2.0,
        ));
        ui.simulate(click());
    });
    assert!(crate::timeline::selection::copied_selection(&app).is_none());
    interact(&mut app, |ui| {
        ui.point_at(Point::new(bio.x + bio.width - 1.0, first));
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Right,
        ))]);
    });
    assert_eq!(menu_rows(&app), ["Copy Text"]);
    let copy = app.update(Message::Menu(crate::menus::Event::Choose(0)));
    assert_eq!(clipboard_writes(copy), [words]);
}

#[test]
fn a_bios_selection_goes_with_its_profile() {
    let (mut app, _folder) = preview();
    let _ = app.open_card(riley(&app), Point::new(400.0, 200.0));
    change(&mut app, |state| {
        let profile = &mut state
            .profile
            .as_mut()
            .map(Arc::make_mut)
            .expect("the card")
            .profile;
        profile.bio = "Here for the music".into();
    });
    let bio = text_bounds(&app, "Here for the music");
    select_line(&mut app, bio);
    assert_eq!(
        crate::timeline::selection::copied_selection(&app).as_deref(),
        Some("Here for the music")
    );
    let _ = app.update(Message::Profile(profile::Event::Close));
    assert!(
        app.timeline.selection.is_none(),
        "nothing hidden is left selected to copy"
    );
}

#[test]
fn the_bio_beside_a_dm_and_on_the_full_profile_selects_and_copies() {
    let (mut app, _folder) = preview();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    assert!(crate::profile::panel_shown(&app));
    change(&mut app, |state| {
        Arc::make_mut(state.panel_profile.as_mut().expect("the panel"))
            .profile
            .bio = "Docked and *selectable*".into();
    });
    let bio = text_bounds(&app, "Docked and selectable");
    select_line(&mut app, bio);
    assert_eq!(ctrl_c(&mut app), ["Docked and selectable"]);
    // The full profile, from the panel: its own bio selects.
    let _ = app.update(Message::Profile(profile::Event::Enlarge(None, true)));
    change(&mut app, |state| {
        Arc::make_mut(state.profile.as_mut().expect("the full profile"))
            .profile
            .bio = "In full".into();
    });
    assert!(shows(&app, "In full"));
    let bio = text_bounds(&app, "In full");
    select_line(&mut app, bio);
    assert_eq!(ctrl_c(&mut app), ["In full"]);
}

#[test]
fn a_right_click_on_a_cards_selected_username_offers_copy() {
    let (mut app, _folder) = preview();
    let _ = app.open_card(riley(&app), Point::new(400.0, 200.0));
    change(&mut app, |state| {
        let profile = &mut state
            .profile
            .as_mut()
            .map(Arc::make_mut)
            .expect("the card")
            .profile;
        profile.handle = "riley.dev".into();
    });
    let line = text_bounds(&app, "riley.dev");
    interact(&mut app, |ui| {
        drag_over(
            ui,
            Point::new(line.x + 0.5, line.center_y()),
            Point::new(line.x + line.width + 20.0, line.center_y()),
        );
        ui.point_at(line.center());
        ui.simulate([iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
            iced::mouse::Button::Right,
        ))]);
    });
    assert_eq!(menu_rows(&app), ["Copy"]);
    let copy = app.update(Message::Menu(crate::menus::Event::Choose(0)));
    assert_eq!(clipboard_writes(copy), ["riley.dev"]);
}

#[test]
fn a_full_profiles_plain_name_selects_and_a_styled_one_doesnt() {
    let (mut app, _folder) = preview();
    let _ = app.open_card(riley(&app), Point::new(400.0, 200.0));
    let _ = app.update(Message::Profile(profile::Event::Enlarge(None, false)));
    assert!(app.client.state().profile.as_ref().expect("open").large);
    let name = text_bounds(&app, "Riley");
    let (copied, _) = select_and_copy(&mut app, name);
    assert_eq!(copied, ["Riley"]);
    change(&mut app, |state| {
        state
            .profile
            .as_mut()
            .map(Arc::make_mut)
            .expect("the full profile")
            .profile
            .style = Some(Arc::new(backcord_core::chat::NameStyle::new(
            1,
            0,
            &[0xff0000],
        )));
    });
    // In its style the name is a picture: the same drag selects nothing.
    let (copied, status) = select_and_copy(&mut app, name);
    assert!(copied.is_empty(), "{copied:?}");
    assert_eq!(status, iced::event::Status::Ignored);
}

/// Appearance's profile card blur: the card frosts what's behind it with
/// its own glass, over grounds as see-through as the menus', and shows
/// nothing of it at 0.
#[test]
fn the_profile_card_blur_frosts_what_is_behind_the_card() {
    use backcord_iced_kit::widgets::frost::{Glass, set_profile_glass};
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| {
        let line = last(ui, "Riley");
        ui.point_at(line);
        ui.simulate(click());
    });
    assert!(app.profiles.card.is_some(), "Riley's card");
    let backdrop = |event| Message::Backdrop(event);
    let _ = app.update(backdrop(crate::backdrop::Event::MenuOpacity(50, true)));
    // Magenta glass, so the window's byte order doesn't matter.
    let (side, window) = (8u32, app.window);
    let magenta: Vec<u8> = (0..side * side).flat_map(|_| [255, 0, 255, 255]).collect();
    set_profile_glass(Some((
        Arc::new(Glass {
            pixels: Arc::new(magenta),
            width: side,
            height: side,
            generation: 1,
        }),
        iced::Rectangle::new(Point::ORIGIN, iced::Size::new(side as f32, side as f32)),
        window,
    )));
    // As the window draws what opens over it: in the menus' theme.
    app.solid_look.set(true);
    let frosted = |app: &App| {
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            app.window,
            crate::profile::card_view(app.ctx()).expect("the card"),
        );
        // Drawn twice, as the window draws frame after frame: the glass's
        // cut is made in the first.
        let _ = super::drawn(&mut ui);
        let (_, _, rgba) = super::drawn(&mut ui);
        rgba.chunks(4)
            .filter(|pixel| pixel[0].min(pixel[2]) > pixel[1].saturating_add(40))
            .count()
    };
    assert_eq!(frosted(&app), 0, "no blur, no glass");
    let _ = app.update(backdrop(crate::backdrop::Event::ProfileBlur(40, true)));
    assert_eq!(app.layout.prefs.profile_blur, Some(40));
    assert!(frosted(&app) > 1000, "the glass under the card");
    set_profile_glass(None);
}

/// The server's #general open, Alice's Mods over Helpers and Artists,
/// managing roles when `manage`, and Eve's profile as Discord gave it: a
/// member there with Helpers, her avatar and banner on Discord's CDN.
fn eves_profile(manage: bool) -> (App, tempfile::TempDir) {
    use backcord_core::{
        application::ProfileView,
        backcord_discord::ready::permission,
        chat::{Profile, ProfileRole},
    };
    let bits = if manage { permission::MANAGE_ROLES } else { 0 };
    let (mut app, folder) = super::server::discord_server(0, |server, marks| {
        server.put_role(
            &serde_json::json!({"id": "20", "name": "Mods", "position": 3,
            "permissions": bits.to_string()}),
        );
        server.put_role(
            &serde_json::json!({"id": "30", "name": "Helpers", "position": 2,
            "permissions": "0"}),
        );
        server.put_role(
            &serde_json::json!({"id": "40", "name": "Artists", "position": 1,
            "permissions": "0", "color": 0x3498db}),
        );
        marks.roles = vec!["20".into()];
    });
    app.client.app.state.selected = Some("discord:10:11".into());
    let _ = app.open_card("50".into(), Point::new(400.0, 200.0));
    change(&mut app, |state| {
        state.profile = Some(Arc::new(ProfileView {
            profile: Profile {
                id: "50".into(),
                name: "Eve".into(),
                avatar: Some("https://cdn.discordapp.com/avatars/50/abc.webp?size=80".into()),
                banner: Some("https://cdn.discordapp.com/banners/50/a_def.png?size=600".into()),
                joined: Some("Nov 5, 2026".into()),
                roles: vec![ProfileRole {
                    id: "30".into(),
                    name: "Helpers".into(),
                    color: None,
                }],
                ..Default::default()
            },
            ..Default::default()
        }));
    });
    (app, folder)
}

fn role_change(app: &App) -> Option<(String, bool)> {
    use backcord_core::chat::{Command, DiscordCommand, MemberChange};
    app.client.sent.iter().find_map(|command| match command {
        Command::Discord(DiscordCommand::Member {
            user,
            change: MemberChange::Role { role, add },
            ..
        }) if user == "50" => Some((role.clone(), *add)),
        _ => None,
    })
}

fn profile_roles(app: &App) -> Vec<String> {
    let view = app.client.state().profile.as_ref().expect("her profile");
    view.profile
        .roles
        .iter()
        .map(|role| role.name.clone())
        .collect()
}

#[test]
fn roles_are_given_and_taken_from_the_profile() {
    let (mut app, _folder) = eves_profile(true);
    assert!(shows(&app, "Helpers"));
    // Her X on Helpers takes it away, and the card shows it gone at once.
    app.client.sent.clear();
    let _ = app.update(Message::Profile(profile::Event::RemoveRole(
        "50".into(),
        "30".into(),
    )));
    let _ = app.sync();
    assert_eq!(role_change(&app), Some(("30".into(), false)));
    assert!(profile_roles(&app).is_empty());
    // The "+" offers what Alice may give, below her own Mods.
    let _ = app.update(Message::Profile(profile::Event::AddRole("50".into())));
    assert_eq!(menu_rows(&app), ["Helpers", "Artists"]);
    app.client.sent.clear();
    let _ = app.update(Message::Menu(crate::menus::Event::Choose(1)));
    let _ = app.sync();
    assert_eq!(role_change(&app), Some(("40".into(), true)));
    assert_eq!(profile_roles(&app), ["Artists"]);
    assert!(shows(&app, "Artists"));
}

#[test]
fn without_manage_roles_the_profile_gives_and_takes_none() {
    let (mut app, _folder) = eves_profile(false);
    assert!(shows(&app, "Helpers"));
    app.client.sent.clear();
    let _ = app.update(Message::Profile(profile::Event::RemoveRole(
        "50".into(),
        "30".into(),
    )));
    assert_eq!(role_change(&app), None);
    assert_eq!(profile_roles(&app), ["Helpers"]);
    let _ = app.update(Message::Profile(profile::Event::AddRole("50".into())));
    assert!(app.win.menu.is_none());
}

#[test]
fn the_profile_shows_the_voice_channel_they_are_in_with_join_or_open() {
    let (mut app, _folder) = eves_profile(false);
    assert!(!shows(&app, "In voice"));
    let lounge = "discord:10:14";
    change(&mut app, |state| {
        let room = state
            .rooms
            .iter_mut()
            .find(|room| room.id == lounge)
            .expect("the Lounge");
        Arc::make_mut(room).people = vec![backcord_core::chat::VoicePerson {
            id: "50".into(),
            name: "Eve".into(),
            ..Default::default()
        }];
    });
    assert!(shows(&app, "In voice"));
    assert!(shows(&app, "Lounge"));
    let messages: Vec<Message> = {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        ui.click("Join Voice").expect("Join Voice");
        ui.into_messages().collect()
    };
    assert!(
        messages.iter().any(|message| matches!(
            message,
            Message::Call(crate::call::Event::Join(room)) if room == lounge
        )),
        "joins the Lounge"
    );
    // Its chat and who is in it show without joining.
    let messages: Vec<Message> = {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        ui.click("Preview voice channel without joining")
            .expect("the preview link");
        ui.into_messages().collect()
    };
    assert!(
        messages.iter().any(|message| matches!(
            message,
            Message::Side(crate::sidebar::Event::OpenChat(room)) if room == lounge
        )),
        "opens the Lounge's chat"
    );
    // Inside the call already, it opens it.
    change(&mut app, |state| state.voice.room = Some(lounge.into()));
    assert!(!shows(&app, "Preview voice channel without joining"));
    assert!(shows(&app, "Open Voice"));
    assert!(!shows(&app, "Join Voice"));
}

#[test]
fn a_discord_users_menu_copies_their_profile_avatar_and_banner_links() {
    use backcord_core::application::MenuChoice;
    let (mut app, _folder) = eves_profile(false);
    let links = person_menu::copy_links(app.client.state(), "50");
    assert_eq!(
        links,
        [
            (
                MenuChoice::CopyProfileLink,
                "https://discord.com/users/50".to_owned()
            ),
            (
                MenuChoice::CopyAvatarLink,
                "https://cdn.discordapp.com/avatars/50/abc.png?size=4096".to_owned()
            ),
            (
                MenuChoice::CopyBannerLink,
                "https://cdn.discordapp.com/banners/50/a_def.gif?size=4096".to_owned()
            ),
            // Copy Anything's, on until turned off.
            (MenuChoice::CopyName, "Eve".to_owned()),
            (MenuChoice::CopyMention, "<@50>".to_owned()),
        ]
    );
    let _ = person_menu::open_person_menu(
        &mut app,
        "50",
        Point::new(300.0, 200.0),
        person_menu::PROFILE_OVERFLOW,
    );
    crate::menu_folds::unfold_all(&mut app);
    let rows = menu_rows(&app);
    for label in [
        "Copy Profile Link",
        "Copy Avatar Image Link",
        "Copy Banner Image Link",
    ] {
        assert!(rows.iter().any(|row| row == label), "{label} in {rows:?}");
    }
    // A Matrix person has none of them.
    assert!(person_menu::copy_links(app.client.state(), "@eve:test").is_empty());
}

#[test]
fn a_dm_with_someone_blocked_offers_unblock_in_the_composers_place() {
    use backcord_core::{chat::Blocked, network::Network};
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let template = (*state.rooms[0]).clone();
        state.discord_online = true;
        state.rooms.push(Arc::new(ChatRoom {
            id: "discord:dm:20".into(),
            network: Network::Discord,
            name: "Mallory".into(),
            direct: true,
            person: Some("20".into()),
            ..template
        }));
        state.selected = Some("discord:dm:20".into());
    });
    let words = "You cannot send messages to a user you have blocked.";
    assert!(!shows(&app, words));
    change(&mut app, |state| {
        state.discord_blocked.push(Blocked {
            id: "20".into(),
            name: "Mallory".into(),
            username: None,
            avatar: None,
        });
    });
    assert!(shows(&app, words));
    assert!(shows(&app, "Unblock"));
    let room = app.client.state().selected_room().cloned().expect("the DM");
    assert!(!app.client.state().writable(&room));
}

/// Member Since's two dates, too long together for the panel beside a DM,
/// wrap whole: the server's goes under the account's, each date on one
/// line, and none passes the panel's edge at any window size.
#[test]
fn member_since_wraps_its_dates_whole_inside_the_panel() {
    use iced_test::selector::Candidate;
    const ACCOUNT: &str = "September 3, 2026";
    const SERVER: &str = "September 10, 2026";
    let (mut app, _folder) = preview();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    assert!(crate::profile::panel_shown(&app));
    change(&mut app, |state| {
        let view = Arc::make_mut(state.panel_profile.as_mut().expect("the panel"));
        view.profile.created = Some(ACCOUNT.into());
        view.profile.joined = Some(SERVER.into());
        // 2026-09-10, in milliseconds: Better Joined Date's days after it.
        view.profile.joined_at = Some(1_789_000_000_000);
        view.profile.server_name = "Server".into();
    });
    for (width, height) in [(1120.0, 760.0), (900.0, 560.0), (1600.0, 1000.0)] {
        app.shell.frame = iced::Size::new(width, height);
        app.window = app.shell.frame;
        let at = format!("{width} by {height}");
        let mut ui = Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let mut found = std::collections::HashMap::new();
        let _ = ui.find(|candidate: Candidate<'_>| {
            if let Candidate::Text {
                content, bounds, ..
            } = candidate
                && (content == ACCOUNT || content == SERVER)
            {
                found.insert(content.to_owned(), bounds);
            }
            None::<()>
        });
        let date = |words: &str| {
            *found
                .get(words)
                .unwrap_or_else(|| panic!("{at}: no {words:?} in {found:?}"))
        };
        let (account, server) = (date(ACCOUNT), date(SERVER));
        let panel = width - crate::profile::PANEL_WIDTH;
        for bounds in [account, server] {
            assert!(
                bounds.x >= panel - 0.5 && bounds.x + bounds.width <= width + 0.5,
                "{at}: {bounds:?} passes the panel's edge"
            );
            assert!(bounds.height < 24.0, "{at}: {bounds:?} on one line");
        }
        assert!(
            server.y > account.y + account.height - 0.5,
            "{at}: the server's date {server:?} under the account's {account:?}"
        );
    }
}
