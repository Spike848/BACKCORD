//! A call's stage: this account's shared screen first, then the streams of
//! those who film as well in tiles of their own, then everyone. A click on
//! a tile shows it large, with the others in rows beneath, until a click
//! beside it; the large one goes full screen. Under the stage, the call's
//! controls; over it, a line on how the call is. A voice channel this
//! account isn't in shows its Join instead.

use crate::widgets::scroll_view;
use backcord_core::emoji::table as emojis;
use backcord_core::voice::{self, SharePhase};
use backcord_iced_kit::widgets::tile_motion::{self, Way};
use iced::{
    Alignment, Color, Element, Length, Padding, Rectangle, Size,
    widget::{Space, button, column, container, mouse_area, pin, row, stack, text},
};

use super::{
    Event,
    awake::{Rest, Rise, Stirs},
    voice_ready,
};
use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{self, ROUND, ROUND_GLYPH, bar},
    fonts::MEDIUM,
    header,
    pictures::{Face, Icon},
    style::{faded, fill, hex, rounded},
    theme::rgb,
    tile::{self, GLASS, Lamp, Tile},
    video::{self, Video},
    widgets::{Spot, press::key_button},
};

mod aim;
pub mod areas;
mod buttons;
pub mod draw;
mod layout;
mod pad;
pub mod side;
pub use buttons::{Control, MORE_WIDTH, exit_full, more_menu, more_shown};
use buttons::{call_controls, controls_bar, theatre_button};
pub use layout::{
    CORNER, Focus, Pip, Slot, Stage, fake_muted, light, on_stage, problem, share_status, shown_at,
    tiles,
};
pub use pad::{Pen, Straight, Tells};

/// The room a voice channel's stage leaves for the line over it and the
/// controls under it.
pub const CONTROLS: f32 = 111.0;
/// The controls' row under the stage: 8 px over the buttons, 16 under.
const CONTROLS_HEIGHT: f32 = 8.0 + ROUND + 16.0;
/// How far down the large tile the drawing tools are, under two lines of
/// notes: they stay there as notes come and go.
const BOARD_BAR: f32 = 60.0;
/// How wide a tile is before its notes are written on it.
const NOTES_ROOM: f32 = 340.0;
/// The arrow over the controls full screen, which folds them away.
const FOLD_HEIGHT: f32 = 24.0;

/// The open room is a voice channel: the window shows its call.
pub fn voice_selected(app: &App) -> bool {
    app.client
        .state()
        .selected_room()
        .is_some_and(|room| room.voice && !room.direct)
}

/// The voice channel's chat is open beside its call, as Discord's chat
/// button opens it.
pub fn voice_chat_shown(app: &App) -> bool {
    // The flag first: the view asks this many times a frame.
    app.client.state().voice_chat && voice_selected(app)
}

/// The chat beside a call closed: it slides in as it next opens.
pub fn follow_chat(app: &App) {
    if app.call.chat_since.get().is_some() && !voice_chat_shown(app) && !theatre_chat(app) {
        app.call.chat_since.set(None);
    }
}

/// The chat's width beside a voice channel's call: Discord's 400 px, less
/// where the window leaves the call under 320.
pub fn voice_chat_width(app: &App) -> f32 {
    let call = app.window.width - crate::conversation::navigation(&app.layout);
    voice_chat_beside(call)
}

/// [`voice_chat_width`] in a conversation column `column` wide.
pub fn voice_chat_beside(column: f32) -> f32 {
    VOICE_CHAT.min(column - 320.0).max(280.0)
}

const VOICE_CHAT: f32 = 400.0;
/// How far the chat slides as it opens and closes.
const SLIDES: f32 = 48.0;

/// The open room's call is the one this account is in.
pub fn voice_here(app: &App) -> bool {
    let state = app.client.state();
    state.voice.active() && state.voice.room.is_some() && state.voice.room == state.selected
}

/// The stage shows: its call is open, here or above a DM's messages,
/// or full screen, in a window (closed to the tray, nothing shows).
pub fn stage_shown(app: &App) -> bool {
    app.shell.window.is_some() && (theatre_room(app) || full_shown(app))
}

/// The call this account is in shows here, in its voice channel or its
/// DM: it may go over the whole screen.
pub fn theatre_room(app: &App) -> bool {
    voice_here(app) && (voice_selected(app) || crate::call::dm::dm_call(app).is_some())
}

/// The call is over the whole screen, its tiles alone with its chat
/// beside them when that's open; see [`theatre_view`]. On its way there
/// and back, while it's drawn over the window (`flight`).
pub fn theatre_shown(app: &App) -> bool {
    super::flight::shows(app, super::flight::What::Call).unwrap_or_else(|| theatre_meant(app))
}

/// The call is meant to be over the whole screen.
pub(super) fn theatre_meant(app: &App) -> bool {
    app.call.theatre && app.shell.window.is_some() && theatre_room(app)
}

/// The chat is beside the call over the whole screen: a voice channel's
/// as beside its call, a DM's as its button opened it.
pub fn theatre_chat(app: &App) -> bool {
    theatre_shown(app)
        && if voice_selected(app) {
            voice_chat_shown(app)
        } else {
            app.call.theatre_chat
        }
}

/// The large tile is over the whole window, or on its way there or back.
pub fn full_shown(app: &App) -> bool {
    super::flight::shows(app, super::flight::What::Tile).unwrap_or_else(|| full_meant(app))
}

/// The large tile is meant to be over the whole window.
pub(super) fn full_meant(app: &App) -> bool {
    app.call.full && app.client.state().voice.active() && app.call.focus.is_some()
}

/// The large tile's place among the stage's.
fn large_slot(app: &App) -> Option<usize> {
    app.call
        .focus
        .as_ref()
        .and_then(|focus| staged(app).slot(focus))
}

/// There's a tile large.
pub(super) fn large_shown(app: &App) -> bool {
    large_slot(app).is_some()
}

/// The large tile's video, by its key.
pub(super) fn large_key(app: &App) -> Option<String> {
    let slot = *staged(app).slots().get(large_slot(app)?)?;
    Some(slot_key(&app.client.state().voice, slot))
}

/// Where the tile now large is drawn on the stage at this moment, perhaps
/// small yet, or gliding.
pub(super) fn large_place(app: &App) -> Option<Rectangle> {
    let key = large_key(app)?;
    let now = backcord_iced_kit::widgets::motion::moment();
    let glides = app.call.glides.borrow();
    let (place, from, since) = glides.at.get(&key)?;
    Some(tile_motion::glided(*from, *since, now).over(*place))
}

/// Where the large tile goes on a stage whose tiles have `room`.
pub(super) fn large_back(app: &App, room: Size) -> Option<Rectangle> {
    let place = large_slot(app)?;
    let count = staged(app).slots().len();
    let (places, _) = tiles(count, Some(place), room, false);
    places.get(place).copied()
}

/// The room under the tiles over the whole screen, where the controls show
/// over the stage's foot: people's tiles stay above them.
fn stage_foot(app: &App, count: usize) -> f32 {
    if theatre_shown(app) && !full_shown(app) && count > 1 {
        CONTROLS_HEIGHT + FOLD_HEIGHT
    } else {
        0.0
    }
}

/// The stage's size where it shows: full screen, in a voice channel
/// under its header, or above a DM's messages.
pub fn stage_size(app: &App) -> Size {
    let room = stage_room(app);
    let tall = crate::call::stage_channel::tiles_tall(app, room.height);
    Size::new(room.width, tall)
}

/// The room between what's over the stage and its controls: the tiles', and
/// under them, scrolling with them, a Discord stage's audience.
pub fn stage_room(app: &App) -> Size {
    if full_shown(app) {
        return app.window;
    }
    if theatre_shown(app) {
        let chat = if theatre_chat(app) {
            voice_chat_width(app)
        } else {
            0.0
        };
        return Size::new(app.window.width - chat, app.window.height);
    }
    // Free Layout's navigation at the right stands beside it there.
    let window_right = app.window.width - crate::free_layout::right_width(&app.layout);
    let above_messages = !voice_chat_shown(app) && !voice_selected(app);
    let right = if voice_chat_shown(app) {
        window_right - voice_chat_width(app)
    } else if voice_selected(app) {
        window_right
    } else {
        // Above a DM's messages, beside its profile panel.
        crate::conversation::chat_right(app)
    };
    let width = right - crate::free_layout::left_width(&app.layout);
    // The banners show under the header too, as wide.
    let banners = crate::banners::height(app.ctx(), width);
    let below_header = app.window.height - header::HEIGHT - 1.0 - banners;
    let height = if above_messages {
        crate::call::dm::dm_panel_height(app, below_header)
    } else {
        below_header
    };
    // A stage's bar takes its part.
    let bar = crate::call::stage_channel::height(app);
    Size::new(width, (height - CONTROLS - bar).max(0.0))
}

/// The stage's tiles, the one shown large, where each goes, and how tall
/// they are together.
pub fn stage(app: &App) -> (Vec<Slot>, Option<usize>, Vec<Rectangle>, f32) {
    let stage = staged(app);
    let slots = stage.slots();
    let focused = app.call.focus.as_ref().and_then(|focus| stage.slot(focus));
    let mut size = stage_size(app);
    let foot = stage_foot(app, slots.len());
    size.height -= foot;
    if let Some(placed) = side::placed(app, &slots, size) {
        return (slots, None, placed.tiles, placed.content + foot);
    }
    let (tiles, content) = tiles(slots.len(), focused, size, full_shown(app));
    (slots, focused, tiles, content + foot)
}

/// The call's tiles as this account shows them: the cameras it turned off
/// as their picture, and without what the grid's choices hide (Show My
/// Own Camera, Show Non-Video Participants).
pub fn staged(app: &App) -> Stage<'_> {
    let voice = &app.layout.voice;
    let mut stage = Stage::of(&app.client.state().voice).video_off(&voice.video_off_people);
    // Disable Cameras: only those let through show.
    if app.layout.prefs.disable_cameras.unwrap_or(false) {
        stage = stage.video_on(&voice.video_on_people);
    }
    stage.hiding(
        !voice.show_self_video.unwrap_or(true),
        !voice.show_non_video.unwrap_or(true),
    )
}

/// What the corner picture shows while the call is off screen.
pub fn corner(app: &App) -> Pip {
    let voice = &app.client.state().voice;
    // A video popped out into its own window takes the corner's place.
    if app.shell.window.is_none()
        || !crate::signin::workspace(app)
        || !voice.active()
        || stage_shown(app)
        || !app.call.popouts.is_empty()
    {
        return Pip::None;
    }
    staged(app).pip(app.call.focus.as_ref(), corner_watched(app))
}

/// Which of the streams watched the corner shows: the one shown large,
/// else the first.
pub fn corner_watched(app: &App) -> Option<&str> {
    let voice = &app.client.state().voice;
    match &app.call.focus {
        Some(Focus::Stream(id)) if voice.watching.iter().any(|watching| &watching.user == id) => {
            Some(id.as_str())
        }
        _ => voice
            .watching
            .first()
            .map(|watching| watching.user.as_str()),
    }
}

/// The corner's tile, by its place on the stage.
pub fn corner_place(app: &App) -> Option<usize> {
    staged(app).pip_slot(corner(app), corner_watched(app))
}

/// A tile shown large that's gone (its stream ended, they left) shows
/// none.
pub fn keep_focus(app: &mut App) {
    let stage = staged(app);
    if app
        .call
        .focus
        .as_ref()
        .is_some_and(|focus| stage.slot(focus).is_none())
    {
        app.call.focus = None;
        app.call.full = false;
    }
}

