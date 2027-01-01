//! Invisible Chat, as Vencord's and Equicord's: a secret message hidden
//! in an ordinary one with characters that take no room, in StegCloak's
//! format (github.com/KuroLabs/stegcloak), so either client reads what
//! the other hid. The secret, with a zero-width space after it to tell a
//! right password, is packed as LZUTF8, its bytes inverted, encrypted with
//! AES-256-CTR under a key PBKDF2-SHA512 makes of the password and a
//! random salt (10000 rounds), written two bits a character with four
//! zero-width characters, the two most repeated pairs folded into the
//! other two, and put before a word of the cover message.

use aes::cipher::{KeyIvInit, StreamCipher};
use hmac::Mac;

/// StegCloak's characters: the four for two bits each, then the two that
/// stand for a doubled one.
pub const ZWC: [char; 6] = [
    '\u{200c}', '\u{200d}', '\u{2061}', '\u{2062}', '\u{2063}', '\u{2064}',
];
/// What Vencord puts after the secret: a right password finds it there.
const MARK: char = '\u{200b}';
/// The password Vencord offers unless one's chosen.
pub const DEFAULT_PASSWORD: &str = "password";

type Aes256Ctr = ctr::Ctr128BE<aes::Aes256>;

/// The key and counter PBKDF2 makes of `password` and `salt`.
fn key_iv(password: &str, salt: &[u8]) -> ([u8; 32], [u8; 16]) {
    let mut both = [0u8; 48];
    pbkdf2::pbkdf2_hmac::<sha2::Sha512>(password.as_bytes(), salt, 10_000, &mut both);
    let mut iv = [0u8; 16];
    let mut key = [0u8; 32];
    iv.copy_from_slice(&both[..16]);
    key.copy_from_slice(&both[16..]);
    (key, iv)
}

fn ctr(key: &[u8; 32], iv: &[u8; 16], data: &mut [u8]) {
    Aes256Ctr::new(key.into(), iv.into()).apply_keystream(data);
}

/// Hides `secret` in `cover` (two words at least) under `password`, as
/// Vencord's Invisible Chat does; with no cover, the hidden characters
/// alone, after a space. `salt` and `word` (which word they go before) are
/// random but for tests.
pub fn hide(secret: &str, password: &str, cover: Option<&str>) -> Result<String, &'static str> {
    let mut salt = [0u8; 8];
    getrandom(&mut salt);
    let words = cover.map_or(1, |cover| cover.split(' ').count());
    let word = usize::from(salt[0]) % (words / 2).max(1);
    hide_with(secret, password, cover, salt, word)
}

fn getrandom(bytes: &mut [u8]) {
    use rand::RngCore;
    rand::rng().fill_bytes(bytes);
}

/// How many of the messages hidden lately are remembered.
const MOST_MADE: usize = 20;

/// The hidden characters made lately, which Security's Invisible Characters
/// leaves in what's sent.
fn made() -> std::sync::MutexGuard<'static, Vec<String>> {
    static MADE: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    MADE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether `text` holds a message this BACKCORD hid.
pub fn hid(text: &str) -> bool {
    made().iter().any(|hidden| text.contains(hidden.as_str()))
}

/// [`hide`], with its salt and word chosen.
pub fn hide_with(
    secret: &str,
    password: &str,
    cover: Option<&str>,
    salt: [u8; 8],
    word: usize,
) -> Result<String, &'static str> {
    if secret.is_empty() {
        return Err("Write the secret message first.");
    }
    if let Some(cover) = cover
        && cover
            .trim()
            .split(' ')
            .filter(|word| !word.is_empty())
            .count()
            < 2
    {
        return Err("The cover message needs two words at least.");
    }
    let mut data = lzutf8_compress(format!("{secret}{MARK}").as_bytes());
    for byte in &mut data {
        *byte = !*byte;
    }
    let (key, iv) = key_iv(password, &salt);
    ctr(&key, &iv, &mut data);
    let mut payload = salt.to_vec();
    payload.extend(data);
    // The flag: encrypted, without an HMAC.
    let mut stream = vec![ZWC[1]];
    for byte in payload {
        for shift in [6, 4, 2, 0] {
            stream.push(ZWC[usize::from((byte >> shift) & 3)]);
        }
    }
    let hidden = shrink(&stream);
    let mut made = made();
    if made.len() == MOST_MADE {
        made.remove(0);
    }
    made.push(hidden.clone());
    drop(made);
    Ok(match cover {
        Some(cover) => {
            let mut words: Vec<String> = cover.split(' ').map(str::to_owned).collect();
            let at = (word + 1).min(words.len() - 1);
            words[at] = format!("{hidden}{}", words[at]);
            words.join(" ")
        }
        // Vencord's own reader drops the last character of a word that's
        // all hidden: the mark after it keeps the stream whole.
        None => format!(" {hidden}{MARK}"),
    })
}

