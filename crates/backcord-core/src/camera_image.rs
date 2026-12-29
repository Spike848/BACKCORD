//! Camera Image: a camera's exposure and saturation, and the part of its
//! picture taken, changed on each picture before it's shown here and sent.
//! Each camera has its own ([`set_own`]); one with none has the exposure and
//! saturation kept for every camera ([`set`]). All are process-wide, set by
//! the window and read by the camera's thread; while nothing is changed a
//! picture passes through untouched, with no copy.

use std::{collections::BTreeMap, sync::RwLock};

use crate::{camera::Sink, picture::I420};

/// How a camera's picture is changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    /// From -100 to 100, 0 as the camera films.
    pub exposure: i32,
    /// From 0 (grey) to 200, 100 as the camera films.
    pub saturation: i32,
    /// How much larger the part taken shows, from 100 (all of it) to
    /// [`Look::NEAREST`] percent.
    pub zoom: u32,
    /// Where that part is, from the left and from the top: 0 to 100, 50 in
    /// the middle.
    pub across: u32,
    pub down: u32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            exposure: 0,
            saturation: 100,
            zoom: 100,
            across: 50,
            down: 50,
        }
    }
}

impl Look {
    /// The most a part is enlarged, in percent.
    pub const NEAREST: u32 = 300;

    /// Whether the picture is the camera's own: nothing cropped, wherever
    /// the part taken would be.
    pub fn at_rest(self) -> bool {
        self.exposure == 0 && self.saturation == 100 && self.zoom == 100
    }

    /// As it's kept: its five numbers, in order.
    pub fn written(self) -> String {
        format!(
            "{} {} {} {} {}",
            self.exposure, self.saturation, self.zoom, self.across, self.down
        )
    }

    /// What [`Self::written`] wrote, each number held within its range; none
    /// for anything else.
    pub fn read(written: &str) -> Option<Self> {
        let numbers: Vec<i32> = written
            .split(' ')
            .map(|number| number.parse().ok())
            .collect::<Option<_>>()?;
        let [exposure, saturation, zoom, across, down] = numbers[..] else {
            return None;
        };
        Some(Self {
            exposure: exposure.clamp(-100, 100),
            saturation: saturation.clamp(0, 200),
            zoom: zoom.clamp(100, Self::NEAREST as i32) as u32,
            across: across.clamp(0, 100) as u32,
            down: down.clamp(0, 100) as u32,
        })
    }

    /// The part of a `width` by `height` picture taken: its left, top, width
    /// and height, all even, as the colours have a pixel for each two.
    fn part(self, width: u32, height: u32) -> (u32, u32, u32, u32) {
        let side = |whole: u32, at: u32| {
            let part = (whole * 100 / self.zoom.max(100)).max(2) & !1;
            let part = part.min(whole);
            (((whole - part) * at.min(100) / 100) & !1, part)
        };
        let (left, wide) = side(width, self.across);
        let (top, high) = side(height, self.down);
        (left, top, wide, high)
    }
}

/// The looks of the cameras that have their own, by the camera's id.
static OWN: RwLock<BTreeMap<String, Look>> = RwLock::new(BTreeMap::new());

/// Gives each camera of `looks` its own, and the others none, from the next
/// picture on.
pub fn set_own(looks: BTreeMap<String, Look>) {
    *OWN.write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = looks;
}

