//! The fun plug-ins, each off unless turned on in Settings → Plugins:
//! Fun Commands and Chinese Whispers (`/whispers`) in the composer, Sent From
//! My Uname's signature, Keyboard Sounds, Moyai, Sound Triggers and
//! Animalese for the open conversation's new messages, Snowfall and Cursor
//! Buddy over the window. All of it happens here, on what the user does or
//! sees: nothing goes to Discord by itself.

use std::{cell::Cell, rc::Rc, time::Instant};

use backcord_core::fun_sounds;
use iced::{
    Color, Element, Length, Point, Rectangle, Size, Task, Theme,
    advanced::{
        Layout, Widget, layout, mouse, renderer,
        widget::{Tree, tree},
    },
    window,
};
use iced_wgpu::swap::Shape;

use crate::{
    app::{App, Message},
    layout::Prefs,
    seasons::Motif,
    widgets::parts::{self, Painted},
};

type Renderer = iced::Renderer;

#[derive(Clone, Debug)]
pub enum Event {
    /// Chinese Whispers' answer for the conversation it was asked in, whose
    /// draft was this then.
    Whispered(String, String, Result<String, String>),
}

/// What the fun plug-ins keep while BACKCORD runs.
#[derive(Default)]
pub struct Fun {
    /// The open conversation's messages last looked at.
    seen: Seen,
    /// Keyboard Sounds' clicks so far, each a little different, and how
    /// long the text being written was at the last.
    clicks: u32,
    typed_chars: usize,
}

/// The open conversation's messages a plug-in last looked at: the
/// conversation, and its newest message then.
#[derive(Default)]
pub struct Seen {
    room: String,
    newest: String,
}

/// The open conversation's messages come since `seen` last looked, at
/// most ten, oldest first; `seen` moves on to the newest. Nothing is new
/// in a conversation just opened, nor after a jump in the same one, where
/// the newest seen is no longer loaded and those loaded are older ones,
/// none of them just come.
pub fn fresh_since<'s>(
    seen: &mut Seen,
    state: &'s backcord_core::application::AppState,
) -> &'s [std::sync::Arc<backcord_core::chat::ChatMessage>] {
    let Some(room) = state.selected.as_deref() else {
        return &[];
    };
    let messages = state.messages.as_slice();
    let Some(newest) = messages.last().map(|message| message.item.as_str()) else {
        return &[];
    };
    if room != seen.room {
        room.clone_into(&mut seen.room);
        newest.clone_into(&mut seen.newest);
        return &[];
    }
    if newest == seen.newest {
        return &[];
    }
    let after = messages
        .iter()
        .rposition(|message| message.item == seen.newest);
    newest.clone_into(&mut seen.newest);
    match after {
        Some(at) => &messages[(at + 1).max(messages.len().saturating_sub(10))..],
        None => &[],
    }
}

/// Husk's emoji unless one is chosen.
pub const HUSK: &str = "💀";

/// Husk's emoji: the one chosen, or [`HUSK`].
pub fn husk_emoji(prefs: &Prefs) -> Option<String> {
    if !on(prefs.husk) {
        return None;
    }
    let chosen = prefs.husk_emoji.as_deref().unwrap_or_default().trim();
    Some(if chosen.is_empty() { HUSK } else { chosen }.to_owned())
}

fn on(flag: Option<bool>) -> bool {
    flag.unwrap_or(false)
}

/// The languages Chinese Whispers passes a message through, in turn, before
/// it comes back in the language it's sent in.
pub const WHISPERS: [&str; 7] = ["ja", "ru", "fi", "ar", "ko", "tr", "zh"];

/// The text after `/whispers` or `/chinesewhispers`, if `text` asks for it.
pub fn whispers_asked(text: &str) -> Option<&str> {
    let rest = text.trim_start();
    ["/chinesewhispers", "/whispers"]
        .iter()
        .find_map(|command| {
            let head = rest.get(..command.len())?;
            let after = &rest[command.len()..];
            (head.eq_ignore_ascii_case(command) && after.starts_with(char::is_whitespace))
                .then(|| after.trim())
                .filter(|after| !after.is_empty())
        })
}

