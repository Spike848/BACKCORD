//! Settings' Security features the core does itself, each switched by the
//! window as its preferences say: atomics, read where they act, each off
//! until the window turns it on.

use crate::shared::Shared;
use std::borrow::Cow;

/// Invisible Characters: zero-width and direction characters, which can
/// mark a text to tell who copied it, go from what this account sends.
static STRIP_INVISIBLE: Shared<bool> = Shared::<bool>::new(false);

/// Suspicious Files: an attachment whose name says it runs, hides what it
/// is behind a second extension or hidden characters, says so on its card.
static FILE_WARNINGS: Shared<bool> = Shared::<bool>::new(false);

#[cfg(test)]
thread_local! {
    /// A test's own Invisible Characters: off unless the test turns it on.
    static TEST_STRIP_INVISIBLE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A test's own Encrypted Messages: off unless the test turns it on.
    static TEST_ENCRYPTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A test's own Private Bookmarks: off unless the test turns it on.
    static TEST_PRIVATE_BOOKMARKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A test's own OpSec Autocorrect: off unless the test turns it on.
    static TEST_OPSEC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static TEST_CLEAN_DELETE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Link Scams: messages with links to domains listed as scams say so.
static SCAM_LINKS: Shared<bool> = Shared::<bool>::new(false);

/// Turns Link Scams on or off; on, its list starts loading, once.
pub fn set_scam_links(on: bool) {
    SCAM_LINKS.store(on);
    #[cfg(feature = "discord")]
    if on {
        backcord_discord::scam_links::start();
    }
}

pub fn scam_links() -> bool {
    SCAM_LINKS.load()
}

/// What messages rendered with Link Scams show: nothing while it's off,
/// else the list taken in, so a new one renders them again.
#[cfg(feature = "discord")]
pub fn scam_version() -> u32 {
    if scam_links() {
        backcord_discord::scam_links::version().wrapping_add(1)
    } else {
        0
    }
}

/// Encrypted Messages: chats with a password read their encrypted
/// messages, and send theirs encrypted where asked.
static ENCRYPTED: Shared<bool> = Shared::<bool>::new(false);

pub fn set_encrypted_messages(on: bool) {
    ENCRYPTED.store(on);
}

pub fn encrypted_messages() -> bool {
    #[cfg(test)]
    return TEST_ENCRYPTED.with(std::cell::Cell::get);
    #[cfg(not(test))]
    ENCRYPTED.load()
}

/// Turns this test's Encrypted Messages on or off.
#[cfg(test)]
pub fn test_encrypted_messages(on: bool) {
    TEST_ENCRYPTED.with(|encrypted| encrypted.set(on));
}

/// A chat's password and whether what's sent there goes encrypted, by its
/// room id; none for a room without one or that isn't Discord's.
pub fn secret_chat(room: &str) -> Option<(String, bool)> {
    #[cfg(feature = "discord")]
    {
        let (_, channel) = crate::discord::parse_room(room)?;
        backcord_discord::secret::chat(channel).map(|chat| (chat.password, chat.send))
    }
    #[cfg(not(feature = "discord"))]
    {
        let _ = room;
        None
    }
}

/// What messages rendered with Encrypted Messages show: nothing while it's
/// off, else the passwords as last changed, so a change renders them again.
#[cfg(feature = "discord")]
pub fn secret_version() -> u32 {
    if encrypted_messages() {
        backcord_discord::secret::version().wrapping_add(1)
    } else {
        0
    }
}

/// How what's sent in a room is encrypted, while Encrypted Messages is on
/// and the room's chat sends encrypted.
#[cfg(feature = "discord")]
pub struct Sealing {
    channel: String,
    key: std::sync::Arc<backcord_discord::secret::Key>,
}

#[cfg(feature = "discord")]
impl Sealing {
    pub fn of(room: &str) -> Option<Self> {
        if !encrypted_messages() {
            return None;
        }
        let (_, channel) = crate::discord::parse_room(room)?;
        if !backcord_discord::secret::chat(channel)?.send {
            return None;
        }
        Some(Self {
            channel: channel.to_owned(),
            key: backcord_discord::secret::key(channel)?,
        })
    }

    pub fn seal(&self, text: &str) -> String {
        backcord_discord::secret::seal(&self.key, &self.channel, text)
    }

    /// The longest text that fits in `limit` characters once encrypted.
    pub fn limit(text: &str, limit: usize) -> usize {
        let widest = text.chars().map(char::len_utf8).max().unwrap_or(1);
        backcord_discord::secret::plain_limit(limit, widest)
    }
}

/// Why `body` doesn't go to a room as it is: it's in the clear, and the
/// chats' passwords couldn't be read, so the room may be one that sends
/// encrypted.
#[cfg(feature = "discord")]
pub fn unsealed_refusal(room: &str, body: &str) -> Option<&'static str> {
    let (_, channel) = crate::discord::parse_room(room)?;
    unread_refusal(channel, body)
}

/// [`unsealed_refusal`], by the channel's id.
#[cfg(feature = "discord")]
fn unread_refusal(channel: &str, body: &str) -> Option<&'static str> {
    if !encrypted_messages() || body.trim().is_empty() || backcord_discord::secret::is_sealed(body)
    {
        return None;
    }
    #[cfg(test)]
    if TEST_UNREAD.with(std::cell::Cell::get) {
        return Some(PASSWORDS_UNREAD);
    }
    backcord_discord::secret::unread(channel).then_some(PASSWORDS_UNREAD)
}

#[cfg(all(test, feature = "discord"))]
thread_local! {
    /// The encrypted chats' passwords can't be read, for this test alone.
    static TEST_UNREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Has this test's encrypted chats' passwords unreadable, or not.
#[cfg(all(test, feature = "discord"))]
pub fn test_passwords_unread(on: bool) {
    TEST_UNREAD.with(|unread| unread.set(on));
}

/// Why nothing goes in the clear while the encrypted chats aren't known.
#[cfg(feature = "discord")]
pub const PASSWORDS_UNREAD: &str = "Not sent: your encrypted chats' passwords can't be read now, and this chat may be one of them. Try again in a minute, or turn off Encrypted Messages in Settings.";

/// Why `body` no longer goes to a channel as it is: it's in the clear, and
/// the channel's chat sends encrypted by now. It was written before its
/// password was, here or in another window, and waited since.
#[cfg(feature = "discord")]
pub fn written_clear(channel: &str, body: &str) -> Option<&'static str> {
    (encrypted_messages()
        && !body.trim().is_empty()
        && !backcord_discord::secret::is_sealed(body)
        && backcord_discord::secret::chat(channel).is_some_and(|chat| chat.send))
    .then_some(WRITTEN_CLEAR)
}

/// Why a message written before its chat's password doesn't go.
#[cfg(feature = "discord")]
pub const WRITTEN_CLEAR: &str = "Not sent: this chat's messages go encrypted now, and this one was written before that. Send it again to encrypt it.";

/// Why a message written before its chat's password doesn't go even when
/// it's sent again: encryption makes it longer.
#[cfg(feature = "discord")]
pub const SEALED_TOO_LONG: &str =
    "Encrypted, this message is too long for Discord. Send it again in shorter parts.";

