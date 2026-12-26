//! Files, videos and voice messages on a message, and the previews of
//! text, PDF and zip files.

use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    pub size: Option<u64>,
    pub image: bool,
    /// The full image's width and height, when the sender said.
    pub dimensions: Option<(u32, u32)>,
    pub preview: Option<Arc<Picture>>,
    /// The preview could not be downloaded or decoded; the file can still be saved.
    pub preview_failed: bool,
    /// A tiny blurred copy of the picture ([`crate::thumbhash`]), to show
    /// while the preview comes, and a still's copy is made; none when none
    /// was sent, or it isn't in view.
    pub placeholder: Option<Arc<Picture>>,
    /// The size its preview shows at, when the sender's sizes say: the
    /// preview itself may have more pixels.
    pub shown_size: Option<(u32, u32)>,
    pub placement: Placement,
    /// Marked as a spoiler: its picture is covered until clicked.
    pub spoiler: bool,
    /// What Discord marked it as showing, which the account's content
    /// filters cover; see `AppState::redaction`.
    pub sensitive: Sensitive,
    /// A video that plays in place of its picture, which is its poster:
    /// [`Command::PlayVideo`].
    pub video: bool,
    /// A GIF that can be a favourite: a linked one, or an attached `.gif`.
    pub gif: Option<Gif>,
    /// Its address on the web, which Copy Link and Open Link give, and from
    /// which [`Command::CopyAttachment`] copies its picture. Only Discord's
    /// attachments have one.
    pub url: Option<Arc<str>>,
    /// Its alt text, which a screen reader reads in place of the picture.
    pub description: Option<String>,
}

impl Attachment {
    /// Favorite Media: a picture or video as a favourite GIF, which Discord
    /// keeps whatever it shows; its own GIF when it has one.
    pub fn as_gif(&self) -> Option<Gif> {
        if let Some(gif) = &self.gif {
            return Some(gif.clone());
        }
        if !(self.image || self.video) {
            return None;
        }
        let url = self.url.as_deref()?.to_owned();
        let (width, height) = self.dimensions.unwrap_or((0, 0));
        Some(Gif {
            src: url.clone(),
            gif_src: url.clone(),
            url,
            width,
            height,
            ..Gif::default()
        })
    }
}

/// What [`Command::Video`] tells the video playing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VideoCommand {
    /// Play, from the start once it ended.
    Play,
    Pause,
    /// Move to this many milliseconds in.
    Seek(u64),
    /// Draw it to fit this many pixels, as when the window grows.
    Size {
        width: u32,
        height: u32,
    },
    Mute(bool),
    /// Play it this loud, from 0 to 1 as the slider stands, unmuted; 0
    /// mutes it, keeping the level it had.
    Volume(f32),
    /// Play it this many times as fast.
    Speed(f32),
    Stop,
}

/// The video playing in the conversation view.
#[derive(Clone, Debug)]
pub struct Video {
    pub room: String,
    pub item: String,
    /// Its attachment's index in the item's attachments.
    pub index: usize,
    /// Its pictures, while it plays.
    pub frames: Option<Arc<crate::frames::Frames>>,
    /// How long it plays, once the file says.
    pub duration_ms: Option<u64>,
    /// Its pictures' full width and height, once its file opens.
    pub size: Option<(u32, u32)>,
    /// Until its file opens.
    pub loading: bool,
    pub playing: bool,
    /// It played to its end.
    pub ended: bool,
    /// It has sound that plays.
    pub sound: bool,
    pub muted: bool,
    /// How loud it plays unmuted, from 0 to 1 as the slider stands.
    pub volume: f32,
    /// How many times as fast it plays.
    pub speed: f32,
    /// Why it stopped, for the person: a title, and on the line under it
    /// why, when that's known.
    pub error: Option<String>,
}

/// A voice message's recording as its sender's client described it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoiceMessage {
    /// How long it plays, in milliseconds.
    pub duration_ms: u64,
    /// How loud it is along its length, from 0 to 255.
    pub waveform: Arc<[u8]>,
}

