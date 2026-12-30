use super::*;

use crate::core::gradient::Linear;
use crate::core::image::{FilterMethod, Handle};
use crate::core::renderer::{Headless, Quad, Renderer as _};
use crate::core::text::{Paragraph as _, Renderer as _};
use crate::core::{
    self, Background, Border, Font, Pixels, Point, Shadow, Transformation,
    Vector,
};
use crate::graphics::text::Paragraph;
use crate::primitive::{self, Primitive, Renderer as _};
use crate::swap::{self, Shape};

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

const SEEN: Seen = Seen {
    size: Size::new(100, 80),
    scale: 1.0,
    ground: [0.0; 4],
    errors: 0,
};

/// The canvas comes once enough frames in a row changed little, takes each
/// whole that isn't its last one's next, and waits again after any other.
#[test]
fn the_canvas_is_drawn_on_while_little_changes() {
    let mut pace = Pace::default();
    assert_eq!(pace.next(SEEN, true, false), Way::Screen);
    assert_eq!(pace.next(SEEN, true, false), Way::Screen);
    assert_eq!(pace.next(SEEN, true, false), Way::Whole);
    assert_eq!(pace.next(SEEN, true, true), Way::Changed);
    assert_eq!(pace.next(SEEN, true, true), Way::Changed);
    // It went meanwhile.
    assert_eq!(pace.next(SEEN, true, false), Way::Whole);
    // Another size, scale or ground, or an error since.
    let larger = Seen { scale: 1.5, ..SEEN };
    assert_eq!(pace.next(larger, true, true), Way::Whole);
    let spoiled = Seen {
        errors: 1,
        ..larger
    };
    assert_eq!(pace.next(spoiled, true, true), Way::Whole);
    assert_eq!(pace.next(spoiled, true, true), Way::Changed);
    // Too much of it changed: the canvas doesn't have that frame.
    assert_eq!(pace.next(spoiled, false, true), Way::Screen);
    assert_eq!(pace.next(spoiled, true, true), Way::Whole);
    assert_eq!(pace.next(spoiled, true, true), Way::Changed);
}

/// A window whose pictures move is drawn anew on its canvas, once: the next
/// frame is drawn where it changes. One drawn anew over and over isn't.
#[test]
fn a_window_drawn_anew_now_and_then_keeps_to_its_canvas() {
    let mut pace = Pace::default();
    let ways = |pace: &mut Pace, anew: &[bool]| {
        anew.iter()
            .map(|anew| {
                if *anew {
                    pace.anew();
                }
                pace.next(SEEN, true, true)
            })
            .collect::<Vec<_>>()
    };
    let (screen, whole, changed) = (Way::Screen, Way::Whole, Way::Changed);
    assert_eq!(ways(&mut pace, &[false, false]), [whole, changed]);
    assert_eq!(ways(&mut pace, &[true, false]), [whole, changed]);
    assert_eq!(
        ways(&mut pace, &[true, true, true, false, false]),
        [whole, screen, screen, whole, changed]
    );
    // Without one, only frames that change little ask for it.
    pace.anew();
    assert_eq!(pace.next(SEEN, true, false), Way::Screen);
    assert_eq!(pace.next(SEEN, true, false), Way::Screen);
    assert_eq!(pace.next(SEEN, true, false), Way::Whole);
}

/// Something large that moves on every second frame of the screen, with small
/// things at each: one lone small frame isn't worth copying the window for,
/// more of them are.
#[test]
fn one_small_frame_between_large_ones_goes_to_the_screen() {
    let mut pace = Pace::default();
    let ways = |pace: &mut Pace, little: &[bool]| {
        little
            .iter()
            .map(|little| pace.next(SEEN, *little, true))
            .collect::<Vec<_>>()
    };
    let (screen, whole, changed) = (Way::Screen, Way::Whole, Way::Changed);
    // Until it's seen that no more than one comes.
    assert_eq!(ways(&mut pace, &[true, false]), [whole, screen]);
    assert_eq!(
        ways(&mut pace, &[true, false, true, false, false]),
        [screen; 5]
    );
    // More follow now: it's drawn on again, and at once the next time.
    assert_eq!(
        ways(&mut pace, &[true, true, true, false, true, true]),
        [screen, whole, changed, screen, whole, changed]
    );
}

/// Frames that change little but come seldom (a clock's, each quarter of a
/// minute) ask for no canvas, however many follow.
#[test]
fn frames_far_apart_bring_no_canvas() {
    let mut pace = Pace::default();
    for _ in 0..FIRST * 3 {
        pace.after(KEPT);
        assert_eq!(pace.next(SEEN, true, false), Way::Screen);
    }
    let ways: Vec<_> = (0..FIRST)
        .map(|_| {
            pace.after(KEPT / 3);
            pace.next(SEEN, true, false)
        })
        .collect();
    assert_eq!(ways.last(), Some(&Way::Whole), "each second it's worth it");
}

/// A caret that blinks in a window otherwise still asks for no canvas,
/// however long it does; one that's there for what moves is drawn on, and
/// what else changes as seldom, a clock's words, is worth one.
#[test]
fn a_caret_alone_asks_for_no_canvas() {
    let blink = Duration::from_millis(500);
    for (scale, caret) in [(1.0, 162), (1.5, 292), (2.0, 459)] {
        let mut pace = Pace::default();
        let seen = Seen { scale, ..SEEN };
        for _ in 0..FIRST * 20 {
            assert!(pace.blinks(blink, caret, scale));
            assert_eq!(pace.blink(seen, false), Way::Screen);
        }
        // The first frames of what moves aren't hurried by it.
        assert_eq!(pace.next(seen, true, false), Way::Screen);
    }
    let mut pace = Pace::default();
    assert!(!pace.blinks(blink, 595, 1.0), "a clock's words");
    let frame = Duration::from_millis(33);
    assert!(!pace.blinks(frame, 162, 1.0), "something else moves");
    assert_eq!(pace.next(SEEN, true, true), Way::Whole);
    assert_eq!(pace.blink(SEEN, true), Way::Changed);
    pace.anew();
    assert!(!pace.blinks(blink, 0, 1.0), "drawn anew");
}

fn window(width: u32, height: u32) -> Damage {
    Damage::new(&Viewport::with_physical_size(Size::new(width, height), 1.0))
}

/// The places are few and have every pixel that changed.
#[test]
fn the_places_have_all_that_changed() {
    let mut random = Random(7);
    for _ in 0..200 {
        let mut damage = window(2000, 1000);
        let changed: Vec<Rectangle> = (0..random.up_to(60))
            .map(|_| {
                Rectangle::new(
                    Point::new(
                        random.at(-50.0, 2050.0),
                        random.at(-50.0, 1050.0),
                    ),
                    Size::new(random.at(0.0, 60.0), random.at(0.0, 60.0)),
                )
            })
            .collect();
        for place in &changed {
            damage.add(*place);
        }
        assert!(damage.places.len() <= PLACES);
        let window = Rectangle::with_size(Size::new(2000.0, 1000.0));
        for place in changed {
            let Some(seen) = place.intersection(&window) else {
                continue;
            };
            assert!(
                damage.places.iter().any(|place| {
                    seen.is_within(&Rectangle::<f32>::from(*place))
                }),
                "{seen:?} in {:?}",
                damage.places
            );
        }
        for place in &damage.places {
            assert!(place.x + place.width <= 2000);
            assert!(place.y + place.height <= 1000);
        }
    }
}

/// Avatars down a list are one place, one far from them another, and more
/// than a third of the window isn't little.
#[test]
fn near_places_are_drawn_as_one() {
    let mut damage = window(1500, 1000);
    let at =
        |x, y, side| Rectangle::new(Point::new(x, y), Size::new(side, side));
    for row in 0..6 {
        damage.add(at(1300.0, 100.0 + 44.0 * row as f32, 32.0));
    }
    damage.add(at(80.0, 300.0, 40.0));
    assert_eq!(damage.places.len(), 2);
    assert!(damage.little());
    damage.add(at(200.0, 100.0, 760.0));
    assert!(!damage.little());
    assert!(window(1500, 1000).little(), "nothing changed");
}

