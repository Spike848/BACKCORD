//! This account's own camera in a corner of its stream, in the picture itself:
//! BACKCORD's own process, where the call films, hands its pictures over
//! (`stream_camera.rs`), and each is laid over what's shared as what's drawn
//! is ([`Over`]), never under a pause or a blur.

use std::path::Path;

use super::*;

/// The camera's pictures and where they show.
pub(super) struct Filmed {
    frames: Frames,
    path: PathBuf,
    inset: Inset,
    /// The newest picture, R, G, B, A, and its size.
    rgba: Vec<u8>,
    size: (u32, u32),
    scratch: Vec<u8>,
    /// It at the size it shows at and its place, for pictures of this size.
    made: Option<(I420Buffer, [u32; 4], (u32, u32))>,
    /// The bytes it was laid over, row by row.
    under: Vec<u8>,
}

/// Where a camera of `camera`'s size shows in a picture of `picture`'s: its
/// left, top, right and bottom, all even; none in one too small.
fn place(camera: (u32, u32), inset: Inset, picture: (u32, u32)) -> Option<[u32; 4]> {
    let (width, height) = picture;
    let side = width.min(height);
    if side < 32 || camera.0 == 0 || camera.1 == 0 {
        return None;
    }
    let shaped = |length: u32, by: u32, of: u32| {
        (u64::from(length) * u64::from(by) / u64::from(of)).min(u64::from(u32::MAX)) as u32
    };
    let mut tall = height * u32::from(inset.percent.clamp(5, 50)) / 100;
    let mut wide = shaped(tall, camera.0, camera.1);
    if wide > width / 2 {
        wide = width / 2;
        tall = shaped(wide, camera.1, camera.0);
    }
    let (wide, tall) = ((wide & !1).max(2), (tall & !1).max(2));
    let margin = (side / 40) & !1;
    let (right, below) = match inset.corner {
        Corner::TopLeft => (false, false),
        Corner::TopRight => (true, false),
        Corner::BottomLeft => (false, true),
        Corner::BottomRight => (true, true),
    };
    let along = |far: bool, whole: u32, length: u32| {
        if far {
            (whole - margin - length) & !1
        } else {
            margin
        }
    };
    let (left, top) = (along(right, width, wide), along(below, height, tall));
    Some([left, top, left + wide, top + tall])
}

/// Gives `each` the rows of the picture's three planes inside a place, with
/// the plane and the row.
fn rows(
    picture: &mut I420Buffer,
    [left, top, right, bottom]: [u32; 4],
    mut each: impl FnMut(usize, usize, &mut [u8]),
) {
    let strides = picture.strides();
    let (y, u, v) = picture.data_mut();
    let planes = [(y, strides.0, 1), (u, strides.1, 2), (v, strides.2, 2)];
    for (plane, (bytes, stride, part)) in planes.into_iter().enumerate() {
        for row in 0..(bottom - top) / part {
            let start = ((top / part + row) * stride + left / part) as usize;
            let end = start + ((right - left) / part) as usize;
            if let Some(line) = bytes.get_mut(start..end) {
                each(plane, row as usize, line);
            }
        }
    }
}

impl Filmed {
    fn open(path: PathBuf, inset: Inset) -> Result<Self> {
        Ok(Self {
            frames: Frames::join(&path)?,
            path,
            inset,
            rgba: Vec::new(),
            size: (0, 0),
            scratch: Vec::new(),
            made: None,
            under: Vec::new(),
        })
    }

    fn is_of(&self, path: &Path) -> bool {
        self.path == path
    }

    /// Takes the newest picture; whether one came since the last.
    pub(super) fn take(&mut self) -> bool {
        let (rgba, size) = (&mut self.rgba, &mut self.size);
        let came = self.frames.take(|width, height, pixels| {
            rgba.clear();
            rgba.extend_from_slice(pixels);
            *size = (width, height);
        });
        if came.is_some() {
            self.made = None;
        }
        came.is_some()
    }

