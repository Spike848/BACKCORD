//! What plays in the timeline. Voice messages, a mix of Discord's phone
//! and desktop players: a pill with a round button that plays or pauses
//! it, its waveform filled up to where it has played (pressed, it moves
//! there, and follows the pointer while held), its time counting down, and
//! while the pointer is on it (always with animations off) the speed and
//! mute. Sound files sent play on the same player, with its mute always
//! at their card's end; the two share one volume, kept for the next
//! start. And videos: the poster with a play mark, then the video in its
//! cell, its controls along the bottom while the pointer is on it or it's
//! paused, and full screen with keys of its own. The core plays both and
//! says where they are; between two times told, the bars and the waveform
//! run on by the screen's frames ([`Track`]), with no view built.

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Instant};

use backcord_core::{
    application::Action,
    chat::{ChatMessage, VideoCommand, VoiceMessage},
};
use iced::{
    Alignment, Background, Color, Element, Length, Padding, Size, Task,
    advanced::{Shell, renderer},
    gradient,
    widget::{Space, button, container, mouse_area, row, stack, text},
};
use iced_wgpu::swap::Shape;

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::lights,
    fonts::BOLD,
    pictures::Icon,
    style::{faded, rounded},
    video::Video,
    widgets::{At, Hooks, Inner, Scrub, Wrap, parts},
};

/// The pill's height, the button across, its waveform's bars.
const PILL: f32 = 52.0;
const BUTTON: f32 = 36.0;
const BARS: usize = 32;
const BAR: f32 = 3.0;
const BAR_PITCH: f32 = 6.0;
const BAR_TALL: f32 = 24.0;

/// How far ahead of the last time told a track runs, in milliseconds: the
/// core tells a sound's four times a second, and one that stalls waits.
const AHEAD: f64 = 500.0;
/// A time told this far from where the track is, in milliseconds, is a move
/// to there, not the two drifting apart.
const MOVED: f64 = 700.0;
/// How long a track takes to come to the time told: playing, and paused.
const EVENS_OUT: f64 = 250.0;
const SETTLES: f64 = 80.0;
/// The most one frame moves a track on, in milliseconds: held up longer, it
/// goes on from where it is and catches up.
const LONG_FRAME: f64 = 300.0;

/// Where a track is, in milliseconds into what plays, running from one
/// time told to the next.
#[derive(Debug, Default)]
struct Run {
    /// The last time told, since when, and whether it played.
    told: Option<(f64, Instant, bool)>,
    at: f64,
    /// The last frame drawn.
    drawn: Option<Instant>,
}

impl Run {
    /// Goes on to the frame at `now`, the time `told` by then, playing at
    /// `speed`. Whether it moves on after it.
    fn step(&mut self, now: Instant, told: f64, playing: bool, speed: f64) -> bool {
        let ms = |from: Instant| now.saturating_duration_since(from).as_secs_f64() * 1000.0;
        let since = match self.told {
            Some((was, since, played)) if was == told && played == playing => since,
            _ => now,
        };
        // Playing only goes on: told of an earlier time, it was moved there.
        let back = self.told.is_some_and(|(was, ..)| told < was);
        let went = self.told.is_some_and(|(_, _, played)| played);
        self.told = Some((told, since, playing));
        let gone = self.drawn.replace(now).map(ms);
        let speed = speed.max(0.1);
        if !playing {
            let off = told - self.at;
            let gone = gone.filter(|_| (1.0..MOVED).contains(&off.abs()));
            let Some(gone) = gone else {
                self.at = told;
                return false;
            };
            self.at += off * (gone / SETTLES).min(1.0);
            return true;
        }
        let most = told + AHEAD * speed;
        let due = (told + ms(since) * speed).min(most);
        // Played on after a rest, it goes from where it rested.
        let frame = gone.filter(|_| went).unwrap_or(0.0).min(LONG_FRAME);
        let step = frame * speed;
        let off = due - (self.at + step);
        if gone.is_none() || back || off.abs() > MOVED * speed {
            self.at = due;
            return true;
        }
        // The two clocks drift apart a little: it goes a little faster or
        // slower until they agree, never back.
        let even = (off * (frame / EVENS_OUT).min(1.0)).clamp(-step / 2.0, step / 2.0);
        self.at = (self.at + step + even).min(most.max(self.at));
        // Stalled, it waits to be told more.
        self.at < most
    }
}

/// What a [`Track`] looks like.
enum Face {
    /// A bar `TRACK` thick with a knob at the time played.
    Bar { ink: Color, rest: Color },
    /// A voice message's waveform, how tall each bar is from 0 to 1.
    Wave {
        levels: Vec<f32>,
        ink: Color,
        rest: Color,
    },
}

/// How far something has played, drawn from where it is at each of the
/// window's frames, so it runs evenly though it's told seldom and nothing is
/// built or laid out as it goes: a part of the window painted alone
/// ([`parts`]).
struct Track {
    /// How far in it is, in milliseconds, read as it's drawn.
    told: Rc<dyn Fn() -> u64>,
    /// How long it plays, in milliseconds.
    length: Option<u64>,
    playing: bool,
    speed: f32,
    face: Rc<Face>,
}

impl Face {
    /// It in `bounds` with `part` played, as many boxes each time.
    fn shapes(&self, bounds: iced::Rectangle, part: f32) -> Vec<Shape> {
        let middle = bounds.y + bounds.height / 2.0;
        // From `x` in, `width` by `height` about the middle, its ends round;
        // what moves goes between the pixels too.
        let fill = |x: f32, width: f32, height: f32, ink: Color, snap: bool| {
            let quad = renderer::Quad {
                bounds: iced::Rectangle::new(
                    iced::Point::new(bounds.x + x, middle - height / 2.0),
                    Size::new(width, height),
                ),
                border: crate::style::round(width.min(height) / 2.0),
                snap,
                ..Default::default()
            };
            Shape::Quad(quad, ink.into())
        };
        match self {
            Face::Bar { ink, rest } => {
                let knob = knob_at(bounds.width, part);
                vec![
                    fill(0.0, bounds.width, TRACK, *rest, true),
                    fill(0.0, knob + KNOB / 2.0, TRACK, *ink, false),
                    fill(knob, KNOB, KNOB, *ink, false),
                ]
            }
            Face::Wave { levels, ink, rest } => levels
                .iter()
                .enumerate()
                .map(|(index, level)| {
                    let lit = bar_played(index, part);
                    let mix = |from: f32, to: f32| from + (to - from) * lit;
                    let ink = Color {
                        r: mix(rest.r, ink.r),
                        g: mix(rest.g, ink.g),
                        b: mix(rest.b, ink.b),
                        a: mix(rest.a, ink.a),
                    };
                    let x = index as f32 * BAR_PITCH;
                    fill(x, BAR, (level * BAR_TALL).max(BAR), ink, true)
                })
                .collect(),
        }
    }
}

/// The part played `at` milliseconds into what plays for `length`, from 0
/// to 1.
fn part_of(at: f64, length: Option<u64>) -> f32 {
    match length {
        Some(length) if length > 0 => (at / length as f64).clamp(0.0, 1.0) as f32,
        _ => 0.0,
    }
}

/// Where a [`Track`] is, and what has it painted without the rest of the
/// window as it runs.
#[derive(Default)]
struct Going {
    key: parts::Key,
    run: Rc<RefCell<Run>>,
}

impl Track {
    /// It, `width` by `height`.
    fn sized<'a>(self, width: impl Into<Length>, height: f32) -> Element<'a, Message> {
        Wrap::new(Space::new().width(width).height(height), self).into()
    }

    /// The part of it played, from 0 to 1.
    fn part(&self, state: &Run) -> f32 {
        let at = match state.drawn {
            Some(_) => state.at,
            None => (self.told)() as f64,
        };
        part_of(at, self.length)
    }
}

/// Where the knob's left edge is on a bar `width` wide with `part` played:
/// it stays within the bar's ends, and the fill reaches its middle.
fn knob_at(width: f32, part: f32) -> f32 {
    (width - KNOB).max(0.0) * part
}

/// How much of the waveform's bar `index` has played, from 0 to 1.
fn bar_played(index: usize, part: f32) -> f32 {
    (part * BARS as f32 - index as f32).clamp(0.0, 1.0)
}

impl Hooks<Message> for Track {
    type State = Going;

