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

/// I Remember You's dialog read its file on the window's thread at each look
/// at it: it opens at once, and lists them as they come.
#[test]
fn i_remember_yous_dialog_waits_for_its_file_beside_the_window() {
    use crate::settings::{Event, Extra, Section};
    use backcord_core::backcord_discord::people_plus::{Memory, Remembered};
    let (mut app, _folder) = preview();
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(&mut app);
    let kept = || {
        let person = Remembered {
            name: "Marta Remembered".into(),
            ..Remembered::default()
        };
        std::sync::Arc::new(Memory {
            people: [("77".to_owned(), person)].into(),
            ..Memory::default()
        })
    };
    let settings = |app: &mut App, event| {
        let _ = app.update(Message::Settings(event));
    };
    settings(&mut app, Event::Open(Section::Extras));
    settings(&mut app, Event::Extra(Some(Extra::RememberYou)));
    assert!(shows(&app, "Reading…"));
    settings(&mut app, Event::Remembered(kept()));
    assert!(shows(&app, "PEOPLE: 1"));
    assert!(!shows(&app, "Reading…"));
    // Come once it's closed, they aren't taken for the next opening's.
    settings(&mut app, Event::Extra(None));
    settings(&mut app, Event::Remembered(kept()));
    settings(&mut app, Event::Extra(Some(Extra::RememberYou)));
    assert!(shows(&app, "Reading…"));
}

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

/// A friend link still being made as another account is switched to never
/// shows as that one's, nor ends the wait for its own.
#[test]
fn a_friend_link_made_late_isnt_the_next_accounts() {
    let made = |code: &str| {
        Ok(backcord_core::friend_link::Link {
            url: format!("https://discord.gg/{code}"),
            expires: None,
            uses_left: None,
        })
    };
    let (mut app, _folder) = preview();
    app.client.app.state.discord_user = Some("1".into());
    friends::friends_sync(&mut app);
    // The tasks aren't run: nothing is asked of Discord.
    let _ = app.update(Message::Friends(friends::Event::MakeLink));
    let first = app.friends.link_ask;
    assert!(app.friends.link_busy);
    app.client.app.state.discord_user = Some("2".into());
    friends::friends_sync(&mut app);
    assert!(!app.friends.link_busy, "the next account can make its own");
    let _ = app.update(Message::Friends(friends::Event::LinkMade(
        first,
        made("first"),
    )));
    assert!(app.friends.link.is_none());
    let _ = app.update(Message::Friends(friends::Event::MakeLink));
    let second = app.friends.link_ask;
    let _ = app.update(Message::Friends(friends::Event::LinkMade(
        first,
        made("first"),
    )));
    assert!(app.friends.link.is_none());
    assert!(app.friends.link_busy, "its own is still being made");
    let _ = app.update(Message::Friends(friends::Event::LinkMade(
        second,
        made("second"),
    )));
    assert_eq!(app.friends.link, Some(made("second")));
    assert!(!app.friends.link_busy);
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

/// A search finds friends in a folded section, which folds again after it.
#[test]
fn a_friend_search_looks_in_folded_sections() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.friends = vec![
            friend("1", "Quill", Presence::Online),
            friend("2", "Zephyr", Presence::Online),
        ];
    });
    dm_screen(&mut app, DmScreen::Friends);
    let _ = app.update(Message::Friends(friends::Event::Fold("rest".into())));
    assert!(!shows(&app, "Quill"), "folded away");
    let _ = app.update(Message::Friends(friends::Event::Filter("quill".into())));
    assert!(shows(&app, "Quill"));
    assert!(!shows(&app, "Zephyr"));
    let _ = app.update(Message::Friends(friends::Event::Filter(String::new())));
    assert!(!shows(&app, "Quill"), "folded again");
}

