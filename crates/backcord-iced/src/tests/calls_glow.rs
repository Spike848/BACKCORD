//! What glows in a call: who speaks, flaming buttons, neon icons and avatars,
//! and Backy's fire.

use backcord_core::{application::Action, voice};
use iced::{Point, Size};

use super::calls::in_call;
use crate::{app::App, call::Event};

/// Themes' Flaming buttons (on as BACKCORD starts, off in the other
/// tests): the dock's and the account's buttons burn, their fire moving
/// only while moving pictures play and the window shows; muted and
/// a camera on still tell apart from rest, by their grounds; hovered, the
/// fire burns taller; and the buttons still press.
#[test]
fn flaming_buttons_burn_hold_still_and_keep_their_states() {
    use crate::app::Message;
    const WIDTH: f32 = 300.0;
    const ROOM: f32 = 320.0;
    let (mut app, _folder, _) = in_call();
    // The theme's own orange would pass for fire.
    super::green_rings(&mut app);
    // The account row as it is without Mic Test Button, on until turned off.
    app.layout.prefs.mic_test_button = Some(false);
    // Call Timer's clock ticks in the dock, still or not: off here.
    app.layout.prefs.call_timer = Some(false);
    app.layout.prefs.flaming_buttons = Some(true);
    assert_eq!(app.ctx().flames, Some(true), "on unless turned off, moving");
    app.shell.focused = false;
    assert_eq!(app.ctx().flames, Some(true), "out of focus too");
    app.layout.prefs.animate = crate::layout::Animate::Focused;
    assert_eq!(app.ctx().flames, Some(false), "unless Animate says so");
    app.shell.focused = true;
    app.layout.prefs.animate = crate::layout::Animate::Never;
    assert_eq!(app.ctx().flames, Some(false), "still without animations");
    app.layout.prefs.animate = crate::layout::Animate::Focused;
    fn card(app: &App) -> iced_test::Simulator<'_, Message> {
        iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(WIDTH, ROOM),
            iced::widget::container(crate::account::view(app.ctx()))
                .height(iced::Length::Fill)
                .align_y(iced::Alignment::End),
        )
    }
    let drawn = |app: &App, at: Option<Point>| {
        let mut ui = card(app);
        if let Some(at) = at {
            ui.point_at(at);
            ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                position: at,
            })]);
        }
        super::drawn(&mut ui)
    };
    // Bright fire's pixels: red, orange or yellow, little blue.
    let fiery = |pixel: &[u8]| pixel[0] > 180 && pixel[2] < 90 && pixel[0] >= pixel[1];
    let fire = |rgba: &[u8], rows: std::ops::Range<usize>, wide: usize| {
        rows.flat_map(|y| (0..wide).map(move |x| (y * wide + x) * 4))
            .filter(|&at| fiery(&rgba[at..at + 4]))
            .count()
    };
    let (wide, high, burning) = drawn(&app, None);
    let (wide, high) = (wide as usize, high as usize);
    let scale = wide as f32 / WIDTH;
    let all = fire(&burning, 0..high, wide);
    assert!(all > 400, "the buttons burn: {all}");
    // Moving, a later frame differs; still, it doesn't.
    std::thread::sleep(std::time::Duration::from_millis(250));
    assert_ne!(drawn(&app, None).2, burning, "the fire moves");
    app.shell.focused = false;
    let still = drawn(&app, None).2;
    std::thread::sleep(std::time::Duration::from_millis(250));
    assert_eq!(drawn(&app, None).2, still, "and holds still out of focus");
    app.layout.prefs.flaming_buttons = Some(false);
    let off = fire(&drawn(&app, None).2, 0..high, wide);
    assert!(off * 10 < all, "switched off, no fire: {off} {all}");
    app.layout.prefs.flaming_buttons = Some(true);

    // The account's row, and the microphone's half in it, as the card's
    // own test finds them.
    let row = ROOM - crate::account::INSET - 1.0 - crate::account::ROW / 2.0;
    let mic = Point::new(148.0, row);
    // The mean colour of a box, in the card's units.
    let mean = |rgba: &[u8], x: std::ops::Range<f32>, y: std::ops::Range<f32>| {
        let mut sum = [0.0f32; 3];
        let mut count = 0.0;
        let px = |v: f32| (v * scale) as usize;
        for row in px(y.start)..px(y.end) {
            for column in px(x.start)..px(x.end) {
                let at = (row * wide + column) * 4;
                for channel in 0..3 {
                    sum[channel] += f32::from(rgba[at + channel]);
                }
                count += 1.0;
            }
        }
        sum.map(|channel| channel / count)
    };
    let mic_box = |rgba: &[u8]| mean(rgba, 134.0..166.0, row - 14.0..row + 14.0);
    let rest = mic_box(&still);
    super::change(&mut app, |state| state.voice.muted = true);
    let muted = mic_box(&drawn(&app, None).2);
    assert!(
        muted[0] - muted[1] > rest[0] - rest[1] + 25.0,
        "muted, its ground and icon red: {muted:?} {rest:?}"
    );
    super::change(&mut app, |state| state.voice.muted = false);
    // The dock's camera, its first wide button: amber while on.
    let camera = |app: &App| {
        let rgba = drawn(app, None).2;
        // The dock's buttons sit over the account's row and its edge.
        let foot = ROOM - crate::account::INSET - 1.0 - crate::account::ROW - 1.0 - 12.0;
        mean(&rgba, 24.0..34.0, foot - 24.0..foot - 8.0)
    };
    super::change(&mut app, |state| {
        state.voice.can_film = true;
        state.voice.camera_phase = voice::CameraPhase::Off;
    });
    let camera_off = camera(&app);
    super::change(&mut app, |state| {
        state.voice.camera_phase = voice::CameraPhase::On;
    });
    let camera_on = camera(&app);
    assert!(
        camera_on[1] > camera_off[1] + 8.0,
        "a camera on, its ground amber: {camera_on:?} {camera_off:?}"
    );

    // Hovered, the fire over the microphone burns taller.
    let above = |rgba: &[u8]| {
        let top = row - 16.0;
        let rows = ((top - 10.0) * scale) as usize..(top * scale) as usize;
        rows.flat_map(|y| {
            ((134.0 * scale) as usize..(183.0 * scale) as usize).map(move |x| (y * wide + x) * 4)
        })
        .filter(|&at| fiery(&rgba[at..at + 4]))
        .count()
    };
    let calm = above(&drawn(&app, None).2);
    let hovered = above(&drawn(&app, Some(mic)).2);
    assert!(hovered > calm, "taller under the pointer: {hovered} {calm}");

    // And the microphone still mutes.
    let mut ui = card(&app);
    ui.point_at(mic);
    let _ = ui.simulate(iced_test::simulator::click());
    let pressed: Vec<Message> = ui.into_messages().collect();
    assert!(
        pressed
            .iter()
            .any(|message| matches!(message, Message::Account(crate::account::Event::Mute))),
        "the microphone still mutes"
    );
}

