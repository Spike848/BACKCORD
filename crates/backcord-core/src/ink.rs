//! Strokes drawn by hand, for what this account shares: on a whiteboard, or
//! over a screen. A stroke's places are parts of the picture, so it lands
//! where it was drawn at any size. The window keeps a [`Sheet`], with its
//! undo; each change is an [`Edit`], which the stream's worker takes to draw
//! the same with [`Paint`].

use serde::{Deserialize, Serialize};

/// A place in the picture: across and down it, from 0 to 65535.
pub type Spot = (u16, u16);

/// The place `across` and `down` a picture, from 0 to 1.
pub fn spot(across: f32, down: f32) -> Spot {
    let along = |part: f32| (part.clamp(0.0, 1.0) * f32::from(u16::MAX)).round() as u16;
    (along(across), along(down))
}

/// What a stroke is drawn with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    /// A line as the hand goes.
    #[default]
    Pen,
    /// These from the first place to the last.
    Line,
    Arrow,
    Rectangle,
    Ellipse,
    /// Takes ink away as the hand goes.
    Eraser,
}

impl Tool {
    /// It follows the hand, rather than going from its first place to its
    /// last.
    pub fn follows(self) -> bool {
        matches!(self, Tool::Pen | Tool::Eraser)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stroke {
    pub tool: Tool,
    /// 0xRRGGBB.
    pub colour: u32,
    /// How wide, in thousandths of the picture's height.
    pub width: u16,
    pub spots: Vec<Spot>,
}

/// A change to what's drawn, as the worker is told of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edit {
    /// These strokes alone, in place of all there were.
    Show(Vec<Stroke>),
    /// One more, over the others.
    Add(Stroke),
    /// The last one goes on through these.
    More(Vec<Spot>),
    /// The last one goes.
    Undo,
}

/// Does `edit` to `strokes`.
pub fn change(strokes: &mut Vec<Stroke>, edit: Edit) {
    match edit {
        Edit::Show(all) => *strokes = all,
        Edit::Add(stroke) => strokes.push(stroke),
        Edit::More(spots) => {
            if let Some(last) = strokes.last_mut() {
                last.spots.extend(spots);
            }
        }
        Edit::Undo => {
            strokes.pop();
        }
    }
}

/// What was done, to undo.
#[derive(Clone, Debug)]
enum Done {
    Drew,
    /// All of these cleared.
    Cleared(Vec<Stroke>),
}

/// What was undone, to do again.
#[derive(Clone, Debug)]
enum Undone {
    Draw(Stroke),
    Clear,
}

/// Strokes one over the other, with what undoes and redoes them. Each change
/// gives the [`Edit`] that does the same elsewhere, none where there's
/// nothing to do.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    strokes: Vec<Stroke>,
    done: Vec<Done>,
    undone: Vec<Undone>,
    /// The last stroke may still go on.
    drawing: bool,
}

impl Sheet {
    /// Whether the last stroke may still go on: not once anything else was
    /// done since it began.
    pub fn drawing(&self) -> bool {
        self.drawing
    }

    /// The hand leaves the sheet: what comes of its stroke isn't for here.
    pub fn lift(&mut self) {
        self.drawing = false;
    }

    pub fn strokes(&self) -> &[Stroke] {
        &self.strokes
    }

    pub fn is_empty(&self) -> bool {
        self.strokes.is_empty()
    }

    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Everything on it, for who has none of it yet.
    pub fn shown(&self) -> Edit {
        Edit::Show(self.strokes.clone())
    }

    /// A new stroke, whole or only begun.
    pub fn begin(&mut self, stroke: Stroke) -> Edit {
        self.drawing = true;
        self.undone.clear();
        self.done.push(Done::Drew);
        self.strokes.push(stroke.clone());
        Edit::Add(stroke)
    }

    /// The stroke begun last goes on.
    pub fn more(&mut self, spots: Vec<Spot>) -> Option<Edit> {
        if spots.is_empty() || !self.drawing {
            return None;
        }
        let last = self.strokes.last_mut()?;
        last.spots.extend_from_slice(&spots);
        Some(Edit::More(spots))
    }

    pub fn undo(&mut self) -> Option<Edit> {
        self.lift();
        match self.done.pop()? {
            Done::Drew => {
                self.undone.push(Undone::Draw(self.strokes.pop()?));
                Some(Edit::Undo)
            }
            Done::Cleared(strokes) => {
                self.strokes = strokes;
                self.undone.push(Undone::Clear);
                Some(self.shown())
            }
        }
    }