/// The friends list's lines are made once and kept while nothing they're
/// made from changes, however many times the window's view is built; each of
/// those things makes them once more, and what shows is always the new list.
#[test]
fn the_friends_list_is_made_again_only_as_something_in_it_changes() {
    use crate::friends::sections::{FriendGroup, Grouping};
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.friends = vec![
            friend("1", "Ann", Presence::Online),
            friend("2", "Bea", Presence::Online),
            friend("3", "Cy", Presence::Offline),
        ];
        state.friends[0].since = Some(1);
        state.friends[1].since = Some(2);
    });
    dm_screen(&mut app, DmScreen::Friends);
    assert!(shows(&app, "Online \u{2014} 2"));
    let start = app.friends.lines.made.get();
    for _ in 0..10 {
        drop(app.view());
        drop(friends::friends_pictures(&app));
        let _ = app.update(Message::Nothing);
    }
    assert_eq!(app.friends.lines.made.get(), start, "nothing changed");
    // One change, seen by two views: made once more.
    let mut last = start;
    let mut once = |app: &App, what: &str| {
        drop(app.view());
        drop(app.view());
        let made = app.friends.lines.made.get();
        assert_eq!(made, last + 1, "{what}");
        last = made;
    };
    // The core's own way to say a friend's presence changed.
    app.client.app.state.friends[2].presence = Some(Presence::Idle);
    app.client.app.state.friends_moved();
    let _ = app.sync();
    once(&app, "a presence");
    assert!(shows(&app, "Online \u{2014} 3"));
    app.client.app.state.friends[2].name = "Dora".into();
    app.client.app.state.people_changed();
    let _ = app.sync();
    once(&app, "a name");
    assert!(shows(&app, "Dora") && !shows(&app, "Cy"));
    app.friends.all = true;
    once(&app, "the tab");
    assert!(shows(&app, "All Friends \u{2014} 3"));
    app.friends.filter = "a".into();
    once(&app, "the search");
    app.friends.filter.clear();
    once(&app, "the search cleared");
    {
        let _italian = backcord_iced_kit::i18n::italian_here();
        once(&app, "the language");
        assert!(shows(&app, "Tutti gli amici \u{2014} 3"));
    }
    once(&app, "the language again");
    app.layout.friends_list.groups.push(FriendGroup {
        id: "g".into(),
        name: "Raid".into(),
        users: vec!["2".into()],
    });
    once(&app, "a group");
    assert!(shows(&app, "Raid \u{2014} 1"));
    let _ = app.update(Message::Friends(friends::Event::Fold("group:g".into())));
    once(&app, "a section folded");
    assert!(!shows(&app, "Bea"));
    app.layout.friends_list.groups.clear();
    once(&app, "the group gone");
    app.layout.friends_list.grouping = Grouping::Game;
    once(&app, "the order");
    app.layout.friends_list.group_voice = true;
    once(&app, "Group Friends in Voice");
    // Someone joins a voice channel, and leaves it.
    let in_voice = |app: &mut App, people: Vec<backcord_core::chat::VoicePerson>| {
        let state = &mut app.client.app.state;
        let room = state.rooms.iter_mut().find(|room| room.id == "party-voice");
        Arc::make_mut(room.expect("the voice channel")).people = people;
        state.list_changes += 1;
        let _ = app.sync();
    };
    let ann = backcord_core::chat::VoicePerson {
        id: "1".into(),
        name: "Ann".into(),
        ..Default::default()
    };
    in_voice(&mut app, vec![ann]);
    once(&app, "a voice channel joined");
    assert!(shows(&app, "Party \u{2014} Co-op crew \u{2014} 1"));
    in_voice(&mut app, Vec::new());
    once(&app, "a voice channel left");
    assert!(!shows(&app, "Party \u{2014} Co-op crew \u{2014} 1"));
    let by_date = crate::settings::call_rules_page::CallRules::SortFriendsByDate;
    app.layout
        .prefs
        .mp4_on
        .insert(by_date.key().to_owned(), true);
    once(&app, "Sort Friends by Date");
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

/// The requests keep the friends' tabs, which lead back to the list, and a
/// search there finds a name whatever its accents.
#[test]
fn the_requests_tabs_lead_back_to_the_friends_and_accents_dont_matter() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.friends = vec![
            friend("1", "Zoë", Presence::Online),
            friend("2", "★ Bob", Presence::Offline),
        ];
    });
    dm_screen(&mut app, DmScreen::Requests);
    interact(&mut app, |ui| {
        ui.click("All").expect("the All tab");
    });
    assert_eq!(friends::dm_screen(&app), Some(DmScreen::Friends));
    assert!(shows(&app, "All Friends \u{2014} 2"));
    let _ = app.update(Message::Friends(friends::Event::Filter("zoe".into())));
    assert!(shows(&app, "Zoë") && !shows(&app, "★ Bob"));
    let _ = app.update(Message::Friends(friends::Event::Filter("★".into())));
    assert!(shows(&app, "★ Bob") && !shows(&app, "Zoë"));
}

/// New message: a friend's box ticks them for a group DM, and they stay in
/// the list while another is searched; nobody else has one.
#[test]
fn new_message_ticks_friends_for_a_group() {
    use backcord_core::{application::NewDm, chat::Contact};
    let (mut app, _folder) = preview();
    let contact = |id: &str, name: &str| Contact {
        id: id.into(),
        name: name.into(),
        avatar: None,
        detail: String::new(),
        discord: true,
    };
    let (ann, bea) = (contact("1", "Ann"), contact("2", "Bea"));
    change(&mut app, |state| {
        state.friends = vec![
            friend("1", "Ann", Presence::Online),
            friend("2", "Bea", Presence::Online),
        ];
        state.new_dm = Some(NewDm {
            discord: vec![ann.clone(), bea.clone(), contact("9", "Stranger")],
            ..NewDm::default()
        });
    });
    assert!(shows(&app, "Tick friends to make a group DM."));
    let tick = |who: Contact| Message::Switcher(crate::switcher::Event::Tick(who, false));
    let _ = app.update(tick(contact("9", "Stranger")));
    let _ = app.update(tick(ann));
    assert!(shows(&app, "You can add 8 more friends."));
    assert!(!shows(&app, "Create Group DM"), "one alone is messaged");
    let _ = app.update(tick(bea));
    assert!(shows(&app, "Create Group DM"));
    assert!(shows(&app, "You can add 7 more friends."));
    change(&mut app, |state| {
        let new_dm = state.new_dm.as_mut().expect("open");
        new_dm.query = "st".into();
        new_dm.discord.retain(|person| person.id == "9");
    });
    assert!(
        shows(&app, "Ann") && shows(&app, "Bea"),
        "those ticked stay"
    );
}

