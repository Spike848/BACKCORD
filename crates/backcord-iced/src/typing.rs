//! Who else is typing, just above the composer in the room the last
//! message leaves under it: three dots under the avatars that rise and
//! brighten in turn, and "Sam is typing..." in line with the messages'
//! text, whose brightness breathes gently between half and full. The dots
//! move and the words breathe inside their own widgets on the window's
//! redraws, at each of the screen's frames, so they cost no message and no
//! rebuild of the view; with the GPU no other widget is updated or drawn
//! for them (`widgets::parts`), and the CPU draws only their few pixels
//! again. While
//! moving pictures don't play (`pictures::plays`) the dots stand level, the
//! words hold still, and neither asks for frames.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use backcord_core::chat::TypingAnimation;
use backcord_core::emoji::table as emojis;
use iced::{
    Alignment, Color, Element, Length, Padding, Rectangle, Size, Theme,
    advanced::{
        Layout, Widget,
        image::{self as raster, Handle},
        layout, mouse, renderer,
        widget::{Tree, tree},
    },
    widget::{container, row},
    window,
};
use iced_wgpu::swap::Shape;

use crate::{
    app::Message,
    fonts::MEDIUM,
    swaps::{Source, Step},
    widgets::{
        At, Hooks, Inner, Wrap,
        parts::{self, Painted},
    },
};

type Renderer = iced::Renderer;

/// The line's height, and the dots' box under the avatars.
const LINE: f32 = 20.0;
const DOTS: f32 = 32.0;
/// How long a wave of the dots, and of a custom indicator's emojis, takes.
const DOTS_WAVE: Duration = Duration::from_millis(1200);
const EMOJIS_WAVE: Duration = Duration::from_millis(1000);

/// Three dots in a row, rising in turn while `plays`, at `scale` of the
/// typing line's.
#[derive(Clone, Copy)]
struct Dots {
    ink: Color,
    plays: bool,
    scale: f32,
}

/// The time of the frame being drawn, the same for all that's in it.
#[derive(Default)]
struct Drawn(Option<Instant>);

impl Drawn {
    /// How far round a wave of `turn` it is, in degrees, on the clock all
    /// waves share: a line made again goes on from where it was.
    fn degrees(&self, turn: Duration) -> f32 {
        let now = self.0.unwrap_or_else(Instant::now);
        degrees(crate::video::loop_time(now), turn)
    }
}

impl Dots {
    /// The three of them in `bounds`, `turned` degrees round their wave.
    fn shapes(self, bounds: Rectangle, turned: f32) -> Vec<Shape> {
        let scale = self.scale;
        let dot = |dot: u8| {
            let dot = f32::from(dot);
            let wave = if self.plays {
                (turned - dot * 70.0).to_radians().sin()
            } else {
                0.0
            };
            let at = Rectangle::new(
                iced::Point::new(
                    bounds.x + (4.0 + dot * 9.0) * scale,
                    bounds.y + ((LINE - 6.0) / 2.0 - 1.5 * wave) * scale,
                ),
                Size::new(6.0 * scale, 6.0 * scale),
            );
            let quad = renderer::Quad {
                bounds: at,
                border: iced::Border::default().rounded(3.0 * scale),
                // Between the pixels too, or the wave, 3 px tall, would
                // go up in steps.
                snap: false,
                ..Default::default()
            };
            let ink = Color {
                a: self.ink.a * (0.6 + 0.4 * wave),
                ..self.ink
            };
            Shape::Quad(quad, ink.into())
        };
        (0..3).map(dot).collect()
    }
}

/// The state of [`Dots`] and of [`Emojis`].
#[derive(Default)]
struct Dotted {
    drawn: Drawn,
    key: parts::Key,
}

/// How far round a wave of `turn` is after `gone`, in degrees: as exact
/// after days as at first.
fn degrees(gone: Duration, turn: Duration) -> f32 {
    let into = gone.as_micros() % turn.as_micros().max(1);
    into as f32 / turn.as_micros().max(1) as f32 * 360.0
}