/// Numbers that look random, the same each time.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mixed =
            (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    fn up_to(&mut self, most: u64) -> u64 {
        self.next() % most
    }

    fn at(&mut self, from: f32, to: f32) -> f32 {
        from + (self.up_to(10_000) as f32 / 10_000.0) * (to - from)
    }

    fn one_in(&mut self, many: u64) -> bool {
        self.up_to(many) == 0
    }

    fn color(&mut self) -> Color {
        let mut part = || self.at(0.0, 1.0);
        Color::from_rgba(part(), part(), part(), part())
    }

    fn picture(&mut self) -> Handle {
        let (width, height) =
            (4 + self.up_to(30) as u32, 4 + self.up_to(30) as u32);
        let pixels: Vec<u8> = (0..width * height)
            .flat_map(|_| self.next().to_le_bytes()[..4].to_vec())
            .collect();
        Handle::from_rgba(width, height, pixels)
    }
}

/// A shader's own box, of a colour that changes with no frame drawn anew.
#[derive(Debug, Clone)]
struct Blinks(Arc<AtomicU32>);

struct Blinking(Ground);

impl primitive::Pipeline for Blinking {
    fn new(
        device: &wgpu::Device,
        _queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        Self(Ground::new(device, format))
    }
}

impl Primitive for Blinks {
    type Pipeline = Blinking;

    fn prepare(
        &self,
        pipeline: &mut Blinking,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        _bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
        let shade = self.0.load(Ordering::Relaxed) as f32 / 255.0;
        pipeline.0.set(queue, [shade, 0.5, 1.0 - shade, 1.0]);
    }

    fn draw(
        &self,
        pipeline: &Blinking,
        pass: &mut wgpu::RenderPass<'_>,
    ) -> bool {
        pipeline.0.fill(pass);
        true
    }
}

/// One thing drawn.
enum Thing {
    Box(Quad, Background),
    /// Which moving picture it shows, and how.
    Moves(usize, core::Image, Rectangle, Rectangle),
    /// Which moving part.
    Part(usize),
    Words(Paragraph, Point, Color),
    Blinks(Rectangle),
    Fade(f32),
    Layer(Rectangle),
    LayerEnds,
    Turn(Transformation),
    TurnEnds,
}

/// A window with things that move.
struct Scene {
    things: Vec<Thing>,
    pictures: Vec<Handle>,
    parts: Vec<Arc<[Shape]>>,
    blinks: Arc<AtomicU32>,
    ground: Color,
}

const WINDOW: Size = Size::new(360.0, 240.0);

fn place(random: &mut Random, most: f32) -> Rectangle {
    Rectangle::new(
        Point::new(
            random.at(-20.0, WINDOW.width),
            random.at(-20.0, WINDOW.height),
        ),
        Size::new(random.at(1.0, most), random.at(1.0, most)),
    )
}

fn letters(content: &str, size: f32) -> Paragraph {
    Paragraph::with_text(core::Text {
        content,
        bounds: Size::new(200.0, 40.0),
        size: Pixels(size),
        line_height: core::text::LineHeight::default(),
        font: Font::DEFAULT,
        align_x: core::text::Alignment::Default,
        align_y: core::alignment::Vertical::Top,
        shaping: core::text::Shaping::Basic,
        wrapping: core::text::Wrapping::None,
    })
}

fn boxed(random: &mut Random, most: f32) -> Quad {
    Quad {
        bounds: place(random, most),
        border: Border {
            color: random.color(),
            width: if random.one_in(2) {
                random.at(0.0, 3.0)
            } else {
                0.0
            },
            radius: random.at(0.0, 12.0).into(),
        },
        shadow: if random.one_in(3) {
            Shadow {
                color: random.color(),
                offset: Vector::new(random.at(-6.0, 6.0), random.at(-6.0, 6.0)),
                blur_radius: random.at(0.0, 10.0),
            }
        } else {
            Shadow::default()
        },
        snap: random.one_in(2),
    }
}

fn blend(random: &mut Random) -> Background {
    let blend = Linear::new(random.at(0.0, 6.0))
        .add_stop(0.0, random.color())
        .add_stop(random.at(0.2, 1.0), random.color());
    Background::Gradient(blend.into())
}

fn pictured(random: &mut Random, handle: Handle) -> core::Image {
    core::Image {
        handle,
        filter_method: if random.one_in(2) {
            FilterMethod::Nearest
        } else {
            FilterMethod::Linear
        },
        rotation: if random.one_in(3) {
            random.at(0.0, 6.0).into()
        } else {
            0.0.into()
        },
        border_radius: random.at(0.0, 15.0).into(),
        opacity: random.at(0.2, 1.0),
        snap: random.one_in(2),
    }
}

/// A moving part's next shapes: as many, of the same kinds.
fn part(random: &mut Random) -> Arc<[Shape]> {
    let at = place(random, 40.0);
    let near = |random: &mut Random| Quad {
        bounds: Rectangle {
            x: at.x + random.at(0.0, 20.0),
            y: at.y + random.at(0.0, 20.0),
            ..at
        },
        ..boxed(random, 1.0)
    };
    let picture = random.picture();
    let words = format!("{} gjpqy", random.up_to(1000));
    let words = crate::ghost::Held::new(&letters(&words, random.at(9.0, 22.0)));
    let ink = if random.one_in(3) {
        Color::TRANSPARENT
    } else {
        random.color()
    };
    Arc::new([
        Shape::Quad(near(random), ink.into()),
        Shape::Image(pictured(random, picture), at, at),
        Shape::Quad(near(random), blend(random)),
        Shape::Quad(near(random), random.color().into()),
        Shape::Text(
            words,
            at.position(),
            random.color(),
            Rectangle::with_size(WINDOW),
        ),
    ])
}

impl Scene {
    fn new(random: &mut Random, blinks: bool) -> Self {
        let pictures: Vec<_> =
            (0..1 + random.up_to(4)).map(|_| random.picture()).collect();
        let parts: Vec<_> =
            (0..random.up_to(3)).map(|_| part(random)).collect();
        let mut things = vec![Thing::Box(
            Quad {
                bounds: Rectangle::with_size(Size::new(200.0, 240.0)),
                ..Quad::default()
            },
            random.color().into(),
        )];
        let mut open = Vec::new();
        let mut shown = 0;
        for _ in 0..12 + random.up_to(30) {
            match random.up_to(12) {
                0..=2 => {
                    let ink = random.color().into();
                    things.push(Thing::Box(boxed(random, 120.0), ink));
                }
                3 => {
                    let ink = blend(random);
                    things.push(Thing::Box(boxed(random, 90.0), ink));
                }
                4..=6 => {
                    let which = random.up_to(pictures.len() as u64) as usize;
                    let bounds = place(random, 50.0);
                    let clip = if random.one_in(2) {
                        bounds
                    } else {
                        Rectangle {
                            x: bounds.x + random.at(-5.0, 10.0),
                            y: bounds.y + random.at(-5.0, 10.0),
                            ..bounds
                        }
                    };
                    let image = pictured(random, pictures[which].clone());
                    things.push(Thing::Moves(which, image, bounds, clip));
                }
                7 if shown < parts.len() => {
                    things.push(Thing::Part(shown));
                    shown += 1;
                }
                8 => {
                    let words = letters("Words gjpqy", random.at(9.0, 22.0));
                    let at = place(random, 1.0).position();
                    things.push(Thing::Words(words, at, random.color()));
                }
                9 => {
                    things.push(Thing::Fade(random.at(0.2, 1.0)));
                }
                10 => {
                    if random.one_in(2) {
                        things.push(Thing::Layer(place(random, 200.0)));
                        open.push(Thing::LayerEnds);
                    } else {
                        things.push(Thing::Turn(
                            Transformation::translate(
                                random.at(-20.0, 20.0),
                                random.at(-20.0, 20.0),
                            ) * Transformation::scale(random.at(0.7, 1.3)),
                        ));
                        open.push(Thing::TurnEnds);
                    }
                }
                _ => things.extend(open.pop()),
            }
        }
        while let Some(end) = open.pop() {
            things.push(end);
        }
        things.push(Thing::Fade(1.0));
        if blinks {
            things.push(Thing::Blinks(place(random, 40.0)));
        }
        Self {
            things,
            pictures,
            parts,
            blinks: Arc::new(AtomicU32::new(0)),
            ground: if random.one_in(2) {
                Color::from_rgb8(30, 31, 34)
            } else {
                random.color()
            },
        }
    }