/// What `sending` a `body` to a channel gives, unless the channel's chat
/// sends encrypted and `body` is in the clear ([`written_clear`]): then it
/// doesn't start, or stops where it is, as while its files upload. Nor does
/// it start while the passwords can't be read: one the last start left
/// waiting comes here with nothing else having asked.
#[cfg(feature = "discord")]
pub async fn unless_sealed<T>(
    channel: &str,
    body: &str,
    sending: impl Future<Output = T>,
) -> Result<T, &'static str> {
    const EVERY: std::time::Duration = std::time::Duration::from_millis(250);
    if let Some(why) = unread_refusal(channel, body) {
        return Err(why);
    }
    let refused = async {
        loop {
            if let Some(why) = written_clear(channel, body) {
                return why;
            }
            tokio::time::sleep(EVERY).await;
        }
    };
    tokio::select! {
        biased;
        why = refused => Err(why),
        sent = sending => Ok(sent),
    }
}

/// Takes a room's password and sending, or that it has none now, as the
/// main window's changed: a chat window read them as it opened.
#[cfg(feature = "discord")]
pub fn told_secret_chat(room: &str, password: Option<String>, send: bool) {
    if let Some((_, channel)) = crate::discord::parse_room(room) {
        let chat = password.map(|password| backcord_discord::secret::Chat { password, send });
        backcord_discord::secret::told(channel, chat);
    }
}

/// How a program with no window knows the encrypted chats: [`WINDOW`] in
/// one that has it, which reads them itself.
#[cfg(feature = "discord")]
static WITHOUT_WINDOW: Shared<u8> = Shared::<u8>::new(WINDOW);
#[cfg(feature = "discord")]
const WINDOW: u8 = 0;
#[cfg(feature = "discord")]
const KNOWN: u8 = 1;
#[cfg(feature = "discord")]
const NOT_KNOWN: u8 = 2;

/// Encrypted Messages without the window (`backcord cli`, headless mode),
/// as `layout` has it: the linked login's chats are read from `root` once,
/// so [`clear_refusal`] knows them.
#[cfg(feature = "discord")]
pub fn know_secret_chats(root: &std::path::Path, layout: &serde_json::Value) {
    let on = layout["encrypted_messages"].as_bool().unwrap_or(false);
    set_encrypted_messages(on);
    if !on {
        return;
    }
    let read = backcord_discord::token::load()
        .and_then(|token| backcord_discord::cache::secret_chats_in(root, &token));
    WITHOUT_WINDOW.store(match read {
        Ok(chats) => {
            for (channel, chat) in chats {
                backcord_discord::secret::told(&channel, Some(chat));
            }
            KNOWN
        }
        Err(error) => {
            tracing::warn!(%error, "could not read the encrypted chats");
            NOT_KNOWN
        }
    });
}

/// Why text doesn't go to a channel from what can't encrypt it: IRC Bridge,
/// Folder Mirror, the headless panel, `backcord cli` and custom plug-ins.
/// Its chat sends encrypted, or it isn't known whether it does.
#[cfg(feature = "discord")]
pub fn clear_refusal(channel: &str) -> Option<&'static str> {
    if !encrypted_messages() {
        return None;
    }
    if let Some(chat) = backcord_discord::secret::chat(channel) {
        return chat.send.then_some(ONLY_IN_THE_WINDOW);
    }
    let unknown = match WITHOUT_WINDOW.load() {
        WINDOW => {
            backcord_discord::secret::unread(channel) || !backcord_discord::cache::login_known()
        }
        known => known == NOT_KNOWN,
    };
    unknown.then_some(PASSWORDS_UNREAD)
}

/// Why nothing goes in the clear to a chat that sends encrypted.
#[cfg(feature = "discord")]
pub const ONLY_IN_THE_WINDOW: &str = "Not sent: this chat's messages go encrypted, and only BACKCORD's window can encrypt them. Write it there.";

/// `message` as Encrypted Messages shows it: an encrypted one opened with
/// its channel's password, or emptied when it can't be, and which it was.
/// None for any other, and while it's off.
#[cfg(feature = "discord")]
pub fn opened_message(
    message: &backcord_discord::message::Message,
    channel: &str,
) -> (
    Option<backcord_discord::message::Message>,
    crate::chat::Sealed,
) {
    use crate::chat::Sealed;
    if !encrypted_messages() || !backcord_discord::secret::is_sealed(&message.content) {
        return (None, Sealed::No);
    }
    let opened = backcord_discord::secret::key(channel)
        .and_then(|key| backcord_discord::secret::open(&key, channel, &message.content));
    let sealed = if opened.is_some() {
        Sealed::Opened
    } else {
        Sealed::Locked
    };
    let shown = backcord_discord::message::Message {
        content: opened.unwrap_or_default(),
        ..message.clone()
    };
    (Some(shown), sealed)
}

/// OpSec Autocorrect: what's sent is written the same tidy way
/// (`crate::opsec`).
static OPSEC: Shared<bool> = Shared::<bool>::new(false);

pub fn set_opsec(on: bool) {
    OPSEC.store(on);
}

pub fn opsec() -> bool {
    #[cfg(test)]
    return TEST_OPSEC.with(std::cell::Cell::get);
    #[cfg(not(test))]
    OPSEC.load()
}

/// Turns this test's OpSec Autocorrect on or off.
#[cfg(test)]
pub fn test_opsec(on: bool) {
    TEST_OPSEC.with(|opsec| opsec.set(on));
}

/// Clean Delete: one's own messages are edited to a dot before they're
/// deleted, so what logs deleted messages, in other clients, keeps a dot.
static CLEAN_DELETE: Shared<bool> = Shared::<bool>::new(true);

pub fn set_clean_delete(on: bool) {
    CLEAN_DELETE.store(on);
}

pub fn clean_delete() -> bool {
    #[cfg(test)]
    return TEST_CLEAN_DELETE.with(std::cell::Cell::get);
    #[cfg(not(test))]
    CLEAN_DELETE.load()
}

/// Turns this test's Clean Delete on or off.
#[cfg(test)]
pub fn test_clean_delete(on: bool) {
    TEST_CLEAN_DELETE.with(|clean| clean.set(on));
}

/// Encrypted Archives: Modify Attachment offers to pack a waiting file in a
/// ZIP encrypted with AES-256.
static ENCRYPTED_ARCHIVES: Shared<bool> = Shared::<bool>::new(false);

pub fn set_encrypted_archives(on: bool) {
    ENCRYPTED_ARCHIVES.store(on);
}

pub fn encrypted_archives() -> bool {
    ENCRYPTED_ARCHIVES.load()
}

/// Files smaller than this are compressed in their archive; larger ones are
/// only encrypted, which is much faster.
const COMPRESS_UNDER: u64 = 32 * 1024 * 1024;

