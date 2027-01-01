//! The rail and the sidebar: servers, folders and DMs opening, their
//! unread marks, categories folding and the DMs' search.

use std::sync::Arc;

use backcord_core::application::{Action, Navigation};

use super::{change, interact, preview, shows, start, unread};
use crate::app::{App, Message};

#[test]
fn the_dm_list_shows_whatever_the_list_before_was_scrolled_to() {
    let (mut app, _folder) = preview();
    // A long server's channels scrolled far down.
    app.sidebar.scroll.offset = 5_000.0;
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.sync();
    assert_eq!(
        app.sidebar.scroll.offset, 0.0,
        "a new place starts at the top"
    );
    assert!(shows(&app, "Riley"));
    // Nor does an offset past the list's end, which the scrollable shows
    // as its end, leave it blank.
    app.sidebar.scroll.offset = 5_000.0;
    assert!(shows(&app, "Riley"));
}

#[test]
fn a_server_list_comes_back_where_it_was_left() {
    let (mut app, _folder) = preview();
    let server = app.client.state().navigation.clone();
    assert!(matches!(server, Navigation::Server(_)), "{server:?}");
    // A short window, the channels scrolled down some.
    app.sidebar.scroll.height = 60.0;
    app.sidebar.scroll.offset = 40.0;
    let left = app.sidebar.viewport().offset;
    assert!(left > 0.0, "the list is longer than the window");
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.sync();
    assert_eq!(
        app.sidebar.scroll.offset, 0.0,
        "the DMs, not seen yet, at the top"
    );
    app.sidebar.scroll.offset = 20.0;
    app.client.dispatch(Action::Navigate(server));
    let _ = app.sync();
    assert_eq!(app.sidebar.scroll.offset, left, "the server's where it was");
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.sync();
    assert_eq!(
        app.sidebar.scroll.offset,
        app.sidebar.viewport().offset.min(20.0),
        "and the DMs where they were"
    );
}

/// Nothing floats over the server rail for mentions out of view.
#[test]
fn a_server_with_mentions_out_of_view_puts_nothing_over_the_rail() {
    let (mut app, _folder) = preview();
    unread(&mut app, "games", 2);
    app.rail.scroll.height = 40.0;
    app.rail.scroll.offset = 10_000.0;
    assert!(!shows(&app, "New Mentions"));
}

/// Nothing floats over the channel list for what's new out of view.
#[test]
fn a_channel_with_news_out_of_view_puts_nothing_over_the_list() {
    let (mut app, _folder) = preview();
    for mentions in [0, 2] {
        unread(&mut app, "games", mentions);
        app.sidebar.scroll.height = 40.0;
        app.sidebar.scroll.offset = 10_000.0;
        assert!(!shows(&app, "New Unreads"));
        assert!(!shows(&app, "New Mentions"));
    }
}

#[test]
fn a_channel_clicked_in_the_list_opens() {
    let (mut app, _folder) = preview();
    assert!(!shows(&app, "What are we playing next?"));
    interact(&mut app, |ui| {
        ui.click("games").expect("the games channel");
    });
    assert_eq!(app.client.state().selected.as_deref(), Some("games"));
    assert_eq!(app.header.name, "games");
    assert!(!app.header.direct);
    assert!(shows(&app, "What are we playing next?"));
}

#[test]
fn an_unread_dm_shows_on_the_rail_above_the_servers_and_opens() {
    use crate::rail::{Event, Kind};
    let (mut app, _folder) = preview();
    let servers = app.client.state().servers.len();
    assert_eq!(
        app.rail.items.len(),
        servers + 4,
        "the line, the servers, the tile that adds one, Quests and Explore servers"
    );
    assert_eq!(
        (
            &app.rail.items[0].kind,
            &app.rail.items[1].kind,
            &app.rail.items[2].kind
        ),
        (&Kind::Add, &Kind::Quests, &Kind::Explore),
        "Add a server, Quests right under it, and Explore servers come first"
    );
    assert_eq!(
        app.rail.items[3].kind,
        Kind::Divider,
        "the line leads the servers"
    );
    unread(&mut app, "riley", 2);
    assert_eq!(app.rail.items[0].kind, Kind::Dm);
    assert_eq!(
        (
            app.rail.items[0].name.as_str(),
            app.rail.items[0].badge.as_str()
        ),
        ("Riley", "2")
    );
    assert_eq!(app.rail.items[1].kind, Kind::Add, "under the unread DMs");
    assert_eq!(app.rail.items[4].kind, Kind::Divider);
    assert_eq!(app.rail.home.badge, "", "BACKCORD's logo carries no count");
    let _ = app.update(Message::Rail(Event::Dm("riley".into())));
    let state = app.client.state();
    assert_eq!(state.navigation, Navigation::DirectMessages);
    assert_eq!(state.selected.as_deref(), Some("riley"));
}

#[test]
fn a_voice_channels_chat_marks_its_server_only_by_mentions() {
    let (mut app, _folder) = preview();
    let friends = |app: &App| {
        let row = app
            .rail
            .items
            .iter()
            .find(|item| item.id == "friends")
            .unwrap();
        (row.unread, row.badge.clone())
    };
    let discord = |app: &mut App, discord: bool| {
        change(app, |state| {
            let server = state
                .servers
                .iter_mut()
                .find(|server| server.id == "friends");
            Arc::make_mut(server.unwrap()).discord = discord;
        });
    };
    discord(&mut app, true);
    unread(&mut app, "lounge", 0);
    assert_eq!(
        friends(&app),
        (false, String::new()),
        "Discord's client leaves a server read for its voice channels' chat"
    );
    unread(&mut app, "lounge", 1);
    assert_eq!(friends(&app), (true, "1".into()), "a mention there counts");
    unread(&mut app, "lounge", 0);
    discord(&mut app, false);
    assert_eq!(
        friends(&app),
        (true, String::new()),
        "a Matrix space's call room stays as it was"
    );
}

#[test]
fn a_folder_on_the_rail_holds_its_servers_until_opened_and_stays_so() {
    use crate::rail::{Event, Kind};
    let (mut app, folder) = preview();
    let in_folder = backcord_core::chat::ServerFolder {
        id: "discord-folder:7".into(),
        name: None,
        color: Some(0xff0000),
    };
    change(&mut app, |state| {
        for server in &mut state.servers {
            Arc::make_mut(server).folder = Some(in_folder.clone());
        }
    });
    let kinds = |app: &App| -> Vec<(String, bool)> {
        app.rail
            .items
            .iter()
            .map(|item| (item.id.clone(), matches!(item.kind, Kind::Nested { .. })))
            .collect()
    };
    let closed = kinds(&app);
    assert_eq!(
        closed.len(),
        5,
        "the line, the folder, the add tile, Quests and Explore servers"
    );
    assert_eq!(
        app.rail.items[4].name, "Friends, Co-op crew",
        "named by its servers"
    );
    assert!(
        app.rail.items[4].selected,
        "closed, it shows a server of its is open"
    );
    let _ = app.update(Message::Rail(Event::Folder("discord-folder:7".into())));
    assert_eq!(
        kinds(&app),
        [
            ("+".into(), false),
            ("quests".into(), false),
            ("explore".into(), false),
            ("divider".into(), false),
            ("discord-folder:7".into(), false),
            ("friends".into(), true),
            ("coop".into(), true),
        ]
    );
    // Opened, it stays open the next time.
    let again = start(&folder, true);
    assert!(again.layout.open_folders.contains("discord-folder:7"));
    let _ = app.update(Message::Rail(Event::Folder("discord-folder:7".into())));
    assert_eq!(kinds(&app).len(), 5);
}

#[test]
fn a_server_on_the_rail_opens_its_channels() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Rail(crate::rail::Event::Server("coop".into())));
    assert_eq!(app.sidebar.header.name, "Co-op crew");
    assert!(shows(&app, "looking-for-group"));
    assert!(!shows(&app, "games"));
}

#[test]
fn clicking_a_category_folds_it_and_it_stays_folded() {
    let (mut app, folder) = preview();
    assert!(shows(&app, "games"));
    interact(&mut app, |ui| {
        ui.click("TEXT CHANNELS").expect("the heading");
    });
    // The open channel stays; the others go.
    assert!(shows(&app, "general"));
    assert!(!shows(&app, "games"));
    let again = start(&folder, true);
    assert!(again.layout.collapsed["friends"].contains("TEXT CHANNELS"));
    // An unread one stays too.
    unread(&mut app, "games", 0);
    assert!(shows(&app, "games"));
    interact(&mut app, |ui| {
        ui.click("TEXT CHANNELS").expect("the heading");
    });
    assert!(shows(&app, "weekend plans"));
}