/// The largest text file whose card previews it: up to this many bytes
/// are downloaded, and the preview keeps the first [`FILE_PREVIEW_KEPT`].
pub const FILE_PREVIEW_LIMIT: u64 = 512 * 1024;
pub const FILE_PREVIEW_KEPT: usize = FILE_PREVIEW_LIMIT as usize;

/// Split Large Files: `path` cut in parts of at most `part` bytes, named
/// as 7-Zip joins them (`name.001`, `name.002`…), written in a fresh
/// folder under `folder`; their paths. At most [`MAX_FILES`] parts.
pub fn split_file(
    path: &std::path::Path,
    part: u64,
    folder: &std::path::Path,
) -> Result<Vec<PathBuf>, String> {
    use std::io::{Read as _, Write as _};
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let failed = |_: std::io::Error| format!("BACKCORD couldn't split {name}.");
    let size = std::fs::metadata(path).map_err(failed)?.len();
    let part = part.max(1);
    let parts = size.div_ceil(part).max(1);
    if parts > MAX_FILES as u64 {
        return Err(format!(
            "{name} would need {parts} parts; a message carries up to {MAX_FILES} files."
        ));
    }
    let folder = folder.join(format!("{:x}", crate::clock::now_ms()));
    std::fs::create_dir_all(&folder).map_err(failed)?;
    let mut input = std::fs::File::open(path).map_err(failed)?;
    let outs: Vec<PathBuf> = (1..=parts)
        .map(|number| folder.join(format!("{name}.{number:03}")))
        .collect();
    let mut buffer = vec![0; 1024 * 1024];
    let written = outs.iter().try_for_each(|out| {
        let mut output = std::fs::File::create(out)?;
        let mut left = part;
        while left > 0 {
            let want = usize::try_from(left.min(buffer.len() as u64)).unwrap_or(buffer.len());
            let read = input.read(&mut buffer[..want])?;
            if read == 0 {
                break;
            }
            output.write_all(&buffer[..read])?;
            left -= read as u64;
        }
        Ok::<_, std::io::Error>(())
    });
    if let Err(error) = written {
        // The parts written would keep a full disk full.
        for out in &outs {
            let _ = std::fs::remove_file(out);
        }
        let _ = std::fs::remove_dir(&folder);
        backcord_discord::kept_file::note(&folder, &error);
        return Err(failed(error));
    }
    Ok(outs)
}

/// The largest ZIP whose card lists what's in it, with ZIP Preview on.
pub const ZIP_PREVIEW_LIMIT: u64 = 64 * 1024 * 1024;

/// How large a file's card downloads it, at most, to preview it: a text
/// file, or a ZIP with ZIP Preview on; none for others.
pub fn preview_limit(name: &str) -> Option<u64> {
    if is_text_file(name) {
        Some(FILE_PREVIEW_LIMIT)
    } else if is_zip_file(name) && crate::extras::zip_preview() {
        Some(ZIP_PREVIEW_LIMIT)
    } else if is_pdf_file(name) && crate::extras::pdf_preview() {
        Some(PDF_PREVIEW_LIMIT)
    } else if crate::office::is_office_file(name) && crate::extras::office_preview() {
        Some(crate::office::OFFICE_PREVIEW_LIMIT)
    } else if crate::image_extras::is_odd_image(name) {
        Some(crate::image_extras::ODD_IMAGE_LIMIT)
    } else {
        None
    }
}

/// The largest PDF whose card shows its first pages, with PDF Preview on.
pub const PDF_PREVIEW_LIMIT: u64 = 32 * 1024 * 1024;
/// How many pages PDF Preview draws, and how wide.
pub const PDF_PREVIEW_PAGES: usize = 3;
const PDF_PAGE_WIDTH: f32 = 640.0;

/// A PDF, by its name's extension.
pub fn is_pdf_file(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("pdf"))
}

