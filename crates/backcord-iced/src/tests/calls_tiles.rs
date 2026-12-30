//! The call's tiles: cameras and streams at the window's pixels, popped out
//! and full screen, and the names, marks and pills over them.

use backcord_core::{application::Action, voice};
use iced::{Point, Rectangle, Size};

use super::{calls::in_call, change, interact, preview, shows};
use crate::{
    app::App,
    call::{Event, Popup},
};

#[test]
fn cameras_are_made_at_the_windows_pixels_on_a_scaled_display() {
    let (mut app, _folder, _) = in_call();
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    super::change(&mut app, move |state| {
        state.voice.participants[0].video = Some(camera);
    });
    let (width, height) = feed.shown_at().expect("made for its tile");
    let id = app.shell.window.expect("the window");
    let _ = app.update(crate::app::Message::Shell(crate::shell::Event::Scaled(
        id, 2.0,
    )));
    let (wide, tall) = feed.shown_at().expect("made for its tile");
    assert!(
        wide.abs_diff(width * 2) <= 1 && tall.abs_diff(height * 2) <= 1,
        "{width}x{height} at 100%, {wide}x{tall} at 200%"
    );
}

/// Pop Out User: someone's camera in a window of its own, made at that
/// window's size, which can float above other apps; closing it gives the
/// tile back to the call, as does their camera going.
#[test]
fn a_camera_pops_out_into_its_own_window_and_back() {
    let (mut app, _folder, _) = in_call();
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(camera);
        state.voice.participants.push(bob);
    });
    app.video.put("preview-bob", (64, 36));
    let frame = app.shell.frame;
    let _ = crate::call::update(&mut app, Event::PopOut("preview-bob".into()));
    let id = app.call.popouts[0].id;
    assert_ne!(Some(id), app.shell.window, "a window of its own");
    assert_eq!(app.title(id), "Bob - BACKCORD");
    assert!(crate::call::stage::corner(&app) == crate::call::stage::Pip::None);
    // Resized, its camera is made at its size; the main window keeps its own.
    let _ = app.update(crate::app::Message::Shell(crate::shell::Event::ResizedIn(
        id,
        Size::new(800.0, 450.0),
    )));
    assert_eq!(app.shell.frame, frame);
    let scale = app.device_scale();
    assert_eq!(
        feed.shown_at(),
        Some((
            (800.0 * scale).round() as u32,
            (450.0 * scale).round() as u32
        ))
    );
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        Size::new(800.0, 450.0),
        app.view_of(id),
    );
    assert!(ui.find("Bob").is_ok(), "its name, under the pointer");
    drop(ui);
    let _ = crate::call::update(&mut app, Event::PopoutOnTop(id, true));
    assert!(app.call.popouts[0].on_top);
    // Asked for again, it comes to the front; another has its own window.
    let _ = crate::call::update(&mut app, Event::PopOut("preview-bob".into()));
    assert_eq!(app.call.popouts.len(), 1);
    super::change(&mut app, |state| {
        let mut amy = state.voice.participants[0].clone();
        amy.id = "preview-amy".into();
        amy.person = "amy".into();
        amy.user = "Amy".into();
        amy.local = false;
        amy.video = Some(backcord_core::picture::Feed::new());
        state.voice.participants.push(amy);
    });
    let _ = crate::call::update(&mut app, Event::PopOut("preview-amy".into()));
    assert_eq!(app.call.popouts.len(), 2);
    let amy = app.call.popouts[1].id;
    assert_eq!(app.title(amy), "Amy - BACKCORD");
    assert_eq!(app.title(id), "Bob - BACKCORD");
    let _ = crate::call::update(&mut app, Event::PopIn(amy));
    assert!(!crate::call::popout::is_popout(&app, amy), "hers alone");
    // Its close button returns it.
    let _ = app.update(crate::app::Message::Shell(
        crate::shell::Event::CloseRequested(id),
    ));
    assert!(app.call.popouts.is_empty());
    // Out again, it closes by itself as the camera goes.
    let _ = crate::call::update(&mut app, Event::PopOut("preview-bob".into()));
    assert_eq!(app.call.popouts.len(), 1);
    super::change(&mut app, |state| {
        state
            .voice
            .participants
            .retain(|person| person.id != "preview-bob");
    });
    assert!(app.call.popouts.is_empty());
}

/// `popout` resized to `size`, and that size in pixels.
fn popout_sized(app: &mut App, popout: iced::window::Id, size: Size) -> (u32, u32) {
    let _ = app.update(crate::app::Message::Shell(crate::shell::Event::ResizedIn(
        popout, size,
    )));
    let scale = app.device_scale();
    (
        (size.width * scale).round() as u32,
        (size.height * scale).round() as u32,
    )
}

/// A camera popped out while its tile shows too is made for whichever shows
/// it larger, so neither is blurred, and for the pop-out alone while the
/// main window is minimized.
#[test]
fn a_camera_popped_out_stays_sharp_in_its_larger_tile() {
    let (mut app, _folder, _) = in_call();
    let frame = app.shell.frame;
    let main = |app: &mut App, size| {
        let _ = app.update(crate::app::Message::Shell(crate::shell::Event::Resized(
            size,
        )));
    };
    main(&mut app, frame);
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(camera);
        state.voice.participants.push(bob);
    });
    app.video.put("preview-bob", (64, 36));
    app.call.focus = Some(crate::call::Focus::Person("preview-bob".into()));
    crate::call::stage::place_videos(&mut app);
    let large = feed.shown_at().expect("made for its tile");
    let _ = crate::call::update(&mut app, Event::PopOut("preview-bob".into()));
    let id = app.call.popouts[0].id;
    let small = popout_sized(&mut app, id, Size::new(320.0, 180.0));
    assert!(small.0 < large.0);
    assert_eq!(feed.shown_at(), Some(large), "its large tile stays sharp");
    // Taller than the tile, but the picture is smaller in it.
    let tall = popout_sized(&mut app, id, Size::new(300.0, 900.0));
    assert!(tall.1 > large.1);
    assert_eq!(feed.shown_at(), Some(large), "by the picture's own size");
    let huge = popout_sized(&mut app, id, Size::new(1600.0, 900.0));
    assert_eq!(feed.shown_at(), Some(huge), "the pop-out is the larger");
    let small = popout_sized(&mut app, id, Size::new(320.0, 180.0));
    assert_eq!(feed.shown_at(), Some(large), "back down as it shrinks");
    main(&mut app, Size::ZERO);
    assert_eq!(feed.shown_at(), Some(small), "its tile is out of sight");
    main(&mut app, frame);
    assert_eq!(feed.shown_at(), Some(large));
    let _ = crate::call::update(&mut app, Event::PopIn(id));
    assert_eq!(feed.shown_at(), Some(large));
}

/// Minimized a while, a camera went on being sent and decoded for nobody. Its
/// last picture is there as the window comes back, and it's asked for again.
#[test]
fn a_long_minimized_windows_cameras_rest() {
    let (mut app, _folder, _) = in_call();
    let frame = app.shell.frame;
    let shell = |app: &mut App, event| {
        let _ = app.update(crate::app::Message::Shell(event));
    };
    shell(&mut app, crate::shell::Event::Resized(frame));
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(camera);
        state.voice.participants.push(bob);
    });
    app.video.put("preview-bob", (64, 36));
    let shown = feed.shown_at();
    assert!(shown.is_some(), "made for its tile");
    shell(&mut app, crate::shell::Event::Resized(Size::ZERO));
    assert!(!app.shell.rested, "a short while changes nothing");
    let sized = app.shell.sized;
    shell(&mut app, crate::shell::Event::LongMinimized(sized));
    assert_eq!(feed.shown_at(), None, "not asked for");
    assert!(app.video.has("preview-bob"), "its last picture stays");
    shell(&mut app, crate::shell::Event::Resized(frame));
    assert_eq!(feed.shown_at(), shown, "asked for again");
    // Popped out, it's seen with the main window minimized.
    let _ = crate::call::update(&mut app, Event::PopOut("preview-bob".into()));
    let id = app.call.popouts[0].id;
    let out = popout_sized(&mut app, id, Size::new(320.0, 180.0));
    shell(&mut app, crate::shell::Event::Resized(Size::ZERO));
    let sized = app.shell.sized;
    shell(&mut app, crate::shell::Event::LongMinimized(sized));
    assert_eq!(feed.shown_at(), Some(out));
}

/// A stream popped out while its tile shows too is asked for at one size,
/// the larger, whichever window drew last.
#[test]
fn a_stream_popped_out_is_made_at_one_size_whichever_window_draws() {
    let (mut app, _folder, _) = in_call();
    let frames = std::sync::Arc::new(backcord_core::frames::Frames::create(64, 36).unwrap());
    let writer =
        backcord_core::frames::Writer::open(&frames.path().expect("its file")).expect("opened");
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.streaming = true;
        state.voice.participants.push(bob);
        state.voice.watching.push(voice::Watching {
            user: "bob".into(),
            name: "Bob".into(),
            opening: false,
            frames: Some(frames),
            viewers: Vec::new(),
            quality: None,
            paused: false,
            frozen: false,
        });
    });
    app.video.put("stream:bob", (64, 36));
    app.call.focus = Some(crate::call::Focus::Stream("bob".into()));
    crate::call::stage::place_videos(&mut app);
    let main = app.shell.window.expect("the window");
    let frame = app.shell.frame;
    // What the worker is asked for once that window drew.
    let asked = |app: &App, id, size| {
        super::drawn(&mut iced_test::Simulator::with_size(
            iced::Settings::default(),
            size,
            app.view_of(id),
        ));
        writer.shown().expect("a size asked for").0
    };
    let large = asked(&app, main, frame);
    let _ = crate::call::update(&mut app, Event::PopOut("stream:bob".into()));
    let id = app.call.popouts[0].id;
    let size = Size::new(1600.0, 900.0);
    let huge = popout_sized(&mut app, id, size);
    assert!(huge.0 > large.0);
    assert_eq!(asked(&app, id, size), huge);
    assert_eq!(asked(&app, main, frame), huge, "the tile takes it so too");
    let size = Size::new(320.0, 180.0);
    let small = popout_sized(&mut app, id, size);
    assert!(small.0 < large.0);
    assert_eq!(asked(&app, main, frame), large, "back down as it shrinks");
    assert_eq!(asked(&app, id, size), large, "its large tile stays sharp");
    let _ = popout_sized(&mut app, id, Size::new(1600.0, 900.0));
    let _ = crate::call::update(&mut app, Event::PopIn(id));
    assert_eq!(asked(&app, main, frame), large, "its tile's alone again");
}

/// Whether a call's tile has `words` on it: the channel list says LIVE by
/// whoever streams too.
fn on_a_tile(app: &App, words: &str) -> bool {
    use iced_test::selector::Candidate;
    let tile = iced::widget::Id::new(backcord_iced_kit::tile::TILE);
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let (mut tiles, mut said) = (Vec::new(), Vec::new());
    let _ = ui.find(|candidate: Candidate<'_>| {
        match candidate {
            Candidate::Container {
                id: Some(id),
                bounds,
                ..
            } if *id == tile => tiles.push(bounds),
            Candidate::Text {
                content,
                bounds,
                visible_bounds: Some(_),
                ..
            } if content == words => said.push(bounds),
            _ => {}
        }
        None::<()>
    });
    said.iter()
        .any(|bounds| tiles.iter().any(|tile| tile.contains(bounds.center())))
}