/// Tells each camera where its tile shows, or that it doesn't, so frames
/// are made only for tiles in sight, at their size, and whether it's
/// large; and has [`video::frames`] look for frames from those that
/// show: cameras, the stream watched, the screen shared (only while the
/// window is in front: else its last frame stays still), a message's
/// video. With the call off screen, the corner's shows there. While
/// something goes over the whole screen or back all stays as it was, and
/// is told once at the end: no video is asked for, made or kept at another
/// size on the way.
pub fn place_videos(app: &mut App) {
    // Whatever made another tile large, the pen goes with this account's.
    draw::follow(app);
    areas::follow(app);
    if super::flight::holds(app) {
        return;
    }
    let shown = stage_shown(app);
    if !shown {
        // Shown again, its tiles are there at once, and no drawing of one
        // is kept meanwhile.
        *app.call.glides.get_mut() = super::Glides::default();
        app.call.leaving.forget();
    }
    side::settle(app, shown);
    let (slots, focused, tiles, content) = stage(app);
    // A tile that went from under the pointer never says it left: the call's
    // details were then read, and the window built, every second.
    if !shown || app.call.pointed.is_some_and(|place| place >= slots.len()) {
        app.call.pointed = None;
    }
    let height = stage_room(app).height;
    // Where the stage is scrolled to now: with fewer tiles it scrolls less
    // far, or not at all, and off screen its scroll starts again at the
    // top; its view says nothing of either. A tile in sight is then never
    // taken for one scrolled away, its last frame dropped and its camera
    // stopped.
    // Over a stage's audience the tiles scroll wholly away.
    let most = if crate::call::stage_channel::crowd(app) {
        content
    } else {
        content - height
    };
    app.call.scrolled = if !shown || most <= 0.5 {
        0.0
    } else {
        app.call.scrolled.clamp(0.0, most)
    };
    let corner = corner(app);
    let voice = &app.client.state().voice;
    let mut sources = video::Sources::default();
    // The camera Voice's settings try.
    if let Some(feed) = app.camera_test() {
        sources
            .feeds
            .push((crate::settings::voice::CAMERA_TEST.to_owned(), feed.clone()));
    }
    // The camera "Ready to video chat?" previews.
    if let Some(feed) = app
        .call
        .camera_preview
        .as_ref()
        .and_then(crate::call::camera_preview::CameraPreview::feed)
    {
        sources
            .feeds
            .push((crate::call::camera_preview::KEY.to_owned(), feed.clone()));
    }
    // In the window's pixels.
    let scale = app.device_scale();
    let corner_size = crate::call::corner::placed(app).size();
    let corner_pixels = (
        (corner_size.width * scale).round() as u32,
        (corner_size.height * scale).round() as u32,
    );
    // The videos popped out, each made at its window's size, or at its
    // tile's (at `place`) while that's in sight and shows it larger.
    let tiles_seen = shown && app.window_shows() && !crate::call::dm::screen_over(app);
    let popped = |key: &str, place: Option<usize>| {
        let out = crate::call::popout::pixels(app, key)?;
        let tile = place
            .filter(|_| tiles_seen)
            .and_then(|place| shown_at(tiles[place], app.call.scrolled, height, scale));
        let picture = app.video.frame(key).map_or((16, 9), |(_, size)| size);
        Some(tile.map_or(out, |tile| larger_view(picture, out, tile)))
    };
    for (place, slot) in slots.iter().enumerate() {
        let Slot::Person(index) = *slot else {
            continue;
        };
        let person = &on_stage(voice)[index];
        let Some(feed) = &person.video else {
            continue;
        };
        // Turned off here: not made, so the call isn't asked for it.
        if !person.local && crate::call::popups::person::video_hidden(app, &person.person) {
            feed.show_at(None);
            feed.show_large(false);
            continue;
        }
        let in_corner = corner == Pip::Camera(index);
        let at = if let Some(at) = popped(&person.id, Some(place)) {
            Some(at)
        } else if app.shell.rested {
            // Nobody sees it: Discord isn't asked for it, and its last
            // picture stays for when the window is back.
            sources.held.push(person.id.clone());
            None
        } else if in_corner {
            Some(corner_pixels)
        } else {
            shown
                .then(|| shown_at(tiles[place], app.call.scrolled, height, scale))
                .flatten()
        };
        // Zoomed by the wheel, made as it comes, up to a large screen's
        // size, wherever its tile is: in the corner too the zoom shows the
        // camera's own detail, not a picture made at the corner's size and
        // enlarged.
        let zoomed = app.video.zoomed(&person.id);
        // Smoothed, the same: its frames as they come whatever its tile's
        // size, so moving tiles don't start its pictures over.
        let smoothed = app.call.smoothed.contains(&person.id);
        let at = if zoomed || smoothed {
            at.map(zoomed_bounds)
        } else {
            at
        };
        // Made at the tile's size, larger too, as Discord draws a camera;
        // no larger than it comes while Upscale grows it, AI Smoothness
        // makes pictures between its frames, or it's zoomed.
        feed.grow(!zoomed && !app.call.upscaled.contains_key(&person.id) && !smoothed);
        feed.show_at(at);
        feed.show_large(shown && !in_corner && focused == Some(place));
        if at.is_some() {
            sources.feeds.push((person.id.clone(), feed.clone()));
        }
    }
    // Cameras without a tile (this account's own, hidden from the grid) are
    // made only for a window they're popped out into.
    for (index, person) in on_stage(voice).iter().enumerate() {
        let Some(feed) = &person.video else {
            continue;
        };
        if slots.contains(&Slot::Person(index)) {
            continue;
        }
        let at = popped(&person.id, None);
        feed.show_at(at);
        feed.show_large(false);
        if at.is_some() {
            sources.feeds.push((person.id.clone(), feed.clone()));
        }
    }
    // Every stream watched on the stage; in the corner, the one it shows.
    if shown || corner == Pip::Watched || !app.call.popouts.is_empty() {
        let in_corner = (corner == Pip::Watched)
            .then(|| corner_watched(app))
            .flatten();
        for watching in &voice.watching {
            let key = format!("stream:{}", watching.user);
            let place = slots.iter().position(|slot| {
                matches!(slot, Slot::Stream(index) if on_stage(voice)[*index].id == watching.user)
            });
            let out = popped(&key, place);
            if !shown && in_corner != Some(watching.user.as_str()) && out.is_none() {
                continue;
            }
            if let Some(frames) = &watching.frames {
                if let Some(at) = out {
                    // Smoothed, as `Video` asks for it.
                    let at = if app.call.smoothed.contains(&key) {
                        zoomed_bounds(at)
                    } else {
                        at
                    };
                    sources.sizes.push((key.clone(), at));
                }
                sources.mapped.push((key, frames.clone()));
            }
        }
    }
    // Your own screen plays only while the window is in front: elsewhere
    // its last frame stays, and none is read or drawn.
    if (shown || corner == Pip::Shared)
        && let Some(sharing) = &voice.sharing
    {
        if app.shell.focused {
            sources
                .mapped
                .push((OWN_SCREEN.to_owned(), sharing.frames.clone()));
        } else {
            sources.held.push(OWN_SCREEN.to_owned());
        }
    }
    // A message's video, wherever it plays.
    let mut clip = false;
    if let Some(playing) = &app.client.state().video
        && let Some(frames) = &playing.frames
    {
        clip = true;
        sources.mapped.push((
            format!("clip:{}/{}", playing.item, playing.index),
            frames.clone(),
        ));
    }
    if !clip {
        app.playback.clip_time = None;
    }
    app.video.set(sources);
}

/// New frames that change the view: a source's first, or a message's
/// video's, how far it's got.
pub fn frames_found(app: &mut App, clip_time: Option<u64>) -> iced::Task<crate::app::Message> {
    let Some(at) = clip_time else {
        // A first frame, or a picture zoomed in or back out, which changes
        // the size a camera's frames are made at.
        place_videos(app);
        return iced::Task::none();
    };
    let second = app.playback.clip_time.map(|was| was / 1000);
    app.playback.clip_time = clip_time;
    // A quest's video tells the core each second it shows, which counts
    // what really played (`VideoWatch`).
    let quest = app
        .client
        .state()
        .video
        .as_ref()
        .is_some_and(|video| video.room == backcord_core::quests::VIDEO_ROOM);
    if quest && second != Some(at / 1000) {
        app.client
            .dispatch(backcord_core::application::Action::Quests(
                backcord_core::application::QuestInput::Watched(at),
            ));
        return app.sync();
    }
    iced::Task::none()
}

/// Of a popped out video's window and its tile, the one a `picture` of
/// that size shows larger in: made for it, it's sharp in both, and no
/// larger than either shows it.
fn larger_view(picture: (u32, u32), out: (u32, u32), tile: (u32, u32)) -> (u32, u32) {
    let wide = |view| backcord_core::picture::fit_shown(picture.0, picture.1, view, true).0;
    if wide(tile) > wide(out) { tile } else { out }
}

/// What a zoomed camera's frames are made to fit, for a tile `at` pixels:
/// the tile grown to cover a 1920×1080 screen, so they're made as they
/// come (the feed doesn't grow them) unless the camera films larger still.
pub(crate) fn zoomed_bounds((width, height): (u32, u32)) -> (u32, u32) {
    let grown = f64::max(
        1.0,
        f64::max(
            1920.0 / f64::from(width.max(1)),
            1080.0 / f64::from(height.max(1)),
        ),
    );
    (
        (f64::from(width) * grown).round() as u32,
        (f64::from(height) * grown).round() as u32,
    )
}

/// A tile was clicked, by its place, and is shown large; or beside the
/// tiles, and none is.
pub fn focus_tile(app: &mut App, place: Option<usize>) {
    app.call.focus = place.and_then(|place| staged(app).focus_at(place));
    if app.call.focus.is_none() {
        app.call.full = false;
    }
    place_videos(app);
}

/// A tile pressed on the stage, for the second press of a double click.
#[derive(Debug)]
pub struct Clicked {
    /// Whose or which tile, by what it shows (`slot_key`).
    tile: String,
    at: std::time::Instant,
    spot: iced::Point,
    /// It was a double click's already: what's pressed there meanwhile is
    /// that click going on, and does nothing.
    spent: bool,
}

#[cfg(test)]
impl Clicked {
    /// As if it had been pressed `by` earlier.
    pub fn age(&mut self, by: std::time::Duration) {
        self.at = self.at.checked_sub(by).expect("the clock goes back so far");
    }
}

/// How far the pointer may move between a double click's presses.
const SAME_SPOT: f32 = 4.0;

/// The tile showing `tile` was pressed: `to` goes large, or none does, at
/// once; pressed twice, that tile goes full screen instead, wherever the
/// first press put it.
pub fn press_tile(app: &mut App, tile: String, to: Option<usize>) {
    // On its way there, the window still shows as it was.
    if app.call.full || pressed_twice(app, Some(&tile)) {
        return;
    }
    app.call.clicked = Some(Clicked {
        tile,
        at: std::time::Instant::now(),
        spot: app.pressed.get(),
        spent: false,
    });
    focus_tile(app, to);
}

/// Whether this press, on `tile` or beside them all, belongs to a double
/// click: a second one soon on the same tile, or where the first was, whose
/// tile the first press may have moved from under the pointer. The first's
/// tile then goes full screen.
pub fn pressed_twice(app: &mut App, tile: Option<&str>) -> bool {
    let spot = app.pressed.get();
    let Some(first) = &app.call.clicked else {
        return false;
    };
    let there = spot.distance(first.spot) <= SAME_SPOT;
    // One already used up takes only what's pressed right there.
    let same = there || !first.spent && tile == Some(first.tile.as_str());
    if !same || first.at.elapsed() > crate::desktop::desktop().double_click_time() {
        return false;
    }
    if first.spent {
        return true;
    }
    let stage = staged(app);
    let voice = &app.client.state().voice;
    let place = stage
        .slots()
        .iter()
        .position(|slot| slot_key(voice, *slot) == first.tile);
    let Some(focus) = place.and_then(|place| stage.focus_at(place)) else {
        return false;
    };
    app.call.focus = Some(focus);
    app.call.full = true;
    wake_controls(app);
    app.call.pointed = None;
    if let Some(first) = &mut app.call.clicked {
        first.spent = true;
    }
    place_videos(app);
    true
}