    /// Draws all of it; the numbers of its parts.
    fn draw(&self, renderer: &mut Renderer) -> Vec<(usize, u64)> {
        let mut numbers = Vec::new();
        renderer.reset(Rectangle::with_size(WINDOW));
        for thing in &self.things {
            match thing {
                Thing::Box(quad, background) => {
                    renderer.fill_quad(*quad, *background);
                }
                Thing::Moves(which, image, bounds, clip) => {
                    use crate::core::image::Renderer as _;
                    let image = core::Image {
                        handle: self.pictures[*which].clone(),
                        ..image.clone()
                    };
                    renderer.draw_image(image, *bounds, *clip);
                }
                Thing::Part(which) => {
                    let number = swap::draw_part(renderer, &self.parts[*which]);
                    numbers.push((*which, number));
                }
                Thing::Words(words, at, color) => renderer.fill_paragraph(
                    words,
                    *at,
                    *color,
                    Rectangle::with_size(WINDOW),
                ),
                Thing::Blinks(bounds) => {
                    renderer
                        .draw_primitive(*bounds, Blinks(self.blinks.clone()));
                }
                Thing::Fade(fade) => crate::set_fade(*fade),
                Thing::Layer(bounds) => renderer.start_layer(*bounds),
                Thing::LayerEnds => renderer.end_layer(),
                Thing::Turn(turn) => renderer.start_transformation(*turn),
                Thing::TurnEnds => renderer.end_transformation(),
            }
        }
        numbers
    }

    /// Some of what moves moves on, for the window to be told.
    fn moves(&mut self, random: &mut Random, numbers: &[(usize, u64)]) {
        let mut next = HashMap::new();
        for picture in &mut self.pictures {
            if random.one_in(2) {
                let new = random.picture();
                let _ = next.insert(picture.id(), new.clone());
                *picture = new;
            }
        }
        swap::next(next);
        let mut parts = Vec::new();
        for (which, number) in numbers {
            if random.one_in(2) {
                self.parts[*which] = part(random);
                parts.push((*number, self.parts[*which].clone()));
            }
        }
        swap::next_parts(parts);
        self.blinks
            .store(random.up_to(256) as u32, Ordering::Relaxed);
    }
}

fn ready<T>(future: impl Future<Output = T>) -> T {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(done) = future.as_mut().poll(&mut context)
        {
            return done;
        }
        std::thread::yield_now();
    }
}

fn renderer(canvas: bool) -> Renderer {
    crate::set_enabled(true);
    DRAWN.set(Drawn::default());
    let mut renderer = ready(<Renderer as Headless>::new(
        Font::DEFAULT,
        Pixels(14.0),
        None,
    ))
    .expect("a graphics card");
    renderer.canvas = canvas.then(Canvas::default);
    renderer.image = crate::image::State::new(canvas);
    if let Some(canvas) = &renderer.canvas {
        lock(&canvas.held).ground = Some(Arc::new(Ground::new(
            &renderer.engine.device,
            renderer.engine.format,
        )));
    }
    renderer
}

/// Presents `renderer`'s frame on a screen's texture that held something
/// else; its pixels. The canvas it asked for is there once this is done.
fn presented(renderer: &mut Renderer, scale: f32, ground: Color) -> Vec<u8> {
    let screen = Screen::of(scale);
    let pixels = screen.present(renderer, ground);
    settle(renderer);
    pixels
}

/// Waits for the canvas that's being made.
fn settle(renderer: &Renderer) {
    while renderer
        .canvas
        .as_ref()
        .is_some_and(|canvas| lock(&canvas.held).asked.is_some())
    {
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// What a frame is presented on.
#[derive(Clone, Copy)]
struct Screen {
    size: Size<u32>,
    scale: f32,
    usage: wgpu::TextureUsages,
}

impl Screen {
    fn of(scale: f32) -> Self {
        Self {
            size: Size::new(
                (WINDOW.width * scale) as u32,
                (WINDOW.height * scale) as u32,
            ),
            scale,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
        }
    }

    /// With all its letters, as the first frame after a rest has: one that
    /// follows another at once may leave some it never drew before for the
    /// next (`LETTERS_A_FRAME`), as many as the PC is slow, and then isn't
    /// to be compared with one drawn after it.
    fn present(self, renderer: &mut Renderer, ground: Color) -> Vec<u8> {
        renderer.presented = None;
        on_screen(renderer, self, ground)
    }
}

fn on_screen(
    renderer: &mut Renderer,
    Screen { size, scale, usage }: Screen,
    ground: Color,
) -> Vec<u8> {
    let (device, queue) = (
        renderer.engine.device.clone(),
        renderer.engine.queue.clone(),
    );
    let screen = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: extent(size),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: renderer.engine.format,
        usage,
        view_formats: &[],
    });
    let view = screen.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&Default::default());
    drop(pass(
        &mut encoder,
        &view,
        wgpu::LoadOp::Clear(wgpu::Color::RED),
    ));
    let _ = queue.submit([encoder.finish()]);

    let _ = renderer.present(
        Some(ground),
        renderer.engine.format,
        &view,
        &Viewport::with_physical_size(size, scale),
    );

    let row =
        (size.width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * size.height),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        screen.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        extent(size),
    );
    let _ = queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the pixels");
    let pixels = buffer.slice(..).get_mapped_range();
    pixels
        .chunks(row as usize)
        .flat_map(|line| line[..size.width as usize * 4].to_vec())
        .collect()
}

/// How the frames of this thread's window went since `renderer` made one.
fn drawn() -> Drawn {
    DRAWN.get()
}

/// Where two pictures of a window differ first.
fn differs(one: &[u8], other: &[u8], width: usize) -> Option<String> {
    let count = one
        .chunks(4)
        .zip(other.chunks(4))
        .filter(|(a, b)| a != b)
        .count();
    let at = one
        .chunks(4)
        .zip(other.chunks(4))
        .position(|(a, b)| a != b)?;
    Some(format!(
        "{count} pixels, the first at {}, {}: {:?} for {:?}",
        at % width,
        at / width,
        &one[at * 4..at * 4 + 4],
        &other[at * 4..at * 4 + 4],
    ))
}

/// The frame `renderer` showed last, drawn whole on the screen as without a
/// canvas, with nothing left out for being elsewhere: from the same layers, letters and pictures' places in its textures,
/// which another renderer's needn't be the same as.
fn whole(renderer: &mut Renderer, scale: f32, ground: Color) -> Vec<u8> {
    whole_on(renderer, Screen::of(scale), ground)
}

fn whole_on(renderer: &mut Renderer, on: Screen, ground: Color) -> Vec<u8> {
    let canvas = renderer.canvas.take();
    crate::layer::EVERYTHING.set(true);
    renderer.prepared = None;
    let pixels = on.present(renderer, ground);
    crate::layer::EVERYTHING.set(false);
    renderer.canvas = canvas;
    pixels
}