/// A muted channel counts nothing unread but its mentions, and a thread
/// that stays shows under its channel, not on its own.
#[test]
fn a_folded_category_keeps_mentions_and_the_channel_of_a_thread_that_stays() {
    let (mut app, _folder) = preview();
    interact(&mut app, |ui| {
        ui.click("TEXT CHANNELS").expect("the heading");
    });
    assert!(!shows(&app, "games"));
    let mentions = |app: &mut App, mentions: u64| {
        change(app, |state| {
            let room = state.rooms.iter_mut().find(|room| room.id == "games");
            let room = Arc::make_mut(room.expect("the games channel"));
            (room.unread, room.mentions) = (0, mentions);
        });
    };
    mentions(&mut app, 1);
    assert!(shows(&app, "games"), "muted, it mentions this account");
    mentions(&mut app, 0);
    assert!(!shows(&app, "games"));
    change(&mut app, |state| {
        let games = state.rooms.iter().find(|room| room.id == "games");
        let mut thread = (**games.expect("the games channel")).clone();
        thread.id = "co-op".into();
        thread.name = "co-op night".into();
        thread.parent = Some("games".into());
        thread.unread = 1;
        state.rooms.push(Arc::new(thread));
        let server = state
            .servers
            .iter_mut()
            .find(|server| server.id == "friends");
        let server = Arc::make_mut(server.expect("the server"));
        server.channels.push("co-op".into());
    });
    assert!(shows(&app, "games"), "over its unread thread");
}

/// Someone who leaves a voice channel, from between two who stay or the
/// last one there, is drawn on their way out; at once with Reduce motion.
#[test]
fn who_leaves_a_voice_channel_goes_on_their_way_out() {
    let (mut app, _folder) = preview();
    crate::widgets::motion::set_phoenix(true);
    let people = |app: &mut App, ids: &[&str]| {
        let people: Vec<_> = ids
            .iter()
            .map(|id| backcord_core::chat::VoicePerson {
                id: (*id).into(),
                name: format!("Guest {id}"),
                ..Default::default()
            })
            .collect();
        change(app, |state| {
            let lounge = state.rooms.iter_mut().find(|room| room.id == "lounge");
            Arc::make_mut(lounge.expect("Lounge")).people = people;
        });
        let _ = app.view();
    };
    people(&mut app, &["1", "2", "3"]);
    people(&mut app, &["1", "3"]);
    assert_eq!(app.sidebar.unfold.left("lounge"), ["2"]);
    assert!(!shows(&app, "Guest 2"), "nothing to click");
    people(&mut app, &[]);
    assert_eq!(app.sidebar.unfold.left("lounge"), ["1", "3"]);
    people(&mut app, &["1", "2"]);
    crate::widgets::motion::set_reduce_motion(true);
    people(&mut app, &["1"]);
    assert!(app.sidebar.unfold.left("lounge").is_empty());
    crate::widgets::motion::set_reduce_motion(false);
    crate::widgets::motion::set_phoenix(false);
}

/// Someone who goes from a voice channel to another flies there, rather
/// than leave the one and come in the other.
#[test]
fn who_changes_voice_channel_flies_there() {
    let (mut app, _folder) = preview();
    crate::widgets::motion::set_phoenix(true);
    change(&mut app, |state| {
        let lounge = state.rooms.iter().find(|room| room.id == "lounge");
        let mut other = (**lounge.expect("Lounge")).clone();
        other.id = "den".into();
        other.name = "Den".into();
        state.rooms.push(Arc::new(other));
        let mut servers = state.servers.iter_mut();
        let server = servers.find(|server| server.id == "friends");
        Arc::make_mut(server.expect("the server"))
            .channels
            .push("den".into());
    });
    let people = |app: &mut App, rooms: [(&str, &[&str]); 2]| {
        change(app, |state| {
            for (id, people) in rooms {
                let room = state.rooms.iter_mut().find(|room| room.id == id);
                Arc::make_mut(room.expect("a voice channel")).people = people
                    .iter()
                    .map(|id| backcord_core::chat::VoicePerson {
                        id: (*id).into(),
                        name: format!("Guest {id}"),
                        ..Default::default()
                    })
                    .collect();
            }
        });
        let _ = app.view();
    };
    people(&mut app, [("lounge", &["1", "2"]), ("den", &[])]);
    people(&mut app, [("lounge", &["1"]), ("den", &["2"])]);
    let unfold = &app.sidebar.unfold;
    assert_eq!(unfold.flew(), [("2".to_owned(), "den".to_owned())]);
    assert!(unfold.left("lounge").is_empty(), "drawn once");
    // Back at once, and someone new: only the one flies.
    people(&mut app, [("lounge", &["1", "2", "3"]), ("den", &[])]);
    let unfold = &app.sidebar.unfold;
    assert_eq!(unfold.flew(), [("2".to_owned(), "lounge".to_owned())]);
    crate::widgets::motion::set_phoenix(false);
}

#[test]
fn a_category_folds_with_its_channels_on_their_way_out() {
    let (mut app, _folder) = preview();
    let fold = |app: &mut App| {
        let toggle = crate::sidebar::Event::Toggle("TEXT CHANNELS".into());
        let _ = app.update(Message::Side(toggle));
        let _ = app.sync();
    };
    crate::widgets::motion::set_reduce_motion(true);
    fold(&mut app);
    assert!(
        app.sidebar.unfold.sent_out().is_empty(),
        "at once with Reduce motion"
    );
    fold(&mut app);
    crate::widgets::motion::set_reduce_motion(false);
    crate::widgets::motion::set_phoenix(true);
    fold(&mut app);
    assert!(app.sidebar.unfold.sent_out().contains(&"games".to_owned()));
    assert!(
        !shows(&app, "games"),
        "on its way out, it's nothing to click"
    );
}

#[test]
fn opening_an_unread_channel_clears_its_mark() {
    use crate::sidebar::SideRow;
    let (mut app, _folder) = preview();
    unread(&mut app, "games", 1);
    let marked = |app: &App| {
        app.sidebar.rows.iter().any(|row| {
            matches!(row, SideRow::Room(room) if room.id == "games" && room.unread && room.badge == "1")
        })
    };
    assert!(marked(&app));
    assert!(
        app.rail
            .items
            .iter()
            .any(|item| item.id == "friends" && item.badge == "1")
    );
    interact(&mut app, |ui| {
        ui.click("games").expect("the games channel");
    });
    assert_eq!(app.client.state().selected.as_deref(), Some("games"));
    // Read, the backend's room list says so, and the marks go.
    unread(&mut app, "games", 0);
    change(&mut app, |state| {
        for room in &mut state.rooms {
            Arc::make_mut(room).unread = 0;
        }
    });
    assert!(!marked(&app));
    assert!(
        app.rail
            .items
            .iter()
            .any(|item| item.id == "friends" && item.badge.is_empty() && !item.unread)
    );
}

#[test]
fn the_dm_search_keeps_the_dms_whose_names_hold_it() {
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Rail(crate::rail::Event::Home));
    assert!(shows(&app, "Sam") && shows(&app, "Friday crew"));
    let _ = app.update(Message::Side(crate::sidebar::Event::Filter("fri".into())));
    assert!(shows(&app, "Friday crew"));
    assert!(!shows(&app, "Riley"));
    // It's the DM home's: a server shows all its channels, and home again
    // shows every DM.
    let _ = app.update(Message::Rail(crate::rail::Event::Server("coop".into())));
    assert!(shows(&app, "looking-for-group"), "the server's channels");
    let _ = app.update(Message::Rail(crate::rail::Event::Home));
    assert!(shows(&app, "Riley"), "every DM again");
}