    pub fn redo(&mut self) -> Option<Edit> {
        self.lift();
        match self.undone.pop()? {
            Undone::Draw(stroke) => {
                self.done.push(Done::Drew);
                self.strokes.push(stroke.clone());
                Some(Edit::Add(stroke))
            }
            Undone::Clear => {
                let cleared = std::mem::take(&mut self.strokes);
                self.done.push(Done::Cleared(cleared));
                Some(self.shown())
            }
        }
    }

    /// Clears it, which can be undone.
    pub fn clear(&mut self) -> Option<Edit> {
        self.lift();
        if self.strokes.is_empty() {
            return None;
        }
        self.undone.clear();
        let cleared = std::mem::take(&mut self.strokes);
        self.done.push(Done::Cleared(cleared));
        Some(self.shown())
    }
}

/// The lines `stroke` is made of in a picture `width` by `height`, in
/// pixels, its first places before `from` left out for one that follows the
/// hand, and half how wide they are.
pub fn lines(stroke: &Stroke, (width, height): (u32, u32), from: usize) -> (Vec<Line>, f32) {
    let place = |spot: &Spot| {
        let along = |part: u16, whole: u32| f32::from(part) / f32::from(u16::MAX) * whole as f32;
        (along(spot.0, width), along(spot.1, height))
    };
    let half = (f32::from(stroke.width) / 2000.0 * height as f32).max(0.75);
    let (Some(first), Some(last)) = (stroke.spots.first(), stroke.spots.last()) else {
        return (Vec::new(), half);
    };
    let (a, b) = (place(first), place(last));
    let lines = match stroke.tool {
        Tool::Pen | Tool::Eraser => {
            // From the place before, so what's drawn goes on from there.
            let spots = &stroke.spots[from.saturating_sub(1).min(stroke.spots.len() - 1)..];
            if let [only] = spots {
                vec![(place(only), place(only))]
            } else {
                spots
                    .windows(2)
                    .map(|two| (place(&two[0]), place(&two[1])))
                    .collect()
            }
        }
        Tool::Line => vec![(a, b)],
        Tool::Arrow => {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let long = dx.hypot(dy);
            if long < 1.0 {
                return (vec![(a, b)], half);
            }
            let head = (half * 9.0).min(long / 2.0);
            let (dx, dy) = (dx / long * head, dy / long * head);
            // Half as far aside as it goes back.
            let side = |way: f32| (b.0 - dx - dy * 0.5 * way, b.1 - dy + dx * 0.5 * way);
            vec![(a, b), (b, side(1.0)), (b, side(-1.0))]
        }
        Tool::Rectangle => {
            let (c, d) = ((b.0, a.1), (a.0, b.1));
            vec![(a, c), (c, b), (b, d), (d, a)]
        }
        Tool::Ellipse => {
            const SIDES: u16 = 96;
            let middle = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let reach = ((b.0 - a.0) / 2.0, (b.1 - a.1) / 2.0);
            let at = |side: u16| {
                let turn = f32::from(side) / f32::from(SIDES) * std::f32::consts::TAU;
                (
                    middle.0 + reach.0 * turn.cos(),
                    middle.1 + reach.1 * turn.sin(),
                )
            };
            (0..SIDES).map(|side| (at(side), at(side + 1))).collect()
        }
    };
    (lines, half)
}

/// A line's two ends, in pixels.
pub type Line = ((f32, f32), (f32, f32));

/// Strokes drawn into pixels, B, G, R, A in memory as screens are captured:
/// on a paper of one colour, or on nothing, to lay over a picture
/// ([`Paint::lay`]), its alpha apart from its colours.
pub struct Paint {
    width: u32,
    height: u32,
    /// Its rows, and one more ([`Paint::with_spare_row`]).
    pixels: Vec<u8>,
    paper: Option<u32>,
    /// The size of the picture the strokes are in, and where in it the
    /// pixels start: all of it, from its corner, unless [`Paint::aim`] says.
    whole: (u32, u32),
    start: (f32, f32),
    /// How much of the stroke being drawn each pixel has, so its lines
    /// don't thicken where one goes on from another.
    covered: Vec<u8>,
    /// Where that isn't nothing: left, top, right and bottom.
    touched: Option<[u32; 4]>,
    /// Where the pixels changed since [`Paint::take_changed`], the same way.
    changed: Option<[u32; 4]>,
    /// Strokes went: all of it is drawn anew before it's looked at.
    stale: bool,
}