/// The pairs StegCloak folds a doubled character into, by the flag.
const PAIRS: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];

/// Folds the two characters most often doubled into `ZWC[4]` and `ZWC[5]`,
/// after a flag that says which.
fn shrink(stream: &[char]) -> String {
    let mut doubled = [0usize; 4];
    let mut at = 0;
    while at + 1 < stream.len() {
        if stream[at] == stream[at + 1]
            && let Some(index) = ZWC[..4].iter().position(|zwc| *zwc == stream[at])
        {
            doubled[index] += 1;
            at += 2;
        } else {
            at += 1;
        }
    }
    let mut ranked = [0usize, 1, 2, 3];
    ranked.sort_by_key(|index| std::cmp::Reverse(doubled[*index]));
    let (a, b) = (ranked[0].min(ranked[1]), ranked[0].max(ranked[1]));
    let flag = PAIRS.iter().position(|pair| *pair == (a, b)).unwrap_or(0);
    let text: String = stream.iter().collect();
    let b2 = format!("{0}{0}", ZWC[b]);
    let a2 = format!("{0}{0}", ZWC[a]);
    let folded = text
        .replace(&b2, &ZWC[5].to_string())
        .replace(&a2, &ZWC[4].to_string());
    format!("{}{folded}", ZWC[flag])
}

/// The hidden characters in `text`: those a word starts with, the last
/// such word's.
fn detach(text: &str) -> Option<String> {
    let mut found = None;
    for word in text.split(' ') {
        if word.chars().any(|c| ZWC.contains(&c)) {
            let run: String = word.chars().take_while(|c| ZWC.contains(c)).collect();
            // A joined emoji has one inside, and hides nothing.
            if !run.is_empty() {
                found = Some(run);
            }
        }
    }
    found
}

/// Whether `text` seems to hide a message, as Vencord tells: a hidden
/// character after a space, before one or alone, then not a mark.
pub fn detected(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    chars.windows(2).enumerate().any(|(at, pair)| {
        let starts = (pair[0] == ' ' && pair[1] == '\u{200c}')
            || (pair[0] == '\u{200d}' && pair[1] == ' ')
            || ('\u{2060}'..='\u{2064}').contains(&pair[0]);
        let next = if ('\u{2060}'..='\u{2064}').contains(&pair[0]) {
            Some(pair[1])
        } else {
            chars.get(at + 2).copied()
        };
        starts && next.is_some_and(|next| next != MARK)
    })
}

/// The message hidden in `text` under `password`: Some only when it opens
/// with this password (Vencord's mark found, or the HMAC right), without
/// the mark.
pub fn reveal(text: &str, password: &str) -> Option<String> {
    let hidden = detach(text)?;
    let mut chars = hidden.chars();
    let first = chars.next()?;
    let flag = ZWC.iter().position(|zwc| *zwc == first)?;
    let (a, b) = *PAIRS.get(flag)?;
    let rest: String = chars.collect();
    let stream: String = rest
        .replace(ZWC[5], &format!("{0}{0}", ZWC[b]))
        .replace(ZWC[4], &format!("{0}{0}", ZWC[a]));
    let mut chars = stream.chars();
    let first = chars.next()?;
    let kind = ZWC[..3].iter().position(|zwc| *zwc == first)?;
    let bits: Vec<u8> = chars
        .map(|c| ZWC[..4].iter().position(|zwc| *zwc == c).map(|at| at as u8))
        .collect::<Option<_>>()?;
    let bytes: Vec<u8> = bits
        .chunks(4)
        .map(|four| four.iter().fold(0u8, |byte, two| (byte << 2) | two))
        .collect();
    let (encrypted, integrity) = match kind {
        0 => (true, true),
        1 => (true, false),
        _ => (false, false),
    };
    let mut data = if encrypted {
        let salt = bytes.get(..8)?;
        let (key, iv) = key_iv(password, salt);
        let (hmac, mut secret) = if integrity {
            (Some(bytes.get(8..40)?), bytes.get(40..)?.to_vec())
        } else {
            (None, bytes.get(8..)?.to_vec())
        };
        ctr(&key, &iv, &mut secret);
        if let Some(hmac) = hmac {
            let mut check = <hmac::Hmac<sha2::Sha256> as Mac>::new_from_slice(&key).ok()?;
            check.update(&secret);
            check.verify_slice(hmac).ok()?;
        }
        secret
    } else {
        bytes
    };
    for byte in &mut data {
        *byte = !*byte;
    }
    let text = String::from_utf8(lzutf8_decompress(&data)?).ok()?;
    match text.strip_suffix(MARK) {
        Some(secret) => Some(secret.to_owned()),
        // StegCloak's own messages carry no mark: only an HMAC proves them.
        None if integrity || !encrypted => Some(text),
        None => None,
    }
}