/// The large tile left full screen, by a double click perhaps: a press more
/// there is that click going on.
pub fn spend_click(app: &mut App) {
    if let Some(tile) = large_key(app) {
        app.call.clicked = Some(Clicked {
            tile,
            at: std::time::Instant::now(),
            spot: app.pressed.get(),
            spent: true,
        });
    }
}

/// A frame by its key, fitted into its tile with `corners` cut round
/// on `behind` (none full screen), and ringed while the lamp is lit.
pub fn frame<'a>(
    app: &'a App,
    key: &str,
    corners: Option<(u32, u32)>,
    ringed: Option<Lamp>,
) -> Option<Element<'a, Message>> {
    frame_with(app, key, corners, ringed, true)
}

/// [`frame`], its zoomed picture dragged by the pointer only where `pan`.
pub fn frame_with<'a>(
    app: &'a App,
    key: &str,
    corners: Option<(u32, u32)>,
    ringed: Option<Lamp>,
    pan: bool,
) -> Option<Element<'a, Message>> {
    frame_in(app, key, corners, ringed, pan, app.device_scale())
}

/// [`frame_with`], in a window of `scale` pixels to the unit.
pub(crate) fn frame_in<'a>(
    app: &'a App,
    key: &str,
    corners: Option<(u32, u32)>,
    ringed: Option<Lamp>,
    pan: bool,
    scale: f32,
) -> Option<Element<'a, Message>> {
    app.video.has(key).then(|| {
        // Every picture shows whole, bars beside it where its shape isn't
        // the tile's: only the wheel zooms it in.
        let camera = key != OWN_SCREEN && !key.starts_with("stream:") && !key.starts_with("clip:");
        let mut video = Video::new(&app.video, key, Color::BLACK)
            .scale(scale)
            .upscale(app.call.upscaled.get(key).copied())
            .smooth(app.call.smoothed.contains(key))
            .ringed(ringed)
            .pan(pan)
            // Stream Crop: a watched stream cut to the shape chosen.
            .crop(crate::sound_extras::crop(
                &app.layout.prefs,
                key.starts_with("stream:"),
                camera && key != crate::call::camera_preview::KEY,
            ));
        // A camera's first picture fades in over its placeholder.
        if camera {
            video = video.fade_from(app.theme.raised);
        }
        let video = match corners {
            // As Appearance's corner roundness says, as the tile's own are.
            Some((radius, behind)) => video.corners(
                backcord_iced_kit::renderer::corner(radius as f32, radius as f32 * 2.0).round()
                    as u32,
                behind,
            ),
            None => video,
        };
        Element::from(video)
    })
}

/// A voice channel's view: its header, then its call's stage with the
/// controls, or its Join while this account is elsewhere.
pub fn call_view(app: &App) -> Element<'_, Message> {
    // Over the whole screen, the call is a layer of its own.
    if theatre_shown(app) {
        return Space::new().width(Length::Fill).height(Length::Fill).into();
    }
    let line = bar(app.theme.outline_chat, Length::Fill, 1);
    let body = if voice_here(app) {
        call_panel(app)
    } else {
        join_view(app)
    };
    // The window's ground is the chat's; the stage paints its own only
    // where a theme gives it another (none built in does), as a ground
    // under the video is drawn again with every frame shown.
    let theme = &app.theme;
    let stage = (theme.stage != theme.chat).then_some(theme.stage);
    // The banners show over the call too, under the header.
    let column = column![crate::header::view(app.ctx()), line]
        .extend(crate::banners::view(app.ctx()))
        .push(body);
    let call = container(column)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| stage.map(fill).unwrap_or_default());
    // In a row either way, so the call keeps its state as the chat opens.
    row![call]
        .extend(voice_chat_shown(app).then(|| voice_chat_view(app)))
        .into()
}

/// The voice channel's call over the whole screen: only its tiles, with
/// the call's controls along their bottom (the button back at their
/// right) and, while the chat is closed, its button at their top right
/// while the pointer moves; the chat beside them when it's open, as beside
/// the call.
pub fn theatre_view(app: &App) -> Option<Element<'_, Message>> {
    if !theatre_shown(app) {
        return None;
    }
    let theme = &app.theme;
    let size = stage_size(app);
    let mut stage = stack![
        stage_view(app),
        super::flight::controls(
            app,
            super::flight::What::Call,
            full_screen_controls(app, theatre_button(app)),
        ),
    ];
    let has_chat = app
        .client
        .state()
        .selected_room()
        .is_some_and(|room| room.direct || room.voice_chat());
    if has_chat && !theatre_chat(app) && controls_awake(app) {
        let open = if voice_selected(app) {
            Message::Side(crate::sidebar::Event::VoiceChat(true))
        } else {
            Message::Call(Event::TheatreChat(true))
        };
        let chat = controls::round_button(
            app.look().glyph(Icon::Chat, ROUND_GLYPH, theme.text),
            backcord_iced_kit::i18n::tr("Show chat"),
            theme.raised,
            theme,
            Some(open),
        );
        stage = stage.push(
            container(Rise::new(chat))
                .padding(16)
                .width(Length::Fill)
                .align_x(Alignment::End),
        );
    }
    // Solid over the window it covers, also where a theme's grounds let its
    // background through; Black Glass hides that window and stays glass.
    let ground = if crate::look_extras::glass_shown(app, &theme.id) {
        theme.stage
    } else {
        Color {
            a: 1.0,
            ..theme.stage
        }
    };
    let mut screen =
        row![container(stage.width(size.width).height(size.height)).style(move |_| fill(ground))];
    if theatre_chat(app) {
        screen = screen.push(voice_chat_view(app));
    }
    // Tab goes among its own controls, never what it covers.
    let screen = iced::widget::opaque(
        container(screen)
            .id(iced::widget::Id::new(crate::app::focus::START))
            .width(Length::Fill)
            .height(Length::Fill),
    );
    let screen = Rest::new(screen, controls_away(app));
    Some(super::flight::over(app, super::flight::What::Call, screen))
}

/// The voice channel's chat beside its call, as Discord shows it: a head
/// with its name and a close button, its messages, and its composer.
fn voice_chat_view(app: &App) -> Element<'_, Message> {
    let ctx = app.ctx();
    let theme = &app.theme;
    let name = app
        .client
        .state()
        .selected_room()
        .map_or("", |room| room.name.as_str());
    let head = row![
        ctx.look.glyph(Icon::Chat, 18, theme.muted),
        container(
            backcord_iced_kit::elide::elide(name)
                .size(16)
                .font(crate::fonts::BOLD)
                .color(theme.text)
        )
        .width(Length::Fill),
        ctx.look
            .icon_button(
                Icon::X,
                backcord_iced_kit::i18n::tr("Close chat"),
                if voice_selected(app) {
                    Message::Side(crate::sidebar::Event::VoiceChat(false))
                } else {
                    Message::Call(Event::TheatreChat(false))
                }
            )
            .below(),
    ];
    let ground = theme.chat;
    let body = column![
        crate::thread::panel_head(ctx, head),
        crate::timeline::view::timeline(ctx),
        crate::composer::view(ctx),
    ]
    .height(Length::Fill);
    let panel = row![
        bar(theme.line, 1, Length::Fill),
        container(body)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| fill(ground)),
    ]
    .width(voice_chat_width(app))
    .height(Length::Fill);
    // It slides in as it opens, and back out over the call as it closes, as
    // the member list does beside a chat.
    use crate::widgets::{come, ghost};
    // Once, though full screen builds it anew.
    let since = Some(&app.call.chat_since);
    let panel = come::enters(panel, since, come::How::Slide(SLIDES));
    ghost::leaves(panel, "voice-chat", 0, 0, ghost::Leave::Slide(SLIDES))
}

/// The call this account is in: the line over the stage, the stage
/// (unless it's full screen), and the controls.
pub fn call_panel(app: &App) -> Element<'_, Message> {
    let theme = &app.theme;
    let line = container(
        text(voice_description(app))
            .size(14)
            .color(theme.muted)
            .align_x(Alignment::Center)
            .width(Length::Fill),
    )
    .padding(Padding {
        top: 16.0,
        left: 16.0,
        right: 16.0,
        bottom: 0.0,
    })
    .height(CONTROLS - CONTROLS_HEIGHT);
    let size = stage_size(app);
    let stage: Element<'_, Message> = if full_shown(app) {
        Space::new().width(size.width).height(size.height).into()
    } else if let Some(page) = crate::call::stage_channel::page(app) {
        page
    } else {
        stage_view(app)
    };
    // The controls whole at the bottom whatever's over the stage: should
    // it come out taller than the room left, its foot is cut, not them.
    // The sounds played lately over the stage's foot, as Discord's echo.
    let stage: Element<'_, Message> = match crate::call::popups::soundboard::echoes(app.ctx()) {
        Some(echoes) => stack![
            stage,
            container(echoes)
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(Padding::ZERO.bottom(12))
                .align_x(Alignment::Center)
                .align_y(Alignment::End),
        ]
        .into(),
        None => stage,
    };
    column![line]
        .push(crate::call::stage_channel::bar(app))
        .push(container(stage).height(Length::Fill).clip(true))
        .push(call_controls(app))
        .into()
}

/// What the line over the stage, or a channel's Join, says of the call.
pub fn voice_description(app: &App) -> String {
    let state = app.client.state();
    let voice = &state.voice;
    let room = state.selected_room();
    let present = room.map_or(&[][..], |room| room.people.as_slice());
    // The call's people stay on the stage meanwhile.
    if voice_here(app) && voice.phase == voice::Phase::Reconnecting {
        return backcord_iced_kit::i18n::tr("Reconnecting voice...").into();
    }
    if room.is_some_and(|room| room.locked) {
        return backcord_iced_kit::i18n::tr(
            "Your roles on this Discord server don't let you join this channel.",
        )
        .into();
    }
    if let Some(room) = crate::call::dm::dm_call(app).filter(|_| voice_here(app)) {
        let ringing: Vec<&str> = room
            .ringing
            .iter()
            .map(|person| person.name.as_str())
            .collect();
        return if !ringing.is_empty() {
            backcord_iced_kit::i18n::t(format!("Calling {}...", ringing.join(", ")))
        } else if voice.participants.len() == 1 {
            backcord_iced_kit::i18n::tr("Nobody else is in the call yet.").into()
        } else {
            String::new()
        };
    }
    if voice_here(app) {
        return if voice.participants.len() == 1 {
            backcord_iced_kit::i18n::tr(
                "You're here alone. Stay as long as you like; others can join later.",
            )
            .into()
        } else {
            String::new()
        };
    }
    let join = if joins_muted(app) {
        backcord_iced_kit::i18n::tr("Join muted and hang out.")
    } else {
        backcord_iced_kit::i18n::tr("Join and hang out.")
    };
    if present.is_empty() {
        backcord_iced_kit::i18n::t(format!("{join} The channel stays here when empty."))
    } else {
        super::who_is_here(present, "{} is here. {}", "{} are here. {}", join)
    }
}

/// The next call starts muted.
pub fn joins_muted(app: &App) -> bool {
    let (unmuted, deafened) = crate::account::joins(app);
    !unmuted || deafened
}