#[test]
fn the_sidebars_edge_drags_it_within_limits_and_the_width_is_kept() {
    use crate::sidebar::{Event, WIDTH, width};
    let (mut app, folder) = preview();
    let side = |app: &mut App, event| {
        let _ = app.update(Message::Side(event));
    };
    assert_eq!(width(&app.layout), WIDTH);
    // Each move says how far the pointer is from where it pressed.
    side(&mut app, Event::Resize(20.0));
    side(&mut app, Event::Resize(40.0));
    assert_eq!(width(&app.layout), WIDTH + 40.0);
    assert_eq!(crate::conversation::chat_left(&app), 72.0 + WIDTH + 40.0);
    // No narrower than 180 px.
    side(&mut app, Event::Resize(-1000.0));
    assert_eq!(width(&app.layout), 180.0);
    // No wider than 380 px, nor than leaves the conversation 420 px.
    side(&mut app, Event::Resize(1000.0));
    let beside = app.window.width - crate::conversation::chat_right(&app);
    let most = (app.window.width - 72.0 - 420.0 - beside).clamp(180.0, 380.0);
    assert_eq!(width(&app.layout), most);
    side(&mut app, Event::Resize(-60.0));
    side(&mut app, Event::Resized);
    let kept = WIDTH - 60.0;
    assert_eq!(width(&app.layout), kept);
    // The next start has it.
    crate::layout::flush(folder.path());
    let mut next = super::start(&folder, true);
    assert_eq!(width(&next.layout), kept);
    // A double click gives the sidebar its own width back.
    side(&mut next, Event::ResetWidth);
    assert_eq!(width(&next.layout), WIDTH);
    crate::layout::flush(folder.path());
    assert_eq!(width(&super::start(&folder, true).layout), WIDTH);
}

#[test]
fn the_member_lists_edge_drags_it_within_limits_and_the_width_is_kept() {
    use crate::members::{Event, WIDTH, width};
    let (mut app, folder) = preview();
    let list = |app: &mut App, event| {
        let _ = app.update(Message::Members(event));
    };
    assert_eq!(width(&app.layout), WIDTH);
    // Its edge is its left: a drag to the left widens it.
    list(&mut app, Event::Resize(-35.0));
    assert_eq!(width(&app.layout), WIDTH + 35.0);
    list(&mut app, Event::Resize(1000.0));
    assert_eq!(width(&app.layout), 200.0);
    list(&mut app, Event::Resize(-1000.0));
    let most =
        (app.window.width - crate::conversation::chat_left(&app) - 420.0).clamp(200.0, 480.0);
    assert_eq!(width(&app.layout), most);
    list(&mut app, Event::Resize(-35.0));
    list(&mut app, Event::Resized);
    crate::layout::flush(folder.path());
    let mut next = super::start(&folder, true);
    assert_eq!(width(&next.layout), WIDTH + 35.0);
    list(&mut next, Event::ResetWidth);
    assert_eq!(width(&next.layout), WIDTH);
}

#[test]
fn a_server_out_of_reach_in_an_outage_says_so_in_its_tooltip() {
    // Whether pointing at Co-op crew's tile draws a tooltip reaching past
    // where its bare name's would end.
    let long_tip = |app: &mut App| {
        let mut drawn = false;
        interact(app, |ui| {
            let tile = ui.find("CC").expect("Co-op crew's tile");
            let at = tile.visible_bounds().expect("in view").center();
            let past_the_name = iced::Rectangle {
                x: crate::rail::WIDTH + 140.0,
                y: at.y - 4.0,
                width: 120.0,
                height: 8.0,
            };
            drawn = super::hover_draws(ui, at, past_the_name);
        });
        drawn
    };
    let (mut app, _folder) = preview();
    assert!(!long_tip(&mut app), "its name alone");
    change(&mut app, |state| {
        let coop = state
            .servers
            .iter_mut()
            .find(|server| server.id == "coop")
            .expect("Co-op crew");
        Arc::make_mut(coop).unavailable = true;
    });
    assert!(
        long_tip(&mut app),
        "Co-op crew (unavailable in a Discord outage)"
    );
}

#[test]
fn this_account_in_a_call_on_another_client_says_so_under_its_channel() {
    // Whether pointing at Dana under the Lounge draws a tooltip above her.
    let tip_above = |app: &mut App| {
        let mut drawn = false;
        interact(app, |ui| {
            let name = ui.find("Dana").expect("Dana under the Lounge");
            let row = name.visible_bounds().expect("in view");
            let above = iced::Rectangle {
                x: crate::rail::WIDTH,
                y: row.y - 24.0,
                width: 200.0,
                height: 16.0,
            };
            drawn = super::hover_draws(ui, row.center(), above);
        });
        drawn
    };
    let dana = |elsewhere: bool| backcord_core::chat::VoicePerson {
        id: "dana".into(),
        name: "Dana".into(),
        elsewhere,
        ..Default::default()
    };
    let (mut app, _folder) = preview();
    let put = |app: &mut App, person| {
        change(app, |state| {
            let lounge = state
                .rooms
                .iter_mut()
                .find(|room| room.id == "lounge")
                .expect("the preview's Lounge");
            Arc::make_mut(lounge).people = vec![person];
        });
    };
    put(&mut app, dana(false));
    assert!(!tip_above(&mut app), "someone else in the call");
    put(&mut app, dana(true));
    assert!(tip_above(&mut app), "Connected on another client");
}

/// Someone muted or deafened under a voice channel shows it as Phoenix's
/// list does: grey where they did it themselves, red where a server's
/// moderator did (and red when both did), each mark named in a tooltip.
#[test]
fn a_voice_channels_list_tells_a_server_mute_from_ones_own() {
    use crate::pictures::Icon;
    let ann = |muted, server_muted, deafened, server_deafened| backcord_core::chat::VoicePerson {
        id: "ann".into(),
        name: "Ann".into(),
        muted,
        server_muted,
        deafened,
        server_deafened,
        ..Default::default()
    };
    let (mut app, _folder) = preview();
    let theme = app.theme.clone();
    let (grey, red) = (theme.muted, theme.danger);
    let marks = |person: backcord_core::chat::VoicePerson| {
        let server = [person.server_muted, person.server_deafened];
        crate::sidebar::voice::person_marks(&theme, &person, server).collect::<Vec<_>>()
    };
    assert_eq!(marks(ann(false, false, false, false)), []);
    assert_eq!(
        marks(ann(true, false, true, false)),
        [
            (Icon::MicOff, grey, "Muted"),
            (Icon::HeadphoneOff, grey, "Deafened")
        ],
        "self_mute and self_deaf"
    );
    assert_eq!(
        marks(ann(true, true, true, true)),
        [
            (Icon::MicOff, red, "Server Muted"),
            (Icon::HeadphoneOff, red, "Server Deafened")
        ],
        "mute and deaf win over their own"
    );
    assert_eq!(
        marks(ann(false, true, true, false)),
        [
            (Icon::MicOff, red, "Server Muted"),
            (Icon::HeadphoneOff, grey, "Deafened")
        ],
        "server muted, deafened themselves"
    );
    // Pointing along the end of Ann's row draws a tooltip above it only
    // over a mark.
    let tip_above = |app: &mut App| {
        let mut drawn = false;
        let right = crate::conversation::navigation(&app.layout);
        interact(app, |ui| {
            let name = ui.find("Ann").expect("Ann under the Lounge");
            let row = name.visible_bounds().expect("in view");
            let above = iced::Rectangle {
                x: right - 120.0,
                y: row.y - 24.0,
                width: 120.0,
                height: 16.0,
            };
            drawn = (0..10).any(|step| {
                let at = iced::Point::new(right - 10.0 - 4.0 * step as f32, row.center_y());
                super::hover_draws(ui, at, above)
            });
        });
        drawn
    };
    let put = |app: &mut App, person| {
        change(app, |state| {
            let lounge = state
                .rooms
                .iter_mut()
                .find(|room| room.id == "lounge")
                .expect("the preview's Lounge");
            Arc::make_mut(lounge).people = vec![person];
        });
    };
    put(&mut app, ann(false, false, false, false));
    assert!(!tip_above(&mut app), "no mark, no tooltip");
    put(&mut app, ann(true, true, false, false));
    assert!(tip_above(&mut app), "Server Muted");
}

/// How tall the account card's test window is: room for the call's dock
/// over the account's row.
const CARD_ROOM: f32 = 240.0;

/// The account card drawn alone at the foot of a window 300 px wide, as
/// at the window's.
fn account_card(app: &App) -> iced_test::Simulator<'_, Message> {
    iced_test::Simulator::with_size(
        iced::Settings::default(),
        iced::Size::new(300.0, CARD_ROOM),
        iced::widget::container(crate::account::view(app.ctx()))
            .height(iced::Length::Fill)
            .align_y(iced::Alignment::End),
    )
}

/// The middle of the account's row, down the card's test window: over
/// the card's inset and its 1 px edge.
fn row_middle() -> f32 {
    CARD_ROOM - crate::account::INSET - 1.0 - crate::account::ROW / 2.0
}

/// What a click on the account card's microphone sends: the card is 284
/// px from 8 px in, its controls 12 px from its end: the cog, then each
/// device's 32 px toggle and 16 px caret, 8 px apart.
fn account_mic_click(app: &App) -> Vec<Message> {
    let mut ui = account_card(app);
    ui.point_at(iced::Point::new(148.0, row_middle()));
    ui.simulate(iced_test::simulator::click());
    ui.into_messages().collect()
}