thread_local! {
    /// The Chinese Whispers under way: the conversation and the command.
    static WHISPERING: std::cell::RefCell<Option<(String, String)>> =
        const { std::cell::RefCell::new(None) };
}

/// Enter in a Discord conversation's composer with Fun Commands on: the
/// text rewritten as its command asks, or Chinese Whispers started,
/// returning what waits for it (the result comes back into the composer,
/// to read before sending).
pub fn rewrite(app: &App, text: &mut String) -> Option<Task<Message>> {
    let prefs = &app.layout.prefs;
    if !on(prefs.fun_commands) {
        return None;
    }
    if let Some(said) = whispers_asked(text) {
        let room = app.client.state().selected.clone()?;
        let asked = app.client.state().draft().to_owned();
        let Some(service) = crate::translate::service(prefs) else {
            let note = backcord_iced_kit::i18n::tr(
                "Chinese Whispers needs a translation service: choose one in Settings, Language.",
            );
            return Some(Task::done(Message::Fun(Event::Whispered(
                room,
                asked,
                Err(note.to_owned()),
            ))));
        };
        // Enter again, as nothing shows that it works.
        let going = Some((room.clone(), asked.clone()));
        if WHISPERING.replace(going.clone()) == going {
            return Some(Task::none());
        }
        let home = crate::translate::sent_target(prefs);
        let said = said.to_owned();
        return Some(Task::perform(
            async move {
                use backcord_core::backcord_discord::translate as service_api;
                let mut text = said;
                for language in WHISPERS.iter().chain(std::iter::once(&home)) {
                    match service_api::translate(&service, &text, language).await {
                        Ok(translated) => text = translated.text,
                        Err(failure) => return Err(crate::translate::failure_text(&failure)),
                    }
                }
                Ok(text)
            },
            move |result| Message::Fun(Event::Whispered(room, asked, result)),
        ));
    }
    if let Some(rewritten) = backcord_core::fun_text::asked(text, backcord_core::fun_text::seed()) {
        *text = rewritten;
    }
    None
}

/// Sent From My Uname: the signature under a message about to go, but not
/// under a command.
pub fn sign(app: &App, text: &mut String) {
    if !on(app.layout.prefs.sent_from) || text.trim_start().starts_with('/') {
        return;
    }
    let state = app.client.state();
    let user = state
        .account_username
        .as_deref()
        .or(state.account_name.as_deref())
        .unwrap_or_default();
    *text = backcord_core::fun_text::signed(text, user);
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Whispered(room, asked, result) => {
            let waited = WHISPERING.with_borrow_mut(|going| {
                let waited = going
                    .as_ref()
                    .is_some_and(|(at, command)| *at == room && *command == asked);
                if waited {
                    *going = None;
                }
                waited
            });
            if result.is_ok() && !waited {
                return Task::none();
            }
            if app.client.state().selected.as_deref() != Some(room.as_str()) {
                return Task::none();
            }
            // Failed, what was typed stays in the composer.
            let text = match result {
                Ok(text) => text,
                Err(why) => {
                    app.client.app.state.notice = Some(why);
                    return app.sync();
                }
            };
            // What was written meanwhile stays, the answer after it.
            let now = app.client.state().draft();
            let text = if now == asked || now.trim().is_empty() {
                text
            } else {
                format!("{now}\n{text}")
            };
            let caret = text.len();
            crate::composer::replace_text(app, crate::composer::Writing::Draft, text, caret);
            app.sync()
        }
    }
}

/// How loud the fun plug-ins' sounds play, as the message sound does.
fn volume(app: &App) -> Option<f32> {
    use backcord_core::sounds::Sound;
    crate::call::audible(app, Sound::Message)
        .then(|| app.layout.voice.sound_gain(Sound::Message))
        .filter(|volume| *volume > 0.0)
}

fn play(app: &App, samples: Vec<i16>) {
    if let Some(volume) = volume(app) {
        backcord_core::sounds::play_made(
            samples,
            volume,
            app.client.state().voice.speaker.as_deref(),
        );
    }
}