/// A speaking tile glows round its edge in neon whether it is one plain
/// colour or runs down a profile theme's two.
#[test]
fn a_themed_tile_glows_as_a_plain_one_does() {
    let (mut app, _folder, _) = in_call();
    let person = app.client.state().voice.participants[0].person.clone();
    let draw = |app: &App| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        super::drawn(&mut ui).2
    };
    let speaking = |app: &mut App, speaking: bool| {
        super::change(app, |state| {
            let first = &mut state.voice.participants[0];
            first.speaking = speaking.into();
            first.muted = false;
            first.connected = true;
            first.video = None;
        });
    };
    // How many pixels speaking changes: the ring and its glow.
    let glowing = |app: &mut App| {
        speaking(app, false);
        let quiet = draw(app);
        speaking(app, true);
        let loud = draw(app);
        quiet
            .chunks(4)
            .zip(loud.chunks(4))
            .filter(|(quiet, loud)| quiet != loud)
            .count()
    };
    let plain = glowing(&mut app);
    super::change(&mut app, |state| {
        state
            .profile_themes
            .insert(person.clone(), [0x00fe_2600, 0x0000_0000]);
    });
    let themed = glowing(&mut app);
    assert!(plain > 0, "the plain tile changes as they speak");
    assert!(
        themed * 10 >= plain * 9,
        "the themed tile glows as the plain one: {themed} pixels against {plain}"
    );
}

/// Someone who starts or stops speaking shows on their tile and their row
/// in the view already built: a redraw is all it takes. Only what's made
/// from who speaks asks for the view again. The one test that turns lights,
/// as what they ask for is kept for the whole process.
#[test]
fn who_speaks_shows_with_only_a_redraw() {
    let (mut app, _folder, room) = in_call();
    super::green_rings(&mut app);
    // Their row is there at once: gliding in, it wouldn't be drawn yet.
    crate::widgets::motion::set_reduce_motion(true);
    super::change(&mut app, |state| {
        let you = &mut state.voice.participants[0];
        you.speaking = false.into();
        you.muted = false;
        you.connected = true;
        you.video = None;
        let person = backcord_core::chat::VoicePerson {
            id: you.person.clone(),
            name: you.user.clone(),
            ..Default::default()
        };
        let lounge = state
            .rooms
            .iter_mut()
            .find(|listed| listed.id == room)
            .expect("Lounge");
        std::sync::Arc::make_mut(lounge).people = vec![person];
    });
    crate::widgets::motion::set_reduce_motion(false);
    let light = app.client.state().voice.participants[0].speaking.clone();
    let mut ui =
        iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
    let (width, height, quiet) = super::drawn(&mut ui);
    voice::changed();
    voice::turn([(&light, true)]);
    assert_eq!(voice::changed(), voice::Asks::Redraw);
    let (_, _, loud) = super::drawn(&mut ui);
    // How many pixels changed over the account's card, in the channel list
    // and on the stage; the picture is twice the window's size.
    let foot = height - 2 * 140;
    let changed = |from: u32, to: u32| {
        (0..foot)
            .flat_map(|y| (from..to).map(move |x| ((y * width + x) * 4) as usize))
            .filter(|at| quiet[*at..at + 4] != loud[*at..at + 4])
            .count()
    };
    assert!(changed(0, 2 * 300) > 50, "their row in the channel list");
    assert!(changed(2 * 450, width) > 500, "their tile on the stage");
    drop(ui);
    // Fake Mute Detector's mark comes and goes, so the view is made again.
    let mut muted = app.client.state().voice.participants[0].clone();
    (muted.local, muted.muted) = (false, true);
    assert!(crate::call::stage::fake_muted(&muted));
    voice::turn([(&light, false)]);
    assert_eq!(voice::changed(), voice::Asks::View);
}