/// A stream watched and frozen says so in LIVE's place on its tile, with the
/// click back to live; its menu freezes it and saves its picture.
#[test]
fn a_frozen_stream_shows_the_way_back_to_live() {
    let (mut app, _folder, _) = in_call();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.streaming = true;
        state.voice.participants.push(bob);
        state.voice.watching.push(voice::Watching {
            user: "bob".into(),
            name: "Bob".into(),
            opening: false,
            frames: None,
            viewers: Vec::new(),
            quality: None,
            paused: false,
            frozen: false,
        });
    });
    app.call.focus = Some(crate::call::Focus::Stream("bob".into()));
    assert!(on_a_tile(&app, "LIVE"));
    assert!(!shows(&app, "Back to Live"));
    let _ = crate::call::update(&mut app, Event::StreamMenu("bob".into()));
    let labels = |app: &App| -> Vec<String> {
        let menu = app.win.menu.as_ref().expect("the stream's menu");
        menu.rows.iter().map(|row| row.label.to_string()).collect()
    };
    assert!(labels(&app).iter().any(|label| label == "Freeze Picture"));
    assert!(labels(&app).iter().any(|label| label == "Save Screenshot"));
    app.win.menu = None;
    super::change(&mut app, |state| state.voice.watching[0].frozen = true);
    assert!(on_a_tile(&app, "Back to Live"));
    assert!(!on_a_tile(&app, "LIVE"));
    let _ = crate::call::update(&mut app, Event::StreamMenu("bob".into()));
    assert!(labels(&app).iter().any(|label| label == "Back to Live"));
}

#[test]
fn a_camera_without_a_frame_yet_shows_a_placeholder_and_their_name() {
    let (mut app, _folder, _) = in_call();
    // Bob's camera is on, but no frame has come.
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(backcord_core::picture::Feed::new());
        state.voice.participants.push(bob);
    });
    assert!(crate::call::stage::voice_selected(&app), "the call's view");
    // His tile has his name at its foot, over a placeholder with the
    // cubes going round, until the first frame.
    assert!(shows(&app, "Bob"), "his tile's name");
    assert!(loading(&app), "the placeholder");
    app.video.put("preview-bob", (64, 36));
    assert!(!loading(&app), "his camera, from its first frame");
    assert!(shows(&app, "Bob"));
}

/// Someone joining, sorted before a camera in the list, or leaving moves
/// its tile: its last frame stays, it doesn't fade in again, and it's
/// still made for its tile.
#[test]
fn a_camera_stays_steady_as_people_come_and_go() {
    let (mut app, _folder, _) = in_call();
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(camera);
        state.voice.participants.push(bob);
    });
    app.video.put("preview-bob", (64, 36));
    let mut first = app.video.first("preview-bob").expect("his first frame");
    let template = app.client.state().voice.participants[1].clone();
    let person = move |id: String| {
        let mut person = template.clone();
        (person.id, person.person, person.user) = (id.clone(), id.clone(), id);
        person.video = None;
        person
    };
    let al = person("al".into());
    super::change(&mut app, move |state| {
        state.voice.participants.insert(1, al);
    });
    let steady = |app: &App, first| {
        app.video.has("preview-bob")
            && app.video.first("preview-bob") == Some(first)
            && feed.shown_at().is_some()
    };
    assert!(steady(&app, first), "Al joined before him");
    // A crowd before him that scrolls, scrolled down to him; then they
    // leave, and the rest fits.
    let crowd: Vec<_> = (0..30).map(|at| person(format!("crowd-{at}"))).collect();
    super::change(&mut app, move |state| {
        state.voice.participants.splice(1..1, crowd);
    });
    let (_, _, _, content) = crate::call::stage::stage(&app);
    let bottom = content - crate::call::stage::stage_size(&app).height;
    assert!(bottom > 0.0, "the crowd scrolls");
    let _ = app.update(crate::app::Message::Call(Event::Scrolled(bottom)));
    app.video.put("preview-bob", (64, 36));
    first = app.video.first("preview-bob").expect("his frame, in sight");
    assert!(steady(&app, first));
    super::change(&mut app, |state| {
        state
            .voice
            .participants
            .retain(|person| !person.id.starts_with("crowd-"));
    });
    assert!(steady(&app, first), "the crowd left while scrolled");
    assert_eq!(app.call.scrolled, 0.0, "nothing to scroll");
}

/// The decorations of those in the call show round their avatars and play
/// while it's in sight, one picture for all who wear the same; Reduce
/// motion holds them still, and hidden ones aren't asked for.
#[test]
fn decorations_play_on_the_calls_tiles_one_picture_for_all_who_share_it() {
    let (mut app, _folder, _) = in_call();
    let still = "https://cdn.discordapp.com/media/v1/collectibles-shop/9/static";
    let playing = crate::looks::animated_url(still);
    let moves = super::animated_emoji();
    let (at, picture) = (playing.clone(), moves.clone());
    super::change(&mut app, move |state| {
        let mut you = state.voice.participants[0].clone();
        you.video = None;
        you.decoration = Some(still.into());
        // Five people, so the grid has more than one row: one a bot, who
        // wears none.
        state.voice.participants = (0..5)
            .map(|index| {
                let mut person = you.clone();
                if index > 0 {
                    person.id = format!("preview-{index}");
                    person.person = format!("someone-{index}");
                    person.user = format!("Someone {index}");
                    person.local = false;
                }
                if index == 4 {
                    person.decoration = None;
                }
                person
            })
            .collect();
        state.pictures.insert(at, picture);
    });
    assert_eq!(
        crate::call::stage::decorations(&app),
        [still; 4],
        "all but the bot's"
    );
    let asked = |app: &App, url: &str| app.pictures_shown(false).iter().any(|got| got == url);
    assert!(asked(&app, still) && asked(&app, &playing));
    let players = |app: &App| {
        super::redraw(app);
        let address = std::sync::Arc::as_ptr(&moves) as usize;
        let keys = app.win.pictures.players.keys();
        keys.iter().filter(|key| key.0 == address).count()
    };
    app.layout.prefs.animate = crate::layout::Animate::Always;
    assert_eq!(players(&app), 1, "one for the four who wear it");
    app.layout.prefs.reduce_motion = Some(true);
    assert_eq!(players(&app), 0, "still");
    assert!(asked(&app, still) && !asked(&app, &playing));
    app.layout.prefs.reduce_motion = None;
    super::change(&mut app, |state| state.cosmetics.decorations = false);
    assert!(!asked(&app, still) && !asked(&app, &playing));
    assert_eq!(players(&app), 0, "turned off");
}

/// Whether a camera's placeholder shows on the stage.
fn loading(app: &App) -> bool {
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    ui.find(iced::widget::Id::new(crate::call::stage::CAMERA_LOADING))
        .is_ok()
}

/// With Phoenix's animations, the tiles slide to their new places when
/// someone joins, from where they were; a window resized moves them at
/// once, frame by frame.
#[test]
fn tiles_slide_when_people_come_but_not_when_the_window_resizes() {
    use backcord_iced_kit::widgets::tile_motion::Way;
    backcord_iced_kit::widgets::motion::set_phoenix(true);
    let (mut app, _folder, _) = in_call();
    let _ = app.view();
    let you = app.client.state().voice.participants[0].id.clone();
    let offset = |app: &App| {
        let glides = app.call.glides.borrow();
        glides.at.get(&you).map(|&(_, from, _)| from)
    };
    assert_eq!(offset(&app), Some(Way::HOME), "first shown in place");
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.local = false;
        state.voice.participants.push(bob);
    });
    let _ = app.view();
    let slid = offset(&app).expect("still there");
    assert_ne!(slid, Way::HOME, "glides from its old place and size");
    assert_eq!(
        app.call.glides.borrow().joined.len(),
        1,
        "the one who came grows in, the one there doesn't"
    );
    app.window = Size::new(app.window.width - 120.0, app.window.height);
    let _ = app.view();
    assert_eq!(offset(&app), Some(Way::HOME), "resized: at once");
    // Another made large: they glide too.
    crate::call::stage::focus_tile(&mut app, Some(0));
    let _ = app.view();
    assert_ne!(offset(&app), Some(Way::HOME), "to its place and size");
    crate::call::stage::focus_tile(&mut app, None);
    // Drawn, then gone: the one who left is still drawn on their way out.
    super::drawn(&mut iced_test::Simulator::with_size(
        iced::Settings::default(),
        app.shell.frame,
        app.view(),
    ));
    let (tiles, going) = app.call.leaving.count();
    assert!(tiles > 1 && going == 0, "{tiles} drawn, {going} going");
    super::change(&mut app, |state| {
        state.voice.participants.pop();
    });
    let _ = app.view();
    assert_eq!(app.call.leaving.count(), (tiles - 1, 1));
    // Off the stage nothing is kept.
    app.client.dispatch(Action::SelectRoom("general".into()));
    let _ = app.sync();
    crate::call::stage::place_videos(&mut app);
    assert_eq!(app.call.leaving.count(), (0, 0));
    assert!(app.call.glides.borrow().keys.is_empty());
    backcord_iced_kit::widgets::motion::set_phoenix(false);
}

#[test]
fn the_large_tile_full_screen_puts_the_window_full_screen() {
    use crate::app::Message;
    use iced::keyboard::{Key, key};
    let (mut app, _folder, _) = in_call();
    let id = app.shell.window.expect("a window");
    let _ = app.update(Message::Call(Event::Focus(Some(0))));
    assert_eq!(app.call.screen, None, "large isn't full screen");
    let _ = app.update(Message::Call(Event::Full(true)));
    assert_eq!(
        app.call.screen,
        Some((id, false)),
        "the window goes full screen"
    );
    // Escape leaves it, and the window goes back.
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(!app.call.full);
    assert_eq!(app.call.screen, None);
    // A window the desktop made full screen is left so.
    app.shell.full_screen = true;
    let _ = app.update(Message::Call(Event::Full(true)));
    assert_eq!(app.call.screen, Some((id, true)));
    // Leaving the call leaves full screen too.
    let _ = app.update(Message::Call(Event::Leave));
    assert!(!crate::call::stage::full_shown(&app));
    assert_eq!(app.call.screen, None);
}