/// Windows of anything a widget draws, whose pictures, parts and shaders
/// move on: each frame drawn where it changed has the pixels of the same
/// frame drawn whole.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn a_frame_on_the_canvas_is_the_whole_frame() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut kept = renderer(true);
        let (mut changed, mut moved) = (0, 0);
        for seed in 0..100 {
            let mut random = Random(seed + (scale * 1000.0) as u64);
            let mut scene = Scene::new(&mut random, seed % 4 == 0);
            let numbers = scene.draw(&mut kept);
            let mut before = Vec::new();
            for frame in 0..14 {
                let last = drawn().changed;
                let shown = presented(&mut kept, scale, scene.ground);
                if frame > 0 && drawn().changed > last {
                    changed += 1;
                    moved += u32::from(shown != before);
                }
                let anew = whole(&mut kept, scale, scene.ground);
                let width = (WINDOW.width * scale) as usize;
                if let Some(differs) = differs(&shown, &anew, width) {
                    panic!(
                        "scale {scale}, scene {seed}, frame {frame}: {differs}"
                    );
                }
                before = shown;
                scene.moves(&mut random, &numbers);
            }
            // What the last frame was given goes with the window.
            swap::next(HashMap::new());
            swap::next_parts([]);
        }
        println!(
            "scale {scale}: {changed} of {} frames by places, {moved} of them \
             other than the last",
            100 * 14
        );
        assert!(moved > 200, "{moved} of {changed} at {scale}");
    }
}

/// Letters a frame had no time to make come in the next ones, over the
/// canvas's places too, though all they are told is that a picture moved.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn letters_left_out_of_a_frame_come_in_the_next() {
    use crate::core::image::Renderer as _;

    static LEFT_OUT: AtomicU32 = AtomicU32::new(0);
    crate::on_unfinished(|| {
        let _ = LEFT_OUT.fetch_add(1, Ordering::Relaxed);
    });
    let mut kept = renderer(true);
    let mut random = Random(13);
    let all: String = ('!'..='~').chain('\u{a1}'..='\u{17f}').collect();
    let clip = Rectangle::with_size(WINDOW);
    // Letters of a size not drawn before, all of them to be made.
    let shapes = |size: f32| -> Arc<[Shape]> {
        let words = crate::ghost::Held::new(&letters(&all, size));
        let at = Point::new(4.0, 60.0);
        Arc::new([Shape::Text(words, at, Color::WHITE, clip)])
    };
    let mut picture = random.picture();
    let at = Rectangle::new(Point::new(20.0, 70.0), Size::new(24.0, 24.0));
    kept.reset(clip);
    kept.draw_image(core::Image::new(&picture), at, at);
    let number = swap::draw_part(&mut kept, &shapes(20.0));
    for _ in 0..=FIRST {
        let _ = presented(&mut kept, 1.0, Color::BLACK);
    }
    let screen = Screen::of(1.0);
    let mut cut = 0;
    for round in 0..20 {
        let size = 20.5 + round as f32 * 0.5;
        swap::next_parts([(number, shapes(size))]);
        let start = Instant::now();
        let shown = loop {
            let _ = LEFT_OUT.swap(0, Ordering::Relaxed);
            // At once after the last, with no more time than the app's.
            let shown = on_screen(&mut kept, screen, Color::BLACK);
            if LEFT_OUT.load(Ordering::Relaxed) == 0 {
                break shown;
            }
            cut += 1;
            assert!(start.elapsed() < Duration::from_secs(20), "never all");
            let new = random.picture();
            swap::next(HashMap::from([(picture.id(), new.clone())]));
            picture = new;
        };
        let anew = whole(&mut kept, 1.0, Color::BLACK);
        let width = WINDOW.width as usize;
        if let Some(differs) = differs(&shown, &anew, width) {
            panic!("round {round}: {differs}");
        }
    }
    println!("{cut} frames without some letters, {:?}", drawn());
    assert!(cut > 0, "every frame had time for all its letters");
}

/// A picture that comes from its thread frames after it's drawn shows on the
/// canvas too, though nothing says it changed.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn a_picture_that_comes_late_is_drawn() {
    use crate::core::image::Renderer as _;

    let mut kept = renderer(true);
    let small = Random(3).picture();
    let at = Rectangle::new(Point::new(20.0, 20.0), Size::new(50.0, 50.0));
    kept.reset(Rectangle::with_size(WINDOW));
    kept.draw_image(core::Image::new(&small), at, at);
    while drawn().changed == 0 {
        let _ = presented(&mut kept, 1.0, Color::BLACK);
    }
    // One too large to be copied within the frame.
    let large = Handle::from_rgba(3841, 2161, vec![255; 3841 * 2161 * 4]);
    swap::next(HashMap::from([(small.id(), large)]));
    let middle = (45 * WINDOW.width as usize + 45) * 4;
    let start = Instant::now();
    let mut without = 0;
    while presented(&mut kept, 1.0, Color::BLACK)[middle] != 255 {
        without += 1;
        assert!(start.elapsed() < Duration::from_secs(20), "it never came");
    }
    assert!(without > 0, "it was there at once");
    assert_eq!(drawn().whole, 1);
    let shown = presented(&mut kept, 1.0, Color::BLACK);
    assert!(shown == whole(&mut kept, 1.0, Color::BLACK));
}

/// A still window's canvas goes, and comes back with what moves. A frame of
/// a picture that moved keeps it; one that changed nothing, long after the
/// last, is no more than a caret's blink (`Pace::blinks`), and doesn't.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn the_canvas_goes_when_nothing_moves() {
    use crate::core::image::Renderer as _;

    let mut kept = renderer(true);
    let holds = |renderer: &Renderer| {
        let canvas = renderer.canvas.as_ref().expect("a canvas");
        lock(&canvas.held).canvas.is_some()
    };
    let mut random = Random(5);
    let scene = Scene::new(&mut random, false);
    let _ = scene.draw(&mut kept);
    let picture = random.picture();
    let at = Rectangle::new(Point::new(20.0, 20.0), Size::new(50.0, 50.0));
    kept.draw_image(core::Image::new(&picture), at, at);
    let first = presented(&mut kept, 1.0, scene.ground);
    assert!(!holds(&kept), "one frame isn't worth it");
    for _ in 0..4 {
        assert!(presented(&mut kept, 1.0, scene.ground) == first);
    }
    assert!(holds(&kept));
    std::thread::sleep(KEPT / 2);
    swap::next(HashMap::from([(picture.id(), random.picture())]));
    let second = presented(&mut kept, 1.0, scene.ground);
    assert!(second != first, "the picture moved");
    std::thread::sleep(KEPT * 3 / 4);
    assert!(holds(&kept), "used since");
    let first = second;
    assert!(presented(&mut kept, 1.0, scene.ground) == first);
    std::thread::sleep(KEPT / 2);
    assert!(!holds(&kept), "that frame changed nothing");
    for _ in 0..FIRST {
        assert!(presented(&mut kept, 1.0, scene.ground) == first);
    }
    assert!(holds(&kept));
    kept.release();
    assert!(!holds(&kept), "a window that isn't shown has none");
}

/// Its shader is made beside the window, which goes without it until then.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn the_canvas_waits_for_its_shader() {
    let mut kept = renderer(true);
    kept.canvas = Some(Canvas::default());
    let mut random = Random(9);
    let scene = Scene::new(&mut random, false);
    let _ = scene.draw(&mut kept);
    let first = presented(&mut kept, 1.0, scene.ground);
    let start = Instant::now();
    while drawn().changed == 0 {
        let shown = Screen::of(1.0).present(&mut kept, scene.ground);
        assert!(shown == first);
        assert!(start.elapsed() < Duration::from_secs(20));
    }
    assert!(presented(&mut kept, 1.0, scene.ground) == first);
}