/// The first password of `passwords` (apart by commas) that opens `text`,
/// and what it hides.
pub fn reveal_any(text: &str, passwords: &str) -> Option<(String, String)> {
    passwords
        .split(',')
        .map(str::trim)
        .filter(|password| !password.is_empty())
        .find_map(|password| reveal(text, password).map(|secret| (password.to_owned(), secret)))
}

/// LZUTF8's packing: runs of 4 to 31 bytes seen before, up to 32767 back,
/// as two or three bytes no UTF-8 text has; the rest as it is.
pub fn lzutf8_compress(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut at = 0;
    while at < input.len() {
        let mut best = (0usize, 0usize);
        if at + 4 <= input.len() {
            let start = at.saturating_sub(32_767);
            for from in start..at {
                let mut length = 0;
                while length < 31
                    && at + length < input.len()
                    && input[from + length] == input[at + length]
                {
                    length += 1;
                }
                let distance = at - from;
                // A near one costs a byte less: it wins a tie.
                if length >= 4 && (length > best.0 || (length == best.0 && distance < 128)) {
                    best = (length, distance);
                }
            }
        }
        let (length, distance) = best;
        if length >= 4 {
            if distance < 128 {
                out.push(0xc0 | length as u8);
                out.push(distance as u8);
            } else {
                out.push(0xe0 | length as u8);
                out.push((distance >> 8) as u8);
                out.push((distance & 0xff) as u8);
            }
            at += length;
        } else {
            out.push(input[at]);
            at += 1;
        }
    }
    out
}

