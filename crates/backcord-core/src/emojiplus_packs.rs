//! Emoji Packs, in Plugins: the emoji sets the window can draw in place of
//! Twemoji, each downloaded once from where it is published and kept in
//! BACKCORD's folder. Plain GETs, with no account's token or cookie. The
//! window makes its emoji font of what comes (`backcord-iced`'s
//! `emojiplus_packs.rs`).

use std::path::{Path, PathBuf};

/// A set that is downloaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pack {
    /// Noto Color Emoji, Google's: a font of colour bitmaps (CBDT).
    Noto,
    /// OpenMoji: a font of coloured layers (COLR version 0).
    OpenMoji,
    /// Microsoft's Fluent Emoji in 3D: pictures, one a file, as the npm
    /// package `@lobehub/fluent-emoji-3d` carries them, named by their
    /// code points.
    Fluent3d,
}

impl Pack {
    /// Where it is published.
    pub fn url(self) -> &'static str {
        match self {
            Pack::Noto => {
                "https://github.com/googlefonts/noto-emoji/raw/v2.047/fonts/NotoColorEmoji.ttf"
            }
            Pack::OpenMoji => {
                "https://github.com/hfg-gmuend/openmoji/raw/master/font/OpenMoji-color-glyf_colr_0/OpenMoji-color-glyf_colr_0.ttf"
            }
            Pack::Fluent3d => {
                "https://registry.npmjs.org/@lobehub/fluent-emoji-3d/-/fluent-emoji-3d-1.1.0.tgz"
            }
        }
    }

    /// The file it is kept in.
    pub fn file(self) -> &'static str {
        match self {
            Pack::Noto => "NotoColorEmoji.ttf",
            Pack::OpenMoji => "OpenMoji-color-glyf_colr_0.ttf",
            Pack::Fluent3d => "fluent-emoji-3d.tgz",
        }
    }

    /// Whether it is a package of pictures rather than a font.
    pub fn pictures(self) -> bool {
        self == Pack::Fluent3d
    }
}

/// The most a pack may weigh: the largest is some 16 MB.
const MOST: usize = 64 * 1024 * 1024;

/// The folder the packs are kept in, under BACKCORD's.
pub fn folder(root: &Path) -> PathBuf {
    root.join("emojiplus-packs")
}

/// `pack`'s file in `folder`, downloaded there the first time.
pub async fn download(pack: Pack, folder: PathBuf) -> Result<PathBuf, String> {
    let file = folder.join(pack.file());
    if std::fs::metadata(&file).is_ok_and(|kept| kept.len() > 1024) {
        return Ok(file);
    }
    let bytes = crate::look_tools::fetch(pack.url(), MOST).await?;
    if bytes.len() < 1024 || bytes.len() >= MOST {
        return Err("The emoji pack couldn't be downloaded.".to_owned());
    }
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    // Whole or not at all: a download cut short isn't taken for the pack.
    let to = file.clone();
    tokio::task::spawn_blocking(move || backcord_discord::kept_file::replace(&to, bytes))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    Ok(file)
}

/// The files of a gzipped tar archive whose names end in `ending`: each
/// one's name without its folders, and its bytes.
pub fn archive_files(archive: &[u8], ending: &str) -> Vec<(String, Vec<u8>)> {
    use std::io::Read;
    let mut tar = Vec::new();
    if flate2::read::GzDecoder::new(archive)
        .take(256 * 1024 * 1024)
        .read_to_end(&mut tar)
        .is_err()
    {
        return Vec::new();
    }
    let mut files = Vec::new();
    let mut at = 0;
    while at + 512 <= tar.len() {
        let header = &tar[at..at + 512];
        if header.iter().all(|byte| *byte == 0) {
            break;
        }
        let text = |field: &[u8]| {
            let end = field
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(field.len());
            String::from_utf8_lossy(&field[..end]).trim().to_owned()
        };
        let Ok(size) = usize::from_str_radix(&text(&header[124..136]), 8) else {
            break;
        };
        let body = at + 512;
        let Some(data) = tar.get(body..body + size) else {
            break;
        };
        let name = text(&header[..100]);
        // A plain file: the others are folders, links and extended headers.
        if matches!(header[156], 0 | b'0') && name.ends_with(ending) {
            let name = name.rsplit('/').next().unwrap_or_default().to_owned();
            files.push((name, data.to_vec()));
        }
        at = body + size.div_ceil(512) * 512;
    }
    files
}

/// The emoji a picture named by its code points draws, such as
/// `1f468-200d-1f469.webp`.
pub fn emoji_named(file: &str) -> Option<String> {
    let name = file.split('.').next()?;
    name.split('-')
        .map(|point| u32::from_str_radix(point, 16).ok().and_then(char::from_u32))
        .collect()
}

