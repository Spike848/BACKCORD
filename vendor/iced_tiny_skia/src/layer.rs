use crate::Primitive;
use crate::core::renderer::Quad;
use crate::core::{
    self, Background, Color, Point, Rectangle, Svg, Transformation,
};
use crate::graphics::layer;
use crate::graphics::text::{Editor, Paragraph, Text};
use crate::graphics::{self, Image};

use std::sync::Arc;

pub type Stack = layer::Stack<Layer>;

#[derive(Debug)]
pub struct Layer {
    pub bounds: Rectangle,
    pub quads: Vec<(Quad, Background)>,
    pub primitives: Vec<Item<Primitive>>,
    pub images: Vec<Image>,
    pub text: Vec<Item<Text>>,
}

impl Layer {
    pub fn draw_quad(
        &mut self,
        mut quad: Quad,
        background: Background,
        transformation: Transformation,
    ) {
        quad.bounds = quad.bounds * transformation;
        // BACKCORD port: the group fade.
        quad.border.color = crate::fade::color(quad.border.color);
        quad.shadow.color = crate::fade::color(quad.shadow.color);
        self.quads.push((quad, crate::fade::background(background)));
    }

    pub fn draw_paragraph(
        &mut self,
        paragraph: &Paragraph,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let paragraph = Text::Paragraph {
            paragraph: paragraph.downgrade(),
            position,
            // BACKCORD port: the group fade.
            color: crate::fade::color(color),
            clip_bounds,
            transformation,
        };

        self.text.push(Item::Live(paragraph));
    }

    pub fn draw_editor(
        &mut self,
        editor: &Editor,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let editor = Text::Editor {
            editor: editor.downgrade(),
            position,
            // BACKCORD port: the group fade.
            color: crate::fade::color(color),
            clip_bounds,
            transformation,
        };

        self.text.push(Item::Live(editor));
    }

    pub fn draw_text(
        &mut self,
        text: core::Text,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let text = Text::Cached {
            content: text.content,
            bounds: Rectangle::new(position, text.bounds) * transformation,
            color: crate::fade::color(color),
            size: text.size * transformation.scale_factor(),
            line_height: text.line_height.to_absolute(text.size)
                * transformation.scale_factor(),
            font: text.font,
            align_x: text.align_x,
            align_y: text.align_y,
            shaping: text.shaping,
            clip_bounds: clip_bounds * transformation,
        };

        self.text.push(Item::Live(text));
    }

    pub fn draw_text_raw(
        &mut self,
        mut raw: graphics::text::Raw,
        transformation: Transformation,
    ) {
        raw.color = crate::fade::color(raw.color);
        let raw = Text::Raw {
            raw,
            transformation,
        };

        self.text.push(Item::Live(raw));
    }

    pub fn draw_text_group(
        &mut self,
        text: Vec<Text>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        self.text
            .push(Item::Group(text, clip_bounds, transformation));
    }

    pub fn draw_text_cache(
        &mut self,
        text: Arc<[Text]>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        self.text
            .push(Item::Cached(text, clip_bounds, transformation));
    }

    pub fn draw_image(&mut self, image: Image, transformation: Transformation) {
        match image {
            Image::Raster {
                image,
                bounds,
                clip_bounds,
            } => {
                self.draw_raster(image, bounds, clip_bounds, transformation);
            }
            Image::Vector {
                svg,
                bounds,
                clip_bounds,
            } => {
                self.draw_svg(svg, bounds, clip_bounds, transformation);
            }
        }
    }

    pub fn draw_raster(
        &mut self,
        image: core::Image,
        bounds: Rectangle,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let image = Image::Raster {
            image: core::Image {
                // BACKCORD port: Appearance's corner roundness.
                border_radius: crate::corners::corners(
                    image.border_radius,
                    bounds,
                ) * transformation.scale_factor(),
                opacity: image.opacity * crate::fade::fade(),
                ..image
            },
            bounds: bounds * transformation,
            clip_bounds: clip_bounds * transformation,
        };

        self.images.push(image);
    }

