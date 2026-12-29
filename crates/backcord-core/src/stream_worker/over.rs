//! What this account draws over what it shares, in the picture itself: the
//! preview, the clips and whoever watches, on any client, all have it. The
//! strokes come from the window as [`Ink`] and are laid over each picture
//! after it's cut to what viewers see, never under a pause or a blur.

use super::*;
use crate::ink::{Paint, Stroke, change};

/// How long what's drawn takes to go, once it fades.
const INK_FADES: Duration = Duration::from_millis(600);
/// How long a picture to draw a first stroke on is waited for: with nothing
/// moving in what's shared none comes, and it's captured again.
const PICTURE_WAITED: Duration = Duration::from_millis(100);
/// How many pictures go after a change with nothing else moving, as an
/// encoder may hold one back.
pub(super) const AGAIN: u8 = 3;

/// The strokes over the pictures, and what sends them while nothing in
/// what's shared moves.
#[derive(Default)]
pub(super) struct Over {
    open: bool,
    fades: bool,
    strokes: Vec<Stroke>,
    /// When they last changed.
    drew: Option<Instant>,
    /// They're drawn there, for pictures of its size and this part of the
    /// source; none until one is needed.
    paint: Option<(Paint, View)>,
    /// The brightness and the colour of its inked pixels, each with its
    /// place and alpha, made again where the paint changed.
    light: Vec<(u32, u8, u8)>,
    colour: Vec<(u32, u8, [u8; 2])>,
    /// The bytes they were laid over: which plane, where, and what was there.
    under: Vec<(u8, u32, u8)>,
    /// The last picture as it was filmed, and the part of the source it has;
    /// none once a newer one went out with nothing to draw on it.
    pub(super) clean: Option<(I420Buffer, View)>,
    /// When a stroke came with no picture to draw it on, until one comes or
    /// is asked for.
    waits: Option<Instant>,
    /// When a picture was last filmed.
    filmed: Option<Instant>,
    /// How many pictures the last change is still to go out with.
    pub(super) owed: u8,
    /// The preview hasn't the last of them.
    behind: bool,
    /// This account's camera, in a corner over them.
    camera: Option<Filmed>,
}

impl Over {
    /// Pictures are to be kept or drawn on: not for a pen out alone.
    fn on(&self) -> bool {
        !self.strokes.is_empty() || self.owed > 0 || self.camera.is_some()
    }

    /// The camera shows over the pictures so from now on, or no more.
    pub(super) fn show_camera(&mut self, camera: Option<Filmed>, now: Instant) {
        if camera.is_none() && self.camera.is_none() {
            return;
        }
        self.camera = camera;
        self.owed = AGAIN;
        if self.clean.is_none() {
            self.waits.get_or_insert(now);
        }
    }

    /// As if nothing had been filmed for a while.
    #[cfg(test)]
    pub(super) fn rest(&mut self) {
        self.filmed = None;
    }

    /// The camera shown, to move it.
    pub(super) fn camera(&mut self) -> Option<&mut Filmed> {
        self.camera.as_mut()
    }

    fn hear(&mut self, ink: Ink, now: Instant) {
        let had = !self.strokes.is_empty();
        match ink {
            Ink::Open => {
                self.open = true;
                return;
            }
            Ink::Close => {
                self.open = false;
                self.wipe();
            }
            Ink::Fades(fades) => {
                self.fades = fades;
                self.drew = Some(now);
            }
            Ink::Draw(edit) => {
                match &mut self.paint {
                    Some((paint, _)) => paint.change(&mut self.strokes, edit),
                    None => change(&mut self.strokes, edit),
                }
                if self.strokes.is_empty() {
                    self.wipe();
                } else if self.clean.is_none() {
                    self.waits.get_or_insert(now);
                }
                self.drew = Some(now);
            }
        }
        if had || !self.strokes.is_empty() {
            self.owed = AGAIN;
        }
    }