#[test]
fn a_matrix_invitation_waits_on_the_requests() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let template = (*state.rooms[0]).clone();
        state.rooms.push(Arc::new(ChatRoom {
            id: "!club:test".into(),
            network: backcord_core::network::Network::Matrix,
            name: "Club".into(),
            direct: true,
            request: true,
            person: None,
            category: discord::REQUESTS.into(),
            preview: Some(Box::new(RequestPreview {
                text: "@bea:test".into(),
                ..Default::default()
            })),
            ..template
        }));
    });
    dm_screen(&mut app, DmScreen::Requests);
    for words in ["Club", "Invited you to join", "@bea:test"] {
        assert!(shows(&app, words), "{words}");
    }
    change(&mut app, |state| state.selected = Some("!club:test".into()));
    for words in ["You're invited to Club", "Accept", "Decline"] {
        assert!(shows(&app, words), "{words}");
    }
    assert!(!shows(&app, "Ignore"), "declining is seen");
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
                ..Default::default()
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

/// The header's toggle hides the member list everywhere, and it's as it was
/// left at the next start; where nothing lists members its shortcut changes
/// nothing.
#[test]
fn a_hidden_member_list_stays_hidden_at_the_next_start() {
    let toggle = || Message::Members(crate::members::Event::Toggle);
    let (mut app, folder) = preview();
    assert!(crate::header::members_shown(&app), "shown until hidden");
    let _ = app.update(toggle());
    assert!(!crate::header::members_shown(&app));
    assert!(crate::layout::flush(folder.path()));

    let mut app = super::start(&folder, true);
    assert!(app.header.members_available);
    assert!(!crate::header::members_shown(&app), "as it was left");
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    assert!(!app.header.members_available);
    let _ = app.update(toggle());
    assert!(
        app.layout.members_hidden,
        "a DM with one person has no list"
    );

    let mut app = super::start(&folder, true);
    let _ = app.update(toggle());
    assert!(crate::header::members_shown(&app));
    assert!(crate::layout::flush(folder.path()));
    let app = super::start(&folder, true);
    assert!(crate::header::members_shown(&app), "shown again, it stays");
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
    // Its picture and its buttons are Tab's.
    let _ = app.sync();
    for control in ["View Full Profile", "More actions"] {
        assert!(super::tabs_to(&app, control), "{control}");
    }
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
    assert_eq!(own.tabs, [Tab::Board, Tab::Activity, Tab::Wishlist]);
    assert_eq!(own.friends_since, "");

    // Someone else's wishlist shows when it's public and they're a friend or
    // share a server.
    let wishes = |id: &str, private: bool, servers: bool| {
        let mut view = view(id);
        view.profile.wishlist_place = Some(backcord_core::chat::WishlistPlace {
            id: "90".into(),
            private,
        });
        if !servers {
            view.profile.servers.clear();
        }
        look(&view).tabs.contains(&Tab::Wishlist)
    };
    assert!(wishes("8", false, true));
    assert!(!wishes("8", false, false), "a stranger's");
    assert!(!wishes("8", true, true), "a private one");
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
fn a_cards_effect_plays_as_it_opens_and_its_frame_shows() {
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
    app.layout.prefs.animate = crate::layout::Animate::Always;
    assert!(wanted(&app, "effect-still"), "its still at rest");
    assert!(wanted(&app, "effect-layer"), "it plays without the pointer");
    assert!(wanted(&app, "frame-staple"));
    app.layout.prefs.reduce_motion = Some(true);
    assert!(!wanted(&app, "effect-layer"), "Reduce motion: its still");
    app.layout.prefs.reduce_motion = None;
    app.layout.prefs.animate = crate::layout::Animate::Focused;
    app.shell.focused = false;
    assert!(!wanted(&app, "effect-layer"), "nor out of focus");
    assert!(wanted(&app, "effect-still"));
    // With effects and frames switched off, neither is asked for.
    change(&mut app, |state| {
        state.cosmetics.effects = false;
        state.cosmetics.frames = false;
    });
    assert!(!wanted(&app, "effect-still"));
    assert!(!wanted(&app, "frame-staple"));
}

/// A friend's custom status emoji is asked for by the friends list itself,
/// and an open card's decoration plays without the pointer on it.
#[test]
fn a_friends_status_emoji_and_an_open_cards_decoration_are_asked_for_moving() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        let mut ann = friend("1", "Ann", Presence::Online);
        ann.activity = Some("<a:blob:77> Out".into());
        state.friends = vec![ann];
    });
    dm_screen(&mut app, DmScreen::Friends);
    let emoji = discord::custom_emoji_picture("77", true).expect("an address");
    assert!(friends::friends_pictures(&app).contains(&emoji));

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
    let still = "https://cdn.discordapp.com/media/v1/collectibles-shop/9/static";
    change(&mut app, |state| {
        let view = state.profile.as_mut().map(Arc::make_mut).expect("open");
        view.profile.decoration = Some(still.into());
    });
    let playing = crate::looks::animated_url(still);
    let asked = |app: &App| crate::profile::profile_pictures(app.ctx()).contains(&playing);
    assert!(asked(&app), "it plays while the card is open");
    change(&mut app, |state| state.cosmetics.moving = false);
    assert!(!asked(&app), "unless decorations hold still");
}