/// A PDF's first pages drawn on white, [`PDF_PAGE_WIDTH`] across, and how
/// many pages it has; none when it doesn't read (or is encrypted).
pub fn pdf_pages(bytes: Vec<u8>) -> Option<(Vec<Picture>, usize)> {
    use hayro::hayro_syntax::Pdf;
    let pdf = Pdf::new(bytes).ok()?;
    let pages = pdf.pages();
    let cache = hayro::RenderCache::new();
    let interpreter = hayro::hayro_interpret::InterpreterSettings::default();
    let settings = hayro::RenderSettings::default();
    let mut drawn = Vec::new();
    for page in pages.iter().take(PDF_PREVIEW_PAGES) {
        let (width, height) = page.render_dimensions();
        if width <= 0.0 || height <= 0.0 {
            continue;
        }
        let scale = (PDF_PAGE_WIDTH / width).min(4000.0 / height).min(4.0);
        let pixmap = hayro::render(
            page,
            &cache,
            &interpreter,
            &settings,
            &hayro::PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: hayro::vello_cpu::color::palette::css::WHITE,
            },
        );
        let (w, h) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
        if w == 0 || h == 0 {
            // A page that doesn't draw ends the preview; the pages before
            // it still show.
            break;
        }
        // The pixmap keeps premultiplied colour; pictures hold straight alpha.
        let mut rgba = pixmap.data_as_u8_slice().to_vec();
        unpremultiply(&mut rgba);
        drawn.push(Picture {
            width: w,
            height: h,
            rgba: Pixels::new(w, h, rgba),
            animation: None,
        });
    }
    (!drawn.is_empty()).then(|| (drawn, pages.len()))
}

/// A ZIP archive, by its name's extension.
pub fn is_zip_file(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("zip"))
}

/// What a ZIP holds, as its preview lists it: a line of how many files and
/// how large, then each file's size and path, the first 500; whether it
/// was cut. Nothing is unpacked. None when it isn't a ZIP that reads.
pub fn zip_listing(bytes: &[u8]) -> Option<(String, bool)> {
    const MOST: usize = 500;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let mut lines = Vec::new();
    let (mut files, mut total, mut locked) = (0usize, 0u64, false);
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index_raw(index) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        files += 1;
        total = total.saturating_add(entry.size());
        locked |= entry.encrypted();
        if lines.len() < MOST {
            let mark = if entry.encrypted() { " 🔒" } else { "" };
            lines.push(format!(
                "{:>10}  {}{mark}",
                file_size(entry.size()),
                entry.name().unwrap_or_default()
            ));
        }
    }
    let mut text = format!(
        "{files} file · {}{}\n\n",
        file_size(total),
        if locked { " · 🔒" } else { "" }
    );
    text.push_str(&lines.join("\n"));
    Some((text, files > MOST))
}

/// A text or code file, by its name's extension, whose card can show its
/// first lines, as Discord's client previews them.
pub fn is_text_file(name: &str) -> bool {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    matches!(
        extension.as_deref(),
        Some(
            "txt"
                | "md"
                | "log"
                | "json"
                | "toml"
                | "yaml"
                | "yml"
                | "xml"
                | "csv"
                | "ini"
                | "cfg"
                | "conf"
                | "rs"
                | "py"
                | "js"
                | "mjs"
                | "ts"
                | "tsx"
                | "jsx"
                | "c"
                | "h"
                | "cpp"
                | "hpp"
                | "cc"
                | "cs"
                | "java"
                | "kt"
                | "go"
                | "rb"
                | "php"
                | "sh"
                | "bash"
                | "zsh"
                | "ps1"
                | "bat"
                | "lua"
                | "luau"
                | "sql"
                | "html"
                | "css"
                | "scss"
                | "diff"
                | "patch"
                | "swift"
                | "dart"
                | "zig"
                | "nix"
                | "gradle"
                | "vue"
                | "svelte"
                | "env"
                | "gitignore"
        )
    )
}