    fn update(
        &mut self,
        state: &mut Going,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        if let iced::Event::Window(iced::window::Event::RedrawRequested(now)) = event {
            let told = (self.told)() as f64;
            let mut run = state.run.borrow_mut();
            // With Reduce motion it goes from time told to time told.
            if backcord_iced_kit::widgets::motion::reduce_motion() {
                (run.at, run.drawn) = (told, Some(*now));
            } else if run.step(*now, told, self.playing, f64::from(self.speed))
                && at.bounds.intersects(&at.viewport)
            {
                let next = crate::video::next_unspared_frame(*now);
                parts::asks(&state.key, shell, *now, next);
            }
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &Going,
        renderer: &mut iced::Renderer,
        at: At,
        _child: &mut dyn FnMut(&mut iced::Renderer),
    ) {
        let part = self.part(&state.run.borrow());
        let bounds = at.bounds;
        parts::draw(&state.key, renderer, self.face.shapes(bounds, part), || {
            let (run, told, face) = (
                Rc::clone(&state.run),
                Rc::clone(&self.told),
                Rc::clone(&self.face),
            );
            let (length, playing, speed) = (self.length, self.playing, f64::from(self.speed));
            Rc::new(move |now| {
                let mut run = run.borrow_mut();
                let goes = run.step(now, told() as f64, playing, speed);
                parts::Painted {
                    shapes: face.shapes(bounds, part_of(run.at, length)),
                    // It rests with the window drawn whole, as it began.
                    due: parts::due(now, crate::video::next_unspared_frame(now)).filter(|_| goes),
                }
            })
        });
    }
}

/// What the timeline's voice messages and videos show of their playing,
/// beyond what the core says of it.
#[derive(Default)]
pub struct Playback {
    /// A voice message's volume is open over its mute, by its item, while
    /// the pointer is on the button or the slider (counted, as they
    /// overlap).
    pub voice_volume: Option<(String, u8)>,
    /// The press that last took the keys for the voice messages' volume:
    /// a drag of its slider asks for them once.
    voice_press: iced::Point,
    /// The voice message paused while its waveform is held.
    pub voice_held: Option<String>,
    /// How far into the message's video playing its last frame is, in
    /// milliseconds.
    pub clip_time: Option<u64>,
    /// A message's video full screen; the size its cell asked for its
    /// frames at; the pointer on its volume's button or slider.
    pub clip_full: bool,
    pub clip_cell: (u32, u32),
    pub clip_volume: u8,
    /// The last move through the video, until its frame shows.
    clip_sought: Option<Sought>,
    /// The video was paused as the window went out of sight: Discord's
    /// notice says so over it until it plays again.
    pub clip_hidden: bool,
    /// A card's YouTube, TikTok or Instagram video playing in its place
    /// (`web_video.rs`).
    pub web: Option<crate::web_video::Playing>,
    /// Picture in Picture's window, while the video plays in it.
    pub pip: Option<crate::pip::Pip>,
}

/// A move through the video playing, in milliseconds: from the frame shown
/// then, to where, and when it was asked.
struct Sought {
    from: u64,
    to: u64,
    at: Instant,
}

impl Playback {
    /// Where the video is, its newest frame being at `shown`: where it was
    /// last moved to while that frame is still on its way, so skips pressed
    /// quickly add up.
    fn clip_at(&self, shown: u64) -> u64 {
        // Played at 2x, it takes longer than this to come back to `from`.
        const WAITS: std::time::Duration = std::time::Duration::from_secs(2);
        const FAR: u64 = 4000;
        match &self.clip_sought {
            Some(Sought { from, to, at })
                if shown.abs_diff(*from) < 250
                    && to.abs_diff(*from) >= FAR
                    && at.elapsed() < WAITS =>
            {
                *to
            }
            _ => shown,
        }
    }
}

/// What a voice message's card asks for.
#[derive(Clone, Debug)]
pub enum Event {
    /// Play it (a message's item, and its attachment: 0 for a voice
    /// message), or pause it while it plays.
    Toggle(String, usize),
    /// Move it this far through, from 0 to 1; pressing on its waveform or
    /// bar pauses it while it plays, until let go.
    Seek(String, usize, f32),
    Released(String, usize),
    Speed,
    Mute(bool),
    /// The pointer came onto a card or left it.
    Point(String, bool),
    /// The pointer came onto what plays a sound file (a message's item, and
    /// its attachment).
    Ready(String, usize),
    /// Play them this loud, from 0 to 1; a wheel's steps on the slider,
    /// up or down below zero; the pointer came onto a card's mute or its slider
    /// over it, or left.
    Volume(f32),
    Turn(f32),
    VolumeHover(String, bool),
}

/// What a video's cell asks for.
#[derive(Clone, Debug)]
pub enum Clip {
    /// Play a message's video (its item and attachment) at this size.
    Play(String, usize, Size),
    /// Pause the video playing, or play it on.
    Toggle,
    /// Move it this far through, from 0 to 1.
    Seek(f32),
    Mute(bool),
    /// Play it this loud, from 0 to 1; the pointer came onto the volume's
    /// button or its slider, or left.
    Volume(f32),
    VolumeHover(bool),
    /// A wheel's steps over the volume's button or slider, up or down
    /// below zero.
    Turn(f32),
    /// Full screen, or back in its cell.
    Full(bool),
    /// The pointer came onto a cell, by `{item}/{index}`, or left it.
    Point(String, bool),
    /// Move it this many milliseconds ahead, or back below zero.
    Skip(i64),
    /// Play it at the next of [`SPEEDS`].
    Speed,
    /// Whether the window is minimized, as asked when it moved or resized.
    Minimized(Option<bool>),
    /// Picture in Picture: into its window, or back.
    Pip(bool),
}

/// The speeds a video's speed button goes through, from its own.
const SPEEDS: [f32; 6] = [1.0, 1.25, 1.5, 2.0, 0.5, 0.75];

/// How far a video's rewind and skip buttons move it, as Discord's do.
const SKIP_BUTTON_MS: i64 = 10_000;

/// A video's controls' bar, its buttons, and its track.
const CLIP_BAR: f32 = 36.0;
const CLIP_BUTTON: f32 = 28.0;
const TRACK: f32 = 4.0;
/// The knob on a video's track, where it's played to.
const KNOB: f32 = 12.0;
/// A note's and the volume slider's ground over a video.
pub const CLIP_SHADE: Color = Color::from_rgba8(0, 0, 0, 0.8);
const TRACK_REST: Color = Color::from_rgba8(255, 255, 255, 0.3);
/// How far the volume's slider rises over its button, and its gap to it.
const VOLUME_RISE: f32 = 112.0;
const VOLUME_GAP: f32 = 4.0;
/// A voice message's volume, a popup over its mute: the slider's box and
/// its gap to the button; a wheel's step turns it 5 %.
const VOICE_SLIDER: f32 = 120.0;
const VOICE_SLOT: f32 = 40.0;
/// The mute's button.
const MUTE: f32 = 28.0;
const VOICE_GAP: f32 = 6.0;
const VOICE_TURN: f32 = 0.05;
/// Page Up and Page Down on a voice message's volume.
const VOICE_PAGE: f32 = 0.2;

/// A video's time: where it is and how long it plays, such as
/// "0:12 / 1:30".
pub fn video_time(at_ms: u64, duration_ms: Option<u64>) -> String {
    let clock = |ms: u64| {
        let seconds = ms / 1000;
        match seconds / 3600 {
            0 => format!("{}:{:02}", seconds / 60, seconds % 60),
            hours => format!("{hours}:{:02}:{:02}", seconds / 60 % 60, seconds % 60),
        }
    };
    match duration_ms {
        Some(duration) => format!("{} / {}", clock(at_ms.min(duration)), clock(duration)),
        None => clock(at_ms),
    }
}

/// A voice message's time as Discord's: whole seconds rounded up, so the
/// last moments read 0:01.
pub fn voice_time(ms: u64) -> String {
    let seconds = ms.div_ceil(1000);
    match seconds / 3600 {
        0 => format!("{}:{:02}", seconds / 60, seconds % 60),
        hours => format!("{hours}:{:02}:{:02}", seconds / 60 % 60, seconds % 60),
    }
}

/// The loudest of each of [`BARS`] stretches of a waveform, from 0 to 1.
pub(crate) fn bars(waveform: &[u8]) -> impl Iterator<Item = f32> + '_ {
    (0..BARS).map(move |bar| {
        let start = bar * waveform.len() / BARS;
        let end = ((bar + 1) * waveform.len() / BARS).max(start + 1);
        let loudest = waveform.get(start..end.min(waveform.len()));
        f32::from(loudest.into_iter().flatten().copied().max().unwrap_or(0)) / 255.0
    })
}