/// A speaking tile's glow fades out to nothing, never cut: above the top
/// row, where the stage's edge is, and over the tile beside it, which is
/// drawn after it, at the strongest glow.
#[test]
fn a_speaking_tiles_glow_fades_out_and_is_never_cut() {
    use iced_test::selector::Candidate;
    let _glow = super::CORNERS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (mut app, _folder, _) = in_call();
    super::green_rings(&mut app);
    // After the window, which sets it as Appearance keeps it.
    backcord_iced_kit::style::set_glow(100);
    // Two rows of three in a wide window, as tall as the stage lets them.
    super::change(&mut app, |state| {
        for index in 0..5 {
            let mut other = state.voice.participants[0].clone();
            other.id = format!("preview-glow-{index}");
            other.person = format!("glow-{index}");
            other.local = false;
            state.voice.participants.push(other);
        }
        for (index, person) in state.voice.participants.iter_mut().enumerate() {
            person.speaking = (index == 0).into();
            person.muted = false;
            person.connected = true;
            person.video = None;
        }
    });
    app.shell.frame = Size::new(1600.0, 640.0);
    crate::window_bar::fit_window(&mut app);
    let (_, _, rects, _) = crate::call::stage::stage(&app);
    assert!(
        (rects[0].y - backcord_iced_kit::style::GLOW_REACH).abs() <= 1.0,
        "the top row at the stage's edge: {rects:?}"
    );
    assert_eq!(rects[0].y, rects[1].y, "side by side: {rects:?}");
    let tile_id = iced::widget::Id::new(backcord_iced_kit::tile::TILE);
    let draw = |app: &App| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let mut tiles = Vec::new();
        let _ = ui.find(|candidate: Candidate<'_>| {
            if let Candidate::Container {
                id: Some(id),
                bounds,
                ..
            } = candidate
                && *id == tile_id
            {
                tiles.push(bounds);
            }
            None::<()>
        });
        (tiles, super::drawn(&mut ui))
    };
    let (tiles, (width, _, loud)) = draw(&app);
    super::change(&mut app, |state| {
        state.voice.participants[0].speaking = false.into();
    });
    let (_, (_, _, quiet)) = draw(&app);
    let first = *tiles
        .iter()
        .min_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap())
        .expect("the tiles");
    let live = app.theme.live;
    // How much of the glow's green covers the pixel at (x, y), the
    // window's pixels being twice its units.
    let glow = |x: f32, y: f32| {
        let at = ((y as u32 * width + x as u32) * 4 + 1) as usize;
        let (lit, under) = (f32::from(loud[at]), f32::from(quiet[at]));
        let green = live.g * 255.0;
        if (green - under).abs() < 8.0 {
            return 0.0;
        }
        ((lit - under) / (green - under)).clamp(0.0, 1.0)
    };
    // From the tile's edge outwards, a pixel at a time, `steps` of them.
    let fades = |from: (f32, f32), step: (f32, f32), steps: u32, place: &str| {
        let seen: Vec<f32> = (0..steps)
            .map(|at| glow(from.0 + step.0 * at as f32, from.1 + step.1 * at as f32))
            .collect();
        assert!(seen[0] > 0.1, "it glows {place}: {seen:?}");
        assert!(*seen.last().unwrap() < 0.01, "to nothing {place}: {seen:?}");
        for pair in seen.windows(2) {
            assert!(
                pair[1] <= pair[0] + 0.01 && pair[0] - pair[1] < 0.04,
                "it fades out smoothly {place}, never cut: {seen:?}"
            );
        }
    };
    let reach = 2 * backcord_iced_kit::style::GLOW_REACH as u32 + 4;
    let middle = (first.x + first.width / 2.0) * 2.0;
    fades(
        (middle, first.y * 2.0 - 1.0),
        (0.0, -1.0),
        reach,
        "above the top row",
    );
    let across = (first.y + first.height / 2.0) * 2.0;
    fades(
        (first.x * 2.0 - 1.0, across),
        (-1.0, 0.0),
        reach,
        "by the stage's edge",
    );
    fades(
        ((first.x + first.width) * 2.0, across),
        (1.0, 0.0),
        reach,
        "over the tile beside it",
    );
    backcord_iced_kit::style::set_glow(backcord_iced_kit::style::DEFAULT_GLOW);
}

