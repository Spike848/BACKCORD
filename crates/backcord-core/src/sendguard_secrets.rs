//! Secret Guard, in Plugins: what in a message about to go looks like a
//! secret. Discord tokens, the keys of well-known services, private keys,
//! card numbers and "password: ..." pairs, plus the patterns the person
//! writes. The window asks before such a message goes, or doesn't send it;
//! here is only the looking, which changes nothing. See "Secret Guard" in
//! docs/client/writing.md.

use std::{ops::Range, sync::LazyLock};

use regex::Regex;

/// A kind of secret, each with its switch in the plug-in's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    DiscordToken,
    ApiKey,
    PrivateKey,
    Card,
    Password,
    /// One of the person's own patterns.
    Custom,
}

impl Kind {
    /// Those with a switch, in the order the settings list them.
    pub const BUILT_IN: [Kind; 5] = [
        Kind::DiscordToken,
        Kind::ApiKey,
        Kind::PrivateKey,
        Kind::Card,
        Kind::Password,
    ];

    /// Its name, in English for the window to translate.
    pub fn name(self) -> &'static str {
        match self {
            Kind::DiscordToken => "Discord tokens",
            Kind::ApiKey => "API keys and access tokens",
            Kind::PrivateKey => "Private keys",
            Kind::Card => "Card numbers",
            Kind::Password => "Passwords",
            Kind::Custom => "Your patterns",
        }
    }
}

/// What to look for.
#[derive(Clone, Debug)]
pub struct Rules {
    /// The built-in kinds looked for.
    pub kinds: Vec<Kind>,
    /// The person's patterns.
    pub custom: Vec<Regex>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            kinds: Kind::BUILT_IN.to_vec(),
            custom: Vec::new(),
        }
    }
}

/// Something found: its kind, what it is in English (such as "GitHub
/// token"), the text with its middle hidden, and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub kind: Kind,
    pub what: &'static str,
    pub masked: String,
    pub at: Range<usize>,
}

/// The most found in one message: the question lists them.
const MOST: usize = 8;

/// The person's patterns as written, one regular expression a line: those
/// that compile, and how many lines don't.
pub fn parse_patterns(written: &str) -> (Vec<Regex>, usize) {
    let mut bad = 0;
    let patterns = written
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter_map(|line| {
            regex::RegexBuilder::new(line)
                .size_limit(1 << 20)
                .build()
                .inspect_err(|_| bad += 1)
                .ok()
        })
        .collect();
    (patterns, bad)
}

struct Pattern {
    kind: Kind,
    what: &'static str,
    regex: Regex,
}

fn pattern(kind: Kind, what: &'static str, regex: &str) -> Pattern {
    Pattern {
        kind,
        what,
        regex: Regex::new(regex).expect("a pattern written here"),
    }
}

/// What a user's or a bot's Discord token is called; its first part is
/// checked beyond the pattern.
const DISCORD_TOKEN: &str = "Discord token";

/// The built-in patterns, the surest first: where two overlap, the first
/// names what's found.
static PATTERNS: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    use Kind::{ApiKey, DiscordToken, PrivateKey};
    vec![
        pattern(
            PrivateKey,
            "Private key",
            r"-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----",
        ),
        pattern(
            DiscordToken,
            "Discord MFA token",
            r"\bmfa\.[A-Za-z0-9_-]{60,}",
        ),
        // The account's id in base64, a timestamp and a signature.
        pattern(
            DiscordToken,
            DISCORD_TOKEN,
            r"\b[MNO][A-Za-z0-9_-]{22,27}\.[A-Za-z0-9_-]{6,7}\.[A-Za-z0-9_-]{27,}",
        ),
        pattern(
            ApiKey,
            "Discord webhook",
            r"https://(?:[a-z]+\.)?discord(?:app)?\.com/api(?:/v\d+)?/webhooks/\d+/[A-Za-z0-9_-]{40,}",
        ),
        pattern(ApiKey, "AWS access key", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b"),
        pattern(
            ApiKey,
            "GitHub token",
            r"\b(?:gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{40,})",
        ),
        pattern(ApiKey, "GitLab token", r"\bglpat-[A-Za-z0-9_-]{20,}"),
        pattern(ApiKey, "Slack token", r"\bxox[abposr]-[A-Za-z0-9-]{10,}"),
        pattern(ApiKey, "Stripe key", r"\b[sr]k_live_[A-Za-z0-9]{16,}"),
        pattern(ApiKey, "Google API key", r"\bAIza[0-9A-Za-z_-]{35}"),
        pattern(
            ApiKey,
            "API key",
            r"\bsk-(?:[A-Za-z0-9]+-)*[A-Za-z0-9_-]{32,}",
        ),
        pattern(
            ApiKey,
            "JSON Web Token",
            r"\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
        ),
    ]
});

/// Digits that may be a card's: 13 to 19, alone or in groups parted by one
/// space or dash.
static CARD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b\d(?:[ -]?\d){12,18}\b").expect("a pattern written here"));

