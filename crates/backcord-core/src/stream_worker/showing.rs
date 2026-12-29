//! What a stream shows in place of what's filmed, the stream going on: a
//! still picture while it's paused, or a part of it, larger.

use std::collections::VecDeque;

use super::*;

/// How often a paused stream sends its still picture again, for who comes
/// to watch meanwhile, and the first few, as an encoder may hold one back.
const STILL_EVERY: Duration = Duration::from_millis(500);
const STILL_FIRST: Duration = Duration::from_millis(50);
const STILL_FIRST_FEW: u32 = 3;
/// How far apart a pause and its end have Discord's preview made: one
/// pressed again and again sends no flood of them.
const PREVIEW_APART: Duration = Duration::from_secs(20);
/// How long what viewers see takes to move to another part.
const VIEW_TURN: Duration = Duration::from_millis(200);
/// The largest file read for a paused stream's picture.
const STILL_BYTES: u64 = 64 * 1024 * 1024;

/// What a sink shows in place of what's filmed.
#[derive(Default)]
pub(super) struct Showing {
    /// The controls read before a frame was let through, for the next
    /// [`Sink::check`].
    pub(super) waiting: VecDeque<Control>,
    paused: Option<Paused>,
    /// The size of what's filmed, as it's sent.
    size: Option<(u32, u32)>,
    /// What was last filmed while paused, where going on can't film it
    /// anew ([`portal_picks`]).
    pub(super) held: Option<I420Buffer>,
    /// When Discord's preview was last made.
    pub(super) pictured: Option<Instant>,
    /// The part viewers are to see, while it's chosen.
    view: Option<View>,
    /// The part they saw as another was chosen, and when that was.
    from: Option<(View, Instant)>,
    /// The part the last picture had; the whole for none.
    drawn: Option<View>,
    /// The areas of the source nobody watching can read.
    pub(super) areas: Vec<Area>,
    /// What this account draws over it.
    pub(super) over: Over,
    /// The whiteboard, while it's shared or about to be.
    pub(super) board: Option<Box<Board>>,
    /// Something else was asked for in place of what's shared, and hasn't
    /// taken over yet.
    switching: bool,
    /// How many times something else was asked for ([`Control::Switch`]).
    asked: u32,
    /// The stream goes on once it has: until then the still picture stays,
    /// rather than what was shared before.
    resumes: bool,
}

struct Paused {
    still: Still,
    /// The still picture, once made.
    drawn: Option<I420Buffer>,
    /// When it was last sent, and how many times.
    sent: Option<Instant>,
    times: u32,
}

impl Showing {
    pub(super) fn paused(&self) -> bool {
        self.paused.is_some()
    }

    /// Paused, while something else is about to take what's shared's place.
    pub(super) fn waits(&self) -> bool {
        self.paused() && self.switching
    }

    /// The board changes; one about to be shared starts with all of it.
    fn edit_board(&mut self, edit: crate::ink::Edit) {
        if self.switching && matches!(edit, crate::ink::Edit::Show(_)) {
            self.start_board();
        }
        if let Some(board) = &mut self.board {
            board.edit(edit);
        }
    }

    pub(super) fn start_board(&mut self) {
        self.board.get_or_insert_with(|| Box::new(Board::new()));
        self.renew_board();
    }

    /// The board goes out again, though nothing on it changed.
    pub(super) fn renew_board(&mut self) {
        if let Some(board) = &mut self.board {
            board.renew();
        }
    }

    /// `source` is what's shared now: a board's memory goes, unless it's
    /// about to be shared again.
    pub(super) fn shares(&mut self, source: &Source) {
        let next = |control: &Control| matches!(control, Control::Switch(Source::Board));
        if *source != Source::Board && !self.waiting.iter().any(next) {
            self.board = None;
        }
    }

    /// Paused with its sound too.
    pub(super) fn silent(&self) -> bool {
        self.paused
            .as_ref()
            .is_some_and(|paused| !paused.still.heard)
    }