/// With animations, the large tile goes over the whole screen in one move
/// from its place, and back: the window is drawn as it was, takes the
/// screen, and only then does the tile grow; back, it shrinks first. Turned
/// midway it goes back from where it is. Its camera is asked for at another
/// size only once it's over, and at rest nothing flies.
#[test]
fn the_large_tile_flies_to_the_whole_screen_and_back() {
    use crate::app::Message;
    use crate::call::{flight::of_window, stage::full_shown};
    use backcord_iced_kit::widgets::{come, flight::Phase, motion};
    use iced::keyboard::{Key, key};
    super::install_fonts();
    let (mut app, _folder, _) = in_call();
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.local = false;
        bob.video = Some(camera);
        state.voice.participants.push(bob);
    });
    app.video.put("preview-bob", (64, 36));
    let id = app.shell.window.expect("a window");
    app.call.focus = Some(crate::call::Focus::Person("preview-bob".into()));
    let _ = app.update(Message::Nothing);
    crate::call::stage::place_videos(&mut app);
    let small = feed.shown_at().expect("its tile shows");
    let draw = |app: &App| {
        super::drawn(&mut iced_test::Simulator::with_size(
            iced::Settings::default(),
            app.shell.frame,
            app.view(),
        ));
    };
    draw(&app);
    motion::set_phoenix(true);
    come::set_arrivals(true);
    let at = |app: &App| of_window(app).expect("on its way").at();
    let next = |app: &mut App| {
        let step = at(app).2;
        let _ = app.update(Message::Call(Event::Flight(step)));
    };

    let _ = app.update(Message::Call(Event::Full(true)));
    let (phase, path, step) = at(&app);
    assert_eq!(phase, Phase::Taking);
    assert!(!full_shown(&app), "the window shows as it was");
    assert_eq!(app.call.screen, None, "and is as large");
    let frame = app.shell.frame;
    assert!(path.home.width > 1.0 && path.home.width < frame.width);
    assert_eq!(path.frame(0.0, frame), path.home, "from its tile");
    draw(&app);
    let client = [frame.width as i32, frame.height as i32];
    let place = crate::ScreenPlace {
        at: [100, 50],
        client,
        screen: [client[0] + 400, client[1] + 300],
    };
    let _ = app.update(Message::Call(Event::FlightPlaced(step, Some(place))));
    assert_eq!(at(&app).0, Phase::Taking, "not drawn as it was yet");
    next(&mut app);
    let (phase, path, growing) = at(&app);
    assert_eq!(phase, Phase::Growing);
    assert!(full_shown(&app));
    assert_eq!(app.call.screen, Some((id, false)));
    let screen = Size::new(frame.width + 400.0, frame.height + 300.0);
    assert!((path.frame(0.0, screen).x - path.home.x - 100.0).abs() < 0.5);
    draw(&app);

    // Turned midway, and again.
    let _ = app.update(Message::Call(Event::Full(false)));
    assert_eq!(at(&app).0, Phase::Shrinking);
    assert!(full_shown(&app), "drawn until it's back");
    let _ = app.update(Message::Call(Event::Full(true)));
    assert_eq!(at(&app).0, Phase::Growing);
    let _ = app.update(Message::Call(Event::Flight(growing)));
    assert_eq!(at(&app).0, Phase::Growing, "an earlier part's end is late");
    assert_eq!(feed.shown_at(), Some(small), "asked for as it was");
    next(&mut app);
    assert!(of_window(&app).is_none(), "at rest");
    assert!(full_shown(&app));
    assert_ne!(feed.shown_at(), Some(small), "at the screen's size now");
    draw(&app);

    // Back, by Escape: first the tile, then the window.
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    let (phase, back, _) = at(&app);
    assert_eq!(phase, Phase::Shrinking);
    assert_eq!(app.call.screen, Some((id, false)), "the screen's still");
    assert!((back.home.x - path.home.x).abs() < 1.0);
    assert!((back.home.width - path.home.width).abs() < 1.0);
    draw(&app);
    next(&mut app);
    assert_eq!(at(&app).0, Phase::Back);
    assert_eq!(app.call.screen, None, "the window goes back");
    assert!(full_shown(&app), "under black");
    next(&mut app);
    assert_eq!(at(&app).0, Phase::Lifting);
    assert!(!full_shown(&app));
    draw(&app);
    next(&mut app);
    assert!(of_window(&app).is_none(), "at rest");
    assert_eq!(feed.shown_at(), Some(small));

    // The call over the whole screen goes the same way, and what's left
    // midway for want of a call goes back too.
    let _ = app.update(Message::Call(Event::Theatre(true)));
    assert_eq!(at(&app).0, Phase::Taking);
    let step = at(&app).2;
    // Drawn first, told where it is after.
    next(&mut app);
    assert_eq!(at(&app).0, Phase::Taking, "its place isn't told yet");
    let _ = app.update(Message::Call(Event::FlightPlaced(step, Some(place))));
    assert!(crate::call::stage::theatre_shown(&app));
    draw(&app);
    let _ = app.update(Message::Call(Event::Theatre(false)));
    assert_eq!(at(&app).0, Phase::Shrinking);
    for _ in 0..3 {
        next(&mut app);
    }
    assert!(of_window(&app).is_none());
    assert_eq!(app.call.screen, None);

    // Without them it's all at once.
    come::set_arrivals(false);
    motion::set_phoenix(false);
    let _ = app.update(Message::Call(Event::Full(true)));
    assert!(of_window(&app).is_none() && full_shown(&app));
    assert_eq!(app.call.screen, Some((id, false)));
}

/// A tile still gliding from a double click's first press flies from where
/// it's drawn then, and in a window that has the screen's size already, whose
/// size won't change, the way begins with the next frame.
#[test]
fn a_gliding_tile_flies_from_where_it_is_and_waits_for_no_size() {
    use crate::app::Message;
    use crate::call::flight::of_window;
    use backcord_iced_kit::widgets::{come, flight::Phase, motion, tile_motion::Way};
    super::install_fonts();
    let (mut app, _folder, _) = in_call();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.local = false;
        state.voice.participants.push(bob);
    });
    app.call.focus = Some(crate::call::Focus::Person("preview-bob".into()));
    super::drawn(&mut iced_test::Simulator::with_size(
        iced::Settings::default(),
        app.shell.frame,
        app.view(),
    ));
    motion::set_phoenix(true);
    come::set_arrivals(true);
    // Halfway: it's drawn 200 px left of its place, its glide only begun.
    let place = {
        let mut glides = app.call.glides.borrow_mut();
        let tile = glides.at.get_mut("preview-bob").expect("his tile");
        let to = Rectangle::new(
            tile.0.position() - iced::Vector::new(200.0, 0.0),
            tile.0.size(),
        );
        let ahead = std::time::Duration::from_secs(60);
        (tile.1, tile.2) = (Way::between(to, tile.0), motion::moment() + ahead);
        tile.0
    };
    let _ = app.update(Message::Call(Event::Full(true)));
    let at = |app: &App| of_window(app).expect("on its way").at();
    let (_, path, step) = at(&app);
    let stage = app.call.flights.stage_at.get();
    assert!((path.home.x - (stage.x + place.x - 200.0)).abs() < 1.0);
    assert!((path.home.width - place.width).abs() < 1.0);
    // As large as the screen: nothing of the window will change.
    let frame = app.shell.frame;
    let client = [frame.width as i32, frame.height as i32];
    let whole = crate::ScreenPlace {
        at: [0, 0],
        client,
        screen: client,
    };
    let _ = app.update(Message::Call(Event::FlightPlaced(step, Some(whole))));
    let _ = app.update(Message::Call(Event::Flight(step)));
    let (phase, path, _) = at(&app);
    assert_eq!(phase, Phase::Growing);
    assert!(path.covers(frame), "it has the screen: nothing to wait for");
    assert!((path.home.x - (stage.x + place.x - 200.0)).abs() < 1.0);
    // Never told, it begins all the same.
    let _ = app.update(Message::Call(Event::Full(false)));
    for _ in 0..3 {
        let step = at(&app).2;
        let _ = app.update(Message::Call(Event::Flight(step)));
    }
    let _ = app.update(Message::Call(Event::Full(true)));
    let step = at(&app).2;
    let _ = app.update(Message::Call(Event::Flight(step)));
    assert_eq!(at(&app).0, Phase::Taking);
    let _ = app.update(Message::Call(Event::Flight(step)));
    assert_eq!(at(&app).0, Phase::Growing);
    come::set_arrivals(false);
    motion::set_phoenix(false);
}

/// A video popped out goes over its whole screen the same way, and Escape
/// in its window brings it back.
#[test]
fn a_popped_out_video_flies_to_its_whole_screen_and_back() {
    use crate::app::Message;
    use backcord_iced_kit::widgets::{come, flight::Phase, motion};
    use iced::keyboard::{Key, key};
    let (mut app, _folder, _) = in_call();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.local = false;
        bob.video = Some(backcord_core::picture::Feed::new());
        state.voice.participants.push(bob);
    });
    let _ = app.update(Message::Call(Event::PopOut("preview-bob".into())));
    let id = app.call.popouts[0].id;
    motion::set_phoenix(true);
    come::set_arrivals(true);
    let at = |app: &App| {
        app.call.popouts[0]
            .flight
            .as_ref()
            .map(|flying| flying.at())
    };
    let next = |app: &mut App| {
        let step = at(app).expect("on its way").2;
        let _ = app.update(Message::Call(Event::Flight(step)));
    };
    let _ = app.update(Message::Call(Event::PopoutFull(id, true)));
    let (phase, _, step) = at(&app).expect("on its way");
    assert_eq!(phase, Phase::Taking);
    let _ = app.update(Message::Call(Event::FlightPlaced(step, None)));
    next(&mut app);
    assert!(app.call.popouts[0].taken, "its window has the screen");
    assert_eq!(app.call.screen, None, "BACKCORD's own hasn't");
    let _ = app.view_of(id);
    next(&mut app);
    assert!(at(&app).is_none() && app.call.popouts[0].over);
    let _ = app.update(Message::Shell(crate::shell::Event::Focused(id, true)));
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert_eq!(at(&app).map(|at| at.0), Some(Phase::Shrinking));
    next(&mut app);
    assert!(!app.call.popouts[0].taken);
    next(&mut app);
    next(&mut app);
    assert!(at(&app).is_none() && !app.call.popouts[0].over);
    come::set_arrivals(false);
    motion::set_phoenix(false);
}