/// Keyboard Sounds' switch, as chosen: Classic unless.
pub fn switch(prefs: &Prefs) -> fun_sounds::Switch {
    fun_sounds::Switch::from_index(prefs.keyboard_switch.unwrap_or(0))
}

/// Keyboard Sounds' volume: the message sound's, times its own.
fn key_volume(prefs: &Prefs, message: f32) -> f32 {
    message * f32::from(prefs.keyboard_volume.unwrap_or(100)) / 100.0
}

/// Which key changed the text from `before` characters to `text`, the caret
/// at `caret` (a byte): none for a change no one key makes, as the text
/// cleared after sending.
pub fn key_of(before: usize, text: &str, caret: usize) -> Option<fun_sounds::Key> {
    use fun_sounds::Key;
    let now = text.chars().count();
    if now < before {
        return (now > 0 || before == 1).then_some(Key::Backspace);
    }
    if now == before {
        return None;
    }
    Some(
        match text.get(..caret).and_then(|before| before.chars().last()) {
            Some(' ') => Key::Space,
            Some('\n') => Key::Enter,
            _ => Key::Letter,
        },
    )
}

/// Keyboard Sounds: a key's sound as the composer's text changes from
/// `before` characters to `text`, the caret at `caret`. Nothing is
/// decoded or played while it's off.
pub fn typed(app: &mut App, before: Option<usize>, text: &str, caret: usize) {
    let before = before.unwrap_or(app.fun.typed_chars);
    app.fun.typed_chars = text.chars().count();
    if !on(app.layout.prefs.keyboard_sounds) {
        return;
    }
    if let Some(key) = key_of(before, text, caret) {
        pressed(app, key);
    }
}

/// Keyboard Sounds: `key`'s sound on the switch chosen, as Enter sending.
pub fn pressed(app: &mut App, key: fun_sounds::Key) {
    if key == fun_sounds::Key::Enter {
        app.fun.typed_chars = 0;
    }
    if !on(app.layout.prefs.keyboard_sounds) {
        return;
    }
    app.fun.clicks = app.fun.clicks.wrapping_add(1);
    let Some(volume) = volume(app).map(|volume| key_volume(&app.layout.prefs, volume)) else {
        return;
    };
    let samples = fun_sounds::key_sound(switch(&app.layout.prefs), key, app.fun.clicks);
    backcord_core::sounds::play_made(samples, volume, app.client.state().voice.speaker.as_deref());
}

/// Keyboard Sounds' switch or volume chosen in its dialog: a few keys of it,
/// to hear.
pub fn try_switch(cx: &crate::ctx::Cx<'_>) {
    use backcord_core::sounds::Sound;
    use fun_sounds::Key;
    let prefs = &cx.layout.prefs;
    let chosen = switch(prefs);
    fun_sounds::warm(chosen);
    let volume = key_volume(prefs, cx.layout.voice.sound_gain(Sound::Message));
    if prefs.disable_all_sounds || volume <= 0.0 {
        return;
    }
    // A letter, another, then the space bar, a beat apart.
    let gap = fun_sounds::RATE as usize * 2 / 6;
    let mut samples: Vec<i16> = Vec::new();
    for (at, (key, seed)) in [(Key::Letter, 1), (Key::Letter, 2), (Key::Space, 3)]
        .into_iter()
        .enumerate()
    {
        let sound = fun_sounds::key_sound(chosen, key, seed);
        let start = at * gap;
        if samples.len() < start + sound.len() {
            samples.resize(start + sound.len(), 0);
        }
        for (into, sample) in samples[start..].iter_mut().zip(sound) {
            *into = into.saturating_add(sample);
        }
    }
    backcord_core::sounds::play_made(samples, volume, cx.state().voice.speaker.as_deref());
}