/// What a voice message's card asked for.
pub fn voice_event(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Toggle(item, index) => app.client.dispatch(Action::ToggleVoiceMessage(item, index)),
        Event::Seek(item, index, at) => {
            // Playing, it pauses while held and plays on once let go.
            let playing = app
                .client
                .state()
                .voice_message
                .as_ref()
                .is_some_and(|playback| {
                    playback.item == item && playback.index == index && playback.playing
                });
            // One held as its row went was never let go of: it's not this.
            if playing {
                app.playback.voice_held = Some(item.clone());
                app.client
                    .dispatch(Action::ToggleVoiceMessage(item.clone(), index));
            }
            app.client
                .dispatch(Action::MoveVoiceMessage(item, index, at));
        }
        Event::Released(item, index) => {
            let held = app.playback.voice_held.take();
            if held.is_some_and(|held| held == item) {
                app.client.dispatch(Action::ToggleVoiceMessage(item, index));
            }
        }
        Event::Speed => app.client.dispatch(Action::CycleVoiceMessageSpeed),
        Event::Mute(muted) => {
            app.client.dispatch(Action::MuteVoiceMessages(muted));
            keep_volume(app);
        }
        Event::Volume(volume) => {
            app.client
                .dispatch(Action::VoiceMessageVolume(volume.clamp(0.0, 1.0)));
            keep_volume(app);
            // Its slider pressed takes the keys from the fields, for the
            // arrows to turn it: once a press, not at each step of a drag.
            let pressed = app.pressed.get();
            let focus = if pressed == app.playback.voice_press {
                Task::none()
            } else {
                app.playback.voice_press = pressed;
                iced::widget::operation::focus(crate::app::NOBODY)
            };
            return Task::batch([app.sync(), focus]);
        }
        Event::Turn(steps) => {
            if steps == 0.0 {
                return Task::none();
            }
            turn_voice(app, steps * VOICE_TURN);
        }
        Event::VolumeHover(item, entered) => {
            let count = match &app.playback.voice_volume {
                Some((open, count)) if *open == item => *count,
                _ => 0,
            };
            let count = if entered {
                count.saturating_add(1)
            } else {
                count.saturating_sub(1)
            };
            app.playback.voice_volume = (count > 0).then_some((item, count));
            return Task::none();
        }
        Event::Ready(item, index) => {
            ready(app, &item, index);
            return Task::none();
        }
        Event::Point(item, entered) => {
            if entered {
                ready(app, &item, 0);
            }
            crate::app::point(&mut app.pointed.voice, item, entered);
            return Task::none();
        }
    }
    app.sync()
}

/// Readies the voice message or sound file the pointer reached, as a video
/// is, so a press plays it at once; the one playing is already there.
fn ready(app: &mut App, item: &str, index: usize) {
    let state = app.client.state();
    let playing = state
        .voice_message
        .as_ref()
        .is_some_and(|playback| playback.item == item && playback.index == index);
    if !playing {
        app.client.dispatch(Action::WarmVideo {
            item: item.to_owned(),
            index,
        });
    }
}

/// Turns the voice messages' volume `by`, from where its slider stands.
fn turn_voice(app: &mut App, by: f32) {
    let tuning = app.client.state().voice_tuning;
    let shown = if tuning.muted { 0.0 } else { tuning.volume };
    app.client
        .dispatch(Action::VoiceMessageVolume((shown + by).clamp(0.0, 1.0)));
    keep_volume(app);
}

/// Keeps the voice messages' and sound files' volume, and whether they're
/// muted, in `layout.json` for the next start: only what changed, and
/// written once a drag of the slider stops.
fn keep_volume(app: &mut App) {
    let tuning = app.client.state().voice_tuning;
    if app.layout.audio_volume != Some(tuning.volume) {
        app.layout.audio_volume = Some(tuning.volume);
        crate::layout::store(app.client.root(), "audio_volume", tuning.volume);
    }
    if app.layout.audio_muted != tuning.muted {
        app.layout.audio_muted = tuning.muted;
        crate::layout::store(app.client.root(), "audio_muted", tuning.muted);
    }
}

/// Keeps how loud videos play in `layout.json` for the next start, as
/// [`keep_volume`] does the voice messages': 0 mutes them, keeping their
/// level.
fn keep_clip_volume(app: &mut App, volume: f32) {
    if volume > 0.0 && app.layout.video_volume != Some(volume) {
        app.layout.video_volume = Some(volume);
        crate::layout::store(app.client.root(), "video_volume", volume);
    }
    keep_clip_mute(app, volume <= 0.0);
}

fn keep_clip_mute(app: &mut App, muted: bool) {
    if app.layout.video_muted != muted {
        app.layout.video_muted = muted;
        crate::layout::store(app.client.root(), "video_muted", muted);
    }
}

/// The video went (its room left, its message deleted): full screen goes
/// with it, or it would keep the keys, and the next video open so.
pub fn clip_sync(app: &mut App) -> Task<Message> {
    if app.client.state().video.is_some() || !app.playback.clip_full {
        return Task::none();
    }
    app.playback.clip_full = false;
    app.playback.clip_volume = 0;
    crate::composer::refocus(app)
}

/// A key no field took while a voice message's volume is open: Up and
/// Down turn it 5 %, Page Up and Page Down 20 %, Escape closes it.
pub fn voice_key(
    app: &mut App,
    named: Option<iced::keyboard::key::Named>,
) -> Option<Task<Message>> {
    use iced::keyboard::key::Named;
    app.playback.voice_volume.as_ref()?;
    let by = match named? {
        Named::ArrowUp => VOICE_TURN,
        Named::ArrowDown => -VOICE_TURN,
        Named::PageUp => VOICE_PAGE,
        Named::PageDown => -VOICE_PAGE,
        Named::Escape => {
            app.playback.voice_volume = None;
            return Some(Task::none());
        }
        _ => return None,
    };
    turn_voice(app, by);
    Some(app.sync())
}

/// What a video's cell asked for.
pub fn clip_event(app: &mut App, clip: Clip) -> Task<Message> {
    let video = app.client.state().video.as_ref();
    match clip {
        Clip::Play(item, index, size) => {
            // One plays at a time.
            crate::web_video::close(app);
            // In the window's pixels.
            let scale = app.device_scale();
            let pixels = |side: f32| ((side * scale).round() as u32).max(1);
            app.playback.clip_time = None;
            app.playback.clip_sought = None;
            app.playback.clip_hidden = false;
            // A slider gone with the last video's controls never said the
            // pointer left it.
            app.playback.clip_volume = 0;
            app.playback.clip_cell = (pixels(size.width), pixels(size.height));
            // While Picture in Picture is open the video plays in its
            // window, so the frames come at the window's size.
            let (width, height) = app
                .playback
                .pip
                .as_ref()
                .map_or(app.playback.clip_cell, |pip| {
                    crate::pip::pixels(app, pip.size)
                });
            app.client.dispatch(Action::PlayVideo {
                item,
                index,
                width,
                height,
            });
            // As loud as the last one, before a restart too.
            if let Some(volume) = app.layout.video_volume {
                app.client
                    .dispatch(Action::Video(VideoCommand::Volume(volume)));
            }
            if app.layout.video_muted {
                app.client.dispatch(Action::Video(VideoCommand::Mute(true)));
            }
        }
        Clip::Toggle => {
            // One that can't play has nothing to play on.
            if video.is_some_and(|video| video.error.is_some()) {
                return Task::none();
            }
            app.playback.clip_hidden = false;
            let command = if video.is_some_and(|video| video.playing) {
                VideoCommand::Pause
            } else {
                VideoCommand::Play
            };
            app.client.dispatch(Action::Video(command));
        }
        Clip::Seek(at) => {
            let Some(duration) = video.and_then(|video| video.duration_ms) else {
                return Task::none();
            };
            let at = (f64::from(at.clamp(0.0, 1.0)) * duration as f64) as u64;
            seek(app, at);
        }
        Clip::Mute(muted) => {
            app.client
                .dispatch(Action::Video(VideoCommand::Mute(muted)));
            keep_clip_mute(app, muted);
        }
        Clip::Volume(volume) => {
            let volume = volume.clamp(0.0, 1.0);
            app.client
                .dispatch(Action::Video(VideoCommand::Volume(volume)));
            keep_clip_volume(app, volume);
        }
        Clip::Turn(steps) => {
            let Some(video) = video.filter(|_| steps != 0.0) else {
                return Task::none();
            };
            let shown = if video.muted { 0.0 } else { video.volume };
            let turned = (shown + steps * VOICE_TURN).clamp(0.0, 1.0);
            app.client
                .dispatch(Action::Video(VideoCommand::Volume(turned)));
            keep_clip_volume(app, turned);
        }
        Clip::VolumeHover(entered) => {
            app.playback.clip_volume = if entered {
                app.playback.clip_volume.saturating_add(1)
            } else {
                app.playback.clip_volume.saturating_sub(1)
            };
            return Task::none();
        }
        // Full screen, its pictures come at the viewer's size; back in
        // its cell, at the cell's.
        Clip::Full(full) => {
            unzoom(app);
            app.playback.clip_full = full && video.is_some();
            app.playback.clip_volume = 0;
            let (width, height) = if app.playback.clip_full {
                let size = crate::viewer::fitted(app.window, video.and_then(|video| video.size));
                let scale = app.device_scale();
                ((size.width * scale) as u32, (size.height * scale) as u32)
            } else if let Some(pip) = &app.playback.pip {
                // Back from full screen into Picture in Picture's window.
                crate::pip::pixels(app, pip.size)
            } else {
                app.playback.clip_cell
            };
            app.client
                .dispatch(Action::Video(VideoCommand::Size { width, height }));
            // Full screen keeps the keys from the fields under it.
            return Task::batch([app.sync(), crate::composer::refocus(app)]);
        }
        Clip::Point(key, entered) => {
            // A video the pointer reaches is readied, as a browser's is,
            // so a press plays it at once.
            if entered
                && let Some((item, index)) = key.rsplit_once('/')
                && let Ok(index) = index.parse()
                && !video.is_some_and(|video| video.item == item && video.index == index)
            {
                app.client.dispatch(Action::WarmVideo {
                    item: item.to_owned(),
                    index,
                });
            }
            crate::app::point(&mut app.pointed.clip, key, entered);
            return Task::none();
        }
        Clip::Skip(by) => {
            let Some((duration, ended)) = video
                .and_then(|video| Some((video.duration_ms?, video.ended)))
                .filter(|(duration, _)| *duration > 0)
            else {
                return Task::none();
            };
            let at = if ended {
                duration
            } else {
                app.playback.clip_at(clip_shown(app))
            };
            seek(app, at.saturating_add_signed(by).min(duration));
        }
        Clip::Speed => {
            let speed = video.map_or(1.0, |video| video.speed);
            let at = SPEEDS
                .iter()
                .position(|&known| (known - speed).abs() < 0.01)
                .map_or(0, |at| (at + 1) % SPEEDS.len());
            app.client
                .dispatch(Action::Video(VideoCommand::Speed(SPEEDS[at])));
        }
        Clip::Pip(true) => return crate::pip::open(app),
        Clip::Pip(false) => {
            unzoom(app);
            // Return to BACKCORD: its window comes back, the video playing.
            let back = app.open_window();
            app.shell.minimized = false;
            return Task::batch([back, crate::pip::close(app)]);
        }
        Clip::Minimized(Some(true)) => hide(app),
        Clip::Minimized(_) => return Task::none(),
    }
    app.sync()
}