/// A popped out window over its whole screen is on top only while it's in
/// front, Escape brings back the one with the keys, and one closed midway,
/// by the desktop or with a lost GPU, holds no video's size after it; made
/// again, it has the size it had before.
#[test]
fn popped_out_videos_full_screen_know_the_one_in_front_and_leave_nothing_held() {
    use crate::app::Message;
    use crate::shell::Event as Shell;
    use backcord_iced_kit::widgets::{come, motion};
    use iced::{
        keyboard::{Key, key},
        window::Level,
    };
    let (mut app, _folder, _) = in_call();
    super::change(&mut app, |state| {
        for name in ["bob", "amy"] {
            let mut person = state.voice.participants[0].clone();
            person.id = format!("preview-{name}");
            person.person = name.into();
            person.local = false;
            person.video = Some(backcord_core::picture::Feed::new());
            state.voice.participants.push(person);
        }
    });
    let _ = app.update(Message::Call(Event::PopOut("preview-bob".into())));
    let _ = app.update(Message::Call(Event::PopOut("preview-amy".into())));
    let (bob, amy) = (app.call.popouts[0].id, app.call.popouts[1].id);
    let focus = |app: &mut App, id, focused| {
        let _ = app.update(Message::Shell(Shell::Focused(id, focused)));
    };
    let own = app.call.popouts[0].size;
    focus(&mut app, bob, true);
    let _ = app.update(Message::Call(Event::PopoutFull(bob, true)));
    let _ = app.update(Message::Call(Event::PopoutFull(amy, true)));
    assert!(app.call.popouts.iter().all(|popout| popout.taken));
    let screen = Size::new(1920.0, 1080.0);
    let _ = app.update(Message::Shell(Shell::ResizedIn(bob, screen)));
    assert_eq!(app.call.popouts[0].size, screen);
    assert_eq!(app.call.popouts[0].own_size(), own);
    let level = |app: &App, at: usize| app.call.popouts[at].level();
    assert_eq!(level(&app, 0), Level::AlwaysOnTop);
    assert_eq!(level(&app, 1), Level::Normal);
    // Another app comes to the front, over it; Stay on Top still keeps it.
    focus(&mut app, bob, false);
    assert_eq!(level(&app, 0), Level::Normal);
    let _ = app.update(Message::Call(Event::PopoutOnTop(bob, true)));
    assert_eq!(level(&app, 0), Level::AlwaysOnTop);
    // Escape in the second's window is the second's.
    focus(&mut app, amy, true);
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(app.call.popouts[0].full && !app.call.popouts[1].full);

    motion::set_phoenix(true);
    come::set_arrivals(true);
    let _ = app.update(Message::Call(Event::PopoutFull(amy, true)));
    assert!(app.call.popouts[1].flight.is_some() && app.video.holding());
    let _ = app.update(Message::Shell(Shell::Closed(amy)));
    assert!(!app.video.holding(), "closed midway, it holds nothing");
    let _ = app.update(Message::Call(Event::PopoutFull(bob, false)));
    assert!(app.video.holding());
    let _ = app.update(Message::Shell(Shell::CloseLost));
    assert!(!app.video.holding());
    let lost = app.shell.lost.as_ref().expect("to be opened again");
    let [lost] = &lost.popouts[..] else {
        panic!("one was popped out: {:?}", lost.popouts);
    };
    assert_eq!(
        (lost.key.as_str(), lost.on_top, lost.size),
        ("preview-bob", true, own)
    );
    come::set_arrivals(false);
    motion::set_phoenix(false);
}

/// A double click on a tile takes it full screen, in the grid and large
/// alike, though the first click made it large or went back to the grid; a
/// third does nothing more. Two clicks apart in time are each their own.
#[test]
fn a_double_click_on_a_tile_takes_it_full_screen() {
    use crate::{
        app::Message,
        call::{Focus, stage::full_shown},
    };
    let bob = Focus::Person("preview-bob".into());
    for large in [false, true] {
        let (mut app, _folder, _) = in_call();
        super::change(&mut app, |state| {
            let mut bob = state.voice.participants[0].clone();
            bob.id = "preview-bob".into();
            bob.person = "bob".into();
            bob.local = false;
            state.voice.participants.push(bob);
        });
        let place = crate::call::stage::staged(&app)
            .slot(&bob)
            .expect("his tile");
        app.call.focus = large.then(|| bob.clone());
        app.pressed.set(Point::new(400.0, 300.0));
        let tile = |app: &mut App, to| {
            let _ = app.update(Message::Call(Event::Tile("preview-bob".into(), to)));
        };
        let [first, second] = if large {
            [None, Some(place)]
        } else {
            [Some(place), None]
        };
        // One click acts at once.
        tile(&mut app, first);
        assert_eq!(app.call.focus.is_some(), !large);
        assert!(!full_shown(&app));
        // Long after, another is one of its own.
        if let Some(clicked) = &mut app.call.clicked {
            clicked.age(std::time::Duration::from_secs(2));
        }
        tile(&mut app, second);
        assert_eq!(app.call.focus.is_some(), large);
        assert!(!full_shown(&app));
        if let Some(clicked) = &mut app.call.clicked {
            clicked.age(std::time::Duration::from_secs(2));
        }
        tile(&mut app, first);
        assert!(!full_shown(&app));
        tile(&mut app, second);
        assert!(full_shown(&app), "a double click");
        assert_eq!(app.call.focus, Some(bob.clone()));
        // A third, on what the window still shows or beside it.
        tile(&mut app, first);
        let _ = app.update(Message::Call(Event::Focus(None)));
        assert!(full_shown(&app));
        assert_eq!(app.call.focus, Some(bob.clone()));
        // Back by a double click on it: one more there does nothing either.
        let _ = app.update(Message::Call(Event::Full(false)));
        tile(&mut app, None);
        assert_eq!(app.call.focus, Some(bob.clone()), "still large");
    }
    // The first click moved the tiles: the second, where the first was, is
    // still the first's, whatever is there now.
    let (mut app, _folder, _) = in_call();
    super::change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.local = false;
        state.voice.participants.push(bob);
    });
    let you = app.client.state().voice.participants[0].id.clone();
    let place = crate::call::stage::staged(&app)
        .slot(&bob)
        .expect("his tile");
    app.pressed.set(Point::new(400.0, 300.0));
    let _ = app.update(Message::Call(Event::Tile(
        "preview-bob".into(),
        Some(place),
    )));
    let _ = app.update(Message::Call(Event::Tile(you.clone(), Some(0))));
    assert!(full_shown(&app));
    assert_eq!(app.call.focus, Some(bob));
    // Elsewhere, another's tile is only made large.
    let _ = app.update(Message::Call(Event::Full(false)));
    app.pressed.set(Point::new(40.0, 30.0));
    let _ = app.update(Message::Call(Event::Tile(you, Some(0))));
    assert!(!full_shown(&app));
}

/// A stream watched full screen that ends gives the grid back, and the next
/// tile made large is large, not full screen; Watch Stream on another keeps
/// full screen for that one.
#[test]
fn a_stream_ending_full_screen_doesnt_leave_the_next_tile_so() {
    use crate::call::{Focus, stage::full_shown};
    let (mut app, _folder, _) = in_call();
    let watched = |user: &str| voice::Watching {
        user: user.into(),
        name: user.into(),
        opening: false,
        frames: None,
        viewers: Vec::new(),
        quality: None,
        paused: false,
        frozen: false,
    };
    change(&mut app, |state| {
        for id in ["bob", "carl"] {
            let mut other = state.voice.participants[0].clone();
            other.id = id.into();
            other.person = id.into();
            other.local = false;
            other.streaming = true;
            state.voice.participants.push(other);
        }
        state.voice.watching = vec![watched("bob")];
    });
    app.call.focus = Some(Focus::Stream("bob".into()));
    let _ = crate::call::update(&mut app, Event::Full(true));
    assert!(full_shown(&app));
    // Another in its place, from Watch Stream, takes the screen over.
    let _ = crate::call::update(&mut app, Event::WatchOnly("carl".into()));
    change(&mut app, |state| {
        state.voice.watching = vec![watched("carl")];
    });
    assert_eq!(app.call.focus, Some(Focus::Stream("carl".into())));
    assert!(full_shown(&app));
    // It ends.
    change(&mut app, |state| state.voice.watching.clear());
    assert_eq!(app.call.focus, None);
    let _ = crate::call::update(&mut app, Event::Focus(Some(0)));
    assert!(app.call.focus.is_some());
    assert!(!full_shown(&app), "large, not full screen");
}

/// Watch Stream on another while one is full screen, which Discord refuses
/// before the window sees it watched: full screen kept for it goes, and a
/// later watch of the same stream isn't taken for the one asked for.
#[test]
fn a_refused_watch_stream_is_forgotten_at_the_refusal() {
    use crate::call::{Focus, stage::full_shown};
    let (mut app, _folder, _) = in_call();
    let watched = |user: &str| voice::Watching {
        user: user.into(),
        name: user.into(),
        opening: false,
        frames: None,
        viewers: Vec::new(),
        quality: None,
        paused: false,
        frozen: false,
    };
    change(&mut app, |state| {
        for id in ["bob", "carl"] {
            let mut other = state.voice.participants[0].clone();
            other.id = id.into();
            other.person = id.into();
            other.local = false;
            other.streaming = true;
            state.voice.participants.push(other);
        }
        state.voice.watching = vec![watched("bob")];
        // Refused once before: that isn't this time's answer.
        state.voice.unwatched = Some(("carl".into(), 1));
    });
    app.call.focus = Some(Focus::Stream("bob".into()));
    let _ = crate::call::update(&mut app, Event::Full(true));
    assert!(full_shown(&app));
    let _ = crate::call::update(&mut app, Event::WatchOnly("carl".into()));
    // Bob's stops for it.
    change(&mut app, |state| {
        state.voice.watching.clear();
        state.voice.unwatched = Some(("bob".into(), 2));
    });
    assert_eq!(app.call.watch_large.as_deref(), Some("carl"), "to come");
    assert!(app.call.full, "kept for it");
    change(&mut app, |state| {
        state.voice.unwatched = Some(("carl".into(), 3));
        state.voice.error = Some("Discord didn't start the stream.".into());
    });
    assert_eq!(app.call.watch_large, None);
    assert!(!app.call.full);
    let _ = crate::call::update(&mut app, Event::Focus(Some(0)));
    assert!(app.call.focus.is_some());
    assert!(!full_shown(&app), "large, not full screen");
    let _ = crate::call::update(&mut app, Event::Focus(None));
    change(&mut app, |state| {
        state.voice.watching = vec![watched("carl")];
    });
    assert_eq!(app.call.focus, None, "in its tile");
}

/// Disable Cameras turned on in Settings during a call: others' cameras
/// aren't made from then on, and the one full screen gives the grid back;
/// off, they're back at once.
#[test]
fn disable_cameras_acts_on_the_open_call_at_once() {
    use crate::call::{Focus, stage::full_shown};
    use crate::settings::{Event as Settings, Pref};
    let (mut app, _folder, _) = in_call();
    let feed = backcord_core::picture::Feed::new();
    let camera = feed.clone();
    let allowed = backcord_core::picture::Feed::new();
    let kept = allowed.clone();
    change(&mut app, move |state| {
        for (id, video) in [("video-bob", camera), ("video-carl", kept)] {
            let mut other = state.voice.participants[0].clone();
            other.id = id.into();
            other.person = id.into();
            other.local = false;
            other.video = Some(video);
            state.voice.participants.push(other);
        }
    });
    assert!(feed.shown_at().is_some(), "made for its tile");
    let voice = &mut app.layout.voice;
    voice.show_non_video = Some(false);
    // Enable Video let Carl's through.
    voice.video_on_people.insert("video-carl".into());
    app.call.focus = Some(Focus::Person("video-bob".into()));
    let _ = crate::call::update(&mut app, Event::Full(true));
    assert!(full_shown(&app));
    let _ = app.settings_apply(Settings::Pref(Pref::DisableCameras(true)));
    assert_eq!(feed.shown_at(), None, "not asked for");
    assert!(allowed.shown_at().is_some(), "let through");
    assert_eq!(app.call.focus, None);
    assert!(!full_shown(&app));
    let _ = app.settings_apply(Settings::Pref(Pref::DisableCameras(false)));
    assert!(feed.shown_at().is_some(), "back in its tile");
}