/// A voice channel this account isn't in: what it is, and a way to join.
fn join_view(app: &App) -> Element<'_, Message> {
    let theme = &app.theme;
    let state = app.client.state();
    let id = state.selected.clone().unwrap_or_default();
    let raised = theme.raised;
    let on_stage = state
        .selected_room()
        .is_some_and(|room| room.mark.kind == backcord_core::chat::MarkKind::Stage);
    let icon = if on_stage { Icon::Stage } else { Icon::Volume };
    let badge = container(app.look().glyph(icon, 38, theme.secondary))
        .center(80)
        .style(move |_| rounded(raised, 40));
    // Who is there already, so it's plain whom one joins.
    let people = crate::call::dm::offered(app);
    let head: Element<'_, Message> = if people.is_empty() {
        badge.into()
    } else {
        crate::call::dm::faces(app, people, stage_size(app).width - 2.0 * 32.0)
    };
    let mut panel = column![
        head,
        text(app.header.name.as_str())
            .size(24)
            .font(crate::fonts::BOLD)
            .color(theme.text)
            .align_x(Alignment::Center),
    ]
    .spacing(14)
    .padding(32)
    .align_x(Alignment::Center);
    // A stage says what's told on it and to how many, as Discord's.
    if on_stage && let Some(live) = app.client.app.live_stage(&id) {
        use backcord_iced_kit::i18n::t;
        panel = panel
            .push(
                text(live.topic)
                    .size(16)
                    .font(crate::fonts::BOLD)
                    .color(theme.text)
                    .align_x(Alignment::Center),
            )
            .push(live.event.map(|event| {
                text(crate::call::stage_channel::event_words(&event.name))
                    .size(14)
                    .color(theme.secondary)
                    .align_x(Alignment::Center)
            }))
            .push(
                text(format!(
                    "{} · {}",
                    t(format!("{} speaking", live.speakers)),
                    t(format!("{} in audience", live.audience)),
                ))
                .size(14)
                .color(theme.live)
                .align_x(Alignment::Center),
            );
    }
    let locked = state.selected_room().is_some_and(|room| room.locked);
    let words = if on_stage && !locked {
        backcord_iced_kit::i18n::tr("You join its audience, muted.").to_owned()
    } else {
        voice_description(app)
    };
    panel = panel.push(
        text(words)
            .color(theme.secondary)
            .align_x(Alignment::Center),
    );
    if state.voice_full(&id) {
        panel = panel.push(
            text(backcord_iced_kit::i18n::tr("This voice channel is full."))
                .size(14)
                .color(theme.danger)
                .align_x(Alignment::Center),
        );
    }
    // Call Timer: how long the call has gone on, while anyone is in it.
    if crate::call::dock::call_timer(&app.layout.prefs)
        && let Some(started) = state
            .selected_room()
            .filter(|room| !room.people.is_empty())
            .and_then(|room| room.voice_started)
    {
        // In the middle of room that any clock fits in: its words change
        // width each second, and nothing is laid out again for it.
        let clock = crate::call::dock::call_clock(started)
            .filling(0.5)
            .size(14)
            .color(theme.secondary);
        panel = panel.push(container(clock).width(120));
    }
    let encrypted = state.preview
        || state
            .selected_room()
            .is_some_and(|room| room.call_encrypted());
    if !encrypted {
        panel = panel.push(
            text(backcord_iced_kit::i18n::tr(
                "This channel is unencrypted. BACKCORD only joins encrypted voice channels.",
            ))
            .size(16)
            .color(crate::theme::legible(theme.accent, theme.stage, theme.text))
            .align_x(Alignment::Center),
        );
    }
    let label = if state.voice.active() {
        backcord_iced_kit::i18n::tr("Switch voice channel")
    } else if on_stage {
        backcord_iced_kit::i18n::tr("Join Stage")
    } else {
        backcord_iced_kit::i18n::tr("Join voice")
    };
    let can_join = app.client.state().can_join_voice(&id);
    let join: Element<'_, Message> = controls::action(
        theme,
        label,
        controls::Kind::Primary,
        can_join.then(|| Message::Call(Event::Join(id))),
    )
    .into();
    panel = panel.push(container(join).padding(Padding {
        top: 6.0,
        ..Padding::ZERO
    }));
    container(crate::call::corner::keep_clear(app, panel))
        .center(Length::Fill)
        .into()
}

/// The stage: the tiles where they go, scrolled when they're taller
/// than it.
pub fn stage_view(app: &App) -> Element<'_, Message> {
    if full_shown(app) {
        return stage_tiles(app);
    }
    // Where it is, for what goes over the whole screen from it.
    let mut room = stage_size(app);
    room.height -= stage_foot(app, staged(app).slots().len());
    app.call.flights.stage_room.set(room);
    backcord_iced_kit::widgets::flight::notes(stage_tiles(app), &app.call.flights.stage_at)
}

fn stage_tiles(app: &App) -> Element<'_, Message> {
    let size = stage_size(app);
    let full = full_shown(app);
    let (slots, focused, tiles, content) = stage(app);
    // A click beside the large tile shows the grid again.
    let beside = if focused.is_some() && !full {
        Message::Call(Event::Focus(None))
    } else {
        Message::Nothing
    };
    let leaving = &app.call.leaving;
    let mut layers = stack![
        mouse_area(Space::new().width(Length::Fill).height(Length::Fill)).on_press(beside),
        // Those gone, under the ones that glide over their places.
        tile_motion::left(leaving),
    ];
    let mut glides = app.call.glides.borrow_mut();
    let voice = &app.client.state().voice;
    let keys: Vec<String> = slots.iter().map(|slot| slot_key(voice, *slot)).collect();
    // Shown already, and not only now over the whole window or back.
    let going_on = !glides.keys.is_empty() && glides.full == full;
    // People or streams came or went, or another tile is large: the tiles
    // glide to their new places and sizes. A window resized moves them at
    // once, frame by frame, as Discord's does.
    let arranged = side::arranged(app, &slots);
    let reflowed =
        going_on && (glides.keys != keys || glides.focused != focused || glides.side != arranged);
    let now = backcord_iced_kit::widgets::motion::moment();
    if tile_motion::glide_time().is_zero() {
        leaving.forget();
    } else if going_on {
        for (key, (_, from, since)) in &glides.at {
            if !keys.contains(key) {
                leaving.go(key, tile_motion::glided(*from, *since, now), now);
            }
        }
    }
    // On whole pixels, tiles beside each other may differ by one in height:
    // their avatars are all sized by the least, so one decoration that
    // several people wear comes at one size, and plays once for them all.
    let least = tiles
        .iter()
        .enumerate()
        .filter(|(place, bounds)| focused != Some(*place) && bounds.height > 0.0)
        .map(|(_, bounds)| bounds.height)
        .fold(f32::INFINITY, f32::min);
    // In a large call its pictures keep their frames.
    let players = &app.ctx().pictures.players;
    let _thrifty = (slots.len() >= CROWD).then(|| players.thrifty(CROWD_GAP));
    let mut kept = std::collections::HashMap::new();
    // The glows of those speaking, above every tile, so the tiles beside
    // them don't cut them off where they begin: they fade out over them.
    let mut glows = tile::Glows::default();
    // A large call's grid scrolls: only the tiles near its viewport are
    // built, as a list's rows are, each of the others an empty place that
    // glides, comes and goes the same. All while the keys are on something,
    // which go from tile to tile, and over a stage's audience, whose page
    // scrolls apart.
    let all = full
        || all_tiles()
        || content <= size.height + 0.5
        || crate::widgets::press::held().is_some()
        || crate::call::stage_channel::crowd(app);
    let scrolled = app.call.scrolled;
    let near = |drawn: Rectangle| {
        all || (drawn.y < scrolled + size.height + crate::sync::MARGIN
            && drawn.y + drawn.height > scrolled - crate::sync::MARGIN)
    };
    for (place, (slot, bounds)) in slots.iter().zip(&tiles).enumerate() {
        if bounds.width <= 0.0 || (full && focused != Some(place)) {
            continue;
        }
        let large = focused == Some(place);
        let tall = if large { bounds.height } else { least };
        let key = keys[place].clone();
        let to = *bounds;
        let (from, since) = match glides.at.get(&key) {
            Some(&(old, from, since)) if old == to => (from, since),
            Some(&(old, from, since)) if reflowed => {
                // From where it's drawn now, however far it had got.
                let drawn = tile_motion::glided(from, since, now).over(old);
                (Way::between(drawn, to), now)
            }
            _ => (Way::HOME, now),
        };
        // Back from full screen, tiles not drawn there are nobody new.
        if going_on && !glides.keys.contains(&key) {
            glides.joined.insert(key.clone(), now);
        }
        let joined = glides.joined.get(&key).copied();
        kept.insert(key.clone(), (to, from, since));
        if !full && let Some(ring) = ring(app, *slot) {
            glows.push(*bounds, tile::RADIUS, ring, from, since);
        }
        // On its way from one place to another, it's built wherever it is.
        let tile = if near(to) || tile_motion::glided(from, since, now) != Way::HOME {
            stage_tile(app, place, *slot, to, tall, large, full)
        } else {
            Space::new().width(to.width).height(to.height).into()
        };
        let tile = tile_motion::leaves(tile, leaving, key);
        let tile = tile_motion::join(tile, joined);
        let tile = tile_motion::glide(tile, from, since);
        layers = layers.push(pin(tile).x(bounds.x).y(bounds.y));
    }
    glides.joined.retain(|key, _| kept.contains_key(key));
    leaving.retain(|key| kept.contains_key(key));
    glides.at = kept;
    glides.keys = keys;
    glides.focused = focused;
    glides.side = arranged;
    glides.full = full;
    drop(glides);
    let mut room = size;
    room.height -= stage_foot(app, slots.len());
    // There always, so the stage keeps its shape as they speak and stop.
    let drawn = layers.push(glows).width(size.width).height(content);
    // The bars apart, always second: a drag goes on as tiles come and go.
    let grid = stack![drawn, side::bars(app, &slots, room)]
        .width(size.width)
        .height(content);
    // Over a stage's audience they scroll with it, in its page.
    if !full && crate::call::stage_channel::crowd(app) {
        return grid.into();
    }
    if content <= size.height + 0.5 {
        return container(grid)
            .width(size.width)
            .height(size.height)
            .clip(true)
            .into();
    }
    // Told as a tile comes into sight or leaves it, whose camera starts or
    // stops being made, and at the list's own steps, not at each frame.
    crate::widgets::Settle::at_edges(
        scroll_view(grid)
            .width(size.width)
            .height(size.height)
            .on_scroll(|viewport| Message::Call(Event::StageScrolled(viewport))),
        |message| match message {
            Message::Call(Event::StageScrolled(viewport)) => Some(viewport),
            _ => None,
        },
        sight_edges(&tiles, size.height),
    )
    .into()
}