    /// The part viewers see at `now`, on its way to the one chosen.
    fn view_at(&self, now: Instant) -> View {
        let to = self.view.unwrap_or(View::WHOLE);
        let Some((from, since)) = self.from else {
            return to;
        };
        let turned = now.saturating_duration_since(since).as_secs_f32() / VIEW_TURN.as_secs_f32();
        if turned >= 1.0 {
            return to;
        }
        from.towards(to, 1.0 - (1.0 - turned).powi(3))
    }

    /// The part the last picture made has.
    pub(super) fn part_drawn(&self) -> View {
        self.drawn.unwrap_or(View::WHOLE)
    }

    /// A part may be chosen, or the whole isn't back yet.
    pub(super) fn viewing(&self, now: Instant) -> bool {
        self.view.is_some()
            || self.view_at(now) != View::WHOLE
            || self.drawn.is_some_and(|drawn| drawn != View::WHOLE)
    }

    /// The part a picture made `now` has; none while that's always the
    /// whole.
    pub(super) fn take_view(&mut self, now: Instant) -> Option<View> {
        if self.paused() || !self.viewing(now) {
            return None;
        }
        let view = self.view_at(now);
        self.drawn = Some(view);
        Some(view)
    }

    /// The part to draw the last picture again with, as it isn't the one
    /// that had.
    pub(super) fn turned(&mut self, now: Instant) -> Option<View> {
        let drawn = self.drawn.unwrap_or(View::WHOLE);
        self.take_view(now).filter(|view| *view != drawn)
    }
}

impl Sink {
    /// Takes at once what decides whether a frame may go and what it shows,
    /// the rest left in order for [`Sink::check`]: looked at before each
    /// frame, so none filmed after a pause was read goes out.
    pub(super) fn heed(&mut self) {
        while let Ok(control) = self.controls.try_recv() {
            match control {
                Control::Blur(on) => {
                    let sharp = on && !self.blur && !self.showing.paused();
                    self.veil = sharp.then(Instant::now);
                    if on && !self.blur {
                        crate::browser_share::forget();
                    }
                    self.blur = on;
                    self.showing.renew_board();
                }
                Control::Hold(still) => self.hold(still),
                Control::View(view) => self.aim(view),
                Control::Areas(areas) => self.hide(areas),
                Control::Camera(camera) => self.hear_camera(camera),
                Control::Ink(ink) => self.hear_ink(ink),
                Control::Board(edit) => self.showing.edit_board(edit),
                other => {
                    if matches!(other, Control::Switch(_)) {
                        self.showing.switching = true;
                        self.showing.asked = self.showing.asked.saturating_add(1);
                    }
                    self.showing.waiting.push_back(other);
                }
            }
        }
    }

    /// Pauses the stream on a still picture, or goes on.
    fn hold(&mut self, still: Option<Still>) {
        self.showing.resumes = still.is_none() && self.showing.waits();
        if self.showing.resumes {
            return;
        }
        let (was, now) = (self.showing.paused(), still.is_some());
        self.showing.paused = still.map(|still| Paused {
            still,
            drawn: None,
            sent: None,
            times: 0,
        });
        if was != now {
            self.veil = None;
            // One made before, not reported yet.
            self.thumbnail = None;
            if was {
                // A screen where nothing moves gives no picture by itself.
                self.recapture = true;
                self.showing.renew_board();
            } else {
                self.showing.held = None;
                crate::browser_share::forget();
            }
            self.preview_again();
        }
        self.follow_sound();
    }

    /// Discord's preview is made again soon: the last has what's hidden now.
    pub(super) fn preview_again(&mut self) {
        if self.streaming {
            let next = Instant::now();
            self.preview_due = Some(
                self.showing
                    .pictured
                    .map_or(next, |last| next.max(last + PREVIEW_APART)),
            );
        }
    }

    /// What was asked for in place of what's shared took over, or couldn't:
    /// a stream told to go on meanwhile does now.
    pub(super) fn switched(&mut self) {
        let another = |control: &Control| matches!(control, Control::Switch(_));
        if self.showing.waiting.iter().any(another) {
            return;
        }
        self.showing.switching = false;
        if std::mem::take(&mut self.showing.resumes) {
            self.hold(None);
        }
    }