    pub fn draw_svg(
        &mut self,
        mut svg: Svg,
        bounds: Rectangle,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        svg.opacity *= crate::fade::fade();
        let svg = Image::Vector {
            svg,
            bounds: bounds * transformation,
            clip_bounds: clip_bounds * transformation,
        };

        self.images.push(svg);
    }

    pub fn draw_primitive_group(
        &mut self,
        primitives: Vec<Primitive>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        self.primitives.push(Item::Group(
            primitives,
            clip_bounds * transformation,
            transformation,
        ));
    }

    pub fn draw_primitive_cache(
        &mut self,
        primitives: Arc<[Primitive]>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        self.primitives.push(Item::Cached(
            primitives,
            clip_bounds * transformation,
            transformation,
        ));
    }

    /// BACKCORD port (patch 30): the regions that differ between two layers,
    /// drawn one in the other's place, each inside the layer it's in. Stock
    /// took a layer whose bounds moved, and one that came or went, whole: a
    /// tooltip's covers the window. It also counted what a layer's bounds
    /// hide, so a moving picture scrolled out of its list was still drawn
    /// round.
    fn damage(previous: &Self, current: &Self, regions: &mut Vec<Rectangle>) {
        if previous.bounds != current.bounds {
            previous.reach(regions);
            current.reach(regions);
            return;
        }

        let from = regions.len();
        changed(
            &previous.quads,
            &current.quads,
            |a, b| a == b,
            quad_reach,
            regions,
        );
        changed(
            &previous.text,
            &current.text,
            |a, b| {
                let (one, other) = (a.as_slice(), b.as_slice());
                a.transformation() == b.transformation()
                    && one.len() == other.len()
                    && one.iter().zip(other).all(|(a, b)| same_text(a, b))
            },
            text_reach,
            regions,
        );
        changed(
            &previous.primitives,
            &current.primitives,
            same_primitives,
            primitive_reach,
            regions,
        );
        changed(
            &previous.images,
            &current.images,
            same_image,
            image_reach,
            regions,
        );
        clip(regions, from, current.bounds);
    }

    /// Where all that's in the layer shows.
    fn reach(&self, regions: &mut Vec<Rectangle>) {
        let from = regions.len();
        self.quads.iter().for_each(|quad| quad_reach(quad, regions));
        self.text.iter().for_each(|text| text_reach(text, regions));
        self.primitives
            .iter()
            .for_each(|primitive| primitive_reach(primitive, regions));
        self.images
            .iter()
            .for_each(|image| image_reach(image, regions));
        clip(regions, from, self.bounds);
    }

    /// How many things it draws.
    pub fn items(&self) -> usize {
        self.quads.len()
            + self.primitives.len()
            + self.images.len()
            + self.text.len()
    }

    /// Whether it looks to be the same layer as `other`, a frame apart:
    /// as many of each thing in the same place.
    fn alike(&self, other: &Self) -> bool {
        self.bounds == other.bounds
            && self.quads.len() == other.quads.len()
            && self.primitives.len() == other.primitives.len()
            && self.images.len() == other.images.len()
            && self.text.len() == other.text.len()
    }
}

/// BACKCORD port (patch 30): the regions that differ between two frames'
/// layers. Stock paired layers, and what's in them, by their place in the
/// list, so one more near its start (a row's hover, a tooltip, a particle)
/// moved all after it along, and the whole window differed.
pub fn damage(previous: &[Layer], current: &[Layer]) -> Vec<Rectangle> {
    let mut regions = Vec::new();
    // As many as before are the same ones, each compared with itself.
    let (front, back) = if previous.len() == current.len() {
        (previous.len(), 0)
    } else {
        ends(previous, current, Layer::alike)
    };
    let (gone, come) = (
        &previous[front..previous.len() - back],
        &current[front..current.len() - back],
    );
    let shared = gone.len().min(come.len());
    let pairs = previous[..front]
        .iter()
        .zip(current)
        .chain(gone.iter().zip(come))
        .chain(
            previous[previous.len() - back..]
                .iter()
                .zip(&current[current.len() - back..]),
        );
    for (previous, current) in pairs {
        Layer::damage(previous, current, &mut regions);
    }
    for layer in gone[shared..].iter().chain(&come[shared..]) {
        layer.reach(&mut regions);
    }
    regions
}