#[cfg(test)]
thread_local! {
    /// Every tile built, as before only those near were: what it's measured
    /// against.
    pub static ALL_TILES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn all_tiles() -> bool {
    ALL_TILES.get()
}

#[cfg(not(test))]
const fn all_tiles() -> bool {
    false
}

/// Where a stage `height` high is scrolled to as each of its tiles comes
/// into sight, or leaves it, as [`shown_at`] tells.
pub fn sight_edges(tiles: &[Rectangle], height: f32) -> Vec<f32> {
    tiles
        .iter()
        .filter(|tile| tile.width > 0.0)
        .flat_map(|tile| [tile.y - height, tile.y + tile.height])
        .collect()
}

/// The tiles from which the call's moving pictures play thriftily
/// (`Players::thrifty`), and the least time between one's frames then.
pub(super) const CROWD: usize = 10;
pub(super) const CROWD_GAP: std::time::Duration = std::time::Duration::ZERO;

/// The addresses of the decorations worn on the call's tiles while the
/// stage shows: of those whose tile shows their avatar, not their camera.
pub fn decorations(app: &App) -> Vec<&str> {
    // Full Avatar Tiles' avatars fill their tiles, and wear none.
    if !stage_shown(app) || app.layout.prefs.full_avatar_tiles.unwrap_or(false) {
        return Vec::new();
    }
    let cosmetics = app.client.state().cosmetics;
    let staged = staged(app);
    let people = staged.participants;
    staged
        .slots()
        .into_iter()
        .filter_map(|slot| match slot {
            Slot::Person(index) => Some(&people[index]),
            Slot::OwnScreen | Slot::Stream(_) => None,
        })
        .filter(|person| !staged.filmed(person))
        .filter_map(|person| cosmetics.decoration(person.decoration.as_deref()))
        .collect()
}

/// The id of a camera's placeholder until its first picture.
pub const CAMERA_LOADING: &str = "camera-loading";

/// What a tile shows, the same wherever it moves to on the stage.
fn slot_key(voice: &voice::State, slot: Slot) -> String {
    match slot {
        Slot::OwnScreen => OWN_SCREEN.to_owned(),
        Slot::Stream(index) => format!("stream:{}", on_stage(voice)[index].id),
        Slot::Person(index) => on_stage(voice)[index].id.clone(),
    }
}

/// What the tile under the pointer shows, if one is.
pub fn pointed_key(app: &App) -> Option<String> {
    let place = app.call.pointed?;
    let (slots, ..) = stage(app);
    let slot = *slots.get(place)?;
    Some(slot_key(&app.client.state().voice, slot))
}

/// The speaking ring of the tile at `slot`, top and foot, and its lamp, lit
/// while they speak: green, or with Speaking lights in profile colours their
/// profile's, as neon. None while they're muted or the wheel has their
/// picture zoomed.
fn ring(app: &App, slot: Slot) -> Option<((Color, Color), Lamp)> {
    let Slot::Person(index) = slot else {
        return None;
    };
    let person = &on_stage(&app.client.state().voice)[index];
    let light = light(person).filter(|_| !app.video.zoomed(&person.id))?;
    let colours = super::lights::colours(app.ctx(), &person.person, person.avatar.as_deref())
        .unwrap_or((app.theme.live, app.theme.live));
    Some((colours, super::lights::lamp(light)))
}

/// One tile on the stage, its avatar sized for a tile `tall` high.
fn stage_tile(
    app: &App,
    place: usize,
    slot: Slot,
    bounds: Rectangle,
    tall: f32,
    large: bool,
    full: bool,
) -> Element<'_, Message> {
    let theme = &app.theme;
    let voice = &app.client.state().voice;
    let size = bounds.size();
    // Full screen, what the pointer brings goes with it as it rests.
    let away = controls_away(app);
    let pointed = app.call.pointed == Some(place) && !away;
    let corners = (!full).then(|| (tile::RADIUS as u32, rgb(theme.stage)));
    let watched_of = |id: &str| voice.watching.iter().find(|watching| watching.user == id);
    let watch_viewers = |id: &str| {
        watched_of(id)
            .and_then(|watching| stream_viewers(app, &watching.viewers, Some(&watching.user)))
    };
    let mut stop_user: Option<String> = None;
    // A watched stream's right click opens its own menu, Stop Watching
    // first, rather than its streamer's.
    let mut stream_right: Option<String> = None;
    let mut viewers = None;
    let mut on_press = Message::Call(Event::Tile(slot_key(voice, slot), Some(place)));
    let mut right = None;
    // Phoenix's notices over a camera or stream, and its size, frame rate
    // and codec while the pointer is on it.
    let mut notes: Vec<String> = Vec::new();
    let mut info: Option<String> = None;
    let mut limit = None;
    // What viewers get in place of the whole of this account's screen.
    let mut on_air = None;
    let mut tile = match slot {
        Slot::OwnScreen => {
            let sharing = voice.sharing.as_ref();
            let live = sharing.is_some_and(|sharing| sharing.phase == SharePhase::Live);
            if live && let Some((said, held)) = super::details::sending_info(app) {
                limit = super::details::sending_limit(app);
                // The line says the same, quietly.
                let told = limit == Some(backcord_core::stream_limit::Limit::Line);
                notes = held
                    .into_iter()
                    .filter(|notice| !told || *notice != super::details::NETWORK_REDUCING)
                    .map(|notice| backcord_iced_kit::i18n::tr(notice).to_owned())
                    .collect();
                info = pointed.then_some(said);
            }
            let status = share_status(voice);
            let showing = sharing.map(|sharing| sharing.showing).unwrap_or_default();
            on_air = super::on_air::said(showing);
            let mut framed = frame(app, OWN_SCREEN, corners, None);
            // Zoom for viewers: the wheel and a drag are theirs over it.
            if !showing.paused
                && let Some(view) = showing.view
                && let Some((_, picture)) = app.video.frame(OWN_SCREEN)
            {
                framed = framed.map(|framed| {
                    let aim = aim::Aim::new(view, picture, |view| {
                        Message::Call(Event::OnAir(super::on_air::Event::View(Some(view))))
                    });
                    stack![framed, aim].into()
                });
            }
            // The whiteboard, large: the pointer draws on it.
            if large
                && showing.board
                && !showing.paused
                && !app.video.zoomed(OWN_SCREEN)
                && let Some((_, picture)) = app.video.frame(OWN_SCREEN)
            {
                framed = framed.map(|framed| {
                    use super::board::Event as Drawn;
                    let pad = pad::Pad::new(
                        app.call.board.pen(),
                        showing.view,
                        picture,
                        |stroke| Message::Call(Event::Board(Drawn::Begin(stroke))),
                        |spots| Message::Call(Event::Board(Drawn::More(spots))),
                    )
                    .straight(&app.call.board.straight);
                    stack![framed, pad].into()
                });
            }
            // Under the notes at its top; away with the call's controls.
            if large && showing.board && !showing.paused && !away {
                framed = framed.map(|framed| {
                    let bar = super::board::bar(app, (size.width - 32.0).max(80.0));
                    let bar = container(bar).center_x(Length::Fill).padding(Padding {
                        top: BOARD_BAR,
                        ..Padding::from([0, 16])
                    });
                    stack![framed, bar].into()
                });
            }
            // The pen over anything else shared, large too.
            if large && draw::shown(app) {
                framed = framed.map(|framed| draw::over(app, framed, size.width, away));
            }
            // Or the boxes over what nobody watching can read.
            if large && areas::shown(app) {
                framed = framed.map(|framed| areas::over(app, framed, size.width, away));
            }
            let note = (!live && framed.is_some()).then_some(status);
            viewers = sharing.and_then(|sharing| stream_viewers(app, &sharing.viewers, None));
            let content =
                framed.unwrap_or_else(|| tile::note(app.look(), Some(Icon::ScreenShare), status));
            let base = Tile::new(size, content, Some(Color::BLACK));
            if app.video.zoomed(OWN_SCREEN) {
                base
            } else {
                base.chip(tile::chip(
                    app.look(),
                    Vec::new(),
                    own_name(voice),
                    MEDIUM,
                    live,
                    note,
                ))
            }
        }
        Slot::Stream(index) => {
            let person = &on_stage(voice)[index];
            let watched = watched_of(&person.id).is_some();
            right = Some(person.id.clone());
            let (content, ground) = if watched {
                let key = format!("stream:{}", person.id);
                let incoming = super::details::incoming_info(app, &key);
                if watched_of(&person.id).is_some_and(|watching| watching.paused) {
                    notes.push(backcord_iced_kit::i18n::t(format!(
                        "{} minimised the app",
                        person.user
                    )));
                } else if incoming.as_ref().is_some_and(|(_, reduced)| *reduced) {
                    notes.push(backcord_iced_kit::i18n::tr(REDUCED).to_owned());
                }
                info = incoming.filter(|_| pointed).map(|(said, _)| said);
                viewers = watch_viewers(&person.id);
                stop_user = Some(person.id.clone());
                stream_right = Some(person.id.clone());
                let content = frame(app, &format!("stream:{}", person.id), corners, None)
                    .unwrap_or_else(|| tile::note(app.look(), None, watch_status(app, &person.id)));
                (content, Color::BLACK)
            } else {
                on_press = Message::Call(Event::WatchOnly(person.id.clone()));
                stream_invite(app, &person.id, size)
            };
            let base = Tile::new(size, content, Some(ground));
            if app.video.zoomed(&format!("stream:{}", person.id)) {
                base
            } else {
                let (name, font) = tile_name(app, person);
                base.chip(tile::tinted_chip(
                    app.look(),
                    vec![(Icon::ScreenShare, tile::MARK, None)],
                    name,
                    font,
                    // Frozen, its picture isn't live.
                    !super::frozen(app, &person.id),
                    None,
                    tile_color(app, person),
                ))
            }
        }
        Slot::Person(index) => {
            let person = &on_stage(voice)[index];
            right = Some(person.id.clone());
            // Their camera, or their picture: their stream has a tile of
            // its own. A camera turned off here shows their picture, its
            // mark at their name.
            let video_off = person.video.is_some()
                && !person.local
                && crate::call::popups::person::video_hidden(app, &person.person);
            let filmed = person.video.as_ref().filter(|_| !video_off).and_then(|_| {
                // Speaking, its tile glows round its ring (below).
                let ringed = light(person)
                    .filter(|_| !app.video.zoomed(&person.id))
                    .map(super::lights::lamp);
                frame(app, &person.id, corners, ringed)
            });
            if filmed.is_some()
                && !person.local
                && let Some((said, reduced)) = super::details::incoming_info(app, &person.id)
            {
                if reduced {
                    notes.push(backcord_iced_kit::i18n::tr(REDUCED).to_owned());
                }
                info = pointed.then_some(said);
            }
            let mut theme_colours = None;
            let (content, ground) = if let Some(filmed) = filmed {
                (filmed, Some(Color::BLACK))
            } else if person.video.is_some() && !video_off {
                // Their camera's on and its first picture hasn't come: a
                // dark placeholder with Discord's cubes going round,
                // fading in over the stage.
                let radius = if full { 0.0 } else { tile::RADIUS };
                let loading = backcord_iced_kit::widgets::tile_motion::placeholder(
                    theme.raised,
                    theme.accent,
                    radius,
                );
                (container(loading).id(CAMERA_LOADING).into(), None)
            } else if app.layout.prefs.full_avatar_tiles.unwrap_or(false) {
                // Full Avatar Tiles: the avatar fills the tile's height,
                // its corners rounded as the tile's.
                let opacity = if person.connected { 1.0 } else { 0.5 };
                let side = size.height.min(size.width).floor().max(16.0);
                let avatar = app.ctx().avatar(
                    person.avatar.as_deref(),
                    &person.user,
                    side,
                    tile::RADIUS,
                    opacity,
                );
                (
                    container(avatar).center(Length::Fill).into(),
                    Some(tile_ground(app, &person.person, person.avatar.as_deref())),
                )
            } else {
                // Their picture until their camera's first frame, as
                // without one; a camera whose frames stop keeps its
                // last.
                let (side, below) = layout::face(tall);
                let opacity = if person.connected { 1.0 } else { 0.5 };
                // Their decoration and a moving avatar play while the call
                // is in sight.
                let decoration = app
                    .client
                    .state()
                    .cosmetics
                    .decoration(person.decoration.as_deref());
                let avatar = app.ctx().face(
                    Face::new(person.avatar.as_deref(), &person.user, side)
                        .opacity(opacity)
                        .decoration(decoration, true),
                );
                // Avatar neon's halo under it, out of the layout.
                let avatar = match person
                    .avatar
                    .as_deref()
                    .and_then(|url| app.ctx().avatar_halo(url, side))
                {
                    Some((halo, reach)) => stack![
                        crate::widgets::Pic::new(halo, Size::new(side, side))
                            .at(Rectangle::new(
                                iced::Point::new(-reach, -reach),
                                Size::new(side + 2.0 * reach, side + 2.0 * reach),
                            ))
                            .opacity(opacity),
                        avatar,
                    ]
                    .into(),
                    None => avatar,
                };
                let content = container(avatar).center(Length::Fill).padding(Padding {
                    bottom: below,
                    ..Padding::ZERO
                });
                theme_colours = profile_theme(app, &person.person).map(|[top, bottom]| {
                    let (top, foot) = backcord_core::dominant_colour::tile_theme(top, bottom);
                    (hex(top), hex(foot))
                });
                (
                    content.into(),
                    Some(tile_ground(app, &person.person, person.avatar.as_deref())),
                )
            };
            // The emoji they sent lately rise over it.
            let content = match reactions_over(app, person) {
                Some(rising) => iced::widget::stack![content, rising].into(),
                None => content,
            };
            let marks = person_marks(app, person, video_off);
            let note = problem(person);
            // Another's stream is LIVE on its own tile; this account's
            // own shows LIVE here.
            let live = person.streaming && person.local;
            // While the wheel has the picture zoomed, no ring or name over it.
            let zoomed = app.video.zoomed(&person.id);
            let (colours, lamp) = ring(app, slot).unzip();
            let mut tile = Tile::new(size, content, ground)
                .ring_gradient(colours)
                .lamp(lamp.unwrap_or_default());
            if let Some((top, bottom)) = theme_colours {
                tile = tile.gradient(top, bottom);
            }
            // Hide Names takes it off, the grid's choice.
            if !zoomed && !app.layout.voice.hide_tile_names {
                // Their name in their display name style's font, then what
                // they're playing in a pill of its own, as Phoenix's.
                let (name, font) = tile_name(app, person);
                // Its marks in Neon icons and text's glow.
                let chip = tile::tinted_chip(
                    crate::pictures::neon_look(app),
                    marks,
                    name,
                    font,
                    live,
                    note,
                    tile_color(app, person),
                );
                tile = tile.chip(match playing(app, person) {
                    Some(game) => row![chip, game]
                        .spacing(8)
                        .width(Length::Shrink)
                        .align_y(Alignment::Center)
                        .into(),
                    None => chip,
                });
            }
            if person.local && voice.camera_phase == voice::CameraPhase::Starting {
                tile = tile.top_left(tile::pill(
                    backcord_iced_kit::i18n::tr("Starting camera..."),
                    GLASS,
                    Color::WHITE,
                ));
            }
            tile
        }
    };
    let limit = limit.map(|limit| super::details::limit_words(limit).to_owned());
    // The tools over it take the lines' place: what's left goes beside.
    let tools = slot == Slot::OwnScreen
        && large
        && !away
        && (super::board::tools_shown(app) || draw::shown(app) || areas::shown(app));
    let corner = if large || size.width >= NOTES_ROOM {
        let said = on_air
            .into_iter()
            .chain(limit)
            .chain(info.filter(|_| !tools))
            .collect();
        tile_notes(app, notes, said, tools)
    } else {
        small_notes(app, notes.into_iter().chain(limit).collect(), on_air)
    };
    if let Some(corner) = corner {
        tile = tile.top_left(corner);
    }
    if full {
        tile = tile.square();
    } else {
        // Its glow round it is the stage's, over the tiles beside it.
        tile = tile.glow_within();
    }
    if let Some(viewers) = viewers {
        tile = tile.top_right(viewers);
    }
    // A watched stream: its quality and LIVE at the top; on the large
    // tile, and on another while the pointer is on it, its sound and its
    // menu at the bottom, as Discord's.
    // In Neon icons and text's glow, as the call's bar.
    let glass = crate::pictures::neon_look(app);
    let mut corner_buttons = Vec::new();
    if let Some(user) = &stop_user {
        // A narrow tile keeps LIVE and its viewers, not the quality, so
        // nothing runs past its edge.
        if let Some(badge) = quality_badge(app, user, size.width < QUALITY_ROOM) {
            tile = tile.top_right(badge);
        }
        if pointed || (large && !away) {
            let muted = backcord_core::volume::stream_muted(&super::stream_key(app, user));
            corner_buttons.push(tile::glass_button(
                glass,
                if muted { Icon::VolumeOff } else { Icon::Volume },
                if muted {
                    backcord_iced_kit::i18n::tr("Unmute")
                } else {
                    backcord_iced_kit::i18n::tr("Mute")
                },
                Message::Call(Event::MuteStream(user.clone())),
            ));
            // Its menu has these too, where there's no room for them.
            if size.width >= STILL_ROOM {
                corner_buttons.push(tile::glass_button(
                    glass,
                    if super::frozen(app, user) {
                        Icon::Play
                    } else {
                        Icon::Pause
                    },
                    super::freeze_label(app, user),
                    Message::Call(Event::Freeze(user.clone())),
                ));
                corner_buttons.push(tile::glass_button(
                    glass,
                    Icon::Camera,
                    backcord_iced_kit::i18n::tr("Save Screenshot"),
                    Message::Call(Event::Still(user.clone())),
                ));
            }
            corner_buttons.push(tile::glass_button(
                glass,
                Icon::Ellipsis,
                backcord_iced_kit::i18n::tr("More Options"),
                Message::Call(Event::StreamMenu(user.clone())),
            ));
        }
    }
    // Someone's tile: their menu behind a "..." while the pointer is on
    // it, as Phoenix's.
    if pointed
        && stop_user.is_none()
        && let (Slot::Person(index), Some(room)) = (slot, voice.room.clone())
    {
        corner_buttons.push(tile::more_button(
            glass,
            backcord_iced_kit::i18n::tr("More Options"),
            Message::Call(Event::PersonMore(room, on_stage(voice)[index].id.clone())),
        ));
    }
    if large && pointed {
        let (icon, label) = if full {
            (
                Icon::Minimize,
                backcord_iced_kit::i18n::tr("Exit full screen"),
            )
        } else {
            (Icon::Maximize, backcord_iced_kit::i18n::tr("Full screen"))
        };
        // Left of the others, which stay under the pointer as it comes.
        let whole = Message::Call(Event::Full(!full));
        corner_buttons.insert(0, tile::glass_button(glass, icon, label, whole));
    }
    // The large tile's full screen are under the call's own controls, which
    // offer the same.
    let under = full && !app.call.folded;
    if !corner_buttons.is_empty() && !under {
        tile = tile.bottom_right(
            iced::widget::Row::with_children(corner_buttons)
                .spacing(8)
                .into(),
        );
    }
    if large {
        if full {
            on_press = Message::Nothing;
            // Again on its way back, it turns to the whole screen again.
            tile = tile.on_double(Message::Call(Event::Full(!app.call.full)));
        } else {
            // A click on the large tile shows the grid again, as Discord's.
            on_press = Message::Call(Event::Tile(slot_key(voice, slot), None));
        }
    }
    if let Some(user) = stream_right {
        tile = tile.on_right(move |at| Message::Call(Event::StreamMenuAt(user.clone(), at)));
    } else if let (Some(user), Some(room)) = (right, voice.room.clone()) {
        tile =
            tile.on_right(move |at| Message::Call(Event::Person(room.clone(), user.clone(), at)));
    }
    if !matches!(on_press, Message::Nothing) {
        let named = match slot {
            Slot::OwnScreen => own_name(voice).to_owned(),
            Slot::Stream(index) | Slot::Person(index) => on_stage(voice)[index].user.clone(),
        };
        tile = tile.named(named, theme.text);
    }
    tile.on_press(on_press)
        .on_point(
            Message::Call(Event::Point(place, true)),
            Message::Call(Event::Point(place, false)),
        )
        .into()
}