    /// Something else is shared now: what was drawn on what was before goes,
    /// and the picture kept of it.
    pub(super) fn anew(&mut self) {
        self.wipe();
        self.clean = None;
        self.filmed = None;
        (self.owed, self.behind) = (0, false);
    }

    fn wipe(&mut self) {
        self.strokes.clear();
        self.waits = None;
        self.paint = None;
        self.light = Vec::new();
        self.colour = Vec::new();
        self.under = Vec::new();
    }

    /// How much of them shows at `now`, from 0 to 255.
    fn shade(&self, now: Instant) -> u8 {
        let Some(drew) = self.drew.filter(|_| self.fades) else {
            return 255;
        };
        let gone = now
            .saturating_duration_since(drew)
            .saturating_sub(INK_LASTS)
            .as_secs_f32()
            / INK_FADES.as_secs_f32();
        ((1.0 - gone).clamp(0.0, 1.0) * 255.0) as u8
    }

    /// Moves the fade on; once it's over they're gone, and nothing is asked
    /// for after.
    fn fade(&mut self, now: Instant) {
        if self.strokes.is_empty() {
            return;
        }
        let shade = self.shade(now);
        if shade < 255 {
            self.owed = AGAIN;
        }
        if shade == 0 {
            self.wipe();
        }
    }

    /// Keeps a copy of `picture` as it was filmed.
    fn keep(&mut self, picture: &mut I420Buffer, view: View) {
        let size = (picture.width(), picture.height());
        match &mut self.clean {
            Some((kept, of))
                if (kept.width(), kept.height()) == size && kept.strides() == picture.strides() =>
            {
                let (y, u, v) = picture.data();
                let (kept_y, kept_u, kept_v) = kept.data_mut();
                kept_y.copy_from_slice(y);
                kept_u.copy_from_slice(u);
                kept_v.copy_from_slice(v);
                *of = view;
            }
            clean => *clean = Some((picture.scale(size.0 as i32, size.1 as i32), view)),
        }
        self.waits = None;
    }

    /// Lays them, and the camera, over `picture`, which has `view` of the
    /// source, until [`Over::lift`].
    pub(super) fn lay(&mut self, picture: &mut I420Buffer, view: View, now: Instant) {
        self.lay_ink(picture, view, now);
        if let Some(camera) = &mut self.camera {
            camera.lay(picture);
        }
    }

    fn lay_ink(&mut self, picture: &mut I420Buffer, view: View, now: Instant) {
        self.under.clear();
        if self.strokes.is_empty() {
            return;
        }
        let shade = u32::from(self.shade(now));
        let (width, height) = (picture.width(), picture.height());
        let fits = |(paint, of): &(Paint, View)| paint.size() == (width, height) && *of == view;
        if !self.paint.as_ref().is_some_and(fits) {
            let mut paint = Paint::new(width, height, None);
            let whole = (width as f32 * view.zoom, height as f32 * view.zoom);
            paint.aim(
                (whole.0 as u32, whole.1 as u32),
                (
                    view.x * whole.0 - width as f32 / 2.0,
                    view.y * whole.1 - height as f32 / 2.0,
                ),
            );
            paint.show(&self.strokes);
            self.paint = Some((paint, view));
            self.light.clear();
            self.colour.clear();
        }
        if let Some((paint, _)) = &mut self.paint {
            paint.refresh(&self.strokes);
            if let Some(changed) = paint.take_changed() {
                let colours = Colours::of_stream(height);
                list(paint, changed, colours, &mut self.light, &mut self.colour);
            }
        }
        let strides = picture.strides();
        let (y, u, v) = picture.data_mut();
        let halved = width.div_ceil(2);
        let under = &mut self.under;
        let mut mix = |bytes: &mut [u8], (plane, at): (u8, u32), alpha: u8, ink: u8| {
            let Some(byte) = bytes.get_mut(at as usize) else {
                return;
            };
            under.push((plane, at, *byte));
            let alpha = u32::from(alpha) * shade;
            let mixed = u32::from(ink) * alpha + u32::from(*byte) * (FULL - alpha);
            *byte = ((mixed + FULL / 2) / FULL) as u8;
        };
        for &(at, alpha, light) in &self.light {
            let at = at / width * strides.0 + at % width;
            mix(y, (0, at), alpha, light);
        }
        for &(at, alpha, [blue, red]) in &self.colour {
            let (down, across) = (at / halved, at % halved);
            mix(u, (1, down * strides.1 + across), alpha, blue);
            mix(v, (2, down * strides.2 + across), alpha, red);
        }
    }