/// LZUTF8's unpacking; none for a pointer before the start.
pub fn lzutf8_decompress(input: &[u8]) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(input.len() * 2);
    let mut at = 0;
    while at < input.len() {
        let byte = input[at];
        let pointer = match byte >> 5 {
            6 if input.get(at + 1).is_some_and(|next| next >> 7 == 0) => {
                Some((usize::from(input[at + 1]), 2))
            }
            7 if input.get(at + 1).is_some_and(|next| next >> 7 == 0) && at + 2 < input.len() => {
                Some((
                    (usize::from(input[at + 1]) << 8) | usize::from(input[at + 2]),
                    3,
                ))
            }
            _ => None,
        };
        match pointer {
            Some((distance, size)) => {
                if distance == 0 || distance > out.len() {
                    return None;
                }
                for _ in 0..usize::from(byte & 31) {
                    out.push(out[out.len() - distance]);
                }
                at += size;
            }
            None => {
                out.push(byte);
                at += 1;
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        use std::fmt::Write as _;
        bytes.iter().fold(String::new(), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
    }

    #[test]
    fn its_ciphers_are_the_standard_ones() {
        // RFC 6070's form for PBKDF2-HMAC-SHA512, one round.
        let mut out = [0u8; 64];
        pbkdf2::pbkdf2_hmac::<sha2::Sha512>(b"password", b"salt", 1, &mut out);
        assert_eq!(
            hex(&out),
            "867f70cf1ade02cff3752599a3a53dc4af34c7a669815ae5d513554e1c8cf252c02d470a285a0501bad999bfe943c08f050235d7d68b1da55e63f73b60a57fce"
        );
        // NIST SP 800-38A, F.5.5: AES-256-CTR, as Node's aes-256-ctr counts.
        let key: [u8; 32] = [
            0x60, 0x3d, 0xeb, 0x10, 0x15, 0xca, 0x71, 0xbe, 0x2b, 0x73, 0xae, 0xf0, 0x85, 0x7d,
            0x77, 0x81, 0x1f, 0x35, 0x2c, 0x07, 0x3b, 0x61, 0x08, 0xd7, 0x2d, 0x98, 0x10, 0xa3,
            0x09, 0x14, 0xdf, 0xf4,
        ];
        let iv: [u8; 16] = [
            0xf0, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xfb, 0xfc, 0xfd,
            0xfe, 0xff,
        ];
        let mut block = [
            0x6b, 0xc1, 0xbe, 0xe2, 0x2e, 0x40, 0x9f, 0x96, 0xe9, 0x3d, 0x7e, 0x11, 0x73, 0x93,
            0x17, 0x2a, 0xae, 0x2d, 0x8a, 0x57, 0x1e, 0x03, 0xac, 0x9c, 0x9e, 0xb7, 0x6f, 0xac,
            0x45, 0xaf, 0x8e, 0x51,
        ];
        ctr(&key, &iv, &mut block);
        assert_eq!(
            hex(&block),
            "601ec313775789a5b7a7f504bbf3d228f443e3ca4d62b59aca84e990cacaf5c5"
        );
    }

    #[test]
    fn lzutf8_packs_repeats_and_unpacks_them() {
        let text = "ciao ciao ciao ciao, è così così così".as_bytes();
        let packed = lzutf8_compress(text);
        assert!(packed.len() < text.len());
        assert_eq!(lzutf8_decompress(&packed).unwrap(), text);
        // A hand-made stream: "abcd" then a pointer 4 back, 8 long.
        assert_eq!(
            lzutf8_decompress(&[b'a', b'b', b'c', b'd', 0xc8, 4]).unwrap(),
            b"abcdabcdabcd"
        );
        // A far pointer, three bytes, and plain UTF-8 left as it is.
        let mut far = vec![b'x'; 200];
        far.extend([0xe4, 0, 200]);
        assert_eq!(lzutf8_decompress(&far).unwrap().len(), 204);
        assert_eq!(
            lzutf8_decompress("é漢".as_bytes()).unwrap(),
            "é漢".as_bytes()
        );
        assert_eq!(lzutf8_decompress(&[0xc4, 9]), None);
    }

    #[test]
    fn a_hidden_message_reads_back_with_its_password_only() {
        let sent = hide_with(
            "meet at 9, bring the cake 🎂",
            "hunter2",
            Some("nice weather today"),
            [1, 2, 3, 4, 5, 6, 7, 8],
            0,
        )
        .unwrap();
        // What shows is the cover, the hidden characters before its second word.
        let shown: String = sent.chars().filter(|c| !ZWC.contains(c)).collect();
        assert_eq!(shown, "nice weather today");
        assert!(sent.starts_with(&format!("nice {}", sent.chars().nth(5).unwrap())));
        assert!(detected(&sent));
        assert_eq!(
            reveal(&sent, "hunter2").as_deref(),
            Some("meet at 9, bring the cake 🎂")
        );
        assert_eq!(reveal(&sent, "password"), None);
        assert_eq!(
            reveal_any(&sent, "password, hunter2"),
            Some((
                "hunter2".to_owned(),
                "meet at 9, bring the cake 🎂".to_owned()
            ))
        );
    }

    #[test]
    fn with_no_cover_only_the_hidden_characters_go() {
        let sent = hide_with("x", DEFAULT_PASSWORD, None, [9; 8], 0).unwrap();
        assert!(sent.starts_with(' '));
        assert!(sent.chars().skip(1).all(|c| ZWC.contains(&c) || c == MARK));
        assert!(detected(&sent));
        assert_eq!(reveal(&sent, DEFAULT_PASSWORD).as_deref(), Some("x"));
        assert!(hide("x", "p", Some("one")).is_err());
        assert!(hide("", "p", Some("one two")).is_err());
        let random = hide(
            "long secret long secret long secret",
            "p",
            Some("a b c d e f"),
        )
        .unwrap();
        assert_eq!(
            reveal(&random, "p").as_deref(),
            Some("long secret long secret long secret")
        );
    }

    #[test]
    fn stegcloaks_layout_is_kept() {
        // The stream starts with the fold's flag, then the encrypted flag
        // ZWC[1] (or a fold of it), and every character is one of six.
        let sent = hide_with("a", "p", Some("x y"), [0; 8], 0).unwrap();
        let hidden = detach(&sent).unwrap();
        assert!(hidden.chars().all(|c| ZWC.contains(&c)));
        assert!(ZWC[..PAIRS.len()].contains(&hidden.chars().next().unwrap()));
        // The salt, 8 bytes, the secret and its mark, 4 bytes, 4 characters
        // each before folding.
        let unfolded = hidden
            .chars()
            .skip(1)
            .filter(|c| ZWC[..4].contains(c))
            .count()
            + 2 * hidden
                .chars()
                .skip(1)
                .filter(|c| ZWC[4..].contains(c))
                .count();
        assert_eq!(unfolded, 1 + 12 * 4);
        assert!(!detected("just words, nothing hidden"));
        assert!(!detected("a \u{200c}\u{200b}"));
    }

    #[test]
    fn a_joined_emoji_in_the_cover_hides_nothing() {
        let cover = "hello my friend \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
        let text = hide_with("at six", "key", Some(cover), [7; 8], 0).unwrap();
        assert_eq!(reveal(&text, "key").as_deref(), Some("at six"));
    }
}