/// The cameras' own looks.
pub fn own() -> BTreeMap<String, Look> {
    OWN.read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// The look of the camera `id`: its own, or every camera's.
fn look(id: &str) -> Look {
    let own = OWN
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(id)
        .copied();
    own.unwrap_or_else(|| {
        let (exposure, saturation) = get();
        Look {
            exposure,
            saturation,
            ..Look::default()
        }
    })
}

/// The exposure, from -100 to 100, 0 as the camera films, in the high 32
/// bits; and the saturation, from 0 (grey) to 200, 100 as the camera
/// films, in the low ones: one value, so a picture never reads one of a
/// change without the other.
static IMAGE: crate::shared::Shared<u64> = crate::shared::Shared::<u64>::new(100);

/// Sets both for the cameras with none of their own, from the next picture
/// on.
pub fn set(exposure: i32, saturation: i32) {
    let exposure = exposure.clamp(-100, 100) as u32;
    let saturation = saturation.clamp(0, 200) as u32;
    IMAGE.store((u64::from(exposure) << 32) | u64::from(saturation));
}

/// What's set: the exposure and the saturation.
pub fn get() -> (i32, i32) {
    let image = IMAGE.load();
    ((image >> 32) as u32 as i32, image as u32 as i32)
}

/// What each luma value becomes at `exposure`: up to two stops brighter
/// or darker round black, within video's range.
pub fn luma_table(exposure: i32) -> [u8; 256] {
    let gain = 2f32.powf(exposure as f32 / 50.0);
    std::array::from_fn(|value| (16.0 + (value as f32 - 16.0) * gain).clamp(16.0, 235.0) as u8)
}

/// What each chroma value becomes at `saturation`: nearer to grey or
/// further from it.
pub fn chroma_table(saturation: i32) -> [u8; 256] {
    let gain = saturation as f32 / 100.0;
    std::array::from_fn(|value| {
        (128.0 + (value as f32 - 128.0) * gain)
            .round()
            .clamp(16.0, 240.0) as u8
    })
}

/// The part of `plane` that starts at `left` and `top`, `width` by `height`,
/// through `table` when there's one, with no gap between its rows.
fn cut(
    plane: &[u8],
    stride: u32,
    (left, top, width, height): (u32, u32, u32, u32),
    table: Option<&[u8; 256]>,
    out: &mut Vec<u8>,
) {
    out.clear();
    let rows = plane.chunks(stride.max(1) as usize);
    for row in rows.skip(top as usize).take(height as usize) {
        let row = &row[left as usize..(left + width) as usize];
        match table {
            Some(table) => out.extend(row.iter().map(|value| table[usize::from(*value)])),
            None => out.extend_from_slice(row),
        }
    }
}

/// `sink`, given each picture of the camera `id` as Camera Image changes it.
/// Its planes' copies are made once and written again for each picture, and
/// only while something is changed. A part taken is scaled back to the
/// picture's own size, so moving the slider never changes the size sent.
pub fn adjusting(id: &str, mut sink: Sink) -> Sink {
    let id = id.to_owned();
    let (mut y, mut u, mut v) = (Vec::new(), Vec::new(), Vec::new());
    let mut whole = Vec::new();
    let mut made = (0, 100);
    let (mut luma, mut chroma) = (luma_table(0), chroma_table(100));
    Box::new(move |picture: &I420<'_>| {
        let look = look(&id);
        if look.at_rest() {
            return sink(picture);
        }
        let set = (look.exposure, look.saturation);
        if set != made {
            (luma, chroma) = (luma_table(set.0), chroma_table(set.1));
            made = set;
        }
        if look.zoom > 100 && picture.width >= 4 && picture.height >= 4 {
            let (left, top, width, height) = look.part(picture.width, picture.height);
            let half = (left / 2, top / 2, width / 2, height / 2);
            let light = (set.0 != 0).then_some(&luma);
            let colour = (set.1 != 100).then_some(&chroma);
            let strides = picture.strides;
            cut(
                picture.y,
                strides[0],
                (left, top, width, height),
                light,
                &mut y,
            );
            cut(picture.u, strides[1], half, colour, &mut u);
            cut(picture.v, strides[2], half, colour, &mut v);
            let part = I420 {
                width,
                height,
                y: &y,
                u: &u,
                v: &v,
                strides: [width, width / 2, width / 2],
            };
            return sink(&part.scaled(&mut whole, picture.width, picture.height));
        }
        let through = |plane: &[u8], table: &[u8; 256], out: &mut Vec<u8>| {
            out.clear();
            out.extend(plane.iter().map(|value| table[usize::from(*value)]));
        };
        // The exposure alone leaves the colour planes as they are.
        through(picture.y, &luma, &mut y);
        let colours = set.1 != 100;
        if colours {
            through(picture.u, &chroma, &mut u);
            through(picture.v, &chroma, &mut v);
        }
        sink(&I420 {
            width: picture.width,
            height: picture.height,
            y: &y,
            u: if colours { &u } else { picture.u },
            v: if colours { &v } else { picture.v },
            strides: picture.strides,
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_leave_a_picture_alone_at_rest_and_stay_in_range() {
        let (luma, chroma) = (luma_table(0), chroma_table(100));
        for value in 16..=235u8 {
            assert_eq!(luma[usize::from(value)], value);
        }
        for value in 16..=240u8 {
            assert_eq!(chroma[usize::from(value)], value);
        }
        // Brighter and darker round black; grey with no saturation.
        assert!(luma_table(50)[100] > 100 && luma_table(-50)[100] < 100);
        assert_eq!(luma_table(100)[16], 16);
        assert_eq!(luma_table(100)[255], 235);
        assert!(chroma_table(0).iter().all(|value| *value == 128));
        assert!(chroma_table(200)[200] > 200 && chroma_table(200)[60] < 60);
        assert!(chroma_table(200).iter().all(|v| (16..=240).contains(v)));
    }

    /// One test sets them, as they're the whole process's.
    #[test]
    fn a_picture_passes_untouched_until_something_is_set() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let keeps = seen.clone();
        let mut sink = adjusting(
            "a camera with none",
            Box::new(move |picture| {
                keeps.lock().unwrap().push((
                    picture.y.as_ptr() as usize,
                    picture.y.to_vec(),
                    picture.u.to_vec(),
                ));
            }),
        );
        let (y, u, v) = (vec![100u8; 16], vec![200u8; 4], vec![60u8; 4]);
        let picture = I420 {
            width: 4,
            height: 4,
            y: &y,
            u: &u,
            v: &v,
            strides: [4, 2, 2],
        };
        set(0, 100);
        sink(&picture);
        set(50, 100);
        sink(&picture);
        set(0, 0);
        sink(&picture);
        set(0, 100);
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0].0, y.as_ptr() as usize, "the camera's own planes");
        assert!(seen[1].1.iter().all(|value| *value > 100), "brighter");
        assert_eq!(seen[1].2, u, "its colours as they were");
        assert_eq!(seen[2].1, y);
        assert!(seen[2].2.iter().all(|value| *value == 128), "grey");
    }

    #[test]
    fn a_look_is_kept_and_read_back_within_its_ranges() {
        let look = Look {
            exposure: -20,
            saturation: 130,
            zoom: 150,
            across: 0,
            down: 100,
        };
        assert_eq!(Look::read(&look.written()), Some(look));
        assert_eq!(
            Look::read("900 -5 5000 101 -1"),
            Some(Look {
                exposure: 100,
                saturation: 0,
                zoom: Look::NEAREST,
                across: 100,
                down: 0,
            })
        );
        for wrong in ["", "1 2 3", "1 2 3 4 5 6", "a b c d e"] {
            assert_eq!(Look::read(wrong), None, "{wrong:?}");
        }
        assert!(Look::default().at_rest());
        // Where nothing is cut, where the part would be changes nothing.
        assert!(
            Look {
                across: 0,
                ..Look::default()
            }
            .at_rest()
        );
        assert!(!look.at_rest());
    }

    #[test]
    fn the_part_taken_stays_in_the_picture_and_even() {
        for (width, height) in [(1280, 720), (640, 480), (854, 480), (176, 144)] {
            for zoom in [100, 105, 133, 200, Look::NEAREST] {
                for at in [0, 33, 50, 100] {
                    let look = Look {
                        zoom,
                        across: at,
                        down: at,
                        ..Look::default()
                    };
                    let (left, top, wide, high) = look.part(width, height);
                    assert!([left, top, wide, high].iter().all(|side| side % 2 == 0));
                    assert!(left + wide <= width && top + high <= height);
                    assert!(wide >= 2 && high >= 2);
                }
            }
        }
        let look = Look {
            zoom: 200,
            ..Look::default()
        };
        assert_eq!(look.part(1280, 720), (320, 180, 640, 360), "the middle");
    }

    /// The only test that sets the cameras' own, the whole process's.
    #[test]
    fn each_camera_has_its_own_look_and_keeps_its_size() {
        let filmed = |id: &str| {
            let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let keeps = seen.clone();
            let mut sink = adjusting(
                id,
                Box::new(move |picture| {
                    let size = (picture.width, picture.height);
                    keeps.lock().unwrap().push((size, picture.y.to_vec()));
                }),
            );
            // 8 by 8, its left half dark and its right light, each row with
            // 2 bytes after it that are no part of it.
            let y: Vec<u8> = (0..80)
                .map(|at| match at % 10 {
                    0..4 => 40,
                    4..8 => 200,
                    _ => 99,
                })
                .collect();
            let (u, v) = ([100u8; 20], [150u8; 20]);
            sink(&I420 {
                width: 8,
                height: 8,
                y: &y,
                u: &u,
                v: &v,
                strides: [10, 5, 5],
            });
            drop(sink);
            seen.lock().unwrap().remove(0)
        };
        let near = |across| Look {
            zoom: 200,
            across,
            ..Look::default()
        };
        set_own(
            [
                ("left".to_owned(), near(0)),
                ("right".to_owned(), near(100)),
            ]
            .into(),
        );
        let (size, dark) = filmed("left");
        assert_eq!(size, (8, 8), "the size stays");
        assert_eq!(dark, [40; 64], "the left half alone");
        assert_eq!(filmed("right"), ((8, 8), vec![200; 64]));
        assert_eq!(filmed("another").1.len(), 80, "untouched, as it came");
        set_own(BTreeMap::new());
    }
}