    /// The newest picture as one of `size` shows it.
    fn make(&mut self, size: (u32, u32)) -> Option<(I420Buffer, [u32; 4], (u32, u32))> {
        let place = place(self.size, self.inset, size)?;
        let [left, top, right, bottom] = place;
        self.scratch.clear();
        self.scratch.extend_from_slice(&self.rgba);
        let mut whole = I420Buffer::new(self.size.0, self.size.1);
        rgba_in(&mut self.scratch, &mut whole, Colours::of_stream(size.1));
        let shown = whole.scale((right - left) as i32, (bottom - top) as i32);
        Some((shown, place, size))
    }

    /// Lays the newest picture over `picture`, until [`Filmed::lift`];
    /// nothing before the first.
    pub(super) fn lay(&mut self, picture: &mut I420Buffer) {
        self.take();
        self.under.clear();
        let size = (picture.width(), picture.height());
        if self.made.as_ref().is_none_or(|(_, _, of)| *of != size) {
            self.made = self.make(size);
        }
        let Some((shown, place, _)) = &self.made else {
            return;
        };
        let (y, u, v) = shown.data();
        let strides = shown.strides();
        let planes = [(y, strides.0), (u, strides.1), (v, strides.2)];
        let under = &mut self.under;
        rows(picture, *place, |plane, row, line| {
            under.extend_from_slice(line);
            let (bytes, stride) = planes[plane];
            let start = row * stride as usize;
            if let Some(from) = bytes.get(start..start + line.len()) {
                line.copy_from_slice(from);
            }
        });
    }

    /// Puts back what it was last laid over, in the same picture.
    pub(super) fn lift(&mut self, picture: &mut I420Buffer) {
        let Some((_, place, _)) = self.made.as_ref().filter(|_| !self.under.is_empty()) else {
            return;
        };
        let mut under = self.under.as_slice();
        rows(picture, *place, |_, _, line| {
            if let Some((was, rest)) = under.split_at_checked(line.len()) {
                line.copy_from_slice(was);
                under = rest;
            }
        });
        self.under.clear();
    }
}