/// An Activity that didn't open says so in its menu while that's open, and
/// in a notice when it was joined from the channel list.
#[test]
fn an_activity_that_didnt_open_says_so_with_the_menu_closed() {
    use crate::call::activities::Event as Activity;
    let (mut app, _folder, _) = in_call();
    let failed = || Activity::Launched(Err("Discord refused it.".into()));
    app.client.app.state.notice = None;
    app.call.popup = Some(Popup::Activities);
    let _ = crate::call::activities::update(&mut app, failed());
    assert!(app.call.activities.error.is_some());
    assert_eq!(app.client.state().notice, None);
    app.call.activities.error = None;
    app.call.popup = None;
    let _ = crate::call::activities::update(&mut app, failed());
    assert_eq!(app.call.activities.error, None);
    assert_eq!(
        app.client.state().notice.as_deref(),
        Some("Discord refused it.")
    );
}

/// Disable Video on the person shown large, with only cameras' tiles shown:
/// their tile goes, and the grid comes back at once rather than an empty
/// full screen.
#[test]
fn a_large_tile_hidden_by_disable_video_gives_the_grid_back() {
    use crate::call::{Focus, stage::full_shown};
    let (mut app, _folder, _) = in_call();
    change(&mut app, |state| {
        for id in ["video-bob", "video-carl"] {
            let mut other = state.voice.participants[0].clone();
            other.id = id.into();
            other.person = id.into();
            other.local = false;
            other.video = Some(backcord_core::picture::Feed::new());
            state.voice.participants.push(other);
        }
    });
    app.layout.voice.show_non_video = Some(false);
    app.call.focus = Some(Focus::Person("video-bob".into()));
    let _ = crate::call::update(&mut app, Event::Full(true));
    assert!(full_shown(&app));
    crate::call::popups::person::show_video(&mut app, "video-bob", false);
    assert_eq!(app.call.focus, None);
    assert!(!full_shown(&app));
    let (slots, focused, _, _) = crate::call::stage::stage(&app);
    assert!(!slots.is_empty() && focused.is_none(), "Carl's tile");
}

#[test]
fn a_window_closed_with_the_large_tile_full_screen_opens_again_as_a_window() {
    use crate::app::Message;
    let (mut app, _folder, _) = in_call();
    let id = app.shell.window.expect("a window");
    let _ = app.update(Message::Call(Event::Focus(Some(0))));
    let _ = app.update(Message::Call(Event::Full(true)));
    // As the window said, once it was.
    app.shell.full_screen = true;
    // Closed, as to the tray.
    let _ = app.update(Message::Shell(crate::shell::Event::Closed(id)));
    assert!(!app.call.full, "the tile is back in the call");
    assert_eq!(app.call.screen, None);
    assert!(!app.shell.full_screen, "the next window isn't full screen");
}

/// The voice channel's call over the whole screen: its tiles alone, the
/// window full screen, the chat beside them once its button opens it, and
/// Escape or the button again back.
#[test]
fn a_voice_channels_call_goes_full_screen_with_its_chat_beside_it() {
    use crate::app::Message;
    use crate::call::stage::{stage_size, theatre_shown, voice_chat_width};
    use iced::keyboard::{Key, key};
    let (mut app, _folder, _) = in_call();
    let id = app.shell.window.expect("a window");
    assert!(crate::call::stage::voice_selected(&app));
    let _ = app.update(Message::Call(Event::Theatre(true)));
    assert!(theatre_shown(&app));
    assert_eq!(
        app.call.screen,
        Some((id, false)),
        "the window goes full screen"
    );
    assert_eq!(stage_size(&app), app.window, "the stage takes it all");
    // People's tiles end above the controls, which show over its foot.
    super::change(&mut app, |state| {
        for id in ["bob", "carl"] {
            let mut other = state.voice.participants[0].clone();
            other.id = id.into();
            other.person = id.into();
            other.local = false;
            state.voice.participants.push(other);
        }
    });
    let (_, _, tiles, _) = crate::call::stage::stage(&app);
    assert!(tiles.len() > 1, "a few people");
    let foot = tiles
        .iter()
        .map(|tile| tile.y + tile.height)
        .fold(0.0, f32::max);
    assert!(
        foot <= app.window.height - 90.0,
        "{foot} is under the controls"
    );
    let _ = app.view();
    // Its chat, from the top right, beside the tiles: a Discord channel's.
    super::change(&mut app, |state| {
        let lounge = state.rooms.iter_mut().find(|room| room.id == "lounge");
        std::sync::Arc::make_mut(lounge.expect("Lounge")).network =
            backcord_core::network::Network::Discord;
    });
    let _ = app.update(Message::Side(crate::sidebar::Event::VoiceChat(true)));
    assert!(app.client.state().voice_chat, "its chat opened");
    let _ = app.view();
    assert!(theatre_shown(&app), "still full screen");
    assert_eq!(
        stage_size(&app).width,
        app.window.width - voice_chat_width(&app)
    );
    // Escape goes back, and the window with it.
    let _ = app.update(Message::Key(
        Key::Named(key::Named::Escape),
        Default::default(),
    ));
    assert!(!app.call.theatre);
    assert_eq!(app.call.screen, None);
    // The button again, then another channel, goes back too.
    let _ = app.update(Message::Call(Event::Theatre(true)));
    let _ = app.update(Message::Call(Event::Theatre(false)));
    assert!(!theatre_shown(&app));
    let _ = app.update(Message::Call(Event::Theatre(true)));
    app.client
        .dispatch(backcord_core::application::Action::SelectRoom(
            "general".into(),
        ));
    let _ = app.update(Message::Nothing);
    assert!(!app.call.theatre, "left with the call's view");
    assert_eq!(app.call.screen, None);
}

/// Over the call full screen, its controls show while the pointer moves,
/// as in Discord's client: they go once it has been still a while (not
/// while a popup of theirs is open), come back as it moves again, and
/// their small arrow folds them away and brings them back.
#[test]
fn the_full_screen_calls_controls_show_while_the_pointer_moves() {
    use crate::app::Message;
    use crate::call::stage::{controls_awake, controls_away};
    use iced::{Settings, mouse};
    use iced_test::Simulator;
    use std::time::{Duration, Instant};
    let (mut app, _folder, _) = in_call();
    let _ = app.update(Message::Call(Event::Theatre(true)));
    assert!(controls_awake(&app), "they show as it goes full screen");
    // Still for a while, they go.
    let still = || Some(Instant::now() - Duration::from_secs(4));
    let _ = app.update(Message::Call(Event::Rest));
    assert!(controls_awake(&app), "not at once");
    app.call.stirred = still();
    let _ = app.update(Message::Call(Event::Rest));
    assert!(!controls_awake(&app), "gone once the pointer is still");
    assert!(controls_away(&app), "and the pointer with them");
    // The pointer moving over the call brings them back.
    let frame = app.shell.frame;
    interact(&mut app, |ui| {
        let at = Point::new(frame.width / 2.0, frame.height / 2.0);
        ui.point_at(at);
        ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved {
            position: at,
        })]);
    });
    assert!(controls_awake(&app), "back as the pointer moves");
    // The arrow over the bar, at the bottom's middle, folds them away.
    let arrow = Point::new(frame.width / 2.0, frame.height - (8.0 + 52.0 + 16.0) - 12.0);
    let pressed = |app: &App| -> Vec<Message> {
        let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
        ui.point_at(arrow);
        ui.simulate([
            iced::Event::Mouse(mouse::Event::CursorMoved { position: arrow }),
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ]);
        ui.into_messages().collect()
    };
    let messages = pressed(&app);
    assert!(
        messages
            .iter()
            .any(|message| matches!(message, Message::Call(Event::Fold(true)))),
        "the arrow folds them"
    );
    for message in messages {
        let _ = app.update(message);
    }
    assert!(app.call.folded);
    // Folded, the arrow alone shows, at the bottom: it brings them back.
    let arrow = Point::new(frame.width / 2.0, frame.height - 16.0 - 12.0);
    let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
    ui.point_at(arrow);
    ui.simulate([
        iced::Event::Mouse(mouse::Event::CursorMoved { position: arrow }),
        iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ]);
    let messages: Vec<Message> = ui.into_messages().collect();
    assert!(
        messages
            .iter()
            .any(|message| matches!(message, Message::Call(Event::Fold(false)))),
        "pointing up, it unfolds them"
    );
    for message in messages {
        let _ = app.update(message);
    }
    assert!(!app.call.folded);
    // A popup of theirs open keeps them.
    app.call.popup = Some(Popup::Input);
    app.call.stirred = still();
    let resting = crate::call::stage::controls_resting;
    assert_eq!(resting(&app), None, "nothing to look for meanwhile");
    let _ = app.update(Message::Call(Event::Rest));
    assert!(app.call.stirred.is_some(), "kept while a popup is open");
    app.call.popup = None;
    // No message until it has been still long enough.
    assert!(resting(&app).is_some_and(crate::call::stage::rested));
    assert!(!crate::call::stage::rested(Instant::now()));
    app.call.on_controls = true;
    assert_eq!(resting(&app), None, "they stay under the pointer");
    app.call.on_controls = false;
    // The large tile full screen has them too.
    let _ = app.update(Message::Call(Event::Theatre(false)));
    let _ = app.update(Message::Call(Event::Focus(Some(0))));
    let _ = app.update(Message::Call(Event::Full(true)));
    assert!(crate::call::stage::controls_resting(&app).is_some());
}

/// A DM's call goes over the whole screen too, its chat beside it from
/// the top right.
#[test]
fn a_dms_call_goes_full_screen_with_its_chat_beside_it() {
    use crate::app::Message;
    use crate::call::stage::{stage_size, theatre_chat, theatre_shown, voice_chat_width};
    let (mut app, _folder) = preview();
    super::change(&mut app, |state| {
        let riley = state
            .rooms
            .iter_mut()
            .find(|room| room.id == "riley")
            .expect("Riley's DM");
        std::sync::Arc::make_mut(riley).capabilities.dm_calls = true;
    });
    app.client
        .dispatch(backcord_core::application::Action::Open("riley".into()));
    let _ = app.sync();
    // In Riley's call.
    super::change(&mut app, |state| {
        state.voice.room = Some("riley".into());
        state.voice.phase = backcord_core::voice::Phase::Connected;
    });
    assert!(crate::call::stage::voice_here(&app), "in Riley's call");
    assert!(
        crate::call::stage::theatre_room(&app),
        "the DM's call is here"
    );
    let id = app.shell.window.expect("a window");
    let _ = app.update(Message::Call(Event::Theatre(true)));
    assert!(theatre_shown(&app));
    assert_eq!(app.call.screen, Some((id, false)));
    assert_eq!(stage_size(&app), app.window);
    let _ = app.view();
    let _ = app.update(Message::Call(Event::TheatreChat(true)));
    assert!(theatre_chat(&app));
    assert_eq!(
        stage_size(&app).width,
        app.window.width - voice_chat_width(&app)
    );
    let _ = app.view();
    let _ = app.update(Message::Call(Event::Theatre(false)));
    assert!(!theatre_shown(&app) && !app.call.theatre_chat);
    assert_eq!(app.call.screen, None);
}