    /// Puts back what they were last laid over, in the same picture.
    pub(super) fn lift(&mut self, picture: &mut I420Buffer) {
        // What was laid last first.
        if let Some(camera) = &mut self.camera {
            camera.lift(picture);
        }
        if self.under.is_empty() {
            return;
        }
        let (y, u, v) = picture.data_mut();
        for (plane, at, byte) in self.under.drain(..) {
            let bytes = match plane {
                0 => &mut *y,
                1 => &mut *u,
                _ => &mut *v,
            };
            bytes[at as usize] = byte;
        }
    }
}

/// Lists the inked pixels again in the box that changed, those elsewhere
/// kept: only these are touched in each picture.
fn list(
    paint: &Paint,
    [left, top, right, bottom]: [u32; 4],
    colours: Colours,
    light: &mut Vec<(u32, u8, u8)>,
    colour: &mut Vec<(u32, u8, [u8; 2])>,
) {
    let width = paint.size().0;
    let pixels = paint.pixels();
    // Colour has a pixel for every two by two.
    let halved = width.div_ceil(2);
    let (rows, columns) = (top / 2..bottom.div_ceil(2), left / 2..right.div_ceil(2));
    let stays = |down: u32, across: u32| !(rows.contains(&down) && columns.contains(&across));
    light.retain(|(at, ..)| stays(at / width / 2, at % width / 2));
    colour.retain(|(at, ..)| stays(at / halved, at % halved));
    for down in rows.clone() {
        for across in columns.clone() {
            let (mut sum, mut alpha, mut count) = ([0.0_f32; 3], 0_u32, 0_u32);
            for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (x, y) = (across * 2 + x, down * 2 + y);
                let at = y * width + x;
                let start = at as usize * 4;
                let Some(pixel) = pixels.get(start..start + 4).filter(|_| x < width) else {
                    continue;
                };
                count += 1;
                if pixel[3] == 0 {
                    continue;
                }
                alpha += u32::from(pixel[3]);
                let ink = [pixel[2], pixel[1], pixel[0]].map(f32::from);
                for (sum, ink) in sum.iter_mut().zip(ink) {
                    *sum += ink * f32::from(pixel[3]);
                }
                light.push((at, pixel[3], yuv(ink, colours)[0]));
            }
            if alpha > 0 {
                let [_, blue, red] = yuv(sum.map(|sum| sum / alpha as f32), colours);
                let at = down * halved + across;
                colour.push((at, (alpha / count) as u8, [blue, red]));
            }
        }
    }
}

/// An alpha and a shade that both hide what's under.
const FULL: u32 = 255 * 255;

/// Red, green and blue as a stream of these colours has them, in the limited
/// range.
fn yuv([red, green, blue]: [f32; 3], colours: Colours) -> [u8; 3] {
    let (of_red, of_blue) = match colours {
        Colours::Bt601 => (0.299, 0.114),
        Colours::Bt709 => (0.2126, 0.0722),
    };
    let light = red * of_red + green * (1.0 - of_red - of_blue) + blue * of_blue;
    let apart = |ink: f32, of: f32| 128.0 + (ink - light) / (2.0 * (1.0 - of)) * 224.0 / 255.0;
    [
        16.0 + light * 219.0 / 255.0,
        apart(blue, of_blue),
        apart(red, of_red),
    ]
    .map(|part| part.round() as u8)
}

impl Sink {
    /// Takes what the window tells of the ink.
    pub(super) fn hear_ink(&mut self, ink: Ink) {
        self.showing.over.hear(ink, Instant::now());
    }

