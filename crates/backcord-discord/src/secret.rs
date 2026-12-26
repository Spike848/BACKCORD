//! Encrypted Messages, in Settings › Security: a chat's messages sent
//! encrypted with a password the people in it share, so Discord carries
//! and keeps only what can't be read. AES-256-GCM, with a key made from
//! the password and the channel's id by PBKDF2-HMAC-SHA256, 600,000
//! rounds; each message has its own random nonce and is bound to its
//! channel. A message is [`PREFIX`] then the nonce and the sealed text in
//! base64 (URL-safe, unpadded). Only BACKCORD reads them.
//!
//! The passwords are kept by channel id, encrypted for the login as the
//! drafts are (`cache::secret_chats`), and their keys in memory once made.
//! While the system won't read them, nothing says which chats have one: a
//! message in the clear then doesn't go ([`unread`]). A program that doesn't
//! read them itself, or read them before they changed, is told them
//! ([`told`]).

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};

use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit, Payload, rand_core::RngCore},
};
use base64::Engine;

/// How an encrypted message starts, and which version of this it is.
pub const PREFIX: &str = "\u{1F512}bkc1:";
/// PBKDF2's rounds: OWASP's for HMAC-SHA256.
const ROUNDS: u32 = 600_000;
const NONCE: usize = 12;
const TAG: usize = 16;

pub type Key = [u8; 32];

/// A chat's password, and whether what this account sends there goes
/// encrypted (else it only reads the encrypted messages).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Chat {
    pub password: String,
    pub send: bool,
}

/// The key for `password` in the channel `channel`. Slow on purpose, so a
/// password can't be guessed fast: made once and kept.
pub fn derive(password: &str, channel: &str) -> Key {
    let salt = format!("BACKCORD encrypted messages v1\0{channel}");
    let mut key = [0; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password.as_bytes(), salt.as_bytes(), ROUNDS, &mut key);
    key
}

/// `text` encrypted with `key` for the channel `channel`, as it's sent.
pub fn seal(key: &Key, channel: &str, text: &str) -> String {
    let cipher = Aes256Gcm::new(key.into());
    let mut nonce = [0; NONCE];
    aes_gcm::aead::OsRng.fill_bytes(&mut nonce);
    let sealed = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: text.as_bytes(),
                aad: channel.as_bytes(),
            },
        )
        .unwrap_or_default();
    let mut wire = nonce.to_vec();
    wire.extend(sealed);
    format!(
        "{PREFIX}{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(wire)
    )
}

/// What an encrypted message says, if `key` opens it in `channel`.
pub fn open(key: &Key, channel: &str, wire: &str) -> Option<String> {
    let body = wire.trim().strip_prefix(PREFIX)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(body)
        .ok()?;
    if bytes.len() < NONCE + TAG {
        return None;
    }
    let (nonce, sealed) = bytes.split_at(NONCE);
    let opened = Aes256Gcm::new(key.into())
        .decrypt(
            Nonce::from_slice(nonce),
            Payload {
                msg: sealed,
                aad: channel.as_bytes(),
            },
        )
        .ok()?;
    String::from_utf8(opened).ok()
}

/// Whether `text` is an encrypted message.
pub fn is_sealed(text: &str) -> bool {
    text.trim_start().starts_with(PREFIX)
}

/// The longest text, in characters of up to `widest` bytes, whose
/// encrypted message fits in `limit` characters.
pub fn plain_limit(limit: usize, widest: usize) -> usize {
    let encoded = limit.saturating_sub(PREFIX.chars().count());
    let bytes = (encoded * 3 / 4).saturating_sub(NONCE + TAG);
    (bytes / widest.max(1)).max(1)
}

/// App Lock's password as it's kept: PBKDF2-HMAC-SHA256's rounds, a random
/// salt and the hash, so the password itself is never written.
pub fn lock_hash(password: &str) -> String {
    let mut salt = [0; 16];
    aes_gcm::aead::OsRng.fill_bytes(&mut salt);
    let mut hash = [0; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password.as_bytes(), &salt, ROUNDS, &mut hash);
    format!("pbkdf2-sha256${ROUNDS}${}${}", hex(&salt), hex(&hash))
}