/// What the open conversation's new messages sound, of others' only, with
/// Moyai, Sound Triggers and Animalese: the moai's boom, the chime for a
/// word chosen, the newest one babbled. Messages already there when the
/// conversation opened stay quiet.
pub fn heard(app: &mut App) {
    let prefs = &app.layout.prefs;
    let (moyai, triggers, animalese) = (
        on(prefs.moyai),
        on(prefs.sound_triggers),
        on(prefs.animalese),
    );
    if !(moyai || triggers || animalese) {
        return;
    }
    let fresh: Vec<String> = fresh_since(&mut app.fun.seen, app.client.state())
        .iter()
        .filter(|message| !message.own && !message.deleted)
        .map(|message| message.body.clone())
        .collect();
    let words = prefs.sound_trigger_words.clone().unwrap_or_default();
    let mut boom = false;
    let mut chime = false;
    for body in &fresh {
        boom |= moyai && fun_sounds::says_moyai(body);
        chime |= triggers && fun_sounds::trigger(body, &words).is_some();
    }
    if boom {
        play(app, fun_sounds::boom());
    }
    if chime {
        play(app, fun_sounds::chime());
    }
    if animalese
        && !boom
        && let Some(body) = fresh.last()
    {
        play(app, fun_sounds::animalese(body, 1.0));
    }
}

/// How many snowflakes fall.
const FLAKES: usize = 70;

/// Snowfall's flakes, or what a season has fall (`seasons.rs`), drawn over
/// the window without taking its clicks, each frame of theirs with nothing
/// else of it updated or drawn ([`parts`]).
#[derive(Clone, Copy)]
struct Snow {
    what: Motif,
    /// White, or a cold blue on a light theme, where white wouldn't show.
    ink: Color,
    /// Whether the theme is dark, for what isn't snow.
    dark: bool,
}

/// The time of the frame being drawn. The snow falls by the window's own
/// clock (`video::loop_time`), so it doesn't start over as another layer
/// comes over the window or goes.
#[derive(Default)]
struct Falls {
    now: Option<Instant>,
    key: parts::Key,
}

impl Snow {
    /// The flakes over `bounds` at `now`.
    fn shapes(self, bounds: Rectangle, now: Instant) -> Vec<Shape> {
        let seconds = crate::video::loop_time(now).as_secs_f64();
        if self.what != Motif::Snow {
            return self.what.shapes(bounds, seconds, self.dark);
        }
        let shown = |n: usize| {
            let (at, radius) = flake(n, seconds, bounds.size());
            let quad = renderer::Quad {
                bounds: Rectangle::new(
                    Point::new(bounds.x + at.x - radius, bounds.y + at.y - radius),
                    Size::new(radius * 2.0, radius * 2.0),
                ),
                border: iced::Border::default().rounded(radius),
                // Between the pixels too, or a slow flake goes in steps.
                snap: false,
                ..Default::default()
            };
            let ink = Color {
                a: 0.55 + unit(n, 6) * 0.35,
                ..self.ink
            };
            Shape::Quad(quad, ink.into())
        };
        (0..FLAKES).map(shown).collect()
    }
}

/// A number from 0 to 1, the same each time for `n` and `salt`.
pub fn unit(n: usize, salt: u32) -> f32 {
    let mut x = (n as u32).wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    (x % 10_000) as f32 / 10_000.0
}

/// Where flake `n` is `seconds` in, in a box `size` across, and how large.
/// Exact however long it has snowed: a day in, an `f32` would move the
/// flakes half a pixel at a time.
pub fn flake(n: usize, seconds: f64, size: Size) -> (Point, f32) {
    let radius = 1.2 + unit(n, 1) * 2.6;
    // The large ones near, so faster.
    let speed = 18.0 + radius * 14.0;
    let height = size.height + 20.0;
    let fallen =
        ((f64::from(unit(n, 2) * height) + seconds * f64::from(speed)) % f64::from(height)) as f32;
    let swing = seconds * f64::from(0.4 + unit(n, 3)) + f64::from(unit(n, 4) * 6.0);
    let sway = swing.sin() as f32 * 14.0;
    let x = unit(n, 5) * size.width + sway;
    (Point::new(x, fallen - 10.0), radius)
}