/// Two windows that share a device, each with its canvas, and whatever
/// happens to a window between two frames: another size, scale or colour, all
/// drawn anew, minimized and back, its picture taken, a frame that never
/// reached the screen. None shows anything but its own last frame.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn a_canvas_never_shows_what_was() {
    let first = renderer(true);
    let mut second =
        Renderer::new(first.engine.clone(), Font::DEFAULT, Pixels(14.0));
    second.canvas = Some(Canvas::default());
    second.image = crate::image::State::new(true);
    let mut windows = [first, second];
    let mut random = Random(11);
    let mut scenes = [0, 1].map(|which| Scene::new(&mut random, which == 1));
    let mut numbers = [0, 1].map(|at| scenes[at].draw(&mut windows[at]));
    let mut screens = [Screen::of(1.0), Screen::of(1.25)];
    let mut happened = [0; 7];
    for frame in 0..900 {
        let at = random.up_to(2) as usize;
        let window = &mut windows[at];
        let mut draws = false;
        // Mostly nothing does, for the canvas to come.
        let what = random.up_to(60) as usize;
        match what {
            0 => {
                let size = &mut screens[at].size;
                size.width = 150 + random.up_to(400) as u32;
                size.height = 150 + random.up_to(400) as u32;
                draws = random.one_in(2);
            }
            1 => {
                screens[at].scale =
                    [1.0, 1.25, 1.5, 2.0][random.up_to(4) as usize];
                draws = random.one_in(2);
            }
            2 => {
                scenes[at].ground = random.color();
                draws = random.one_in(2);
            }
            3 => draws = true,
            4 => {
                window.release();
                draws = true;
            }
            5 => {
                let Screen { size, scale, .. } = screens[at];
                let viewport = Viewport::with_physical_size(size, scale);
                let _ = window.screenshot(&viewport, Color::BLACK);
            }
            6 => {
                // Drawn whole after it, as the window is told to be.
                scenes[at].moves(&mut random, &numbers[at]);
                swap::forget();
                draws = true;
            }
            _ => {}
        }
        if let Some(count) = happened.get_mut(what) {
            *count += 1;
        }
        if draws {
            numbers[at] = scenes[at].draw(window);
        } else {
            scenes[at].moves(&mut random, &numbers[at]);
        }
        let shown = screens[at].present(window, scenes[at].ground);
        settle(window);
        let anew = whole_on(window, screens[at], scenes[at].ground);
        let width = screens[at].size.width as usize;
        if let Some(differs) = differs(&shown, &anew, width) {
            panic!("frame {frame}, window {at}, after {what}: {differs}");
        }
    }
    println!("{happened:?}, {:?}", drawn());
    assert!(happened.iter().all(|times| *times > 3), "{happened:?}");
    assert!(drawn().changed > 200, "{:?}", drawn());
}

/// A list's letters, drawn where they were scrolled to rather than where they
/// were prepared, are all there under what moves over them.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn letters_scrolled_are_drawn_where_they_are() {
    use crate::core::image::Renderer as _;

    let mut kept = renderer(true);
    let mut random = Random(21);
    let words: Vec<Paragraph> = (0..40)
        .map(|row| {
            let lines = if row % 7 == 3 { 14 } else { 1 };
            letters(&vec!["Some words"; lines].join("\n"), 14.0)
        })
        .collect();
    let list = Rectangle::new(Point::new(20.0, 30.0), Size::new(200.0, 160.0));
    let mut picture = random.picture();
    let mut offset = 0.0_f32;
    let (mut scrolled, mut moved) = (0, 0);
    for frame in 0..400 {
        let scrolls = frame % 10 < 5;
        if scrolls {
            offset = (offset + random.up_to(31) as f32 - 9.0).max(0.0);
            let at = Rectangle::new(
                Point::new(random.at(0.0, 180.0), random.at(0.0, 180.0)),
                Size::new(24.0, 24.0),
            );
            kept.reset(Rectangle::with_size(WINDOW));
            kept.start_layer(list);
            kept.start_transformation(Transformation::translate(0.0, -offset));
            let view = Rectangle {
                y: list.y + offset,
                ..list
            };
            let mut y = list.y;
            for words in &words {
                let height = words.min_bounds().height.ceil();
                if y < view.y + view.height && y + height > view.y {
                    let at = Point::new(28.0, y);
                    kept.fill_paragraph(words, at, Color::WHITE, view);
                }
                y += height;
            }
            kept.end_transformation();
            kept.end_layer();
            kept.start_layer(at);
            kept.draw_image(core::Image::new(&picture), at, at);
            kept.end_layer();
        } else {
            let new = random.picture();
            swap::next(HashMap::from([(picture.id(), new.clone())]));
            picture = new;
        }
        let shown = presented(&mut kept, 1.0, Color::BLACK);
        // Only once it rests: drawn twice, its letters are prepared again.
        if scrolls {
            scrolled += u32::from(kept.text.moved());
            continue;
        }
        moved += u32::from(kept.text.moved());
        let anew = whole(&mut kept, 1.0, Color::BLACK);
        if let Some(differs) = differs(&shown, &anew, WINDOW.width as usize) {
            panic!("frame {frame}, scrolled to {offset}: {differs}");
        }
    }
    println!("{:?}, {moved} moved, {scrolled} as it scrolled", drawn());
    assert!(moved > 100, "{moved}");
    assert!(drawn().changed > 100, "{:?}", drawn());
}

/// A wallpaper, words and a shader behind panels that cover the window: left
/// out, the frame has the pixels it has with them drawn, whole and on the
/// canvas; and they're there in the first frame that shows them again.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn what_solid_panels_hide_is_not_drawn() {
    use crate::core::image::Renderer as _;

    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut kept = renderer(true);
        let mut random = Random(11);
        let mut picture = random.picture();
        let wallpaper = pictured(&mut random, random_wallpaper());
        let blinks = Arc::new(AtomicU32::new(200));
        let all = Rectangle::with_size(WINDOW);
        let words = letters("Behind gjpqy", 20.0);
        let draw = |kept: &mut Renderer, covered: bool, top: &Handle| {
            kept.reset(all);
            kept.draw_image(
                core::Image {
                    rotation: core::Radians(0.0),
                    border_radius: core::border::Radius::default(),
                    opacity: 1.0,
                    ..wallpaper.clone()
                },
                all,
                all,
            );
            kept.start_layer(all);
            kept.fill_paragraph(&words, Point::ORIGIN, Color::WHITE, all);
            kept.draw_primitive(all, Blinks(blinks.clone()));
            kept.end_layer();
            kept.start_layer(all);
            if covered {
                for (x, width) in [(0.0, 72.0), (72.0, WINDOW.width - 72.0)] {
                    let quad = Quad {
                        bounds: Rectangle::new(
                            Point::new(x, 0.0),
                            Size::new(width, WINDOW.height),
                        ),
                        ..Quad::default()
                    };
                    kept.fill_quad(quad, Color::from_rgb8(30, 31, 34));
                }
            }
            let at =
                Rectangle::new(Point::new(20.0, 30.0), Size::new(30.0, 30.0));
            kept.draw_image(core::Image::new(top.clone()), at, at);
            kept.end_layer();
        };
        for covered in [true, true, false, true] {
            draw(&mut kept, covered, &picture);
            for _ in 0..5 {
                let shown = presented(&mut kept, scale, Color::BLACK);
                let anew = whole(&mut kept, scale, Color::BLACK);
                let width = (WINDOW.width * scale) as usize;
                assert_eq!(
                    differs(&shown, &anew, width),
                    None,
                    "scale {scale}, covered {covered}"
                );
                let next = random.picture();
                swap::next(HashMap::from([(picture.id(), next.clone())]));
                picture = next;
            }
            swap::next(HashMap::new());
        }
    }
}

