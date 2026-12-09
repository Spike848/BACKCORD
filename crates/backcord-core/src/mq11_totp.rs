//! Authenticator (Settings → Plugins): the six- or eight-digit codes of
//! TOTP (RFC 6238) for the keys kept, as an authenticator app on a phone
//! shows them. SHA-1 is written out here, as HOTP (RFC 4226) needs it;
//! SHA-256 and SHA-512 come from `sha2`.

use sha2::Digest;

/// The hash a key's codes are made with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Algorithm {
    #[default]
    Sha1,
    Sha256,
    Sha512,
}

impl Algorithm {
    pub fn name(self) -> &'static str {
        match self {
            Algorithm::Sha1 => "SHA1",
            Algorithm::Sha256 => "SHA256",
            Algorithm::Sha512 => "SHA512",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_uppercase().replace('-', "").as_str() {
            "SHA1" => Some(Algorithm::Sha1),
            "SHA256" => Some(Algorithm::Sha256),
            "SHA512" => Some(Algorithm::Sha512),
            _ => None,
        }
    }
}

/// One key: its name, its secret as Base32, and how its codes are made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub name: String,
    pub secret: String,
    pub algorithm: Algorithm,
    pub digits: u32,
    pub period: u64,
}

impl Key {
    /// A key from a name and what was pasted: a Base32 secret, or an
    /// `otpauth://totp/...` link as a QR code holds it, whose label names
    /// the key when `name` is empty.
    pub fn new(name: &str, pasted: &str) -> Option<Self> {
        let pasted = pasted.trim();
        let mut key = if pasted.to_ascii_lowercase().starts_with("otpauth://") {
            from_link(pasted)?
        } else {
            Key {
                name: String::new(),
                secret: clean_secret(pasted),
                algorithm: Algorithm::Sha1,
                digits: 6,
                period: 30,
            }
        };
        let name = name.trim();
        if !name.is_empty() {
            name.clone_into(&mut key.name);
        }
        if key.name.is_empty() {
            "Key".clone_into(&mut key.name);
        }
        key.name = key.name.replace(['|', '\n', '\r'], " ");
        base32(&key.secret).filter(|bytes| !bytes.is_empty())?;
        Some(key)
    }

    /// Its code at `unix` seconds, and the seconds it stays.
    pub fn code(&self, unix: u64) -> Option<(String, u64)> {
        let secret = base32(&self.secret)?;
        let period = self.period.max(1);
        let code = hotp(&secret, unix / period, self.digits, self.algorithm);
        Some((code, period - unix % period))
    }

    /// As `layout.json` keeps it: one line, its fields apart by `|`.
    pub fn line(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}",
            self.name,
            self.secret,
            self.algorithm.name(),
            self.digits,
            self.period
        )
    }

    fn from_line(line: &str) -> Option<Self> {
        let mut fields = line.split('|');
        let name = fields.next()?.to_owned();
        let secret = clean_secret(fields.next()?);
        let algorithm = fields
            .next()
            .and_then(Algorithm::from_name)
            .unwrap_or_default();
        let digits = fields
            .next()
            .and_then(|digits| digits.parse().ok())
            .unwrap_or(6);
        let period = fields
            .next()
            .and_then(|period| period.parse().ok())
            .unwrap_or(30);
        base32(&secret)?;
        Some(Key {
            name,
            secret,
            algorithm,
            digits: digits.clamp(6, 8),
            period: period.max(1),
        })
    }
}

/// The keys kept, one a line; a line that doesn't read is left out.
pub fn keys(kept: &str) -> Vec<Key> {
    kept.lines().filter_map(Key::from_line).collect()
}

/// The keys as they're kept.
pub fn kept(keys: &[Key]) -> String {
    keys.iter().map(Key::line).collect::<Vec<_>>().join("\n")
}

fn clean_secret(secret: &str) -> String {
    secret
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '=')
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// An `otpauth://totp/Issuer:Name?secret=...&issuer=...` link's key.
fn from_link(link: &str) -> Option<Key> {
    let rest = link.get("otpauth://".len()..)?;
    let (kind, rest) = rest.split_once('/')?;
    if !kind.eq_ignore_ascii_case("totp") {
        return None;
    }
    let (label, query) = rest.split_once('?').unwrap_or((rest, ""));
    let mut key = Key {
        name: decode(label),
        secret: String::new(),
        algorithm: Algorithm::Sha1,
        digits: 6,
        period: 30,
    };
    let mut issuer = String::new();
    for pair in query.split('&') {
        let (field, value) = pair.split_once('=').unwrap_or((pair, ""));
        let value = decode(value);
        match field.to_ascii_lowercase().as_str() {
            "secret" => key.secret = clean_secret(&value),
            "issuer" => issuer = value,
            "algorithm" => key.algorithm = Algorithm::from_name(&value)?,
            "digits" => key.digits = value.parse::<u32>().ok()?.clamp(6, 8),
            "period" => key.period = value.parse::<u64>().ok()?.max(1),
            _ => {}
        }
    }
    if !issuer.is_empty() && !key.name.contains(':') {
        key.name = format!("{issuer}: {}", key.name);
    }
    Some(key)
}