/// Whether `password` is the one [`lock_hash`] kept as `kept`.
pub fn lock_matches(password: &str, kept: &str) -> bool {
    let mut parts = kept.split('$');
    let (Some("pbkdf2-sha256"), Some(rounds), Some(salt), Some(hash), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };
    let (Ok(rounds), Some(salt), Some(hash)) = (rounds.parse::<u32>(), unhex(salt), unhex(hash))
    else {
        return false;
    };
    if rounds == 0 || hash.len() != 32 {
        return false;
    }
    let mut made = [0; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password.as_bytes(), &salt, rounds, &mut made);
    // Every byte compared, so the time says nothing of where they differ.
    made.iter()
        .zip(&hash)
        .fold(0, |differ, (a, b)| differ | (a ^ b))
        == 0
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

fn unhex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok())
        .collect()
}

/// The chats with a password, by channel id; read from disk once the
/// login's files are.
static CHATS: RwLock<Option<HashMap<String, Chat>>> = RwLock::new(None);
/// The keys made, by channel id, with the password each was made from.
type Keys = HashMap<String, (String, Arc<Key>)>;
static KEYS: Mutex<Option<Keys>> = Mutex::new(None);
/// Counts the changes to the passwords, so channels render again.
static VERSION: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// How the passwords kept on disk were read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kept {
    Read,
    /// The system wouldn't read them, last asked then, as while an
    /// antivirus or a backup holds the file.
    Unread(Instant),
    /// They were read then, after it wouldn't.
    Late(Instant),
}

static KEPT: Mutex<Kept> = Mutex::new(Kept::Read);
/// How long until passwords the system wouldn't read are read again: a
/// failure takes a fifth of a second, and it's asked as messages render.
const AGAIN: Duration = Duration::from_secs(15);
/// How long after they're read late a message in the clear may still have
/// been written without them.
const LATE: Duration = Duration::from_secs(10);

fn kept() -> std::sync::MutexGuard<'static, Kept> {
    KEPT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Takes in the passwords as `read` from disk, none when they couldn't be;
/// the answer is what to keep there: they and those set meanwhile, which
/// win.
fn take_in(
    chats: &mut Option<HashMap<String, Chat>>,
    kept: &mut Kept,
    read: Option<HashMap<String, Chat>>,
    now: Instant,
) -> bool {
    let set = chats.take().unwrap_or_default();
    let Some(mut read) = read else {
        *kept = Kept::Unread(now);
        *chats = Some(set);
        return false;
    };
    let late = matches!(kept, Kept::Unread(_));
    *kept = if late { Kept::Late(now) } else { Kept::Read };
    let more = late && !set.is_empty();
    if late {
        read.extend(set);
    }
    *chats = Some(read);
    more
}

/// Whether a message in the clear may go where a password would encrypt it,
/// as the passwords weren't read when it was written; `known` when its chat
/// has one now.
fn may_miss(kept: Kept, known: bool, now: Instant) -> bool {
    match kept {
        Kept::Read => false,
        Kept::Unread(_) => !known,
        Kept::Late(at) => now.saturating_duration_since(at) < LATE,
    }
}

/// The chats this program was told of rather than read, by channel id, none
/// for one whose password was removed. They're before the ones read, and
/// stay as a login's files load ([`forget`]): only a program that keeps to
/// one login is told any.
static TOLD: Mutex<Option<Told>> = Mutex::new(None);
type Told = HashMap<String, Option<Chat>>;

fn told_chats() -> std::sync::MutexGuard<'static, Option<Told>> {
    TOLD.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Takes the channel's password and sending, or that it has none now, from