fn phase(app: &mut App, phase: backcord_core::voice::Phase) {
    change(app, |state| {
        state.voice.phase = phase;
        state.voice.room = Some("!lounge:test".into());
    });
}

#[test]
fn the_account_cards_mic_and_headphones_say_how_a_connecting_call_starts() {
    use crate::account::Event;
    use backcord_core::voice::Phase;
    let (mut app, _folder) = preview();
    // The account row as it is without Mic Test Button, on until turned off.
    app.layout.prefs.mic_test_button = Some(false);
    let mute = |messages: &[Message]| {
        messages
            .iter()
            .any(|message| matches!(message, Message::Account(Event::Mute)))
    };
    assert!(
        mute(&account_mic_click(&app)),
        "out of a call it says how calls join"
    );
    phase(&mut app, Phase::Joining);
    assert!(
        mute(&account_mic_click(&app)),
        "pressable while the call connects"
    );
    // Muted while it connects, the call starts muted; the preview's joins
    // unmuted otherwise.
    app.layout.deafen_on_join = false;
    app.layout.unmute_on_join = Some(true);
    assert_eq!(crate::account::silenced(&app), (false, false));
    let _ = app.update(Message::Account(Event::Mute));
    assert_eq!(app.layout.unmute_on_join, Some(false));
    assert_eq!(
        crate::account::silenced(&app),
        (true, false),
        "and shows it"
    );
    phase(&mut app, Phase::Connected);
    assert!(
        app.client.state().voice.muted,
        "not unmuted as it connects: the press counted"
    );
    // The call's own buttons, as the island has, count the same.
    phase(&mut app, Phase::Joining);
    let _ = crate::call::update(&mut app, crate::call::Event::Mute);
    assert_eq!(app.layout.unmute_on_join, Some(true));
    phase(&mut app, Phase::Connected);
    let _ = app.sync();
    assert!(!app.client.state().voice.muted, "unmuted as it connects");
    assert!(
        mute(&account_mic_click(&app)),
        "pressable once the voice is through"
    );
    phase(&mut app, Phase::Leaving);
    assert!(!mute(&account_mic_click(&app)), "greyed while it leaves");
}

#[test]
fn the_account_cards_avatar_rings_while_its_microphone_carries_voice() {
    use backcord_core::voice::{Participant, Phase};
    let (mut app, _folder) = preview();
    phase(&mut app, Phase::Connected);
    let quiet = super::drawn(&mut account_card(&app));
    change(&mut app, |state| {
        state.voice.participants = vec![Participant {
            id: "me".into(),
            user: "me".into(),
            person: "me".into(),
            local: true,
            muted: false,
            deafened: false,
            server_muted: false,
            server_deafened: false,
            speaking: true.into(),
            connected: true,
            problem: None,
            streaming: false,
            video: None,
            avatar: None,
            decoration: None,
            audience: false,
            requested_to_speak: None,
        }];
    });
    let speaking = super::drawn(&mut account_card(&app));
    // The ring is drawn over the avatar's edge, 2 px wide, and the avatar
    // is 20 px in.
    let (width, _, _) = quiet;
    let scale = 2;
    let ring = |pixels: &[u8]| {
        let y = row_middle() as usize * scale;
        let x = 21 * scale;
        let at = (y * width as usize + x) * 4;
        pixels[at..at + 4].to_vec()
    };
    assert_ne!(ring(&quiet.2), ring(&speaking.2), "the green ring");
    let live = app.look().theme.live;
    let green = ring(&speaking.2);
    assert!(
        (green[1] as f32 / 255.0 - live.g).abs() < 0.1,
        "in the live colour: {green:?}"
    );
}

#[test]
fn the_account_cards_avatar_opens_the_status_popover_only_with_discord_linked() {
    let (mut app, _folder) = preview();
    let click_avatar = |app: &App| -> Vec<Message> {
        let mut ui = account_card(app);
        ui.point_at(iced::Point::new(36.0, row_middle()));
        ui.simulate(iced_test::simulator::click());
        ui.into_messages().collect()
    };
    let opens = |messages: &[Message]| {
        messages
            .iter()
            .any(|message| matches!(message, Message::Status(crate::status::Event::Toggle)))
    };
    change(&mut app, |state| state.discord_linked = false);
    assert!(
        !opens(&click_avatar(&app)),
        "nothing until Discord is linked"
    );
    change(&mut app, |state| state.discord_linked = true);
    assert!(opens(&click_avatar(&app)));
}

#[test]
fn a_status_chosen_for_a_while_says_until_when() {
    use crate::status::Event;
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.discord_linked = true;
        state.discord_presence = Some("dnd".into());
    });
    let _ = app.update(Message::Status(Event::Toggle));
    let _ = app.update(Message::Status(Event::Expand));
    assert!(!shows(&app, "For 1 Hour"));
    let _ = app.update(Message::Status(Event::Durations("dnd")));
    for duration in [
        "For 15 Minutes",
        "For 1 Hour",
        "For 8 Hours",
        "For 24 Hours",
        "For 3 Days",
        "Forever",
    ] {
        assert!(shows(&app, duration), "{duration}");
    }
    let at = backcord_core::clock::now_ms() + 60 * 60 * 1000;
    change(&mut app, |state| state.discord_status_until = Some(at));
    let when = crate::place_menus::until(at / 1000, app.layout.prefs.twelve_hour_clock);
    assert!(shows(&app, &format!("Until {when}")));
}

/// Tab goes among the account popover's rows, the statuses to choose and how
/// long they last, and to none of what's under it.
#[test]
fn tab_reaches_the_account_popovers_rows() {
    use crate::status::Event;
    let (mut app, _folder) = preview();
    change(&mut app, |state| state.discord_linked = true);
    let _ = app.update(Message::Status(Event::Toggle));
    for row in ["Focus Mode", "Set a custom status", "User Settings"] {
        assert!(super::tabs_to(&app, row), "{row}");
    }
    let _ = app.update(Message::Status(Event::Expand));
    let _ = app.update(Message::Status(Event::Durations("dnd")));
    for row in ["Do Not Disturb", "Duration", "For 1 Hour"] {
        assert!(super::tabs_to(&app, row), "{row}");
    }
}

/// The account's popover taller than a short window leaves it scrolls by
/// the wheel, so its last rows can be reached.
#[test]
fn the_account_popover_scrolls_when_the_window_is_short() {
    use iced::mouse;
    let (mut app, _folder) = preview();
    change(&mut app, |state| state.discord_linked = true);
    app.shell.frame = iced::Size::new(1000.0, 420.0);
    crate::window_bar::fit_window(&mut app);
    let _ = app.update(Message::Status(crate::status::Event::Toggle));
    assert!(super::present(&app, "User Settings"));
    assert!(!shows(&app, "User Settings"), "past the window's room");
    // The wheel over the card brings its last rows up.
    let window = iced::Rectangle::with_size(app.shell.frame);
    let mut ui = super::Simulator::with_size(super::Settings::default(), window.size(), app.view());
    ui.point_at(iced::Point::new(120.0, 150.0));
    let _ = ui.simulate([iced::Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Lines { x: 0.0, y: -20.0 },
    })]);
    let mut seen = false;
    let _ = ui.find(|candidate: super::Candidate<'_>| {
        if let super::Candidate::Text {
            content,
            visible_bounds: Some(bounds),
            ..
        } = candidate
            && content == "User Settings"
            && window.contains(bounds.center())
        {
            seen = true;
        }
        None::<()>
    });
    assert!(seen, "scrolled into view");
}

/// Focus Mode turned on in Do Not Disturb asks, as Phoenix does, whether
/// to switch to Online; either answer turns it on, and Okay goes Online.
#[test]
fn focus_mode_turned_on_in_do_not_disturb_offers_online() {
    use crate::status::Event;
    let (mut app, _folder) = preview();
    change(&mut app, |state| {
        state.discord_linked = true;
        state.discord_presence = Some("dnd".into());
    });
    let _ = app.update(Message::Status(Event::Toggle));
    assert!(shows(&app, "Focus Mode"));
    let _ = app.update(Message::Status(Event::FocusMode));
    assert!(shows(&app, "Switch to Online?"));
    assert!(!app.layout.prefs.focus_mode, "not before an answer");
    let _ = app.update(Message::Status(Event::FocusOnline(false)));
    assert!(app.layout.prefs.focus_mode);
    assert!(!shows(&app, "Switch to Online?"));
    let _ = app.update(Message::Status(Event::FocusMode));
    assert!(!app.layout.prefs.focus_mode, "off at once");
    change(&mut app, |state| {
        state.discord_presence = Some("online".into());
    });
    let _ = app.update(Message::Status(Event::FocusMode));
    assert!(
        app.layout.prefs.focus_mode,
        "on at once outside Do Not Disturb"
    );
}