/// The time of the video's newest frame: the one kept is by the second.
fn clip_shown(app: &App) -> u64 {
    let video = app.client.state().video.as_ref();
    let newest = video.and_then(|video| {
        let source = format!("clip:{}/{}", video.item, video.index);
        app.video.time_of(&source)
    });
    newest.or(app.playback.clip_time).unwrap_or(0)
}

/// Moves the video playing to `to`, in milliseconds.
fn seek(app: &mut App, to: u64) {
    app.playback.clip_sought = Some(Sought {
        from: clip_shown(app),
        to,
        at: Instant::now(),
    });
    app.client.dispatch(Action::Video(VideoCommand::Seek(to)));
}

/// The video playing whole again: the wheel zooms it full screen and in
/// Picture in Picture's window, and its cell, which takes no wheel, would
/// keep it cut.
fn unzoom(app: &App) {
    if let Some(video) = &app.client.state().video {
        let source = format!("clip:{}/{}", video.item, video.index);
        app.video.zoom_to(&source, 1.0, (0.0, 0.0));
    }
}

/// After the window moved or resized: whether it's minimized, which
/// pauses a video playing.
pub fn placed(app: &App) -> Task<Message> {
    let playing = app
        .client
        .state()
        .video
        .as_ref()
        .is_some_and(|video| video.playing);
    match (playing, app.shell.window) {
        (true, Some(window)) => iced::window::is_minimized(window)
            .map(|minimized| Message::Clip(Clip::Minimized(minimized))),
        _ => Task::none(),
    }
}

/// The window went out of sight, minimized or closed to the tray: a video
/// playing pauses, as Discord's does, and says why.
pub fn hide(app: &mut App) {
    let playing = app
        .client
        .state()
        .video
        .as_ref()
        .is_some_and(|video| video.playing);
    // In Picture in Picture's window, it plays on.
    if playing && app.playback.pip.is_none() {
        app.playback.clip_hidden = true;
        app.client.dispatch(Action::Video(VideoCommand::Pause));
    }
}

/// App Lock shut: what plays pauses, in Picture in Picture too, as nothing
/// under the lock can stop it.
pub fn rest(app: &mut App) {
    let state = app.client.state();
    let video = state.video.as_ref().is_some_and(|video| video.playing);
    let sound = state
        .voice_message
        .as_ref()
        .filter(|sound| sound.playing)
        .map(|sound| (sound.item.clone(), sound.index));
    if video {
        app.playback.clip_hidden = true;
        app.client.dispatch(Action::Video(VideoCommand::Pause));
    }
    if let Some((item, index)) = sound {
        // One not sent yet, which is no message's, stops.
        app.client
            .dispatch(if item.starts_with(backcord_core::chat::RECORDED) {
                Action::StopRecording
            } else {
                Action::ToggleVoiceMessage(item, index)
            });
    }
}

/// A key for the message's video playing, as Discord's player takes them:
/// full screen (`full`), or in its cell while the pointer is on it. Space
/// or K plays or pauses it, Left and Right move it five seconds, Up and
/// Down turn it 5 %, M mutes or unmutes it, F shows it full screen or
/// brings it back, as Escape does full screen. None for a key it leaves.
pub fn clip_key(app: &mut App, key: &iced::keyboard::Key, full: bool) -> Option<Task<Message>> {
    use iced::keyboard::{Key, key::Named};
    let video = app.client.state().video.as_ref();
    if !full {
        let video = video.filter(|video| video.error.is_none())?;
        let cell = format!("{}/{}", video.item, video.index);
        if app.pointed.clip.as_deref() != Some(cell.as_str()) {
            return None;
        }
    }
    let muted = video.is_some_and(|video| video.muted);
    let letter = |letter: &str| matches!(key.as_ref(), Key::Character(typed) if typed.eq_ignore_ascii_case(letter));
    let clip = match key.as_ref() {
        Key::Named(Named::Escape) if full => Clip::Full(false),
        Key::Named(Named::Space) => Clip::Toggle,
        Key::Named(Named::ArrowLeft) => Clip::Skip(-SKIP_MS),
        Key::Named(Named::ArrowRight) => Clip::Skip(SKIP_MS),
        Key::Named(Named::ArrowUp) => Clip::Turn(1.0),
        Key::Named(Named::ArrowDown) => Clip::Turn(-1.0),
        _ if letter("k") => Clip::Toggle,
        _ if letter("m") => Clip::Mute(!muted),
        _ if letter("f") => Clip::Full(!full),
        _ => return None,
    };
    Some(clip_event(app, clip))
}

/// How far Left and Right move a video full screen.
const SKIP_MS: i64 = 5000;

/// How far a touchpad moves for one of a wheel's steps.
const STEP_PIXELS: f32 = 60.0;

/// A wheel's steps up, or down below zero: a touchpad's pixels as the
/// part of a step they are, and none for a turn sideways.
fn turned(delta: iced::mouse::ScrollDelta) -> f32 {
    match delta {
        iced::mouse::ScrollDelta::Lines { y, .. } => y,
        iced::mouse::ScrollDelta::Pixels { y, .. } => y / STEP_PIXELS,
    }
}

/// A voice message's card's height, with the room above it.
pub const VOICE_CARD: f32 = PILL + 4.0;