    /// How many of the times something else was asked for are over with: it
    /// took over, gave way to the next, or couldn't.
    pub(super) fn done(&self) -> u32 {
        let another = |control: &&Control| matches!(control, Control::Switch(_));
        let waiting = self.showing.waiting.iter().filter(another).count();
        self.showing.asked.saturating_sub(waiting as u32)
    }

    /// Something else is shared from now on: nothing kept or made of what
    /// was before goes out any more, nor stays what's seen, whichever of
    /// them gave the last frame.
    pub(super) fn taken_over(&mut self) {
        self.thumbnail = None;
        crate::browser_share::forget();
        self.showing.over.anew();
        self.showing.renew_board();
        self.recapture = true;
    }

    /// Viewers are to see this part, or the whole.
    fn aim(&mut self, view: Option<View>) {
        let now = Instant::now();
        // The picture that parts are cut from is kept only once they see one
        // (Captured::kept), and a screen where nothing moves gives none by
        // itself.
        let whole = |view: Option<View>| view.is_none_or(|view| view == View::WHOLE);
        let near = !whole(view) && whole(self.showing.view);
        if near && self.showing.view_at(now) == View::WHOLE {
            self.recapture = true;
        }
        self.showing.from = Some((self.showing.view_at(now), now));
        self.showing.view = view.map(View::bounded);
    }

    /// Takes a frame of what's shared at the size it's sent: dropped while
    /// the stream is paused.
    pub(super) fn frame(&mut self, picture: &mut I420Buffer, captured: Instant) -> Result<()> {
        self.heed();
        let (width, height) = (picture.width(), picture.height());
        self.showing.size = Some((width, height));
        if self.showing.paused() {
            if portal_picks() {
                self.showing.held = Some(picture.scale(width as i32, height as i32));
            }
            return Ok(());
        }
        self.showing.held = None;
        self.put_inked(picture, captured)
    }

    /// [`Sink::frame`] with a picture of all of a camera or video file, of
    /// which viewers may see a part.
    pub(super) fn whole_frame(
        &mut self,
        picture: &mut I420Buffer,
        captured: Instant,
    ) -> Result<()> {
        self.heed();
        match self.showing.take_view(Instant::now()) {
            Some(view) if view != View::WHOLE => self.frame(&mut part_of(picture, view), captured),
            _ => self.frame(picture, captured),
        }
    }

    /// Sends a paused stream's still picture when it's due, at the size of
    /// what's shared; gone on, what was held back meanwhile.
    pub(super) fn draw_still(&mut self) -> Result<()> {
        let now = Instant::now();
        if !self.showing.paused() {
            return match self.showing.held.take() {
                // Kept whole, whatever part viewers see.
                Some(mut held) => match self.showing.take_view(now) {
                    Some(view) if view != View::WHOLE => {
                        self.put_inked(&mut part_of(&held, view), now)
                    }
                    _ => self.put_inked(&mut held, now),
                },
                None => Ok(()),
            };
        }
        let Some(size) = self.showing.size else {
            return Ok(());
        };
        let Some(paused) = self.showing.paused.as_mut() else {
            return Ok(());
        };
        let every = if paused.times < STILL_FIRST_FEW {
            STILL_FIRST
        } else {
            STILL_EVERY
        };
        if paused
            .sent
            .is_some_and(|at| now.saturating_duration_since(at) < every)
        {
            return Ok(());
        }
        paused.sent = Some(now);
        paused.times = paused.times.saturating_add(1);
        let made = paused
            .drawn
            .take()
            .filter(|made| (made.width(), made.height()) == size);
        let mut picture =
            made.unwrap_or_else(|| still_picture(paused.still.picture.as_deref(), size));
        let sent = self.put(&mut picture, now);
        if let Some(paused) = self.showing.paused.as_mut() {
            paused.drawn = Some(picture);
        }
        sent
    }
}