/// The account's card plays its status's animated emoji with the pointer
/// elsewhere, and holds it still when nothing plays.
#[test]
fn the_account_cards_status_emoji_plays_at_rest() {
    let (mut app, _folder) = super::server::discord_server(0, |_, _| {});
    let party = super::animated_emoji();
    let url = discord::custom_emoji_picture("77", true).expect("an address");
    change(&mut app, |state| {
        state.online = true;
        state.custom_status = Some(backcord_core::chat::CustomStatus {
            text: "Out".into(),
            emoji: Some("blob".into()),
            emoji_id: Some("77".into()),
            emoji_animated: true,
            ..Default::default()
        });
        state.pictures.insert(url.clone(), party.clone());
    });
    assert_eq!(app.account.status.emoji.as_ref(), Some(&url));
    assert!(!app.account_pointed);
    let plays = |app: &App| {
        super::redraw(app);
        let at = Arc::as_ptr(&party) as usize;
        let keys = app.win.pictures.players.keys();
        keys.iter().any(|key| key.0 == at)
    };
    app.layout.prefs.animate = crate::layout::Animate::Always;
    assert!(plays(&app));
    app.layout.prefs.animate = crate::layout::Animate::Never;
    assert!(!plays(&app));
}

/// A moving avatar's and a decoration's moving pictures are asked for
/// wherever they show, unless they're to hold still; a server icon's once
/// it's pointed at.
#[test]
fn what_moves_asks_for_its_moving_pictures_wherever_it_shows() {
    let (mut app, _folder) = preview();
    let still = "https://cdn.discordapp.com/avatars/1/a_b.webp?size=128";
    let decoration = "https://cdn.discordapp.com/media/v1/collectibles-shop/9/static";
    change(&mut app, |state| {
        for members in state.members.iter_mut().flatten() {
            for member in Arc::make_mut(members).iter_mut() {
                if member.name == "Riley" {
                    member.avatar = Some(still.into());
                    member.decoration = Some(decoration.into());
                }
            }
        }
    });
    app.show_roster(false);
    let shown = |app: &App, url: &str| app.pictures_shown(false).iter().any(|got| got == url);
    let moving = backcord_core::chat::moving_banner(still).expect("it moves");
    let playing = crate::looks::animated_url(decoration);
    assert!(shown(&app, still));
    assert!(app.pointed.member.is_none());
    assert!(shown(&app, &moving) && shown(&app, &playing), "at rest");
    app.shell.focused = false;
    assert!(shown(&app, &moving) && shown(&app, &playing), "behind");
    app.layout.prefs.animate = crate::layout::Animate::Never;
    assert!(!shown(&app, &moving) && !shown(&app, &playing), "never");
    app.layout.prefs.animate = crate::layout::Animate::default();
    app.layout.prefs.reduce_motion = Some(true);
    assert!(!shown(&app, &moving) && !shown(&app, &playing), "reduced");
    app.layout.prefs.reduce_motion = None;
    change(&mut app, |state| state.cosmetics.moving = false);
    assert!(shown(&app, &moving) && !shown(&app, &playing));

    let icon = "https://cdn.discordapp.com/icons/1/a_c.webp?size=128";
    let moving = backcord_core::chat::moving_banner(icon).expect("it moves");
    let item = app.rail.items.last_mut().expect("a rail item");
    item.icon = Some(icon.into());
    let id = item.id.clone();
    assert!(!shown(&app, &moving));
    app.pointed.rail = Some(id);
    assert!(shown(&app, &moving));
}