/// A voice message's card.
pub fn voice_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &'a ChatMessage,
    voice: &'a VoiceMessage,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let state = ctx.state;
    let item = &message.item;
    let playback = state
        .voice_message
        .as_ref()
        .filter(|playback| playback.item == *item && playback.index == 0);
    let playing = playback.is_some_and(|playback| playback.playing);
    let enabled = !state.preview && message.delivery == backcord_core::chat::Delivery::default();
    let told = playback.map_or(0, |playback| playback.position_ms);
    let play = play_button(
        ctx,
        playing,
        enabled,
        BUTTON,
        17,
        Message::Voice(Event::Toggle(item.clone(), 0)),
    );
    let wave = Track {
        told: Rc::new(move || told),
        length: Some(voice.duration_ms),
        playing: playback.is_some_and(|playback| playback.playing && !playback.loading),
        speed: state.voice_tuning.speed,
        face: Rc::new(Face::Wave {
            levels: bars(&voice.waveform).collect(),
            ink: theme.text,
            rest: theme.muted,
        }),
    }
    .sized(BARS as f32 * BAR_PITCH - (BAR_PITCH - BAR), PILL);
    // Audio Scope: the oscilloscope over the bars while it plays.
    let wave = crate::audio_scope::over(ctx, wave, playing, theme.accent);
    let wave: Element<'a, Message> = if enabled {
        let (seek, released) = (item.clone(), item.clone());
        Scrub::new(wave, move |at| {
            Message::Voice(Event::Seek(seek.clone(), 0, at))
        })
        .released(Message::Voice(Event::Released(released, 0)))
        .into()
    } else {
        wave
    };
    let error = playback.and_then(|playback| playback.error.as_deref());
    let started = playback.is_some_and(|playback| playback.playing || playback.position_ms > 0);
    let (time, ink) = match (error, playback) {
        (Some(error), _) => (backcord_iced_kit::i18n::t(error), theme.danger_text),
        (None, Some(playback)) if started => (
            voice_time(voice.duration_ms.saturating_sub(playback.position_ms)),
            theme.muted,
        ),
        _ => (voice_time(voice.duration_ms), theme.muted),
    };
    // As wide as its widest time, so the card keeps its width as the
    // time counts down.
    let widest = voice_time(voice.duration_ms).len() as f32 * 8.6;
    let mut card = row![
        play,
        wave,
        container(text(time).size(14).color(ink))
            .width(if error.is_some() {
                Length::Shrink
            } else {
                Length::Fixed(widest)
            })
            .height(PILL)
            .align_y(Alignment::Center),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    // Speed and mute, while the pointer is on it or its volume; always
    // with animations off, as nothing would slide them out.
    let volume_open = ctx
        .playback
        .voice_volume
        .as_ref()
        .is_some_and(|(open, count)| open == item && *count > 0);
    if ctx.pointed.voice.as_ref() == Some(item)
        || volume_open
        || ctx.layout.prefs.animate == crate::layout::Animate::Never
    {
        let tuning = state.voice_tuning;
        let (rest, lit, text_ink) = (theme.raised, theme.hover, theme.text);
        let speed = crate::widgets::press::key_button(
            format!(
                "{}: {}x",
                backcord_iced_kit::i18n::tr("Playback speed"),
                tuning.speed
            ),
            theme.text,
            11.0,
            Some(Message::Voice(Event::Speed)),
            button(
                container(text(format!("{}x", tuning.speed)).size(12).font(BOLD))
                    .padding([0, 6])
                    .height(22)
                    .align_y(Alignment::Center),
            )
            .padding(0)
            .on_press(Message::Voice(Event::Speed))
            .style(move |_, status| button::Style {
                background: Some(if lights(status) { lit } else { rest }.into()),
                text_color: text_ink,
                border: crate::style::round(11),
                ..button::Style::default()
            }),
        );
        let mute = mute_button(ctx, item.clone());
        // Voice Download: the recording saved as a file.
        let save = ctx.layout.prefs.voice_download.unwrap_or(true).then(|| {
            ctx.look
                .icon_button(
                    Icon::Download,
                    backcord_iced_kit::i18n::tr("Save"),
                    Message::Image(crate::image_viewer::Event::Save(item.clone(), 0)),
                )
                .size(22.0, 14)
        });
        card = card.push(
            row![speed, mute]
                .push(save)
                .spacing(4)
                .align_y(Alignment::Center),
        );
    }
    let ground = theme.sidebar;
    let pill = container(card)
        .padding(Padding {
            left: 8.0,
            right: 16.0,
            ..Padding::ZERO
        })
        .height(PILL)
        .style(move |_| rounded(ground, PILL / 2.0));
    container(
        mouse_area(pill)
            .on_enter(Message::Voice(Event::Point(item.clone(), true)))
            .on_exit(Message::Voice(Event::Point(item.clone(), false))),
    )
    .padding(Padding::ZERO.top(4))
    .into()
}

/// The button across on a sound file's card.
const SOUND_BUTTON: f32 = 34.0;

/// What plays a sound file sent, in its card's place of the icon and the
/// size: a round button that plays or pauses it, and under its name a bar
/// filled up to where it has played (pressed, it moves there, and follows
/// the pointer while held), with its time and length; and at the card's
/// end, the mute with the volume over it, shared with the voice messages.
/// Before it plays it shows the file's size, as other files' cards do.
pub fn sound_player<'a>(
    ctx: crate::ctx::Ctx<'a>,
    item: &str,
    index: usize,
    size: Option<String>,
) -> (
    Element<'a, Message>,
    Element<'a, Message>,
    Element<'a, Message>,
) {
    let theme = ctx.look.theme;
    let state = ctx.state;
    let playback = state
        .voice_message
        .as_ref()
        .filter(|playback| playback.item == item && playback.index == index);
    let playing = playback.is_some_and(|playback| playback.playing);
    let enabled = !state.preview;
    let play = play_button(
        ctx,
        playing,
        enabled,
        SOUND_BUTTON,
        15,
        Message::Voice(Event::Toggle(item.to_owned(), index)),
    );
    // Reached by the pointer, the file is readied.
    let ready = Message::Voice(Event::Ready(item.to_owned(), index));
    let play = mouse_area(play).on_enter(ready.clone()).into();
    let duration = playback.and_then(|playback| playback.duration_ms);
    let told = playback.map_or(0, |playback| playback.position_ms);
    // The bar: the part played in the text's colour, the rest muted, and a
    // knob at the time played, as the video's has: the fill reaches its
    // middle, and it stays within the bar's ends.
    let track = Track {
        told: Rc::new(move || told),
        length: duration,
        playing: playback.is_some_and(|playback| playback.playing && !playback.loading),
        speed: state.voice_tuning.speed,
        face: Rc::new(Face::Bar {
            ink: theme.text,
            rest: theme.line,
        }),
    }
    .sized(Length::Fill, 16.0);
    // Audio Scope: the oscilloscope over the bar while it plays.
    let track = crate::audio_scope::over(ctx, track, playing, theme.accent);
    let track: Element<'a, Message> = if enabled {
        let (seek, released) = (item.to_owned(), item.to_owned());
        let scrub = Scrub::new(track, move |at| {
            Message::Voice(Event::Seek(seek.clone(), index, at))
        })
        .released(Message::Voice(Event::Released(released, index)));
        mouse_area(scrub).on_enter(ready).into()
    } else {
        track
    };
    let error = playback.and_then(|playback| playback.error.as_deref());
    let (time, ink) = match (error, playback) {
        (Some(error), _) => (backcord_iced_kit::i18n::t(error), theme.danger_text),
        (None, Some(playback)) => (
            match duration {
                Some(duration) => format!(
                    "{} / {}",
                    voice_time(playback.position_ms),
                    voice_time(duration)
                ),
                None => voice_time(playback.position_ms),
            },
            theme.muted,
        ),
        (None, None) => (size.unwrap_or_default(), theme.muted),
    };
    let bar = row![
        track,
        text(time)
            .size(12)
            .color(ink)
            .wrapping(text::Wrapping::None)
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into();
    let mute = mute_button(ctx, format!("{item}/{index}"));
    (play, bar, mute)
}
/// A voice message's or a sound's round play/pause button, `side` across
/// with its glyph `glyph` px: the accent shading towards the bottom right,
/// faded while it can't be pressed.
fn play_button<'a>(
    ctx: crate::ctx::Ctx<'a>,
    playing: bool,
    enabled: bool,
    side: f32,
    glyph: u32,
    toggle: Message,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let accent = theme.accent;
    let light = crate::theme::mix(Color::WHITE, accent, 0.2);
    let face = container(ctx.look.glyph(
        if playing { Icon::Pause } else { Icon::Play },
        glyph,
        Color::WHITE,
    ))
    .center(side);
    crate::widgets::press::key_button(
        backcord_iced_kit::i18n::tr(if playing { "Pause" } else { "Play" }),
        theme.text,
        side / 2.0,
        enabled.then(|| toggle.clone()),
        button(face)
            .padding(0)
            .width(side)
            .height(side)
            .on_press_maybe(enabled.then_some(toggle))
            .style(move |_, status| {
                let opacity = match (enabled, lights(status)) {
                    (false, _) => 0.5,
                    (true, true) => 0.9,
                    (true, false) => 1.0,
                };
                button::Style {
                    background: Some(Background::Gradient(
                        gradient::Linear::new(std::f32::consts::FRAC_PI_4 * 3.0)
                            .add_stop(0.0, faded(light, opacity))
                            .add_stop(1.0, faded(accent, opacity))
                            .into(),
                    )),
                    border: crate::style::round(side / 2.0),
                    text_color: Color::WHITE,
                    ..button::Style::default()
                }
            }),
    )
}

/// The speaker for how loud something plays: struck through when muted,
/// one wave below half way, two from there, as Discord's players show it.
pub fn speaker(muted: bool, volume: f32) -> Icon {
    if muted || volume <= 0.0 {
        Icon::VolumeOff
    } else if volume < 0.5 {
        Icon::VolumeLow
    } else {
        Icon::Volume
    }
}