/// Small tiles under a focused one: long and decorated names, the marks,
/// a stream's LIVE and its Watch Stream with the eye beside it all stay
/// inside their tiles, at any window size: a name too long is cut with "…"
/// and LIVE follows it whole.
#[test]
fn small_tiles_keep_names_and_badges_inside_them() {
    use iced_test::selector::Candidate;
    let (mut app, _folder, _) = in_call();
    let names = [
        "! masochista, whose name goes on and on",
        "\u{a9c1}\u{22b9} \u{1d4e8}\u{1d4d0}\u{1d4e2} \u{22b9}\u{a9c2} with a long tail",
        "\u{1f3a7} \u{1f3b8} BKDR RADIO and all its friends",
    ];
    super::change(&mut app, |state| {
        for (index, name) in names.iter().enumerate() {
            let mut other = state.voice.participants[0].clone();
            other.id = format!("preview-tile-{index}");
            other.person = format!("tile-{index}");
            other.user = (*name).into();
            other.local = false;
            other.muted = index == 2;
            other.deafened = index == 2;
            other.streaming = index == 0;
            state.voice.participants.push(other);
        }
    });
    let _ = crate::call::update(&mut app, Event::Focus(Some(0)));
    let tile_id = iced::widget::Id::new(backcord_iced_kit::tile::TILE);
    for (width, height) in [(1120.0, 760.0), (900.0, 600.0), (760.0, 560.0)] {
        app.shell.frame = Size::new(width, height);
        crate::window_bar::fit_window(&mut app);
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let (mut tiles, mut texts) = (Vec::new(), Vec::new());
        let _ = ui.find(|candidate: Candidate<'_>| {
            match candidate {
                Candidate::Container {
                    id: Some(id),
                    bounds,
                    ..
                } if *id == tile_id => tiles.push(bounds),
                Candidate::Text {
                    content,
                    bounds,
                    visible_bounds: Some(_),
                    ..
                } => texts.push((content.to_owned(), bounds)),
                _ => {}
            }
            None::<()>
        });
        let small = tiles.iter().filter(|tile| tile.height < 160.0).count();
        assert!(
            small >= 3,
            "small tiles under the focused one at {width}: {tiles:?}"
        );
        let tile_of = |bounds: &Rectangle| {
            tiles
                .iter()
                .find(|tile| tile.contains(bounds.center()))
                .copied()
        };
        let mut cut = 0;
        for (words, bounds) in &texts {
            let Some(tile) = tile_of(bounds) else {
                continue;
            };
            assert!(
                bounds.x >= tile.x - 0.5
                    && bounds.y >= tile.y - 0.5
                    && bounds.x + bounds.width <= tile.x + tile.width + 0.5
                    && bounds.y + bounds.height <= tile.y + tile.height + 0.5,
                "{words:?} inside its tile at {width}: {bounds:?} in {tile:?}"
            );
            cut += usize::from(words.ends_with('\u{2026}'));
            if words.starts_with("Watch") {
                // The eye, a glass button 10 px after it, fits too.
                assert!(
                    bounds.x + bounds.width + 10.0 + backcord_iced_kit::tile::BUTTON
                        <= tile.x + tile.width,
                    "Watch Stream leaves its eye room at {width}: {bounds:?} in {tile:?}"
                );
                // And it stays above the name's chip at the tile's foot.
                let chip = texts
                    .iter()
                    .filter(|(words, other)| words == "LIVE" && tile.contains(other.center()))
                    .map(|(_, other)| *other)
                    .next()
                    .expect("the stream's LIVE");
                assert!(
                    bounds.y + bounds.height <= chip.y,
                    "Watch Stream above the chip at {width}: {bounds:?} {chip:?}"
                );
            }
        }
        assert!(cut > 0, "the long names cut at {width}");
        // LIVE is whole, after its streamer's name and not over it.
        let live: Vec<_> = texts.iter().filter(|(words, _)| words == "LIVE").collect();
        assert!(!live.is_empty(), "the stream's LIVE at {width}");
        for (_, badge) in live {
            let tile = tile_of(badge).expect("in a tile");
            let name = texts
                .iter()
                .filter(|(words, bounds)| {
                    words.starts_with("! masochista")
                        && tile.contains(bounds.center())
                        && (bounds.center_y() - badge.center_y()).abs() < 8.0
                })
                .map(|(_, bounds)| *bounds)
                .next()
                .expect("its streamer's name beside it");
            assert!(
                badge.x >= name.x + name.width - 0.5,
                "LIVE after the name at {width}: {badge:?} {name:?}"
            );
        }
    }
}

/// As Phoenix's: with nothing large, every tile, a stream's too, is the
/// same 16:9 size in an even grid filling the stage; a stream begun with
/// the eye stays in its tile until a click makes it large, and one begun
/// with Watch Stream starts large.
#[test]
fn the_tiles_are_an_even_grid_until_one_is_clicked() {
    let (mut app, _folder, _) = in_call();
    super::change(&mut app, |state| {
        let first = state.voice.participants[0].clone();
        state.voice.participants.truncate(1);
        for index in 0..7 {
            let mut other = first.clone();
            other.id = format!("grid-{index}");
            other.person = format!("grid-{index}");
            other.user = format!("Grid {index}");
            other.local = false;
            other.streaming = index == 0;
            state.voice.participants.push(other);
        }
        state.voice.watching.push(voice::Watching {
            user: "grid-0".into(),
            name: "Grid 0".into(),
            opening: false,
            frames: None,
            viewers: Vec::new(),
            quality: None,
            paused: false,
            frozen: false,
        });
    });
    assert_eq!(app.call.focus, None, "a stream watched isn't made large");
    let (slots, focused, tiles, _) = crate::call::stage::stage(&app);
    assert_eq!((slots.len(), focused), (9, None));
    let first = tiles[0];
    for tile in &tiles {
        assert!(
            (tile.width - first.width).abs() <= 1.0 && (tile.height - first.height).abs() <= 1.0,
            "one size: {tiles:?}"
        );
    }
    assert!((first.height / first.width - 0.5625).abs() < 0.01, "16:9");
    let stage = crate::call::stage::stage_size(&app);
    let left = tiles.iter().map(|tile| tile.x).fold(f32::MAX, f32::min);
    let right = tiles
        .iter()
        .map(|tile| tile.x + tile.width)
        .fold(0.0, f32::max);
    let top = tiles.iter().map(|tile| tile.y).fold(f32::MAX, f32::min);
    let bottom = tiles
        .iter()
        .map(|tile| tile.y + tile.height)
        .fold(0.0, f32::max);
    assert!(
        (left - (stage.width - right)).abs() <= 1.0,
        "centred across"
    );
    assert!(
        (top - (stage.height - bottom)).abs() <= 1.0,
        "centred down: {tiles:?} in {stage:?}"
    );
    assert!(
        left <= backcord_iced_kit::style::GLOW_REACH + 1.0
            || top <= backcord_iced_kit::style::GLOW_REACH + 1.0,
        "filling the width or the height: {tiles:?} in {stage:?}"
    );
    let _ = crate::call::update(&mut app, Event::Focus(Some(0)));
    let (_, focused, large, _) = crate::call::stage::stage(&app);
    assert_eq!(focused, Some(0));
    assert!(large[0].width > large[1].width, "a click makes it large");
    // Watch Stream on one watched already shows it large.
    let _ = crate::call::update(&mut app, Event::Focus(None));
    let _ = crate::call::update(&mut app, Event::WatchOnly("grid-0".into()));
    let large = Some(crate::call::Focus::Stream("grid-0".into()));
    assert_eq!(app.call.focus, large);
    // And on one not watched yet, once it's watched.
    let _ = crate::call::update(&mut app, Event::Focus(None));
    super::change(&mut app, |state| state.voice.watching.clear());
    let _ = crate::call::update(&mut app, Event::WatchOnly("grid-0".into()));
    super::change(&mut app, |state| {
        state.voice.watching.push(voice::Watching {
            user: "grid-0".into(),
            name: "Grid 0".into(),
            opening: true,
            frames: None,
            viewers: Vec::new(),
            quality: None,
            paused: false,
            frozen: false,
        });
    });
    assert_eq!(app.call.focus, large, "Watch Stream starts it large");
}

/// Someone without a camera has their tile in the colour their avatar
/// makes as a whole, as Discord's Phoenix client draws it, worked out once
/// and kept with the avatar's picture; the theme's ground before it comes.
/// Their name sits on dark glass over it.
#[test]
fn a_tile_without_a_camera_takes_its_colour_from_the_avatar() {
    use backcord_core::chat::{Picture, Pixels};
    use iced_test::{Simulator, selector::Candidate};
    let (mut app, _folder, _) = in_call();
    let url = "https://cdn.discordapp.com/avatars/1/beige.png?size=64";
    super::change(&mut app, |state| {
        let person = &mut state.voice.participants[0];
        person.avatar = Some(url.into());
        person.video = None;
    });
    let raised = app.theme.raised;
    assert_eq!(
        crate::call::lights::avatar_ground(app.ctx(), Some(url)),
        raised
    );
    assert_eq!(crate::call::lights::avatar_ground(app.ctx(), None), raised);
    // Mostly beige with a little red: the beige most of it is.
    let rgba: Vec<u8> = (0..64 * 64)
        .flat_map(|at| {
            if at % 4 == 0 {
                [220, 20, 20, 255]
            } else {
                [0x8e, 0x7a, 0x6a, 255]
            }
        })
        .collect();
    let picture = std::sync::Arc::new(Picture {
        width: 64,
        height: 64,
        rgba: Pixels::new(64, 64, rgba),
        animation: None,
    });
    super::change(&mut app, |state| {
        state.pictures.insert(url.into(), picture.clone());
    });
    let beige = iced::Color::from_rgb8(0x8e, 0x7a, 0x6a);
    assert!(
        app.win.pictures.grounds.borrow().is_empty(),
        "not yet asked"
    );
    // The stage drawn asks for it, once.
    let ui = Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    drop(ui);
    assert!(
        !app.win.pictures.grounds.borrow().is_empty(),
        "the tile asked"
    );
    assert_eq!(
        crate::call::lights::avatar_ground(app.ctx(), Some(url)),
        beige
    );
    // With no profile theme, the tile is that colour, plain, as Phoenix's;
    // a profile's own colour, once its profile has come, wins over the
    // avatar's, and a profile theme runs its two colours down the tile.
    let id = app.client.state().voice.participants[0].person.clone();
    assert_eq!(crate::call::stage::tile_ground(&app, &id, Some(url)), beige);
    super::change(&mut app, |state| {
        state.profile_accents.insert(id.clone(), 0x0080_1010);
    });
    assert_eq!(
        crate::call::stage::tile_ground(&app, &id, Some(url)),
        crate::style::hex(0x0080_1010)
    );
    super::change(&mut app, |state| {
        state.profile_accents.clear();
    });
    // The name still shows over it.
    let mut ui = Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let name = app.client.state().voice.participants[0].user.clone();
    let mut named = false;
    let _ = ui.find(|candidate: Candidate<'_>| {
        if let Candidate::Text { content, .. } = candidate {
            named |= content == name;
        }
        None::<()>
    });
    assert!(named, "their name on the tile");
    drop(ui);
    // The picture let go of, its colour goes with it.
    drop(picture);
    super::change(&mut app, |state| {
        state.pictures.remove(url);
    });
    app.win.pictures.prune();
    assert!(app.win.pictures.grounds.borrow().is_empty(), "let go of");
}