/// An avatar that plays as the cache lets go of its file stood still from the
/// next time its tile changed size: it's asked for again, once.
#[test]
fn a_moving_picture_whose_file_went_is_asked_for_again() {
    let (mut app, folder) = preview();
    let still = "https://cdn.discordapp.com/avatars/42/a_b.webp?size=128";
    let moving = backcord_core::chat::moving_banner(still).expect("it moves");
    let file = folder.path().join("avatar.gif");
    let gif = "/../../testing/fixtures/gifs/hello.gif";
    std::fs::copy(format!("{}{gif}", env!("CARGO_MANIFEST_DIR")), &file).expect("copied");
    let picture = backcord_core::chat::decode_picture_at(&file, 128, 128).expect("decoded");
    let (picture, url) = (Arc::new(picture), moving.clone());
    let plays = picture.clone();
    change(&mut app, move |state| {
        state.discord_user = Some("42".into());
        state.account_profile = Some(Arc::new(backcord_core::chat::Profile {
            id: "42".into(),
            name: "Me".into(),
            avatar: Some(still.into()),
            ..Default::default()
        }));
        state.pictures.insert(url, plays);
    });
    let _ = app.update(crate::app::Message::Status(crate::status::Event::Toggle));
    let asks = |app: &App| app.pictures_shown(true).contains(&moving);
    assert!(picture.frames().next().is_some() && !asks(&app));
    std::fs::remove_file(&file).expect("pruned");
    assert!(!asks(&app), "it may play on from what it has");
    assert!(picture.frames().next().is_none());
    assert!(asks(&app));
    app.client.want_pictures(vec![moving.clone()]);
    assert!(!asks(&app), "on its way");
}

/// This account's own popover plays its avatar and decoration too, with the
/// window behind another and nothing pointed at: both moving pictures are
/// asked for, and both play once they came.
#[test]
fn ones_own_profile_plays_its_avatar_and_decoration() {
    let (mut app, _folder) = preview();
    let still = "https://cdn.discordapp.com/avatars/42/a_b.webp?size=128";
    let decoration = "https://cdn.discordapp.com/media/v1/collectibles-shop/9/static";
    change(&mut app, |state| {
        state.discord_user = Some("42".into());
        state.account_profile = Some(Arc::new(backcord_core::chat::Profile {
            id: "42".into(),
            name: "Me".into(),
            avatar: Some(still.into()),
            decoration: Some(decoration.into()),
            ..Default::default()
        }));
    });
    app.shell.focused = false;
    let _ = app.update(crate::app::Message::Status(crate::status::Event::Toggle));
    let moving = backcord_core::chat::moving_banner(still).expect("it moves");
    let playing = crate::looks::animated_url(decoration);
    let asked = app.pictures_shown(false);
    assert!(asked.contains(&moving) && asked.contains(&playing));
    let (face, frame) = (super::animated_emoji(), super::animated_emoji());
    let came = [(moving, face.clone()), (playing, frame.clone())];
    change(&mut app, move |state| {
        for (url, picture) in came {
            state.pictures.insert(url, picture);
        }
    });
    super::redraw(&app);
    let keys = app.win.pictures.players.keys();
    for picture in [face, frame] {
        let address = Arc::as_ptr(&picture) as usize;
        assert!(keys.iter().any(|key| key.0 == address));
    }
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
    let (width, height, rgba) = super::drawn_open(&mut ui);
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

/// A decoration shows round the avatar on the floating card, beside the
/// DM and on the full profile, and each plays it while it's open.
#[test]
fn a_decoration_shows_and_plays_on_every_large_avatar() {
    use backcord_core::chat::{Picture, Pixels};
    const RING: &str = "https://cdn.discordapp.com/media/v1/collectibles-shop/9/static";
    let ring = |side: u32| {
        Arc::new(Picture {
            width: side,
            height: side,
            rgba: Pixels::new(
                side,
                side,
                (0..side * side).flat_map(|_| [255, 0, 255, 255]).collect(),
            ),
            animation: None,
        })
    };
    let plays = |app: &App| {
        crate::profile::profile_pictures(app.ctx()).contains(&crate::looks::animated_url(RING))
    };
    let (mut app, _folder) = preview();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    change(&mut app, |state| {
        state.pictures.insert(RING.into(), ring(96));
        Arc::make_mut(state.panel_profile.as_mut().expect("the panel"))
            .profile
            .decoration = Some(RING.into());
    });
    let drawn = magenta_drawn(&app).expect("beside the DM");
    assert!(drawn.width > 90.0 && drawn.height > 90.0, "{drawn:?}");
    assert!(plays(&app), "it plays without the pointer");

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
        state.pictures.insert(RING.into(), ring(96));
        let view = Arc::make_mut(state.profile.as_mut().expect("the card"));
        view.profile.decoration = Some(RING.into());
    });
    let drawn = magenta_drawn(&app).expect("on the card");
    assert!(drawn.width > 90.0 && drawn.height > 90.0, "{drawn:?}");
    assert!(plays(&app));

    let _ = app.update(Message::Profile(profile::Event::Enlarge(None, false)));
    change(&mut app, |state| {
        state.pictures.insert(RING.into(), ring(115));
        let view = Arc::make_mut(state.profile.as_mut().expect("the full profile"));
        view.profile.decoration = Some(RING.into());
    });
    let drawn = magenta_drawn(&app).expect("on the full profile");
    assert!(drawn.width > 100.0 && drawn.height > 100.0, "{drawn:?}");
    assert!(plays(&app));
}