impl Sink {
    /// The camera at this path shows there from now on, or none does.
    pub(super) fn hear_camera(&mut self, camera: Option<(PathBuf, Inset)>) {
        let over = &mut self.showing.over;
        let now = Instant::now();
        let Some((path, inset)) = camera else {
            over.show_camera(None, now);
            return;
        };
        if let Some(shown) = over.camera().filter(|shown| shown.is_of(&path)) {
            (shown.inset, shown.made) = (inset, None);
            over.owed = over::AGAIN;
            return;
        }
        let opened = Filmed::open(path, inset).inspect_err(|error| {
            tracing::warn!(
                error = format!("{error:#}"),
                "the camera can't show over the stream"
            );
        });
        over.show_camera(opened.ok(), now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: Inset = Inset {
        corner: Corner::BottomRight,
        percent: 25,
    };

    fn dark(width: u32, height: u32) -> I420Buffer {
        let mut picture = I420Buffer::new(width, height);
        let (y, u, v) = picture.data_mut();
        y.fill(16);
        u.fill(128);
        v.fill(128);
        picture
    }

    /// The camera's pictures, all white, and who writes them.
    fn camera() -> (Frames, Writer) {
        let frames = Frames::create(64, 36).unwrap();
        let writer = Writer::open(&frames.path().unwrap()).unwrap();
        (frames, writer)
    }

    fn film(writer: &mut Writer) {
        writer.write(64, 36, |pixels| pixels[..64 * 36 * 4].fill(255));
    }

    fn light(picture: &I420Buffer, x: u32, y: u32) -> u8 {
        picture.data().0[(y * picture.strides().0 + x) as usize]
    }

    #[test]
    fn it_sits_whole_in_its_corner_at_every_size() {
        for size in [
            (1920, 1080),
            (1280, 720),
            (854, 480),
            (641, 361),
            (480, 854),
        ] {
            for corner in Corner::ALL {
                for camera in [(640, 360), (270, 360), (640, 100)] {
                    let inset = Inset {
                        corner,
                        percent: 35,
                    };
                    let [left, top, right, bottom] = place(camera, inset, size).unwrap();
                    assert!(left < right && right <= size.0 && top < bottom && bottom <= size.1);
                    assert!([left, top, right, bottom].iter().all(|side| side % 2 == 0));
                    let (on_left, on_top) = (left < size.0 - right, top < size.1 - bottom);
                    let wanted = match corner {
                        Corner::TopLeft => (true, true),
                        Corner::TopRight => (false, true),
                        Corner::BottomLeft => (true, false),
                        Corner::BottomRight => (false, false),
                    };
                    assert_eq!((on_left, on_top), wanted, "{size:?} {corner:?} {camera:?}");
                }
            }
        }
        assert_eq!(place((640, 360), SMALL, (16, 16)), None);
        assert_eq!(place((0, 0), SMALL, (1280, 720)), None, "none came yet");
    }

    #[test]
    fn its_laid_over_the_picture_and_lifted_whole() {
        let (frames, mut writer) = camera();
        let mut filmed = Filmed::open(frames.path().unwrap(), SMALL).unwrap();
        let mut picture = dark(1280, 720);
        filmed.lay(&mut picture);
        assert_eq!(light(&picture, 1200, 650), 16, "nothing before the first");
        filmed.lift(&mut picture);
        film(&mut writer);
        filmed.lay(&mut picture);
        assert!(light(&picture, 1200, 650) > 230);
        assert_eq!(light(&picture, 100, 100), 16);
        filmed.lift(&mut picture);
        assert!(picture.data() == dark(1280, 720).data());
    }

    /// The red near the preview's last corner, drawn since last looked.
    fn corner(frames: &Frames) -> Option<u8> {
        frames.take(|width, height, pixels| {
            let at = (height * 9 / 10 * width + width * 9 / 10) as usize;
            pixels[at * 4]
        })
    }

    /// As if nothing had been filmed or shown for a while.
    fn still(sink: &mut Sink) {
        sink.showing.over.rest();
        sink.previewed = None;
    }

    #[test]
    fn a_still_screen_goes_again_as_the_camera_moves_and_never_paused() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (mut sink, controls) = super::super::showing::tests::sink(&frames);
        let (filmed, mut writer) = camera();
        let shown = Control::Camera(Some((filmed.path().unwrap(), SMALL)));
        controls.send(shown).unwrap();
        film(&mut writer);
        sink.frame(&mut dark(640, 360), Instant::now()).unwrap();
        assert!(corner(&frames).is_some_and(|red| red > 230));
        for _ in 0..8 {
            still(&mut sink);
            sink.check(&mut |_| {}).unwrap();
        }
        let _ = corner(&frames);
        let unsent = sink.unsent;
        still(&mut sink);
        sink.previewed = Some((Instant::now(), (640, 360)));
        sink.check(&mut |_| {}).unwrap();
        assert_eq!(sink.unsent, unsent, "neither moves");
        film(&mut writer);
        still(&mut sink);
        sink.check(&mut |_| {}).unwrap();
        assert_eq!(sink.unsent, unsent + 1);
        // Paused, the camera is as hidden as the rest.
        controls
            .send(Control::Hold(Some(Still::default())))
            .unwrap();
        film(&mut writer);
        still(&mut sink);
        sink.check(&mut |_| {}).unwrap();
        assert!(corner(&frames).is_some_and(|red| red < 60));
        // Turned off, it's in no picture after.
        controls.send(Control::Hold(None)).unwrap();
        controls.send(Control::Camera(None)).unwrap();
        sink.previewed = None;
        sink.frame(&mut dark(640, 360), Instant::now()).unwrap();
        assert!(corner(&frames).is_some_and(|red| red < 20));
        assert!(sink.showing.over.camera().is_none());
    }
}