/// How many of two lists' items are the same from the start on, and how many
/// of the rest from the end back.
fn ends<T>(
    previous: &[T],
    current: &[T],
    same: impl Fn(&T, &T) -> bool,
) -> (usize, usize) {
    let front = previous
        .iter()
        .zip(current)
        .take_while(|(a, b)| same(a, b))
        .count();
    let back = previous[front..]
        .iter()
        .rev()
        .zip(current[front..].iter().rev())
        .take_while(|(a, b)| same(a, b))
        .count();
    (front, back)
}

/// Adds to `regions` where the items that differ between two lists are. The
/// same ones are still in the same order, so the rest is drawn as it was.
fn changed<T>(
    previous: &[T],
    current: &[T],
    same: impl Fn(&T, &T) -> bool,
    reach: impl Fn(&T, &mut Vec<Rectangle>),
    regions: &mut Vec<Rectangle>,
) {
    let (front, back) = ends(previous, current, &same);
    let gone = &previous[front..previous.len() - back];
    let come = &current[front..current.len() - back];
    let shared = gone.len().min(come.len());
    for (a, b) in gone.iter().zip(come) {
        if !same(a, b) {
            reach(a, regions);
            reach(b, regions);
        }
    }
    for item in gone[shared..].iter().chain(&come[shared..]) {
        reach(item, regions);
    }
}

/// Leaves of the regions from `from` on what's inside `bounds`.
fn clip(regions: &mut Vec<Rectangle>, from: usize, bounds: Rectangle) {
    let mut kept = from;
    for at in from..regions.len() {
        if let Some(region) = regions[at].intersection(&bounds) {
            regions[kept] = region;
            kept += 1;
        }
    }
    regions.truncate(kept);
}

/// BACKCORD port (patch 15): with its shadow's reach. Stock counted the quad
/// alone, so where a raised panel shrank or moved (mention suggestions
/// narrowing as a name is typed), the old shadow outside the new one stayed
/// on screen.
fn quad_reach((quad, _): &(Quad, Background), regions: &mut Vec<Rectangle>) {
    let reach = crate::engine::shadow_reach(quad)
        .map_or(quad.bounds, |reach| reach.union(&quad.bounds));
    regions.push(reach.expand(1.0));
}

fn image_reach(image: &Image, regions: &mut Vec<Rectangle>) {
    regions.push(image.bounds().expand(1.0));
}

fn text_reach(item: &Item<Text>, regions: &mut Vec<Rectangle>) {
    let transformation = item.transformation();
    regions.extend(
        item.as_slice()
            .iter()
            .filter_map(text_bounds)
            // A slanted letter or an emoji leans past its line's ends.
            .map(|bounds| bounds.expand(2.0) * transformation),
    );
}

/// BACKCORD port (patch 37): whether two texts draw the same words in the same
/// way. `Text`'s own `==` won't do alone: two paragraphs of the same size are
/// equal to it whatever they say, so where rows changed places a name as wide
/// as the one before it wasn't drawn. A paragraph that changes is another
/// allocation, so here it's the same one or it isn't equal.
fn same_text(a: &Text, b: &Text) -> bool {
    a == b
        && match (a, b) {
            (
                Text::Paragraph { paragraph: a, .. },
                Text::Paragraph { paragraph: b, .. },
            ) => a
                .upgrade()
                .zip(b.upgrade())
                .is_some_and(|(a, b)| std::ptr::eq(a.buffer(), b.buffer())),
            _ => true,
        }
}