/// A speaking avatar's glow fades out to nothing, never cut by its row or
/// card: in the voice channel's list and on the account's card, at the
/// strongest glow.
#[test]
fn a_speaking_avatars_glow_fades_out_in_the_list_and_on_the_card() {
    let _glow = super::CORNERS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (mut app, _folder, room) = in_call();
    super::green_rings(&mut app);
    // After the window, which sets it as Appearance keeps it.
    backcord_iced_kit::style::set_glow(100);
    let you = app.client.state().voice.participants[0].clone();
    // Their row is there at once: gliding in, it wouldn't be drawn yet.
    crate::widgets::motion::set_reduce_motion(true);
    super::change(&mut app, |state| {
        let lounge = state
            .rooms
            .iter_mut()
            .find(|listed| listed.id == room)
            .expect("Lounge");
        std::sync::Arc::make_mut(lounge).people = vec![backcord_core::chat::VoicePerson {
            id: you.person.clone(),
            name: you.user.clone(),
            ..Default::default()
        }];
    });
    crate::widgets::motion::set_reduce_motion(false);
    let speak = |app: &mut App, speaking: bool| {
        super::change(app, |state| {
            for person in &mut state.voice.participants {
                person.speaking = speaking.into();
                person.muted = false;
                person.connected = true;
                person.video = None;
            }
        });
    };
    let draw = |app: &App| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        super::drawn(&mut ui)
    };
    speak(&mut app, true);
    let (width, height, loud) = draw(&app);
    speak(&mut app, false);
    let (_, _, quiet) = draw(&app);
    let live = app.theme.live;
    // How much of the glow's green covers the pixel at (x, y).
    let glow = |x: u32, y: u32| {
        let at = ((y * width + x) * 4 + 1) as usize;
        let (lit, under) = (f32::from(loud[at]), f32::from(quiet[at]));
        let green = live.g * 255.0;
        if (green - under).abs() < 8.0 {
            return 0.0;
        }
        ((lit - under) / (green - under)).clamp(0.0, 1.0)
    };
    // In the sidebar, the list above the card and the card: from past
    // where the glow reaches down to the ring's middle, then from its left
    // to its middle, it fades in smoothly from nothing to the ring.
    let sidebar = width / 4;
    let card = height * 85 / 100;
    for (rows, place) in [
        (0..card, "in the voice channel's list"),
        (card..height, "on the card"),
    ] {
        let changed: Vec<(u32, u32)> = rows
            .flat_map(|y| (0..sidebar).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                // Green, not the name's ink, which speaking lights too.
                let at = ((y * width + x) * 4) as usize;
                loud[at..at + 4] != quiet[at..at + 4] && loud[at + 1] > loud[at].saturating_add(16)
            })
            .collect();
        assert!(!changed.is_empty(), "it glows {place}");
        let top = changed.iter().map(|&(_, y)| y).min().unwrap();
        let bottom = changed.iter().map(|&(_, y)| y).max().unwrap();
        let left = changed.iter().map(|&(x, _)| x).min().unwrap();
        let right = changed.iter().map(|&(x, _)| x).max().unwrap();
        let (middle, across) = ((left + right) / 2, (top + bottom) / 2);
        // Out past where the glow can reach, in the window's pixels.
        let out = 2 * backcord_iced_kit::style::GLOW_REACH as u32;
        for (seen, side) in [
            (
                (top.saturating_sub(out)..across)
                    .map(|y| glow(middle, y))
                    .collect::<Vec<f32>>(),
                "above",
            ),
            (
                (left.saturating_sub(out)..middle)
                    .map(|x| glow(x, across))
                    .collect(),
                "beside",
            ),
        ] {
            let ring = seen.iter().position(|&lit| lit > 0.5).unwrap_or(seen.len());
            assert!(seen[0] < 0.03, "from nothing {side} it {place}: {seen:?}");
            assert!(ring > 4, "a glow {side} it {place}: {seen:?}");
            for pair in seen[..ring].windows(2) {
                assert!(
                    pair[1] + 0.01 >= pair[0] && pair[1] - pair[0] < 0.08,
                    "it fades smoothly {side} it {place}, never cut: {seen:?}"
                );
            }
        }
    }
    backcord_iced_kit::style::set_glow(backcord_iced_kit::style::DEFAULT_GLOW);
}