#[test]
fn the_account_cards_cog_opens_settings_where_they_were_last() {
    use crate::settings::{Event, Section};
    let (mut app, _folder) = preview();
    let click_cog = |app: &mut App| {
        let messages: Vec<Message> = {
            let mut ui = account_card(app);
            ui.point_at(iced::Point::new(262.0, row_middle()));
            ui.simulate(iced_test::simulator::click());
            ui.into_messages().collect()
        };
        for message in messages {
            let _ = app.update(message);
        }
    };
    let shown = |app: &App| {
        app.win
            .settings
            .get()
            .map(crate::settings::Settings::section)
    };
    click_cog(&mut app);
    assert_eq!(shown(&app), Some(Section::Account), "My Account at first");
    let _ = app.update(Message::Settings(Event::Open(Section::Appearance)));
    let _ = app.update(Message::Settings(Event::Close));
    assert_eq!(shown(&app), None);
    click_cog(&mut app);
    assert_eq!(shown(&app), Some(Section::Appearance), "where they were");
}

#[test]
fn the_account_card_without_a_discord_presence_shows_the_previews_dot() {
    let (app, _folder) = preview();
    let (width, _, pixels) = super::drawn(&mut account_card(&app));
    // The dot's middle: 8 px into its 16 px, which sits 19 px into the
    // 32 px avatar 20 px in, the avatar centred down the row.
    let scale = 2.0;
    let (x, y) = (20.0 + 19.0 + 8.0, row_middle() - 16.0 + 19.0 + 8.0);
    let at = (((y * scale) as usize) * width as usize + (x * scale) as usize) * 4;
    let accent = app.look().theme.accent;
    let drawn = &pixels[at..at + 3];
    let near = |drawn: u8, want: f32| (drawn as f32 / 255.0 - want).abs() < 0.08;
    assert!(
        near(drawn[0], accent.r) && near(drawn[1], accent.g) && near(drawn[2], accent.b),
        "the accent's dot: {drawn:?}"
    );
}

#[test]
fn a_dms_nameplate_fills_its_row_to_the_edges() {
    use backcord_core::chat::Nameplate;
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Rail(crate::rail::Event::Home));
    // Sam wears a red nameplate, and their DM is the open one.
    change(&mut app, |state| {
        let room = state
            .rooms
            .iter_mut()
            .find(|room| room.direct && room.name == "Sam")
            .expect("Sam's DM");
        Arc::make_mut(room).nameplate = Some(Arc::new(Nameplate {
            picture: "https://example.invalid/plate.png".into(),
            colors: Some([0xff0000, 0xff0000]),
        }));
    });
    interact(&mut app, |ui| {
        ui.click("Sam").expect("Sam's DM");
    });
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let (width, height, rgba) = super::drawn(&mut ui);
    // The rows end 8 px short of the sidebar's right edge.
    let right = 72.0 + crate::sidebar::width(&app.layout) - 8.0;
    // How much of a column of the window the plate's red covers, in px.
    let red = |x: f32| {
        let x = (x * 2.0) as usize;
        let tinted = (0..height as usize)
            .filter(|y| {
                let at = (y * width as usize + x) * 4;
                rgba[at] > rgba[at + 1].saturating_add(40)
            })
            .count();
        tinted as f32 / 2.0
    };
    // It's as tall as the row, 42 px, where the row is straight, runs
    // into its round corners, and ends with it.
    assert_eq!(red(right - 20.0), 42.0);
    assert!(red(right - 3.0) >= 39.0, "to the edge");
    assert_eq!(red(right + 2.0), 0.0, "and no further");
}

/// A DM neither open nor pointed at shows its nameplate all the same, and
/// its picture stays as others come and those off screen go.
#[test]
fn a_dms_nameplate_always_shows_and_never_blinks() {
    use backcord_core::chat::{Event, Nameplate, Picture};
    const PLATE: &str = "https://example.invalid/plate.png";
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Rail(crate::rail::Event::Home));
    change(&mut app, |state| {
        let selected = state.selected.clone();
        let room = state
            .rooms
            .iter_mut()
            .find(|room| room.direct && selected.as_ref() != Some(&room.id))
            .expect("a DM not open");
        Arc::make_mut(room).nameplate = Some(Arc::new(Nameplate {
            picture: PLATE.into(),
            colors: Some([0xff0000, 0xff0000]),
        }));
    });
    assert!(app.pictures_shown(false).iter().any(|url| url == PLATE));
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let (width, height, rgba) = super::drawn(&mut ui);
    drop(ui);
    let x = ((72.0 + crate::sidebar::width(&app.layout) - 28.0) * 2.0) as usize;
    let tinted = (0..height as usize)
        .filter(|y| {
            let at = (y * width as usize + x) * 4;
            rgba[at] > rgba[at + 1].saturating_add(20)
        })
        .count();
    assert_eq!(tinted, 84, "the row's 42 px");

    let picture = |url: String| Event::Picture {
        url,
        picture: Arc::new(Picture::default()),
    };
    let generation = app.backend_generation;
    app.take_in(generation, vec![picture(PLATE.into())]);
    for index in 0..500 {
        app.take_in(generation, vec![picture(format!("{index}.png"))]);
    }
    let pictures = &app.client.state().pictures;
    assert!(pictures.contains_key(PLATE));
    assert!(!pictures.contains_key("0.png"), "those off screen went");
}

/// The account's nameplate covers its card's row to the inside of the
/// card's 1 px edge, cut round as the card's corners at every Corner
/// roundness: nothing of it past the card's round corners or on its edge,
/// none of the card's ground between it and the edge. Out of a call the
/// row is the whole card, four round corners; in one, its top is square
/// under the call's line.
#[test]
fn the_account_cards_nameplate_fills_the_card_to_its_round_corners() {
    use crate::account::{HEIGHT, INSET, RADIUS, ROW};
    use backcord_core::chat::{Nameplate, Picture, Pixels};
    let _corners = super::CORNERS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (mut app, _folder) = preview();
    // A plate far wider than tall, and narrower than the card, as
    // Discord's: covering the row, it's cut from its middle.
    let (wide, tall) = (60u32, 12u32);
    // Magenta, so the window's byte order doesn't matter.
    let magenta: Vec<u8> = (0..wide * tall).flat_map(|_| [255, 0, 255, 255]).collect();
    change(&mut app, |state| {
        state.pictures.insert(
            "plate:magenta".into(),
            Arc::new(Picture {
                width: wide,
                height: tall,
                rgba: Pixels::new(wide, tall, magenta),
                animation: None,
            }),
        );
        state.account_nameplate = Some(Nameplate {
            picture: "plate:magenta".into(),
            colors: None,
        });
    });
    let across = crate::conversation::navigation(&app.layout);
    let (left, right, bottom) = (INSET, across - INSET, CARD_ROOM - INSET);
    let check = |app: &App, docked: bool, percent: u32| {
        backcord_iced_kit::renderer::set_corners(percent);
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(across, CARD_ROOM),
            iced::widget::container(crate::account::view(app.ctx()))
                .height(iced::Length::Fill)
                .align_y(iced::Alignment::End),
        );
        let (width, height, rgba) = super::drawn(&mut ui);
        let scale = width as f32 / across;
        // The pixel whose middle is nearest (x, y), in the window's units.
        let pixel = |x: f32, y: f32| {
            let (x, y) = ((x * scale) as usize, (y * scale) as usize);
            assert!(
                x < width as usize && y < height as usize,
                "{x}, {y} in the window"
            );
            let at = (y * width as usize + x) * 4;
            [rgba[at], rgba[at + 1], rgba[at + 2]]
        };
        let plate = |[r, g, b]: [u8; 3]| r.min(b) > g.saturating_add(40);
        let half = 0.5 / scale;
        let behind = pixel(1.0, 1.0);
        let at = format!(
            "{percent}% corners{}",
            if docked { ", in a call" } else { "" }
        );
        let top = bottom - if docked { ROW + 1.0 } else { HEIGHT };
        let middle = (top + bottom) / 2.0;
        // Edge to edge: the plate in the pixel just inside the edge, the
        // edge's own pixel not the plate's, and nothing past it.
        for (x, inward) in [(left, 1.0), (right, -1.0)] {
            let edge = x + inward * half;
            assert!(
                plate(pixel(edge + inward * 1.0, middle)),
                "{at}: to the side at {x}"
            );
            assert!(
                !plate(pixel(edge, middle)),
                "{at}: the edge at {x} is the card's"
            );
            assert_eq!(pixel(edge - inward * 1.0, middle), behind, "{at}: past {x}");
        }
        let centre = (left + right) / 2.0;
        assert!(
            plate(pixel(centre, bottom - 1.0 - half)),
            "{at}: to the foot"
        );
        assert!(
            !plate(pixel(centre, bottom - half)),
            "{at}: the foot's edge is the card's"
        );
        // Each corner, as round as the card's: outside its arc what's behind
        // the card, inside the edge's arc the plate. `d` is along the
        // diagonal from the corner.
        let drawn = backcord_iced_kit::renderer::corner(RADIUS, f32::INFINITY);
        let inside = drawn - (drawn - 2.0) / std::f32::consts::SQRT_2 + 0.5;
        let inside = inside.max(1.0 + half);
        let corners = [(left, bottom, 1.0, -1.0), (right, bottom, -1.0, -1.0)];
        let tops = [(left, top, 1.0, 1.0), (right, top, -1.0, 1.0)];
        for (x, y, sx, sy) in corners
            .into_iter()
            .chain(tops.into_iter().filter(|_| !docked))
        {
            let along = |d: f32| pixel(x + sx * d, y + sy * d);
            assert!(
                plate(along(inside)),
                "{at}: the plate into the corner at {x}, {y}"
            );
            // Outside the arc by more than a pixel's blending, where it's
            // round enough to have an outside.
            if drawn >= 3.0 {
                assert_eq!(
                    along(half),
                    behind,
                    "{at}: nothing past the corner at {x}, {y}"
                );
            } else {
                assert!(
                    !plate(along(half)),
                    "{at}: the square corner at {x}, {y} is the edge's"
                );
            }
        }
        if docked {
            // Square under the call's line, right into the row's top corners.
            for (x, inward) in [(left, 1.0), (right, -1.0)] {
                let inner = x + inward * (1.0 + half);
                assert!(
                    plate(pixel(inner, top + half)),
                    "{at}: the row's top at {x}"
                );
                assert!(
                    !plate(pixel(inner, top - half)),
                    "{at}: the call's line at {x}"
                );
            }
        }
    };
    let most = 200;
    for percent in [0, u32::from(crate::layout::CORNERS), most] {
        check(&app, false, percent);
    }
    phase(&mut app, backcord_core::voice::Phase::Connected);
    for percent in [0, u32::from(crate::layout::CORNERS), most] {
        check(&app, true, percent);
    }
    backcord_iced_kit::renderer::set_corners(u32::from(crate::layout::CORNERS));
}