impl Widget<Message, Theme, Renderer> for Snow {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Falls>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Falls::default())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event {
            let falls = tree.state.downcast_mut::<Falls>();
            falls.now = Some(*now);
            parts::asks(&falls.key, shell, *now, crate::video::next_frame(*now));
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let falls = tree.state.downcast_ref::<Falls>();
        let (snow, bounds) = (*self, layout.bounds());
        let shapes = snow.shapes(bounds, falls.now.unwrap_or_else(Instant::now));
        parts::draw(&falls.key, renderer, shapes, || {
            Rc::new(move |now| Painted {
                shapes: snow.shapes(bounds, now),
                due: parts::due(now, crate::video::next_frame(now)),
            })
        });
    }
}

/// Cursor Buddy: a little round friend who follows the pointer, a step
/// behind, and looks where it goes.
struct Buddy {
    body: Color,
    /// Reduce motion: he's beside the pointer at once, without gliding.
    still: bool,
}

/// The buddy's way, and his part of the window, which moves him on by itself.
struct Follows {
    way: Rc<Cell<Way>>,
    key: parts::Key,
}

/// Where the buddy is, and where he heads.
#[derive(Clone, Copy)]
struct Way {
    at: Option<Point>,
    to: Option<Point>,
    last: Instant,
    /// He was on his way at the last frame.
    moving: bool,
}

impl Way {
    /// His step at `now`, if he has some way to go.
    fn step(&mut self, now: Instant, still: bool) {
        // Setting off, his first step is one frame's: the last was before he
        // rested.
        let since = if self.moving {
            now.saturating_duration_since(self.last)
        } else {
            crate::video::screen_period()
        };
        self.last = now;
        self.moving = false;
        if let Some(to) = self.to {
            let at = self.at.unwrap_or(to);
            let next = buddy_step(at, to, stride(since.as_secs_f32(), still));
            self.at = Some(next);
            // By how far he has to go, not by the step: at 240 Hz the last
            // steps are small and he'd stop short.
            self.moving = on_his_way(next, to);
        }
    }

    /// Him where he is, in `body`'s colour: none before the pointer came.
    fn shapes(self, body: Color) -> Vec<Shape> {
        let (Some(at), Some(to)) = (self.at, self.to) else {
            return Vec::new();
        };
        let round = |x: f32, y: f32, radius: f32, colour: Color| {
            let quad = renderer::Quad {
                bounds: Rectangle::new(
                    Point::new(x - radius, y - radius),
                    Size::new(radius * 2.0, radius * 2.0),
                ),
                border: iced::Border::default().rounded(radius),
                snap: false,
                ..Default::default()
            };
            Shape::Quad(quad, colour.into())
        };
        // His body, with his shadow under it.
        let shadow = Color::from_rgba(0.0, 0.0, 0.0, 0.18);
        let mut shapes = vec![
            round(at.x, at.y + BUDDY * 0.45, BUDDY * 0.4, shadow),
            round(at.x, at.y, BUDDY / 2.0, body),
        ];
        // His eyes, looking at the pointer.
        let (dx, dy) = (to.x - at.x, to.y - at.y);
        let distance = (dx * dx + dy * dy).sqrt().max(1.0);
        let (look_x, look_y) = (dx / distance * 2.0, dy / distance * 2.0);
        for side in [-1.0, 1.0] {
            let (x, y) = (at.x + side * 4.5, at.y - 2.0);
            shapes.push(round(x, y, 3.6, Color::WHITE));
            shapes.push(round(x + look_x, y + look_y, 1.8, Color::BLACK));
        }
        // Rosy cheeks.
        let rosy = Color::from_rgba(1.0, 0.45, 0.55, 0.6);
        for side in [-1.0, 1.0] {
            shapes.push(round(at.x + side * 7.0, at.y + 4.0, 2.0, rosy));
        }
        shapes
    }
}

/// The buddy's size, and how far behind the pointer it stays.
const BUDDY: f32 = 22.0;
const BEHIND: f32 = 26.0;