/// Settings' card, its corners round, over a window that moves and is dimmed:
/// drawn only round the card, the window has the pixels it had, as the card
/// comes in, is there and goes.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn round_a_card_the_window_is_as_it_was() {
    use crate::core::border::Radius;
    use crate::core::image::Renderer as _;

    let corners = |left, right| Radius {
        top_left: left,
        bottom_left: left,
        top_right: right,
        bottom_right: right,
    };
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut kept = renderer(false);
        let mut random = Random(23);
        let wallpaper = pictured(&mut random, random_wallpaper());
        let words = letters("Behind gjpqy", 20.0);
        let blinks = Arc::new(AtomicU32::new(200));
        let all = Rectangle::with_size(WINDOW);
        for (radius, alpha) in
            [(0.0, 1.0), (4.0, 1.0), (10.0, 1.0), (24.5, 1.0), (10.0, 0.9)]
        {
            kept.reset(all);
            kept.draw_image(wallpaper.clone(), all, all);
            kept.start_layer(all);
            kept.fill_paragraph(&words, Point::ORIGIN, Color::WHITE, all);
            kept.draw_primitive(all, Blinks(blinks.clone()));
            kept.end_layer();
            kept.start_layer(all);
            let dim = Quad {
                bounds: all,
                ..Quad::default()
            };
            kept.fill_quad(dim, Color::from_rgba(0.0, 0.0, 0.0, 0.6));
            let card = all.shrink(12.3);
            let half = card.width / 2.0;
            let parts = [
                (card, corners(radius, radius)),
                (Rectangle { width: half, ..card }, corners(radius, 0.0)),
                (
                    Rectangle {
                        x: card.x + half,
                        width: half,
                        ..card
                    },
                    corners(0.0, radius),
                ),
            ];
            for (shade, (bounds, radius)) in (1_u8..).zip(parts) {
                let quad = Quad {
                    bounds,
                    border: Border::default().rounded(radius),
                    ..Quad::default()
                };
                let ink = Color::from_rgb8(30 * shade, 31, 34);
                kept.fill_quad(quad, Color { a: alpha, ..ink });
            }
            kept.end_layer();
            let viewport = Viewport::with_physical_size(
                Size::new(
                    (WINDOW.width * scale) as u32,
                    (WINDOW.height * scale) as u32,
                ),
                scale,
            );
            let shown = crate::covered::shown(
                kept.layers.iter(),
                viewport.physical_size(),
                scale,
            );
            assert_eq!(shown[0].places.len() > 1, alpha >= 1.0);

            let drawn = presented(&mut kept, scale, Color::BLACK);
            let anew = whole(&mut kept, scale, Color::BLACK);
            let width = (WINDOW.width * scale) as usize;
            assert_eq!(
                differs(&drawn, &anew, width),
                None,
                "scale {scale}, corners {radius}, {alpha}"
            );
        }
    }
}

fn random_wallpaper() -> Handle {
    let mut random = Random(3);
    let pixels: Vec<u8> = (0..64 * 48)
        .flat_map(|_| random.next().to_le_bytes()[..3].to_vec())
        .collect();
    let pixels = pixels.chunks(3).flat_map(|rgb| [rgb[0], rgb[1], rgb[2], 255]);
    Handle::from_rgba(64, 48, pixels.collect::<Vec<u8>>())
}

/// A closed window lets go of its canvas, and its thread of the device, at
/// once.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn a_closed_window_holds_nothing() {
    let mut kept = renderer(true);
    let mut random = Random(5);
    let scene = Scene::new(&mut random, false);
    let _ = scene.draw(&mut kept);
    for _ in 0..4 {
        let _ = presented(&mut kept, 1.0, scene.ground);
    }
    let held = kept.canvas.as_ref().expect("a canvas").held.clone();
    assert!(lock(&held).canvas.is_some());
    assert_eq!(Arc::weak_count(&held), 1, "the thread's");
    drop(kept);
    let start = Instant::now();
    while Arc::weak_count(&held) > 0 {
        assert!(start.elapsed() < KEPT / 3, "it waits its time out");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(Arc::strong_count(&held), 1);
}

/// A canvas that can't be made spoils no frame and doesn't lose the device:
/// the window goes on without, and asks again only after a while.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn a_canvas_that_cant_be_made_is_done_without() {
    let mut kept = renderer(true);
    let mut random = Random(5);
    let scene = Scene::new(&mut random, false);
    let _ = scene.draw(&mut kept);
    let first = presented(&mut kept, 1.0, scene.ground);

    let errors = crate::errors::count();
    let engine = kept.engine.clone();
    let canvas = kept.canvas.as_mut().expect("a canvas");
    let huge = Seen {
        size: Size::new(1 << 20, 1 << 20),
        ..SEEN
    };
    for _ in 0..FIRST {
        assert!(canvas.next(&engine, huge, true, 1 << 20).is_none());
    }
    settle(&kept);
    let held = kept.canvas.as_ref().expect("a canvas").held.clone();
    assert!(lock(&held).refused.is_some());
    assert_eq!(crate::errors::count(), errors);
    assert!(!crate::errors::device_lost());

    for _ in 0..8 {
        assert!(presented(&mut kept, 1.0, scene.ground) == first);
    }
    assert_eq!(drawn().changed + drawn().whole, 0);
    lock(&held).refused = Instant::now().checked_sub(REFUSED);
    for _ in 0..4 {
        assert!(presented(&mut kept, 1.0, scene.ground) == first);
    }
    assert!(drawn().changed > 0);
}

/// A box of a shader that draws in a pass of its own.
#[derive(Debug)]
struct Alone(Blinks);

impl Primitive for Alone {
    type Pipeline = Blinking;

    fn prepare(
        &self,
        pipeline: &mut Blinking,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        self.0.prepare(pipeline, device, queue, bounds, viewport);
    }

    fn render(
        &self,
        pipeline: &Blinking,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        clip_bounds: &Rectangle<u32>,
    ) {
        let mut pass = pass(encoder, target, wgpu::LoadOp::Load);
        pass.set_scissor_rect(
            clip_bounds.x,
            clip_bounds.y,
            clip_bounds.width,
            clip_bounds.height,
        );
        pipeline.0.fill(&mut pass);
    }
}

/// It has that pass on the canvas too.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn a_shader_with_a_pass_of_its_own_is_drawn() {
    let mut kept = renderer(true);
    let shade = Arc::new(AtomicU32::new(0));
    let at = Rectangle::new(Point::new(20.0, 20.0), Size::new(50.0, 50.0));
    kept.reset(Rectangle::with_size(WINDOW));
    kept.draw_primitive(at, Alone(Blinks(shade.clone())));
    let middle = (45 * WINDOW.width as usize + 45) * 4;
    let mut before = 0;
    for frame in 1..8 {
        shade.store(frame * 30, Ordering::Relaxed);
        let shown = presented(&mut kept, 1.0, Color::BLACK);
        assert!(shown == whole(&mut kept, 1.0, Color::BLACK));
        assert_ne!(shown[middle], before, "frame {frame}");
        before = shown[middle];
    }
    assert!(drawn().whole > 0);
}

/// A screen that can't be copied to is drawn on as ever.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn a_screen_that_takes_no_copy_is_drawn_on() {
    let mut kept = renderer(true);
    let mut random = Random(5);
    let scene = Scene::new(&mut random, false);
    let _ = scene.draw(&mut kept);
    let mut screen = Screen::of(1.0);
    screen.usage -= wgpu::TextureUsages::COPY_DST;
    let errors = crate::errors::count();
    let first = screen.present(&mut kept, scene.ground);
    for _ in 0..6 {
        assert!(screen.present(&mut kept, scene.ground) == first);
    }
    assert!(first == whole(&mut kept, 1.0, scene.ground));
    assert_eq!(crate::errors::count(), errors);
    let canvas = kept.canvas.as_ref().expect("a canvas");
    assert!(lock(&canvas.held).canvas.is_none(), "memory for nothing");
}