/// The start of a downloaded text file as its preview keeps it: at most
/// [`FILE_PREVIEW_KEPT`] bytes, cut at a character, and whether it was
/// cut. One that isn't text has none.
pub fn file_preview_text(bytes: &[u8]) -> Option<(String, bool)> {
    let cut = bytes.len() > FILE_PREVIEW_KEPT;
    let mut kept = &bytes[..bytes.len().min(FILE_PREVIEW_KEPT)];
    // A character cut in two at the end goes.
    let text = loop {
        match std::str::from_utf8(kept) {
            Ok(text) => break text,
            Err(error)
                if cut && kept.len() - error.valid_up_to() < 4 && error.error_len().is_none() =>
            {
                kept = &kept[..error.valid_up_to()];
            }
            Err(_) => return None,
        }
    };
    (!text.contains('\0')).then(|| (text.to_owned(), cut))
}

/// A file that plays as sound, by its name's extension: its card plays it
/// in place, as a voice message's does.
pub fn is_audio_file(name: &str) -> bool {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    matches!(
        extension.as_deref(),
        Some("mp3" | "ogg" | "oga" | "opus" | "wav" | "flac" | "m4a" | "aac")
    )
}

/// The voice message or sound file playing, or paused, in the conversation
/// view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoicePlayback {
    pub room: String,
    pub item: String,
    /// Which of the message's attachments: a voice message's recording is
    /// its first; a sound file sent can be any.
    pub index: usize,
    /// How long it plays, in milliseconds, once its file opened.
    pub duration_ms: Option<u64>,
    /// Until its file downloads.
    pub loading: bool,
    pub playing: bool,
    /// How far it has played, in milliseconds.
    pub position_ms: u64,
    /// Why it stopped, for the person.
    pub error: Option<String>,
}

/// How fast and loud voice messages play, as the person last chose while
/// BACKCORD runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceTuning {
    /// 1, 1.5 or 2 times as fast, at the same pitch.
    pub speed: f32,
    /// From 0 to 1 as the slider stands, kept while muted.
    pub volume: f32,
    pub muted: bool,
}

impl Default for VoiceTuning {
    fn default() -> Self {
        Self {
            speed: 1.0,
            volume: 1.0,
            muted: false,
        }
    }
}

/// Where an attachment's picture shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    /// With the message's files and images.
    #[default]
    Message,
    /// Large, in the message's embed at this index.
    Embed(usize),
    /// Small, beside the text of the embed at this index.
    Thumbnail(usize),
    /// On its own, without a frame: a Discord sticker.
    Sticker,
    /// In the Discord component row with this slot: [`CardRow::Media`], or
    /// beside a section's text, [`Beside::Thumbnail`].
    Component(usize),
}

#[cfg(test)]
mod split_tests {
    #[test]
    fn a_large_file_splits_in_parts_that_join_back() {
        let folder =
            std::env::temp_dir().join(format!("backcord-split-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("video.mp4");
        let data: Vec<u8> = (0..2500u32).map(|n| (n % 251) as u8).collect();
        std::fs::write(&path, &data).unwrap();
        let parts = super::split_file(&path, 1000, &folder).unwrap();
        let names: Vec<_> = parts
            .iter()
            .map(|part| part.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["video.mp4.001", "video.mp4.002", "video.mp4.003"]);
        let joined: Vec<u8> = parts
            .iter()
            .flat_map(|part| std::fs::read(part).unwrap())
            .collect();
        assert_eq!(joined, data);
        assert!(
            super::split_file(&path, 100, &folder).is_err(),
            "more than ten parts"
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_split_that_fails_leaves_no_parts() {
        let folder = tempfile::tempdir().unwrap();
        // A folder opens and has a size, or doesn't open: it never reads.
        let source = folder.path().join("video.mp4");
        std::fs::create_dir(&source).unwrap();
        let into = folder.path().join("parts");
        assert!(super::split_file(&source, 1000, &into).is_err());
        let left = std::fs::read_dir(&into).unwrap().flatten();
        let files = left.flat_map(|made| std::fs::read_dir(made.path()).unwrap());
        assert_eq!(files.count(), 0);
    }
}
