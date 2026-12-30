//! BACKCORD port: new frames of moving pictures in a window already drawn.
//!
//! When nothing but pictures changed since a window's last frame, its layers
//! are still right but for those pictures' handles: they're put in, and the
//! layers drawn again, with no widget asked anything. Each picture keeps its
//! place, layer, clip, corners and opacity, as a handle is all that's
//! changed of it.
//!
//! A widget's own quads, pictures and words that move by themselves (a fire,
//! a glow, a clock) are a part of the window: drawn together through [`draw_part`],
//! then given anew through [`next_parts`], as many of the same kinds. They
//! take the last ones' places, in their layer, with the transformation and
//! the fade they were drawn with.
//!
//! All of it is the thread's own that draws the windows.
use crate::core::image::{Handle, Id};
use crate::core::renderer::Quad;
use crate::core::{self, Background, Rectangle};
use crate::ghost::Held;
use crate::graphics::Image;
use crate::graphics::text::Paragraph;
use crate::layer::Layer;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long before the last whole frame a picture was drawn that a
/// [`crate::ghost::Recording`] may still hold.
const HELD: Duration = Duration::from_secs(3);

/// One thing a moving part draws.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// A box and what it's filled with. One that shows nothing keeps its
    /// place, for one that will.
    Quad(Quad, Background),
    /// A picture, where it goes, and what it's cut to.
    Image(core::Image, Rectangle, Rectangle),
    /// Laid out words, where they go, their colour, and what they're cut to.
    Text(Held, core::Point, core::Color, Rectangle),
}

/// Whether `new` can take the place of `old`: as many, of the same kinds.
pub fn alike(old: &[Shape], new: &[Shape]) -> bool {
    let kind = |shape: &Shape| match shape {
        Shape::Quad(_, Background::Color(_)) => 0,
        Shape::Quad(_, Background::Gradient(_)) => 1,
        Shape::Image(..) => 2,
        Shape::Text(..) => 3,
    };
    old.len() == new.len()
        && old.iter().zip(new).all(|(old, new)| kind(old) == kind(new))
}

/// Shapes by their part's number.
type Parts = HashMap<u64, Arc<[Shape]>>;

/// What the pictures drawn became since, for recordings of them.
#[derive(Default)]
struct Since {
    /// What moves in each picture drawn, and when it was last drawn.
    drawn: HashMap<Id, (u64, Instant)>,
    /// The frame each of those shows now.
    now: HashMap<u64, Handle>,
    /// What each part drawn that moved on shows now, and when the window it's
    /// in was last drawn whole by then.
    parts: HashMap<u64, (Arc<[Shape]>, Option<Instant>)>,
    /// When the last whole frame was drawn.
    last: Option<Instant>,
}

thread_local! {
    static NEXT: RefCell<HashMap<Id, Handle>> = RefCell::default();
    static NEXT_PARTS: RefCell<Parts> = RefCell::default();
    /// The part being drawn.
    static PART: Cell<Option<u64>> = const { Cell::new(None) };
    /// How many parts were drawn so far.
    static PARTS: Cell<u64> = const { Cell::new(0) };
    static SINCE: RefCell<Since> = RefCell::default();
    static PRESENTS: Cell<bool> = const { Cell::new(false) };
}

/// Whether this renderer presents this thread's windows: with the other,
/// [`next`] changes nothing.
pub fn presents() -> bool {
    PRESENTS.get()
}

pub(crate) fn presented() {
    PRESENTS.set(true);
}

/// The window presented next, not drawn anew, shows each of these pictures'
/// new handle where its layers hold a picture of the old one's id.
pub fn next(pictures: HashMap<Id, Handle>) {
    NEXT.set(pictures);
}

/// The number of the part being drawn, if one is.
pub(crate) fn part() -> Option<u64> {
    PART.get()
}

/// Runs `draw`, in which what's drawn is the part `number`'s.
pub(crate) fn within(number: u64, draw: impl FnOnce()) {
    let outer = PART.replace(Some(number));
    draw();
    PART.set(outer);
}

/// Draws `shapes`, one after the other.
pub fn draw<R>(renderer: &mut R, shapes: &[Shape])
where
    R: core::Renderer
        + core::text::Renderer<Paragraph = Paragraph>
        + core::image::Renderer<Handle = Handle>,
{
    for shape in shapes {
        match shape {
            Shape::Quad(quad, background) => {
                renderer.fill_quad(*quad, *background);
            }
            Shape::Image(image, bounds, clip_bounds) => {
                renderer.draw_image(image.clone(), *bounds, *clip_bounds);
            }
            Shape::Text(words, position, color, clip_bounds) => {
                renderer.fill_paragraph(
                    words.paragraph(),
                    *position,
                    *color,
                    *clip_bounds,
                );
            }
        }
    }
}

