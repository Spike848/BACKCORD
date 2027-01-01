//! Custom App Icon, in Advanced: a picture of one's own in place of
//! BACKCORD's logo on the window, the taskbar and the tray, from the next
//! start. It's read once as BACKCORD starts (`load`), square, 256 pixels.

use std::{
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, PoisonError},
    thread::JoinHandle,
};

/// The picture as straight RGBA, and its side.
pub struct Icon {
    pub pixels: Vec<u8>,
    pub side: u32,
}

static ICON: OnceLock<Option<Icon>> = OnceLock::new();

/// The thread reading it, until it's first asked for.
static READING: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

/// The side it's kept at.
const SIDE: u32 = 256;

/// Reads the icon at `path`, the one chosen in Settings, if any, once, beside
/// the rest of the start: it's the person's own file, a photo of any size.
pub(crate) fn load(path: Option<&str>) {
    let Some(path) = path.map(PathBuf::from) else {
        return;
    };
    let reads = std::thread::Builder::new()
        .name("backcord-app-icon".into())
        .spawn(move || {
            ICON.get_or_init(|| match read(&path) {
                Ok(icon) => Some(icon),
                Err(why) => {
                    tracing::warn!(why, "Custom App Icon's picture wasn't taken");
                    None
                }
            });
        });
    match reads {
        Ok(reads) => *READING.lock().unwrap_or_else(PoisonError::into_inner) = Some(reads),
        Err(error) => tracing::warn!(%error, "Custom App Icon's picture wasn't read"),
    }
}

/// The picture at `path`, cut square about its centre and sized to [`SIDE`].
pub(crate) fn read(path: &Path) -> Result<Icon, String> {
    // Upright, as a phone's photo says it's to be turned.
    let picture = std::fs::read(path)
        .ok()
        .and_then(|data| backcord_core::still::upright(&data, image::Limits::default()).ok())
        .ok_or_else(|| "BACKCORD couldn't read that picture.".to_owned())?;
    let side = picture.width().min(picture.height());
    if side == 0 {
        return Err("The picture is empty.".to_owned());
    }
    let square = picture.crop_imm(
        (picture.width() - side) / 2,
        (picture.height() - side) / 2,
        side,
        side,
    );
    let pixels = square
        .resize_exact(SIDE, SIDE, image::imageops::FilterType::Lanczos3)
        .into_rgba8()
        .into_raw();
    Ok(Icon { pixels, side: SIDE })
}

/// The icon chosen, while one is; waits for it while it's being read.
pub fn custom_icon() -> Option<&'static Icon> {
    {
        // Held meanwhile, so whoever else asks waits too.
        let mut reading = READING.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(reading) = reading.take() {
            reading.join().ok();
        }
    }
    ICON.get().and_then(Option::as_ref)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_picture_becomes_a_square_icon() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("wide.png");
        image::RgbaImage::from_pixel(40, 20, image::Rgba([255, 0, 0, 255]))
            .save(&path)
            .unwrap();
        let icon = super::read(&path).unwrap();
        assert_eq!(icon.side, super::SIDE);
        assert_eq!(icon.pixels.len(), (super::SIDE * super::SIDE * 4) as usize);
        assert_eq!(&icon.pixels[..4], &[255, 0, 0, 255]);
        assert!(super::read(&folder.path().join("none.png")).is_err());
    }

    /// A phone's photo, lying on its side with a word that says so.
    #[test]
    fn a_turned_photo_becomes_an_upright_icon() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("photo.jpg");
        let photo = image::RgbImage::from_fn(64, 64, |x, _| {
            image::Rgb(if x < 32 { [255, 0, 0] } else { [0, 0, 255] })
        });
        let mut jpeg = Vec::new();
        photo
            .write_to(
                &mut std::io::Cursor::new(&mut jpeg),
                image::ImageFormat::Jpeg,
            )
            .unwrap();
        // Orientation 6, a quarter turn clockwise: its left goes up.
        let mut exif = b"\xff\xe1\0\x22Exif\0\0II*\0\x08\0\0\0\x01\0".to_vec();
        exif.extend(b"\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0");
        jpeg.splice(2..2, exif);
        std::fs::write(&path, jpeg).unwrap();
        let icon = super::read(&path).unwrap();
        let side = super::SIDE as usize;
        let last = (side - 1) * 4;
        let (right, foot) = (&icon.pixels[last..], &icon.pixels[(side - 1) * side * 4..]);
        assert!(right[0] > 200 && right[2] < 60, "{:?}", &right[..4]);
        assert!(foot[2] > 200 && foot[0] < 60, "{:?}", &foot[..4]);
    }
}