/// Whether the volume over a player of the message `item` is open: its
/// voice message's, keyed by the item, or a sound file's, by
/// `{item}/{index}`. Its hover bar waits meanwhile, as it would cover the
/// slider.
pub fn volume_open_in(ctx: crate::ctx::Ctx<'_>, item: &str) -> bool {
    ctx.playback
        .voice_volume
        .as_ref()
        .is_some_and(|(open, count)| *count > 0 && player_in(open, item))
}

/// Whether the player `key` names (as `voice_volume` does) is in the message
/// `item`.
fn player_in(key: &str, item: &str) -> bool {
    key.strip_prefix(item)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Closes the volume of a player whose row isn't built any more: gone from
/// under the pointer, it never said the pointer left it, and the volume would
/// keep the arrow keys.
pub fn volume_sync(app: &mut App) {
    let Some((open, _)) = &app.playback.voice_volume else {
        return;
    };
    let (first, last) = app.timeline.in_view(crate::sync::MARGIN);
    let beside = crate::thread::aside_rows_in_view(app).map(|index| crate::timeline::ASIDE + index);
    let lanes = crate::timeline::lanes(app);
    let built = (first..last).chain(beside).any(|row| {
        lanes
            .row_message(row)
            .is_some_and(|message| player_in(open, &message.item))
    });
    if !built {
        app.playback.voice_volume = None;
    }
}

/// The mute of the voice messages and sound files, which share one
/// volume: a click mutes or unmutes them, and the pointer on it opens the
/// volume over it, upright as Discord's desktop player has it, centred on
/// the button. `key` names the player whose volume is open.
fn mute_button<'a>(ctx: crate::ctx::Ctx<'a>, key: String) -> Element<'a, Message> {
    let tuning = ctx.state.voice_tuning;
    let open = ctx
        .playback
        .voice_volume
        .as_ref()
        .is_some_and(|(open, count)| *open == key && *count > 0);
    // Its tip would cover the slider over it while that's open.
    let mute = ctx.look.icon_button(
        speaker(tuning.muted, tuning.volume),
        if tuning.muted {
            backcord_iced_kit::i18n::tr("Unmute")
        } else {
            backcord_iced_kit::i18n::tr("Mute")
        },
        Message::Voice(Event::Mute(!tuning.muted)),
    );
    let mute = mute.tipped(!open);
    let slot = container(mute).center_x(MUTE);
    let slot: Element<'a, Message> = if open {
        container(iced::widget::stack![
            slot,
            crate::widgets::Corner::new(
                voice_volume_slider(ctx, &key, tuning),
                (MUTE - VOICE_SLOT) / 2.0,
                -(VOICE_SLIDER + VOICE_GAP)
            )
            .free(),
        ])
        .width(MUTE)
        .into()
    } else {
        slot.into()
    };
    mouse_area(slot)
        .on_enter(Message::Voice(Event::VolumeHover(key.clone(), true)))
        .on_exit(Message::Voice(Event::VolumeHover(key, false)))
        .into()
}

/// A voice message's volume, a popup over its mute: an upright slider
/// on the raised ground with its edge and shadow; the wheel on it turns
/// it 5 % a step.
fn voice_volume_slider<'a>(
    ctx: crate::ctx::Ctx<'a>,
    item: &str,
    tuning: backcord_core::chat::VoiceTuning,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let shown = if tuning.muted { 0.0 } else { tuning.volume };
    let (fill, rest, knob) = (theme.accent, theme.line, theme.text);
    let slider = iced::widget::vertical_slider(0.0..=1.0, shown, |volume| {
        Message::Voice(Event::Volume(volume))
    })
    .step(0.01)
    .width(VOICE_SLOT)
    .style(move |_, _| iced::widget::slider::Style {
        rail: iced::widget::slider::Rail {
            backgrounds: (fill.into(), rest.into()),
            width: TRACK,
            border: crate::style::round(TRACK / 2.0),
        },
        handle: iced::widget::slider::Handle {
            shape: iced::widget::slider::HandleShape::Circle { radius: 6.0 },
            background: knob.into(),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
    });
    let (ground, edge) = (theme.raised, theme.edge);
    let boxed = container(slider)
        .padding([6, 0])
        .width(VOICE_SLOT)
        .height(VOICE_SLIDER)
        .style(move |_| crate::style::panel(ground, edge, 8.0));
    // Down to the button, so the pointer stays on it on the way.
    let reach = container(boxed).padding(Padding::ZERO.bottom(VOICE_GAP));
    mouse_area(reach)
        .on_enter(Message::Voice(Event::VolumeHover(item.to_owned(), true)))
        .on_exit(Message::Voice(Event::VolumeHover(item.to_owned(), false)))
        .on_scroll(|delta| Message::Voice(Event::Turn(turned(delta))))
        .into()
}

/// A message's video in its gallery cell: `poster` with a play mark
/// until it plays, then its frames with the controls.
pub fn clip_cell<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &'a ChatMessage,
    index: usize,
    size: Size,
    poster: Element<'a, Message>,
) -> Element<'a, Message> {
    let state = ctx.state;
    let key = format!("{}/{index}", message.item);
    let playing = state
        .video
        .as_ref()
        .filter(|video| video.item == message.item && video.index == index);
    let failed = playing.and_then(|video| video.error.as_deref());
    let pointed = ctx.pointed.clip.as_deref() == Some(key.as_str());
    let source = format!("clip:{key}");
    let mut layers = stack![poster].width(size.width).height(size.height);
    // One with no poster plays on black, as Discord's does.
    if message
        .attachments
        .get(index)
        .is_some_and(|attachment| attachment.preview.is_none() && attachment.preview_failed)
    {
        layers = layers.push(
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(|_| rounded(Color::BLACK, 4)),
        );
    }
    if failed.is_none() && playing.is_some() && ctx.video.has(&source) {
        let mut video = Video::new(ctx.video, source, Color::BLACK).scale(ctx.scale);
        // Cut round as the poster under it is (its corners as Appearance's
        // roundness says), on the chat's ground; over a custom background
        // the chat has none to cut on, so it stays square.
        let chat = ctx.look.theme.chat;
        if chat.a >= 1.0 {
            video = video.corners(
                backcord_iced_kit::renderer::corner(12.0, 24.0).round() as u32,
                crate::theme::rgb(chat),
            );
        }
        layers = layers.push(video);
        // The wheel over it scrolls the messages, and a press plays or
        // pauses it: in its cell it isn't zoomed or dragged, so what's over
        // it keeps the pointer from it.
        layers = layers.push(
            mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
                .interaction(iced::mouse::Interaction::Pointer),
        );
    }
    let ended = playing.is_some_and(|video| video.ended);
    if playing.is_none() || (ended && !pointed) {
        layers = layers
            .push(container(crate::message::attachments::play_badge(ctx)).center(Length::Fill));
    }
    if let Some(video) = playing {
        if let Some(why) = failed {
            let mut boxed = iced::widget::column![problem(why)]
                .spacing(8)
                .align_x(Alignment::Center);
            if let Some(fallbacks) = fallbacks(ctx, message, index, why) {
                boxed = boxed.push(fallbacks);
            }
            layers = layers.push(container(boxed).padding(8).center(Length::Fill));
        } else if video.loading {
            layers = layers.push(
                container(
                    container(
                        text(backcord_iced_kit::i18n::tr("Loading..."))
                            .size(14)
                            .color(Color::WHITE),
                    )
                    .padding([0, 10])
                    .height(28)
                    .align_y(Alignment::Center)
                    .style(|_| rounded(crate::style::SMOKE, 14)),
                )
                .center(Length::Fill),
            );
        } else if (pointed || !video.playing || ctx.playback.clip_volume > 0)
            && !ctx.playback.clip_full
        {
            // The volume's slider may rise past a short cell's top: the
            // pointer on it keeps the controls up.
            layers = layers.push(
                container(clip_controls(ctx, video, size.width, false))
                    .height(Length::Fill)
                    .align_y(Alignment::End),
            );
        }
        if ctx.playback.clip_hidden && !video.playing && failed.is_none() {
            layers = layers.push(
                container(
                    container(
                        text(backcord_iced_kit::i18n::tr(
                            "Video paused because the window is not visible",
                        ))
                        .size(12)
                        .color(Color::WHITE)
                        .wrapping(text::Wrapping::WordOrGlyph),
                    )
                    .padding([4, 10])
                    .style(|_| rounded(CLIP_SHADE, 6)),
                )
                .padding(8)
                .width(Length::Fill)
                .align_x(Alignment::Center),
            );
        }
    }
    // A click plays it, pauses it, or plays it on; the controls take
    // their own.
    let press = match playing {
        Some(_) if failed.is_none() => Message::Clip(Clip::Toggle),
        _ => Message::Clip(Clip::Play(message.item.clone(), index, size)),
    };
    mouse_area(layers)
        .on_press(press)
        .on_enter(Message::Clip(Clip::Point(key.clone(), true)))
        .on_exit(Message::Clip(Clip::Point(key, false)))
        .interaction(iced::mouse::Interaction::Pointer)
        .by_keys(backcord_iced_kit::i18n::tr("Video"), ctx.look.theme.text)
}