/// Draws `shapes` as a part that moves by itself: the number
/// [`next_parts`] knows it by, until the window is next drawn whole.
pub fn draw_part<R>(renderer: &mut R, shapes: &Arc<[Shape]>) -> u64
where
    R: core::Renderer
        + core::text::Renderer<Paragraph = Paragraph>
        + core::image::Renderer<Handle = Handle>,
{
    let number = PARTS.get() + 1;
    PARTS.set(number);
    crate::ghost::note(|| crate::ghost::Command::Part(number, shapes.clone()));
    within(number, || draw(renderer, shapes));
    number
}

/// The window presented next, not drawn anew, shows these shapes where its
/// layers hold those parts' last ones, which they're [`alike`].
pub fn next_parts(parts: impl IntoIterator<Item = (u64, Arc<[Shape]>)>) {
    let parts: Parts = parts.into_iter().collect();
    SINCE.with_borrow_mut(|since| {
        for (number, shapes) in &parts {
            let _ = since.parts.insert(*number, (shapes.clone(), since.last));
        }
    });
    NEXT_PARTS.set(parts);
}

/// Whether [`next_parts`] was given words for the window presented next,
/// whose letters are to be prepared then.
pub(crate) fn words_next() -> bool {
    NEXT_PARTS.with_borrow(|parts| {
        parts
            .values()
            .flat_map(|shapes| shapes.iter())
            .any(|shape| matches!(shape, Shape::Text(..)))
    })
}

/// What the part `number` shows now, if it moved on since it was drawn.
pub(crate) fn newest_part(number: u64) -> Option<Arc<[Shape]>> {
    SINCE.with_borrow(|since| {
        since.parts.get(&number).map(|(shapes, _)| shapes.clone())
    })
}

/// The window they were for couldn't be presented: what [`next`] and
/// [`next_parts`] were given isn't for the next one that is.
pub(crate) fn forget() {
    NEXT.set(HashMap::new());
    NEXT_PARTS.set(HashMap::new());
}

/// Puts what [`next`] and [`next_parts`] were given in `layers`. `changed`
/// gets where what's drawn may differ now, in units, each with the number of
/// the layer it's in.
pub(crate) fn apply<'a>(
    layers: impl Iterator<Item = &'a Layer>,
    mut changed: Option<&mut Vec<(usize, Rectangle)>>,
) {
    let next = NEXT.take();
    let parts = NEXT_PARTS.take();
    if next.is_empty() && parts.is_empty() {
        return;
    }
    for (number, layer) in layers.enumerate() {
        let mut places = changed.is_some().then(Vec::new);
        layer.replace_parts(&parts, places.as_mut());
        if let (Some(changed), Some(places)) = (changed.as_deref_mut(), places)
        {
            changed.extend(places.into_iter().map(|place| (number, place)));
        }
        if next.is_empty() {
            continue;
        }
        for image in layer.images.borrow_mut().iter_mut() {
            let Image::Raster { image: shown, .. } = &mut *image else {
                continue;
            };
            let Some(new) = next.get(&shown.handle.id()) else {
                continue;
            };
            shown.handle = new.clone();
            if let Some(changed) = changed.as_deref_mut() {
                changed.extend(
                    crate::image::extent(image)
                        .intersection(&layer.bounds)
                        .map(|place| (number, place)),
                );
            }
        }
    }
}

/// A window is about to be drawn whole at `now`: nothing waits to be put in
/// its last frame's layers, and what only older recordings hold goes.
pub fn begins(now: Instant) {
    forget();
    SINCE.with_borrow_mut(|since| {
        // From the last whole frame, however long ago: what closes a popup
        // in a still window is drawn from a recording as old as that.
        if let Some(last) = since.last.replace(now) {
            since.drawn.retain(|_, (_, drawn)| {
                last.saturating_duration_since(*drawn) <= HELD
            });
            since.parts.retain(|_, (_, drawn)| {
                drawn.is_some_and(|drawn| {
                    last.saturating_duration_since(drawn) <= HELD
                })
            });
            let Since { drawn, now, .. } = since;
            let kept: std::collections::HashSet<u64> =
                drawn.values().map(|(moving, _)| *moving).collect();
            now.retain(|moving, _| kept.contains(moving));
        }
    });
}