/// `path` packed as `name` in a ZIP encrypted with AES-256 under
/// `password`, written in `folder`: the archive's path.
pub fn encrypted_zip(
    path: &std::path::Path,
    name: &str,
    password: &str,
    folder: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    use std::io::Write as _;
    let why = format!("BACKCORD couldn't pack {name} in an encrypted ZIP.");
    let failed = |_: std::io::Error| why.clone();
    let zip_failed = |_: zip::result::ZipError| why.clone();
    std::fs::create_dir_all(folder).map_err(failed)?;
    let mut input = std::fs::File::open(path).map_err(failed)?;
    let size = input.metadata().map_err(failed)?.len();
    let stem = std::path::Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("files");
    // A fresh folder each time, so two archives of one name don't meet.
    let folder = folder.join(format!("{:x}", crate::clock::now_ms()));
    std::fs::create_dir_all(&folder).map_err(failed)?;
    let stem = crate::saved_files::safe_name(stem, "files");
    let archive = folder.join(format!("{stem}.zip"));
    let output = std::fs::File::create(&archive).map_err(failed)?;
    let mut zip = zip::ZipWriter::new(output);
    let method = if size < COMPRESS_UNDER {
        zip::CompressionMethod::Deflated
    } else {
        zip::CompressionMethod::Stored
    };
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(method)
        .with_aes_encryption(zip::AesMode::Aes256, password);
    zip.start_file(name, options).map_err(zip_failed)?;
    std::io::copy(&mut input, &mut zip).map_err(failed)?;
    zip.flush().map_err(failed)?;
    zip.finish().map_err(zip_failed)?;
    Ok(archive)
}

/// Private Bookmarks: Bookmark Message keeps the message on this computer,
/// encrypted, instead of on Discord.
static PRIVATE_BOOKMARKS: Shared<bool> = Shared::<bool>::new(false);

pub fn set_private_bookmarks(on: bool) {
    PRIVATE_BOOKMARKS.store(on);
}

pub fn private_bookmarks() -> bool {
    #[cfg(test)]
    return TEST_PRIVATE_BOOKMARKS.with(std::cell::Cell::get);
    #[cfg(not(test))]
    PRIVATE_BOOKMARKS.load()
}

/// Turns this test's Private Bookmarks on or off.
#[cfg(test)]
pub fn test_private_bookmarks(on: bool) {
    TEST_PRIVATE_BOOKMARKS.with(|private| private.set(on));
}

/// App Lock's password as kept, salted and hashed; none in a build
/// without Discord, which has no lock.
pub fn lock_hash(password: &str) -> Option<String> {
    #[cfg(feature = "discord")]
    return Some(backcord_discord::secret::lock_hash(password));
    #[cfg(not(feature = "discord"))]
    {
        let _ = password;
        None
    }
}

/// Whether `password` is App Lock's, kept as `kept`.
pub fn lock_matches(password: &str, kept: &str) -> bool {
    #[cfg(feature = "discord")]
    return backcord_discord::secret::lock_matches(password, kept);
    #[cfg(not(feature = "discord"))]
    {
        let _ = (password, kept);
        false
    }
}

pub fn set_file_warnings(on: bool) {
    FILE_WARNINGS.store(on);
}

pub fn file_warnings() -> bool {
    FILE_WARNINGS.load()
}

/// Why Suspicious Files warns of an attachment, by its name alone: its
/// contents are never looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileWarning {
    /// A program or script, which runs when opened.
    Runs,
    /// A program behind a harmless-looking extension, as `photo.jpg.exe`.
    Disguised,
    /// Hidden or direction characters in its name, which can show
    /// `invoice` + U+202E + `fdp.exe` as `invoiceexe.pdf`.
    HiddenCharacters,
    /// A slash or backslash in its name, which could save it into another
    /// folder than the one picked.
    PathSeparators,
    /// An Office document that can carry macros.
    Macros,
    /// Dots or spaces at the end of its name, which Windows drops, so the
    /// extension shown isn't the one the file opens as.
    TrailingDots,
}

/// Extensions of files that run, or install or open what runs, when
/// opened on Windows, macOS, Linux or Android.
const RUNS: [&str; 50] = [
    "exe",
    "scr",
    "bat",
    "cmd",
    "com",
    "pif",
    "msi",
    "msp",
    "msix",
    "appx",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "ps1",
    "psm1",
    "hta",
    "cpl",
    "jar",
    "lnk",
    "reg",
    "dll",
    "sys",
    "apk",
    "app",
    "dmg",
    "pkg",
    "deb",
    "rpm",
    "sh",
    "run",
    "bin",
    "appimage",
    "desktop",
    "iso",
    "img",
    "vhd",
    "vhdx",
    "xll",
    "chm",
    "inf",
    "gadget",
    "application",
    "url",
    "scf",
    "py",
    "pyw",
    "command",
];

/// Extensions of Office documents that can carry macros, which run when
/// the document is opened and its macros allowed.
const MACROS: [&str; 5] = ["docm", "xlsm", "pptm", "xlam", "dotm"];

/// Extensions a disguised program hides behind: documents, pictures,
/// sounds, videos and archives.
const HARMLESS: [&str; 28] = [
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "rtf", "odt", "jpg", "jpeg", "png",
    "gif", "webp", "bmp", "mp3", "wav", "ogg", "mp4", "mov", "avi", "mkv", "webm", "zip", "rar",
    "7z", "csv",
];

/// What Suspicious Files says of an attachment named `name`, if anything.
/// In order: hidden characters, path separators, a program (disguised or
/// not), a document with macros, then dots or spaces at its end.
pub fn file_warning(name: &str) -> Option<FileWarning> {
    if name.chars().any(hidden_in_name) {
        return Some(FileWarning::HiddenCharacters);
    }
    if name.contains(['/', '\\']) {
        return Some(FileWarning::PathSeparators);
    }
    let trimmed = name.trim_end_matches([' ', '.']);
    let trailing = trimmed.len() != name.len() && !trimmed.is_empty();
    let lower = trimmed.to_lowercase();
    let mut parts = lower.rsplit('.');
    let last = parts.next()?;
    if lower.contains('.') && RUNS.contains(&last) {
        let before = parts.next().filter(|_| lower.matches('.').count() >= 2);
        return Some(match before {
            Some(before) if HARMLESS.contains(&before.trim()) => FileWarning::Disguised,
            _ => FileWarning::Runs,
        });
    }
    if lower.contains('.') && MACROS.contains(&last) {
        return Some(FileWarning::Macros);
    }
    trailing.then_some(FileWarning::TrailingDots)
}

/// Whether `character` hides in a file's name: a control character
/// (Unicode's Cc) or a format one (Cf), such as zero-width spaces and the
/// marks and overrides of writing direction.
pub fn hidden_in_name(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{00AD}'
                | '\u{0600}'..='\u{0605}'
                | '\u{061C}'
                | '\u{06DD}'
                | '\u{070F}'
                | '\u{0890}'..='\u{0891}'
                | '\u{08E2}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{206F}'
                | '\u{FEFF}'
                | '\u{FFF9}'..='\u{FFFB}'
                | '\u{110BD}'
                | '\u{110CD}'
                | '\u{13430}'..='\u{1343F}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0001}'
                | '\u{E0020}'..='\u{E007F}'
        )
}

/// A file's name as Suspicious Files shows it: each hidden character
/// written out as `[U+XXXX]`, so nothing in it turns it around.
pub fn shown_name(name: &str) -> Cow<'_, str> {
    use std::fmt::Write as _;
    if !name.chars().any(hidden_in_name) {
        return Cow::Borrowed(name);
    }
    let mut shown = String::with_capacity(name.len() + 16);
    for character in name.chars() {
        if hidden_in_name(character) {
            let _ = write!(shown, "[U+{:04X}]", u32::from(character));
        } else {
            shown.push(character);
        }
    }
    Cow::Owned(shown)
}

