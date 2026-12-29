use crate::core::{
    self, Background, Color, Point, Rectangle, Svg, Transformation, renderer,
};
use crate::graphics;
use crate::graphics::Mesh;
use crate::graphics::color;
use crate::graphics::layer;
use crate::graphics::mesh;
use crate::graphics::text::{Editor, Paragraph};
use crate::image::{self, Image};
use crate::primitive::{self, Primitive};
use crate::quad::{self, Quad};
use crate::text::{self, Text};
use crate::triangle;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

pub type Stack = layer::Stack<Layer>;

#[cfg(test)]
thread_local! {
    /// Nothing is left out of a place for being elsewhere.
    pub(crate) static EVERYTHING: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// BACKCORD port: these pixels in units, and the pixels round them that what's
/// drawn may be softened or rounded into.
pub(crate) fn place(pixels: Rectangle<u32>, scale: f32) -> Rectangle {
    #[cfg(test)]
    if EVERYTHING.get() {
        return Rectangle::new((-1e9, -1e9).into(), (2e9, 2e9).into());
    }
    (Rectangle::<f32>::from(pixels).expand(2.0)) * (1.0 / scale)
}

/// BACKCORD port: whether nothing of a quad shows: no colour, border or
/// shadow, as a plain button's or a row's at rest. Stock had the graphics card
/// blend every pixel of it with nothing.
fn draws_nothing(quad: &renderer::Quad, background: &Background) -> bool {
    let unseen = |color: Color| color.a <= 0.0;

    matches!(background, Background::Color(color) if unseen(*color))
        && (quad.border.width <= 0.0 || unseen(quad.border.color))
        && unseen(quad.shadow.color)
}

/// BACKCORD port: where in a layer a part of the window is that moves by
/// itself ([`crate::swap::Shape`]), and how it was drawn there.
#[derive(Debug)]
struct Part {
    number: u64,
    transformation: Transformation,
    fade: f32,
    /// Its first solid quad and gradient.
    quads: [usize; 2],
    /// Its first picture.
    images: usize,
    /// Its first words: the group they're in, and their place there.
    words: [usize; 2],
}

/// BACKCORD port: where a text may draw, in units: a little past its box, as
/// letters do.
fn reach(text: &Text) -> Option<Rectangle> {
    let Text::Paragraph {
        paragraph,
        position,
        clip_bounds,
        transformation,
        ..
    } = text
    else {
        return text.visible_bounds();
    };
    Rectangle::new(*position, paragraph.min_bounds)
        .expand(text::MARGIN)
        .intersection(clip_bounds)
        .map(|bounds| bounds * *transformation)
}

#[derive(Debug)]
pub struct Layer {
    pub bounds: Rectangle,
    /// BACKCORD port: a cell, as `images` is.
    pub quads: RefCell<quad::Batch>,
    pub triangles: triangle::Batch,
    pub primitives: primitive::Batch,
    /// BACKCORD port: a cell, as new frames of moving pictures are put in a
    /// window already drawn ([`crate::swap`]) and iced's stack lends its
    /// layers unchanged.
    pub images: RefCell<image::Batch>,
    /// BACKCORD port: a cell, as `images` is.
    pub text: RefCell<text::Batch>,
    pending_meshes: Vec<Mesh>,
    pending_text: Vec<Text>,
    /// BACKCORD port: the parts in it that move by themselves.
    parts: Vec<Part>,
}

impl Layer {
    /// BACKCORD port: notes where the part being drawn begins, if one is and
    /// it draws its first thing.
    fn note_part(&mut self, transformation: Transformation) {
        if let Some(number) = crate::swap::part()
            && self.parts.last().is_none_or(|part| part.number != number)
        {
            self.parts.push(Part {
                number,
                transformation,
                fade: crate::fade::fade(),
                quads: self.quads.get_mut().place(),
                images: self.images.get_mut().len(),
                words: [self.text.get_mut().len(), self.pending_text.len()],
            });
        }
    }

    /// BACKCORD port: puts the new shapes of its parts, by their numbers, in
    /// the last ones' places, drawn as those were. They're as many, of the
    /// same kinds. `changed` gets where what they draw differs, in units.
    pub(crate) fn replace_parts(
        &self,
        new: &HashMap<u64, Arc<[crate::swap::Shape]>>,
        mut changed: Option<&mut Vec<Rectangle>>,
    ) {
        let mut differs = |at: Rectangle| {
            if let Some(changed) = changed.as_deref_mut() {
                changed.extend(at.intersection(&self.bounds));
            }
        };
        for part in &self.parts {
            let Some(shapes) = new.get(&part.number) else {
                continue;
            };
            let mut drawn = Self::default();
            let outer = crate::fade::fade();
            crate::fade::set_fade(part.fade);
            crate::swap::within(part.number, || {
                for shape in shapes.iter() {
                    drawn.draw_shape(shape, part.transformation);
                }
            });
            crate::fade::set_fade(outer);

            self.quads.borrow_mut().replace(
                part.quads,
                drawn.quads.get_mut(),
                &mut differs,
            );
            let mut images = self.images.borrow_mut();
            for (old, new) in images
                .iter_mut()
                .skip(part.images)
                .zip(drawn.images.get_mut().drain(..))
            {
                differs(image::extent(old));
                differs(image::extent(&new));
                *old = new;
            }

            // Drawn one after the other, they're all in one group.
            let [group, first] = part.words;
            let mut text = self.text.borrow_mut();
            if let Some(text::Item::Group { text, .. }) = text.get_mut(group) {
                for (old, new) in text
                    .iter_mut()
                    .skip(first)
                    .zip(drawn.pending_text.drain(..))
                {
                    for at in [reach(old), reach(&new)].into_iter().flatten() {
                        differs(at);
                    }
                    *old = new;
                }
            }
        }
    }

    /// BACKCORD port: a shape as the renderer draws it.
    pub(crate) fn draw_shape(
        &mut self,
        shape: &crate::swap::Shape,
        transformation: Transformation,
    ) {
        match shape {
            crate::swap::Shape::Quad(quad, background) => {
                let mut quad = *quad;
                quad.border.radius =
                    crate::corners::corners(quad.border.radius, quad.bounds);
                self.draw_quad(quad, *background, transformation);
            }
            crate::swap::Shape::Image(image, bounds, clip_bounds) => {
                self.draw_raster(
                    image.clone(),
                    *bounds,
                    *clip_bounds,
                    transformation,
                );
            }
            crate::swap::Shape::Text(words, position, color, clip_bounds) => {
                self.draw_paragraph(
                    words.paragraph(),
                    *position,
                    *color,
                    *clip_bounds,
                    transformation,
                );
            }
        }
    }

    /// BACKCORD port: where its boxes, pictures, texts and shaders are drawn,
    /// in units, for [`crate::tally`].
    pub(crate) fn places(&self) -> [Vec<Rectangle>; 4] {
        let mut texts = Vec::new();
        for item in self.text.borrow().iter() {
            if let text::Item::Group {
                text,
                transformation,
            } = item
            {
                texts.extend(
                    text.iter()
                        .filter_map(reach)
                        .map(|bounds| bounds * *transformation),
                );
            }
        }
        let shaders = self.primitives.iter();
        [
            self.quads.borrow().extents().collect(),
            self.images.borrow().iter().map(image::extent).collect(),
            texts,
            shaders.map(|instance| instance.bounds).collect(),
        ]
    }

    pub fn is_empty(&self) -> bool {
        self.quads.borrow().is_empty()
            && self.triangles.is_empty()
            && self.primitives.is_empty()
            && self.images.borrow().is_empty()
            && self.text.borrow().is_empty()
            && self.pending_meshes.is_empty()
            && self.pending_text.is_empty()
    }

    pub fn draw_quad(
        &mut self,
        quad: renderer::Quad,
        background: Background,
        transformation: Transformation,
    ) {
        // BACKCORD port: the group fade.
        let background = crate::fade::background(background);
        // One of a moving part keeps its place for when it shows.
        if crate::swap::part().is_none() && draws_nothing(&quad, &background) {
            return;
        }
        self.note_part(transformation);

        let bounds = quad.bounds * transformation;

        let quad = Quad {
            position: [bounds.x, bounds.y],
            size: [bounds.width, bounds.height],
            // BACKCORD port: the group fade.
            border_color: color::pack(crate::fade::color(quad.border.color)),
            border_radius: (quad.border.radius * transformation.scale_factor())
                .into(),
            border_width: quad.border.width * transformation.scale_factor(),
            shadow_color: color::pack(crate::fade::color(quad.shadow.color)),
            shadow_offset: (quad.shadow.offset * transformation.scale_factor())
                .into(),
            shadow_blur_radius: quad.shadow.blur_radius
                * transformation.scale_factor(),
            snap: quad.snap as u32,
        };

        self.quads.get_mut().add(quad, &background);
    }

    pub fn draw_paragraph(
        &mut self,
        paragraph: &Paragraph,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        self.note_part(transformation);
        let paragraph = Text::Paragraph {
            paragraph: paragraph.downgrade(),
            position,
            // BACKCORD port: the group fade.
            color: crate::fade::color(color),
            clip_bounds,
            transformation,
        };

        self.pending_text.push(paragraph);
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

        self.pending_text.push(editor);
    }

    pub fn draw_text(
        &mut self,
        text: crate::core::Text,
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

        self.pending_text.push(text);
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

        self.pending_text.push(raw);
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
        self.note_part(transformation);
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

        self.images.get_mut().push(image);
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

        self.images.get_mut().push(svg);
    }

    pub fn draw_mesh(
        &mut self,
        mut mesh: Mesh,
        transformation: Transformation,
    ) {
        match &mut mesh {
            Mesh::Solid {
                transformation: local_transformation,
                ..
            }
            | Mesh::Gradient {
                transformation: local_transformation,
                ..
            } => {
                *local_transformation = *local_transformation * transformation;
            }
        }

        self.pending_meshes.push(mesh);
    }

    pub fn draw_mesh_group(
        &mut self,
        meshes: Vec<Mesh>,
        transformation: Transformation,
    ) {
        self.flush_meshes();

        self.triangles.push(triangle::Item::Group {
            meshes,
            transformation,
        });
    }

    pub fn draw_mesh_cache(
        &mut self,
        cache: mesh::Cache,
        transformation: Transformation,
    ) {
        self.flush_meshes();

        self.triangles.push(triangle::Item::Cached {
            cache,
            transformation,
        });
    }

    pub fn draw_text_group(
        &mut self,
        text: Vec<Text>,
        transformation: Transformation,
    ) {
        self.flush_text();

        self.text.get_mut().push(text::Item::Group {
            text,
            transformation,
        });
    }

    pub fn draw_text_cache(
        &mut self,
        cache: text::Cache,
        transformation: Transformation,
    ) {
        self.flush_text();

        self.text.get_mut().push(text::Item::Cached {
            cache,
            transformation,
        });
    }

    pub fn draw_primitive(
        &mut self,
        bounds: Rectangle,
        primitive: impl Primitive,
        transformation: Transformation,
    ) {
        let bounds = bounds * transformation;

        self.primitives
            .push(primitive::Instance::new(bounds, primitive));
    }

    fn flush_meshes(&mut self) {
        if !self.pending_meshes.is_empty() {
            self.triangles.push(triangle::Item::Group {
                transformation: Transformation::IDENTITY,
                meshes: self.pending_meshes.drain(..).collect(),
            });
        }
    }

    fn flush_text(&mut self) {
        if !self.pending_text.is_empty() {
            self.text.get_mut().push(text::Item::Group {
                transformation: Transformation::IDENTITY,
                text: self.pending_text.drain(..).collect(),
            });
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

    fn flush(&mut self) {
        self.flush_meshes();
        self.flush_text();
    }

    fn resize(&mut self, bounds: Rectangle) {
        self.bounds = bounds;
    }

    fn reset(&mut self) {
        self.bounds = Rectangle::INFINITE;

        self.quads.get_mut().clear();
        self.parts.clear();
        self.triangles.clear();
        self.primitives.clear();
        self.text.get_mut().clear();
        self.images.get_mut().clear();
        self.pending_meshes.clear();
        self.pending_text.clear();
    }

    fn start(&self) -> usize {
        if !self.quads.borrow().is_empty() {
            return 1;
        }

        if !self.triangles.is_empty() {
            return 2;
        }

        if !self.primitives.is_empty() {
            return 3;
        }

        if !self.images.borrow().is_empty() {
            return 4;
        }

        if !self.text.borrow().is_empty() {
            return 5;
        }

        usize::MAX
    }

    fn end(&self) -> usize {
        if !self.text.borrow().is_empty() {
            return 5;
        }

        if !self.images.borrow().is_empty() {
            return 4;
        }

        if !self.primitives.is_empty() {
            return 3;
        }

        if !self.triangles.is_empty() {
            return 2;
        }

        if !self.quads.borrow().is_empty() {
            return 1;
        }

        0
    }

    fn merge(&mut self, layer: &mut Self) {
        // BACKCORD port: its parts' places move with what's before them.
        let [solids, gradients] = self.quads.get_mut().place();
        let images = self.images.get_mut().len();
        let groups = self.text.get_mut().len();
        self.parts.extend(layer.parts.drain(..).map(|mut part| {
            part.quads[0] += solids;
            part.quads[1] += gradients;
            part.images += images;
            part.words[0] += groups;
            part
        }));
        self.quads.get_mut().append(layer.quads.get_mut());
        self.triangles.append(&mut layer.triangles);
        self.primitives.append(&mut layer.primitives);
        self.images.get_mut().append(layer.images.get_mut());
        self.text.get_mut().append(layer.text.get_mut());
    }
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            bounds: Rectangle::INFINITE,
            quads: RefCell::default(),
            triangles: triangle::Batch::default(),
            primitives: primitive::Batch::default(),
            text: RefCell::default(),
            images: RefCell::default(),
            pending_meshes: Vec::new(),
            pending_text: Vec::new(),
            parts: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A quad with nothing to show isn't sent to the graphics card; one with
    /// a colour, a border or a shadow is.
    #[test]
    fn a_quad_of_no_colour_is_not_drawn() {
        let mut layer = Layer::default();
        let mut draw = |quad: renderer::Quad, color: Color| {
            layer.quads.get_mut().clear();
            layer.draw_quad(quad, color.into(), Transformation::IDENTITY);
            !layer.quads.get_mut().is_empty()
        };
        let plain = renderer::Quad {
            bounds: Rectangle::new(Point::ORIGIN, core::Size::new(40.0, 20.0)),
            ..renderer::Quad::default()
        };
        assert!(!draw(plain, Color::TRANSPARENT));
        assert!(draw(plain, Color::WHITE));

        let mut outlined = plain;
        outlined.border.width = 1.0;
        outlined.border.color = Color::TRANSPARENT;
        assert!(!draw(outlined, Color::TRANSPARENT));
        // It covers the edge of a fill, which shows.
        assert!(draw(outlined, Color::WHITE));
        outlined.border.color = Color::WHITE;
        assert!(draw(outlined, Color::TRANSPARENT));

        let mut raised = plain;
        raised.shadow.color = Color::BLACK;
        assert!(draw(raised, Color::TRANSPARENT));
    }
}