/// `moving` drew its frame `handle` in a whole frame at `now`.
pub fn drew(moving: u64, handle: &Handle, now: Instant) {
    SINCE.with_borrow_mut(|since| {
        let _ = since.drawn.insert(handle.id(), (moving, now));
        let _ = since.now.insert(moving, handle.clone());
    });
}

/// `moving` shows `handle` now, put in by [`next`].
pub fn became(moving: u64, handle: &Handle) {
    SINCE.with_borrow_mut(|since| {
        let _ = since.now.insert(moving, handle.clone());
    });
}

/// The frame now shown by what moved in the picture of `handle`, for a
/// recording drawn again: it goes on from what the window showed.
pub(crate) fn newest(handle: &Handle) -> Option<Handle> {
    SINCE.with_borrow(|since| {
        let (moving, _) = since.drawn.get(&handle.id())?;
        since.now.get(moving).cloned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::core::{self, Point, Rectangle, Size, Transformation};
    use crate::layer;

    fn frame(shade: u8) -> Handle {
        Handle::from_rgba(1, 1, vec![shade; 4])
    }

    /// A window: a moving picture faded, cut and turned round at its
    /// corners, a still one over it on a layer of its own, and the moving
    /// one again there, larger.
    fn drawn(moving: &Handle, still: &Handle) -> layer::Stack {
        let mut layers = layer::Stack::new();
        let image = |handle: &Handle, opacity: f32, radius: f32| core::Image {
            opacity,
            border_radius: radius.into(),
            ..core::Image::new(handle.clone())
        };
        let place = |x: f32, side: f32| {
            Rectangle::new(Point::new(x, 4.0), Size::new(side, side))
        };
        layers.push_transformation(Transformation::translate(3.0, 5.0));
        let (layer, at) = layers.current_mut();
        layer.draw_raster(
            image(moving, 0.4, 7.0),
            place(0.0, 40.0),
            place(6.0, 20.0),
            at,
        );
        layers.push_clip(place(0.0, 90.0));
        let (layer, at) = layers.current_mut();
        layer.draw_raster(image(still, 1.0, 0.0), place(9.0, 9.0), place(9.0, 9.0), at);
        layer.draw_raster(image(moving, 1.0, 2.0), place(20.0, 60.0), place(20.0, 60.0), at);
        layers.pop_clip();
        layers.pop_transformation();
        layers
    }

    /// Every picture the layers hold, in order, with all that's said of it.
    fn held(layers: &layer::Stack) -> Vec<(Rectangle, Vec<Image>)> {
        layers
            .iter()
            .map(|layer| (layer.bounds, layer.images.borrow().clone()))
            .collect()
    }

    /// The layers of a window drawn before with the new frames put in are
    /// those of the window drawn whole with them, and once presented
    /// (merged) too.
    #[test]
    fn a_frame_of_new_pictures_is_the_whole_frame() {
        let (old, new, still) = (frame(1), frame(2), frame(3));
        let mut kept = drawn(&old, &still);
        kept.merge();
        next(HashMap::from([(old.id(), new.clone())]));
        apply(kept.iter(), None);
        kept.merge();
        let mut whole = drawn(&new, &still);
        whole.merge();
        assert_eq!(held(&kept), held(&whole));

        // The next frame goes in after it; once each.
        let newer = frame(4);
        next(HashMap::from([(new.id(), newer.clone())]));
        apply(kept.iter(), None);
        apply(kept.iter(), None);
        let mut whole = drawn(&newer, &still);
        whole.merge();
        assert_eq!(held(&kept), held(&whole));
    }

    /// A part as a fire is: a picture, a spark that may not show, a
    /// gradient.
    fn shapes(picture: &Handle, at: f32, shows: bool) -> Arc<[Shape]> {
        use crate::core::{Color, gradient::Linear};
        let place =
            Rectangle::new(Point::new(at, 2.0), Size::new(12.0, 8.0));
        let quad = Quad {
            bounds: place,
            ..Quad::default()
        };
        let ink = if shows { Color::WHITE } else { Color::TRANSPARENT };
        let blend = Linear::new(at).add_stop(0.0, Color::WHITE);
        Arc::new([
            Shape::Image(core::Image::new(picture.clone()), place, place),
            Shape::Quad(quad, ink.into()),
            Shape::Quad(quad, Background::Gradient(blend.into())),
        ])
    }

    /// A window of two parts among other quads and pictures: one moved and
    /// faded, the other in a layer that's merged into the one under it, of
    /// a quad alone. Their numbers too.
    fn parts_drawn(
        one: &Arc<[Shape]>,
        other: &Arc<[Shape]>,
        still: &Handle,
    ) -> (layer::Stack, [u64; 2]) {
        let mut layers = layer::Stack::new();
        let around = |layers: &mut layer::Stack, pictured: bool| {
            let place = Rectangle::with_size(Size::new(9.0, 9.0));
            let quad = Quad {
                bounds: place,
                ..Quad::default()
            };
            let (layer, at) = layers.current_mut();
            layer.draw_quad(quad, core::Color::BLACK.into(), at);
            if pictured {
                let still = core::Image::new(still.clone());
                layer.draw_raster(still, place, place, at);
            }
        };
        let part = |layers: &mut layer::Stack, number, shapes: &[Shape]| {
            let (layer, at) = layers.current_mut();
            within(number, || {
                for shape in shapes {
                    layer.draw_shape(shape, at);
                }
            });
        };
        around(&mut layers, true);
        layers.push_transformation(Transformation::translate(3.0, 5.0));
        crate::set_fade(0.5);
        part(&mut layers, 1, one);
        crate::set_fade(1.0);
        layers.pop_transformation();
        around(&mut layers, true);
        layers.push_clip(Rectangle::INFINITE);
        around(&mut layers, false);
        layers.pop_clip();
        layers.push_clip(Rectangle::INFINITE);
        part(&mut layers, 2, other);
        around(&mut layers, true);
        layers.pop_clip();
        (layers, [1, 2])
    }

    /// Parts given anew, once or again, make the window drawn whole with
    /// them, and what's round them stays.
    #[test]
    fn a_frame_of_new_parts_is_the_whole_frame() {
        let all = |layers: &layer::Stack| {
            layers
                .iter()
                .map(|layer| {
                    format!("{:?} {:?}", layer.quads, layer.images)
                })
                .collect::<Vec<_>>()
        };
        let (fire, still) = (frame(1), frame(3));
        let (first, other) =
            (shapes(&fire, 0.0, true), shapes(&frame(5), 40.0, false));
        let (mut kept, [one, two]) = parts_drawn(&first, &other, &still);
        kept.merge();
        let before = all(&kept);
        for (at, shows) in [(4.0, false), (7.5, true)] {
            let new = shapes(&frame(2), at, shows);
            assert!(alike(&first, &new));
            next_parts([(one, new.clone())]);
            apply(kept.iter(), None);
            kept.merge();
            let (mut whole, _) = parts_drawn(&new, &other, &still);
            whole.merge();
            assert_eq!(all(&kept), all(&whole));
            assert_ne!(all(&kept), before);
        }
        let (new, newer) =
            (shapes(&frame(6), 1.0, true), shapes(&frame(7), 30.0, true));
        next_parts([(one, new.clone()), (two, newer.clone())]);
        apply(kept.iter(), None);
        let (mut whole, _) = parts_drawn(&new, &newer, &still);
        whole.merge();
        assert_eq!(all(&kept), all(&whole));
        // Drawn whole since, it takes none put in before.
        next_parts([(one, first)]);
        begins(Instant::now());
        apply(kept.iter(), None);
        assert_eq!(all(&kept), all(&whole));
    }

    fn words(content: &str) -> Held {
        use crate::core::text::{self, Paragraph as _};

        Held::new(&Paragraph::with_text(core::Text {
            content,
            bounds: Size::new(200.0, 40.0),
            size: core::Pixels(14.0),
            line_height: text::LineHeight::default(),
            font: core::Font::DEFAULT,
            align_x: text::Alignment::Default,
            align_y: core::alignment::Vertical::Top,
            shaping: text::Shaping::Basic,
            wrapping: text::Wrapping::None,
        }))
    }

    /// New words take the last ones' place among the window's letters, in a
    /// layer merged into another too, and only where they are is drawn.
    #[test]
    fn new_words_take_the_last_ones_place() {
        let clip = Rectangle::with_size(Size::new(200.0, 40.0));
        let shapes = |held: &Held| -> Arc<[Shape]> {
            let at = Point::new(50.0, 4.0);
            Arc::new([Shape::Text(held.clone(), at, core::Color::WHITE, clip)])
        };
        let (still, one, two) = (words("still"), words("1%"), words("2%"));
        assert!(one == one.clone() && one != two, "told by what they say");
        let window = |part: &Arc<[Shape]>| {
            let mut layers = layer::Stack::new();
            let around = |layers: &mut layer::Stack| {
                let (layer, at) = layers.current_mut();
                layer.draw_paragraph(
                    still.paragraph(),
                    Point::ORIGIN,
                    core::Color::WHITE,
                    clip,
                    at,
                );
            };
            around(&mut layers);
            layers.push_clip(clip);
            around(&mut layers);
            let (layer, at) = layers.current_mut();
            within(1, || {
                for shape in part.iter() {
                    layer.draw_shape(shape, at);
                }
            });
            around(&mut layers);
            layers.pop_clip();
            layers.merge();
            layers
        };
        let said = |layers: &layer::Stack| {
            let mut said = Vec::new();
            for layer in layers.iter() {
                for item in layer.text.borrow().iter() {
                    if let crate::text::Item::Group { text, .. } = item {
                        said.extend(text.iter().map(crate::text::words));
                    }
                }
            }
            said
        };
        let (old, new) = (shapes(&one), shapes(&two));
        let kept = window(&old);
        assert_eq!(said(&kept).len(), 4);
        assert_ne!(said(&kept), said(&window(&new)));
        next_parts([(1, new.clone())]);
        assert!(words_next());
        let mut changed = Vec::new();
        apply(kept.iter(), Some(&mut changed));
        assert!(!words_next());
        assert_eq!(said(&kept), said(&window(&new)));
        assert!(!changed.is_empty());
        assert!(
            changed.iter().all(|(_, place)| place.x > 40.0),
            "{changed:?}"
        );
    }

    #[test]
    fn only_as_many_shapes_of_the_same_kinds_take_the_place() {
        let old = shapes(&frame(1), 0.0, true);
        assert!(alike(&old, &shapes(&frame(2), 9.0, false)));
        assert!(!alike(&old, &old[..2]), "one fewer");
        assert!(!alike(&old, &[old[0].clone(), old[2].clone(), old[1].clone()]));
        assert!(!alike(&old[..1], &old[1..2]), "a picture for a box");
    }

    /// What closes goes on from what its moving parts showed.
    #[test]
    fn a_recording_goes_on_from_a_parts_newest_shapes() {
        let start = Instant::now();
        let second = Duration::from_secs(1);
        let new = shapes(&frame(2), 4.0, true);
        begins(start);
        assert_eq!(newest_part(u64::MAX), None, "as it was recorded");
        next_parts([(u64::MAX, new.clone())]);
        begins(start + second * 60);
        assert_eq!(newest_part(u64::MAX), Some(new));
        begins(start + second * 61);
        assert_eq!(newest_part(u64::MAX), None, "nothing holds it");
    }

    #[test]
    fn a_window_drawn_whole_takes_none_put_in_before() {
        let (old, new, still) = (frame(1), frame(2), frame(3));
        next(HashMap::from([(old.id(), new)]));
        begins(Instant::now());
        let kept = drawn(&old, &still);
        apply(kept.iter(), None);
        assert_eq!(held(&kept), held(&drawn(&old, &still)));
    }

    /// What a window that couldn't be presented was given is never put in
    /// another's layers.
    #[test]
    fn a_window_takes_none_of_one_never_presented() {
        let (old, new, still) = (frame(1), frame(2), frame(3));
        next(HashMap::from([(old.id(), new)]));
        forget();
        let kept = drawn(&old, &still);
        apply(kept.iter(), None);
        assert_eq!(held(&kept), held(&drawn(&old, &still)));
    }

    /// What closes goes from the frame the window showed, not the one its
    /// recording was taken with.
    #[test]
    fn a_recording_goes_on_from_the_newest_frame() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let (first, second, third) = (frame(1), frame(2), frame(3));
        begins(start);
        drew(7, &first, start);
        begins(start + ms(90));
        drew(7, &second, start + ms(90));
        became(7, &third);
        assert_eq!(newest(&first), Some(third.clone()));
        assert_eq!(newest(&frame(9)), None, "still, it stays");
        // Long after in a still window, the frame that closes it knows it.
        begins(start + ms(60_000));
        assert_eq!(newest(&second), Some(third));
        // Drawn whole since, without it, nothing holds it.
        begins(start + ms(60_016));
        assert_eq!(newest(&second), None);
    }
}