impl Paint {
    pub fn new(width: u32, height: u32, paper: Option<u32>) -> Self {
        let count = width as usize * height as usize;
        let mut paint = Self {
            width,
            height,
            pixels: vec![0; (count + width as usize) * 4],
            paper,
            whole: (width, height),
            start: (0.0, 0.0),
            covered: vec![0; count],
            touched: None,
            changed: None,
            stale: false,
        };
        paint.clear();
        paint
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Has the pixels be the part from `start` of a picture as large as
    /// `whole`, from the next stroke drawn on.
    pub fn aim(&mut self, whole: (u32, u32), start: (f32, f32)) {
        (self.whole, self.start) = (whole, start);
    }

    /// Its rows one after the other.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels[..self.width as usize * self.height as usize * 4]
    }

    /// [`Paint::pixels`] and a row more: converting a part of it from the
    /// last row's middle reads no further than there is.
    pub fn with_spare_row(&self) -> &[u8] {
        &self.pixels
    }

    /// The box all that changed since last asked is in: left, top, right
    /// and bottom; none for nothing.
    pub fn take_changed(&mut self) -> Option<[u32; 4]> {
        self.changed.take()
    }

    fn clear(&mut self) {
        self.changed = Some([0, 0, self.width, self.height]);
        let empty = match self.paper {
            Some(paper) => {
                let [_, red, green, blue] = paper.to_be_bytes();
                [blue, green, red, 255]
            }
            None => [0; 4],
        };
        for pixel in self.pixels.chunks_exact_mut(4) {
            pixel.copy_from_slice(&empty);
        }
    }

    /// Draws `strokes` alone.
    pub fn show(&mut self, strokes: &[Stroke]) {
        self.stale = false;
        self.clear();
        for stroke in strokes {
            self.draw(stroke, 0);
        }
    }

    /// Draws a stroke over what's there; one that follows the hand and was
    /// drawn last goes on from its place `from`, 0 for a new one.
    pub fn draw(&mut self, stroke: &Stroke, from: usize) {
        if from == 0 {
            self.lift();
        }
        let (lines, half) = lines(stroke, self.whole, from);
        let (left, top) = self.start;
        for (a, b) in lines {
            let (a, b) = ((a.0 - left, a.1 - top), (b.0 - left, b.1 - top));
            self.line(a, b, half, stroke);
        }
    }

    /// Does `edit` to `strokes` ([`change`]), which are drawn here, and draws
    /// what it adds; what it takes away waits for [`Paint::refresh`], so
    /// many undone at once cost one drawing.
    pub fn change(&mut self, strokes: &mut Vec<Stroke>, edit: Edit) {
        let before = match &edit {
            Edit::More(_) => strokes.last().map_or(0, |last| last.spots.len()),
            _ => 0,
        };
        self.stale |= matches!(edit, Edit::Show(_) | Edit::Undo);
        change(strokes, edit);
        if !self.stale
            && let Some(last) = strokes.last()
        {
            self.draw(last, if last.tool.follows() { before } else { 0 });
        }
    }

    /// Draws `strokes` anew if any of them went.
    pub fn refresh(&mut self, strokes: &[Stroke]) {
        if self.stale {
            self.show(strokes);
        }
    }

    /// The last stroke is whole: the next covers it.
    fn lift(&mut self) {
        let Some([left, top, right, bottom]) = self.touched.take() else {
            return;
        };
        for y in top..bottom {
            let row = y as usize * self.width as usize;
            self.covered[row + left as usize..row + right as usize].fill(0);
        }
    }

