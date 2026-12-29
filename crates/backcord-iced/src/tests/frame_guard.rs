//! A guard against lag coming back: the main screens with their animations
//! running, frame after frame as the GPU's window has them, with no GPU. It
//! fails when
//!
//! - something that moves has the window drawn whole, where only its own part
//!   should be;
//! - a frame sends a message, or a timer does many times a second, so the
//!   view is built again for an animation;
//! - a frame does more than agreed ([`ALONE`], [`WHOLE`]), counted in parts,
//!   shapes, layout nodes and lines of text shaped, never in time, so a slow
//!   machine gives the same answer.
//!
//! What it counted is printed with `cargo test -p backcord-iced --lib
//! frame_guard -- --nocapture`. A new limit goes up only with a reason: first
//! look at what the frame does more.

use std::{
    cell::Cell,
    path::Path,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use backcord_core::{
    application::{Action, DmScreen, Navigation},
    chat::{Attachment, ChatMessage, CustomEmoji, Reaction},
};
use iced::{
    Color, Element, Event, Font, Pixels, Point, Size, Theme,
    advanced::{
        clipboard, layout,
        renderer::{Headless as _, Style},
    },
    mouse,
    window::{self, RedrawRequest},
};
use iced_runtime::{
    pictures::{self, Frame, Phase},
    user_interface::{Cache, State, UserInterface},
};

use super::{animated_emoji, calls::in_call, change, preview};
use crate::{
    app::{App, Message},
    settings::Section,
    swaps::rehearsal::Shown,
    widgets::{
        Hooks, Stateless, Wrap, come, motion,
        parts::rehearsal::{Rehearsal, Work, take_whole_asked, take_work},
    },
};

pub(super) type Ui<'a> = UserInterface<'a, Message, Theme, iced::Renderer>;

/// How far apart the frames are, and how many are looked at: less than the
/// second after which a window that moves is drawn whole anyway.
pub(super) const STEP: Duration = Duration::from_millis(17);
pub(super) const FRAMES: u32 = 55;

/// A timer sooner than this moves something.
const SOON: Duration = Duration::from_millis(250);

/// How long a screen may take to come to rest: its pictures' first frames are
/// made on other threads, and what comes in ends. Only patience, no
/// measure.
const PATIENCE: Duration = Duration::from_secs(60);

/// The most a frame of parts and pictures alone may do.
const ALONE: Work = Work {
    painted: 80,
    shapes: 1_200,
    shaped: 4,
};
/// And the new frames of pictures in it.
const PICTURES: usize = 24;

/// The most the window drawn whole may draw, and lay out.
const WHOLE: (usize, usize) = (6_000, 20_000);

/// The most messages the window's timers may send in a second at rest. Those
/// of an animation would be thirty and more.
const TICKS: usize = 15;

/// The files whose timers build the view again sooner than each [`SOON`], how
/// many each has, and why. One that moves something belongs in no timer: a
/// widget draws it (`widgets::part_gauge`, `swaps`).
const TIMERS: &[(&str, usize, &str)] = &[
    (
        "app/subscription.rs",
        2,
        "how far an update's download got, while Settings show it; and the shape of a sound \
         recorded there, a bar at a time, five seconds at most",
    ),
    ("compose_extras.rs", 1, "a buzz's short shake"),
    ("uploads.rs", 1, "while files are dragged over the window"),
    ("voice_note.rs", 1, "while a voice message records or plays"),
];

/// How many times the window was laid out, and the nodes of the last time.
#[derive(Clone, Default)]
struct Laid(Rc<Cell<(usize, usize)>>);

impl Hooks<Message> for Laid {
    type State = Stateless;

    fn layout(
        &mut self,
        limits: &layout::Limits,
        child: &mut dyn FnMut(&layout::Limits) -> layout::Node,
    ) -> layout::Node {
        fn nodes(node: &layout::Node) -> usize {
            1 + node.children().iter().map(nodes).sum::<usize>()
        }
        let node = child(limits);
        self.0.set((self.0.get().0 + 1, nodes(&node)));
        node
    }
}

/// The window as the GPU would show it, for one test's thread.
pub(super) struct Guard {
    /// Begun after the kit's, whose painter it takes the place of.
    pub(super) pictures: Shown,
    pub(super) kit: Rehearsal,
    pub(super) renderer: iced::Renderer,
    laid: Laid,
    /// Where the pointer is.
    pub(super) cursor: mouse::Cursor,
}

/// What a whole redraw came to.
pub(super) struct Redrawn {
    asked: RedrawRequest,
    laid_out: bool,
    pub(super) messages: Vec<Message>,
}

impl Redrawn {
    /// What it did that a window at rest, or one whose parts alone move,
    /// doesn't.
    fn restless(&self, now: Instant) -> Option<String> {
        let soon = match self.asked {
            RedrawRequest::NextFrame => true,
            RedrawRequest::At(at) => at < now + SOON,
            RedrawRequest::Wait => false,
        };
        if !self.messages.is_empty() {
            let sent: Vec<_> = self.messages.iter().map(std::mem::discriminant).collect();
            Some(format!("a redraw sends messages: {sent:?}"))
        } else if self.laid_out {
            Some("a redraw lays the window out".to_owned())
        } else if soon {
            let asked = match self.asked {
                RedrawRequest::At(at) => {
                    let left = at.saturating_duration_since(now);
                    format!("{} ms on", left.as_millis())
                }
                _ => "at the next frame".to_owned(),
            };
            Some(format!("a widget asks for the whole window {asked}"))
        } else {
            None
        }
    }

    /// How long a window waits before it's drawn whole again, asked for at
    /// `now`: until then where that's all it does, or as good as at once.
    ///
    /// Drawn again and again without the wait it never rests with two
    /// drawings kept for later in it (`widgets::ghost`'s `Turn`), begun at
    /// different times, as a popup's and the typing line's: one of them
    /// always still waits for its turn. Drawn as asked, both take it at once.
    fn wait(&self, now: Instant) -> Duration {
        /// The pictures' threads have their turn.
        const LEAST: Duration = Duration::from_millis(5);
        match self.asked {
            RedrawRequest::At(at)
                if self.messages.is_empty() && !self.laid_out && at < now + SOON =>
            {
                at.saturating_duration_since(Instant::now()).max(LEAST)
            }
            _ => LEAST,
        }
    }
}

impl Guard {
    pub(super) fn new() -> Self {
        super::install_fonts();
        // This thread's own, whatever another test's has.
        motion::set_reduce_motion(false);
        crate::widgets::set_game_mode(false);
        crate::widgets::set_sparing(false);
        let kit = Rehearsal::default();
        let pictures = Shown::begin();
        let made = iced::Renderer::new(Font::with_name("Fira Sans"), Pixels(16.0), None);
        let renderer = iced::futures::executor::block_on(made).expect("a renderer");
        Self {
            pictures,
            kit,
            renderer,
            laid: Laid::default(),
            cursor: mouse::Cursor::Unavailable,
        }
    }

    /// The window hears of a redraw at `now` and is drawn whole.
    pub(super) fn whole(&mut self, ui: &mut Ui<'_>, now: Instant) -> Redrawn {
        let mut messages = Vec::new();
        let cursor = self.cursor;
        let id = self.kit.id();
        let renderer = &mut self.renderer;
        let (state, _) = pictures::during(id, Phase::Update, || {
            ui.update(
                &[Event::Window(window::Event::RedrawRequested(now))],
                cursor,
                renderer,
                &mut clipboard::Null,
                &mut messages,
            )
        });
        let style = Style {
            text_color: Color::WHITE,
        };
        pictures::during(id, Phase::Draw, || {
            ui.draw(renderer, &Theme::Dark, &style, cursor);
        });
        Redrawn {
            asked: match state {
                State::Updated { redraw_request, .. } => redraw_request,
                State::Outdated => RedrawRequest::NextFrame,
            },
            laid_out: state.has_layout_changed(),
            messages,
        }
    }

    /// What the last whole frame drew: boxes, pictures and texts.
    fn shapes(&mut self) -> usize {
        let iced::Renderer::Secondary(drawn) = &mut self.renderer else {
            panic!("the tests draw on the CPU");
        };
        let layers = drawn.layers().iter();
        layers
            .map(|layer| {
                layer.quads.len() + layer.primitives.len() + layer.images.len() + layer.text.len()
            })
            .sum()
    }

    /// Who may have asked for the whole window, for a failure's words.
    fn who(&self) -> String {
        let asked = take_whole_asked();
        let stuck = self.pictures.stuck(self.kit.id());
        format!("asked through the kit at {asked:?}; pictures not drawn alone: {stuck:?}")
    }

    /// The screen `app` shows, once what comes in has come, for [`FRAMES`] of
    /// its animations: what's wrong with them.
    fn watch(&mut self, app: &mut App, screen: &str) -> Vec<String> {
        self.rested(app, |guard, ui, now| guard.frames(ui, now, screen))
            .unwrap_or_else(|why| vec![format!("{screen} never rests: {why}")])
    }

    /// What `then` makes of the screen `app` shows, once what comes in has
    /// come and nothing but its animations asks for a frame; or why it never
    /// was so.
    pub(super) fn rested<T>(
        &mut self,
        app: &mut App,
        then: impl FnOnce(&mut Self, &mut Ui<'_>, Instant) -> T,
    ) -> Result<T, String> {
        let size: Size = app.shell.frame;
        let began = Instant::now();
        let mut cache = Cache::default();
        loop {
            take_whole_asked();
            let laid = self.laid.clone();
            let view: Element<'_, Message> = Wrap::new(app.view(), laid).into();
            let mut ui = UserInterface::build(view, size, cache, &mut self.renderer);
            let now = Instant::now();
            let redrawn = self.whole(&mut ui, now);
            let why = redrawn.restless(now).or_else(|| {
                let alone = pictures::frame(self.kit.id(), now) != Frame::Whole;
                (!alone).then(|| "what moves can't be drawn alone".to_owned())
            });
            let Some(why) = why else {
                return Ok(then(self, &mut ui, now));
            };
            if began.elapsed() > PATIENCE {
                return Err(format!("{why}; {}", self.who()));
            }
            cache = ui.into_cache();
            let wait = redrawn.wait(now);
            for message in redrawn.messages {
                let _ = app.update(message);
            }
            std::thread::sleep(wait);
        }
    }

    /// The frames after the whole one at `start`, then the whole one each
    /// second has.
    fn frames(&mut self, ui: &mut Ui<'_>, start: Instant, screen: &str) -> Vec<String> {
        let drawn = Instant::now();
        let id = self.kit.id();
        let mut wrong = Vec::new();
        let mut most = (Work::default(), 0);
        let mut moved = 0;
        take_work();
        self.pictures.given();
        for step in 1..=FRAMES {
            let Frame::Pictures { changed, .. } = pictures::frame(id, start + STEP * step) else {
                wrong.push(format!(
                    "{screen}: frame {step} is drawn whole; {}",
                    self.who()
                ));
                break;
            };
            moved += u32::from(changed);
            let (work, given) = (take_work(), self.pictures.given());
            most.0.painted = most.0.painted.max(work.painted);
            most.0.shapes = most.0.shapes.max(work.shapes);
            most.0.shaped = most.0.shaped.max(work.shaped);
            most.1 = most.1.max(given);
        }
        // An animation held still would pass all the rest.
        if wrong.is_empty() && moved < FRAMES / 2 {
            wrong.push(format!("{screen}: only {moved} of {FRAMES} frames move"));
        }
        let (work, given) = most;
        if work.painted > ALONE.painted
            || work.shapes > ALONE.shapes
            || work.shaped > ALONE.shaped
            || given > PICTURES
        {
            wrong.push(format!(
                "{screen}: a frame alone does {work:?} and {given} pictures, \
                 over {ALONE:?} and {PICTURES}"
            ));
        }

        let second = drawn + Duration::from_millis(1_001);
        if wrong.is_empty() && pictures::frame(id, second) != Frame::Whole {
            wrong.push(format!("{screen}: no whole frame after a second"));
        }
        let (laid_out, nodes) = self.laid.0.get();
        let redrawn = self.whole(ui, second);
        if let Some(why) = redrawn.restless(second) {
            wrong.push(format!("{screen}, a second on: {why}; {}", self.who()));
        }
        if self.laid.0.get().0 != laid_out {
            wrong.push(format!("{screen}: the frame each second lays it out"));
        }
        let shapes = self.shapes();
        if shapes > WHOLE.0 || nodes > WHOLE.1 {
            wrong.push(format!(
                "{screen}: whole, {shapes} shapes and {nodes} layout nodes, over {WHOLE:?}"
            ));
        }
        println!(
            "{screen}: {moved} of {FRAMES} frames moved, at most {work:?} and \
             {given} pictures; whole, {shapes} shapes of {nodes} layout nodes"
        );
        wrong
    }
}

/// The preview with everything that moves on: fires, neon, menus and pages
/// coming in, and pictures that play whether or not the window is in front.
pub(super) fn moving() -> (App, tempfile::TempDir) {
    let (mut app, folder) = preview();
    animates(&mut app);
    (app, folder)
}

pub(super) fn animates(app: &mut App) {
    come::set_arrivals(true);
    motion::set_menus(true);
    let prefs = &mut app.layout.prefs;
    prefs.animate = crate::layout::Animate::Always;
    prefs.flaming_buttons = Some(true);
    prefs.neon_icons = Some(true);
    prefs.avatar_neon = Some(true);
    let _ = app.sync();
}

/// Snowfall over the window, for a screen where nothing else need move.
fn snows(app: &mut App) {
    app.layout.prefs.snowfall = Some(true);
    let _ = app.sync();
}

/// GIFs in the open conversation, in the text, under it and attached, and
/// Sam typing there.
pub(super) fn gifs(app: &mut App) {
    let party = animated_emoji();
    let emoji = CustomEmoji {
        text: ":party:".into(),
        id: "1".into(),
        animated: true,
        usable: true,
        picture: "https://cdn/emojis/1.gif?size=64".into(),
    };
    change(app, |state| {
        let room = state.selected.clone().expect("an open conversation");
        state.typing.insert(room, vec!["Sam".into()]);
        state.pictures.insert(emoji.picture.clone(), party.clone());
        let message = |at: usize| ChatMessage {
            id: format!("gif-{at}"),
            item: format!("gif-{at}"),
            author: "Sam".into(),
            body: "Party :party: and :party:".into(),
            formatted: true,
            emoji: vec![emoji.clone()],
            reactions: vec![Reaction {
                key: ":party:".into(),
                count: 2,
                mine: false,
                ..Default::default()
            }],
            attachments: vec![Attachment {
                name: "party.gif".into(),
                image: true,
                dimensions: Some((64, 64)),
                preview: Some(party.clone()),
                ..Default::default()
            }],
            ..Default::default()
        };
        state.messages = Arc::new((0..3).map(|at| Arc::new(message(at))).collect());
    });
}

/// How many players the window's moving pictures have.
fn playing(app: &App) -> usize {
    app.win.pictures.players.keys().len()
}

#[track_caller]
fn passes(wrong: &[String]) {
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// In front or behind other windows, a channel's GIFs and the typing dots
/// go on, each drawn alone.
#[test]
fn a_channels_gifs_move_alone_in_front_and_behind() {
    let (mut app, _folder) = moving();
    gifs(&mut app);
    let mut guard = Guard::new();
    let mut wrong = guard.watch(&mut app, "a channel with GIFs");
    assert!(playing(&app) >= 2, "the text's and the reaction's play");
    app.shell.focused = false;
    let _ = app.sync();
    wrong.extend(guard.watch(&mut app, "a channel behind other windows"));
    assert!(playing(&app) >= 2, "and go on");
    passes(&wrong);
}

#[test]
fn a_dm_and_friends_move_alone() {
    let (mut app, _folder) = moving();
    app.client
        .dispatch(Action::Navigate(Navigation::DirectMessages));
    let _ = app.update(Message::Side(crate::sidebar::Event::Select("riley".into())));
    let _ = app.sync();
    gifs(&mut app);
    let mut guard = Guard::new();
    let mut wrong = guard.watch(&mut app, "a DM");
    app.client.dispatch(Action::OpenDmScreen(DmScreen::Friends));
    snows(&mut app);
    wrong.extend(guard.watch(&mut app, "Friends"));
    passes(&wrong);
}

#[test]
fn settings_move_alone() {
    let (mut app, _folder) = moving();
    snows(&mut app);
    let mut guard = Guard::new();
    let mut wrong = Vec::new();
    for (section, name) in [
        (Section::Messages, "Settings' Chat"),
        (Section::Appearance, "Settings' Themes"),
        (Section::Voice, "Settings' Voice"),
    ] {
        let _ = app.update(Message::Settings(crate::settings::Event::Open(section)));
        let _ = app.sync();
        wrong.extend(guard.watch(&mut app, name));
    }
    passes(&wrong);
}

/// The preview's own call, with someone else in it who speaks: no network, no
/// sound device.
#[test]
fn a_call_moves_alone() {
    let (mut app, _folder, _) = in_call();
    animates(&mut app);
    snows(&mut app);
    change(&mut app, |state| {
        let mut bob = state.voice.participants[0].clone();
        bob.id = "preview-bob".into();
        bob.person = "bob".into();
        bob.local = false;
        bob.muted = false;
        bob.connected = true;
        bob.speaking = true.into();
        state.voice.participants.push(bob);
    });
    let mut guard = Guard::new();
    passes(&guard.watch(&mut app, "a call"));
}

#[test]
fn a_profile_card_moves_alone() {
    let (mut app, _folder) = moving();
    gifs(&mut app);
    let state = app.client.state();
    let members = state.members.iter().flatten();
    let riley = members
        .flat_map(|members| members.iter())
        .find(|member| member.name == "Riley")
        .map(|member| member.id.clone())
        .expect("Riley in the preview");
    let _ = app.open_card(riley, Point::new(400.0, 200.0));
    let mut guard = Guard::new();
    passes(&guard.watch(&mut app, "a profile card"));
}

/// The window's timers don't build the view for what moves in it.
#[test]
fn no_timer_builds_the_view_for_an_animation() {
    let (mut app, _folder) = moving();
    gifs(&mut app);
    snows(&mut app);
    let (ticks, _) = super::plugin_audit::ticks(&mut app, Duration::from_secs(1));
    let sent: usize = ticks.iter().sum();
    assert!(sent <= TICKS, "messages by subscription: {ticks:?}");
}

/// How many of the `iced::time::every` in `text` are sooner than [`SOON`]: by
/// a number of milliseconds there, or by a constant of the same file.
fn soon_timers(text: &str) -> usize {
    let millis = |of: &str| -> Option<u128> {
        let (_, number) = of.split_once("from_millis(")?;
        let (number, _) = number.split_once(')')?;
        number.replace('_', "").parse().ok()
    };
    let timers = text.split("time::every(").skip(1);
    timers
        .filter(|timer| {
            let line = timer.lines().next().unwrap_or_default();
            let name = line.split([')', '.']).next().unwrap_or_default();
            let constant = format!("const {name}: ");
            let every = if let Some((_, value)) = text.split_once(&constant) {
                millis(value.lines().next().unwrap_or_default())
            } else if line.starts_with("Duration::") || line.starts_with("std::") {
                millis(line)
            } else {
                None
            };
            every.is_some_and(|every| every < SOON.as_millis())
        })
        .count()
}

/// This crate's files but its tests, by their path in `src`, and their text.
pub(super) fn sources() -> Vec<(String, String)> {
    fn walk(folder: &Path, name: &str, all: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(folder).expect("the sources").flatten() {
            let path = entry.path();
            let file = entry.file_name().to_string_lossy().into_owned();
            let name = format!("{name}{file}");
            if path.is_dir() {
                if file != "tests" {
                    walk(&path, &format!("{name}/"), all);
                }
            } else if file.ends_with(".rs") {
                let text = std::fs::read_to_string(&path).expect("a source");
                all.push((name, text));
            }
        }
    }
    let mut all = Vec::new();
    walk(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        "",
        &mut all,
    );
    all
}

#[test]
fn a_new_quick_timer_has_a_reason() {
    let mut wrong = Vec::new();
    for (name, text) in sources() {
        let known = TIMERS.iter().find(|(known, ..)| *known == name);
        let (found, known) = (soon_timers(&text), known.map_or(0, |known| known.1));
        if found != known {
            wrong.push(format!("{name}: {found} quick timers, {known} in TIMERS"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Cursor Buddy glides to the pointer by himself; the window isn't drawn
/// with each of his steps.
#[test]
fn cursor_buddy_moves_alone() {
    let (mut app, _folder) = moving();
    app.layout.prefs.cursor_buddy = Some(true);
    let _ = app.sync();
    let mut guard = Guard::new();
    let layers = iced::widget::Stack::with_children(crate::fun::overlays(&app));
    let view: Element<'_, Message> = layers.into();
    let size = Size::new(800.0, 600.0);
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut guard.renderer);
    let start = Instant::now();
    guard.cursor = mouse::Cursor::Available(Point::new(100.0, 100.0));
    guard.whole(&mut ui, start);
    guard.cursor = mouse::Cursor::Available(Point::new(700.0, 500.0));
    let redrawn = guard.whole(&mut ui, start + STEP);
    assert_eq!(redrawn.restless(start + STEP), None);
    for step in 2..20 {
        let frame = pictures::frame(guard.kit.id(), start + STEP * step);
        let moves = matches!(frame, Frame::Pictures { changed: true, .. });
        assert!(moves, "step {step}: {frame:?}; {}", guard.who());
    }
}

/// The guard sees what it's for: a widget that moves with the whole window.
#[test]
fn a_widget_that_moves_with_the_whole_window_is_caught() {
    let moves = crate::widgets::gauge(Duration::from_millis(16), |_, _| {});
    let view: Element<'_, Message> = Element::from(moves.height(10));
    let mut guard = Guard::new();
    let size = Size::new(200.0, 50.0);
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut guard.renderer);
    let now = Instant::now();
    let redrawn = guard.whole(&mut ui, now);
    let why = redrawn.restless(now).expect("caught");
    assert!(why.contains("whole window"), "{why}");
    let who = guard.who();
    assert!(who.contains("live.rs"), "{who}");
}