/// Where a text shows. BACKCORD port (patch 30): one laid out as it's drawn
/// is placed by its middle or its end when it's aligned so; stock took
/// where that is for its left and top.
fn text_bounds(text: &Text) -> Option<Rectangle> {
    let Text::Cached {
        bounds,
        align_x,
        align_y,
        clip_bounds,
        ..
    } = text
    else {
        return text.visible_bounds();
    };
    let across = match align_x {
        core::text::Alignment::Center => 0.5,
        core::text::Alignment::Right => 1.0,
        core::text::Alignment::Default
        | core::text::Alignment::Left
        | core::text::Alignment::Justified => 0.0,
    };
    let down = match align_y {
        core::alignment::Vertical::Top => 0.0,
        core::alignment::Vertical::Center => 0.5,
        core::alignment::Vertical::Bottom => 1.0,
    };
    // One with no limit may be anywhere in its clip.
    let (x, width) = if bounds.width.is_finite() {
        (bounds.x - bounds.width * across, bounds.width)
    } else {
        (clip_bounds.x, clip_bounds.width)
    };
    let (y, height) = if bounds.height.is_finite() {
        (bounds.y - bounds.height * down, bounds.height)
    } else {
        (clip_bounds.y, clip_bounds.height)
    };
    Rectangle {
        x,
        y,
        width,
        height,
    }
    .intersection(clip_bounds)
}

fn primitive_reach(item: &Item<Primitive>, regions: &mut Vec<Rectangle>) {
    match item {
        Item::Live(primitive) => regions.push(primitive.visible_bounds()),
        Item::Group(primitives, group_bounds, transformation) => {
            regions.extend(
                primitives
                    .iter()
                    .map(|primitive| {
                        primitive.visible_bounds() * *transformation
                    })
                    .filter_map(|bounds| bounds.intersection(group_bounds)),
            );
        }
        Item::Cached(_primitives, bounds, _transformation) => {
            regions.push(*bounds);
        }
    }
}

fn same_primitives(a: &Item<Primitive>, b: &Item<Primitive>) -> bool {
    match (a, b) {
        (
            Item::Cached(cache_a, bounds_a, transformation_a),
            Item::Cached(cache_b, bounds_b, transformation_b),
        ) => {
            Arc::ptr_eq(cache_a, cache_b)
                && bounds_a == bounds_b
                && transformation_a == transformation_b
        }
        _ => false,
    }
}

/// BACKCORD port (patch 30): whether two pictures drawn are the same, told
/// by their handles' ids: no two handles share one unless one was cloned
/// from the other. Stock went on to compare their pixels, so every frame of
/// anything moving read every picture on the screen from end to end.
fn same_image(a: &Image, b: &Image) -> bool {
    match (a, b) {
        (
            Image::Raster {
                image: a,
                bounds: bounds_a,
                clip_bounds: clip_a,
            },
            Image::Raster {
                image: b,
                bounds: bounds_b,
                clip_bounds: clip_b,
            },
        ) => {
            a.handle.id() == b.handle.id()
                && bounds_a == bounds_b
                && clip_a == clip_b
                && a.opacity == b.opacity
                && a.rotation == b.rotation
                && a.border_radius == b.border_radius
                && a.filter_method == b.filter_method
                && a.snap == b.snap
        }
        _ => a == b,
    }
}

/// BACKCORD port (patch 35): `clone_from` keeps the lists' room, as each
/// frame's layers are kept in place of those of one no longer needed.
impl Clone for Layer {
    fn clone(&self) -> Self {
        Self {
            bounds: self.bounds,
            quads: self.quads.clone(),
            primitives: self.primitives.clone(),
            images: self.images.clone(),
            text: self.text.clone(),
        }
    }