/// Scrolled to its end, the full profile's card has the note whole inside
/// it, with room under it, however short the window and long the note.
#[test]
fn the_note_ends_inside_the_full_profiles_card() {
    use iced::widget::Id;
    use iced_test::selector::Candidate;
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
    let _ = app.update(Message::Profile(profile::Event::Enlarge(None, false)));
    change(&mut app, |state| {
        let view = Arc::make_mut(state.profile.as_mut().expect("the profile"));
        view.loading = false;
        view.profile.id = "77".into();
        view.profile.bio = "A long line about them.\n".repeat(30);
    });
    for note in ["", "Met at RustConf, and again a year later, by the coffee"] {
        let _ = app.update(Message::Profile(profile::Event::Note(note.into())));
        for height in [420.0, 560.0, 760.0, 1200.0] {
            app.shell.frame = iced::Size::new(1120.0, height);
            app.window = app.shell.frame;
            let mut ui =
                Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
            let (mut card, mut body, mut noted) = (None, None, None);
            let mut lists: Vec<iced::Rectangle> = Vec::new();
            let _ = ui.find(|candidate: Candidate<'_>| {
                if let Candidate::Scrollable { bounds, .. } = &candidate {
                    lists.push(*bounds);
                }
                if let Candidate::Container {
                    id: Some(id),
                    bounds,
                    ..
                } = candidate
                {
                    for (name, found) in [
                        (crate::profile::SIDE_CARD, &mut card),
                        (crate::profile::SIDE_BODY, &mut body),
                        (crate::profile::NOTE_BOX, &mut noted),
                    ] {
                        if *id == Id::new(name) {
                            *found = Some(bounds);
                        }
                    }
                }
                None::<()>
            });
            let card = card.expect("the card");
            let (body, noted) = (body.expect("its body"), noted.expect("the note"));
            let foot = |bounds: &iced::Rectangle| bounds.y + bounds.height;
            // At the scroll's end the body's foot is the view's, which stops
            // short of the card's edge.
            let view = lists
                .iter()
                .find(|list| list.x == card.x && list.y == card.y)
                .expect("what scrolls in the card");
            let (inside, edge) = (foot(&body) - foot(&noted), foot(&card) - foot(view));
            assert!(inside >= 0.0, "{height}: the scroll reaches past it");
            assert!(edge >= 12.0, "{height}: nothing runs into the corners");
            assert!(inside + edge >= 12.0, "{height}: {inside} and {edge}");
            assert!(
                card.y >= 0.0 && card.y + card.height <= height,
                "{height}: the card is in the window: {card:?}"
            );
            assert!(noted.x >= card.x + 12.0, "clear of the corners");
            assert!(noted.x + noted.width <= card.x + card.width - 12.0);
        }
    }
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
fn a_note_is_only_written_once_the_one_there_is_came() {
    use backcord_core::application::NoteLoad;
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
    let _ = app.update(Message::Profile(profile::Event::Enlarge(None, false)));
    let set = |app: &mut App, load: NoteLoad, note: &'static str| {
        change(app, move |state| {
            let view = Arc::make_mut(state.profile.as_mut().expect("the profile"));
            view.loading = false;
            view.profile.id = "77".into();
            view.profile.note = note.into();
            view.note_load = load;
        });
    };
    app.shell.frame = iced::Size::new(1120.0, 1200.0);
    app.window = app.shell.frame;
    let again = "Couldn't load your note. Click here to try again.";
    for (load, words) in [
        (NoteLoad::Loading, "Your note is still loading."),
        (NoteLoad::Failed, again),
    ] {
        set(&mut app, load, "");
        assert!(shows(&app, words), "it says why");
        assert!(!shows(&app, "Click to add a note"), "nothing to write in");
        let _ = app.update(Message::Profile(profile::Event::Note("typed".into())));
        assert_eq!(app.profiles.note, "", "nothing is typed");
    }
    // Pressed, it asks again.
    let _ = app.update(Message::Profile(profile::Event::LoadNote));
    let state = app.client.state();
    let view = state.profile.as_ref().expect("the profile");
    assert_eq!(view.note_load, NoteLoad::Loading);
    // The one that comes fills the field.
    set(&mut app, NoteLoad::Came, "met at RustConf");
    assert_eq!(app.profiles.note, "met at RustConf");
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

