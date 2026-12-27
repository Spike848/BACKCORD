//! What is being sent: staged files, options, delivery and why a file is
//! refused.

use super::*;

/// The most files one message carries, as Discord allows.
pub const MAX_FILES: usize = 10;

/// Which of the files ever staged one is, wherever it goes among them: the
/// same file staged twice has two. It says nothing of the file, so two
/// staged alike are equal all the same.
#[derive(Clone, Copy, Debug)]
pub struct StagedNumber(u64);

impl StagedNumber {
    fn next() -> Self {
        static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self(LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

impl PartialEq for StagedNumber {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for StagedNumber {}

impl std::hash::Hash for StagedNumber {
    fn hash<H: std::hash::Hasher>(&self, _: &mut H) {}
}

/// A file waiting in the composer to go with the next message.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Staged {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    /// A picture the composer can preview.
    pub image: bool,
    /// Covered until clicked, where the room's network has spoilers.
    pub spoiler: bool,
    /// Its description (alt text), as Modify Attachment writes it; empty
    /// for none.
    pub description: String,
    /// Encrypted Archives' ZIP of it being made, by its number: until then
    /// it's the file in the clear, and doesn't go.
    pub packing: Option<u64>,
    pub number: StagedNumber,
}

impl Staged {
    /// The name it was given, when it isn't its file's own.
    pub fn renamed(&self) -> Option<&str> {
        let own = self.path.file_name().and_then(|name| name.to_str());
        (own != Some(self.name.as_str())).then_some(self.name.as_str())
    }

    /// The file at `path`, if it's one a message here may carry: at most
    /// `limit` bytes.
    pub fn read(path: PathBuf, limit: u64) -> Result<Self, String> {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let metadata = std::fs::metadata(&path)
            .ok()
            .filter(std::fs::Metadata::is_file)
            .ok_or_else(|| format!("BACKCORD could not read {name}."))?;
        if metadata.len() > limit {
            return Err(format!(
                "{name} is {}; files here can be up to {}.",
                file_size(metadata.len()),
                file_size(limit)
            ));
        }
        let image = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                ["png", "jpg", "jpeg", "gif", "webp"].contains(&extension.to_lowercase().as_str())
            });
        Ok(Self {
            path,
            name,
            size: metadata.len(),
            image,
            spoiler: false,
            description: String::new(),
            packing: None,
            number: StagedNumber::next(),
        })
    }
}

/// Why files dropped on the window can't go with the next message, in the
/// words of Discord's client, which refuses such a drop whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Something other than files, such as a folder.
    Invalid,
    /// With the files already waiting, more than [`MAX_FILES`].
    TooMany,
    /// One is larger than the conversation's limit, in bytes.
    TooLarge(u64),
}

impl Refusal {
    /// Why files dropped with `staged` waiting and a limit of `limit` bytes
    /// each can't go, if they can't.
    pub fn of(paths: &[PathBuf], staged: usize, limit: u64) -> Option<Self> {
        if paths.is_empty() || !paths.iter().all(|path| path.is_file()) {
            return Some(Self::Invalid);
        }
        if staged + paths.len() > MAX_FILES {
            return Some(Self::TooMany);
        }
        paths
            .iter()
            .any(|path| std::fs::metadata(path).is_ok_and(|metadata| metadata.len() > limit))
            .then_some(Self::TooLarge(limit))
    }

    pub fn title(&self) -> &'static str {
        match self {
            Self::Invalid => "Invalid file type",
            Self::TooMany => "Too many uploads!",
            Self::TooLarge(_) => "Your files are too powerful",
        }
    }

    pub fn help(&self) -> String {
        match self {
            Self::Invalid => "That file type is not supported.".into(),
            Self::TooMany => format!("You can only upload {MAX_FILES} files at a time!"),
            // As Discord's client writes sizes here, to two places.
            Self::TooLarge(limit) => format!(
                "Max file size is {:.2} MB please.",
                *limit as f64 / 1_048_576.
            ),
        }
    }
}

/// A file going with a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutgoingFile {
    pub path: PathBuf,
    /// Marked as a spoiler, which only Discord keeps.
    pub spoiler: bool,
    /// The name it goes under, when it was renamed; else its file's.
    pub name: Option<String>,
    /// Its description (alt text), which only Discord keeps.
    pub description: Option<String>,
    /// A voice message's recording, which the message is alone.
    pub voice: Option<VoiceClip>,
}