    fn clone_from(&mut self, source: &Self) {
        self.bounds = source.bounds;
        self.quads.clone_from(&source.quads);
        self.primitives.clone_from(&source.primitives);
        self.images.clone_from(&source.images);
        self.text.clone_from(&source.text);
    }
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            bounds: Rectangle::INFINITE,
            quads: Vec::new(),
            primitives: Vec::new(),
            text: Vec::new(),
            images: Vec::new(),
        }
    }
}

impl graphics::Layer for Layer {
    fn with_bounds(bounds: Rectangle) -> Self {
        Self {
            bounds,
            ..Self::default()
        }
    }

    fn bounds(&self) -> Rectangle {
        self.bounds
    }

    fn flush(&mut self) {}

    fn resize(&mut self, bounds: Rectangle) {
        self.bounds = bounds;
    }

    fn reset(&mut self) {
        self.bounds = Rectangle::INFINITE;

        self.quads.clear();
        self.primitives.clear();
        self.text.clear();
        self.images.clear();
    }

    fn start(&self) -> usize {
        if !self.quads.is_empty() {
            return 1;
        }

        if !self.primitives.is_empty() {
            return 2;
        }

        if !self.images.is_empty() {
            return 3;
        }

        if !self.text.is_empty() {
            return 4;
        }

        usize::MAX
    }

    fn end(&self) -> usize {
        if !self.text.is_empty() {
            return 4;
        }

        if !self.images.is_empty() {
            return 3;
        }

        if !self.primitives.is_empty() {
            return 2;
        }

        if !self.quads.is_empty() {
            return 1;
        }

        0
    }

    fn merge(&mut self, layer: &mut Self) {
        self.quads.append(&mut layer.quads);
        self.primitives.append(&mut layer.primitives);
        self.text.append(&mut layer.text);
        self.images.append(&mut layer.images);
    }
}

#[derive(Debug, Clone)]
pub enum Item<T> {
    Live(T),
    Group(Vec<T>, Rectangle, Transformation),
    Cached(Arc<[T]>, Rectangle, Transformation),
}

impl<T> Item<T> {
    pub fn transformation(&self) -> Transformation {
        match self {
            Item::Live(_) => Transformation::IDENTITY,
            Item::Group(_, _, transformation)
            | Item::Cached(_, _, transformation) => *transformation,
        }
    }

    pub fn clip_bounds(&self) -> Rectangle {
        match self {
            Item::Live(_) => Rectangle::INFINITE,
            Item::Group(_, clip_bounds, _)
            | Item::Cached(_, clip_bounds, _) => *clip_bounds,
        }
    }

    pub fn as_slice(&self) -> &[T] {
        match self {
            Item::Live(item) => std::slice::from_ref(item),
            Item::Group(group, _, _) => group.as_slice(),
            Item::Cached(cache, _, _) => cache,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Size;
    use crate::core::image::Handle;
    use crate::core::text::{LineHeight, Paragraph as _, Shaping, Wrapping};

    const WINDOW: Rectangle = Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 800.0,
    };

    fn at(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(width, height))
    }

    fn layer(bounds: Rectangle, quads: &[Rectangle]) -> Layer {
        Layer {
            bounds,
            quads: quads
                .iter()
                .map(|bounds| {
                    let quad = Quad {
                        bounds: *bounds,
                        ..Quad::default()
                    };
                    (quad, Background::Color(Color::WHITE))
                })
                .collect(),
            ..Layer::default()
        }
    }

    #[test]
    fn one_more_thing_leaves_those_after_it_alone() {
        let rows: Vec<_> = (0..20_u8)
            .map(|row| at(0.0, f32::from(row) * 40.0, 200.0, 38.0))
            .collect();
        let mut more = rows.clone();
        more.insert(3, at(400.0, 300.0, 10.0, 10.0));
        let (rows, more) = ([layer(WINDOW, &rows)], [layer(WINDOW, &more)]);
        let new = [at(399.0, 299.0, 12.0, 12.0)];
        assert_eq!(damage(&rows, &more), new);
        assert_eq!(damage(&more, &rows), new);
        assert!(damage(&rows, &rows).is_empty());
    }