/// What a camera or stream whose picture came much smaller says.
const REDUCED: &str = "Reduced quality";

/// A tile's notices, each in the danger's colour on the glass, and under
/// them, in white, what limits the live screen and its size, frame rate and
/// codec, in its top left corner; `beside` one another, as few lines as they
/// take, over the drawing tools.
fn tile_notes<'a>(
    app: &App,
    notes: Vec<String>,
    said: Vec<String>,
    beside: bool,
) -> Option<Element<'a, Message>> {
    if notes.is_empty() && said.is_empty() {
        return None;
    }
    let warning = app.theme.danger;
    let glass = |words: String, ink: Color| -> Element<'a, Message> {
        container(text(words).size(12).font(crate::fonts::BOLD).color(ink))
            .padding([2, 8])
            .style(|_| iced::widget::container::Style {
                background: Some(GLASS.into()),
                border: iced::Border::default().rounded(11),
                ..Default::default()
            })
            .into()
    };
    let lines = notes
        .into_iter()
        .map(|note| glass(note, warning))
        .chain(said.into_iter().map(|line| glass(line, Color::WHITE)));
    if beside {
        return Some(
            iced::widget::Row::with_children(lines)
                .spacing(4)
                .wrap()
                .vertical_spacing(4)
                .into(),
        );
    }
    Some(iced::widget::Column::with_children(lines).spacing(4).into())
}

/// On a tile too small for its notes: a sign that says them under the
/// pointer, and what viewers get in place of the whole of it.
fn small_notes<'a>(
    app: &'a App,
    notes: Vec<String>,
    on_air: Option<String>,
) -> Option<Element<'a, Message>> {
    let sign = (!notes.is_empty()).then(|| -> Element<'a, Message> {
        let glyph = app.look().glyph(Icon::TriangleAlert, 14, app.theme.danger);
        let sign = container(glyph.boxed(22.0)).style(|_| crate::style::rounded(GLASS, 11));
        let said = crate::controls::tip(&app.theme, notes.join("\n"));
        iced::widget::tooltip(sign, said, iced::widget::tooltip::Position::Bottom)
            .gap(4)
            .into()
    });
    let on_air = on_air.and_then(|said| tile_notes(app, Vec::new(), vec![said], false));
    let lines: Vec<Element<'a, Message>> = sign.into_iter().chain(on_air).collect();
    (!lines.is_empty()).then(|| iced::widget::Column::with_children(lines).spacing(4).into())
}

/// What this account's own stream is called.
pub fn own_name(voice: &voice::State) -> &'static str {
    let sharing = voice.sharing.as_ref();
    if sharing.is_some_and(|sharing| sharing.showing.board) {
        backcord_iced_kit::i18n::tr("Your whiteboard")
    } else {
        backcord_iced_kit::i18n::tr("Your screen")
    }
}

/// Whether the call offers sending emoji to everyone in it: a Discord
/// call's, as Discord's voice channel effects.
pub fn effects_offered(voice: &voice::State) -> bool {
    voice
        .room
        .as_deref()
        .and_then(backcord_core::discord::parse_room)
        .is_some()
}

/// The emoji `person` sent in the call lately, and their join sound's,
/// each rising from the foot of their tile, as Discord's voice channel
/// effects; none while there are none.
fn reactions_over<'a>(app: &'a App, person: &voice::Participant) -> Option<Element<'a, Message>> {
    const SIDE: f32 = 40.0;
    let voice = &app.client.state().voice;
    let ctx = app.ctx();
    let mut rising = voice
        .reactions
        .iter()
        .filter(|reaction| reaction.user == person.person || reaction.user == person.id)
        .enumerate()
        .peekable();
    rising.peek()?;
    let mut layer = iced::widget::Stack::new()
        .width(Length::Fill)
        .height(Length::Fill);
    for (count, reaction) in rising {
        let picture = match &reaction.picture {
            Some(url) => ctx.sharp_picture(url, SIDE as u32, false),
            None => emojis::get(&reaction.emoji)
                .and_then(|emoji| ctx.emoji_picture(emoji.as_str(), SIDE as u32)),
        };
        let playing = reaction
            .picture
            .as_deref()
            .and_then(|url| ctx.playing_emoji(url, SIDE as u32, &ctx.pictures.players));
        let face: Element<'a, Message> = match (playing, picture) {
            (Some(playing), _) => playing.into(),
            (None, Some(picture)) => crate::widgets::Pic::square(picture, SIDE).into(),
            (None, None) => text(reaction.emoji.clone()).size(SIDE * 0.8).into(),
        };
        // Each a little aside from the one before, so several are seen.
        let aside: f32 = [0.0, -48.0, 48.0, -24.0, 24.0][count % 5];
        let placed = container(face)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::End)
            .padding(Padding {
                bottom: 12.0,
                left: aside.max(0.0) * 2.0,
                right: (-aside).max(0.0) * 2.0,
                top: 0.0,
            });
        layer = layer.push(backcord_iced_kit::widgets::tile_motion::rise(
            placed,
            reaction.at,
            voice::REACTION_LASTS,
            8.0,
        ));
    }
    Some(layer.into())
}