pub fn set_strip_invisible(on: bool) {
    STRIP_INVISIBLE.store(on);
}

pub fn strip_invisible() -> bool {
    #[cfg(test)]
    return TEST_STRIP_INVISIBLE.with(std::cell::Cell::get);
    #[cfg(not(test))]
    STRIP_INVISIBLE.load()
}

/// Turns this test's Invisible Characters on or off.
#[cfg(test)]
pub fn test_strip_invisible(on: bool) {
    TEST_STRIP_INVISIBLE.with(|strip| strip.set(on));
}

/// The characters Invisible Characters takes out: zero-width ones, the
/// marks, overrides and isolates of writing direction, word joiners and invisible
/// operators, the byte order mark and the soft hyphen.
fn invisible(character: char) -> bool {
    matches!(
        character,
        '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{00AD}'
    )
}

/// Whether `character` is part of an emoji, which a zero-width joiner
/// between two of them joins into one (a family, a flag, a skin tone).
fn emoji_part(character: char) -> bool {
    matches!(
        character,
        '\u{1F000}'..='\u{1FAFF}'
            | '\u{2600}'..='\u{27BF}'
            | '\u{2B00}'..='\u{2BFF}'
            | '\u{2300}'..='\u{23FF}'
            | '\u{FE0F}'
            | '\u{E0020}'..='\u{E007F}'
    )
}

/// `text` without its invisible characters, but for the zero-width joiners
/// that join emoji, which would split apart without them.
pub fn without_invisible(text: &str) -> Cow<'_, str> {
    if !text.chars().any(invisible) {
        return Cow::Borrowed(text);
    }
    let characters: Vec<char> = text.chars().collect();
    let mut kept = String::with_capacity(text.len());
    for (at, character) in characters.iter().enumerate() {
        let joins_emoji = *character == '\u{200D}'
            && at
                .checked_sub(1)
                .and_then(|before| characters.get(before))
                .is_some_and(|before| emoji_part(*before))
            && characters
                .get(at + 1)
                .is_some_and(|after| emoji_part(*after));
        if joins_emoji || !invisible(*character) {
            kept.push(*character);
        }
    }
    Cow::Owned(kept)
}

/// Image Metadata: images sent lose their EXIF, XMP, IPTC and comments.
static STRIP_METADATA: Shared<bool> = Shared::<bool>::new(false);

/// Anonymous File Names: files sent go with a random name.
static ANON_NAMES: Shared<bool> = Shared::<bool>::new(false);

pub fn set_strip_metadata(on: bool) {
    STRIP_METADATA.store(on);
}

pub fn strip_metadata() -> bool {
    STRIP_METADATA.load()
}

pub fn set_anonymous_names(on: bool) {
    ANON_NAMES.store(on);
}

pub fn anonymous_names() -> bool {
    ANON_NAMES.load()
}

/// A file about to be sent as these features have it: its name, and its
/// bytes without metadata when it's an image and Image Metadata is on. An
/// image it can't be taken out of doesn't go: the error says why.
pub fn outgoing_file(name: &str, data: Vec<u8>) -> Result<(String, Vec<u8>), String> {
    let data = if strip_metadata() {
        cleaned(name, data)?
    } else {
        data
    };
    let (name, data) = if crate::extras::auto_zips(name) {
        match zipped(name, &data) {
            Some(archive) => (zip_name(name), archive),
            None => (name.to_owned(), data),
        }
    } else {
        (name.to_owned(), data)
    };
    Ok((outgoing_name(name), data))
}

/// The name a file goes by, as the settings for files sent have it.
fn outgoing_name(name: String) -> String {
    let name = match crate::extras::fix_file_extensions()
        .then(|| crate::extras::fixed_extension(&name))
        .flatten()
    {
        Some(fixed) => fixed,
        None => name,
    };
    if anonymous_names() {
        anonymous_name(&name)
    } else {
        name
    }
}

/// The file at `path`, `name` in its message, as [`outgoing_file`] has it.
/// It's read whole only when these features change its bytes; any other is
/// read from the disk as it goes, however large. It reads the disk: not for
/// the window's thread.
#[cfg(feature = "discord")]
pub fn outgoing_contents(
    name: &str,
    path: &std::path::Path,
) -> Result<(String, backcord_discord::upload_progress::Contents), String> {
    use backcord_discord::upload_progress::Contents;
    use std::io::Read as _;
    let unread = |_: std::io::Error| format!("BACKCORD could not read {name}.");
    // The first bytes say whether it's a picture, whatever its name says.
    let mut head = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(12).read_to_end(&mut head))
        .map_err(unread)?;
    let picture = cleanable(&head) || tells_its_place(name, &head);
    if (strip_metadata() && picture) || crate::extras::auto_zips(name) {
        let data = std::fs::read(path).map_err(unread)?;
        return outgoing_file(name, data).map(|(name, data)| (name, data.into()));
    }
    let contents = Contents::open(path).map_err(unread)?;
    Ok((outgoing_name(name.to_owned()), contents))
}

/// Whether a file is a picture of a format that can say where it was taken,
/// by its name or, as a phone's HEIC renamed, its first bytes.
fn tells_its_place(name: &str, head: &[u8]) -> bool {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    matches!(
        extension.as_deref(),
        Some(
            "jpg"
                | "jpeg"
                | "jfif"
                | "png"
                | "webp"
                | "heic"
                | "heif"
                | "avif"
                | "jxl"
                | "tif"
                | "tiff"
                | "dng"
        )
    ) || (head.get(4..8) == Some(b"ftyp".as_slice())
        && head.get(8..12).is_some_and(|brand| {
            [b"heic", b"heix", b"mif1", b"msf1", b"avif", b"avis"]
                .iter()
                .any(|picture| brand == picture.as_slice())
        }))
}

/// Why a picture whose metadata can't be taken out isn't sent.
fn uncleaned(name: &str) -> String {
    format!(
        "BACKCORD can't take the metadata out of {name}. Save it as JPEG, PNG or WebP, or turn off Image Metadata in Security."
    )
}

/// `data` without its metadata when it's a picture, as it is when it's not
/// one, or why it can't go with Image Metadata on.
fn cleaned(name: &str, data: Vec<u8>) -> Result<Vec<u8>, String> {
    match without_metadata(&data) {
        Some(clean) => Ok(clean),
        None if tells_its_place(name, &data) => Err(uncleaned(name)),
        None => Ok(data),
    }
}

/// A file Folder Mirror or `backcord cli` sends, as Image Metadata and
/// Anonymous File Names have it.
pub fn private_file(name: &str, data: Vec<u8>) -> Result<(String, Vec<u8>), String> {
    private_with(name, data, strip_metadata(), anonymous_names())
}

fn private_with(
    name: &str,
    data: Vec<u8>,
    strip: bool,
    anonymous: bool,
) -> Result<(String, Vec<u8>), String> {
    let data = if strip { cleaned(name, data)? } else { data };
    let name = if anonymous {
        anonymous_name(name)
    } else {
        name.to_owned()
    };
    Ok((name, data))
}

/// The folder, in the system's temporary one, of [`outgoing_copy`]'s.
pub const OUTGOING_FOLDER: &str = "backcord-outgoing";

