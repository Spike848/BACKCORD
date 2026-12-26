//! Camera Image: the camera's exposure and saturation, changed on each
//! picture before it's shown here and sent. Both are process-wide, set by
//! the window and read by the camera's thread; while neither is changed a
//! picture passes through untouched, with no copy.

use crate::{camera::Sink, picture::I420};

/// The exposure, from -100 to 100, 0 as the camera films, in the high 32
/// bits; and the saturation, from 0 (grey) to 200, 100 as the camera
/// films, in the low ones: one value, so a picture never reads one of a
/// change without the other.
static IMAGE: crate::shared::Shared<u64> = crate::shared::Shared::<u64>::new(100);

/// Sets both, from the next picture on.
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

/// `sink`, given each picture as Camera Image changes it. Its planes'
/// copies are made once and written again for each picture, and only
/// while something is changed.
pub fn adjusting(mut sink: Sink) -> Sink {
    let (mut y, mut u, mut v) = (Vec::new(), Vec::new(), Vec::new());
    let mut made = (0, 100);
    let (mut luma, mut chroma) = (luma_table(0), chroma_table(100));
    Box::new(move |picture: &I420<'_>| {
        let set = get();
        if set == (0, 100) {
            return sink(picture);
        }
        if set != made {
            (luma, chroma) = (luma_table(set.0), chroma_table(set.1));
            made = set;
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
        let mut sink = adjusting(Box::new(move |picture| {
            keeps.lock().unwrap().push((
                picture.y.as_ptr() as usize,
                picture.y.to_vec(),
                picture.u.to_vec(),
            ));
        }));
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
}