/// Under why a video can't play, Discord's way out: Download it, or open
/// it in the browser. None for one that's gone.
fn fallbacks<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &'a ChatMessage,
    index: usize,
    why: &str,
) -> Option<Element<'a, Message>> {
    let url = message.attachments.get(index)?.url.as_deref()?;
    if ctx.state.preview || why == GONE {
        return None;
    }
    let theme = ctx.look.theme;
    let button = |label, press| {
        crate::controls::action(theme, label, crate::controls::Kind::Plain, Some(press)).small()
    };
    Some(
        iced::widget::row![
            button(
                backcord_iced_kit::i18n::tr("Download"),
                Message::Image(crate::image_viewer::Event::Save(
                    message.item.clone(),
                    index
                )),
            ),
            button(
                backcord_iced_kit::i18n::tr("Open in Browser"),
                Message::Link(url.to_owned(), iced::Point::ORIGIN),
            ),
        ]
        .spacing(8)
        // A small video's tile has room for one on a line.
        .wrap()
        .vertical_spacing(8)
        .into(),
    )
}

/// The core's word for a video whose message or file is gone.
const GONE: &str = "This video is no longer available.";

/// Whether anything may show how far the playing video has got: its bar,
/// under the pointer, paused or full screen, or a quest's count. While
/// nothing does, its frames ask for no view (`Shared::show_bar`).
pub fn bar_shown(app: &App) -> bool {
    app.playback.clip_full
        || app.playback.clip_volume > 0
        || app.pointed.clip.is_some()
        || app
            .client
            .state()
            .video
            .as_ref()
            .is_none_or(|video| !video.playing || video.room == backcord_core::quests::VIDEO_ROOM)
}

/// A video's speed button's width.
const SPEED_BUTTON: f32 = 40.0;

/// A video's speed, as "1.5x", on a button that goes to the next of
/// [`SPEEDS`], with Discord's tip.
fn speed_button<'a>(ctx: crate::ctx::Ctx<'a>, speed: f32) -> Element<'a, Message> {
    let face = crate::widgets::press::key_button(
        format!(
            "{}: {speed}x",
            backcord_iced_kit::i18n::tr("Playback speed")
        ),
        ctx.look.theme.text,
        6.0,
        Some(Message::Clip(Clip::Speed)),
        button(
            container(text(format!("{speed}x")).size(12).font(BOLD))
                .center_x(SPEED_BUTTON)
                .center_y(CLIP_BUTTON),
        )
        .padding(0)
        .on_press(Message::Clip(Clip::Speed))
        .style(|_, status| button::Style {
            background: lights(status).then(|| faded(Color::WHITE, 0.15).into()),
            text_color: Color::WHITE,
            border: crate::style::round(6),
            ..button::Style::default()
        }),
    );
    iced::widget::tooltip(
        face,
        backcord_iced_kit::controls::tip(
            ctx.look.theme,
            backcord_iced_kit::i18n::tr("Playback speed"),
        ),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// Why a video can't play, as Discord's player says it: its title, and
/// under it why, when that's known, on a dark box.
pub fn problem<'a>(why: &str) -> Element<'a, Message> {
    let mut lines = why.lines();
    let mut words = iced::widget::column![
        text(backcord_iced_kit::i18n::t(lines.next().unwrap_or_default()))
            .size(14)
            .font(BOLD)
            .color(Color::WHITE)
            .align_x(Alignment::Center)
            .wrapping(text::Wrapping::WordOrGlyph)
    ]
    .spacing(4)
    .align_x(Alignment::Center);
    for line in lines {
        words = words.push(
            text(backcord_iced_kit::i18n::t(line))
                .size(12)
                .color(Color::WHITE)
                .align_x(Alignment::Center)
                .wrapping(text::Wrapping::WordOrGlyph),
        );
    }
    container(words)
        .padding([8, 12])
        .max_width(360)
        .style(|_| rounded(CLIP_SHADE, 8))
        .into()
}

/// The bar along a playing video's foot: play or pause, its time, the
/// track to move through it, mute with a slider over it for how loud,
/// and full screen. A narrow video leaves out the time, then mute. Full
/// screen, it's under the video, on no shade.
pub fn clip_controls<'a>(
    ctx: crate::ctx::Ctx<'a>,
    video: &'a backcord_core::chat::Video,
    width: f32,
    full: bool,
) -> Element<'a, Message> {
    let at = ctx.playback.clip_time.unwrap_or(0);
    let at = match video.duration_ms {
        Some(duration) if video.ended => duration,
        _ => at,
    };
    let time = video_time(at, video.duration_ms);
    // Play, full screen, the padding and the spacing; the track keeps
    // 32 px.
    // What else fits goes in this order: mute, the time, rewind and skip,
    // the speed.
    let mut room = width - (4.0 + CLIP_BUTTON + 6.0 + 32.0 + 6.0 + CLIP_BUTTON + 6.0);
    let mut fits = |needs: f32| {
        let fits = room >= needs;
        if fits {
            room -= needs;
        }
        fits
    };
    let show_mute = video.sound && fits(34.0);
    let show_time = fits(time.len() as f32 * 7.0 + 6.0);
    let show_skip = fits(2.0 * (CLIP_BUTTON + 6.0));
    let show_speed = fits(SPEED_BUTTON + 6.0);
    let button = |icon, label, message| {
        ctx.look.face_button(
            ctx.look.glyph(icon, 16, Color::WHITE),
            CLIP_BUTTON,
            label,
            message,
        )
    };
    let mut bar = row![if video.playing {
        button(
            Icon::Pause,
            backcord_iced_kit::i18n::tr("Pause"),
            Message::Clip(Clip::Toggle),
        )
    } else {
        button(
            Icon::Play,
            backcord_iced_kit::i18n::tr("Play"),
            Message::Clip(Clip::Toggle),
        )
    }]
    .spacing(6)
    .padding(Padding {
        left: 4.0,
        right: 6.0,
        ..Padding::ZERO
    })
    .height(CLIP_BAR)
    .align_y(Alignment::Center);
    if show_skip {
        bar = bar
            .push(button(
                Icon::Rewind,
                backcord_iced_kit::i18n::tr("Rewind 10 seconds"),
                Message::Clip(Clip::Skip(-SKIP_BUTTON_MS)),
            ))
            .push(button(
                Icon::SkipAhead,
                backcord_iced_kit::i18n::tr("Skip ahead 10 seconds"),
                Message::Clip(Clip::Skip(SKIP_BUTTON_MS)),
            ));
    }
    if show_time {
        bar = bar.push(text(time).size(12).color(Color::WHITE));
    }
    // The knob rides the track as Discord's does, at the time played: the
    // fill reaches its middle, and it stays within the track's ends. It
    // reads the newest frame's time as it's drawn; the words beside it are
    // built again each second.
    let shared = Arc::clone(ctx.video);
    let source = format!("clip:{}/{}", video.item, video.index);
    let track = Track {
        told: match video.duration_ms {
            Some(duration) if video.ended => Rc::new(move || duration),
            _ => Rc::new(move || shared.time_of(&source).unwrap_or(at)),
        },
        length: video.duration_ms,
        playing: video.playing && !video.ended && !video.loading,
        speed: video.speed,
        face: Rc::new(Face::Bar {
            ink: Color::WHITE,
            rest: TRACK_REST,
        }),
    };
    bar = bar.push(Scrub::new(track.sized(Length::Fill, CLIP_BAR), |at| {
        Message::Clip(Clip::Seek(at))
    }));
    if show_speed {
        bar = bar.push(speed_button(ctx, video.speed));
    }
    if show_mute {
        // Its tip would cover the slider over it while that's open.
        let open = ctx.playback.clip_volume > 0;
        let mute = if video.muted {
            button(
                Icon::VolumeOff,
                backcord_iced_kit::i18n::tr("Unmute"),
                Message::Clip(Clip::Mute(false)),
            )
        } else {
            button(
                speaker(false, video.volume),
                backcord_iced_kit::i18n::tr("Mute"),
                Message::Clip(Clip::Mute(true)),
            )
        };
        let mute = mute.tipped(!open);
        let mute: Element<'a, Message> = if open {
            iced::widget::stack![
                mute,
                crate::widgets::Corner::new(volume_slider(video), 0.0, -VOLUME_RISE),
            ]
            .into()
        } else {
            mute.into()
        };
        bar = bar.push(
            mouse_area(container(mute).width(CLIP_BUTTON))
                .on_enter(Message::Clip(Clip::VolumeHover(true)))
                .on_exit(Message::Clip(Clip::VolumeHover(false)))
                .on_scroll(|delta| Message::Clip(Clip::Turn(turned(delta)))),
        );
    }
    let (icon, label) = if full {
        (
            Icon::Minimize,
            backcord_iced_kit::i18n::tr("Exit full screen"),
        )
    } else {
        (Icon::Maximize, backcord_iced_kit::i18n::tr("Full screen"))
    };
    if !full && backcord_core::extras::picture_in_picture() {
        bar = bar.push(button(
            Icon::Monitor,
            backcord_iced_kit::i18n::tr("Picture in Picture"),
            Message::Clip(Clip::Pip(true)),
        ));
    }
    bar = bar.push(button(icon, label, Message::Clip(Clip::Full(!full))));
    // Between the controls, a click leaves the video be.
    mouse_area(container(bar).width(Length::Fill).style(move |_| {
        if full {
            return iced::widget::container::Style::default();
        }
        iced::widget::container::Style {
            background: Some(Background::Gradient(
                gradient::Linear::new(0.0)
                    .add_stop(0.0, CLIP_SHADE)
                    .add_stop(1.0, Color::TRANSPARENT)
                    .into(),
            )),
            ..iced::widget::container::Style::default()
        }
    }))
    .on_press(Message::Nothing)
    .interaction(iced::mouse::Interaction::Idle)
    .into()
}