    /// A line from `a` to `b` with round ends, `half` wide each side.
    fn line(&mut self, a: (f32, f32), b: (f32, f32), half: f32, stroke: &Stroke) {
        let reach = half + 1.0;
        let along = |low: f32, high: f32, whole: u32| {
            let start = (low - reach).floor().clamp(0.0, whole as f32) as u32;
            (start, (high + reach).ceil().clamp(0.0, whole as f32) as u32)
        };
        let (left, right) = along(a.0.min(b.0), a.0.max(b.0), self.width);
        let (top, bottom) = along(a.1.min(b.1), a.1.max(b.1), self.height);
        if left >= right || top >= bottom {
            return;
        }
        let with = |before: Option<[u32; 4]>| match before {
            Some([x, y, z, w]) => [x.min(left), y.min(top), z.max(right), w.max(bottom)],
            None => [left, top, right, bottom],
        };
        self.touched = Some(with(self.touched));
        self.changed = Some(with(self.changed));
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let square = dx * dx + dy * dy;
        let [_, red, green, blue] = stroke.colour.to_be_bytes();
        let erases = stroke.tool == Tool::Eraser;
        for y in top..bottom {
            let down = y as f32 + 0.5 - a.1;
            // Only the pixels of the row that may be near it.
            let (mut start, mut end) = (left, right);
            if dy.abs() > 0.001 {
                let middle = a.0 + down * dx / dy;
                let wide = reach * square.sqrt() / dy.abs();
                start = start.max((middle - wide).floor().max(0.0) as u32);
                end = end.min((middle + wide).ceil().max(0.0) as u32);
            }
            for x in start..end {
                let across = x as f32 + 0.5 - a.0;
                let part = if square > 0.0 {
                    ((across * dx + down * dy) / square).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let far = (across - part * dx).hypot(down - part * dy);
                let cover = (half + 0.5 - far).clamp(0.0, 1.0);
                let at = y as usize * self.width as usize + x as usize;
                let had = f32::from(self.covered[at]) / 255.0;
                if cover <= had {
                    continue;
                }
                self.covered[at] = (cover * 255.0).round() as u8;
                // As much more as takes it from what it had to what it has.
                let more = (cover - had) / (1.0 - had);
                let pixel = &mut self.pixels[at * 4..at * 4 + 4];
                if erases && self.paper.is_none() {
                    pixel[3] = (f32::from(pixel[3]) * (1.0 - more)).round() as u8;
                    continue;
                }
                let ink = match self.paper {
                    Some(paper) if erases => {
                        let [_, red, green, blue] = paper.to_be_bytes();
                        [blue, green, red]
                    }
                    _ => [blue, green, red],
                };
                let under = f32::from(pixel[3]) / 255.0 * (1.0 - more);
                let alpha = more + under;
                for (channel, ink) in pixel.iter_mut().zip(ink) {
                    let mixed = f32::from(ink) * more + f32::from(*channel) * under;
                    *channel = (mixed / alpha).round() as u8;
                }
                pixel[3] = (alpha * 255.0).round() as u8;
            }
        }
    }

    /// Lays what's drawn over `picture`, B, G, R, A of the same size with
    /// rows `stride` bytes apart.
    pub fn lay(&self, picture: &mut [u8], stride: usize) {
        let row = self.width as usize * 4;
        if row == 0 {
            return;
        }
        for (ink, into) in self
            .pixels()
            .chunks_exact(row)
            .zip(picture.chunks_mut(stride))
        {
            for (ink, into) in ink.chunks_exact(4).zip(into.chunks_exact_mut(4)) {
                let alpha = u16::from(ink[3]);
                if alpha == 0 {
                    continue;
                }
                for (into, ink) in into.iter_mut().zip(&ink[..3]) {
                    let mixed = u16::from(*ink) * alpha + u16::from(*into) * (255 - alpha);
                    *into = ((mixed + 127) / 255) as u8;
                }
            }
        }
    }
}

/// `strokes` on `paper` as a PNG `width` by `height`.
pub fn png(strokes: &[Stroke], (width, height): (u32, u32), paper: u32) -> Result<Vec<u8>, String> {
    let mut paint = Paint::new(width, height, Some(paper));
    paint.show(strokes);
    let rgb: Vec<u8> = paint
        .pixels()
        .chunks_exact(4)
        .flat_map(|pixel| [pixel[2], pixel[1], pixel[0]])
        .collect();
    let mut made = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut made);
    image::ImageEncoder::write_image(encoder, &rgb, width, height, image::ExtendedColorType::Rgb8)
        .map_err(|error| error.to_string())?;
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(tool: Tool, spots: &[(f32, f32)]) -> Stroke {
        Stroke {
            tool,
            colour: 0x0020_4060,
            width: 40,
            spots: spots.iter().map(|(x, y)| spot(*x, *y)).collect(),
        }
    }