/// A tile's muted and deafened marks are as the voice channel's list's:
/// light grey where the person set them, red where a server's moderator
/// did, which wins when both did, each named in its tooltip as Discord's.
#[test]
fn a_tile_tells_a_server_mute_from_ones_own() {
    use crate::pictures::Icon;
    let (mut app, _folder, _) = in_call();
    let set = |app: &mut App, muted, server_muted, deafened, server_deafened| {
        super::change(app, |state| {
            let person = &mut state.voice.participants[0];
            person.muted = muted;
            person.server_muted = server_muted;
            person.deafened = deafened;
            person.server_deafened = server_deafened;
        });
        let person = app.client.state().voice.participants[0].clone();
        crate::call::stage::person_marks(app, &person, false)
            .into_iter()
            .filter(|(icon, ..)| matches!(icon, Icon::MicOff | Icon::HeadphoneOff))
            .collect::<Vec<_>>()
    };
    let (grey, red) = (crate::tile::MARK, app.theme.danger);
    assert_eq!(set(&mut app, false, false, false, false), []);
    assert_eq!(
        set(&mut app, true, false, true, false),
        [
            (Icon::MicOff, grey, Some("Muted")),
            (Icon::HeadphoneOff, grey, Some("Deafened"))
        ],
        "self_mute and self_deaf"
    );
    assert_eq!(
        set(&mut app, true, true, true, true),
        [
            (Icon::MicOff, red, Some("Server Muted")),
            (Icon::HeadphoneOff, red, Some("Server Deafened"))
        ],
        "mute and deaf win over their own"
    );
    assert_eq!(
        set(&mut app, true, false, true, true),
        [
            (Icon::MicOff, grey, Some("Muted")),
            (Icon::HeadphoneOff, red, Some("Server Deafened"))
        ]
    );
}

/// Phoenix's foot of a tile: the name in a pill with the person's marks
/// before it (a phone while they're only on mobile), what they play in a
/// pill beside it. Someone whose fetched profile has a theme gets its
/// colours.
#[test]
fn a_tile_shows_marks_name_and_game_in_pills() {
    use backcord_core::chat::{Activity, ActivityKind};
    let (mut app, _folder, _) = in_call();
    // Someone else: the preview's call has only this account. Their own
    // id, as where people are online is the process's: under this
    // account's, the tests drawing the preview's call beside this one
    // would show the phone too.
    let at = 0;
    super::change(&mut app, |state| {
        let person = &mut state.voice.participants[at];
        person.local = false;
        person.id = "discord:7700000000000000042".into();
    });
    let id = app.client.state().voice.participants[at].id.clone();
    let user = backcord_core::application::network_id(&id).to_owned();
    backcord_core::platforms::learn(
        &user,
        &serde_json::json!({"client_status": {"mobile": "online"}}),
    );
    let game = Activity {
        kind: ActivityKind::Playing,
        name: "Grand Theft Auto VI".into(),
        details: None,
        state: None,
        party: None,
        party_id: None,
        application_id: None,
        start: None,
        end: None,
        large_image: None,
        large_text: None,
        small_image: None,
        small_text: None,
        url: None,
        link: None,
        emoji: None,
        buttons: Default::default(),
        session_id: None,
        joinable: false,
    };
    super::change(&mut app, |state| {
        state.voice.participants[at].video = None;
        state.voice.participants[at].muted = true;
        let person = state.voice.participants[at].clone();
        state.friends.push(backcord_core::chat::Friend {
            id: person.id.clone(),
            name: person.user.clone(),
            nickname: None,
            avatar: None,
            decoration: None,
            presence: None,
            activity: None,
            activities: std::sync::Arc::from([game.clone()]),
            since: None,
        });
        state
            .profile_themes
            .insert(person.id, [0x44_10_07, 0x06_01_00]);
    });
    let person = app.client.state().voice.participants[at].clone();
    assert_eq!(
        crate::call::stage::game(&app, &person).map(|game| &*game.name),
        Some("Grand Theft Auto VI")
    );
    assert_eq!(
        crate::call::stage::profile_theme(&app, &person.id),
        Some([0x44_10_07, 0x06_01_00])
    );
    assert_eq!(
        crate::call::stage::platform_mark(&id),
        Some(crate::pictures::Icon::Smartphone)
    );
    assert!(super::shows(&app, "Grand Theft Auto VI"), "the game's pill");
    assert!(super::shows(&app, &person.user), "the name's pill");
    backcord_core::platforms::set(&user, Default::default());
}

/// A watched stream's tile says when its streamer minimised the app and
/// when its picture comes much smaller than it was; under the pointer, its
/// size, frame rate and codec, as the details measure them.
#[test]
fn a_watched_streams_tile_says_how_it_comes() {
    let (mut app, _folder, _) = in_call();
    change(&mut app, |state| {
        let mut other = state.voice.participants[0].clone();
        other.id = "bob".into();
        other.person = "bob".into();
        other.user = "Bob".into();
        other.local = false;
        other.streaming = true;
        state.voice.participants.push(other);
        state.voice.watching.push(voice::Watching {
            user: "bob".into(),
            name: "Bob".into(),
            opening: false,
            frames: None,
            viewers: Vec::new(),
            quality: None,
            paused: false,
            frozen: false,
        });
    });
    let link = |height: u32| {
        voice::Link::new(move || voice::LinkStats {
            incoming: vec![voice::IncomingVideo {
                user: "bob".into(),
                stream: true,
                width: height * 16 / 9,
                height,
                fps: 30,
                kbps: 2000,
                decoded: None,
                inbound: Some(backcord_core::backcord_discord::inbound::InboundStats {
                    codec: "H264".into(),
                    ..Default::default()
                }),
            }],
            ..Default::default()
        })
    };
    app.client.app.state.voice.link = Some(link(1080));
    let _ = crate::call::update(&mut app, Event::Second);
    assert!(!shows(&app, "Reduced quality"));
    app.client.app.state.voice.link = Some(link(720));
    let _ = crate::call::update(&mut app, Event::Second);
    assert!(shows(&app, "Reduced quality"), "from 1080 to 720 lines");
    change(&mut app, |state| state.voice.watching[0].paused = true);
    assert!(shows(&app, "Bob minimised the app"));
    let (slots, _, _, _) = crate::call::stage::stage(&app);
    let place = slots
        .iter()
        .position(|slot| matches!(slot, crate::call::stage::Slot::Stream(_)))
        .expect("the stream's tile");
    assert!(!shows(&app, "1280×720 · 30 FPS · H264"));
    let _ = crate::call::update(&mut app, Event::Point(place, true));
    assert!(shows(&app, "1280×720 · 30 FPS · H264"));
    // Their next stream starts at 720 lines: that's all it ever was.
    let _ = crate::call::update(&mut app, Event::Point(place, false));
    let again = app.client.state().voice.watching[0].clone();
    change(&mut app, |state| state.voice.watching.clear());
    change(&mut app, |state| state.voice.watching.push(again));
    let _ = crate::call::update(&mut app, Event::Second);
    assert!(!shows(&app, "Reduced quality"));
}

/// The tile under the pointer goes with whoever it was, and never says the
/// pointer left it: the call's details aren't read for it any longer.
#[test]
fn a_tile_gone_from_under_the_pointer_is_let_go() {
    let (mut app, _folder, _) = in_call();
    let (slots, ..) = crate::call::stage::stage(&app);
    let _ = crate::call::update(&mut app, Event::Point(slots.len(), true));
    assert!(app.call.pointed.is_some());
    let _ = app.sync();
    assert_eq!(app.call.pointed, None);
}

/// This account's live screen says when the network's estimate holds it
/// back, and when it's encoded on the CPU though the GPU's encoder is
/// chosen.
#[test]
fn a_live_screen_says_what_holds_it_back() {
    use crate::call::details::{NETWORK_REDUCING, NO_HARDWARE, sending_info};
    let (mut app, _folder, _) = in_call();
    let stream = |engine: &str, estimate| voice::StreamStats {
        engine: engine.into(),
        codec: "H264".into(),
        width: 1920,
        height: 1080,
        fps: 60,
        target_kbps: 4000,
        pacing: Some(voice::Pacing {
            target_kbps: 4000,
            estimate_kbps: Some(estimate),
            ..voice::Pacing::default()
        }),
        ..Default::default()
    };
    let shown = |app: &mut App, stream| {
        app.call.details.stats = Some(voice::LinkStats {
            stream: Some(stream),
            ..Default::default()
        });
        sending_info(app).unwrap()
    };
    let (said, notices) = shown(&mut app, stream("h264_nvenc", 6000));
    assert_eq!(said, "1920×1080 · 60 FPS · H264");
    assert!(notices.is_empty());
    assert_eq!(
        shown(&mut app, stream("h264_nvenc", 2000)).1,
        [NETWORK_REDUCING]
    );
    assert_eq!(shown(&mut app, stream("x264", 6000)).1, [NO_HARDWARE]);
    app.layout.voice.gpu_encoding = Some(false);
    assert!(
        shown(&mut app, stream("x264", 6000)).1.is_empty(),
        "the CPU, as chosen"
    );
}

/// A small tile has neither the quality nor the warning written over its
/// name; the large one has both.
#[test]
fn a_small_tile_keeps_its_notes_to_a_sign() {
    use crate::call::{
        details::NO_HARDWARE,
        stage::{Slot, stage},
    };
    super::install_fonts();
    let (mut app, _folder, _) = in_call();
    change(&mut app, |state| {
        state.voice.sharing = Some(voice::Sharing {
            phase: voice::SharePhase::Live,
            frames: std::sync::Arc::new(backcord_core::frames::Frames::create(16, 16).unwrap()),
            viewers: vec![],
            blurred: false,
            showing: Default::default(),
        });
    });
    let slots = stage(&app).0;
    let own = slots.iter().position(|slot| *slot == Slot::OwnScreen);
    let other = slots.iter().position(|slot| *slot != Slot::OwnScreen);
    let own = own.expect("its tile");
    let quality = "1920×1080 · 60 FPS · H264";
    for (large, written) in [(other, false), (Some(own), true)] {
        let _ = crate::call::update(&mut app, Event::Focus(large));
        app.call.pointed = Some(own);
        app.call.details.stats = Some(voice::LinkStats {
            stream: Some(voice::StreamStats {
                engine: "x264".into(),
                codec: "H264".into(),
                width: 1920,
                height: 1080,
                fps: 60,
                target_kbps: 4000,
                ..Default::default()
            }),
            ..Default::default()
        });
        let tile = stage(&app).2[own];
        assert_eq!(tile.width >= 340.0, written, "{tile:?}");
        assert_eq!(super::present(&app, NO_HARDWARE), written);
        assert_eq!(super::present(&app, quality), written);
    }
}