    /// [`Sink::put`] for a picture just filmed, with what's drawn over it;
    /// `picture` is left as it was filmed. With nothing drawn it's that
    /// alone, not even copied.
    pub(super) fn put_inked(&mut self, picture: &mut I420Buffer, captured: Instant) -> Result<()> {
        let view = self.showing.part_drawn();
        if !self.hidden_in(picture, view) {
            self.showing.over.clean = None;
            return Ok(());
        }
        let over = &mut self.showing.over;
        over.filmed = Some(Instant::now());
        if !over.on() {
            // One kept from before isn't the last any more.
            (over.clean, over.behind) = (None, false);
            return self.put(picture, captured);
        }
        over.keep(picture, view);
        self.put_drawn(picture, view, captured)
    }

    fn put_drawn(&mut self, picture: &mut I420Buffer, view: View, captured: Instant) -> Result<()> {
        let now = Instant::now();
        // Blurred, not even what's drawn shows.
        if !self.blur {
            self.showing.over.lay(picture, view, now);
        }
        let sent = self.put(picture, captured);
        let over = &mut self.showing.over;
        over.lift(picture);
        over.owed = over.owed.saturating_sub(1);
        over.behind = self.previewed.is_none_or(|(at, _)| at < now);
        sent
    }

    /// Sends the last picture again as what's drawn changes or fades, where
    /// nothing else moves: no other comes.
    pub(super) fn draw_ink(&mut self) -> Result<()> {
        let now = Instant::now();
        let paused = self.showing.paused();
        let over = &mut self.showing.over;
        over.fade(now);
        if paused {
            // Nothing of what's filmed is kept; going on films it anew.
            (over.clean, over.waits) = (None, None);
            return Ok(());
        }
        if !over.on() && !over.behind {
            // With the pen still out the next stroke has it, unless a newer
            // picture comes.
            if !over.open {
                over.clean = None;
            }
            return Ok(());
        }
        if over
            .waits
            .take_if(|since| now.saturating_duration_since(*since) >= PICTURE_WAITED)
            .is_some()
        {
            self.recapture = true;
        }
        // The camera moves where the screen doesn't.
        if over.camera.as_mut().is_some_and(Filmed::take) {
            over.owed = over.owed.max(1);
        }
        // While pictures come, the next has it.
        let apart = Duration::from_secs(2) / self.fps.max(1);
        if over
            .filmed
            .is_some_and(|at| now.saturating_duration_since(at) < apart)
        {
            return Ok(());
        }
        let shows = over.behind
            && !self.writer.unseen()
            && self
                .previewed
                .is_none_or(|(at, _)| now.saturating_duration_since(at) >= PREVIEW_EVERY);
        if over.owed == 0 && !shows {
            return Ok(());
        }
        if self.blur {
            (over.owed, over.behind) = (0, false);
            return Ok(());
        }
        let Some((mut clean, view)) = over.clean.take() else {
            return Ok(());
        };
        let sent = self.put_drawn(&mut clean, view, now);
        self.showing.over.clean = Some((clean, view));
        sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ink::{Edit, Tool, spot};

    /// A sink with nobody to send to, and what tells it.
    fn sink(frames: &Frames) -> (Sink, channel::Sender<Control>) {
        let (controls, received) = channel::channel();
        let sink = Sink {
            veil: None,
            showing: Showing::default(),
            clips: crate::clips::Recorder::new(0),
            writer: Writer::open(&frames.path().unwrap()).unwrap(),
            controls: received,
            server: None,
            sound: false,
            video: None,
            fps: 30,
            effort: Effort::Light,
            hardware: false,
            decodes: false,
            started: Instant::now(),
            streaming: false,
            preview_due: None,
            thumbnail: None,
            lost: None,
            reopen: false,
            requested: None,
            previewed: None,
            window: None,
            media_only: false,
            blur: false,
            cursor: true,
            recapture: false,
            media: None,
            prepared: None,
            unsent: 0,
        };
        (sink, controls)
    }

    fn dark(width: u32, height: u32) -> I420Buffer {
        let mut picture = I420Buffer::new(width, height);
        let (y, u, v) = picture.data_mut();
        y.fill(16);
        u.fill(128);
        v.fill(128);
        picture
    }

    /// A line across the picture's middle.
    fn across(colour: u32) -> Edit {
        Edit::Add(Stroke {
            tool: Tool::Line,
            colour,
            width: 60,
            spots: vec![spot(0.1, 0.5), spot(0.9, 0.5)],
        })
    }

    /// The three bytes of a place in the picture.
    fn at(picture: &I420Buffer, across: f32, down: f32) -> [u8; 3] {
        let x = (across * picture.width() as f32) as usize;
        let y = (down * picture.height() as f32) as usize;
        let strides = picture.strides();
        let (light, u, v) = picture.data();
        [
            light[y * strides.0 as usize + x],
            u[y / 2 * strides.1 as usize + x / 2],
            v[y / 2 * strides.2 as usize + x / 2],
        ]
    }

    /// The red in the middle of the preview drawn since last looked.
    fn middle(frames: &Frames) -> Option<u8> {
        frames.take(|width, height, pixels| {
            let at = (height / 2) as usize * width as usize + width as usize / 2;
            pixels[at * 4]
        })
    }

    /// As if nothing had been filmed or shown for a while.
    fn still(sink: &mut Sink) {
        sink.showing.over.filmed = None;
        sink.previewed = None;
    }

    #[test]
    fn a_stroke_lands_in_its_colour_at_each_size_and_lifts_whole() {
        for (width, height) in [(640, 360), (1280, 720), (854, 480)] {
            let mut over = Over::default();
            let now = Instant::now();
            over.hear(Ink::Draw(across(0x00FF_FFFF)), now);
            let mut picture = dark(width, height);
            over.lay(&mut picture, View::WHOLE, now);
            assert_eq!(at(&picture, 0.5, 0.5), [235, 128, 128], "{width}");
            assert_eq!(at(&picture, 0.5, 0.2), [16, 128, 128]);
            assert_eq!(at(&picture, 0.05, 0.5), [16, 128, 128]);
            over.lift(&mut picture);
            let (y, u, v) = picture.data();
            assert!(y.iter().all(|byte| *byte == 16));
            assert!(u.iter().chain(v).all(|byte| *byte == 128));
        }
        // Blue, in each of the colours a stream may have.
        assert_eq!(yuv([0.0, 0.0, 255.0], Colours::Bt601), [41, 240, 110]);
        assert_eq!(yuv([0.0, 0.0, 255.0], Colours::Bt709), [32, 240, 118]);
    }

    #[test]
    fn strokes_listed_one_by_one_lie_as_all_of_them_at_once() {
        let line = |tool, colour, spots: [(f32, f32); 2]| {
            Edit::Add(Stroke {
                tool,
                colour,
                width: 37,
                spots: spots.map(|(x, y)| spot(x, y)).to_vec(),
            })
        };
        let edits = [
            line(Tool::Line, 0x00FF_0000, [(0.1, 0.13), (0.8, 0.71)]),
            line(Tool::Ellipse, 0x0000_80FF, [(0.31, 0.2), (0.99, 1.0)]),
            line(Tool::Eraser, 0, [(0.5, 0.0), (0.47, 1.0)]),
        ];
        let now = Instant::now();
        // An odd size too, whose last colours have no second pixel.
        for (width, height) in [(640, 360), (321, 181)] {
            let (mut each, mut once) = (Over::default(), Over::default());
            for edit in &edits {
                each.hear(Ink::Draw(edit.clone()), now);
                let mut picture = dark(width, height);
                each.lay(&mut picture, View::WHOLE, now);
                once.hear(Ink::Draw(edit.clone()), now);
            }
            each.light.sort_unstable();
            each.colour.sort_unstable();
            let (mut one, mut other) = (dark(width, height), dark(width, height));
            each.lay(&mut one, View::WHOLE, now);
            once.lay(&mut other, View::WHOLE, now);
            once.light.sort_unstable();
            once.colour.sort_unstable();
            assert_eq!((&each.light, &each.colour), (&once.light, &once.colour));
            assert!(one.data() == other.data());
        }
    }

    #[test]
    fn what_was_drawn_on_one_source_is_not_on_the_next() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (mut sink, controls) = sink(&frames);
        for ink in [Ink::Open, Ink::Draw(across(0x00FF_FFFF))] {
            controls.send(Control::Ink(ink)).unwrap();
        }
        sink.frame(&mut dark(640, 360), Instant::now()).unwrap();
        assert!(middle(&frames).is_some_and(|red| red > 240));
        sink.taken_over();
        sink.previewed = None;
        sink.frame(&mut dark(640, 360), Instant::now()).unwrap();
        assert!(middle(&frames).is_some_and(|red| red < 20));
        assert!(sink.showing.over.open, "the pen is still out");
    }

