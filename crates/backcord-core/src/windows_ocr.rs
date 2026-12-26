//! Windows' own reader of a picture's text (Windows.Media.Ocr), asked
//! directly. The picture is a file on this PC; nothing leaves it.

use std::path::Path;

use windows::{
    Globalization::Language,
    Graphics::Imaging::BitmapDecoder,
    Media::Ocr::OcrEngine,
    Storage::{FileAccessMode, StorageFile, Streams::IRandomAccessStream},
    core::{HSTRING, Result},
};

/// The lines of text in the picture at `image`, a whole path, read in
/// `language` (a tag such as `en-US`), or in the person's own where that's
/// empty or Windows can't read it. It waits for the reader.
pub fn read(image: &Path, language: &str) -> Result<String> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(image))?.join()?;
    let stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
    let text = recognize(&stream, language);
    // The file can be deleted once it's closed.
    let _ = stream.Close();
    text
}

fn recognize(stream: &IRandomAccessStream, language: &str) -> Result<String> {
    let bitmap = BitmapDecoder::CreateAsync(stream)?
        .join()?
        .GetSoftwareBitmapAsync()?
        .join()?;
    let own = OcrEngine::TryCreateFromUserProfileLanguages;
    let engine = if language.is_empty() {
        own()?
    } else {
        let language = Language::CreateLanguage(&HSTRING::from(language))?;
        OcrEngine::TryCreateFromLanguage(&language).or_else(|_| own())?
    };
    let mut text = String::new();
    for line in engine.RecognizeAsync(&bitmap)?.join()?.Lines()? {
        text.push_str(&line.Text()?.to_string_lossy());
        text.push('\n');
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Letters drawn as blocks, 5 by 7, ten times as large.
    fn picture_of_hello() -> image::RgbImage {
        const LETTERS: [[u8; 7]; 4] = [
            [17, 17, 17, 31, 17, 17, 17],
            [31, 16, 16, 30, 16, 16, 31],
            [16, 16, 16, 16, 16, 16, 31],
            [14, 17, 17, 17, 17, 17, 14],
        ];
        let mut picture = image::RgbImage::from_pixel(480, 200, image::Rgb([255; 3]));
        for (place, letter) in [0, 1, 2, 2, 3].into_iter().enumerate() {
            for (x, y) in (0..50).flat_map(|x| (0..70).map(move |y| (x, y))) {
                if LETTERS[letter][y / 10] >> (4 - x / 10) & 1 == 1 {
                    let at = 80 + place * 65 + x;
                    picture.put_pixel(at as u32, 60 + y as u32, image::Rgb([0; 3]));
                }
            }
        }
        picture
    }

    #[test]
    #[ignore = "needs a Windows with a language its reader knows"]
    fn reads_the_text_of_a_picture_and_leaves_the_file_free() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("hello.png");
        picture_of_hello().save(&path).expect("saved");
        // One it can't read falls back to the person's own.
        for language in ["", "en-US", "tlh"] {
            let text = read(&path, language).expect("it reads");
            assert_eq!(text.trim(), "HELLO", "{language:?}");
        }
        assert!(read(&path, "not a language").is_err());
        std::fs::remove_file(&path).expect("nothing holds it");
        assert!(read(&path, "").is_err(), "no picture there");
        std::fs::write(&path, "text").expect("written");
        assert!(read(&path, "").is_err(), "not a picture");
    }
}