/// Percent-decoding, `+` as a space.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
                match hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                    Some(byte) => {
                        out.push(byte);
                        index += 3;
                        continue;
                    }
                    None => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            byte => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).trim().to_owned()
}

/// RFC 4648 Base32, without padding; `None` for a letter outside it.
pub fn base32(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 5 / 8);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for c in text.chars() {
        let value = match c.to_ascii_uppercase() {
            letter @ 'A'..='Z' => letter as u32 - 'A' as u32,
            digit @ '2'..='7' => digit as u32 - '2' as u32 + 26,
            _ => return None,
        };
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// HOTP's code for `counter`.
pub fn hotp(secret: &[u8], counter: u64, digits: u32, algorithm: Algorithm) -> String {
    let message = counter.to_be_bytes();
    let mac = match algorithm {
        Algorithm::Sha1 => hmac(secret, &message, 64, |data| sha1(data).to_vec()),
        Algorithm::Sha256 => hmac(secret, &message, 64, |data| {
            sha2::Sha256::digest(data).to_vec()
        }),
        Algorithm::Sha512 => hmac(secret, &message, 128, |data| {
            sha2::Sha512::digest(data).to_vec()
        }),
    };
    let offset = usize::from(mac[mac.len() - 1] & 0x0f);
    let truncated = u32::from_be_bytes([
        mac[offset] & 0x7f,
        mac[offset + 1],
        mac[offset + 2],
        mac[offset + 3],
    ]);
    let digits = digits.clamp(6, 8);
    format!(
        "{:0width$}",
        truncated % 10u32.pow(digits),
        width = digits as usize
    )
}

/// HMAC (RFC 2104) over `hash`, whose block is `block` bytes.
fn hmac(key: &[u8], message: &[u8], block: usize, hash: impl Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let mut key = if key.len() > block {
        hash(key)
    } else {
        key.to_vec()
    };
    key.resize(block, 0);
    let mut inner: Vec<u8> = key.iter().map(|byte| byte ^ 0x36).collect();
    inner.extend_from_slice(message);
    let mut outer: Vec<u8> = key.iter().map(|byte| byte ^ 0x5c).collect();
    outer.extend_from_slice(&hash(&inner));
    hash(&outer)
}

/// SHA-1 (FIPS 180-4).
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut state: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let mut padded = data.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_be_bytes());
    for chunk in padded.chunks_exact(64) {
        let mut words = [0u32; 80];
        for (index, word) in chunk.chunks_exact(4).enumerate() {
            words[index] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for index in 16..80 {
            words[index] =
                (words[index - 3] ^ words[index - 8] ^ words[index - 14] ^ words[index - 16])
                    .rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (index, word) in words.iter().enumerate() {
            let (f, k) = match index {
                0..=19 => ((b & c) | (!b & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = next;
        }
        for (held, added) in state.iter_mut().zip([a, b, c, d, e]) {
            *held = held.wrapping_add(added);
        }
    }
    let mut out = [0u8; 20];
    for (index, word) in state.iter().enumerate() {
        out[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        use std::fmt::Write;
        bytes.iter().fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
    }

    #[test]
    fn sha1_matches_the_standard() {
        assert_eq!(
            hex(&sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        let long = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        assert_eq!(hex(&sha1(long)), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
    }

    /// RFC 6238's test vectors.
    #[test]
    fn totp_matches_rfc_6238() {
        let sha1_secret = b"12345678901234567890";
        let sha256_secret = b"12345678901234567890123456789012";
        let sha512_secret = b"1234567890123456789012345678901234567890123456789012345678901234";
        for (time, one, two, five) in [
            (59u64, "94287082", "46119246", "90693936"),
            (1_111_111_109, "07081804", "68084774", "25091201"),
            (2_000_000_000, "69279037", "90698825", "38618901"),
        ] {
            assert_eq!(hotp(sha1_secret, time / 30, 8, Algorithm::Sha1), one);
            assert_eq!(hotp(sha256_secret, time / 30, 8, Algorithm::Sha256), two);
            assert_eq!(hotp(sha512_secret, time / 30, 8, Algorithm::Sha512), five);
        }
    }

    #[test]
    fn keys_read_from_a_secret_or_a_link_and_are_kept() {
        // "12345678901234567890" in Base32.
        let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        let key = Key::new("Mail", &secret.to_lowercase()).expect("a key");
        assert_eq!(key.code(59), Some(("287082".into(), 1)));
        let link = format!(
            "otpauth://totp/Example:alice%40example.com?secret={secret}&issuer=Example&digits=8"
        );
        let linked = Key::new("", &link).expect("a link");
        assert_eq!(linked.name, "Example:alice@example.com");
        assert_eq!(linked.code(59).unwrap().0, "94287082");
        let both = kept(&[key.clone(), linked.clone()]);
        assert_eq!(keys(&both), [key, linked]);
        assert!(Key::new("x", "not base32!").is_none());
        assert!(Key::new("x", "otpauth://hotp/a?secret=AAAA").is_none());
    }
}