/// Speaking lights in profile colours, off unless turned on: off, the
/// ring and glow of those speaking are green, in the voice channel's list
/// and on the call's tiles; on, they run from their profile theme's top
/// colour down to its foot one, lit as neon, else take their profile's one
/// colour; quiet, nothing shows either way.
#[test]
fn speaking_lights_take_their_profile_colours() {
    let (mut app, _folder, room) = in_call();
    super::green_rings(&mut app);
    assert_eq!(app.layout.prefs.avatar_glow, None, "off unless turned on");
    // This account, listed under its voice channel as Discord lists it.
    let you = app.client.state().voice.participants[0].clone();
    // Their row is there at once: gliding in, it wouldn't be drawn yet.
    crate::widgets::motion::set_reduce_motion(true);
    super::change(&mut app, |state| {
        let lounge = state
            .rooms
            .iter_mut()
            .find(|listed| listed.id == room)
            .expect("Lounge");
        std::sync::Arc::make_mut(lounge).people = vec![backcord_core::chat::VoicePerson {
            id: you.person.clone(),
            name: you.user.clone(),
            ..Default::default()
        }];
    });
    crate::widgets::motion::set_reduce_motion(false);
    let draw = |app: &App| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        super::drawn(&mut ui)
    };
    let speak = |app: &mut App, speaking: bool| {
        super::change(app, |state| {
            for person in &mut state.voice.participants {
                person.speaking = speaking.into();
                person.muted = false;
                person.connected = true;
                person.video = None;
            }
        });
    };
    let keys: Vec<String> = app
        .client
        .state()
        .voice
        .participants
        .iter()
        .flat_map(|person| [person.id.clone(), person.person.clone()])
        .collect();
    // The pixels speaking changes, where across the window (in hundredths)
    // and how far down, and their colour.
    let lights = |app: &mut App, on: bool| {
        app.layout.prefs.avatar_glow = on.then_some(true);
        speak(app, false);
        let (width, height, quiet) = draw(app);
        speak(app, true);
        let (_, _, loud) = draw(app);
        speak(app, false);
        quiet
            .chunks(4)
            .zip(loud.chunks(4))
            .enumerate()
            .filter(|(_, (quiet, loud))| quiet != loud)
            .map(|(at, (_, loud))| {
                let at = at as u32;
                (
                    at % width * 100 / width,
                    at / width,
                    [loud[0], loud[1], loud[2]],
                )
            })
            .map(|(across, down, colour)| (across, down * 100 / height, colour))
            .collect::<Vec<_>>()
    };
    // Those above the account's card at the window's foot, and those of
    // the card, whose own ring takes the same colours.
    let above = |pixels: &[(u32, u32, [u8; 3])]| -> Vec<(u32, u32, [u8; 3])> {
        pixels
            .iter()
            .copied()
            .filter(|(_, down, _)| *down < 85)
            .collect()
    };
    let card = |pixels: &[(u32, u32, [u8; 3])]| -> Vec<(u32, u32, [u8; 3])> {
        pixels
            .iter()
            .copied()
            .filter(|(_, down, _)| *down >= 85)
            .collect()
    };
    // Those mostly of `channel` on one `side`, and how far down they are
    // on average.
    let tinted = |pixels: &[(u32, u32, [u8; 3])], channel: usize, side: &std::ops::Range<u32>| {
        let found: Vec<u32> = pixels
            .iter()
            .filter(|(across, _, colour)| {
                side.contains(across)
                    && (0..3)
                        .filter(|&other| other != channel)
                        .all(|other| colour[channel] > colour[other].saturating_add(40))
            })
            .map(|(_, down, _)| *down)
            .collect();
        let count = found.len() as u32;
        (count, found.iter().sum::<u32>() / count.max(1))
    };
    // The sidebar is the window's left quarter, the stage right of it.
    let places = [(0..25, "the voice channel's list"), (30..100, "the stage")];
    super::change(&mut app, |state| {
        for key in &keys {
            state
                .profile_themes
                .insert(key.clone(), [0x0066_0000, 0x0000_0066]);
        }
    });
    let green_all = lights(&mut app, false);
    let themed_all = lights(&mut app, true);
    // The card's ring: green off, the theme's red and blue on.
    let left = 0..25;
    let (lit, _) = tinted(&card(&green_all), 1, &left);
    assert!(lit > 0, "off, the card's ring is green");
    let (red, _) = tinted(&card(&themed_all), 0, &left);
    let (blue, _) = tinted(&card(&themed_all), 2, &left);
    let (lit, _) = tinted(&card(&themed_all), 1, &left);
    assert!(
        red > 0 && blue > 0 && lit == 0,
        "on, the card's ring in the theme's red and blue: {red} {blue} {lit}"
    );
    let green = above(&green_all);
    let themed = above(&themed_all);
    for (side, place) in &places {
        let (lit, _) = tinted(&green, 1, side);
        let (red, _) = tinted(&green, 0, side);
        assert!(lit > 0 && red == 0, "off, green in {place}: {lit} {red}");
        let (red, red_down) = tinted(&themed, 0, side);
        let (blue, blue_down) = tinted(&themed, 2, side);
        let (lit, _) = tinted(&themed, 1, side);
        assert!(
            red > 0 && blue > 0 && lit == 0,
            "on, the theme's red and blue in {place}, no green: {red} {blue} {lit}"
        );
        assert!(
            red_down < blue_down,
            "its top colour above, its foot below, in {place}: {red_down} {blue_down}"
        );
    }
    // The ring glows as the green one does, on the stage, where the tile's
    // larger than its ring.
    let stage = |pixels: &[(u32, u32, [u8; 3])]| {
        pixels
            .iter()
            .filter(|(across, _, _)| places[1].0.contains(across))
            .count()
    };
    assert!(
        stage(&themed) * 10 >= stage(&green) * 9,
        "it glows: {} pixels against {}",
        stage(&themed),
        stage(&green)
    );
    // Quiet, nothing: the same as off.
    speak(&mut app, false);
    app.layout.prefs.avatar_glow = None;
    let (_, _, off) = draw(&app);
    app.layout.prefs.avatar_glow = Some(true);
    let (_, _, on) = draw(&app);
    assert!(off == on, "nothing while they're quiet");
    // Their profile's one colour, a dark blue, lit.
    super::change(&mut app, |state| {
        state.profile_themes.clear();
        for key in &keys {
            state.profile_accents.insert(key.clone(), 0x0000_0033);
        }
    });
    let plain = above(&lights(&mut app, true));
    for (side, place) in &places {
        let (blue, _) = tinted(&plain, 2, side);
        let (others, _) = tinted(&plain, 0, side);
        let (lit, _) = tinted(&plain, 1, side);
        assert!(
            blue > 0 && others == 0 && lit == 0,
            "their dark blue, lit, in {place}: {blue} {others} {lit}"
        );
    }
}