/// On the card too, a link after more spaces than its line has room for
/// starts at the bio's left, not indented by those left over.
#[test]
fn a_cards_link_after_a_run_of_spaces_starts_at_the_left() {
    use iced_test::selector::Candidate;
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
    let gap = " ".repeat(27);
    let bio = format!("   *Organismo infettivo pluricellulare*{gap}https://discord.gg/backdoor666");
    change(&mut app, move |state| {
        let view = Arc::make_mut(state.profile.as_mut().expect("the card"));
        view.profile.bio = bio;
    });
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let bounds = ui
        .find(|candidate: Candidate<'_>| match candidate {
            Candidate::Text {
                content,
                visible_bounds: Some(bounds),
                ..
            } if content.contains("Organismo infettivo") => Some(bounds),
            _ => None,
        })
        .expect("the bio");
    assert!((bounds.height - 36.0).abs() < 0.5, "two lines: {bounds:?}");
    ui.point_at(Point::new(bounds.x + 2.0, bounds.y + 27.0));
    ui.simulate(iced_test::simulator::click());
    let pressed = ui
        .into_messages()
        .any(|message| matches!(message, Message::Link(link, _) if link.contains("backdoor666")));
    assert!(pressed, "the link starts at the left");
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
                ..Default::default()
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

/// The dot on a picture knows more than what the profile was opened from: a
/// message's author and someone in a call are named there without it.
#[test]
fn a_profile_says_whether_they_are_around_wherever_it_was_opened_from() {
    use crate::profile::look::{Live, around};
    use backcord_core::{application::AppState, chat::Profile};
    let person = |id: &str| Profile {
        id: id.into(),
        ..Default::default()
    };
    let mut state = AppState::default();
    state.discord_user = Some("42".into());
    state.discord_online = true;
    state.discord_presence = Some("dnd".into());
    state.friends = vec![friend("7", "Yas", Presence::Idle)];
    let dot = |state: &AppState, id: &str| around(state, &person(id), None);
    assert_eq!(dot(&state, "7"), Some(Presence::Idle));
    assert_eq!(dot(&state, "42"), Some(Presence::DoNotDisturb));
    assert_eq!(dot(&state, "8"), Some(Presence::Offline), "never no dot");
    assert_eq!(dot(&state, "@sam:example.org"), None, "Matrix says nothing");
    // The DM's own word comes first, and a friend's changes show.
    let live = Live {
        presence: Some(Presence::Mobile),
        activity: None,
        activities: Default::default(),
    };
    assert_eq!(
        around(&state, &person("7"), Some(&live)),
        Some(Presence::Mobile)
    );
    state.friends[0].presence = Some(Presence::Online);
    assert_eq!(dot(&state, "7"), Some(Presence::Online));
}

/// What comes after a card opened (its bio, a frame, an effect) leaves the
/// message box under it as it was: still taking the keys.
#[test]
fn a_card_being_written_in_keeps_its_message_box_as_its_rest_comes() {
    use iced::{
        advanced::{
            text::Renderer,
            widget::{Tree, tree::Tag},
        },
        widget::text_input::State,
    };
    type Field = State<<iced::Renderer as Renderer>::Paragraph>;
    fn fields(tree: &mut Tree, each: &mut dyn FnMut(&mut Field)) {
        if tree.tag == Tag::of::<Field>() {
            each(tree.state.downcast_mut());
        }
        for child in &mut tree.children {
            fields(child, each);
        }
    }
    let count = |tree: &mut Tree| {
        let mut count = 0;
        fields(tree, &mut |_| count += 1);
        count
    };
    let (mut app, _folder) = preview();
    let before = count(&mut Tree::new(app.view()));
    let user = riley(&app);
    let _ = app.open_card(user, Point::new(400.0, 200.0));
    change(&mut app, |state| {
        let view = Arc::make_mut(state.profile.as_mut().expect("the card"));
        view.profile.bio.clear();
    });
    let mut tree = Tree::new(app.view());
    let all = count(&mut tree);
    assert!(all > before, "the card's message box");
    fields(&mut tree, &mut |field| field.focus());
    change(&mut app, |state| {
        let frame = wear_magenta_frame(state);
        let view = Arc::make_mut(state.profile.as_mut().expect("the card"));
        view.profile.bio = "Here now".into();
        view.profile.frame = frame;
    });
    tree.diff(app.view());
    let mut focused = 0;
    fields(&mut tree, &mut |field| {
        focused += usize::from(field.is_focused());
    });
    assert_eq!(focused, all);

    // The full profile's note too, as its bio and dates come late.
    change(&mut app, |state| state.discord_user = Some("42".into()));
    let _ = app.update(Message::Profile(profile::Event::Enlarge(None, false)));
    change(&mut app, |state| {
        let view = Arc::make_mut(state.profile.as_mut().expect("the full profile"));
        view.loading = false;
        view.profile.id = "77".into();
        view.profile.bio.clear();
        view.profile.created = None;
        view.profile.joined = None;
    });
    let mut tree = Tree::new(app.view());
    let all = count(&mut tree);
    assert!(all > before, "the full profile's note");
    fields(&mut tree, &mut |field| field.focus());
    change(&mut app, |state| {
        let view = Arc::make_mut(state.profile.as_mut().expect("the full profile"));
        view.profile.bio = "Here now".into();
        view.profile.created = Some("14 Nov 2023".into());
    });
    tree.diff(app.view());
    let mut focused = 0;
    fields(&mut tree, &mut |field| {
        focused += usize::from(field.is_focused());
    });
    assert_eq!(focused, all);
}