/// How near he comes to where he stays before he rests, in pixels.
const NEAR: f32 = 0.3;

/// The most time one of his steps counts, in seconds: after a frame held up
/// he goes on rather than jumps.
const STRIDE: f32 = 0.06;

/// How many seconds the buddy's next step covers, `since` the last one.
fn stride(since: f32, still: bool) -> f32 {
    if still { 1.0 } else { since.min(STRIDE) }
}

/// The buddy's next place, a step from `at` towards `to` over `seconds`,
/// stopping `BEHIND` short of it.
pub fn buddy_step(at: Point, to: Point, seconds: f32) -> Point {
    let (dx, dy) = (to.x - at.x, to.y - at.y);
    let distance = (dx * dx + dy * dy).sqrt();
    if distance <= BEHIND {
        return at;
    }
    // The same way at any screen's rate; a whole second is all of it.
    let ease = if seconds >= 1.0 {
        1.0
    } else {
        1.0 - (-6.0 * seconds).exp()
    };
    let travel = (distance - BEHIND) * ease;
    Point::new(at.x + dx / distance * travel, at.y + dy / distance * travel)
}

/// Whether he still has some way to go from `at` towards `to`.
fn on_his_way(at: Point, to: Point) -> bool {
    at.distance(to) > BEHIND + NEAR
}

impl Widget<Message, Theme, Renderer> for Buddy {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Follows>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Follows {
            way: Rc::new(Cell::new(Way {
                at: None,
                to: None,
                last: Instant::now(),
                moving: false,
            })),
            key: parts::Key::default(),
        })
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        _layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let follows = tree.state.downcast_ref::<Follows>();
        let mut way = follows.way.get();
        if let Some(position) = cursor.position() {
            way.to = Some(position);
        }
        match event {
            // On his way he sees where to at his next frame.
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) if !way.moving => {
                shell.request_redraw();
            }
            iced::Event::Window(window::Event::RedrawRequested(now)) => {
                way.step(*now, self.still);
                if way.moving {
                    parts::asks(&follows.key, shell, *now, crate::video::next_frame(*now));
                }
            }
            _ => {}
        }
        follows.way.set(way);
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let follows = tree.state.downcast_ref::<Follows>();
        let (body, still) = (self.body, self.still);
        let shapes = follows.way.get().shapes(body);
        // Snowfall is this file's other.
        parts::draw_as("Cursor Buddy", &follows.key, renderer, shapes, || {
            let way = follows.way.clone();
            Rc::new(move |now| {
                let mut next = way.get();
                next.step(now, still);
                way.set(next);
                Painted {
                    shapes: next.shapes(body),
                    // There, the window is drawn once more and he rests.
                    due: next
                        .moving
                        .then(|| parts::due(now, crate::video::next_frame(now)))
                        .flatten(),
                }
            })
        });
    }
}