/// A pack of pictures read from its archive: each emoji with its picture,
/// straight RGBA fitted in `side` pixels square. The pictures share the
/// machine's threads: there are thousands.
pub fn pictures(archive: &[u8], side: u32) -> Vec<(String, Vec<u8>)> {
    let files: Vec<(String, Vec<u8>)> = archive_files(archive, ".webp")
        .into_iter()
        .filter_map(|(name, bytes)| Some((emoji_named(&name)?, bytes)))
        .collect();
    if files.is_empty() {
        return Vec::new();
    }
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let share = files.len().div_ceil(threads);
    let mut made: Vec<Vec<(String, Vec<u8>)>> = vec![Vec::new(); files.len().div_ceil(share)];
    std::thread::scope(|scope| {
        for (made, files) in made.iter_mut().zip(files.chunks(share)) {
            scope.spawn(move || {
                *made = files
                    .iter()
                    .filter_map(|(emoji, bytes)| Some((emoji.clone(), fitted(bytes, side)?)))
                    .collect();
            });
        }
    });
    made.into_iter().flatten().collect()
}

/// A picture decoded and fitted in `side` pixels square, centred, as
/// straight RGBA. It is shrunk premultiplied, so its clear pixels' colour
/// doesn't rim it.
pub fn fitted(bytes: &[u8], side: u32) -> Option<Vec<u8>> {
    let mut picture = image::load_from_memory(bytes).ok()?.into_rgba8();
    if picture.width() == 0 || picture.height() == 0 {
        return None;
    }
    for pixel in picture.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        for channel in 0..3 {
            pixel[channel] = ((u16::from(pixel[channel]) * alpha + 127) / 255) as u8;
        }
    }
    let small = if picture.width() > side || picture.height() > side {
        image::DynamicImage::ImageRgba8(picture)
            .thumbnail(side, side)
            .into_rgba8()
    } else {
        picture
    };
    let mut out = image::RgbaImage::new(side, side);
    image::imageops::overlay(
        &mut out,
        &small,
        i64::from((side - small.width()) / 2),
        i64::from((side - small.height()) / 2),
    );
    for pixel in out.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        if alpha == 0 {
            pixel.0 = [0; 4];
            continue;
        }
        for channel in 0..3 {
            pixel[channel] = ((u16::from(pixel[channel]) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
    Some(out.into_raw())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tar_file(name: &str, data: &[u8]) -> Vec<u8> {
        let mut header = vec![0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        let size = format!("{:011o}", data.len());
        header[124..135].copy_from_slice(size.as_bytes());
        header[156] = b'0';
        let mut out = header;
        out.extend_from_slice(data);
        out.resize(out.len().div_ceil(512) * 512, 0);
        out
    }

    fn png(side: u32, colour: [u8; 4]) -> Vec<u8> {
        let picture = image::RgbaImage::from_pixel(side, side, image::Rgba(colour));
        let mut out = std::io::Cursor::new(Vec::new());
        picture
            .write_to(&mut out, image::ImageFormat::Png)
            .expect("a PNG");
        out.into_inner()
    }

    #[test]
    fn an_archives_pictures_are_read_by_their_code_points() {
        use std::io::Write;
        let mut tar = tar_file("package/package.json", b"{}");
        tar.extend(tar_file(
            "package/assets/1f600.webp",
            &png(8, [255, 0, 0, 255]),
        ));
        tar.extend(tar_file(
            "package/assets/1f468-200d-1f469.webp",
            &png(200, [0, 0, 255, 128]),
        ));
        tar.extend(tar_file("package/assets/nothex.webp", &png(8, [0; 4])));
        tar.extend(vec![0; 1024]);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&tar).expect("gzip");
        let archive = gz.finish().expect("gzip");

        let names: Vec<String> = archive_files(&archive, ".webp")
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            names,
            ["1f600.webp", "1f468-200d-1f469.webp", "nothex.webp"]
        );

        let mut made = pictures(&archive, 72);
        made.sort();
        assert_eq!(made.len(), 2);
        assert_eq!(made[0].0, "\u{1f468}\u{200d}\u{1f469}");
        assert_eq!(made[1].0, "\u{1f600}");
        // The large one shrunk to fill the square, its colour kept; the
        // small one centred in it at its size.
        assert_eq!(made[0].1.len(), 72 * 72 * 4);
        assert_eq!(&made[0].1[..4], &[0, 0, 255, 128]);
        let small = &made[1].1;
        assert_eq!(&small[..4], &[0; 4]);
        let middle = (36 * 72 + 36) * 4;
        assert_eq!(&small[middle..middle + 4], &[255, 0, 0, 255]);
        assert!(pictures(b"not an archive", 72).is_empty());
    }

    #[test]
    fn a_pictures_name_gives_its_emoji() {
        assert_eq!(
            emoji_named("0023-fe0f-20e3.webp").as_deref(),
            Some("#\u{fe0f}\u{20e3}")
        );
        assert_eq!(emoji_named("README.md"), None);
    }
}