    #[test]
    fn a_layer_that_comes_differs_where_it_draws() {
        let list = layer(at(0.0, 0.0, 300.0, 800.0), &[at(5.0, 5.0, 50.0, 50.0)]);
        let ground = layer(WINDOW, &[WINDOW]);
        let tip = layer(WINDOW, &[at(600.0, 100.0, 80.0, 20.0)]);
        let before = [ground.clone(), list.clone()];
        let after = [ground, tip, list];
        let shown = [at(599.0, 99.0, 82.0, 22.0)];
        assert_eq!(damage(&before, &after), shown);
        assert_eq!(damage(&after, &before), shown);
    }

    #[test]
    fn what_a_layer_hides_does_not_differ() {
        let list = at(0.0, 100.0, 300.0, 200.0);
        let moved = |y| [layer(list, &[at(10.0, y, 40.0, 40.0)])];
        // Scrolled out above the list, then half in.
        assert!(damage(&moved(20.0), &moved(25.0)).is_empty());
        assert_eq!(
            damage(&moved(20.0), &moved(80.0)),
            [at(9.0, 100.0, 42.0, 21.0)]
        );
    }

    #[test]
    fn a_picture_is_told_by_its_handle_and_how_it_is_drawn() {
        let handle = Handle::from_rgba(1, 1, vec![0_u8, 0, 0, 255]);
        let twin = Handle::from_rgba(1, 1, vec![0_u8, 0, 0, 255]);
        let picture = |handle: &Handle, x: f32, opacity: f32| Image::Raster {
            image: core::Image::new(handle.clone()).opacity(opacity),
            bounds: at(x, 0.0, 40.0, 40.0),
            clip_bounds: WINDOW,
        };
        let drawn = picture(&handle, 0.0, 1.0);
        assert!(same_image(&drawn, &picture(&handle, 0.0, 1.0)));
        assert!(!same_image(&drawn, &picture(&handle, 1.0, 1.0)));
        assert!(!same_image(&drawn, &picture(&handle, 0.0, 0.5)));
        // The same pixels under another id: a moving picture's next frame.
        assert!(!same_image(&drawn, &picture(&twin, 0.0, 1.0)));
    }

    /// BACKCORD port (patch 37): rows that change places are drawn again
    /// though their words are as wide, and one that stays isn't.
    #[test]
    fn other_words_of_the_same_size_differ() {
        // As wide as their first line, whatever the font.
        let words = |content: &str| {
            Paragraph::with_text(core::Text {
                content,
                bounds: Size::new(300.0, 100.0),
                size: core::Pixels(14.0),
                line_height: LineHeight::default(),
                font: core::Font::DEFAULT,
                align_x: core::text::Alignment::Default,
                align_y: core::alignment::Vertical::Top,
                shaping: Shaping::Basic,
                wrapping: Wrapping::None,
            })
        };
        let shown = |paragraph: &Paragraph| Text::Paragraph {
            paragraph: paragraph.downgrade(),
            position: Point::new(10.0, 20.0),
            color: Color::WHITE,
            clip_bounds: WINDOW,
            transformation: Transformation::IDENTITY,
        };
        let frame = |paragraph: &Paragraph| {
            [Layer {
                bounds: WINDOW,
                text: vec![Item::Live(shown(paragraph))],
                ..Layer::default()
            }]
        };
        let (one, other) = (words("the widest line\nold"), words("the widest line\nnew"));
        assert!(shown(&one) == shown(&other), "equal to iced");
        assert!(!damage(&frame(&one), &frame(&other)).is_empty());
        assert!(damage(&frame(&one), &frame(&one)).is_empty());
    }
}