/// What the window draws over everything for Snowfall, the season's look and
/// Cursor Buddy, while they're on; none takes a click.
pub fn overlays<'a>(app: &'a App) -> Vec<Element<'a, Message>> {
    let prefs: &Prefs = &app.layout.prefs;
    let mut layers: Vec<Element<'a, Message>> = Vec::new();
    let season = crate::seasons::motif(prefs);
    // It snows once, whoever asks for it.
    let snow = on(prefs.snowfall).then_some(Motif::Snow);
    let falls = snow
        .into_iter()
        .chain(season.filter(|season| Some(*season) != snow));
    // Not while moving pictures are still (Reduced Motion and the like).
    for what in falls.filter(|_| crate::pictures::plays(app)) {
        let ink = if app.theme.dark {
            Color::WHITE
        } else {
            Color::from_rgb8(0x7d, 0x9c, 0xc6)
        };
        layers.push(Element::new(Snow {
            what,
            ink,
            dark: app.theme.dark,
        }));
    }
    if on(prefs.cursor_buddy) {
        let accent = app.theme.accent;
        layers.push(Element::new(Buddy {
            body: accent,
            still: crate::access::still(prefs),
        }));
    }
    layers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_messages_just_come_are_fresh_and_not_those_a_jump_loads() {
        use backcord_core::{application::AppState, chat::ChatMessage};
        use std::sync::Arc;
        let loaded = |items: &[&str]| -> Arc<Vec<Arc<ChatMessage>>> {
            Arc::new(
                items
                    .iter()
                    .map(|item| {
                        Arc::new(ChatMessage {
                            item: (*item).into(),
                            ..Default::default()
                        })
                    })
                    .collect(),
            )
        };
        let items = |fresh: &[Arc<ChatMessage>]| -> Vec<String> {
            fresh.iter().map(|message| message.item.clone()).collect()
        };
        let mut state = AppState::default();
        state.selected = Some("room".into());
        state.messages = loaded(&["1", "2"]);
        let mut seen = Seen::default();
        assert!(fresh_since(&mut seen, &state).is_empty(), "just opened");
        state.messages = loaded(&["1", "2", "3", "4"]);
        assert_eq!(items(fresh_since(&mut seen, &state)), ["3", "4"]);
        assert!(fresh_since(&mut seen, &state).is_empty(), "nothing more");
        // A jump to older messages, then back to the present.
        state.messages = loaded(&["a", "b"]);
        assert!(fresh_since(&mut seen, &state).is_empty(), "older ones");
        state.messages = loaded(&["1", "2", "3", "4"]);
        assert!(fresh_since(&mut seen, &state).is_empty(), "back again");
        // At most ten.
        let many: Vec<String> = (5..25).map(|at| at.to_string()).collect();
        let all: Vec<&str> = ["4"]
            .into_iter()
            .chain(many.iter().map(String::as_str))
            .collect();
        state.messages = loaded(&all);
        assert_eq!(fresh_since(&mut seen, &state).len(), 10);
    }

    #[test]
    fn keyboard_sounds_tell_the_key_from_the_text() {
        use backcord_core::fun_sounds::Key;
        assert_eq!(super::key_of(2, "abc", 3), Some(Key::Letter));
        assert_eq!(super::key_of(3, "abc ", 4), Some(Key::Space));
        assert_eq!(super::key_of(3, "abc\n", 4), Some(Key::Enter));
        assert_eq!(super::key_of(4, "abc", 3), Some(Key::Backspace));
        assert_eq!(super::key_of(1, "", 0), Some(Key::Backspace));
        assert_eq!(
            super::key_of(12, "", 0),
            None,
            "the text cleared after sending"
        );
        assert_eq!(super::key_of(3, "abd", 3), None);
    }

    #[test]
    fn whispers_reads_its_text() {
        assert_eq!(whispers_asked("/whispers hello there"), Some("hello there"));
        assert_eq!(whispers_asked("/ChineseWhispers ciao"), Some("ciao"));
        assert_eq!(whispers_asked("/whispers"), None);
        assert_eq!(whispers_asked("/whisperss a"), None);
    }

    #[test]
    fn flakes_stay_in_the_window_and_fall() {
        let size = Size::new(800.0, 600.0);
        for n in 0..FLAKES {
            let (at, radius) = flake(n, 3.0, size);
            assert!(at.y >= -10.0 && at.y <= size.height + 10.0);
            assert!(at.x >= -20.0 && at.x <= size.width + 20.0);
            assert!(radius > 1.0 && radius < 4.0);
        }
        let (before, _) = flake(1, 0.0, size);
        let (after, _) = flake(1, 0.1, size);
        assert!(
            after.y > before.y || after.y < 0.0,
            "it falls, or wraps round"
        );
        // A month in, still a 240 Hz frame's step at a time.
        let month = 2_592_000.0;
        let frame = 1.0 / 240.0;
        let speed = 18.0 + f64::from(1.2 + unit(1, 1) * 2.6) * 14.0;
        for step in 0..100 {
            let (before, _) = flake(1, month + f64::from(step) * frame, size);
            let (after, _) = flake(1, month + f64::from(step + 1) * frame, size);
            let fell = f64::from(after.y - before.y);
            assert!(fell < 0.0 || (fell - speed * frame).abs() < 0.01, "{fell}");
        }
    }

    /// The snow falls at every frame with nothing else of the window drawn,
    /// and so does what the other seasons have.
    #[test]
    fn the_snow_falls_with_no_whole_frame() {
        use crate::widgets::parts::rehearsal::Rehearsal;
        for what in crate::seasons::SEASONS.iter().map(|season| season.motif) {
            let snow: Element<'_, Message> = Element::new(Snow {
                what,
                ink: Color::WHITE,
                dark: true,
            });
            let mut window = Rehearsal::default();
            let drawn = window.draws(snow, Size::new(800.0, 600.0), None);
            assert_eq!(drawn.whole, window::RedrawRequest::Wait);
            assert!(drawn.parts.is_some(), "it falls");
            let mut pieces = None;
            for frame in 1..=3 {
                // A frame drawn just before a beat waits for the one after
                // it: a quarter more than the screen's 17 ms.
                let now = drawn.now + std::time::Duration::from_millis(22) * frame;
                let (new, next) = window.frame(now).expect("no whole frame");
                assert_eq!(new.len(), 1);
                let count = *pieces.get_or_insert(new[0].len());
                assert_eq!(new[0].len(), count, "{what:?}");
                assert!(what != Motif::Snow || count == FLAKES);
                assert!(next.is_some(), "it goes on");
            }
        }
    }

    /// He goes all his way to the pointer, and to where it moved meanwhile,
    /// with nothing else drawn, then rests.
    #[test]
    fn buddy_goes_his_way_with_no_whole_frame() {
        let start = Instant::now();
        let mut way = Way {
            at: Some(Point::ORIGIN),
            to: Some(Point::new(300.0, 0.0)),
            last: start,
            moving: false,
        };
        way.step(start, false);
        assert!(way.moving, "he sets off");
        let drawn = way.shapes(Color::WHITE);
        let mut now = start;
        let mut steps = 0;
        while way.moving {
            now += std::time::Duration::from_millis(16);
            if steps == 5 {
                way.to = Some(Point::new(300.0, 200.0));
            }
            way.step(now, false);
            let shapes = way.shapes(Color::WHITE);
            assert!(iced_wgpu::swap::alike(&drawn, &shapes), "in his own place");
            steps += 1;
            assert!(steps < 1000, "he gets there");
        }
        let at = way.at.expect("him");
        assert!(at.distance(Point::new(300.0, 200.0)) <= BEHIND + NEAR);
    }

    #[test]
    fn buddy_follows_but_keeps_behind() {
        let at = Point::new(0.0, 0.0);
        let near = buddy_step(at, Point::new(10.0, 0.0), 1.0);
        assert_eq!(near, at, "close enough already");
        let moved = buddy_step(at, Point::new(100.0, 0.0), 1.0);
        assert!((moved.x - (100.0 - BEHIND)).abs() < 0.01, "{moved:?}");
        let step = buddy_step(at, Point::new(100.0, 0.0), 0.033);
        assert!(step.x > 0.0 && step.x < 100.0 - BEHIND);
        // He goes the same way at any rate, and all of it.
        let to = Point::new(100.0, 0.0);
        let along =
            |rate: u32| (0..rate / 5).fold(at, |at, _| buddy_step(at, to, 1.0 / rate as f32));
        let (slow, fast) = (along(60), along(240));
        assert!((slow.x - fast.x).abs() < 0.05, "{slow:?} {fast:?}");
        let mut here = at;
        let mut steps = 0;
        while on_his_way(here, to) {
            here = buddy_step(here, to, 1.0 / 240.0);
            steps += 1;
            assert!(steps < 1000, "he gets there");
        }
        assert!((here.x - (100.0 - BEHIND)).abs() <= NEAR + 0.01);
        // After a long rest he sets off as at any other step; with Reduce
        // motion he's there at once.
        assert_eq!(super::stride(600.0, false), super::STRIDE);
        assert_eq!(super::stride(0.01, false), 0.01);
        assert_eq!(super::stride(0.01, true), 1.0);
    }
}