/// Show what limits my stream: a line on this account's live screen, in
/// place of the network's notice where it says the same; nothing while off,
/// or while nothing limits it.
#[test]
fn a_live_screen_says_what_limits_it_once_asked_to() {
    use crate::call::details::NETWORK_REDUCING;
    use crate::settings::{Event as SettingsEvent, Section, voice::Event as VoiceEvent};
    let (mut app, folder, _) = in_call();
    change(&mut app, |state| {
        state.voice.sharing = Some(voice::Sharing {
            phase: voice::SharePhase::Live,
            frames: std::sync::Arc::new(backcord_core::frames::Frames::create(16, 16).unwrap()),
            viewers: vec![],
            blurred: false,
            showing: Default::default(),
        });
    });
    let line = voice::StreamStats {
        engine: "h264_nvenc".into(),
        fps: 60,
        target_kbps: 4000,
        sent_kbps: 3900,
        cap_kbps: 9000,
        better_codec: true,
        pacing: Some(voice::Pacing {
            target_kbps: 4000,
            estimate_kbps: Some(2000),
            backed_off: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    let stats = |stream: voice::StreamStats| {
        Some(voice::LinkStats {
            stream: Some(stream),
            ..Default::default()
        })
    };
    // The large tile: a small one has no room for the words.
    app.call.focus = Some(crate::call::Focus::OwnScreen);
    app.call.details.stats = stats(line.clone());
    let limited = "Limited by your connection";
    assert!(!shows(&app, limited), "off unless turned on");
    assert!(shows(&app, NETWORK_REDUCING));
    // Its switch is on Voice & Video: closed, Settings take no change.
    let set = |app: &mut App, on| {
        for event in [
            SettingsEvent::Open(Section::Voice),
            SettingsEvent::Voice(VoiceEvent::StreamLimit(on)),
            SettingsEvent::Close,
        ] {
            let _ = app.update(crate::app::Message::Settings(event));
        }
    };
    set(&mut app, true);
    assert!(
        crate::layout::Layout::read(folder.path())
            .voice
            .stream_limit_line
    );
    app.call.details.stats = stats(line.clone());
    assert!(shows(&app, limited));
    assert!(!shows(&app, NETWORK_REDUCING), "said once");
    // At its cap, only the codec is a viewer's: said while someone watches.
    let best = voice::StreamStats {
        target_kbps: 9000,
        sent_kbps: 8800,
        pacing: None,
        ..line
    };
    app.call.details.stats = stats(best.clone());
    let viewer = "Limited by a viewer's device";
    assert!(!shows(&app, viewer), "nobody watches");
    change(&mut app, |state| {
        if let Some(sharing) = &mut state.voice.sharing {
            sharing.viewers.push("8".into());
        }
    });
    app.call.details.stats = stats(best.clone());
    assert!(shows(&app, viewer));
    set(&mut app, false);
    app.call.details.stats = stats(best);
    assert!(!shows(&app, viewer));
}

/// The call grid's choices in the voice menus of its tiles: one's own
/// Show My Own Camera, Show Non-Video Participants and Hide Names, each
/// kept in `layout.json`.
#[test]
fn the_call_grid_hides_your_camera_those_without_one_and_the_names() {
    use crate::app::Message;
    use crate::call::stage::Slot;
    let (mut app, folder, room) = in_call();
    super::change(&mut app, move |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.user = "Bob".into();
        bob.local = false;
        bob.video = Some(backcord_core::picture::Feed::new());
        state.voice.participants.push(bob);
    });
    let people = |app: &App| {
        crate::call::stage::stage(app)
            .0
            .into_iter()
            .filter(|slot| matches!(slot, Slot::Person(_)))
            .count()
    };
    let me = app.client.state().voice.participants[0].person.clone();
    let choose = |app: &mut App, user: &str, label: &str| {
        let _ = crate::call::update(
            app,
            Event::Person(room.clone(), user.to_owned(), Point::new(400.0, 300.0)),
        );
        crate::menu_folds::unfold_all(app);
        let menu = app.win.menu.as_ref().expect("a voice menu");
        let at = menu.rows.iter().position(|row| row.label == label);
        if let Some(at) = at {
            let _ = app.update(Message::Menu(crate::menus::Event::Choose(at)));
        }
        app.win.menu = None;
        at.is_some()
    };
    let total = people(&app);
    assert!(
        !choose(&mut app, "bob", "Show My Own Camera"),
        "only in one's own menu"
    );
    assert!(choose(&mut app, &me, "Show Non-Video Participants"));
    assert_eq!(app.layout.voice.show_non_video, Some(false));
    assert_eq!(people(&app), total - 1, "this account films nothing");
    // Filming, its own tile is back, unless Show My Own Camera is off.
    let _ = crate::call::update(
        &mut app,
        Event::CameraPreview(crate::call::camera_preview::Event::Confirm),
    );
    assert_eq!(people(&app), total);
    assert!(choose(&mut app, &me, "Show My Own Camera"));
    assert_eq!(app.layout.voice.show_self_video, Some(false));
    assert_eq!(people(&app), total - 1);
    assert!(shows(&app, "Bob"));
    assert!(choose(&mut app, "bob", "Hide Names"));
    assert!(app.layout.voice.hide_tile_names);
    let again = super::start(&folder, true);
    assert_eq!(again.layout.voice.show_non_video, Some(false));
    assert_eq!(again.layout.voice.show_self_video, Some(false));
    assert!(again.layout.voice.hide_tile_names);
}

/// The preview's call with `count` people more, "Person 0" and on, in a
/// grid that scrolls, its tiles in their places already.
fn grid_of(count: usize) -> (App, tempfile::TempDir) {
    let (mut app, folder, _) = in_call();
    change(&mut app, |state| {
        let first = state.voice.participants[0].clone();
        let people = (0..count).map(|at| {
            let mut person = first.clone();
            person.id = format!("person-{at}");
            person.person.clone_from(&person.id);
            person.user = format!("Person {at}");
            person.local = false;
            person
        });
        state.voice.participants.extend(people);
    });
    settled(&mut app);
    (app, folder)
}

/// The tiles are where they were: none glides from another place.
fn settled(app: &mut App) {
    *app.call.glides.get_mut() = crate::call::Glides::default();
}

/// The people whose tiles are built, in view or not.
fn built(app: &App) -> std::collections::BTreeSet<String> {
    use super::{Candidate, Settings, Simulator};
    let room = crate::call::stage::stage_room(app);
    let stage = crate::call::stage::stage_view(app);
    let mut ui = Simulator::with_size(Settings::default(), room, stage);
    let mut built = std::collections::BTreeSet::new();
    let _ = ui.find(|candidate: Candidate<'_>| {
        if let Candidate::Text { content, .. } = candidate
            && content.starts_with("Person ")
        {
            built.insert(content.to_owned());
        }
        None::<()>
    });
    built
}

/// Those whose tiles are in sight, or within `beyond` of it.
fn near(app: &App, beyond: f32) -> std::collections::BTreeSet<String> {
    use crate::call::stage::{Slot, on_stage, stage, stage_room};
    let (slots, _, tiles, _) = stage(app);
    let height = stage_room(app).height;
    let top = app.call.scrolled;
    let people = on_stage(&app.client.state().voice);
    slots
        .iter()
        .zip(&tiles)
        .filter(|(_, tile)| tile.y < top + height + beyond && tile.y + tile.height > top - beyond)
        .filter_map(|(slot, _)| match slot {
            Slot::Person(at) => Some(people[*at].user.clone()),
            _ => None,
        })
        .filter(|name| name.starts_with("Person "))
        .collect()
}

/// Of a large call's tiles only those near the grid's viewport are built,
/// wherever it's scrolled to: all in sight, and as far beyond as a scroll
/// goes before it's told. All while they move to new places.
#[test]
fn a_large_calls_grid_builds_the_tiles_near_its_viewport() {
    use crate::call::stage::{stage, stage_room};
    let (mut app, _folder) = grid_of(80);
    let most = stage(&app).3 - stage_room(&app).height;
    assert!(most > 1000.0, "it scrolls: {most}");
    for scrolled in [0.0, most / 2.0, most] {
        let _ = crate::call::update(&mut app, Event::Scrolled(scrolled));
        let built = built(&app);
        let must = near(&app, crate::widgets::SETTLE_STEP);
        assert!(!must.is_empty());
        assert!(built.is_superset(&must), "at {scrolled}: {built:?}");
        assert_eq!(built, near(&app, crate::sync::MARGIN), "at {scrolled}");
        assert!(built.len() < 80, "{} at {scrolled}", built.len());
    }
}

/// The offsets the grid's scroll is told at: as each tile comes into sight
/// or leaves it, as its camera's pictures are asked for and let go.
#[test]
fn a_tile_into_sight_is_an_edge_of_the_grids_scroll() {
    use crate::call::stage::{shown_at, sight_edges};
    let tiles: Vec<Rectangle> = (0..40_u16)
        .map(|at| {
            let (column, row) = (f32::from(at % 3), f32::from(at / 3));
            Rectangle::new(
                Point::new(column * 310.0, row * 175.0),
                Size::new(302.0, 167.0),
            )
        })
        .collect();
    let height = 600.0;
    let edges = sight_edges(&tiles, height);
    let seen = |scrolled: f32| -> Vec<bool> {
        tiles
            .iter()
            .map(|tile| shown_at(*tile, scrolled, height, 1.0).is_some())
            .collect()
    };
    for step in 0..3000_u16 {
        let (from, to) = (f32::from(step) * 0.5, f32::from(step) * 0.5 + 0.5);
        let passed = edges.iter().any(|edge| (from..=to).contains(edge));
        assert!(passed || seen(from) == seen(to), "from {from} to {to}");
    }
}

/// What a view of a call of 50 costs, built and laid out, with every tile
/// built, as before, and with those near its viewport.
#[test]
#[ignore = "measures a large call's view; run it by name with --ignored --nocapture"]
fn large_call_view_cost() {
    use super::{Settings, Simulator};
    let (mut app, _folder) = grid_of(50);
    let mut time = |all: bool| {
        crate::call::stage::ALL_TILES.set(all);
        settled(&mut app);
        let mut times: Vec<std::time::Duration> = (0..100)
            .map(|_| {
                let started = std::time::Instant::now();
                drop(Simulator::with_size(
                    Settings::default(),
                    app.shell.frame,
                    app.view(),
                ));
                started.elapsed()
            })
            .collect();
        times.sort();
        times[times.len() / 2]
    };
    let (before, after) = (time(true), time(false));
    crate::call::stage::ALL_TILES.set(false);
    println!("a call of 50, view and layout: before {before:?}, after {after:?}");
}