    /// The pixel at a part of the picture.
    fn at(paint: &Paint, across: f32, down: f32) -> [u8; 4] {
        let (width, height) = paint.size();
        let x = (across * width as f32) as usize;
        let y = (down * height as f32) as usize;
        let start = (y * width as usize + x) * 4;
        paint.pixels()[start..start + 4].try_into().unwrap()
    }

    const INK: [u8; 4] = [0x60, 0x40, 0x20, 255];
    const WHITE: [u8; 4] = [255; 4];

    #[test]
    fn a_stroke_lands_where_it_was_drawn_at_any_size() {
        for (width, height) in [(320, 180), (1280, 720), (500, 900)] {
            let mut paint = Paint::new(width, height, Some(0x00FF_FFFF));
            paint.draw(&stroke(Tool::Line, &[(0.2, 0.3), (0.8, 0.7)]), 0);
            assert_eq!(at(&paint, 0.5, 0.5), INK, "{width} by {height}");
            assert_eq!(at(&paint, 0.21, 0.305), INK);
            assert_eq!(at(&paint, 0.8, 0.3), WHITE);
        }
    }

    #[test]
    fn every_tool_draws_its_shape_and_none_leaves_the_picture() {
        let ends = [(0.25, 0.25), (0.75, 0.75)];
        let drawn = |tool| {
            let mut paint = Paint::new(400, 400, Some(0x00FF_FFFF));
            paint.draw(&stroke(tool, &ends), 0);
            paint
        };
        let rectangle = drawn(Tool::Rectangle);
        assert_eq!(at(&rectangle, 0.75, 0.25), INK);
        assert_eq!(at(&rectangle, 0.5, 0.5), WHITE);
        let ellipse = drawn(Tool::Ellipse);
        assert_eq!(at(&ellipse, 0.5, 0.25), INK);
        assert_eq!(at(&ellipse, 0.25, 0.25), WHITE);
        let (arrow, _) = lines(&stroke(Tool::Arrow, &ends), (400, 400), 0);
        assert_eq!(arrow.len(), 3);
        for tool in [Tool::Pen, Tool::Arrow, Tool::Ellipse, Tool::Eraser] {
            let mut paint = Paint::new(64, 2, None);
            paint.draw(&stroke(tool, &[(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]), 0);
            paint.draw(&stroke(tool, &[(1.0, 1.0)]), 0);
            paint.draw(&stroke(tool, &[]), 0);
        }
    }

    /// Drawn as the hand goes, a stroke is what it is drawn at once.
    #[test]
    fn a_stroke_that_goes_on_looks_as_one_drawn_whole() {
        let places = [(0.1, 0.1), (0.4, 0.5), (0.42, 0.52), (0.6, 0.2), (0.9, 0.9)];
        let whole = stroke(Tool::Pen, &places);
        let mut once = Paint::new(300, 200, Some(0x00FF_FFFF));
        once.draw(&whole, 0);
        let mut strokes = Vec::new();
        let mut paint = Paint::new(300, 200, Some(0x00FF_FFFF));
        let mut sheet = Sheet::default();
        let mut edits = vec![sheet.begin(stroke(Tool::Pen, &places[..1]))];
        edits.extend(sheet.more(whole.spots[1..3].to_vec()));
        edits.extend(sheet.more(whole.spots[3..].to_vec()));
        for edit in edits {
            paint.change(&mut strokes, edit);
        }
        assert_eq!(strokes, sheet.strokes());
        // Edges are rounded once more where it went on.
        let near = |(a, b): (&u8, &u8)| a.abs_diff(*b) <= 3;
        assert!(paint.pixels().iter().zip(once.pixels()).all(near));
        // What goes waits to be drawn anew, whatever comes meanwhile.
        paint.change(&mut strokes, sheet.undo().unwrap());
        assert_eq!(at(&paint, 0.1, 0.1), INK);
        let line = stroke(Tool::Line, &[(0.5, 0.9), (0.7, 0.9)]);
        paint.change(&mut strokes, sheet.begin(line));
        paint.refresh(&strokes);
        assert_eq!(at(&paint, 0.1, 0.1), WHITE);
        assert_eq!(at(&paint, 0.6, 0.9), INK);
        // The hand gone from the sheet, its stroke doesn't go on there.
        sheet.lift();
        assert!(sheet.more(vec![(1, 1)]).is_none());
    }

    #[test]
    fn it_says_where_it_changed_and_only_once() {
        let mut paint = Paint::new(400, 400, None);
        assert_eq!(paint.take_changed(), Some([0, 0, 400, 400]));
        let line = stroke(Tool::Line, &[(0.5, 0.5), (0.6, 0.5)]);
        paint.draw(&line, 0);
        let [left, top, right, bottom] = paint.take_changed().unwrap();
        assert!(left > 150 && top > 150 && right < 290 && bottom < 250);
        for (at, pixel) in paint.pixels().chunks_exact(4).enumerate() {
            let (x, y) = (at as u32 % 400, at as u32 / 400);
            let inside = (left..right).contains(&x) && (top..bottom).contains(&y);
            assert!(inside || pixel[3] == 0, "{x} {y}");
        }
        assert_eq!(paint.take_changed(), None);
        paint.show(&[]);
        assert_eq!(paint.take_changed(), Some([0, 0, 400, 400]));
    }

    #[test]
    fn the_eraser_gives_the_paper_back_or_nothing_at_all() {
        let line = stroke(Tool::Pen, &[(0.1, 0.5), (0.9, 0.5)]);
        let mut rubber = stroke(Tool::Eraser, &[(0.5, 0.2), (0.5, 0.8)]);
        rubber.width = 100;
        let mut paper = Paint::new(200, 200, Some(0x00FF_FFFF));
        paper.show(&[line.clone(), rubber.clone()]);
        assert_eq!(at(&paper, 0.5, 0.5), WHITE);
        assert_eq!(at(&paper, 0.2, 0.5), INK);
        let mut over = Paint::new(200, 200, None);
        over.show(&[line, rubber]);
        assert_eq!(at(&over, 0.5, 0.5)[3], 0);
        // Laid over a picture, only the ink changes it.
        let mut picture = vec![9_u8; 200 * 200 * 4];
        over.lay(&mut picture, 200 * 4);
        let pixel = |across: usize| picture[(100 * 200 + across) * 4];
        assert_eq!((pixel(40), pixel(100)), (0x60, 9));
    }

    #[test]
    fn undo_and_redo_go_through_strokes_and_clearing() {
        let mut sheet = Sheet::default();
        assert!(sheet.undo().is_none() && sheet.redo().is_none() && sheet.clear().is_none());
        assert!(sheet.more(vec![(1, 1)]).is_none(), "nothing begun");
        let one = stroke(Tool::Pen, &[(0.1, 0.1)]);
        let two = stroke(Tool::Line, &[(0.1, 0.1), (0.2, 0.2)]);
        // What the worker has, told only of the edits.
        let mut told = Vec::new();
        change(&mut told, sheet.begin(one.clone()));
        change(&mut told, sheet.begin(two.clone()));
        change(&mut told, sheet.clear().unwrap());
        assert!(told.is_empty() && sheet.is_empty());
        assert!(sheet.more(vec![(1, 1)]).is_none(), "no stroke to go on");
        change(&mut told, sheet.undo().unwrap());
        assert_eq!(told, [one.clone(), two.clone()]);
        change(&mut told, sheet.undo().unwrap());
        assert_eq!(told, std::slice::from_ref(&one));
        change(&mut told, sheet.redo().unwrap());
        change(&mut told, sheet.redo().unwrap());
        assert!(told.is_empty() && !sheet.can_redo());
        change(&mut told, sheet.undo().unwrap());
        change(&mut told, sheet.undo().unwrap());
        // Drawing again forgets what was undone.
        change(&mut told, sheet.begin(two.clone()));
        assert!(!sheet.can_redo() && sheet.can_undo());
        assert_eq!(told, [one, two]);
        assert_eq!(told, sheet.strokes());
    }

    #[test]
    fn a_picture_saved_opens_at_its_size() {
        let mut line = stroke(Tool::Line, &[(0.0, 0.5), (1.0, 0.5)]);
        line.width = 200;
        let made = png(&[line], (64, 32), 0x00FF_FFFF).unwrap();
        let picture = image::load_from_memory(&made).unwrap().into_rgb8();
        assert_eq!(picture.dimensions(), (64, 32));
        assert_eq!(picture.get_pixel(0, 0).0, [255; 3]);
        assert_eq!(picture.get_pixel(32, 16).0, [0x20, 0x40, 0x60]);
    }
}