/// How loud the video plays, a slider over its mute: a 4 px track
/// filled in white to a 12 px knob, on dark glass.
fn volume_slider<'a>(video: &'a backcord_core::chat::Video) -> Element<'a, Message> {
    let shown = if video.muted { 0.0 } else { video.volume };
    let slider = iced::widget::vertical_slider(0.0..=1.0, shown, |volume| {
        Message::Clip(Clip::Volume(volume))
    })
    .step(0.01)
    .width(CLIP_BUTTON)
    .style(|_, _| iced::widget::slider::Style {
        rail: iced::widget::slider::Rail {
            backgrounds: (Color::WHITE.into(), TRACK_REST.into()),
            width: TRACK,
            border: crate::style::round(TRACK / 2.0),
        },
        handle: iced::widget::slider::Handle {
            shape: iced::widget::slider::HandleShape::Circle { radius: 6.0 },
            background: Color::WHITE.into(),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
    });
    let boxed = container(slider)
        .padding([14, 0])
        .width(CLIP_BUTTON)
        .height(VOLUME_RISE - VOLUME_GAP)
        .style(|_| rounded(CLIP_SHADE, 6));
    // Down to the button, so the pointer stays on it on the way.
    let reach = container(boxed).padding(Padding::ZERO.bottom(VOLUME_GAP));
    mouse_area(reach)
        .on_enter(Message::Clip(Clip::VolumeHover(true)))
        .on_exit(Message::Clip(Clip::VolumeHover(false)))
        .on_scroll(|delta| Message::Clip(Clip::Turn(turned(delta))))
        .into()
}

#[cfg(test)]
mod track_tests {
    use std::time::Duration;

    use super::*;

    const FRAME: Duration = Duration::from_micros(6_944);

    /// What plays runs along its bar and its waveform with nothing else of the
    /// window drawn, until it stalls: the window is drawn whole then, once.
    #[test]
    fn a_track_runs_with_no_whole_frame() {
        crate::tests::install_fonts();
        use crate::widgets::parts::rehearsal::Rehearsal;

        let ink = Color::WHITE;
        let bar = Face::Bar {
            ink,
            rest: Color::BLACK,
        };
        let wave = Face::Wave {
            levels: vec![0.5; BARS],
            ink,
            rest: Color::BLACK,
        };
        for (face, boxes) in [(bar, 3), (wave, BARS)] {
            let mut window = Rehearsal::default();
            let track = Track {
                told: Rc::new(|| 0),
                length: Some(1_000),
                playing: true,
                speed: 1.0,
                face: Rc::new(face),
            };
            let played = window.draws(track.sized(200, 16.0), Size::new(300.0, 100.0), None);
            assert_eq!(played.whole, iced::window::RedrawRequest::Wait);
            let mut due = played.parts.expect("it runs");
            let mut frames = 0;
            while let Some((new, next)) = window.frame(due) {
                assert_eq!((new.len(), new[0].len()), (1, boxes), "frame {frames}");
                due = next.expect("it goes on");
                frames += 1;
                assert!(frames < 1_000, "told nothing more, it waits");
            }
            assert!(frames > 5, "{frames}");
        }
    }

    /// Battery mode slows what only decorates, not how far a sound is.
    #[test]
    fn battery_mode_leaves_a_track_every_frame() {
        crate::tests::install_fonts();
        use crate::widgets::{parts::rehearsal::Rehearsal, set_sparing, spared};

        set_sparing(true);
        let mut window = Rehearsal::default();
        let track = Track {
            told: Rc::new(|| 0),
            length: Some(1_000),
            playing: true,
            speed: 1.0,
            face: Rc::new(Face::Bar {
                ink: Color::WHITE,
                rest: Color::BLACK,
            }),
        };
        let played = window.draws(track.sized(200, 16.0), Size::new(300.0, 100.0), None);
        let slowed = spared(Duration::ZERO);
        let due = played.parts.expect("it runs");
        assert!(due < played.now + slowed, "its first frame");
        let (_, next) = window.frame(due).expect("no whole frame");
        assert!(next.expect("it goes on") < due + slowed, "and the next");
        set_sparing(false);
    }

    /// A sound told of four times a second, a little unevenly, runs along
    /// its bar by even steps at 144 Hz.
    #[test]
    fn a_track_runs_evenly_between_the_times_told() {
        let start = Instant::now();
        let mut run = Run::default();
        assert!(run.step(start, 0.0, true, 1.0));
        let mut told = 0.0;
        let step = FRAME.as_secs_f64() * 1000.0;
        for n in 1..1500_u32 {
            let real = f64::from(n) * step;
            // Every 250 ms, up to 20 ms behind.
            if n % 36 == 0 {
                told = real - f64::from(n % 5) * 5.0;
            }
            let before = run.at;
            assert!(run.step(start + FRAME * n, told, true, 1.0), "it goes on");
            let moved = run.at - before;
            assert!(
                moved > step * 0.5 && moved < step * 1.5,
                "frame {n}: {moved}"
            );
            assert!(
                (run.at - real).abs() < 40.0,
                "frame {n}: {} of {real}",
                run.at
            );
        }
    }

    #[test]
    fn a_track_jumps_for_a_seek_and_rests_paused_or_stalled() {
        let start = Instant::now();
        let mut run = Run::default();
        run.step(start, 1000.0, true, 2.0);
        run.step(start + FRAME, 30_000.0, true, 2.0);
        assert_eq!(run.at, 30_000.0, "moved there");
        run.step(start + FRAME, 29_800.0, true, 2.0);
        assert_eq!(run.at, 29_800.0, "a little back, there at once");
        run.step(start + FRAME, 30_000.0, false, 2.0);
        // Paused a little on from there, it comes to rest there.
        let mut now = start + FRAME;
        let mut frames = 0;
        while run.step(now, 30_100.0, false, 2.0) {
            now += FRAME;
            frames += 1;
            assert!(frames < 200, "it rests");
        }
        assert_eq!(run.at, 30_100.0);
        // Played on after a while, it goes from there.
        now += Duration::from_millis(400);
        run.step(now, 30_100.0, true, 1.0);
        assert_eq!(run.at, 30_100.0);
        // Told nothing more, it waits and asks for no frames.
        let mut frames = 0;
        while run.step(now, 30_100.0, true, 1.0) {
            now += FRAME;
            frames += 1;
            assert!(frames < 500, "it waits");
        }
        assert!(run.at <= 30_100.0 + AHEAD);
    }

    #[test]
    fn the_knob_stays_on_its_bar_and_the_waveform_fills_smoothly() {
        assert_eq!(knob_at(200.0, 0.0), 0.0);
        assert_eq!(knob_at(200.0, 1.0), 200.0 - KNOB);
        assert_eq!(knob_at(4.0, 0.5), 0.0, "no room");
        // A quarter in, a quarter of the bars, and the next none.
        let part = 0.25;
        assert_eq!(bar_played(BARS / 4 - 1, part), 1.0);
        assert_eq!(bar_played(BARS / 4, part), 0.0);
        let between = part + 0.5 / BARS as f32;
        assert_eq!(bar_played(BARS / 4, between), 0.5);
    }
}