impl Widget<Message, Theme, Renderer> for Dots {
    fn size(&self) -> Size<Length> {
        Size::new(
            Length::Fixed(DOTS * self.scale),
            Length::Fixed(LINE * self.scale),
        )
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Dotted>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Dotted::default())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(DOTS * self.scale, LINE * self.scale))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let iced::Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<Dotted>();
        state.drawn.0 = Some(*now);
        // Rows built in the margin around the viewport don't move.
        if self.plays && layout.bounds().intersects(viewport) {
            parts::asks(&state.key, shell, *now, crate::video::next_frame(*now));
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
        let state = tree.state.downcast_ref::<Dotted>();
        let (dots, bounds) = (*self, layout.bounds());
        let shapes = dots.shapes(bounds, state.drawn.degrees(DOTS_WAVE));
        parts::draw(&state.key, renderer, shapes, || {
            Rc::new(move |now| Painted {
                shapes: dots.shapes(bounds, degrees(crate::video::loop_time(now), DOTS_WAVE)),
                due: parts::due(now, crate::video::next_frame(now)),
            })
        });
    }
}

impl<'a> From<Dots> for Element<'a, Message> {
    fn from(dots: Dots) -> Self {
        Element::new(dots)
    }
}

/// A custom typing indicator's three emojis, in place of the dots, moving
/// as their owner chose (Discord's Pulse, Ring or Wave) while `plays`, an
/// animated one playing too.
pub(crate) struct Emojis<'a> {
    pictures: Vec<EmojiFace<'a>>,
    animation: TypingAnimation,
    plays: bool,
}

/// One of them: its picture, once it has come, or its frames.
pub(crate) enum EmojiFace<'a> {
    Still(Option<Handle>),
    Moving(crate::animated::Animated<'a>),
}

impl<'a> EmojiFace<'a> {
    /// `emoji` drawn `size` across.
    pub(crate) fn new(
        ctx: crate::ctx::Ctx<'a>,
        emoji: &backcord_core::chat::TypingEmoji,
        size: u32,
    ) -> Self {
        use backcord_core::chat::TypingEmoji;
        match emoji {
            TypingEmoji::Unicode(text) => EmojiFace::Still(
                emojis::get(text).and_then(|emoji| ctx.emoji_picture(emoji.as_str(), size)),
            ),
            TypingEmoji::Custom { id, animated } => {
                let url = backcord_core::discord::custom_emoji_picture(id, *animated);
                let url = url.as_deref().unwrap_or_default();
                match ctx.playing_emoji(url, size, &ctx.pictures.players) {
                    Some(moving) => EmojiFace::Moving(moving),
                    None => EmojiFace::Still(ctx.picture(url, size, size, false)),
                }
            }
        }
    }

    /// It alone, `side` across, as it was made: empty until its picture
    /// comes.
    pub(crate) fn view(self, side: f32) -> Element<'a, Message> {
        match self {
            EmojiFace::Moving(moving) => moving.into(),
            EmojiFace::Still(Some(picture)) => crate::widgets::Pic::square(picture, side).into(),
            EmojiFace::Still(None) => iced::widget::Space::new().width(side).height(side).into(),
        }
    }
}

/// An emoji's side in the typing line, and the room between two.
const EMOJI: f32 = 16.0;
const EMOJI_GAP: f32 = 2.0;

impl<'a> Emojis<'a> {
    /// The three emojis moving as `animation` says: the typing line and
    /// the profile editor's previews of it draw them so.
    pub(crate) fn new(
        ctx: crate::ctx::Ctx<'a>,
        emojis: &[backcord_core::chat::TypingEmoji],
        animation: TypingAnimation,
    ) -> Self {
        let size = (EMOJI * 2.0) as u32;
        Emojis {
            pictures: emojis
                .iter()
                .map(|emoji| EmojiFace::new(ctx, emoji, size))
                .collect(),
            animation,
            plays: ctx.plays,
        }
    }