/// A word that names a secret, and what follows its colon or equals sign.
static PASSWORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)\b(?:password|passwd|passphrase|pwd|pass|secret|token|api[ _-]?key|access[ _-]?key|client[ _-]?secret)\s*[:=]\s*["']?([^\s"']{6,})"#,
    )
    .expect("a pattern written here")
});

/// What in `text` looks like a secret, in the order it's written.
pub fn scan(text: &str, rules: &Rules) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    let add = |found: &mut Vec<Found>, kind, what, at: Range<usize>, masked: String| {
        if found.len() < MOST && !found.iter().any(|other| overlap(&other.at, &at)) {
            found.push(Found {
                kind,
                what,
                masked,
                at,
            });
        }
    };
    for regex in &rules.custom {
        for hit in regex.find_iter(text).filter(|hit| !hit.is_empty()) {
            add(
                &mut found,
                Kind::Custom,
                "Your pattern",
                hit.range(),
                mask(hit.as_str()),
            );
        }
    }
    for pattern in PATTERNS
        .iter()
        .filter(|pattern| rules.kinds.contains(&pattern.kind))
    {
        for hit in pattern.regex.find_iter(text) {
            if pattern.what == DISCORD_TOKEN && !token_names_an_account(hit.as_str()) {
                continue;
            }
            add(
                &mut found,
                pattern.kind,
                pattern.what,
                hit.range(),
                mask(hit.as_str()),
            );
        }
    }
    if rules.kinds.contains(&Kind::Card) {
        for hit in CARD.find_iter(text) {
            let digits: Vec<u8> = hit
                .as_str()
                .bytes()
                .filter(u8::is_ascii_digit)
                .map(|digit| digit - b'0')
                .collect();
            if is_card(&digits) {
                let shown: String = digits
                    .iter()
                    .map(|digit| char::from(b'0' + digit))
                    .collect();
                let masked = format!("{} •••• {}", &shown[..4], &shown[shown.len() - 4..]);
                add(&mut found, Kind::Card, "Card number", hit.range(), masked);
            }
        }
    }
    if rules.kinds.contains(&Kind::Password) {
        for hit in PASSWORD.captures_iter(text) {
            let (Some(whole), Some(value)) = (hit.get(0), hit.get(1)) else {
                continue;
            };
            if !looks_made_up(value.as_str()) {
                continue;
            }
            let label = text[whole.start()..value.start()]
                .trim_end_matches(|c: char| c.is_whitespace() || c == '"' || c == '\'');
            let masked = format!("{label} {}", mask_short(value.as_str()));
            add(
                &mut found,
                Kind::Password,
                "Password",
                whole.range(),
                masked,
            );
        }
    }
    found.sort_by_key(|found| found.at.start);
    found
}

fn overlap(one: &Range<usize>, other: &Range<usize>) -> bool {
    one.start < other.end && other.start < one.end
}

/// A secret with its middle hidden: enough of both ends to know it by.
fn mask(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    if chars.len() <= 12 {
        return mask_short(secret);
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}•••{tail}")
}

/// A short secret, or a password: only how it starts.
fn mask_short(secret: &str) -> String {
    let head: String = secret.chars().take(2).collect();
    format!("{head}•••")
}

/// Whether a password's value looks like one rather than a word of the
/// sentence: a digit or a symbol in it, or capitals among small letters.
fn looks_made_up(value: &str) -> bool {
    let value = value.trim_end_matches(['.', ',', '!', '?', ')', ';']);
    value.chars().count() >= 6
        && (value.chars().any(|c| c.is_ascii_digit())
            || value.chars().any(|c| !c.is_alphanumeric())
            || (value.chars().skip(1).any(char::is_uppercase)
                && value.chars().any(char::is_lowercase)))
}

/// Whether a token's first part is an account's id in base64, as a Discord
/// token's is: 17 to 20 digits.
fn token_names_an_account(token: &str) -> bool {
    let Some(decoded) = token.split('.').next().and_then(base64_url) else {
        return false;
    };
    (17..=20).contains(&decoded.len()) && decoded.iter().all(u8::is_ascii_digit)
}

/// Base64 decoded, in either alphabet, without padding.
fn base64_url(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut held) = (0u32, 0u32);
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        held = (held << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from(held >> bits).ok()?);
            held &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Whether `digits` may be a payment card's number: a length and a start
/// one of the card networks issues, and Luhn's check digit. The start
/// keeps out most other long numbers, such as Discord's ids.
fn is_card(digits: &[u8]) -> bool {
    let length = digits.len();
    let starts = |count: usize| {
        digits
            .iter()
            .take(count)
            .fold(0u32, |all, digit| all * 10 + u32::from(*digit))
    };
    let (two, three, four) = (starts(2), starts(3), starts(4));
    let network = match digits.first() {
        // Visa.
        Some(4) => matches!(length, 13 | 16 | 19),
        // Mastercard.
        _ if (51..=55).contains(&two) || (2221..=2720).contains(&four) => length == 16,
        // American Express.
        _ if two == 34 || two == 37 => length == 15,
        // Diners Club.
        _ if two == 36 || two == 38 || (300..=305).contains(&three) => length == 14,
        // Discover, JCB.
        _ if four == 6011 || two == 65 || (644..=649).contains(&three) => length == 16,
        _ if (3528..=3589).contains(&four) => length == 16,
        // UnionPay.
        _ if two == 62 => (16..=19).contains(&length),
        _ => false,
    };
    network && digits.iter().any(|digit| *digit != digits[0]) && luhn(digits)
}