/// A long bio beside a DM is cut as on the card, and whole in the full
/// profile it opens.
#[test]
fn a_long_bio_beside_a_dm_is_cut_to_three_lines() {
    let (mut app, _folder) = preview();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    let bio = "One line.\n".repeat(12);
    let panels = bio.clone();
    change(&mut app, move |state| {
        Arc::make_mut(state.panel_profile.as_mut().expect("the panel"))
            .profile
            .bio = panels;
    });
    assert!(shows(&app, "View full bio"));
    let _ = app.update(Message::Profile(profile::Event::Enlarge(None, true)));
    change(&mut app, move |state| {
        Arc::make_mut(state.profile.as_mut().expect("the full profile"))
            .profile
            .bio = bio;
    });
    assert!(!shows(&app, "View full bio"));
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

#[test]
fn a_blocked_persons_profile_waits_to_be_asked_for() {
    use backcord_core::chat::Blocked;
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
    let blocked = user.clone();
    change(&mut app, |state| {
        state.discord_blocked.push(Blocked {
            id: blocked,
            name: "Riley".into(),
            username: None,
            avatar: None,
        });
    });
    let _ = app.open_card(user, Point::new(400.0, 200.0));
    let _ = app.sync();
    let words = "You blocked this person.";
    assert!(shows(&app, words) && shows(&app, "Show Profile"));
    let _ = app.update(Message::Profile(profile::Event::Reveal));
    assert!(!shows(&app, words), "asked for, it shows");
    // Closed, it waits to be asked for again.
    let _ = app.update(Message::Profile(profile::Event::Close));
    assert!(app.profiles.shown.is_none());
}

/// The panel beside the DM of someone blocked waits to be asked for too.
#[test]
fn a_blocked_persons_panel_waits_to_be_asked_for() {
    use backcord_core::chat::Blocked;
    let (mut app, _folder) = preview();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    assert!(crate::profile::panel_shown(&app));
    let words = "You blocked this person.";
    assert!(!shows(&app, words));
    change(&mut app, |state| {
        let id = state
            .panel_profile
            .as_ref()
            .expect("the panel")
            .profile
            .id
            .clone();
        state.discord_blocked.push(Blocked {
            id,
            name: "Riley".into(),
            username: None,
            avatar: None,
        });
    });
    assert!(shows(&app, words));
    let _ = app.update(Message::Profile(profile::Event::RevealPanel));
    assert!(!shows(&app, words), "asked for, it shows");
}

/// A profile's card shows at once with what's known, and offers to try again
/// when Discord didn't share the rest.
#[test]
fn a_card_shows_before_discords_answer_and_tries_again() {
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
        let view = Arc::make_mut(state.profile.as_mut().expect("the card"));
        view.loading = true;
        view.kept = false;
    });
    assert!(crate::profile::card_view(app.ctx()).is_some());
    assert!(!shows(&app, "Try Again"));
    change(&mut app, |state| {
        let view = Arc::make_mut(state.profile.as_mut().expect("the card"));
        view.loading = false;
        view.note = Some("Discord didn't share the rest of this profile.".into());
    });
    assert!(shows(&app, "Try Again"));
    let _ = app.update(Message::Profile(profile::Event::Retry(false)));
    let view = app.client.state().profile.as_ref().expect("the card");
    assert!(view.loading && view.note.is_none());
    assert!(!shows(&app, "Try Again"));
}

/// Whom Discord suggests shows under Add Friend, but for those who became
/// friends since.
#[test]
fn add_friend_shows_whom_discord_suggests() {
    use backcord_core::{application::AddFriend, chat::FriendSuggestion};
    let (mut app, _folder) = preview();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    app.client.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    let person = |id: &str, name: &str, mutual_friends| FriendSuggestion {
        id: id.into(),
        name: name.into(),
        username: name.to_lowercase(),
        avatar: String::new(),
        mutual_friends,
        known_as: None,
    };
    change(&mut app, |state| {
        let mut page = AddFriend::default();
        page.suggestions.people =
            Some(Ok(vec![person("901", "Ivy", 3), person("902", "Jonas", 0)]));
        state.add_friend = Some(page);
        state.discord_friends = vec!["902".to_owned()].into();
    });
    assert!(shows(&app, "Ivy") && shows(&app, "ivy · 3 mutual friends"));
    assert!(shows(&app, "Dismiss"));
    assert!(!shows(&app, "Jonas"), "a friend by now");
    change(&mut app, |state| {
        state.add_friend.as_mut().expect("open").suggestions.people = Some(Ok(Vec::new()));
    });
    assert!(shows(&app, "Discord has no one to suggest right now."));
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