/// With Flaming buttons, Backy, BACKCORD's mascot, burns before noise
/// suppression's toggle in the dock, red as he's drawn (not blue), moving
/// only while the flames do; he takes no click, and the toggle beside
/// him still turns noise suppression off. Without, he's gone.
#[test]
fn backy_burns_beside_noise_suppression_and_takes_no_click() {
    use crate::app::Message;
    const WIDTH: f32 = 300.0;
    const ROOM: f32 = 320.0;
    let (mut app, _folder, _) = in_call();
    // The theme's own orange would pass for fire.
    super::green_rings(&mut app);
    // The call in a Discord server's voice channel, where the toggle shows.
    app.client.app.state.voice.room = Some(backcord_core::discord::room_id("10", "20"));
    app.layout.prefs.flaming_buttons = Some(true);
    app.shell.focused = true;
    fn card(app: &App) -> iced_test::Simulator<'_, Message> {
        iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(WIDTH, ROOM),
            iced::widget::container(crate::account::view(app.ctx()))
                .height(iced::Length::Fill)
                .align_y(iced::Alignment::End),
        )
    }
    // The dock's top row, as the card's own test finds it: the phone 12 px
    // in from the card's end, the toggle a button and a gap before it,
    // Backy 8 px before that, as tall as the row.
    let (wide, high, rgba) = super::drawn(&mut card(&app));
    let scale = wide as f32 / WIDTH;
    let pixel = |rgba: &[u8], x: f32, y: f32| {
        let at = (((y * scale) as usize) * wide as usize + (x * scale) as usize) * 4;
        rgba[at..at + 3].to_vec()
    };
    let top = (0..high as usize)
        .map(|y| y as f32 / scale)
        .find(|&y| pixel(&rgba, 150.0, y) != pixel(&rgba, 150.0, 0.0))
        .expect("the card");
    let dock = top + 1.0 + 12.0 + crate::call::backy::HIGH / 2.0;
    let toggle = WIDTH - 8.0 - 12.0 - 16.0 - 32.0 - 4.0;
    let backy = toggle - 16.0 - 8.0 - crate::call::backy::WIDE / 2.0;
    let (half_wide, half_high) = (
        crate::call::backy::WIDE / 2.0,
        crate::call::backy::HIGH / 2.0,
    );
    let area = |rgba: &[u8]| -> Vec<u8> {
        let rows = ((dock - half_high) * scale) as usize..((dock + half_high) * scale) as usize;
        let columns =
            ((backy - half_wide) * scale) as usize..((backy + half_wide) * scale) as usize;
        rows.flat_map(|y| columns.clone().map(move |x| (y * wide as usize + x) * 4))
            .flat_map(|at| rgba[at..at + 4].to_vec())
            .collect()
    };
    // Bright fire: red, orange or yellow, little blue.
    let fire = |rgba: &[u8]| {
        area(rgba)
            .chunks_exact(4)
            .filter(|pixel| pixel[0] > 180 && pixel[2] < 90 && pixel[0] >= pixel[1])
            .count()
    };
    let burning = fire(&rgba);
    assert!(burning > 100, "Backy burns, red: {burning}");
    // His loop shows the same frame again after half a second, so on a busy
    // PC one look could find him where he was: a few looks, unevenly spaced.
    let moves = |app: &App, from: &[u8]| {
        (0..8).any(|look| {
            std::thread::sleep(std::time::Duration::from_millis(130 + 17 * look));
            area(&super::drawn(&mut card(app)).2) != from
        })
    };
    assert!(moves(&app, &area(&rgba)), "and moves");
    // Out of focus it burns on, unless Animate is Only focused.
    app.shell.focused = false;
    let first = area(&super::drawn(&mut card(&app)).2);
    assert!(moves(&app, &first), "out of focus too");
    app.layout.prefs.animate = crate::layout::Animate::Focused;
    let still = area(&super::drawn(&mut card(&app)).2);
    std::thread::sleep(std::time::Duration::from_millis(150));
    assert_eq!(
        area(&super::drawn(&mut card(&app)).2),
        still,
        "held out of focus"
    );
    app.shell.focused = true;
    let click = |app: &App, at: Point| -> Vec<Message> {
        let mut ui = card(app);
        ui.point_at(at);
        ui.simulate(iced_test::simulator::click());
        ui.into_messages().collect()
    };
    assert!(
        click(&app, Point::new(backy, dock)).is_empty(),
        "he takes no click"
    );
    let on = app.layout.voice.noise_suppression;
    for message in click(&app, Point::new(toggle, dock)) {
        let _ = app.update(message);
    }
    assert_ne!(
        app.layout.voice.noise_suppression, on,
        "the toggle still works"
    );
    app.layout.prefs.flaming_buttons = Some(false);
    assert_eq!(
        fire(&super::drawn(&mut card(&app)).2),
        0,
        "switched off, gone"
    );
}

/// Themes' Neon icons and text (on as BACKCORD starts, off in the other
/// tests): the account card's icons and the call's status glow softly
/// round them, brighter there and nowhere darker, with flames on and off;
/// the card's layout doesn't move, so its buttons still press.
#[test]
fn neon_icons_glow_round_the_cards_icons_and_leave_its_layout_be() {
    use crate::app::Message;
    const WIDTH: f32 = 300.0;
    const ROOM: f32 = 320.0;
    let (mut app, _folder, _) = in_call();
    // The account row as it is without Mic Test Button, on until turned off.
    app.layout.prefs.mic_test_button = Some(false);
    app.layout.prefs.neon_icons = Some(true);
    // As strong as in a theme that brings no strength of its own.
    app.layout.prefs.neon_icons_glow = Some(crate::pictures::NEON_ICONS);
    assert_eq!(
        crate::pictures::neon(&app.layout.prefs),
        crate::pictures::NEON_ICONS
    );
    fn card(app: &App) -> iced_test::Simulator<'_, Message> {
        iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(WIDTH, ROOM),
            iced::widget::container(crate::account::view(app.ctx()))
                .height(iced::Length::Fill)
                .align_y(iced::Alignment::End),
        )
    }
    let light = |pixel: &[u8]| u32::from(pixel[0]) + u32::from(pixel[1]) + u32::from(pixel[2]);
    for flames in [Some(false), None] {
        app.layout.prefs.flaming_buttons = flames;
        app.shell.focused = false;
        app.layout.prefs.neon_icons = Some(false);
        let plain = super::drawn(&mut card(&app)).2;
        app.layout.prefs.neon_icons = Some(true);
        let lit = super::drawn(&mut card(&app)).2;
        let (mut brighter, mut darker) = (0, 0);
        for (lit, plain) in lit.chunks_exact(4).zip(plain.chunks_exact(4)) {
            let (lit, plain) = (light(lit), light(plain));
            if lit > plain + 12 {
                brighter += 1;
            } else if plain > lit + 12 {
                darker += 1;
            }
        }
        assert!(brighter > 300, "it glows ({flames:?}): {brighter}");
        assert!(
            darker * 20 < brighter,
            "and darkens little ({flames:?}): {darker}"
        );
    }
    // In one colour chosen, red, the glow is red, not the icons' own.
    app.layout.prefs.flaming_buttons = Some(false);
    app.layout.prefs.neon_icons = Some(false);
    let plain = super::drawn(&mut card(&app)).2;
    app.layout.prefs.neon_icons = Some(true);
    app.layout.prefs.neon_icons_mono = Some(true);
    app.layout.prefs.neon_icons_colour = Some(0xFF0000);
    let red = super::drawn(&mut card(&app)).2;
    let (mut reds, mut others) = (0, 0);
    for (lit, plain) in red.chunks_exact(4).zip(plain.chunks_exact(4)) {
        let delta = [0, 1, 2].map(|i| i32::from(lit[i]) - i32::from(plain[i]));
        if delta.iter().any(|delta| *delta > 12) {
            if delta[0] > delta[1] + 8 && delta[0] > delta[2] + 8 {
                reds += 1;
            } else {
                others += 1;
            }
        }
    }
    assert!(reds > 200, "a red glow: {reds}");
    assert!(others * 4 < reds, "little else: {others} of {reds}");
    app.layout.prefs.neon_icons_mono = None;
    app.layout.prefs.neon_icons_colour = None;
    // The microphone still mutes, where it was.
    let row = ROOM - crate::account::INSET - 1.0 - crate::account::ROW / 2.0;
    let muted = app.client.state().voice.muted;
    let click = |app: &App, at: Point| -> Vec<Message> {
        let mut ui = card(app);
        ui.point_at(at);
        ui.simulate(iced_test::simulator::click());
        ui.into_messages().collect()
    };
    for message in click(&app, Point::new(148.0, row)) {
        let _ = app.update(message);
    }
    let _ = app.sync();
    assert_eq!(app.client.state().voice.muted, !muted);
}