#[test]
fn the_account_cards_carets_sit_at_the_middle_of_their_toggles() {
    use crate::call::{Event, Popup};
    let (mut app, _folder) = preview();
    // The account row as it is without Mic Test Button, on until turned off.
    app.layout.prefs.mic_test_button = Some(false);
    // The microphone's caret is the 16 px after its 32 px toggle, and a
    // press 8 px above or below the row's middle is on it.
    for off in [-8.0, 8.0] {
        let mut ui = account_card(&app);
        ui.point_at(iced::Point::new(174.0, row_middle() + off));
        ui.simulate(iced_test::simulator::click());
        assert!(
            ui.into_messages()
                .any(|message| matches!(message, Message::Call(Event::Open(Popup::Input)))),
            "{off} px from the middle"
        );
    }
}

/// The preview's Friends server as a Discord one, with a voice channel
/// beside Lounge for each kind Discord's server list leaves out: muted,
/// the inactive channel, a Stage, one hidden from this account, and one
/// holding only someone blocked.
fn voice_server(app: &mut App) {
    use backcord_core::chat::{Blocked, MarkKind, VoicePerson};
    let person = |id: &str, name: &str| VoicePerson {
        id: id.into(),
        name: name.into(),
        ..Default::default()
    };
    change(app, |state| {
        let lounge = state
            .rooms
            .iter()
            .find(|room| room.id == "lounge")
            .expect("Lounge")
            .clone();
        let left_out = |id: &str, set: &dyn Fn(&mut backcord_core::chat::ChatRoom)| {
            let mut room = (*lounge).clone();
            room.id = id.into();
            room.name = id.into();
            room.people = vec![person(&format!("{id}-1"), "Someone")];
            set(&mut room);
            Arc::new(room)
        };
        let extra = [
            left_out("quiet", &|room| room.muted = true),
            left_out("afk", &|_| {}),
            left_out("talks", &|room| room.mark.kind = MarkKind::Stage),
            left_out("staff", &|room| room.locked = true),
            left_out("den", &|room| room.people = vec![person("9", "Blocked")]),
        ];
        let server = Arc::make_mut(&mut state.servers[0]);
        server.discord = true;
        server.afk_channel = Some("afk".into());
        server
            .channels
            .extend(extra.iter().map(|room| room.id.clone()));
        state.rooms.extend(extra);
        let lounge = state
            .rooms
            .iter_mut()
            .find(|room| room.id == "lounge")
            .expect("Lounge");
        Arc::make_mut(lounge).people = vec![person("2", "Ann"), person("3", "Ben")];
        state.discord_blocked = vec![Blocked {
            id: "9".into(),
            name: "Blocked".into(),
            username: None,
            avatar: None,
        }];
    });
}

#[test]
fn a_server_with_people_in_voice_shows_a_speaker_as_discords_list_does() {
    use crate::rail::Media;
    let (mut app, _folder) = preview();
    let friends = |app: &App| {
        let item = app
            .rail
            .items
            .iter()
            .find(|item| item.id == "friends")
            .expect("Friends")
            .clone();
        let busy: Vec<String> = item.busy.0.iter().map(|room| room.id.clone()).collect();
        (item.media, item.call, busy)
    };
    assert_eq!(friends(&app), (None, false, vec![]));
    voice_server(&mut app);
    assert_eq!(
        friends(&app),
        (
            Some(Media::Voice),
            false,
            vec!["lounge".to_owned(), "quiet".to_owned(), "talks".to_owned()]
        ),
        "the speaker counts Lounge only; the card lists everyone in voice the \
         channel list shows, but the inactive, hidden and blocked-only channels"
    );
    let set_lounge = |app: &mut App, set: fn(&mut backcord_core::chat::VoicePerson)| {
        change(app, |state| {
            let lounge = state
                .rooms
                .iter_mut()
                .find(|room| room.id == "lounge")
                .expect("Lounge");
            set(&mut Arc::make_mut(lounge).people[0]);
        });
    };
    set_lounge(&mut app, |ann| ann.video = true);
    assert_eq!(friends(&app).0, Some(Media::Video), "a camera over a voice");
    set_lounge(&mut app, |ann| ann.streaming = true);
    assert_eq!(
        friends(&app).0,
        Some(Media::Screen),
        "a screen over a camera"
    );
    // A muted server shows no speaker, but its tooltip still lists them.
    change(&mut app, |state| {
        Arc::make_mut(&mut state.servers[0]).muted = true;
    });
    assert_eq!(
        friends(&app),
        (
            None,
            false,
            vec!["lounge".to_owned(), "quiet".to_owned(), "talks".to_owned()]
        )
    );
    // In a call there, it shows green whatever its mute, with this
    // account's own call's marks: no screen of its own, a camera in it.
    change(&mut app, |state| {
        state.voice.phase = backcord_core::voice::Phase::Connected;
        state.voice.room = Some("lounge".into());
    });
    assert_eq!(friends(&app).0, Some(Media::Video));
    assert!(friends(&app).1, "green");
}

#[test]
fn a_closed_folder_shows_a_speaker_only_for_this_accounts_call() {
    use crate::rail::{Event, Media};
    let (mut app, _folder) = preview();
    voice_server(&mut app);
    change(&mut app, |state| {
        for server in &mut state.servers {
            Arc::make_mut(server).folder = Some(backcord_core::chat::ServerFolder {
                id: "discord-folder:7".into(),
                name: None,
                color: None,
            });
        }
    });
    let folder = |app: &App| {
        let item = &app.rail.items[4];
        assert_eq!(item.id, "discord-folder:7");
        (item.media, item.call)
    };
    assert_eq!(folder(&app), (None, false), "others in voice don't mark it");
    change(&mut app, |state| {
        state.voice.phase = backcord_core::voice::Phase::Connected;
        state.voice.room = Some("party-voice".into());
    });
    assert_eq!(folder(&app), (Some(Media::Voice), true));
    // Open, the folder leaves it to its servers: Friends grey, Co-op green.
    let _ = app.update(Message::Rail(Event::Folder("discord-folder:7".into())));
    let marks: Vec<_> = app
        .rail
        .items
        .iter()
        .filter(|item| item.id == "friends" || item.id == "coop")
        .map(|item| (item.id.as_str(), item.media, item.call))
        .collect();
    assert_eq!(
        marks,
        [
            ("friends", Some(Media::Voice), false),
            ("coop", Some(Media::Voice), true)
        ]
    );
}