/// The still picture a paused stream shows, at `width` by `height`: the one
/// at `path`, whole on a dark ground, or a plain card with a pause sign.
fn still_picture(path: Option<&std::path::Path>, (width, height): (u32, u32)) -> I420Buffer {
    let mut card = image::RgbaImage::from_pixel(width, height, image::Rgba([24, 25, 28, 255]));
    let chosen = path.and_then(|path| {
        read_still(path)
            .inspect_err(|error| {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "a paused stream shows its card instead of the picture"
                );
            })
            .ok()
    });
    if let Some(chosen) = chosen {
        let (across, down) = contained(chosen.dimensions(), (width, height));
        let fitted =
            image::imageops::resize(&chosen, across, down, image::imageops::FilterType::Triangle);
        image::imageops::overlay(
            &mut card,
            &fitted,
            i64::from((width - across) / 2),
            i64::from((height - down) / 2),
        );
    } else {
        pause_sign(&mut card);
    }
    let mut picture = I420Buffer::new(width, height);
    rgba_sent(&mut card, &mut picture);
    picture
}

fn read_still(path: &std::path::Path) -> Result<image::RgbaImage> {
    anyhow::ensure!(
        std::fs::metadata(path)?.len() <= STILL_BYTES,
        "the picture is too large"
    );
    let picture = crate::still::upright(&std::fs::read(path)?, crate::decode_limits::own())?;
    Ok(picture.into_rgba8())
}

/// The size a picture of `size` takes to show whole in `room`, smaller or
/// larger.
fn contained(size: (u32, u32), room: (u32, u32)) -> (u32, u32) {
    let scale = f64::min(
        f64::from(room.0) / f64::from(size.0.max(1)),
        f64::from(room.1) / f64::from(size.1.max(1)),
    );
    let side = |length: u32, room: u32| ((f64::from(length) * scale) as u32).clamp(1, room.max(1));
    (side(size.0, room.0), side(size.1, room.1))
}

/// Two bars in the middle of `card`, which every language reads.
fn pause_sign(card: &mut image::RgbaImage) {
    let (width, height) = card.dimensions();
    let tall = height / 5;
    let thick = tall * 3 / 10;
    let left = (width / 2).saturating_sub(thick + thick / 2);
    let top = (height - tall) / 2;
    for start in [left, left + 2 * thick] {
        for x in start..(start + thick).min(width) {
            for y in top..top + tall {
                card.put_pixel(x, y, image::Rgba([220, 221, 225, 255]));
            }
        }
    }
}

/// The part of `picture` that `view` has, at the whole's size.
pub(super) fn part_of(picture: &I420Buffer, view: View) -> I420Buffer {
    let (width, height) = (picture.width(), picture.height());
    let (left, top, across, down) = view.part((width, height));
    let mut part = I420Buffer::new(across, down);
    let (y, u, v) = picture.data();
    let strides = picture.strides();
    let part_strides = part.strides();
    let (part_y, part_u, part_v) = part.data_mut();
    // Colour has a row and a column for every two.
    for (from, stride, into, into_stride, shift) in [
        (y, strides.0, part_y, part_strides.0, 0),
        (u, strides.1, part_u, part_strides.1, 1),
        (v, strides.2, part_v, part_strides.2, 1),
    ] {
        let (left, across) = ((left >> shift) as usize, (across >> shift) as usize);
        for row in 0..down >> shift {
            let start = ((top >> shift) + row) as usize * stride as usize + left;
            let end = row as usize * into_stride as usize;
            into[end..end + across].copy_from_slice(&from[start..start + across]);
        }
    }
    part.scale(width as i32, height as i32)
}

/// The newest frame of a screen or window, kept while viewers may see a
/// part of it: they move about it though nothing in it moves.
#[derive(Default)]
pub(super) struct Kept {
    /// B, G, R, A, rows `stride` bytes apart, and a row more: converting a
    /// part from the last row's middle reads no further than there is.
    pixels: Vec<u8>,
    stride: u32,
    size: (u32, u32),
    /// What it's sent to fit.
    most: (u32, u32),
    scratch: Vec<u8>,
}

impl Kept {
    pub(super) fn take(&mut self, pixels: &[u8], stride: u32, size: (u32, u32), most: (u32, u32)) {
        self.pixels.clear();
        self.pixels.extend_from_slice(pixels);
        let least = stride as usize * (size.1 as usize + 1);
        if self.pixels.len() < least {
            self.pixels.resize(least, 0);
        }
        (self.stride, self.size, self.most) = (stride, size, most);
    }