/// Neon icons and text in the channel list and the call's view: only the
/// voice channel this account is in has its speaker glow, never another
/// channel's, nor any once it has left; the call view's header buttons
/// glow, a text channel's don't; muted, this account's mark glows on its
/// tile.
#[test]
fn neon_lights_only_the_voice_channel_this_account_is_in_and_the_call_views_header() {
    let (mut app, _folder, room) = in_call();
    app.layout.prefs.neon_icons_glow = Some(crate::pictures::NEON_ICONS);
    app.shell.focused = false;
    assert_eq!(
        app.client.state().selected.as_deref(),
        Some(room.as_str()),
        "the call's view"
    );
    let text_room = app
        .client
        .state()
        .scoped_rooms()
        .find(|listed| !listed.voice && !listed.direct && listed.parent.is_none())
        .map(|listed| listed.id.clone())
        .expect("a text channel");
    // The window, its scale, and the bounds of the text `label`.
    let drawn = |app: &App, label: &str| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let found = ui
            .find(label)
            .map(|found| found.bounds())
            .unwrap_or_else(|_| panic!("{label:?}"));
        let (wide, _, rgba) = super::drawn(&mut ui);
        (
            rgba,
            wide as f32 / app.shell.frame.width,
            wide as usize,
            found,
        )
    };
    let changed = |app: &mut App, label: &str| {
        app.layout.prefs.neon_icons = Some(false);
        let (plain, scale, wide, found) = drawn(app, label);
        app.layout.prefs.neon_icons = Some(true);
        let (lit, _, _, _) = drawn(app, label);
        // The rows that changed, in the window's units, with the x they
        // changed at.
        let changes = plain
            .chunks_exact(4)
            .zip(lit.chunks_exact(4))
            .enumerate()
            .filter(|(_, (plain, lit))| plain != lit)
            .map(|(at, _)| ((at % wide) as f32 / scale, (at / wide) as f32 / scale))
            .collect::<Vec<_>>();
        (changes, found)
    };
    // The channel list, above the account's card.
    let list = |&(x, y): &(f32, f32)| (72.0..376.0).contains(&x) && y < 500.0;
    let (changes, lounge) = changed(&mut app, "Lounge");
    let in_list = changes.iter().filter(|at| list(at)).collect::<Vec<_>>();
    assert!(
        in_list.len() > 20,
        "the lounge's speaker glows: {}",
        in_list.len()
    );
    assert!(
        in_list
            .iter()
            .all(|(_, y)| (lounge.y - 12.0..lounge.y + lounge.height + 12.0).contains(y)),
        "and nothing else in the list"
    );
    // The call's view: its header's buttons glow.
    assert!(
        changes
            .iter()
            .filter(|&&(x, y)| x > 376.0 && y < 48.0)
            .count()
            > 20,
        "the call view's header glows"
    );
    // Muted, the mark on its tile glows.
    let _ = crate::call::update(&mut app, Event::Mute);
    let _ = app.sync();
    assert!(app.client.state().voice.muted);
    let (changes, _) = changed(&mut app, "Lounge");
    assert!(
        changes
            .iter()
            .any(|&(x, y)| x > 376.0 && (100.0..600.0).contains(&y)),
        "the muted mark on the tile glows"
    );
    let _ = crate::call::update(&mut app, Event::Mute);
    let _ = app.sync();
    // A text channel's header has none; the lounge's speaker still glows.
    app.client.dispatch(Action::SelectRoom(text_room));
    let _ = app.sync();
    let (changes, _) = changed(&mut app, "Lounge");
    assert!(changes.iter().any(list), "the lounge's speaker");
    assert!(
        changes.iter().all(|&(x, y)| !(x > 376.0 && y < 48.0)),
        "no glow in a text channel's header"
    );
    // Out of the call, no channel glows.
    app.client
        .dispatch(Action::Voice(backcord_core::voice::Command::Leave));
    let _ = app.sync();
    assert!(!app.client.state().voice.active(), "left");
    let (changes, _) = changed(&mut app, "Lounge");
    assert!(!changes.iter().any(list), "no channel glows out of a call");
}