#[test]
fn servers_picked_with_ctrl_or_a_box_go_with_a_click_elsewhere() {
    use crate::rail::Event;
    let (mut app, _folder) = preview();
    let ctrl = |app: &mut App, on: bool| {
        let _ = app.update(Message::Modifiers(if on {
            iced::keyboard::Modifiers::CTRL
        } else {
            iced::keyboard::Modifiers::empty()
        }));
    };
    ctrl(&mut app, true);
    for id in ["friends", "coop"] {
        let _ = app.update(Message::Rail(Event::Press(id.into())));
    }
    assert_eq!(app.rail.picked, ["friends", "coop"]);
    assert!(app.rail.drag.is_none(), "a pick never drags");
    let _ = app.update(Message::Rail(Event::Elsewhere));
    assert_eq!(app.rail.picked.len(), 2, "with Ctrl, a click adds");
    ctrl(&mut app, false);
    let _ = app.update(Message::Rail(Event::Elsewhere));
    assert!(app.rail.picked.is_empty(), "a click elsewhere lets go");
    // A box over the whole rail picks every server.
    let all = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(72.0, 2000.0));
    let _ = app.update(Message::Rail(Event::Boxed(all, false)));
    let _ = app.update(Message::Rail(Event::Boxed(all, true)));
    assert!(app.rail.picked.len() >= 2, "{:?}", app.rail.picked);
    assert!(app.rail.boxing.is_none());
    // One left, as those of an account switched from, isn't picked still.
    change(&mut app, |state| {
        state.servers.retain(|server| server.id != "coop");
    });
    assert!(app.rail.picked.iter().any(|id| id == "friends"));
    assert!(!app.rail.picked.iter().any(|id| id == "coop"));
}

#[test]
fn a_busy_servers_tooltip_lists_its_voice_channels_under_the_pointer() {
    use crate::rail::Event;
    use iced::{Point, Rectangle, Size};
    let (mut app, _folder) = preview();
    // Below where a plain tooltip reaches: it is 32 px tall, centred on
    // the tile, and its shadow 12 px past that. The card reaches lower,
    // to the channel's faces.
    let below_name = |tile: Point| {
        Rectangle::new(
            Point::new(tile.x + 44.0, tile.y + 36.0),
            Size::new(160.0, 8.0),
        )
    };
    let tile = |ui: &mut iced_test::Simulator<'_, Message>| {
        // Friends is the tile above Co-op crew's.
        let coop = ui
            .find("CC")
            .expect("Co-op crew's tile")
            .visible_bounds()
            .expect("in view")
            .center();
        Point::new(coop.x, coop.y - crate::rail::TILE - crate::rail::GAP)
    };
    let _ = app.update(Message::Rail(Event::Point("friends".into(), true)));
    interact(&mut app, |ui| {
        let at = tile(ui);
        assert!(
            !super::hover_draws(ui, at, below_name(at)),
            "nobody in voice: just its name"
        );
    });
    voice_server(&mut app);
    interact(&mut app, |ui| {
        let at = tile(ui);
        assert!(
            super::hover_draws(ui, at, below_name(at)),
            "Lounge, with Ann's and Ben's faces"
        );
    });
}

/// A server's moving icon plays while its tile is pointed at, whatever
/// Messages' Animate choice says of GIFs and emoji, in an open folder too;
/// it rests after, and Reduce Motion keeps it still.
#[test]
fn a_pointed_servers_moving_icon_plays_whatever_gifs_do() {
    use crate::layout::Animate;
    let (mut app, _folder) = preview();
    let still = "https://cdn.discordapp.com/icons/1/a_c.webp?size=128";
    let moving = backcord_core::chat::moving_banner(still).expect("it moves");
    let picture = super::animated_emoji();
    change(&mut app, |state| {
        for server in &mut state.servers {
            if server.id == "friends" {
                Arc::make_mut(server).icon = Some(still.into());
            }
        }
        state.pictures.insert(still.into(), picture.clone());
        state.pictures.insert(moving.clone(), picture.clone());
    });
    let plays = |app: &App| {
        super::redraw(app);
        let at = Arc::as_ptr(&picture) as usize;
        let keys = app.win.pictures.players.keys();
        keys.iter().any(|key| key.0 == at)
    };
    app.shell.focused = false;
    assert!(!plays(&app), "at rest");
    for animate in [Animate::Focused, Animate::Pointed, Animate::Never] {
        app.layout.prefs.animate = animate;
        app.pointed.rail = Some("friends".into());
        assert!(plays(&app), "{animate:?}");
        app.pointed.rail = None;
        assert!(!plays(&app), "it rests after");
    }
    app.pointed.rail = Some("friends".into());
    app.layout.prefs.reduce_motion = Some(true);
    assert!(!plays(&app), "Reduce motion");
    app.layout.prefs.reduce_motion = None;
    change(&mut app, |state| {
        for server in &mut state.servers {
            Arc::make_mut(server).folder = Some(backcord_core::chat::ServerFolder {
                id: "discord-folder:7".into(),
                name: None,
                color: None,
            });
        }
    });
    app.pointed.rail = None;
    let open = crate::rail::Event::Folder("discord-folder:7".into());
    let _ = app.update(Message::Rail(open));
    app.pointed.rail = Some("friends".into());
    assert!(plays(&app), "in an open folder");
}

/// No face on a server's voice card is a hole: one whose avatar is all
/// see-through stands on a ground, one with none shows its letter, and
/// past the first six the last says how many more there are.
#[test]
fn every_face_on_a_voice_card_shows() {
    use backcord_core::chat::{Picture, Pixels, VoicePerson};
    let (mut app, _folder) = preview();
    let clear = "https://cdn.discordapp.com/avatars/1/clear.webp?size=128";
    let picture = Arc::new(Picture {
        width: 22,
        height: 22,
        rgba: Pixels::new(22, 22, vec![0; 22 * 22 * 4]),
        animation: None,
    });
    change(&mut app, |state| {
        state.pictures.insert(clear.into(), picture);
    });
    let people: Vec<VoicePerson> = (0..8)
        .map(|index| VoicePerson {
            id: index.to_string(),
            name: format!("{index}"),
            avatar: (index == 0).then(|| clear.to_owned()),
            ..Default::default()
        })
        .collect();
    let faces = |count: usize| {
        let shown: Vec<&VoicePerson> = people.iter().take(count).collect();
        iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(180.0, 26.0),
            crate::rail::voice_faces(&app, &shown),
        )
    };
    let mut ui = faces(8);
    assert!(ui.find("5").is_ok(), "the sixth, by its letter");
    assert!(ui.find("+2").is_ok(), "and how many more");
    // The middle of the see-through one is its ground, not its ring.
    let (width, _, rgba) = super::drawn(&mut faces(1));
    let scale = width as f32 / 180.0;
    let at = |x: f32, y: f32| {
        let at = ((y * scale) as usize * width as usize + (x * scale) as usize) * 4;
        [rgba[at], rgba[at + 1], rgba[at + 2]]
    };
    assert_ne!(at(13.0, 13.0), at(13.0, 1.0));
}

/// The faces past a server's fourth busy channel, and of someone sharing
/// far down them, are fetched as the first are; those only counted aren't,
/// nor someone blocked.
#[test]
fn a_voice_card_asks_for_the_faces_it_shows_and_no_others() {
    let (app, _folder) = preview();
    let state = app.client.state();
    let lounge = state
        .rooms
        .iter()
        .find(|room| room.id == "lounge")
        .expect("Lounge");
    let rooms = (0..9).map(|index| {
        let mut room = (**lounge).clone();
        room.people = vec![backcord_core::chat::VoicePerson {
            id: index.to_string(),
            avatar: Some(format!("face-{index}")),
            streaming: index == 8,
            ..Default::default()
        }];
        Arc::new(room)
    });
    let busy = crate::rail::Busy(rooms.collect());
    let hidden = std::collections::HashSet::from(["1"]);
    let asked: Vec<&str> = crate::rail::card_pictures(&busy, &hidden).collect();
    let shown = [
        "face-0", "face-2", "face-3", "face-4", "face-5", "face-6", "face-8",
    ];
    assert_eq!(asked, shown);
}