/// Someone's name on their tile, as Phoenix's: their server nickname, else
/// their name, in their display name style's font where they have one and
/// styles show, else the usual one; (Guest) after a guest's.
fn tile_name<'a>(
    app: &'a App,
    person: &'a voice::Participant,
) -> (std::borrow::Cow<'a, str>, iced::Font) {
    let state = app.client.state();
    let style = state
        .voice
        .room
        .as_deref()
        .and_then(|room| state.room(room))
        .and_then(|room| room.people.iter().find(|listed| listed.id == person.id))
        .and_then(|listed| listed.style.as_deref());
    let look = crate::looks::name_look(
        state.cosmetics.style(style),
        &person.user,
        true,
        app.theme.dark,
    );
    let styled = look.as_ref().and_then(crate::looks::NameLook::font);
    let mut name = crate::fonts::shown_name(&person.user, styled);
    if state
        .voice
        .room
        .as_deref()
        .is_some_and(|room| app.client.app.discord_guest(room, &person.id))
    {
        name =
            std::borrow::Cow::Owned(format!("{name} {}", backcord_iced_kit::i18n::tr("(Guest)")));
    }
    (name, crate::fonts::style_font(styled, 500))
}

/// Mark User: the colour of a participant's name while they're marked.
pub(crate) fn marked_ink(person: &voice::Participant) -> Option<Color> {
    crate::sidebar::voice::marked_ink(&person.person)
        .or_else(|| crate::sidebar::voice::marked_ink(&person.id))
}

/// Someone's name on their tile: red while marked (Mark User), else with
/// Role Colors Everywhere in their highest coloured role's colour.
fn tile_color(app: &App, person: &voice::Participant) -> Option<Color> {
    if let Some(marked) = marked_ink(person) {
        return Some(marked);
    }
    if !backcord_core::extras::role_colors_everywhere() {
        return None;
    }
    let state = app.client.state();
    let room = state.voice.room.as_deref()?;
    let color = state
        .room(room)?
        .people
        .iter()
        .find(|listed| listed.id == person.id || listed.id == person.person)?
        .color;
    // As Accessibility has role colours: softer, or none.
    crate::access::role(color).map(crate::sidebar::voice::role_ink)
}

/// The marks before someone's name on their tile: muted and deafened as
/// Discord's voice state says, so they tell apart as the voice channel's
/// list does, in light grey or red where a server's moderator chose them,
/// each named in its tooltip; where they're in the call from; their camera
/// turned off here.
pub fn person_marks(
    app: &App,
    person: &voice::Participant,
    video_off: bool,
) -> Vec<(Icon, Color, Option<&'static str>)> {
    let danger = app.theme.danger;
    // One this account just gave shows at once.
    let state = app.client.state();
    let server = |deafen, said| {
        let room = state.voice.room.as_deref().unwrap_or_default();
        state.asked_voice.marked(room, &person.person, deafen, said)
    };
    let mut marks: Vec<_> = super::voice_marks(
        person.muted,
        server(false, person.server_muted),
        person.deafened,
        server(true, person.server_deafened),
    )
    .map(|(icon, server, label)| (icon, if server { danger } else { tile::MARK }, Some(label)))
    .collect();
    if let Some(platform) = platform_mark(&person.id) {
        marks.push((platform, tile::MARK, None));
    }
    if video_off {
        marks.push((Icon::VideoOff, tile::MARK, None));
    }
    if app.layout.prefs.fake_mute_detector.unwrap_or(false) && fake_muted(person) {
        marks.push((
            Icon::TriangleAlert,
            danger,
            Some(backcord_iced_kit::i18n::tr("Speaking while muted")),
        ));
    }
    if crate::call::stage_channel::moderates(app, &person.id) {
        marks.push((
            Icon::Shield,
            tile::MARK,
            Some(backcord_iced_kit::i18n::tr("Stage Moderator")),
        ));
    }
    marks
}

/// The mark of where someone is in the call from, when Discord's presences
/// say and it isn't a computer, as Phoenix's tile shows: a console, a VR
/// headset, or a phone (only while they're on no desktop or web).
pub fn platform_mark(user: &str) -> Option<Icon> {
    use backcord_core::platforms::Platform;
    let clients = backcord_core::platforms::of(backcord_core::application::network_id(user));
    let on = |platform| clients.status(platform).is_some();
    if on(Platform::Embedded) {
        Some(Icon::Gamepad)
    } else if on(Platform::Vr) {
        Some(Icon::VrHeadset)
    } else if on(Platform::Mobile) && !on(Platform::Desktop) && !on(Platform::Web) {
        Some(Icon::Smartphone)
    } else {
        None
    }
}

/// The game someone in the call is playing, as Discord's presences say:
/// this account's own, else theirs in the open channel's member list, the
/// friends list or a DM with them.
pub fn game<'a>(
    app: &'a App,
    person: &voice::Participant,
) -> Option<&'a backcord_core::chat::Activity> {
    use backcord_core::chat::ActivityKind;
    let state = app.client.state();
    let playing = |activities: &'a [backcord_core::chat::Activity]| {
        activities
            .iter()
            .find(|activity| activity.kind == ActivityKind::Playing)
    };
    if person.local {
        return playing(&state.discord_activities);
    }
    let id = person.id.as_str();
    if let Some(Ok(members)) = &state.members
        && let Some(member) = members.iter().find(|member| member.id == id)
    {
        return playing(&member.activities);
    }
    if let Some(friend) = state.friends.iter().find(|friend| friend.id == id) {
        return playing(&friend.activities);
    }
    state.dm_room(id).and_then(|room| playing(&room.activities))
}

/// What someone plays, in its pill beside their name: the game's icon,
/// once it has come, and its name.
fn playing<'a>(app: &'a App, person: &voice::Participant) -> Option<Element<'a, Message>> {
    const ICON: f32 = 18.0;
    let game = game(app, person)?;
    let icon = game
        .large_image
        .as_deref()
        .and_then(|url| app.ctx().sharp_picture(url, ICON as u32, true))
        .map(|picture| {
            crate::widgets::Pic::new(picture, Size::new(ICON, ICON))
                .radius(4.0)
                .into()
        });
    Some(tile::activity(icon, &game.name))
}

/// The theme of someone's Discord profile, when one fetched has said:
/// Phoenix runs their tile down its two colours.
pub fn profile_theme(app: &App, user: &str) -> Option<[u32; 2]> {
    let state = app.client.state();
    state.profile_themes.get(user).copied()
}

/// The plain colour of an avatar tile with no profile theme, as Phoenix's:
/// their profile's own colour when it has one, else their avatar's. A
/// profile theme's two colours run down the tile instead (`profile_theme`).
/// Solid even under Black Glass, whose raised ground (theirs until the
/// avatar's colour is known, or without one) is see-through.
pub fn tile_ground(app: &App, user: &str, avatar: Option<&str>) -> Color {
    let ground = super::lights::ground(app.ctx(), user, avatar);
    if ground.a < 1.0 {
        app.theme_solid.raised
    } else {
        ground
    }
}

/// What a watched stream's tile says until its first picture.
pub fn watch_status(app: &App, user: &str) -> String {
    let Some(watching) = app
        .client
        .state()
        .voice
        .watching
        .iter()
        .find(|watching| watching.user == user)
    else {
        return String::new();
    };
    if watching.frames.is_none() {
        backcord_iced_kit::i18n::t(format!("Connecting to {}'s stream...", watching.name))
    } else {
        backcord_iced_kit::i18n::t(format!("Waiting for {}'s picture...", watching.name))
    }
}

/// Who watches a stream, in the call's order, but its streamer: their
/// faces over its tile.
pub fn stream_viewers<'a>(
    app: &'a App,
    ids: &[String],
    streamer: Option<&str>,
) -> Option<Element<'a, Message>> {
    let voice = &app.client.state().voice;
    let people: Vec<(&str, Option<&str>)> = voice
        .participants
        .iter()
        .filter(|person| Some(person.id.as_str()) != streamer && ids.contains(&person.id))
        .map(|person| (person.user.as_str(), person.avatar.as_deref()))
        .collect();
    let names: Vec<&str> = people.iter().map(|(name, _)| *name).collect();
    let names = backcord_iced_kit::i18n::t(format!("Watching: {}", names.join(", ")));
    viewers(app.ctx(), &people, names)
}

/// The ground of the button that says the stream is blurred.
const BLURRED: Color = hex(0x00F0_B232);

/// While this account shares its screen, the button that sends the
/// stream blurred whole, to hide what's on it, and sharp again, the stream
/// going on: amber with its words while it blurs, so it's never forgotten.
fn blur_button(app: &App, compact: bool, side: f32) -> Option<Element<'_, Message>> {
    let theme = &app.theme;
    let blurred = app.client.state().voice.sharing.as_ref()?.blurred;
    let amber = BLURRED;
    let (icon, words, ink) = if blurred {
        (
            Icon::EyeOff,
            backcord_iced_kit::i18n::tr("Stream blurred"),
            Color::BLACK,
        )
    } else {
        (
            Icon::Eye,
            backcord_iced_kit::i18n::tr("Blur stream"),
            theme.text,
        )
    };
    // Narrow, its glyph alone, as the others'.
    let mut face = row![app.look().glyph(icon, 20, ink)]
        .spacing(8)
        .align_y(Alignment::Center);
    if !compact {
        face = face.push(text(words).size(14).font(crate::fonts::BOLD).color(ink));
    }
    let (ground, lit) = if blurred {
        (amber, faded(amber, 0.85))
    } else {
        (theme.raised, theme.hover)
    };
    let press = button(container(face).center_y(Length::Fill))
        .height(side)
        .padding([0.0, (side - 20.0) / 2.0])
        .on_press(Message::Call(Event::BlurStream(!blurred)))
        .style(controls::lit_style(Some(ground), lit, ROUND / 2.0));
    let press = key_button(
        words,
        theme.text,
        ROUND / 2.0,
        Some(Message::Call(Event::BlurStream(!blurred))),
        press,
    );
    Some(
        iced::widget::tooltip(
            press,
            controls::tip(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Blur the whole stream for those watching, without stopping it",
                ),
            ),
            iced::widget::tooltip::Position::Top,
        )
        .gap(6)
        .into(),
    )
}

/// How long the pointer stays still over the call full screen before its
/// controls go, as in Discord's client.
const CONTROLS_STILL: std::time::Duration = std::time::Duration::from_secs(3);

/// How often the window looks whether they should go, while they show.
pub const REST_BEAT: std::time::Duration = std::time::Duration::from_millis(500);

/// The call is full screen, its tiles alone or its large one: its controls
/// show over it while the pointer moves.
fn full_screen(app: &App) -> bool {
    full_shown(app) || theatre_shown(app)
}

/// The call full screen's controls show: the pointer moved lately, or a
/// popup from one of them is open.
pub fn controls_awake(app: &App) -> bool {
    app.call.stirred.is_some() || app.call.popup.is_some()
}

/// The call is full screen and its controls are away, as the pointer rests:
/// so is the pointer.
pub fn controls_away(app: &App) -> bool {
    full_screen(app) && !controls_awake(app)
}

/// They show and may go, the pointer on none of them and no popup of theirs
/// open: since when they show. The window looks every [`REST_BEAT`], and
/// acts once the pointer, still since then or since its last move, has
/// [`rested`].
pub fn controls_resting(app: &App) -> Option<std::time::Instant> {
    app.call
        .stirred
        .filter(|_| full_screen(app) && !app.call.on_controls && app.call.popup.is_none())
}

/// The pointer, still since `stirred`, has been for [`CONTROLS_STILL`].
pub fn rested(stirred: std::time::Instant) -> bool {
    stirred.elapsed() >= CONTROLS_STILL
}

/// The call just went full screen, or back: its controls show, unfolded,
/// until the pointer has been still a while.
pub fn wake_controls(app: &mut App) {
    app.call.stirred = Some(std::time::Instant::now());
    app.call.folded = false;
    app.call.on_controls = false;
}

/// The pointer moved over the call full screen: its controls show, and
/// stay while it keeps moving, as [`Moves`](super::awake::Moves) notes.
pub fn stir_controls(app: &mut App) {
    if full_screen(app) {
        app.call.stirred = Some(std::time::Instant::now());
    }
}