/// A file on its way to a host outside Discord: where it's read from and
/// the name it goes by. A copy made for it is deleted as this is dropped.
pub struct OutgoingCopy {
    pub path: std::path::PathBuf,
    pub name: String,
    _made: Option<tempfile::TempPath>,
}

/// The file at `path` as Image Metadata and Anonymous File Names send it to
/// a host outside Discord, or why it can't go. Only a picture that had
/// metadata is copied; any other file is read where it is, however large.
/// It reads and writes the disk: not for the window's thread.
pub fn outgoing_copy(path: &std::path::Path) -> Result<OutgoingCopy, String> {
    outgoing_copy_in(
        path,
        &std::env::temp_dir().join(OUTGOING_FOLDER),
        strip_metadata(),
        anonymous_names(),
    )
}

fn outgoing_copy_in(
    path: &std::path::Path,
    folder: &std::path::Path,
    strip: bool,
    anonymous: bool,
) -> Result<OutgoingCopy, String> {
    use std::io::{Read as _, Write as _};
    let own = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let unread = |_: std::io::Error| format!("BACKCORD could not read {own}.");
    let mut made = None;
    if strip {
        // The first bytes say whether the rest is worth reading.
        let mut head = Vec::new();
        std::fs::File::open(path)
            .and_then(|file| file.take(12).read_to_end(&mut head))
            .map_err(unread)?;
        if cleanable(&head) {
            let data = std::fs::read(path).map_err(unread)?;
            match without_metadata(&data) {
                Some(clean) if clean != data => {
                    let copy = std::fs::create_dir_all(folder)
                        .and_then(|()| {
                            tempfile::Builder::new()
                                .prefix("outgoing-")
                                .tempfile_in(folder)
                        })
                        .and_then(|mut file| {
                            file.write_all(&clean)?;
                            Ok(file.into_temp_path())
                        })
                        .map_err(|_| "Could not write to the temporary folder.".to_owned())?;
                    made = Some(copy);
                }
                Some(_) => {}
                None if tells_its_place(&own, &head) => return Err(uncleaned(&own)),
                None => {}
            }
        } else if tells_its_place(&own, &head) {
            return Err(uncleaned(&own));
        }
    }
    Ok(OutgoingCopy {
        path: made
            .as_ref()
            .map_or_else(|| path.to_path_buf(), |copy| copy.to_path_buf()),
        name: if anonymous { anonymous_name(&own) } else { own },
        _made: made,
    })
}

/// A file's name as Auto ZIP sends it: its own, with .zip after.
fn zip_name(name: &str) -> String {
    format!("{name}.zip")
}

/// `data` packed as `name` in a ZIP, compressed.
pub fn zipped(name: &str, data: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write as _;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(data.len() as u64 >= u64::from(u32::MAX));
    zip.start_file(name, options).ok()?;
    zip.write_all(data).ok()?;
    Some(zip.finish().ok()?.into_inner())
}