    fn width(&self) -> f32 {
        let count = self.pictures.len() as f32;
        count * EMOJI + (count - 1.0).max(0.0) * EMOJI_GAP
    }
}

impl Widget<Message, Theme, Renderer> for Emojis<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.width()), Length::Fixed(LINE))
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Dotted>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Dotted::default())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(self.width(), LINE))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let iced::Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<Dotted>();
        state.drawn.0 = Some(*now);
        if !self.plays || !layout.bounds().intersects(viewport) {
            return;
        }
        // They're painted alone, the animated ones' frames with their wave.
        let mut next = wave_due(self.animation, *now);
        for picture in &self.pictures {
            if let EmojiFace::Moving(moving) = picture {
                next = sooner(next, moving.step(layout.position(), viewport, *now));
            }
        }
        if let Some(due) = next {
            parts::asks(&state.key, shell, *now, window::RedrawRequest::At(due));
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
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<Dotted>();
        let turned = if self.plays {
            state.drawn.degrees(EMOJIS_WAVE)
        } else {
            0.0
        };
        let faces: Vec<Option<Handle>> = self
            .pictures
            .iter()
            .map(|picture| match picture {
                EmojiFace::Still(picture) => picture.clone(),
                EmojiFace::Moving(moving) => moving.frame(),
            })
            .collect();
        let (animation, bounds, clip) = (self.animation, layout.bounds(), *viewport);
        let shapes = emojis_at(&faces, animation, bounds, clip, turned);
        parts::draw(&state.key, renderer, shapes, || {
            let frames: Vec<Option<Rc<dyn Source>>> = self
                .pictures
                .iter()
                .map(|picture| match picture {
                    EmojiFace::Still(_) => None,
                    EmojiFace::Moving(moving) => moving.frames(),
                })
                .collect();
            Rc::new(move |now| {
                let turned = degrees(crate::video::loop_time(now), EMOJIS_WAVE);
                let mut due = wave_due(animation, now);
                let mut faces = faces.clone();
                for (face, frames) in faces.iter_mut().zip(&frames) {
                    let Some(frames) = frames else {
                        continue;
                    };
                    match frames.step(now) {
                        Step::Next(next) => due = sooner(due, next),
                        Step::Whole => {
                            return Painted {
                                shapes: Vec::new(),
                                due: None,
                            };
                        }
                    }
                    if let Some(frame) = frames.shown() {
                        *face = Some(frame);
                    }
                }
                Painted {
                    shapes: emojis_at(&faces, animation, bounds, clip, turned),
                    due,
                }
            })
        });
    }
}

/// When emojis that move as `animation` says, drawn at `now`, are drawn
/// next; never for those that stand.
fn wave_due(animation: TypingAnimation, now: Instant) -> Option<Instant> {
    if animation == TypingAnimation::None {
        return None;
    }
    parts::due(now, crate::video::next_frame(now))
}

/// The earlier of the two, if either is.
fn sooner(one: Option<Instant>, other: Option<Instant>) -> Option<Instant> {
    one.into_iter().chain(other).min()
}

/// The emojis whose pictures are there, in `bounds` and shown within `clip`,
/// `turned` degrees round the wave they move by as `animation` says.
fn emojis_at(
    faces: &[Option<Handle>],
    animation: TypingAnimation,
    bounds: Rectangle,
    clip: Rectangle,
    turned: f32,
) -> Vec<Shape> {
    let mut shapes = Vec::with_capacity(faces.len());
    for (at, face) in faces.iter().enumerate() {
        let Some(handle) = face.clone() else {
            continue;
        };
        // Each a little after the one before, as Discord's stagger.
        let phase = (turned - at as f32 * 60.0).to_radians().sin();
        let (lift, grow, turn) = match animation {
            TypingAnimation::None => (0.0, 1.0, 0.0),
            TypingAnimation::Wave => (2.5 * phase, 1.0, 0.0),
            TypingAnimation::Pulse => (0.0, 1.0 + 0.12 * phase.max(0.0), 0.0),
            TypingAnimation::Ring => (0.0, 1.0, 0.25 * phase),
        };
        let side = EMOJI * grow;
        let centre = iced::Point::new(
            bounds.x + at as f32 * (EMOJI + EMOJI_GAP) + EMOJI / 2.0,
            bounds.y + LINE / 2.0 - lift,
        );
        let drawn = Rectangle::new(
            iced::Point::new(centre.x - side / 2.0, centre.y - side / 2.0),
            Size::new(side, side),
        );
        let image = raster::Image {
            handle,
            filter_method: raster::FilterMethod::Linear,
            rotation: iced::Radians(turn),
            border_radius: iced::border::Radius::default(),
            opacity: 1.0,
            snap: false,
        };
        shapes.push(Shape::Image(image, drawn, clip));
    }
    shapes
}