/// the BACKCORD that keeps them. In memory alone: nothing is written.
pub fn told(channel: &str, chat: Option<Chat>) {
    let chat = chat.filter(|chat| !chat.password.is_empty());
    told_chats()
        .get_or_insert_with(HashMap::new)
        .insert(channel.to_owned(), chat);
    VERSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

fn told_of(channel: &str) -> Option<Option<Chat>> {
    told_chats().as_ref()?.get(channel).cloned()
}

/// Whether the channel's password may be on disk without having been read,
/// so a message there in the clear mustn't go.
pub fn unread(channel: &str) -> bool {
    if told_of(channel).is_some() {
        return false;
    }
    let known = with_chats(|chats| chats.contains_key(channel));
    may_miss(*kept(), known, Instant::now()) || (!known && crate::cache::secret_chats_locked())
}

/// Reads the passwords from disk into `chats`.
fn read_in(chats: &mut Option<HashMap<String, Chat>>) {
    let read = crate::cache::secret_chats();
    let mut kept = kept();
    let was = *kept;
    if take_in(chats, &mut kept, read, Instant::now())
        && let Some(chats) = chats.as_ref()
    {
        crate::cache::keep_secret_chats(chats);
    }
    // Messages shown as locked open.
    if matches!((was, *kept), (Kept::Unread(_), Kept::Late(_))) {
        VERSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

fn with_chats<T>(read: impl FnOnce(&HashMap<String, Chat>) -> T) -> T {
    let again = || matches!(*kept(), Kept::Unread(at) if at.elapsed() >= AGAIN);
    if !again() {
        let chats = CHATS
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(chats) = chats.as_ref() {
            return read(chats);
        }
    }
    let mut chats = CHATS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if (chats.is_none() || again()) && crate::cache::keeps_files() {
        read_in(&mut chats);
    }
    read(chats.as_ref().unwrap_or(&HashMap::new()))
}

/// The password and sending of the channel `channel`, if it has one.
pub fn chat(channel: &str) -> Option<Chat> {
    if let Some(told) = told_of(channel) {
        return told;
    }
    with_chats(|chats| chats.get(channel).cloned())
}

/// Sets the channel's password and sending, or with none forgets it, and
/// keeps them on disk.
pub fn set(channel: &str, chat: Option<Chat>) {
    with_chats(|_| ());
    if let Some(told) = told_chats().as_mut() {
        told.remove(channel);
    }
    let mut chats = CHATS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // Written over, the ones not read yet would be lost.
    if matches!(*kept(), Kept::Unread(_)) {
        read_in(&mut chats);
    }
    let chats = chats.get_or_insert_with(HashMap::new);
    match chat.filter(|chat| !chat.password.is_empty()) {
        Some(chat) => {
            chats.insert(channel.to_owned(), chat);
        }
        None => {
            chats.remove(channel);
        }
    }
    // Kept once the others are read.
    if !matches!(*kept(), Kept::Unread(_)) {
        crate::cache::keep_secret_chats(chats);
    }
    VERSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// Lets go of the passwords and keys read for the login linked before, so
/// the next one asked for reads the login now linked's from its own file.
/// Switch Accounts swaps the files but keeps the process: without this,
/// the account switched to used the earlier one's passwords, and its first
/// change wrote them into its own file.
pub(crate) fn forget() {
    *CHATS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    *kept() = Kept::Read;
    *KEYS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    VERSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// The files' key comes late: `publish` has the files read with it, or
/// answers false. The passwords count as unread from before it does until
/// they're read, those set meanwhile kept with them, and nobody asks for one
/// in between: a message that went by the key alone went in the clear, and a
/// password set then was written over the others. The passwords' lock is
/// taken before the files' (`cache::SWAPPING`), as [`with_chats`] does.
pub(crate) fn key_comes(publish: impl FnOnce() -> bool) -> bool {
    let mut chats = CHATS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let was = std::mem::replace(&mut *kept(), Kept::Unread(Instant::now()));
    if !publish() {
        *kept() = was;
        return false;
    }
    read_in(&mut chats);
    // No chat has a password: none can have been missed.
    if chats.as_ref().is_some_and(HashMap::is_empty) {
        let mut kept = kept();
        if matches!(*kept, Kept::Late(_)) {
            *kept = Kept::Read;
        }
    }
    true
}

/// Counts the changes to the passwords.
pub fn version() -> u32 {
    VERSION.load(std::sync::atomic::Ordering::Relaxed)
}

/// The channel's key, made from its password the first time it's asked.
pub fn key(channel: &str) -> Option<Arc<Key>> {
    let password = chat(channel)?.password;
    let mut keys = KEYS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let keys = keys.get_or_insert_with(HashMap::new);
    if let Some((made_from, key)) = keys.get(channel)
        && *made_from == password
    {
        return Some(key.clone());
    }
    let key = Arc::new(derive(&password, channel));
    keys.insert(channel.to_owned(), (password, key.clone()));
    Some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file held by an antivirus as it was first read left every chat
    /// without its password for the whole run: messages went in the clear.
    #[test]
    fn passwords_that_couldnt_be_read_hold_back_messages_in_the_clear() {
        let chat = |password: &str| Chat {
            password: password.into(),
            send: true,
        };
        let start = Instant::now();
        let (mut chats, mut kept) = (None, Kept::Read);
        assert!(!may_miss(kept, false, start));
        assert!(!take_in(&mut chats, &mut kept, None, start));
        assert!(may_miss(kept, false, start));
        // One set meanwhile is known, and stays when the others come.
        chats
            .get_or_insert_with(HashMap::new)
            .insert("2".into(), chat("new"));
        assert!(!may_miss(kept, true, start));
        assert!(!take_in(&mut chats, &mut kept, None, start), "still not");
        let on_disk = HashMap::from([("1".into(), chat("one")), ("2".into(), chat("old"))]);
        assert!(take_in(&mut chats, &mut kept, Some(on_disk), start));
        let read = chats.clone().unwrap();
        assert_eq!((&read["1"], &read["2"]), (&chat("one"), &chat("new")));
        // One written just before they came is still in the clear.
        assert!(may_miss(kept, true, start));
        assert!(!may_miss(kept, true, start + LATE));
        // Read at once, nothing is held back.
        let (mut chats, mut kept) = (None, Kept::Read);
        assert!(!take_in(&mut chats, &mut kept, Some(read), start));
        assert_eq!(kept, Kept::Read);
        assert!(!may_miss(kept, false, start));
    }

    #[test]
    fn a_switch_of_login_lets_go_of_the_passwords_read() {
        let channel = "900000000000000001";
        set(
            channel,
            Some(Chat {
                password: "pw".into(),
                send: true,
            }),
        );
        assert!(chat(channel).is_some());
        let before = version();
        forget();
        assert!(version() != before, "channels render again");
        // Read again from the login's own files, which tests don't keep.
        if !crate::cache::keeps_files() {
            assert!(chat(channel).is_none());
        }
    }

    /// A chat window read the passwords as it opened: one set in the main
    /// window since was unknown there, and its messages went in the clear.
    #[test]
    fn a_chat_told_of_is_known_over_the_ones_read_and_outlives_a_load() {
        let channel = "900000000000000002";
        let new = Chat {
            password: "a new one".into(),
            send: true,
        };
        assert_eq!(chat(channel), None);
        let before = version();
        told(channel, Some(new.clone()));
        assert!(version() != before, "channels render again");
        assert_eq!(chat(channel).as_ref(), Some(&new));
        assert!(!unread(channel));
        // The login's files load after it was told.
        forget();
        assert_eq!(chat(channel).as_ref(), Some(&new));
        // Removed there, it's removed here.
        told(channel, None);
        assert_eq!(chat(channel), None);
        assert!(!unread(channel));
    }

    #[test]
    fn a_message_opens_with_its_password_in_its_channel_only() {
        let key = derive("correct horse", "111");
        let wire = seal(&key, "111", "ciao, è segreto 🔒");
        assert!(is_sealed(&wire));
        assert!(!wire.contains("segreto"));
        assert_eq!(
            open(&key, "111", &wire).as_deref(),
            Some("ciao, è segreto 🔒")
        );
        // Another password, another channel, or a changed message don't open.
        assert_eq!(open(&derive("wrong", "111"), "111", &wire), None);
        assert_eq!(open(&key, "222", &wire), None);
        let mut changed = wire.clone();
        changed.pop();
        changed.push(if wire.ends_with('A') { 'B' } else { 'A' });
        assert_eq!(open(&key, "111", &changed), None);
        // Each message has its own nonce.
        assert_ne!(seal(&key, "111", "same"), seal(&key, "111", "same"));
    }

    #[test]
    fn the_lock_password_is_kept_as_a_salted_hash_that_only_it_matches() {
        let kept = lock_hash("open sesame");
        assert!(!kept.contains("open sesame"));
        assert_ne!(kept, lock_hash("open sesame"), "salted");
        assert!(lock_matches("open sesame", &kept));
        assert!(!lock_matches("open sesame!", &kept));
        assert!(!lock_matches("open sesame", "nonsense"));
        assert!(!lock_matches("open sesame", ""));
    }

    #[test]
    fn the_plain_limit_keeps_the_encrypted_message_within_discords() {
        let key = [7; 32];
        for (limit, widest, text) in [(2000, 1, "a"), (2000, 4, "\u{1F600}"), (4000, 2, "\u{e8}")] {
            let most = plain_limit(limit, widest);
            let wire = seal(&key, "1", &text.repeat(most));
            assert!(wire.chars().count() <= limit, "{limit} {widest}");
        }
    }
}