    #[test]
    fn strokes_hold_to_the_source_as_viewers_are_brought_nearer() {
        let mut over = Over::default();
        let now = Instant::now();
        over.hear(Ink::Draw(across(0x00FF_FFFF)), now);
        // The top half's middle: the line is at the foot of what's seen.
        let near = View {
            x: 0.5,
            y: 0.25,
            zoom: 2.0,
        };
        let mut picture = dark(1280, 720);
        over.lay(&mut picture, near, now);
        assert_eq!(at(&picture, 0.5, 0.99)[0], 235);
        assert_eq!(at(&picture, 0.5, 0.5)[0], 16);
    }

    #[test]
    fn undo_and_closing_take_it_away() {
        let mut over = Over::default();
        let now = Instant::now();
        over.hear(Ink::Open, now);
        over.hear(Ink::Draw(across(0x00FF_FFFF)), now);
        over.hear(Ink::Draw(Edit::Undo), now);
        let mut picture = dark(640, 360);
        over.lay(&mut picture, View::WHOLE, now);
        assert!(over.under.is_empty() && over.paint.is_none());
        over.hear(Ink::Draw(across(0x00FF_FFFF)), now);
        over.hear(Ink::Close, now);
        assert!(over.strokes.is_empty() && !over.open);
        assert_eq!(over.owed, AGAIN, "the picture without it still goes");
    }