/// Themes' Avatar neon: a soft halo round the round avatar on a call's
/// tile, in the avatar's own colours by default, each side as that side
/// of the picture (blue left, red right); in one colour, the theme's
/// accent, alike all round; switched off, none.
#[test]
fn avatar_neon_glows_round_a_tiles_avatar_in_its_own_colours_or_one() {
    let (mut app, _folder, _) = in_call();
    app.shell.focused = false;
    // This account's avatar: a ring blue on its left half and red on its
    // right, grey inside it and in its corners, so the tile's ground (the
    // avatar's commonest colour) is grey.
    let url = "https://cdn.example/avatars/two-sided.png".to_owned();
    let side = 128u32;
    let mut rgba = vec![0u8; (side * side * 4) as usize];
    for (at, pixel) in rgba.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((at as u32 % side) as f32, (at as u32 / side) as f32);
        let half = side as f32 / 2.0;
        let out = ((x + 0.5 - half).powi(2) + (y + 0.5 - half).powi(2)).sqrt() / half;
        let colour = if !(0.55..1.0).contains(&out) {
            [90, 90, 90, 255]
        } else if x < half {
            [20, 60, 230, 255]
        } else {
            [220, 30, 40, 255]
        };
        pixel.copy_from_slice(&colour);
    }
    app.client.app.state.pictures.insert(
        url.clone(),
        std::sync::Arc::new(backcord_core::chat::Picture {
            width: side,
            height: side,
            rgba: backcord_core::chat::Pixels::new(side, side, rgba),
            animation: None,
        }),
    );
    let voice = &mut app.client.app.state.voice;
    assert!(!voice.participants.is_empty());
    for person in &mut voice.participants {
        person.avatar = Some(url.clone());
    }
    let drawn = |app: &App| {
        let mut ui =
            iced_test::Simulator::with_size(iced::Settings::default(), app.shell.frame, app.view());
        let (wide, _, rgba) = super::drawn(&mut ui);
        (rgba, wide as usize)
    };
    app.layout.prefs.avatar_neon = Some(false);
    // Drawn once first: what the first frame makes (the avatar's copies at
    // its sizes) is in place for every one compared.
    let _ = drawn(&app);
    let (plain, wide) = drawn(&app);
    // How much the halo added to each channel, on the mean, left and
    // right of its middle, as `[r, g, b]`, and how many pixels it changed.
    let sides = |lit: &[u8]| {
        let changed: Vec<(usize, [f32; 3])> = plain
            .chunks_exact(4)
            .zip(lit.chunks_exact(4))
            .enumerate()
            .filter(|(_, (plain, lit))| plain != lit)
            .map(|(at, (plain, lit))| {
                (
                    at % wide,
                    [0, 1, 2].map(|i| f32::from(lit[i]) - f32::from(plain[i])),
                )
            })
            .collect();
        if changed.is_empty() {
            return (0, [0.0; 3], [0.0; 3]);
        }
        let middle = changed.iter().map(|(x, _)| *x).sum::<usize>() / changed.len();
        let mean = |left: bool| {
            let picked: Vec<[f32; 3]> = changed
                .iter()
                .filter(|(x, _)| (*x < middle) == left)
                .map(|(_, colour)| *colour)
                .collect();
            let count = picked.len().max(1) as f32;
            picked.iter().fold([0.0; 3], |sum, colour| {
                [0, 1, 2].map(|i| sum[i] + colour[i] / count)
            })
        };
        (changed.len(), mean(true), mean(false))
    };
    app.layout.prefs.avatar_neon = Some(true);
    let lit = drawn(&app).0;
    // Where the halo glows, which turned off must leave as it was; the
    // tile's name pill elsewhere may change as the call goes on.
    let halo: Vec<bool> = lit
        .chunks_exact(4)
        .zip(plain.chunks_exact(4))
        .map(|(lit, plain)| lit != plain)
        .collect();
    let (count, left, right) = sides(&lit);
    assert!(count > 200, "it glows: {count}");
    assert!(left[2] > left[0] + 10.0, "blue on the left: {left:?}");
    assert!(right[0] > right[2] + 10.0, "red on the right: {right:?}");
    app.layout.prefs.avatar_neon_mono = Some(true);
    let (count, left, right) = sides(&drawn(&app).0);
    assert!(count > 200, "it glows: {count}");
    for i in 0..3 {
        assert!(
            (left[i] - right[i]).abs() < 12.0,
            "one colour: {left:?} {right:?}"
        );
    }
    // In the colour chosen rather than the accent: green.
    app.layout.prefs.avatar_neon_colour = Some(0x39FF6A);
    let (count, left, right) = sides(&drawn(&app).0);
    assert!(count > 200, "it glows: {count}");
    for side in [left, right] {
        assert!(
            side[1] > side[0] + 10.0 && side[1] > side[2] + 10.0,
            "green: {side:?}"
        );
    }
    app.layout.prefs.avatar_neon = Some(false);
    let off = drawn(&app).0;
    let left_lit = off
        .chunks_exact(4)
        .zip(plain.chunks_exact(4))
        .zip(&halo)
        .filter(|((off, plain), halo)| **halo && off != plain)
        .count();
    assert_eq!(left_lit, 0, "off, none");
}