/// The sidebar's header ends where the conversation's does, so the lines
/// under them run on as one across the window, in every theme.
#[test]
fn the_sidebars_header_ends_level_with_the_conversations() {
    let (mut app, _folder) = preview();
    for theme in &backcord_core::theme::BUILT_IN {
        assert!(app.choose_theme(theme.id), "{}", theme.id);
        // Terminal's boxes have no header line to run on, and the era
        // themes' wallpaper shows through theirs.
        if crate::terminal::on(&app.theme) || crate::theme_kits::Kit::of(theme.id).is_some() {
            continue;
        }
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let (width, height, rgba) = super::drawn(&mut ui);
        let scale = width as f32 / app.shell.frame.width;
        // The first pixel down a column, from 40 px under the headers'
        // words, that isn't the header's ground: the line under it.
        let line = |x: f32| {
            let x = (x * scale) as usize;
            let pixel = |y: usize| {
                let at = (y * width as usize + x) * 4;
                &rgba[at..at + 4]
            };
            let from = (40.0 * scale) as usize;
            (from..height as usize)
                .find(|&y| pixel(y) != pixel(from))
                .map(|y| y as f32 / scale)
        };
        let side = line(crate::rail::WIDTH + 100.0);
        let chat = line(crate::conversation::navigation(&app.layout) + 100.0);
        assert_eq!(side, chat, "{}", theme.id);
        assert_eq!(side, Some(crate::header::HEIGHT), "{}", theme.id);
    }
}

/// The account's card at the window's foot lines up with the sidebar
/// over it, as one column, at any sidebar width, in a call and out of
/// one: as far in from the rail's left edge as from the sidebar's right,
/// its right edge where the channel rows end, on the sidebar's ground
/// on its right (not a strip of the rail's under the sidebar), and the
/// call's dock exactly as wide as the account's row.
#[test]
fn the_account_card_lines_up_with_the_sidebar_over_it() {
    use crate::account::{INSET, ROW};
    use backcord_core::voice::Phase;
    let _corners = super::CORNERS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    backcord_iced_kit::renderer::set_corners(100);
    let (mut app, _folder) = preview();
    let selected = {
        let state = app.client.state();
        let id = state.selected.clone().expect("a channel open");
        state
            .rooms
            .iter()
            .find(|room| room.id == id)
            .expect("the open channel")
            .name
            .clone()
    };
    for docked in [false, true] {
        if docked {
            phase(&mut app, Phase::Connected);
        }
        for width in [180.0, 304.0, 380.0] {
            app.layout.sidebar_width = Some(width);
            let _ = app.sync();
            let at = format!("{width} px wide{}", if docked { ", in a call" } else { "" });
            let across = crate::conversation::navigation(&app.layout);
            let frame = app.shell.frame;
            let mut ui =
                iced_test::Simulator::with_size(iced::Settings::default(), frame, app.view());
            let row_y = ui
                .find(selected.as_str())
                .unwrap_or_else(|_| panic!("{at}: {selected:?} in the sidebar"))
                .visible_bounds()
                .expect("in view")
                .center_y();
            let (width_px, height_px, rgba) = super::drawn(&mut ui);
            let scale = width_px as f32 / frame.width;
            let pixel = |x: f32, y: f32| {
                let (x, y) = ((x * scale) as usize, (y * scale) as usize);
                assert!(
                    x < width_px as usize && y < height_px as usize,
                    "{x}, {y} in the window"
                );
                let at = (y * width_px as usize + x) * 4;
                [rgba[at], rgba[at + 1], rgba[at + 2]]
            };
            let step = 1.0 / scale;
            // From `from` toward `to`, the first pixel unlike `from`'s.
            let edge = |from: f32, to: f32, y: f32| {
                let ground = pixel(from, y);
                let sign = (to - from).signum();
                let mut x = from;
                while (to - x) * sign > 0.0 {
                    if pixel(x, y) != ground {
                        return x;
                    }
                    x += sign * step;
                }
                panic!("{at}: no edge from {from} to {to} at {y}");
            };
            let half = step / 2.0;
            let bottom = frame.height - INSET;
            let account = bottom - 1.0 - ROW / 2.0;
            // The sidebar's ground beside the open channel's row.
            let side = across - half;
            let ground = pixel(side, row_y);
            let mut rows = vec![("the account's row", account)];
            if docked {
                // In the dock's foot, under its buttons, over the line
                // between it and the account's row.
                rows.push(("the call's dock", bottom - 1.0 - ROW - 1.0 - 4.0));
            }
            for (what, y) in rows {
                let left = edge(half, across / 2.0, y);
                let right = edge(side, across / 2.0, y) + step;
                assert!(
                    (left - INSET).abs() <= step,
                    "{at}: {what} starts {left} px in"
                );
                assert!(
                    (across - right - INSET).abs() <= step,
                    "{at}: {what} ends {} px from the sidebar's edge",
                    across - right
                );
                assert_eq!(
                    pixel(side, y),
                    ground,
                    "{at}: the sidebar's ground beside {what}"
                );
            }
            // The open channel's row ends where the card does.
            let row_end = edge(side, across / 2.0, row_y) + step;
            let card_end = edge(side, across / 2.0, account) + step;
            assert!(
                (row_end - card_end).abs() <= step,
                "{at}: the channel rows end at {row_end}, the card at {card_end}"
            );
        }
    }
}

/// The servers' icons in the rail are as round as Appearance's corner
/// roundness says, and its roundness of avatars and icons: square at 0
/// on either, Discord's rounded square as drawn.
#[test]
fn the_server_icons_follow_both_roundness_sliders() {
    let _corners = super::CORNERS_LOCK.lock();
    let (app, _folder) = preview();
    // The tile's ground at its middle's left, and at its corner, as far in
    // along the diagonal as `d`.
    let check = |percent: u32| {
        backcord_iced_kit::renderer::set_corners(percent);
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let tile = ui
            .find("CC")
            .expect("Co-op crew's tile")
            .visible_bounds()
            .expect("in view")
            .center();
        // Again just before it's drawn: choosing a theme elsewhere puts
        // the corners back.
        backcord_iced_kit::renderer::set_corners(percent);
        let (width, _height, rgba) = super::drawn(&mut ui);
        let scale = width as f32 / app.shell.frame.width;
        let pixel = |x: f32, y: f32| {
            let at = (((y * scale) as usize) * width as usize + (x * scale) as usize) * 4;
            [rgba[at], rgba[at + 1], rgba[at + 2]]
        };
        let half = crate::rail::TILE / 2.0;
        let (left, top) = (tile.x - half, tile.y - half);
        let ground = pixel(left + 2.0, tile.y);
        let corner = pixel(left + 1.5, top + 1.5);
        (ground, corner)
    };
    let (ground, corner) = check(0);
    assert_eq!(corner, ground, "square at 0");
    let (ground, corner) = check(100);
    assert_ne!(corner, ground, "Discord's rounded square as drawn");
    let (ground, corner) = check(200);
    assert_ne!(corner, ground, "rounder still");
    // Icons' roundness at 0 squares them, whatever the corners say.
    backcord_iced_kit::renderer::set_rounds(0);
    let (ground, corner) = check(200);
    backcord_iced_kit::renderer::set_rounds(100);
    assert_eq!(corner, ground, "square with the icons' roundness at 0");
    backcord_iced_kit::renderer::set_corners(u32::from(crate::layout::CORNERS));
}

/// A mutual group is no room of the server open, nor is a channel of Voice
/// Watch's of another one: both are gone to.
#[test]
fn a_group_or_a_watched_channel_opens_from_any_server() {
    let (mut app, _folder) = preview();
    let server = app.client.state().navigation.clone();
    let channel = app.client.state().selected.clone().expect("a channel");
    let rooms = app.client.state().rooms.iter();
    let dm = rooms
        .filter(|room| room.direct && !room.request)
        .map(|room| room.id.clone())
        .next()
        .expect("a DM");
    let _ = app.update(Message::Profile(crate::profile::Event::OpenGroup(
        dm.clone(),
    )));
    assert_eq!(app.client.state().selected, Some(dm));
    assert_eq!(app.client.state().navigation, Navigation::DirectMessages);
    let _ = app.update(Message::Settings(crate::settings::Event::Open(
        crate::settings::Section::Extras,
    )));
    let _ = app.update(Message::Settings(crate::settings::Event::OpenRoom(
        channel.clone(),
    )));
    assert_eq!(app.client.state().selected, Some(channel));
    assert_eq!(app.client.state().navigation, server);
}