    #[test]
    fn a_fade_ends_and_asks_for_nothing_more() {
        let mut over = Over::default();
        let start = Instant::now();
        over.hear(Ink::Fades(true), start);
        over.hear(Ink::Draw(across(0x00FF_FFFF)), start);
        over.owed = 0;
        over.fade(start + INK_LASTS / 2);
        assert_eq!(over.owed, 0, "whole, nothing to draw again");
        let half = start + INK_LASTS + INK_FADES / 2;
        over.fade(half);
        assert_eq!(over.owed, AGAIN);
        let mut picture = dark(640, 360);
        over.lay(&mut picture, View::WHOLE, half);
        let light = at(&picture, 0.5, 0.5)[0];
        assert!((60..200).contains(&light), "half gone: {light}");
        over.fade(start + INK_LASTS + INK_FADES * 2);
        assert!(over.strokes.is_empty());
        over.owed = 0;
        over.fade(start + INK_LASTS * 9);
        assert_eq!(over.owed, 0);
        // It stays where it isn't to fade.
        over.hear(Ink::Fades(false), start);
        over.hear(Ink::Draw(across(0x00FF_FFFF)), start);
        assert_eq!(over.shade(start + INK_LASTS * 9), 255);
    }

    #[test]
    fn a_still_screen_is_sent_again_with_what_is_drawn() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (mut sink, controls) = sink(&frames);
        // Nothing drawn: nothing kept.
        sink.frame(&mut dark(640, 360), Instant::now()).unwrap();
        assert!(sink.showing.over.clean.is_none());
        for ink in [Ink::Open, Ink::Fades(false)] {
            controls.send(Control::Ink(ink)).unwrap();
        }
        sink.previewed = None;
        sink.frame(&mut dark(640, 360), Instant::now()).unwrap();
        assert!(middle(&frames).is_some_and(|red| red < 20));
        assert!(sink.showing.over.clean.is_none(), "nor for a pen alone");
        // The first stroke has the screen captured again, once.
        controls
            .send(Control::Ink(Ink::Draw(across(0x00FF_FFFF))))
            .unwrap();
        still(&mut sink);
        sink.heed();
        assert!(!sink.recapture);
        sink.showing.over.waits = Instant::now().checked_sub(PICTURE_WAITED);
        sink.check(&mut |_| {}).unwrap();
        assert!(std::mem::take(&mut sink.recapture));
        sink.check(&mut |_| {}).unwrap();
        assert!(!sink.recapture);
        sink.previewed = None;
        sink.frame(&mut dark(640, 360), Instant::now()).unwrap();
        assert!(middle(&frames).is_some_and(|red| red > 240));
        // A few times more at most, then no more.
        for _ in 0..AGAIN {
            still(&mut sink);
            sink.check(&mut |_| {}).unwrap();
        }
        let _ = middle(&frames);
        let unsent = sink.unsent;
        sink.showing.over.filmed = None;
        sink.check(&mut |_| {}).unwrap();
        assert_eq!((middle(&frames), sink.unsent), (None, unsent));
        // Undone, the next stroke needs no other picture.
        for (edit, inked) in [(Edit::Undo, false), (across(0x00FF_FFFF), true)] {
            controls.send(Control::Ink(Ink::Draw(edit))).unwrap();
            for _ in 0..=AGAIN {
                still(&mut sink);
                sink.check(&mut |_| {}).unwrap();
            }
            assert_eq!(middle(&frames).map(|red| red > 240), Some(inked));
            assert!(!sink.recapture && sink.showing.over.clean.is_some());
        }
        // Closed, the picture without it goes and the copy is let go of.
        controls.send(Control::Ink(Ink::Close)).unwrap();
        for _ in 0..=AGAIN {
            still(&mut sink);
            sink.check(&mut |_| {}).unwrap();
        }
        assert!(middle(&frames).is_some_and(|red| red < 20));
        assert!(sink.showing.over.clean.is_none());
    }

    #[test]
    fn nothing_drawn_shows_under_a_pause_or_a_blur() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (mut sink, controls) = sink(&frames);
        controls.send(Control::Ink(Ink::Open)).unwrap();
        sink.frame(&mut dark(640, 360), Instant::now()).unwrap();
        controls.send(Control::Blur(true)).unwrap();
        controls
            .send(Control::Ink(Ink::Draw(across(0x00FF_FFFF))))
            .unwrap();
        sink.previewed = None;
        sink.frame(&mut dark(640, 360), Instant::now()).unwrap();
        assert!(middle(&frames).is_some_and(|red| red < 20), "blurred alone");
        controls.send(Control::Blur(false)).unwrap();
        controls
            .send(Control::Hold(Some(Still::default())))
            .unwrap();
        controls
            .send(Control::Ink(Ink::Draw(across(0x00FF_FFFF))))
            .unwrap();
        sink.check(&mut |_| {}).unwrap();
        let _ = middle(&frames);
        still(&mut sink);
        sink.draw_ink().unwrap();
        assert_eq!(middle(&frames), None);
        assert!(sink.showing.over.clean.is_none(), "the screen isn't kept");
    }

    #[test]
    fn what_the_window_tells_is_short_and_comes_back_the_same() {
        // A frame's worth of the fastest mouse.
        let more = Control::Ink(Ink::Draw(Edit::More(vec![(65535, 65535); 32])));
        let line = serde_json::to_string(&more).unwrap();
        assert!(line.len() < 1024, "{}", line.len());
        assert_eq!(serde_json::from_str::<Control>(&line).unwrap(), more);
    }
}