/// A random name for a file, keeping a plain extension.
pub fn anonymous_name(name: &str) -> String {
    let random = uuid::Uuid::new_v4().simple().to_string();
    let extension = std::path::Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .filter(|extension| {
            !extension.is_empty()
                && extension.len() <= 8
                && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
        .map(|extension| format!(".{}", extension.to_ascii_lowercase()))
        .unwrap_or_default();
    format!("{}{extension}", &random[..12])
}

/// Whether a file that starts with `head` is of a format
/// [`without_metadata`] reads.
fn cleanable(head: &[u8]) -> bool {
    head.starts_with(&[0xFF, 0xD8])
        || head.starts_with(b"\x89PNG\r\n\x1a\n")
        || (head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP")
}

/// A JPEG, PNG or WebP without its metadata, the picture's bytes as they
/// were; none for other files, or ones it can't read through.
pub fn without_metadata(data: &[u8]) -> Option<Vec<u8>> {
    if data.starts_with(&[0xFF, 0xD8]) {
        jpeg_without_metadata(data)
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        png_without_metadata(data)
    } else if data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        webp_without_metadata(data)
    } else {
        None
    }
}

/// A JPEG's segments but EXIF/XMP (APP1), vendor APPs, IPTC and comments;
/// JFIF, the colour profile and Adobe's stay. A photo turned by its EXIF
/// gets an EXIF with only that turn.
fn jpeg_without_metadata(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![0xFF, 0xD8];
    let mut exif_at = 2;
    let mut orientation = None;
    let mut at = 2;
    loop {
        if at + 2 > data.len() || data[at] != 0xFF {
            return None;
        }
        let marker = data[at + 1];
        if marker == 0xFF {
            at += 1;
            continue;
        }
        if marker == 0xDA || marker == 0xD9 {
            out.extend_from_slice(&data[at..jpeg_end(data, at)]);
            break;
        }
        if (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            out.extend_from_slice(&data[at..at + 2]);
            at += 2;
            continue;
        }
        if at + 4 > data.len() {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([data[at + 2], data[at + 3]]));
        if length < 2 || at + 2 + length > data.len() {
            return None;
        }
        let body = &data[at + 4..at + 2 + length];
        let dropped = match marker {
            0xE1 => {
                if let Some(tiff) = body.strip_prefix(b"Exif\0\0") {
                    orientation = orientation.or_else(|| exif_orientation(tiff));
                }
                true
            }
            0xE3..=0xED | 0xEF | 0xFE => true,
            // It says where the pictures after this one are, which go too.
            0xE2 => body.starts_with(b"MPF\0"),
            _ => false,
        };
        if !dropped {
            out.extend_from_slice(&data[at..at + 2 + length]);
            if marker == 0xE0 && exif_at == 2 {
                exif_at = out.len();
            }
        }
        at += 2 + length;
    }
    if let Some(orientation) = orientation {
        let mut exif = vec![0xFF, 0xE1, 0, 34];
        exif.extend_from_slice(b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01");
        exif.extend_from_slice(&orientation.to_be_bytes());
        exif.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        out.splice(exif_at..exif_at, exif);
    }
    Some(out)
}

/// Where the picture whose scans begin at `at` ends. Phones put more after
/// it: a preview or depth map with an EXIF of its own, a motion photo's
/// video with the place it was taken. The data's end when a scan can't be
/// read through.
fn jpeg_end(data: &[u8], mut at: usize) -> usize {
    while let Some(&[0xFF, marker]) = data.get(at..at + 2) {
        if marker == 0xD9 {
            return at + 2;
        }
        if marker == 0xFF {
            at += 1;
            continue;
        }
        let Some(&[high, low]) = data.get(at + 2..at + 4) else {
            break;
        };
        at += 2 + usize::from(u16::from_be_bytes([high, low]));
        if marker != 0xDA {
            continue;
        }
        // The scan itself, up to a marker that isn't one of its own.
        let Some(next) = data.get(at..).and_then(|scan| {
            scan.windows(2)
                .position(|pair| pair[0] == 0xFF && !matches!(pair[1], 0 | 0xD0..=0xD7 | 0xFF))
        }) else {
            break;
        };
        at += next;
    }
    data.len()
}

/// How an EXIF block says the photo is turned, when it is.
fn exif_orientation(tiff: &[u8]) -> Option<u16> {
    let big = match tiff.get(..2)? {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let u16_at = |at: usize| {
        let bytes = [*tiff.get(at)?, *tiff.get(at + 1)?];
        Some(if big {
            u16::from_be_bytes(bytes)
        } else {
            u16::from_le_bytes(bytes)
        })
    };
    let u32_at = |at: usize| {
        let bytes: [u8; 4] = tiff.get(at..at + 4)?.try_into().ok()?;
        Some(if big {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        })
    };
    let ifd = usize::try_from(u32_at(4)?).ok()?;
    let count = usize::from(u16_at(ifd)?);
    (0..count.min(512))
        .map(|entry| ifd + 2 + entry * 12)
        .find(|&entry| u16_at(entry) == Some(0x0112))
        .and_then(|entry| u16_at(entry + 8))
        .filter(|turn| (2..=8).contains(turn))
}

/// A PNG's chunks but its text, EXIF and time.
fn png_without_metadata(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = data[..8].to_vec();
    let mut at = 8;
    while at + 12 <= data.len() {
        let length = usize::try_from(u32::from_be_bytes(data[at..at + 4].try_into().ok()?)).ok()?;
        let end = at.checked_add(12)?.checked_add(length)?;
        if end > data.len() {
            return None;
        }
        let kind = &data[at + 4..at + 8];
        if !matches!(kind, b"eXIf" | b"tEXt" | b"zTXt" | b"iTXt" | b"tIME") {
            out.extend_from_slice(&data[at..end]);
        }
        at = end;
        if kind == b"IEND" {
            return Some(out);
        }
    }
    None
}

/// A WebP's chunks but EXIF and XMP, its VP8X flags saying so.
fn webp_without_metadata(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = data[..12].to_vec();
    let mut at = 12;
    while at + 8 <= data.len() {
        let length =
            usize::try_from(u32::from_le_bytes(data[at + 4..at + 8].try_into().ok()?)).ok()?;
        let end = at
            .checked_add(8)?
            .checked_add(length)?
            .checked_add(length % 2)?;
        if end > data.len() {
            return None;
        }
        match &data[at..at + 4] {
            b"EXIF" | b"XMP " => {}
            b"VP8X" if length >= 1 => {
                let flags = out.len() + 8;
                out.extend_from_slice(&data[at..end]);
                out[flags] &= !0x0C;
            }
            _ => out.extend_from_slice(&data[at..end]),
        }
        at = end;
    }
    let size = u32::try_from(out.len() - 8).ok()?;
    out[4..8].copy_from_slice(&size.to_le_bytes());
    Some(out)
}

#[cfg(test)]
mod file_privacy_tests {
    use super::*;

    fn segment(marker: u8, body: &[u8]) -> Vec<u8> {
        let mut segment = vec![0xFF, marker];
        segment.extend_from_slice(&u16::try_from(body.len() + 2).unwrap().to_be_bytes());
        segment.extend_from_slice(body);
        segment
    }

    #[test]
    fn a_jpeg_loses_its_exif_and_comments_but_keeps_its_turn_and_picture() {
        let mut tiff = b"II\x2a\0\x08\0\0\0\x02\0".to_vec();
        tiff.extend_from_slice(&[0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0]);
        tiff.extend_from_slice(&[0x25, 0x88, 4, 0, 1, 0, 0, 0, 0x99, 0, 0, 0]);
        let mut exif = b"Exif\0\0".to_vec();
        exif.extend_from_slice(&tiff);
        let mut jpeg = vec![0xFF, 0xD8];
        jpeg.extend(segment(0xE0, b"JFIF\0\x01\x01"));
        jpeg.extend(segment(0xE1, &exif));
        jpeg.extend(segment(0xFE, b"Canon EOS, Via Roma 1"));
        jpeg.extend(segment(0xE2, b"ICC_PROFILE\0"));
        jpeg.extend(segment(0xDA, b"\x01\x02"));
        jpeg.extend_from_slice(&[0x12, 0x34, 0xFF, 0xD9]);
        let clean = without_metadata(&jpeg).unwrap();
        assert!(!clean.windows(5).any(|bytes| bytes == b"Canon"));
        assert!(!clean.windows(4).any(|bytes| bytes == [0x25, 0x88, 4, 0]));
        assert!(clean.windows(11).any(|bytes| bytes == b"ICC_PROFILE"));
        assert!(clean.ends_with(&[0x12, 0x34, 0xFF, 0xD9]));
        let at = clean.windows(4).position(|bytes| bytes == b"Exif").unwrap();
        assert_eq!(exif_orientation(&clean[at + 6..]), Some(6));
        // The new EXIF comes after JFIF.
        assert!(clean.windows(4).position(|bytes| bytes == b"JFIF").unwrap() < at);
    }

    #[test]
    fn a_jpeg_loses_what_a_phone_adds_after_the_picture() {
        let mut jpeg = vec![0xFF, 0xD8];
        jpeg.extend(segment(0xE2, b"MPF\0where the next is"));
        // Two scans, as a progressive one has, with a table between them.
        jpeg.extend(segment(0xDA, b"\x01\xFF\xD9"));
        jpeg.extend_from_slice(&[0x12, 0xFF, 0x00, 0xD9, 0xFF, 0xD0, 0x34]);
        jpeg.extend(segment(0xC4, b"table"));
        jpeg.extend(segment(0xDA, b"\x02"));
        jpeg.extend_from_slice(&[0x56, 0xFF, 0xD9]);
        let picture = jpeg.clone();
        jpeg.extend_from_slice(b"\xFF\xD8 a video taken at +45.4/+9.1");
        let clean = without_metadata(&jpeg).unwrap();
        let mpf = 4 + b"MPF\0where the next is".len();
        assert_eq!(clean[2..], picture[2 + mpf..]);
        // Cut short, all there is of it stays.
        let cut = &picture[..picture.len() - 2];
        assert_eq!(without_metadata(cut).unwrap()[2..], cut[2 + mpf..]);
    }

    #[test]
    fn a_png_and_a_webp_lose_their_text_and_exif() {
        let chunk = |kind: &[u8], body: &[u8]| {
            let mut chunk = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
            chunk.extend_from_slice(kind);
            chunk.extend_from_slice(body);
            chunk.extend_from_slice(&[0; 4]);
            chunk
        };
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend(chunk(b"IHDR", &[0; 13]));
        png.extend(chunk(b"tEXt", b"Author\0Mario"));
        png.extend(chunk(b"eXIf", b"MM"));
        png.extend(chunk(b"IDAT", b"pixels"));
        png.extend(chunk(b"IEND", b""));
        let clean = without_metadata(&png).unwrap();
        assert!(!clean.windows(5).any(|bytes| bytes == b"Mario"));
        assert!(!clean.windows(4).any(|bytes| bytes == b"eXIf"));
        assert!(clean.windows(6).any(|bytes| bytes == b"pixels"));

        let riff = |kind: &[u8], body: &[u8]| {
            let mut chunk = kind.to_vec();
            chunk.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
            chunk.extend_from_slice(body);
            if body.len() % 2 == 1 {
                chunk.push(0);
            }
            chunk
        };
        let mut body = b"WEBP".to_vec();
        body.extend(riff(b"VP8X", &[0x0C, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        body.extend(riff(b"VP8 ", b"frame"));
        body.extend(riff(b"EXIF", b"GPS here"));
        body.extend(riff(b"XMP ", b"<x/>"));
        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
        webp.extend(body);
        let clean = without_metadata(&webp).unwrap();
        assert!(!clean.windows(3).any(|bytes| bytes == b"GPS"));
        assert!(clean.windows(5).any(|bytes| bytes == b"frame"));
        assert_eq!(clean[20] & 0x0C, 0);
        assert_eq!(
            u32::from_le_bytes(clean[4..8].try_into().unwrap()) as usize,
            clean.len() - 8
        );
        assert_eq!(without_metadata(b"plain text"), None);
    }

    /// A JPEG whose comment says where it was taken.
    fn photo() -> Vec<u8> {
        let mut jpeg = vec![0xFF, 0xD8];
        jpeg.extend(segment(0xFE, b"Via Roma 1"));
        jpeg.extend(segment(0xDA, b"\x01\x02"));
        jpeg.extend_from_slice(&[0x12, 0x34, 0xFF, 0xD9]);
        jpeg
    }

    #[test]
    fn a_picture_that_cant_lose_its_metadata_is_refused() {
        let heic = b"\0\0\0\x18ftypheic\0\0\0\0 taken at +45.4".to_vec();
        for name in ["IMG_1.HEIC", "photo.jpg", "photo"] {
            let why = cleaned(name, heic.clone()).unwrap_err();
            assert!(
                why.contains(name) && why.contains("Image Metadata"),
                "{why}"
            );
        }
        assert!(cleaned("scan.tiff", b"II\x2a\0".to_vec()).is_err());
        assert_eq!(cleaned("notes.txt", b"notes".to_vec()).unwrap(), b"notes");
        assert_eq!(
            private_with("a.heic", heic.clone(), false, false).unwrap(),
            ("a.heic".to_owned(), heic)
        );
        let (name, clean) = private_with("Mario.jpg", photo(), true, true).unwrap();
        assert!(!name.contains("Mario"));
        assert!(!clean.windows(4).any(|bytes| bytes == b"Roma"));
    }

    #[test]
    fn a_host_outside_discord_gets_a_clean_copy_that_goes_after() {
        let folder = tempfile::tempdir().unwrap();
        let copies = folder.path().join("copies");
        let file = |name: &str, data: &[u8]| {
            let path = folder.path().join(name);
            std::fs::write(&path, data).unwrap();
            path
        };
        let picture = file("Mario.jpg", &photo());
        let copy = outgoing_copy_in(&picture, &copies, true, true).unwrap();
        assert!(copy.name.ends_with(".jpg") && !copy.name.contains("Mario"));
        let made = copy.path.clone();
        let clean = std::fs::read(&made).unwrap();
        assert!(!clean.windows(4).any(|bytes| bytes == b"Roma"));
        assert_eq!(std::fs::read(&picture).unwrap(), photo(), "its own stays");
        drop(copy);
        assert!(!made.exists(), "deleted once the upload ended");
        // What nothing has to change is read where it is.
        let clean = file("clean.jpg", &clean);
        let notes = file("notes.txt", b"notes");
        for (path, strip, anonymous) in [
            (&picture, false, false),
            (&clean, true, false),
            (&notes, true, true),
        ] {
            let copy = outgoing_copy_in(path, &copies, strip, anonymous).unwrap();
            assert_eq!(&copy.path, path);
        }
        assert_eq!(std::fs::read_dir(&copies).unwrap().count(), 0);
        let heic = file("IMG_1.heic", b"\0\0\0\x18ftypheic");
        assert!(outgoing_copy_in(&heic, &copies, true, false).is_err());
    }

    #[test]
    fn a_zipped_file_opens_back_as_it_was() {
        let archive = zipped("setup.exe", b"MZ program").unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive)).unwrap();
        let mut file = zip.by_name("setup.exe").unwrap();
        let mut back = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut back).unwrap();
        assert_eq!(back, b"MZ program");
        assert_eq!(zip_name("setup.exe"), "setup.exe.zip");
    }

    #[test]
    fn anonymous_names_are_random_and_keep_a_plain_extension() {
        let one = anonymous_name("Mario Rossi - passaporto.JPG");
        assert_eq!(one.len(), 16);
        assert!(one.ends_with(".jpg") && !one.contains("Mario"));
        assert_ne!(one, anonymous_name("Mario Rossi - passaporto.JPG"));
        assert_eq!(anonymous_name("notes").len(), 12);
        assert_eq!(anonymous_name("a.<script>").len(), 12);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recording of hundreds of megabytes was read whole to be sent.
    #[cfg(feature = "discord")]
    #[test]
    fn a_large_file_nothing_changes_goes_from_the_disk() {
        use backcord_discord::upload_progress::Contents;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("recording.sample");
        let length = 64 * 1024 * 1024;
        std::fs::File::create(&path)
            .and_then(|file| file.set_len(length))
            .unwrap();
        let (_, contents) = outgoing_contents("recording.sample", &path).unwrap();
        assert!(matches!(contents, Contents::OnDisk(_, size) if size == length));
        assert_eq!(
            outgoing_contents("gone.sample", &folder.path().join("gone.sample"))
                .err()
                .as_deref(),
            Some("BACKCORD could not read gone.sample.")
        );
    }

    #[cfg(feature = "discord")]
    #[test]
    fn an_encrypted_message_opens_with_its_chats_password_or_stays_locked() {
        use crate::chat::Sealed;
        use backcord_discord::{message::Message, secret};
        let channel = "424242";
        let key = secret::derive("a shared secret", channel);
        let message = Message {
            content: secret::seal(&key, channel, "meet at nine"),
            ..Message::default()
        };
        // Off, it's left as it came.
        assert_eq!(opened_message(&message, channel).1, Sealed::No);
        test_encrypted_messages(true);
        let (shown, sealed) = opened_message(&message, channel);
        assert_eq!(sealed, Sealed::Locked);
        assert_eq!(shown.map(|shown| shown.content).as_deref(), Some(""));
        secret::set(
            channel,
            Some(secret::Chat {
                password: "a shared secret".into(),
                send: false,
            }),
        );
        let (shown, sealed) = opened_message(&message, channel);
        secret::set(channel, None);
        test_encrypted_messages(false);
        assert_eq!(sealed, Sealed::Opened);
        assert_eq!(
            shown.map(|shown| shown.content).as_deref(),
            Some("meet at nine")
        );
        // A plain message is never touched.
        let plain = Message {
            content: "hello".into(),
            ..Message::default()
        };
        assert_eq!(opened_message(&plain, channel).1, Sealed::No);
    }

    /// One queued, held or uploading as the chat's password was set, here or
    /// in the main window, went in the clear.
    #[cfg(feature = "discord")]
    #[tokio::test]
    async fn a_message_on_its_way_stops_as_its_chat_starts_to_send_encrypted() {
        let (room, channel) = ("discord:1:424243", "424243");
        test_encrypted_messages(true);
        let went = unless_sealed(channel, "hi", async { "sent" }).await;
        assert_eq!(went, Ok("sent"));
        // Told while its files go.
        let told = async {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            told_secret_chat(room, Some("a shared secret".into()), true);
        };
        let going = unless_sealed(channel, "hi", std::future::pending::<()>());
        assert_eq!(tokio::join!(going, told).0, Err(WRITTEN_CLEAR));
        // And one that waited doesn't start.
        let late = unless_sealed(channel, "hi", async { "sent" }).await;
        assert_eq!(late, Err(WRITTEN_CLEAR));
        // Files alone and what's encrypted go; so does all once it's removed.
        let sealed = Sealing::of(room).expect("it sends encrypted").seal("hi");
        assert_eq!(written_clear(channel, &sealed), None);
        assert_eq!(written_clear(channel, " "), None);
        told_secret_chat(room, None, false);
        assert_eq!(written_clear(channel, "hi"), None);
        test_encrypted_messages(false);
    }

    /// One the last start left waiting went by itself in the clear, though
    /// its chat might be one that sends encrypted.
    #[cfg(feature = "discord")]
    #[tokio::test]
    async fn a_message_left_waiting_doesnt_go_while_the_passwords_cant_be_read() {
        let channel = "424247";
        let started = std::cell::Cell::new(false);
        let sending = || async { started.set(true) };
        test_passwords_unread(true);
        let off = unless_sealed(channel, "hi", sending()).await;
        let off_started = started.replace(false);
        test_encrypted_messages(true);
        let refused = unless_sealed(channel, "hi", sending()).await;
        let refused_started = started.get();
        let files_alone = unless_sealed(channel, "", sending()).await;
        test_passwords_unread(false);
        let read = unless_sealed(channel, "hi", sending()).await;
        test_encrypted_messages(false);
        assert_eq!((off, off_started), (Ok(()), true), "off, nothing changes");
        assert_eq!((refused, refused_started), (Err(PASSWORDS_UNREAD), false));
        assert_eq!(files_alone, Ok(()));
        assert_eq!(read, Ok(()));
    }

    /// IRC Bridge, Folder Mirror, the panel, the command line and plug-ins
    /// sent in the clear to a chat that goes encrypted.
    #[cfg(feature = "discord")]
    #[test]
    fn what_cant_encrypt_doesnt_send_to_an_encrypted_chat() {
        let (room, channel) = ("discord:1:424244", "424244");
        assert_eq!(clear_refusal(channel), None, "off");
        test_encrypted_messages(true);
        WITHOUT_WINDOW.store(KNOWN);
        assert_eq!(clear_refusal(channel), None);
        WITHOUT_WINDOW.store(NOT_KNOWN);
        assert_eq!(clear_refusal(channel), Some(PASSWORDS_UNREAD));
        told_secret_chat(room, Some("a shared secret".into()), true);
        assert_eq!(clear_refusal(channel), Some(ONLY_IN_THE_WINDOW));
        // One that only reads the encrypted messages.
        told_secret_chat(room, Some("a shared secret".into()), false);
        assert_eq!(clear_refusal(channel), None);
        told_secret_chat(room, None, false);
        WITHOUT_WINDOW.store(WINDOW);
        test_encrypted_messages(false);
    }

    /// The archive's name comes from the file's, which can be anything.
    #[test]
    fn an_encrypted_zip_stays_in_its_folder_whatever_the_name() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a");
        std::fs::write(&file, b"meet at nine").unwrap();
        let zips = folder.path().join("zips");
        for (name, archive) in [
            ("../../what?.txt", "what_.zip"),
            ("CON.txt", "_CON.zip"),
            ("two\nlines.txt", "twolines.zip"),
            ("..", "files.zip"),
        ] {
            let made = encrypted_zip(&file, name, "a long password", &zips).unwrap();
            assert_eq!(made.file_name().and_then(|n| n.to_str()), Some(archive));
            assert_eq!(made.parent().and_then(|own| own.parent()), Some(&*zips));
        }
    }

    #[test]
    fn an_encrypted_zip_opens_only_with_its_password() {
        let folder = std::env::temp_dir().join(format!("backcord-zip-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("notes.txt");
        std::fs::write(&file, b"meet at nine").unwrap();
        let archive = encrypted_zip(&file, "notes.txt", "a long password", &folder).unwrap();
        assert_eq!(
            archive.file_name().and_then(|n| n.to_str()),
            Some("notes.zip")
        );
        let bytes = std::fs::read(&archive).unwrap();
        assert!(
            !bytes.windows(12).any(|w| w == b"meet at nine"),
            "encrypted"
        );
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        assert!(zip.by_name_decrypt("notes.txt", b"wrong").is_err());
        let mut opened = String::new();
        std::io::Read::read_to_string(
            &mut zip
                .by_name_decrypt("notes.txt", b"a long password")
                .unwrap(),
            &mut opened,
        )
        .unwrap();
        assert_eq!(opened, "meet at nine");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_file_that_runs_hides_or_is_disguised_is_told_of() {
        assert_eq!(file_warning("notes.txt"), None);
        assert_eq!(file_warning("photo.jpg"), None);
        assert_eq!(file_warning("README"), None);
        assert_eq!(file_warning("exe"), None);
        assert_eq!(file_warning("setup.EXE"), Some(FileWarning::Runs));
        assert_eq!(file_warning("my.game.v2.exe"), Some(FileWarning::Runs));
        assert_eq!(file_warning("photo.jpg.exe"), Some(FileWarning::Disguised));
        assert_eq!(
            file_warning("Invoice.PDF .scr"),
            Some(FileWarning::Disguised)
        );
        assert_eq!(file_warning("setup.exe. "), Some(FileWarning::Runs));
        assert_eq!(file_warning("notes.txt. "), Some(FileWarning::TrailingDots));
        assert_eq!(file_warning("Budget.XLSM"), Some(FileWarning::Macros));
        assert_eq!(file_warning("template.dotm"), Some(FileWarning::Macros));
        assert_eq!(file_warning("run.desktop"), Some(FileWarning::Runs));
        assert_eq!(file_warning("song.mp3.vbs"), Some(FileWarning::Disguised));
        assert_eq!(
            file_warning("../evil.txt"),
            Some(FileWarning::PathSeparators)
        );
        assert_eq!(file_warning("a\\b.png"), Some(FileWarning::PathSeparators));
        assert_eq!(
            file_warning("bell\u{7}.png"),
            Some(FileWarning::HiddenCharacters)
        );
        assert_eq!(
            file_warning("tag\u{E0041}.png"),
            Some(FileWarning::HiddenCharacters)
        );
        assert_eq!(
            shown_name("invoice\u{202E}fdp.exe"),
            "invoice[U+202E]fdp.exe"
        );
        assert_eq!(shown_name("plain.png"), "plain.png");
        assert_eq!(
            file_warning("invoice\u{202E}fdp.exe"),
            Some(FileWarning::HiddenCharacters)
        );
    }

    #[test]
    fn invisible_characters_go_but_emoji_stay_joined() {
        assert!(matches!(without_invisible("plain text"), Cow::Borrowed(_)));
        assert_eq!(without_invisible("hel\u{200B}lo\u{FEFF}"), "hello");
        assert_eq!(without_invisible("a\u{202E}b\u{2060}c\u{00AD}d"), "abcd");
        // The direction isolates too.
        assert_eq!(
            without_invisible("\u{2066}a\u{2067}b\u{2068}c\u{2069}"),
            "abc"
        );
        // A family and a rainbow flag keep their joiners.
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        assert_eq!(without_invisible(family), family);
        let flag = "\u{1F3F3}\u{FE0F}\u{200D}\u{1F308}";
        assert_eq!(without_invisible(flag), flag);
        // A joiner between letters goes.
        assert_eq!(without_invisible("a\u{200D}b"), "ab");
    }
}