fn luhn(digits: &[u8]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(at, digit)| {
            let digit = u32::from(*digit);
            match at % 2 {
                0 => digit,
                _ if digit > 4 => digit * 2 - 9,
                _ => digit * 2,
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(Kind, &'static str)> {
        scan(text, &Rules::default())
            .into_iter()
            .map(|found| (found.kind, found.what))
            .collect()
    }

    /// A token shaped as Discord's, made up: the id 123456789012345678.
    const TOKEN: &str = "MTIzNDU2Nzg5MDEyMzQ1Njc4.GaBcDe.abcdefghijklmnopqrstuvwxyz0123456789AB";

    #[test]
    fn discord_tokens_are_found_and_masked() {
        let found = scan(&format!("my token is {TOKEN} ok"), &Rules::default());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, Kind::DiscordToken);
        assert_eq!(found[0].masked, "MTIz•••89AB");
        let mfa = format!("mfa.{}", "a1B2".repeat(21));
        assert_eq!(kinds(&mfa), [(Kind::DiscordToken, "Discord MFA token")]);
        // Three dotted words that aren't an id in base64 are no token.
        assert!(
            kinds("Machine-learning-is-a-field.of-work.and-many-other-things-all-told").is_empty()
        );
    }

    #[test]
    fn the_keys_of_known_services_are_found() {
        for (text, what) in [
            ("AKIAIOSFODNN7EXAMPLE", "AWS access key"),
            ("ghp_abcdefghijklmnopqrstuvwxyz0123456789", "GitHub token"),
            (
                "github_pat_11ABCDEFG0abcdefghijkl_mnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789abc",
                "GitHub token",
            ),
            ("xoxb-123456789012-abcdefABCDEF", "Slack token"),
            ("sk_live_abcdefghijklmnopqrstuvwx", "Stripe key"),
            ("AIzaSyA-abcdefghijklmnopqrstuvwxyz01234", "Google API key"),
            (
                "sk-proj-abcdefghijklmnopqrstuvwxyz0123456789ABCD",
                "API key",
            ),
            (
                "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
                "JSON Web Token",
            ),
            ("-----BEGIN OPENSSH PRIVATE KEY-----", "Private key"),
            ("-----BEGIN PRIVATE KEY-----", "Private key"),
        ] {
            let found = kinds(&format!("here: {text}"));
            assert_eq!(found.len(), 1, "{text}: {found:?}");
            assert_eq!(found[0].1, what, "{text}");
        }
        assert!(kinds("the sk-8 ski and a ghp_short one, AKIA too").is_empty());
    }

    #[test]
    fn card_numbers_need_a_network_and_luhn() {
        assert_eq!(
            scan("pay with 4111 1111 1111 1111 please", &Rules::default())[0].masked,
            "4111 •••• 1111"
        );
        assert_eq!(kinds("5500-0000-0000-0004"), [(Kind::Card, "Card number")]);
        assert_eq!(kinds("378282246310005"), [(Kind::Card, "Card number")]);
        // Luhn fails, or no card starts so: a Discord id, a phone number.
        assert!(kinds("4111 1111 1111 1112").is_empty());
        assert!(kinds("<@123456789012345678> and 1234567890123456").is_empty());
        assert!(kinds("call +39 333 123 4567 or 0000000000000000").is_empty());
    }

    #[test]
    fn passwords_are_pairs_with_a_made_up_value() {
        let found = scan("login bob, password: hunter2!", &Rules::default());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, Kind::Password);
        assert_eq!(found[0].masked, "password: hu•••");
        assert_eq!(kinds("PWD=Tr0ub4dor"), [(Kind::Password, "Password")]);
        assert_eq!(
            kinds("api_key = 'abc123def'"),
            [(Kind::Password, "Password")]
        );
        // Talking about passwords isn't giving one.
        assert!(kinds("password: forgot again, sorry").is_empty());
        assert!(kinds("I changed my password yesterday").is_empty());
    }

    #[test]
    fn only_the_kinds_chosen_and_the_patterns_written() {
        let (custom, bad) = parse_patterns("INT-\\d{4}\n\n(unclosed\n");
        assert_eq!((custom.len(), bad), (1, 1));
        let rules = Rules {
            kinds: vec![Kind::Card],
            custom,
        };
        let found = scan(
            "ticket INT-2044, AKIAIOSFODNN7EXAMPLE, 4111111111111111",
            &rules,
        );
        let kinds: Vec<Kind> = found.iter().map(|found| found.kind).collect();
        assert_eq!(kinds, [Kind::Custom, Kind::Card]);
        assert_eq!(found[0].masked, "IN•••");
    }
}