/// A box over most of the window, with room for a strip round it.
const CARD: Rectangle = Rectangle {
    x: 10.0,
    y: 10.0,
    width: 340.0,
    height: 220.0,
};

fn viewport(scale: f32) -> Viewport {
    Viewport::with_physical_size(Screen::of(scale).size, scale)
}

fn carded(bounds: Rectangle, radius: f32) -> Quad {
    Quad {
        bounds,
        border: Border::default().rounded(radius),
        snap: true,
        ..Quad::default()
    }
}

/// What changes under a solid card doesn't count, but for what of it shows
/// round the card; under one that lets anything through, it all does.
#[test]
fn only_what_shows_counts_as_changed() {
    use crate::graphics::Layer as _;

    let at = |x: f32, y: f32| {
        Rectangle::new(Point::new(x, y), Size::new(30.0, 30.0))
    };
    let seen = |card: Quad, ink: Color, layer: usize, changed: Rectangle| {
        let all = Rectangle::with_size(WINDOW);
        let under = crate::Layer::with_bounds(all);
        let mut over = crate::Layer::with_bounds(all);
        over.draw_quad(card, ink.into(), Transformation::IDENTITY);
        let layers = [under, over];
        shows(layers.iter(), &viewport(1.0), &[(layer, changed)])
    };
    let solid = carded(CARD, 0.0);
    let round = carded(CARD, 10.0);
    let (middle, edge) = (at(100.0, 100.0), at(0.0, 100.0));
    assert!(seen(solid, Color::BLACK, 0, middle).is_empty());
    assert!(seen(round, Color::BLACK, 0, middle).is_empty());

    let half = seen(solid, Color::BLACK, 0, edge);
    assert!(!half.is_empty());
    assert!(half.iter().all(|place| place.x + place.width <= 10));

    // The card's own layer, and all that a card may let through.
    assert!(!seen(solid, Color::BLACK, 1, middle).is_empty());
    let clear = Color {
        a: 0.99,
        ..Color::BLACK
    };
    assert!(!seen(solid, clear, 0, middle).is_empty());
    let corner = seen(carded(CARD, 60.0), Color::BLACK, 0, at(10.0, 10.0));
    assert!(!corner.is_empty(), "a round corner shows it");
    let raised = Quad {
        shadow: Shadow {
            color: Color::BLACK,
            offset: Vector::new(0.0, 4.0),
            blur_radius: 8.0,
        },
        ..solid
    };
    assert!(!seen(raised, Color::BLACK, 0, middle).is_empty());
}

/// Windows of anything a widget draws under cards of any kind, whose pictures
/// and parts move on: whenever a frame isn't shown, the screen has every
/// pixel of that frame drawn whole, and so has each frame that's shown after.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn a_frame_not_shown_is_the_one_on_the_screen() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut kept = renderer(true);
        let (mut rested, mut shown) = (0, 0);
        for seed in 0..80 {
            let mut random = Random(seed + (scale * 1000.0) as u64);
            let mut scene = Scene::new(&mut random, false);
            let all = Rectangle::with_size(WINDOW);
            let inset = if random.one_in(3) {
                0.0
            } else {
                random.at(0.0, 12.0)
            };
            let radius = if random.one_in(2) {
                0.0
            } else {
                random.at(0.0, 20.0)
            };
            let card = carded(all.shrink(inset), radius);
            let ink = Color {
                a: if random.one_in(4) { 0.9 } else { 1.0 },
                ..random.color()
            };
            scene.things.extend([
                Thing::Layer(all),
                Thing::Box(card, ink.into()),
                Thing::LayerEnds,
            ]);
            let numbers = scene.draw(&mut kept);
            let mut screen = Vec::new();
            for frame in 0..12 {
                if kept.rests(&viewport(scale), scene.ground) {
                    assert!(frame > 0, "it was drawn anew");
                    rested += 1;
                } else {
                    screen = presented(&mut kept, scale, scene.ground);
                    shown += 1;
                }
                let anew = whole(&mut kept, scale, scene.ground);
                kept.showed();
                let width = (WINDOW.width * scale) as usize;
                if let Some(differs) = differs(&screen, &anew, width) {
                    panic!(
                        "scale {scale}, scene {seed}, frame {frame}: {differs}"
                    );
                }
                scene.moves(&mut random, &numbers);
            }
            // What the last frame was given goes with the window.
            swap::next(HashMap::new());
            swap::next_parts([]);
        }
        println!("scale {scale}: {rested} frames not shown, {shown} shown");
        assert!(rested > 80 && shown > 80, "{rested}, {shown}");
    }
}

/// A picture and words that move in the middle of the window, a picture at
/// its edge, and a card over them.
struct Under {
    middle: Handle,
    edge: Handle,
    number: u64,
}

impl Under {
    const AT: Rectangle = Rectangle {
        x: 60.0,
        y: 60.0,
        width: 40.0,
        height: 40.0,
    };

    fn words(content: &str) -> Arc<[Shape]> {
        let words = crate::ghost::Held::new(&letters(content, 18.0));
        let clip = Rectangle::with_size(WINDOW);
        let at = Point::new(120.0, 100.0);
        Arc::new([Shape::Text(words, at, Color::WHITE, clip)])
    }

    /// Draws the window with a card of this colour, or none.
    fn draw(&mut self, kept: &mut Renderer, card: Option<Color>, blinks: bool) {
        use crate::core::image::Renderer as _;

        let all = Rectangle::with_size(WINDOW);
        kept.reset(all);
        kept.draw_image(core::Image::new(&self.middle), Self::AT, Self::AT);
        let edge = Rectangle::new(Point::ORIGIN, Size::new(8.0, 8.0));
        kept.draw_image(core::Image::new(&self.edge), edge, edge);
        self.number = swap::draw_part(kept, &Self::words("first"));
        if blinks {
            let shade = Arc::new(AtomicU32::new(9));
            kept.draw_primitive(Self::AT, Blinks(shade));
        }
        if let Some(ink) = card {
            kept.start_layer(all);
            kept.fill_quad(carded(CARD, 10.0), ink);
            kept.end_layer();
        }
    }

    /// The one in the middle moves on, and the words say `content`.
    fn moves(&mut self, random: &mut Random, content: &str) {
        let new = random.picture();
        swap::next(HashMap::from([(self.middle.id(), new.clone())]));
        self.middle = new;
        swap::next_parts([(self.number, Self::words(content))]);
    }
}