/// The item a recording not yet sent plays as, by its file.
pub fn recorded_item(path: &std::path::Path) -> String {
    format!("{RECORDED}{}", path.display())
}

/// What starts [`recorded_item`]'s items.
pub const RECORDED: &str = "recorded:";

/// A voice message's recording, as it goes: how long it plays and its
/// loudness, up to 256 points from 0 to 255.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceClip {
    pub duration_ms: u64,
    pub waveform: Vec<u8>,
}

impl From<PathBuf> for OutgoingFile {
    fn from(path: PathBuf) -> Self {
        Self {
            path,
            spoiler: false,
            name: None,
            description: None,
            voice: None,
        }
    }
}

/// A file size as people read it: bytes, KB, then MB.
pub fn file_size(bytes: u64) -> String {
    match bytes {
        0..1_024 => format!("{bytes} B"),
        1_024..1_048_576 => format!("{:.0} KB", bytes as f64 / 1_024.),
        _ => {
            let megabytes = bytes as f64 / 1_048_576.;
            if megabytes.fract() == 0.0 {
                format!("{megabytes:.0} MB")
            } else {
                format!("{megabytes:.1} MB")
            }
        }
    }
}

/// Why a message that was on its way as BACKCORD closed shows as failed:
/// nobody knows whether Discord took it.
pub const UNANSWERED: &str = "BACKCORD closed before Discord answered. It may have been sent.";

/// The same where BACKCORD went on and only its chat stopped and started
/// again.
pub const STOPPED_UNANSWERED: &str =
    "The connection stopped before Discord answered. It may have been sent.";

/// Whether a message that failed for `why` may have been sent all the same.
pub fn may_have_gone(why: &str) -> bool {
    why == UNANSWERED || why == STOPPED_UNANSWERED
}

/// Where a message is in the SDK's persistent send queue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Delivery {
    #[default]
    Sent,
    Sending,
    /// A connection problem paused the queue; BACKCORD sends it when the connection returns.
    Waiting,
    /// The server refused it; it stays until the user retries or cancels it.
    Failed,
    /// Discord asked to wait (a 429); Send Queue sends it again by itself
    /// then, unless it's cancelled.
    Queued(std::time::SystemTime),
    /// One written before it in its channel is still on its way, with its
    /// files or held back: it goes after it.
    Behind,
}

/// A message this account wrote that Discord doesn't have yet, whether or
/// not its channel shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnsentMessage {
    pub room: String,
    pub item: String,
    /// What it says as a line of text, or its first file's name; empty when
    /// it's encrypted.
    pub body: String,
    pub delivery: Delivery,
    /// It's still there after BACKCORD closes: the next start shows it as
    /// not sent.
    pub kept: bool,
    /// Its text can go back in the composer.
    pub editable: bool,
    /// The number its sender gave it ([`SendOptions::report`]).
    pub report: Option<u64>,
}

/// Where a message's files are while they go, as Discord's client shows
/// it under the message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadStage {
    /// Discord is asked where they go: how many it answered for, of all.
    Processing { prepared: u32, total: u32 },
    /// Their bytes are going: how many hundredths went.
    Uploading { percent: u8 },
}

/// How a message goes, besides what it says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SendOptions {
    /// A reply that doesn't notify the person it replies to.
    pub quiet_reply: bool,
    /// A message that notifies nobody, as Discord's `@silent` sends it.
    pub silent: bool,
    /// Read aloud to those viewing the channel, as Discord's `/tts` sends
    /// it.
    pub tts: bool,
    /// Held back until then, with Send Queue: written during a slowmode,
    /// it goes when the slowmode ends.
    pub not_before: Option<std::time::SystemTime>,
    /// Discord's alone: how it ended is told, under this number, as
    /// [`Event::SendEnded`]. [`Event::SendResult`] comes before Discord
    /// answers.
    pub report: Option<u64>,
    /// Discord's alone: this account's message it takes the place of, by
    /// its id, deleted once Discord took this one.
    pub replaces: Option<u64>,
    /// A GIF picked: its public link goes as it is where Encrypted Messages
    /// encrypts what's written, or it would show as no GIF.
    pub gif: bool,
}