impl<'a> From<Emojis<'a>> for Element<'a, Message> {
    fn from(emojis: Emojis<'a>) -> Self {
        Element::new(emojis)
    }
}

/// The emojis of the custom typing indicator of the one typing alone in
/// the open conversation, as pictures, when it has its three.
fn style_emojis<'a>(ctx: &crate::ctx::Ctx<'a>) -> Option<Emojis<'a>> {
    let room = ctx.state.selected.as_ref()?;
    let style = ctx.state.typing_styles.get(room)?;
    let shown = style.shown_emojis();
    (!shown.is_empty()).then(|| Emojis::new(*ctx, shown, style.shown_animation()))
}

/// Round the words, while `plays`: a veil of the line's `ground` over them,
/// thickening and thinning, so they show at [`breath`] of their brightness.
struct Breathe {
    ground: Color,
    plays: bool,
}

/// When it began, and the time of the frame being drawn.
#[derive(Default)]
struct Breath {
    began: Option<Instant>,
    now: Option<Instant>,
    key: parts::Key,
}

/// The veil of `ground` over the words in `bounds`, `elapsed` into their
/// breathing.
fn veil(ground: Color, bounds: Rectangle, elapsed: Duration) -> Vec<Shape> {
    let quad = renderer::Quad {
        bounds,
        ..Default::default()
    };
    let veil = Color {
        a: ground.a * (1.0 - breath(elapsed)),
        ..ground
    };
    vec![Shape::Quad(quad, veil.into())]
}

/// How bright the words are `elapsed` into their breathing: between half
/// and full, a breath every 1.44 s.
fn breath(elapsed: Duration) -> f32 {
    let degrees = elapsed.as_secs_f32() * 1000.0 * 0.25;
    0.75 + 0.25 * degrees.to_radians().sin()
}

impl Hooks<Message> for Breathe {
    type State = Breath;