/// What moved while a card hid it is there in the first frame that shows it,
/// as the card fades, or is gone, or something beside it moves; and whatever
/// else may have changed the screen has the frame shown.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn what_a_card_hid_is_there_as_it_goes() {
    let mut kept = renderer(true);
    let mut random = Random(17);
    let mut under = Under {
        middle: random.picture(),
        edge: random.picture(),
        number: 0,
    };
    let ground = Color::from_rgb8(30, 31, 34);
    let solid = Some(Color::from_rgb8(50, 51, 56));
    let clear = solid.map(|ink| Color { a: 0.5, ..ink });
    // Shows a frame, which has every pixel of the window drawn whole.
    let shows = |kept: &mut Renderer, why: &str| {
        assert!(!kept.rests(&viewport(1.0), ground), "{why}");
        let shown = presented(kept, 1.0, ground);
        assert!(shown == whole(kept, 1.0, ground), "{why}");
        kept.showed();
        shown
    };
    for (after, blinks) in [(clear, false), (None, false), (solid, true)] {
        under.draw(&mut kept, solid, false);
        let covered = shows(&mut kept, "drawn anew");
        let hides = |kept: &mut Renderer, under: &mut Under, random: &mut _| {
            for frame in 0..6 {
                under.moves(random, &format!("hidden {frame}"));
                assert!(kept.rests(&viewport(1.0), ground), "{frame}");
            }
        };
        hides(&mut kept, &mut under, &mut random);
        // Beside the card.
        let new = random.picture();
        swap::next(HashMap::from([(under.edge.id(), new.clone())]));
        under.edge = new;
        assert!(shows(&mut kept, "it shows") != covered);

        hides(&mut kept, &mut under, &mut random);
        under.draw(&mut kept, after, blinks);
        let _ = shows(&mut kept, "the card changed");
        under.moves(&mut random, "seen");
        let _ = shows(&mut kept, "nothing solid hides it, or a shader's there");
    }

    under.draw(&mut kept, solid, false);
    let _ = shows(&mut kept, "drawn anew");
    assert!(kept.rests(&viewport(1.0), ground), "nothing moved");
    assert!(!kept.rests(&viewport(1.25), ground), "another size");
    assert!(!kept.rests(&viewport(1.0), Color::WHITE), "another ground");
    // A frame that never reached the screen.
    under.draw(&mut kept, solid, false);
    let _ = presented(&mut kept, 1.0, ground);
    assert!(!kept.rests(&viewport(1.0), ground), "nobody said it showed");
    kept.showed();
    assert!(kept.rests(&viewport(1.0), ground));
    kept.release();
    assert!(!kept.rests(&viewport(1.0), ground), "minimized");
}

/// [`Blinks`], which says when its colour is another.
#[derive(Debug)]
struct Tells(Blinks);

struct Telling {
    ground: Ground,
    shade: Option<u32>,
    turn: u64,
}

impl primitive::Pipeline for Telling {
    fn new(
        device: &wgpu::Device,
        _queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Self {
        Self {
            ground: Ground::new(device, format),
            shade: None,
            turn: 0,
        }
    }
}

impl Primitive for Tells {
    type Pipeline = Telling;

    fn prepare(
        &self,
        pipeline: &mut Telling,
        _device: &wgpu::Device,
        queue: &wgpu::Queue,
        _bounds: &Rectangle,
        _viewport: &Viewport,
    ) {
        let shade = self.0.0.load(Ordering::Relaxed);
        if pipeline.shade.replace(shade) != Some(shade) {
            let shade = shade as f32 / 255.0;
            pipeline.ground.set(queue, [shade, 0.5, 1.0 - shade, 1.0]);
            pipeline.turn += 1;
        }
    }

    fn drawn(&self, pipeline: &Telling) -> Option<u64> {
        Some(pipeline.turn)
    }

    fn draw(
        &self,
        pipeline: &Telling,
        pass: &mut wgpu::RenderPass<'_>,
    ) -> bool {
        pipeline.ground.fill(pass);
        true
    }
}

/// Frames of a small picture that moves at each, over a shader over half the
/// window that moves on at every `each`th: how they went. Each has every
/// pixel of the window drawn whole.
fn beside_a_shader(tells: bool, each: u32) -> Drawn {
    use crate::core::image::Renderer as _;

    let mut kept = renderer(true);
    let mut random = Random(29);
    let shade = Arc::new(AtomicU32::new(0));
    let half = Rectangle::with_size(Size::new(200.0, WINDOW.height));
    let at = Rectangle::new(Point::new(150.0, 50.0), Size::new(80.0, 30.0));
    let mut picture = random.picture();
    let mut last = Vec::new();
    for frame in 0..60 {
        // Drawn anew now and then, its box elsewhere or cut.
        if frame % 30 == 0 {
            kept.reset(Rectangle::with_size(WINDOW));
            kept.start_layer(half);
            let moved = half + Vector::new(frame as f32, 0.0);
            let blinks = Blinks(shade.clone());
            if tells {
                kept.draw_primitive(moved, Tells(blinks));
            } else {
                kept.draw_primitive(moved, blinks);
            }
            kept.end_layer();
            kept.draw_image(core::Image::new(&picture), at, at);
        } else {
            if frame % each == 0 {
                shade.store(frame * 4, Ordering::Relaxed);
            }
            let new = random.picture();
            swap::next(HashMap::from([(picture.id(), new.clone())]));
            picture = new;
        }
        let shown = presented(&mut kept, 1.0, Color::BLACK);
        let anew = whole(&mut kept, 1.0, Color::BLACK);
        if let Some(differs) = differs(&shown, &anew, WINDOW.width as usize) {
            panic!("tells {tells}, frame {frame}: {differs}");
        }
        assert!(shown != last, "frame {frame}: the picture moved");
        last = shown;
    }
    drawn()
}

/// A large shader that moves on now and then, and says so, leaves the frames
/// between to what else moved; one that doesn't say has each drawn whole, as
/// all were.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn a_shader_that_stays_is_not_drawn_again() {
    let (before, after) =
        (beside_a_shader(false, 5), beside_a_shader(true, 5));
    let window = (WINDOW.width * WINDOW.height) as u64;
    let filled = |drawn: Drawn| {
        u64::from(drawn.screen + drawn.whole) * window + drawn.pixels
    };
    println!(
        "pixels drawn over 60 frames: {} before, {} now ({before:?}, {after:?})",
        filled(before),
        filled(after),
    );
    assert_eq!(before.changed, 0, "{before:?}");
    assert!(after.changed >= 25, "{after:?}");
    assert!(filled(after) * 3 < filled(before) * 2);
    // Every second frame is large: no lone small one is drawn on the canvas.
    let often = beside_a_shader(true, 2);
    assert!(often.whole <= 6, "{often:?}");
}

/// What a frame costs whose changes a card hides: shown all the same, as
/// before, and not. Both in one run:
/// `cargo test --profile fast -p iced_wgpu -- --ignored --nocapture under_a_card_costs`.
#[test]
#[ignore = "a measurement, on the graphics card"]
fn what_a_frame_under_a_card_costs() {
    const FRAMES: u32 = 400;
    let mut kept = renderer(true);
    let mut random = Random(31);
    let mut under = Under {
        middle: random.picture(),
        edge: random.picture(),
        number: 0,
    };
    let ground = Color::BLACK;
    // 1800 by 1200 pixels.
    let screen = Screen::of(5.0);
    let viewport = viewport(5.0);
    under.draw(&mut kept, Some(Color::from_rgb8(50, 51, 56)), false);
    for _ in 0..=FIRST {
        let _ = presented(&mut kept, 5.0, ground);
    }
    kept.showed();
    let device = kept.engine.device.clone();
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: extent(screen.size),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: kept.engine.format,
        usage: screen.usage,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut costs = [Duration::ZERO; 2];
    for (rests, cost) in [false, true].into_iter().zip(&mut costs) {
        for frame in 0..FRAMES {
            under.moves(&mut random, &format!("{}", frame % 10));
            let start = Instant::now();
            if rests {
                assert!(kept.rests(&viewport, ground));
            } else {
                let _ = kept.present(
                    Some(ground),
                    kept.engine.format,
                    &view,
                    &viewport,
                );
                kept.showed();
                let _ = device.poll(wgpu::PollType::wait_indefinitely());
            }
            *cost += start.elapsed();
        }
    }
    let each = |cost: Duration| cost.as_secs_f64() * 1e6 / f64::from(FRAMES);
    println!(
        "a frame under a card, {} by {}: {:.1} µs shown (with the card's \
         work, and {:.1} MB copied), {:.1} µs not shown",
        screen.size.width,
        screen.size.height,
        each(costs[0]),
        f64::from(screen.size.width * screen.size.height * 4) / 1e6,
        each(costs[1]),
    );
    assert!(costs[1] < costs[0]);
}
