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
    assert_eq!(pace.next(spoiled, true, true), Way::Screen);
    assert_eq!(pace.next(spoiled, true, true), Way::Screen);
    assert_eq!(pace.next(spoiled, true, true), Way::Whole);
    pace.anew();
    assert_eq!(pace.next(spoiled, true, true), Way::Screen);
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
                    let words = Paragraph::with_text(core::Text {
                        content: "Words gjpqy",
                        bounds: Size::new(200.0, 40.0),
                        size: Pixels(random.at(9.0, 22.0)),
                        line_height: core::text::LineHeight::default(),
                        font: Font::DEFAULT,
                        align_x: core::text::Alignment::Default,
                        align_y: core::alignment::Vertical::Top,
                        shaping: core::text::Shaping::Basic,
                        wrapping: core::text::Wrapping::None,
                    });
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
/// else; its pixels.
fn presented(renderer: &mut Renderer, scale: f32, ground: Color) -> Vec<u8> {
    let size = Size::new(
        (WINDOW.width * scale) as u32,
        (WINDOW.height * scale) as u32,
    );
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
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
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
/// canvas: from the same layers, letters and pictures' places in its textures,
/// which another renderer's needn't be the same as.
fn whole(renderer: &mut Renderer, scale: f32, ground: Color) -> Vec<u8> {
    let canvas = renderer.canvas.take();
    let pixels = presented(renderer, scale, ground);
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

/// A still window's canvas goes, and comes back with what moves.
#[test]
#[ignore = "starts the graphics card, which the tests never do by themselves"]
fn the_canvas_goes_when_nothing_moves() {
    let mut kept = renderer(true);
    let holds = |renderer: &Renderer| {
        let canvas = renderer.canvas.as_ref().expect("a canvas");
        lock(&canvas.held).canvas.is_some()
    };
    let mut random = Random(5);
    let scene = Scene::new(&mut random, false);
    let _ = scene.draw(&mut kept);
    let first = presented(&mut kept, 1.0, scene.ground);
    assert!(!holds(&kept), "one frame isn't worth it");
    for _ in 0..4 {
        assert!(presented(&mut kept, 1.0, scene.ground) == first);
    }
    assert!(holds(&kept));
    std::thread::sleep(KEPT / 2);
    assert!(presented(&mut kept, 1.0, scene.ground) == first);
    std::thread::sleep(KEPT * 3 / 4);
    assert!(holds(&kept), "used since");
    std::thread::sleep(KEPT);
    assert!(!holds(&kept));
    assert!(presented(&mut kept, 1.0, scene.ground) == first);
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
        assert!(presented(&mut kept, 1.0, scene.ground) == first);
        assert!(start.elapsed() < Duration::from_secs(20));
    }
    assert!(presented(&mut kept, 1.0, scene.ground) == first);
}
