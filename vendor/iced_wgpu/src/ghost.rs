//! BACKCORD port: what a widget drew, kept for the few frames it's drawn
//! again after it's gone: a popup closing, the typing line easing out, the
//! profile before under the next one. While one is recorded, everything
//! drawn on this thread is noted as well as drawn; playing it back draws it
//! through the window's renderer again, at a part of its alpha
//! (`fade.rs`). Text fields' words, meshes, cached groups and a widget's
//! own primitives (a video, frosted glass) aren't in it.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use crate::core::renderer::Quad;
use crate::core::{
    self, Background, Color, Font, Image, Point, Rectangle, Text,
    Transformation,
};
use crate::fade::{fade, set_fade};
use crate::graphics::text::Paragraph;
use crate::swap::{self, Shape};

/// Something drawn. A layer or a transformation is noted as it starts and
/// as it ends.
#[derive(Clone, Debug)]
pub(crate) enum Command {
    StartLayer(Rectangle),
    EndLayer,
    StartTransformation(Transformation),
    EndTransformation,
    /// A popup's card, which goes smaller about this point ([`card`]).
    StartCard(Point),
    EndCard,
    Quad(Quad, Background),
    Paragraph(Held, Point, Color, Rectangle),
    Text(Text, Point, Color, Rectangle),
    #[cfg(feature = "image")]
    Image(Image, Rectangle, Rectangle),
    /// A part that moves by itself, by its number.
    Part(u64, Arc<[Shape]>),
}

/// Laid out words, held: the renderer only borrows its widget's, which go
/// with it.
#[derive(Debug)]
pub struct Held(Paragraph);

impl Held {
    /// Holds `paragraph`, whose words can't change while it does.
    pub fn new(paragraph: &Paragraph) -> Self {
        Self(
            paragraph
                .downgrade()
                .upgrade()
                .expect("a paragraph is there while it's borrowed"),
        )
    }

    pub(crate) fn paragraph(&self) -> &Paragraph {
        &self.0
    }
}

/// The same laid out words. A paragraph's own `==` compares its size and
/// look, not what it says.
impl PartialEq for Held {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0.buffer(), other.0.buffer())
    }
}

impl Clone for Held {
    fn clone(&self) -> Self {
        Self::new(&self.0)
    }
}

/// What was drawn, each with how much of its alpha it had.
#[derive(Clone, Debug, Default)]
pub struct Recording(Vec<(Command, f32)>);

thread_local! {
    /// How many recordings are being made, one in another. One for each
    /// thread, as a window draws on one.
    static DEPTH: Cell<u32> = const { Cell::new(0) };
    static NOTED: RefCell<Vec<(Command, f32)>> = const { RefCell::new(Vec::new()) };
}

/// Notes what's drawn, while anything is recorded. A moving part's shapes
/// are noted as one, before they're drawn.
pub(crate) fn note(command: impl FnOnce() -> Command) {
    if DEPTH.get() > 0 && swap::part().is_none() {
        let command = (command(), fade());
        NOTED.with_borrow_mut(|noted| noted.push(command));
    }
}

/// Records what `draw` draws, as it draws it. One inside another is in
/// that one too, unless it's `apart`.
pub fn record(apart: bool, draw: impl FnOnce()) -> Recording {
    let from = NOTED.with_borrow(Vec::len);
    DEPTH.set(DEPTH.get() + 1);
    draw();
    DEPTH.set(DEPTH.get() - 1);
    NOTED.with_borrow_mut(|noted| {
        Recording(if DEPTH.get() == 0 {
            // All of it, its room too: none as large stays between two.
            std::mem::take(noted)
        } else if apart {
            noted.split_off(from)
        } else {
            noted[from..].to_vec()
        })
    })
}

/// Draws what `draw` does; recorded, it's a card that goes smaller about
/// `about` as it's played back, and what's round it (the dim) doesn't.
pub fn card(about: Point, draw: impl FnOnce()) {
    note(|| Command::StartCard(about));
    draw();
    note(|| Command::EndCard);
}

/// Draws `recording` again onto `renderer`, at `alpha` of what it had, the
/// cards in it at `size` of theirs. A card inside another goes with it.
pub fn replay<R>(
    recording: &Recording,
    renderer: &mut R,
    alpha: f32,
    size: f32,
) where
    R: core::Renderer
        + core::text::Renderer<Font = Font, Paragraph = Paragraph>
        + core::image::Renderer<Handle = core::image::Handle>,
{
    let outer = fade();
    // How many cards it's in, one in another, if they're smaller at all.
    let mut cards = 0_u32;
    let shrinks = size < 1.0;
    for (command, own) in &recording.0 {
        set_fade(outer * own * alpha);
        match command {
            Command::StartLayer(bounds) => renderer.start_layer(*bounds),
            Command::EndLayer => renderer.end_layer(),
            Command::StartTransformation(transformation) => {
                renderer.start_transformation(*transformation);
            }
            Command::EndTransformation => renderer.end_transformation(),
            Command::StartCard(about) => {
                if shrinks && cards == 0 {
                    renderer.start_transformation(
                        Transformation::translate(about.x, about.y)
                            * Transformation::scale(size)
                            * Transformation::translate(-about.x, -about.y),
                    );
                }
                cards += 1;
            }
            Command::EndCard => {
                cards -= 1;
                if shrinks && cards == 0 {
                    renderer.end_transformation();
                }
            }
            Command::Quad(quad, background) => {
                renderer.fill_quad(*quad, *background);
            }
            Command::Paragraph(paragraph, position, color, clip) => {
                renderer.fill_paragraph(&paragraph.0, *position, *color, *clip);
            }
            Command::Text(text, position, color, clip) => {
                renderer.fill_text(text.clone(), *position, *color, *clip);
            }
            #[cfg(feature = "image")]
            Command::Image(image, bounds, clip) => {
                let mut image = image.clone();
                // Its newest frame, if new ones went in the window since.
                if let Some(newest) = crate::swap::newest(&image.handle) {
                    image.handle = newest;
                }
                renderer.draw_image(image, *bounds, *clip);
            }
            Command::Part(number, shapes) => {
                // As it moved on to since, too.
                let newest = swap::newest_part(*number);
                swap::draw(renderer, newest.as_ref().unwrap_or(shapes));
            }
        }
    }
    set_fade(outer);
}