/// The controls go once the pointer has been still for
/// [`CONTROLS_STILL`], unless it's on them, one of their popups is open or
/// the keys are on one.
pub fn rest_controls(app: &mut App) {
    let still = app
        .call
        .stirred
        .is_some_and(|stirred| rested(app.call.moves.since(stirred)));
    let keyed = crate::widgets::press::held().is_some();
    if still && !keyed && !app.call.on_controls && app.call.popup.is_none() {
        app.call.stirred = None;
    }
}

/// Over the call full screen, as in Discord's client: nothing while the
/// pointer is still; once it moves, the call's controls along the bottom
/// over a shade, `exit` at their right, with a small arrow over them that
/// folds them away, and brings them back pointing up. Laid over the whole
/// stage, it hears the pointer move there.
pub fn full_screen_controls(app: &App, exit: Control) -> Element<'_, Message> {
    let theme = &app.theme;
    let mut layer = column![Space::new().height(Length::Fill)].width(Length::Fill);
    if controls_awake(app) {
        let folded = app.call.folded;
        let (icon, label) = if folded {
            (
                Icon::ChevronUp,
                backcord_iced_kit::i18n::tr("Show controls"),
            )
        } else {
            (
                Icon::ChevronDown,
                backcord_iced_kit::i18n::tr("Hide controls"),
            )
        };
        let arrow =
            button(container(app.look().glyph(icon, 20, Color::WHITE)).center(Length::Fill))
                .width(40)
                .height(FOLD_HEIGHT)
                .padding(0)
                .on_press(Message::Call(Event::Fold(!folded)))
                .style(controls::lit_style(
                    Some(faded(Color::BLACK, 0.45)),
                    faded(Color::BLACK, 0.7),
                    12.0,
                ));
        let arrow = key_button(
            label,
            Color::WHITE,
            12.0,
            Some(Message::Call(Event::Fold(!folded))),
            arrow,
        );
        let arrow = iced::widget::tooltip(
            arrow,
            controls::tip(theme, label),
            iced::widget::tooltip::Position::Top,
        )
        .gap(6);
        let mut foot = column![container(arrow).center_x(Length::Fill)].width(Length::Fill);
        foot = if folded {
            foot.push(Space::new().height(16))
        } else {
            foot.push(controls_bar(app, Some(exit)))
        };
        let shade = iced::Background::Gradient(
            iced::gradient::Linear::new(std::f32::consts::PI)
                .add_stop(0.0, Color::TRANSPARENT)
                .add_stop(1.0, tile::SHADE)
                .into(),
        );
        let foot = container(foot)
            .padding(Padding {
                top: 32.0,
                ..Padding::ZERO
            })
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(shade),
                ..Default::default()
            });
        layer = layer.push(Rise::new(
            mouse_area(foot)
                .on_enter(Message::Call(Event::OnControls(true)))
                .on_exit(Message::Call(Event::OnControls(false))),
        ));
    }
    Stirs::new(
        layer.height(Length::Fill),
        app.call.stirred,
        app.call.moves.clone(),
    )
    .into()
}

/// The frames of the screen this account shares, by their key.
pub const OWN_SCREEN: &str = "share:own";

/// How wide a watched stream's tile is before its quality shows beside
/// LIVE and its viewers.
const QUALITY_ROOM: f32 = 340.0;

/// How wide a watched stream's tile is before freezing it and saving its
/// picture have buttons beside its sound's and its menu's.
const STILL_ROOM: f32 = 260.0;

/// What a frozen stream's tile has in LIVE's place: the click back to live,
/// in words where they fit.
fn back_to_live<'a>(app: &'a App, user: &str, narrow: bool) -> Element<'a, Message> {
    let label = super::freeze_label(app, user);
    let back = Message::Call(Event::Freeze(user.to_owned()));
    if narrow {
        let glass = crate::pictures::neon_look(app);
        return tile::glass_button(glass, Icon::Play, label, back);
    }
    let words = tile::pill(label, GLASS, Color::WHITE);
    let face = button(words)
        .padding(0)
        .on_press(back.clone())
        .style(|_, _| iced::widget::button::Style::default());
    key_button(label, Color::WHITE, 13.0, Some(back), face)
}

/// Who watches a stream, over its top right: an eye and how many, the first
/// three's avatars overlapping and how many more; their names in a tooltip.
pub fn viewers<'a>(
    ctx: crate::ctx::Ctx<'a>,
    people: &[(&'a str, Option<&'a str>)],
    names: String,
) -> Option<Element<'a, Message>> {
    if people.is_empty() {
        return None;
    }
    let mut faces = stack![];
    let shown = people.len().min(3);
    for (index, (name, avatar)) in people.iter().take(shown).enumerate() {
        let ring = container(ctx.avatar(*avatar, name, 22.0, 11.0, 1.0))
            .padding(2)
            .style(|_| rounded(Color::BLACK, 13));
        faces = faces.push(pin(ring).x(index as f32 * 15.0));
    }
    let faces = faces.width(26.0 + (shown as f32 - 1.0) * 15.0).height(26);
    let mut face = row![
        ctx.look.glyph(Icon::Eye, 16, Color::WHITE),
        text(people.len().to_string())
            .size(14)
            .font(crate::fonts::BOLD)
            .color(Color::WHITE),
        Space::new().width(2),
        faces,
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    if people.len() > 3 {
        face = face.push(
            text(format!("+{}", people.len() - 3))
                .size(14)
                .font(crate::fonts::BOLD)
                .color(Color::WHITE),
        );
    }
    let stack = container(face)
        .padding(iced::Padding {
            left: 8.0,
            right: 4.0,
            ..iced::Padding::ZERO
        })
        .height(30)
        .align_y(Alignment::Center)
        .style(|_| rounded(GLASS, 15));
    Some(
        iced::widget::tooltip(
            stack,
            controls::tip(ctx.look.theme, names),
            iced::widget::tooltip::Position::Bottom,
        )
        .gap(6)
        .into(),
    )
}

impl<'a> crate::ctx::Ctx<'a> {
    /// A control that opens a popup above itself: where it is is kept as
    /// it's pressed.
    pub fn spot(self, child: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        Spot::new(child, &self.call.spot).into()
    }
}

/// Sharing a screen can start: Discord's call, connected or getting back
/// to it, so the button stays in its place meanwhile.
pub fn can_share(ctx: crate::ctx::Ctx<'_>) -> bool {
    let state = ctx.state;
    let voice = &state.voice;
    !state.preview
        && voice_ready(voice)
        && voice.room.as_deref().is_some_and(|room| {
            backcord_core::network::Network::of(room) == backcord_core::network::Network::Discord
        })
}

/// A stream not watched, as Discord's: its preview, blurred and darkened,
/// behind Watch Stream; with none, a plain grey tile with Watch Stream in
/// the middle. Beside it, the eye that watches it beside the others. Its
/// tile's ground comes back with it: the grey without a preview.
fn stream_invite<'a>(app: &'a App, user: &str, size: iced::Size) -> (Element<'a, Message>, Color) {
    // Drawn from a picture a few dozen pixels wide, stretched: blurred.
    let preview = app
        .client
        .state()
        .stream_previews
        .get(user)
        .and_then(|url| app.ctx().picture(url, 48, 27, true))
        .map(|picture| Element::from(crate::widgets::Pic::new(picture, size)));
    // A small tile's buttons are smaller, and its words cut with "…" to
    // the room the eye beside it leaves, so both stay whole inside the tile.
    let small = size.width < 260.0;
    let (words, across, high) = if small {
        (12.0, 12.0, 32.0)
    } else {
        (14.0, 16.0, 40.0)
    };
    let room = (size.width - 2.0 * 12.0 - high - 10.0).max(0.0);
    // As wide as its words where they fit, as Discord's; on a small
    // tile, cut to its room.
    let words = backcord_iced_kit::elide::elide(backcord_iced_kit::i18n::tr("Watch Stream"))
        .size(words)
        .font(backcord_iced_kit::fonts::MEDIUM)
        .color(tile::WATCH_INK);
    let words = if small { words } else { words.shrink() };
    let watch = button(container(words).center_y(Length::Fill))
        .padding([0.0, across])
        .height(high)
        .on_press(Message::Call(Event::WatchOnly(user.to_owned())))
        .style(watch_style)
        .by_keys(backcord_iced_kit::i18n::tr("Watch Stream"), app.theme.text);
    let eye = button(
        app.look()
            .glyph(Icon::Eye, if small { 18 } else { 20 }, tile::WATCH_INK)
            .boxed(high),
    )
    .padding(0)
    .width(high)
    .height(high)
    .on_press(Message::Call(Event::Watch(user.to_owned())))
    .style(watch_style)
    .by_keys(
        backcord_iced_kit::i18n::tr("Start watching multiple streams"),
        app.theme.text,
    );
    let eye = iced::widget::tooltip(
        eye,
        controls::tip(
            &app.theme,
            backcord_iced_kit::i18n::tr("Start watching multiple streams"),
        ),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6);
    let buttons = row![container(watch).max_width(room), eye]
        .spacing(10)
        .align_y(Alignment::Center);
    // A short tile keeps them above the name's chip at its foot.
    let above_chip = if size.height < 160.0 { 36.0 } else { 0.0 };
    let middle = container(buttons).center(Length::Fill).padding(Padding {
        bottom: above_chip,
        ..Padding::ZERO
    });
    match preview {
        Some(preview) => {
            let veil = middle.style(|_| iced::widget::container::Style {
                background: Some(
                    Color {
                        a: 0.55,
                        ..Color::BLACK
                    }
                    .into(),
                ),
                ..Default::default()
            });
            (stack![preview, veil].into(), Color::BLACK)
        }
        None => (middle.into(), tile::STREAM_GROUND),
    }
}

/// Watch Stream's button and the eye's beside it, as Discord's: grey in a
/// thin lighter edge, lighter under the pointer.
fn watch_style(
    _: &iced::Theme,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let lit = matches!(
        status,
        iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
    );
    iced::widget::button::Style {
        background: Some(if lit { tile::WATCH_LIT } else { tile::WATCH }.into()),
        border: backcord_iced_kit::style::edge(tile::WATCH_EDGE, 8),
        text_color: tile::WATCH_INK,
        ..Default::default()
    }
}

/// The quality a watched stream's streamer chose, beside LIVE:
/// "720P 30FPS", or "SOURCE 60FPS" at their screen's own size.
fn quality_badge<'a>(app: &'a App, user: &str, narrow: bool) -> Option<Element<'a, Message>> {
    let theme = &app.theme;
    let [red, ..] = crate::theme::faces(theme.danger, theme.danger_hover, theme.on_danger);
    if super::frozen(app, user) {
        return Some(back_to_live(app, user, narrow));
    }
    let live = || tile::pill(backcord_iced_kit::i18n::tr("LIVE"), red, theme.on_danger);
    if narrow {
        return Some(live());
    }
    // Before the quality is known, LIVE alone, as a narrow tile has it.
    let Some((height, fps)) = app
        .client
        .state()
        .voice
        .watching
        .iter()
        .find(|watching| watching.user == user)
        .and_then(|watching| watching.quality)
    else {
        return Some(live());
    };
    let words = if height == 0 {
        backcord_iced_kit::i18n::t(format!("SOURCE {fps}FPS"))
    } else {
        format!("{height}P {fps}FPS")
    };
    let quality = container(
        text(words)
            .size(12)
            .font(crate::fonts::BOLD)
            .color(Color::WHITE),
    )
    .padding([0, 8])
    .height(22)
    .align_y(Alignment::Center)
    .style(|_| iced::widget::container::Style {
        background: Some(GLASS.into()),
        border: iced::Border::default().rounded(11),
        ..Default::default()
    });
    Some(
        row![quality, live()]
            .spacing(4)
            .align_y(Alignment::Center)
            .into(),
    )
}