    fn update(
        &mut self,
        state: &mut Breath,
        event: &iced::Event,
        at: At,
        shell: &mut iced::advanced::Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        if self.plays
            && at.bounds.intersects(&at.viewport)
            && let iced::Event::Window(window::Event::RedrawRequested(now)) = event
        {
            state.began.get_or_insert(*now);
            state.now = Some(*now);
            parts::asks(&state.key, shell, *now, crate::video::next_frame(*now));
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &Breath,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        use iced::advanced::Renderer as _;
        child(renderer);
        let (true, Some(began), Some(now)) = (self.plays, state.began, state.now) else {
            return;
        };
        let (ground, bounds) = (self.ground, at.bounds);
        let shapes = veil(ground, bounds, now.duration_since(began));
        // A layer of its own, so the veil goes over the text: within one
        // layer, quads are drawn before text.
        renderer.with_layer(at.bounds, |renderer| {
            parts::draw(&state.key, renderer, shapes, || {
                Rc::new(move |now| Painted {
                    shapes: veil(ground, bounds, now.saturating_duration_since(began)),
                    due: parts::due(now, crate::video::next_frame(now)),
                })
            });
        });
    }
}

/// Whether someone else types in `room`, as the channel list shows with
/// [`list_dots`]: not while Silent Typing hides others' typing.
pub fn typing_in(ctx: &crate::ctx::Ctx<'_>, room: &str) -> bool {
    !ctx.layout.prefs.hide_others_typing.unwrap_or(false)
        && ctx
            .state
            .typing
            .get(room)
            .is_some_and(|names| !names.is_empty())
}

/// The small dots a channel's or a DM's row shows while someone else
/// types in it.
pub fn list_dots<'a>(ink: Color, plays: bool) -> Element<'a, Message> {
    Dots {
        ink,
        plays,
        scale: 0.7,
    }
    .into()
}

/// Who types, as a row's dots say it under the pointer.
pub fn who_types(names: &[String]) -> String {
    use backcord_iced_kit::i18n::{t, tr};
    match names {
        [] => String::new(),
        [one] => t(format!("{one} is typing...")),
        [one, two] => t(format!("{one} and {two} are typing...")),
        [one, two, three] => t(format!("{one}, {two} and {three} are typing...")),
        _ => tr("Several people are typing...").to_owned(),
    }
}

/// A channel's or DM's row's dots while someone else types in `room`,
/// with who in a tooltip; none while nobody does.
pub fn row_typing<'a>(
    ctx: &crate::ctx::Ctx<'a>,
    room: &str,
    ink: Color,
) -> Option<Element<'a, Message>> {
    if !typing_in(ctx, room) {
        return None;
    }
    let names = ctx.state.typing.get(room)?;
    let theme = ctx.look.theme;
    Some(
        iced::widget::tooltip(
            list_dots(ink, ctx.plays),
            crate::controls::tip(theme, who_types(names)),
            iced::widget::tooltip::Position::Top,
        )
        .gap(6)
        .into(),
    )
}