    /// The part of it that `view` has, at the size the whole is sent: cut
    /// before it's scaled, so it's as sharp as the screen has it.
    pub(super) fn picture(&mut self, view: View) -> I420Buffer {
        let (stride, size, most) = (self.stride, self.size, self.most);
        cut(&self.pixels, stride, size, most, view, &mut self.scratch)
    }
}

/// The part `view` has of `pixels`, B, G, R, A of `size` with rows `stride`
/// bytes apart and one more than it shows, as it's sent to fit `most`.
pub(super) fn cut(
    pixels: &[u8],
    stride: u32,
    size: (u32, u32),
    most: (u32, u32),
    view: View,
    scratch: &mut Vec<u8>,
) -> I420Buffer {
    let sent = fit(size.0, size.1, most.0, most.1);
    let (left, top, across, down) = view.part(size);
    let start = top as usize * stride as usize + left as usize * 4;
    sent_as(&pixels[start..], stride, (across, down), sent, scratch)
}

/// B, G, R, A `pixels`, `across` by `down`, as a picture `width` by
/// `height` in the colours of a stream that tall.
fn sent_as(
    pixels: &[u8],
    stride: u32,
    (across, down): (u32, u32),
    (width, height): (u32, u32),
    scratch: &mut Vec<u8>,
) -> I420Buffer {
    let mut part = if Colours::of_stream(height) == Colours::Bt709 {
        // Only ever scaled down on the way; up, below.
        let (width, height) = (across.min(width), down.min(height));
        let mut part = I420Buffer::new(width, height);
        let strides = part.strides();
        crate::picture::argb_to_h420(
            pixels,
            stride,
            (across, down),
            scratch,
            part.data_mut(),
            strides,
            width,
            height,
        );
        part
    } else {
        let mut part = I420Buffer::new(across, down);
        let (y_stride, u_stride, v_stride) = part.strides();
        let (y, u, v) = part.data_mut();
        // libyuv's ARGB is B, G, R, A in memory.
        yuv_helper::argb_to_i420(
            pixels,
            stride,
            y,
            y_stride,
            u,
            u_stride,
            v,
            v_stride,
            across as i32,
            down as i32,
        );
        part
    };
    if (part.width(), part.height()) == (width, height) {
        part
    } else {
        part.scale(width as i32, height as i32)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A sink with nobody to send to, and what tells it.
    pub(in crate::stream_worker) fn sink(frames: &Frames) -> (Sink, channel::Sender<Control>) {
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

    /// A picture all of one grey.
    fn grey(width: u32, height: u32, luma: u8) -> I420Buffer {
        let mut picture = I420Buffer::new(width, height);
        let (y, u, v) = picture.data_mut();
        y.fill(luma);
        u.fill(128);
        v.fill(128);
        picture
    }

    /// The first pixel's red of the picture drawn since last looked.
    fn drawn(frames: &Frames) -> Option<u8> {
        frames.take(|_, _, pixels| pixels[0])
    }

    /// Takes a frame, drawn whenever the last one was.
    fn film(sink: &mut Sink, luma: u8) {
        sink.previewed = None;
        sink.frame(&mut grey(320, 180, luma), Instant::now())
            .unwrap();
    }

    #[test]
    fn no_frame_filmed_leaves_a_paused_stream() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (mut sink, controls) = sink(&frames);
        film(&mut sink, 235);
        assert!(drawn(&frames).is_some_and(|red| red > 240));
        // Read with the very next frame, before the loop looks at controls,
        // what came with it left in order.
        controls.send(Control::Switch(Source::Display(1))).unwrap();
        controls
            .send(Control::Hold(Some(Still::default())))
            .unwrap();
        let unsent = sink.unsent;
        film(&mut sink, 235);
        assert_eq!((drawn(&frames), sink.unsent), (None, unsent), "dropped");
        assert!(sink.showing.silent());
        let switch = sink.check(&mut |_| {}).unwrap();
        assert_eq!(switch, Some(Source::Display(1)));
        assert!(drawn(&frames).is_some_and(|red| red < 60), "its card");
        assert_eq!(sink.unsent, unsent + 1);
        // Again only once it's due, and still nothing filmed.
        let paused = sink.showing.paused.as_mut().unwrap();
        (paused.sent, paused.times) = (Some(Instant::now()), STILL_FIRST_FEW);
        sink.check(&mut |_| {}).unwrap();
        film(&mut sink, 235);
        assert_eq!((drawn(&frames), sink.unsent), (None, unsent + 1));
        // The picture kept for this window's own view goes too.
        let mut hidden = Some(grey(320, 180, 235));
        sink.previewed = None;
        sink.draw_hidden(&mut hidden);
        assert!(hidden.is_none() && drawn(&frames).is_none());
        // Told to go on before what was asked for took over: not on what was
        // shared before it.
        controls.send(Control::Hold(None)).unwrap();
        film(&mut sink, 235);
        assert!(!sink.recapture && sink.showing.paused() && sink.showing.silent());
        assert_eq!(drawn(&frames), None);
        // Once it has, a still screen is filmed again, and its frames go.
        sink.switched();
        film(&mut sink, 235);
        assert!(sink.recapture);
        assert!(drawn(&frames).is_some_and(|red| red > 240));
        assert!(!sink.showing.silent());
    }

    #[test]
    fn a_blur_asked_for_while_paused_waits_for_the_next_frame() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (mut sink, controls) = sink(&frames);
        film(&mut sink, 235);
        let heard = Still {
            picture: None,
            heard: true,
        };
        controls.send(Control::Hold(Some(heard))).unwrap();
        controls.send(Control::Blur(true)).unwrap();
        sink.check(&mut |_| {}).unwrap();
        assert!(sink.blur && sink.veil.is_none());
        assert!(!sink.showing.silent(), "its sound goes on as chosen");
    }

    #[test]
    fn going_on_waits_for_the_last_thing_asked_for_and_no_longer() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (mut sink, controls) = sink(&frames);
        let send = |control| controls.send(control).unwrap();
        send(Control::Hold(Some(Still::default())));
        send(Control::Switch(Source::Display(1)));
        send(Control::Hold(None));
        sink.heed();
        // Another is still to be taken up.
        sink.switched();
        assert!(sink.showing.paused());
        assert_eq!(sink.check(&mut |_| {}).unwrap(), Some(Source::Display(1)));
        assert!(sink.showing.paused());
        // Paused again meanwhile, it stays so.
        send(Control::Hold(Some(Still::default())));
        sink.heed();
        sink.switched();
        assert!(sink.showing.paused());
        // With nothing else asked for it goes on at once.
        send(Control::Hold(None));
        sink.heed();
        assert!(!sink.showing.paused() && sink.recapture);
    }

    #[test]
    fn nothing_made_of_what_was_shared_before_goes_out_after() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (mut sink, controls) = sink(&frames);
        let line = crate::ink::Stroke {
            tool: crate::ink::Tool::Line,
            colour: 0,
            width: 20,
            spots: vec![(0, 0), (9, 9)],
        };
        for ink in [Ink::Open, Ink::Draw(crate::ink::Edit::Add(line))] {
            controls.send(Control::Ink(ink)).unwrap();
        }
        film(&mut sink, 235);
        sink.thumbnail = Some("the old screen".into());
        let _ = drawn(&frames);
        sink.taken_over();
        assert!(sink.recapture, "what's shared now gives the last frame");
        let mut told = Vec::new();
        sink.previewed = None;
        sink.check(&mut |report| told.push(report)).unwrap();
        assert!(
            !told
                .iter()
                .any(|told| matches!(told, Report::Preview { .. }))
        );
        // Nor is the picture kept to draw on sent again.
        assert_eq!(drawn(&frames), None);
    }

    #[test]
    fn only_a_part_has_a_still_screen_filmed_again() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (mut sink, controls) = sink(&frames);
        controls.send(Control::View(Some(View::WHOLE))).unwrap();
        sink.heed();
        assert!(!sink.recapture, "the whole is what they see already");
        let near = View {
            zoom: 2.0,
            ..View::WHOLE
        };
        controls.send(Control::View(Some(near))).unwrap();
        sink.heed();
        assert!(std::mem::take(&mut sink.recapture));
        controls
            .send(Control::View(Some(View { zoom: 3.0, ..near })))
            .unwrap();
        sink.heed();
        assert!(!sink.recapture, "it's kept by now");
    }

    #[test]
    fn a_board_goes_out_whole_after_a_pause_and_its_memory_goes_with_it() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (mut sink, controls) = sink(&frames);
        let send = |control| controls.send(control).unwrap();
        let most = (1280, 720);
        send(Control::Board(crate::ink::Edit::Undo));
        assert!(sink.board_frame(most, true).is_none(), "no board to change");
        send(Control::Board(crate::ink::Edit::Show(vec![])));
        assert!(sink.board_frame(most, true).is_none(), "nor one asked for");
        send(Control::Switch(Source::Board));
        send(Control::Board(crate::ink::Edit::Show(vec![])));
        let first = sink.board_frame(most, true).unwrap().unwrap();
        assert_eq!((first.width(), first.height()), most);
        assert!(drawn(&frames).is_some_and(|red| red > 240), "its paper");
        assert_eq!(sink.done(), 0, "it still waits");
        sink.check(&mut |_| {}).unwrap();
        assert_eq!(sink.done(), 1);
        sink.switched();
        // Nothing of it leaves while paused; going on sends it again.
        send(Control::Hold(Some(Still::default())));
        sink.previewed = None;
        let _ = sink.board_frame(most, true);
        assert_eq!(drawn(&frames), None);
        send(Control::Hold(None));
        assert!(sink.board_frame(most, false).is_some());
        assert!(drawn(&frames).is_some_and(|red| red > 240));
        // Asked for again, it's kept; else its memory goes.
        send(Control::Switch(Source::Board));
        sink.heed();
        sink.showing.shares(&Source::Display(1));
        assert!(sink.showing.board.is_some());
        sink.check(&mut |_| {}).unwrap();
        sink.showing.shares(&Source::Display(1));
        assert!(sink.showing.board.is_none());
    }

    #[test]
    fn a_pause_and_its_end_make_a_preview_no_sooner_than_apart() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (mut sink, controls) = sink(&frames);
        sink.streaming = true;
        let made = Instant::now();
        sink.showing.pictured = Some(made);
        sink.thumbnail = Some("filmed".into());
        controls
            .send(Control::Hold(Some(Still::default())))
            .unwrap();
        sink.heed();
        assert_eq!(sink.thumbnail, None, "none of what was filmed is told");
        assert_eq!(sink.preview_due, Some(made + PREVIEW_APART));
    }

    #[test]
    fn the_still_picture_is_whole_on_its_ground_at_any_size() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("still.png");
        image::RgbaImage::from_pixel(40, 10, image::Rgba([255, 255, 255, 255]))
            .save(&path)
            .unwrap();
        for size in [(1280, 720), (320, 180), (2, 2)] {
            let shown = still_picture(Some(&path), size);
            assert_eq!((shown.width(), shown.height()), size);
        }
        let shown = still_picture(Some(&path), (1280, 720));
        let (luma, _, _) = shown.data();
        let at = |x: usize, y: usize| luma[y * shown.strides().0 as usize + x];
        assert!(at(640, 360) > 220 && at(4, 360) > 220, "as wide as it fits");
        assert!(at(640, 20) < 60, "the ground over it");
        // Gone since: the card with its two bars.
        let shown = still_picture(Some(&folder.path().join("none.png")), (1280, 720));
        let (luma, _, _) = shown.data();
        assert!(luma.iter().any(|luma| *luma > 180), "the bars");
        assert!(!is_black(&shown), "Discord's preview takes it");
        assert_eq!(contained((40, 10), (1280, 720)), (1280, 320));
        assert_eq!(contained((4000, 8000), (1280, 720)), (360, 720));
    }

    #[test]
    fn a_part_stays_inside_the_picture_in_even_steps() {
        for size in [(1920, 1080), (321, 181), (2, 2), (3840, 1080)] {
            for zoom in [0.0, 1.0, 1.3, 2.0, 3.7, 9.0, f32::NAN] {
                for (x, y) in [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0), (-3.0, 7.0)] {
                    let view = View { x, y, zoom };
                    let (left, top, width, height) = view.part(size);
                    assert!([left, top, width, height].iter().all(|side| side % 2 == 0));
                    assert!(width >= 2 && height >= 2);
                    assert!(left + width <= size.0 && top + height <= size.1);
                }
            }
        }
        assert_eq!(View::WHOLE.part((1920, 1080)), (0, 0, 1920, 1080));
        let corner = View {
            x: 1.0,
            y: 1.0,
            zoom: 2.0,
        };
        assert_eq!(corner.part((1920, 1080)), (960, 540, 960, 540));
    }

    #[test]
    fn the_wheel_keeps_what_is_under_the_pointer_and_a_drag_moves_it() {
        let at = (0.8, 0.3);
        let under = |view: View| view.x + (at.0 - 0.5) / view.zoom;
        let first = View::WHOLE.wheeled(at, 3.0);
        let second = first.wheeled(at, 2.0);
        assert!(first.zoom > 1.0 && second.zoom > first.zoom);
        assert!((under(first) - 0.8).abs() < 0.001);
        assert!((under(second) - 0.8).abs() < 0.001);
        assert_eq!(second.wheeled(at, 100.0).zoom, MOST_VIEW);
        assert_eq!(second.wheeled(at, -100.0), View::WHOLE);
        assert!(second.dragged((0.1, 0.0)).x < second.x);
        assert_eq!(View::WHOLE.dragged((0.4, 0.4)), View::WHOLE);
    }

    #[test]
    fn viewers_are_moved_smoothly_and_the_whole_costs_nothing() {
        let mut showing = Showing::default();
        let start = Instant::now();
        assert_eq!(showing.take_view(start), None, "as ever");
        let near = View {
            x: 0.25,
            y: 0.25,
            zoom: 2.0,
        };
        showing.from = Some((View::WHOLE, start));
        showing.view = Some(near);
        let mut before = 1.0;
        for step in 1..=4 {
            let view = showing.turned(start + VIEW_TURN * step / 4).unwrap();
            assert!(view.zoom > before, "nearer each time");
            before = view.zoom;
        }
        assert_eq!(showing.turned(start + VIEW_TURN * 2), None, "there");
        assert_eq!(showing.take_view(start + VIEW_TURN * 2), Some(near));
        // Let go of: back to the whole, then nothing more to do.
        let later = start + VIEW_TURN * 3;
        showing.from = Some((near, later));
        showing.view = None;
        assert!(showing.turned(later + VIEW_TURN / 2).is_some());
        assert_eq!(showing.turned(later + VIEW_TURN), Some(View::WHOLE));
        assert!(!showing.viewing(later + VIEW_TURN));
    }

    #[test]
    fn a_part_goes_out_at_the_whole_pictures_size() {
        // A camera's: dark on the left, light on the right.
        let mut picture = grey(320, 180, 16);
        let stride = picture.strides().0 as usize;
        for row in picture.data_mut().0.chunks_mut(stride) {
            row[160..320].fill(235);
        }
        let right = View {
            x: 1.0,
            y: 0.5,
            zoom: 2.0,
        };
        let part = part_of(&picture, right);
        assert_eq!((part.width(), part.height()), (320, 180));
        assert!(part.data().0[4] > 220 && part.data().0[300] > 220);
        // A screen's, sent larger and smaller than the part, in either
        // colours, from its last corner too.
        let (width, height) = (1600_u32, 900_u32);
        let pixels: Vec<u8> = (0..width * height)
            .flat_map(|pixel| {
                let level = if pixel % width < width / 2 { 0 } else { 255 };
                [level, level, level, 255]
            })
            .collect();
        for most in [(1600, 900), (1280, 720), (640, 360)] {
            let mut kept = Kept::default();
            kept.take(&pixels, width * 4, (width, height), most);
            let corner = View { y: 1.0, ..right };
            let part = kept.picture(corner);
            assert_eq!((part.width(), part.height()), most);
            assert!(part.data().0[4] > 200, "the light half alone");
            let whole = kept.picture(View::WHOLE);
            assert_eq!((whole.width(), whole.height()), most);
            assert!(whole.data().0[4] < 40);
        }
    }
}
