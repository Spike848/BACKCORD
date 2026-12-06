//! Custom App Icon, in Advanced: a picture of one's own in place of
//! BACKCORD's logo on the window, the taskbar and the tray, from the next
//! start. It's read once as BACKCORD starts (`load`), square, 256 pixels.

use std::{path::Path, sync::OnceLock};

/// The picture as straight RGBA, and its side.
pub struct Icon {
    pub pixels: Vec<u8>,
    pub side: u32,
}

static ICON: OnceLock<Option<Icon>> = OnceLock::new();

/// The side it's kept at.
const SIDE: u32 = 256;

/// Reads the icon chosen in `root`'s settings, if any, once.
pub(crate) fn load(root: &Path) {
    ICON.get_or_init(|| {
        let path = crate::layout::Layout::read(root).prefs.custom_icon?;
        match read(Path::new(&path)) {
            Ok(icon) => Some(icon),
            Err(why) => {
                tracing::warn!(why, "Custom App Icon's picture wasn't taken");
                None
            }
        }
    });
}

/// The picture at `path`, cut square about its centre and sized to [`SIDE`].
pub(crate) fn read(path: &Path) -> Result<Icon, String> {
    let picture =
        image::open(path).map_err(|_| "BACKCORD couldn't read that picture.".to_owned())?;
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

/// The icon chosen, while one is.
pub fn custom_icon() -> Option<&'static Icon> {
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
}