/// The typing line, or none while nobody else types.
pub fn view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    if ctx.layout.prefs.hide_others_typing.unwrap_or(false) {
        return None;
    }
    let line = ctx.state.typing_line();
    if line.is_empty() {
        return None;
    }
    let theme = ctx.look.theme;
    let chat = theme.chat;
    let words = container(
        crate::elide::elide(line)
            .size(14)
            .font(MEDIUM)
            .color(theme.text),
    )
    .width(Length::Shrink)
    .padding([0, 4])
    .height(LINE)
    .clip(true)
    .align_y(Alignment::Center)
    .style(move |_| crate::style::fill(chat));
    let words = Wrap::new(
        words,
        Breathe {
            ground: chat,
            plays: ctx.plays,
        },
    );
    // A custom typing indicator's emojis take the dots' place.
    let (lead, width): (Element<'a, Message>, f32) = match style_emojis(&ctx) {
        Some(emojis) => {
            let width = emojis.width();
            (emojis.into(), width)
        }
        None => (
            Dots {
                ink: theme.muted,
                plays: ctx.plays,
                scale: 1.0,
            }
            .into(),
            DOTS,
        ),
    };
    let dots = container(lead).style(move |_| crate::style::fill(chat));
    // The dots centred under the avatars' 72 px gutter, the words where
    // the messages' text starts.
    // Over the list: a card's video playing leaves it out.
    let line = container(crate::web_video::cover(
        row![dots, words].spacing((68.0 - 20.0 - width).max(6.0)),
    ))
    .padding(Padding::ZERO.left(20))
    .width(Length::Fill)
    .height(Length::Fill)
    .align_y(Alignment::End);
    let line = crate::widgets::come::appear(line, crate::widgets::come::How::Rise(6.0));
    let sinks = crate::widgets::ghost::Leave::Sink(6.0);
    Some(crate::widgets::ghost::leaves(line, "typing", 0, 0, sinks))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A custom indicator's emojis wave with nothing else of the window
    /// drawn, one whose picture hasn't come left out.
    #[test]
    fn still_emojis_wave_with_no_whole_frame() {
        crate::tests::install_fonts();
        use crate::widgets::parts::rehearsal::Rehearsal;

        let mut window = Rehearsal::default();
        let mut drawn = |animation| {
            let face =
                |come: bool| EmojiFace::Still(come.then(|| Handle::from_rgba(2, 2, vec![255; 16])));
            let emojis = Emojis {
                pictures: [true, false, true].map(face).into(),
                animation,
                plays: true,
            };
            let played = window.draws(emojis, Size::new(100.0, 40.0), None);
            assert_eq!(played.whole, window::RedrawRequest::Wait);
            played.parts.map(|due| {
                let after = due + Duration::from_millis(100);
                window.frame(after).expect("no whole frame")
            })
        };
        let moves = [
            TypingAnimation::Wave,
            TypingAnimation::Pulse,
            TypingAnimation::Ring,
        ];
        for animation in moves {
            let (new, next) = drawn(animation).expect("they move");
            assert!(new.iter().all(|shapes| shapes.len() == 2));
            assert!(next.is_some(), "they go on");
        }
        assert!(drawn(TypingAnimation::None).is_none());
    }

    /// Several animated emojis play, waving or standing, with nothing else of
    /// the window drawn.
    #[test]
    fn animated_emojis_play_with_no_whole_frame() {
        crate::tests::install_fonts();
        use iced::Point;

        use crate::{animated::Players, widgets::parts::rehearsal::Rehearsal};
        let gif = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/gifs/hello.gif"
        );
        let picture = |side: u32| {
            let gif = std::path::Path::new(gif);
            let picture = backcord_core::chat::decode_picture_at(gif, side, side);
            std::sync::Arc::new(picture.expect("decoded"))
        };
        let pictures = [picture(60), picture(40)];
        let size = Size::new(EMOJI, EMOJI);
        let within = Rectangle::with_size(Size::new(100.0, 40.0));
        for animation in [TypingAnimation::Wave, TypingAnimation::None] {
            let players = Players::default();
            players.begin();
            let moving = pictures.each_ref().map(|picture| {
                let at = Rectangle::with_size(size);
                players.animated(picture, size, at, true).forever()
            });
            players.end();
            // Each has its first frame, made on another thread.
            let started = Instant::now();
            while moving.iter().any(|moving| moving.frame().is_none()) {
                for moving in &moving {
                    let _ = moving.step(Point::ORIGIN, &within, Instant::now());
                }
                assert!(started.elapsed() < Duration::from_secs(5), "they came");
                std::thread::sleep(Duration::from_millis(5));
            }
            let emojis = Emojis {
                pictures: moving.map(EmojiFace::Moving).into(),
                animation,
                plays: true,
            };
            let mut window = Rehearsal::default();
            let drawn = window.draws(emojis, within.size(), None);
            assert_eq!(drawn.whole, window::RedrawRequest::Wait);
            assert!(drawn.parts.is_some(), "they ask for their next frame");
            let mut frames = [(); 2].map(|()| std::collections::HashSet::new());
            let started = Instant::now();
            while frames.iter().any(|seen| seen.len() < 3) {
                let (new, next) = window.frame(Instant::now()).expect("no whole frame");
                assert!(next.is_some(), "they go on");
                for shape in new.iter().flat_map(|shapes| shapes.iter().enumerate()) {
                    if let (at, Shape::Image(image, ..)) = shape {
                        frames[at].insert(image.handle.id());
                    }
                }
                assert!(started.elapsed() < Duration::from_secs(5), "each plays");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    #[test]
    fn a_wave_goes_round_evenly_however_long_it_has_run() {
        assert_eq!(degrees(Duration::ZERO, DOTS_WAVE), 0.0);
        assert_eq!(degrees(DOTS_WAVE / 4, DOTS_WAVE), 90.0);
        // A month in, each of a 240 Hz screen's frames is still a step on.
        let frame = Duration::from_micros(4166);
        let step = degrees(frame, DOTS_WAVE);
        let month = DOTS_WAVE * 2_000_000;
        for n in 1..200 {
            let before = degrees(month + frame * (n - 1), DOTS_WAVE);
            let after = degrees(month + frame * n, DOTS_WAVE);
            assert!((after - before - step).abs() < 0.01, "frame {n}");
        }
    }
}
