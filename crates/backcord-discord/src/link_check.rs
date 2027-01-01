//! Link Check, in Plugins: a message's links followed one redirect at a
//! time, without opening them, to show where they really go: each hop and
//! its status, the last address, whether it's encrypted and its
//! certificate holds, and whether the Discord AntiScam list names it. The
//! requests go through Security's proxy and encrypted DNS
//! (`net::configure`), so the site sees the proxy's address if there is
//! one, and never to this computer or the local network (`safe_fetch.rs`).

use std::{sync::OnceLock, time::Duration};

use reqwest::{Client, Url};

/// The most redirects followed.
pub const MOST_HOPS: usize = 10;
/// The most links of a message checked.
pub const MOST_LINKS: usize = 5;

/// One address on the way, and what it answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hop {
    pub url: String,
    pub status: Option<u16>,
}

/// Where a link went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub hops: Vec<Hop>,
    /// Listed scam domains among them.
    pub scams: Vec<String>,
    /// Warnings for the person, in English for i18n.
    pub warnings: Vec<&'static str>,
    /// Why it stopped, if it didn't reach a page.
    pub failed: Option<&'static str>,
}

fn client() -> Option<&'static Client> {
    static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            crate::safe_fetch::builder(0)
                .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0")
                .timeout(Duration::from_secs(15))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .ok()
        })
        .as_ref()
}

/// The http(s) links in a message's text, each once, at most [`MOST_LINKS`].
pub fn links(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for word in text.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '|')) {
        let mut rest = word;
        while found.len() < MOST_LINKS {
            let lower = rest.to_ascii_lowercase();
            if !(lower.starts_with("https://") || lower.starts_with("http://")) {
                // One in brackets, as [name](address).
                match rest.find(['(', ')', '[', ']']) {
                    Some(at) => rest = &rest[at + 1..],
                    None => break,
                }
                continue;
            }
            let end = end_of(rest);
            let link =
                rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '_', '~', '\'']);
            if Url::parse(link).is_ok() && !found.iter().any(|seen| seen == link) {
                found.push(link.to_owned());
            }
            rest = &rest[end..];
        }
    }
    found
}

/// Where the link `text` starts with ends: at a bracket closed in it that
/// it didn't open.
fn end_of(text: &str) -> usize {
    let (mut round, mut square) = (0_u32, 0_u32);
    for (at, c) in text.char_indices() {
        let open = match c {
            '(' | ')' => &mut round,
            '[' | ']' => &mut square,
            _ => continue,
        };
        match c {
            '(' | '[' => *open += 1,
            _ if *open == 0 => return at,
            _ => *open -= 1,
        }
    }
    text.len()
}

/// What's worth saying of an address by itself.
fn warnings_of(url: &Url) -> Vec<&'static str> {
    let mut warnings = Vec::new();
    if url.scheme() == "http" {
        warnings.push("Not encrypted (http).");
    }
    match url.host() {
        Some(url::Host::Ipv4(_) | url::Host::Ipv6(_)) => {
            warnings.push("Goes to a bare IP address, not a domain.");
        }
        Some(url::Host::Domain(domain))
            if domain.split('.').any(|label| label.starts_with("xn--")) =>
        {
            warnings.push("The domain uses lookalike characters (punycode).");
        }
        _ => {}
    }
    if !url.username().is_empty() {
        warnings.push("The address hides a name before @, a common trick.");
    }
    if rickroll(url) {
        warnings.push("Probably a rickroll: it ends at Never Gonna Give You Up.");
    }
    warnings
}

/// The YouTube videos of Never Gonna Give You Up and its best-known copies.
const RICKROLLS: [&str; 8] = [
    "dQw4w9WgXcQ",
    "oHg5SJYRHA0",
    "xvFZjo5PgG0",
    "iik25wqIuFo",
    "ub82Xb1C8os",
    "j5a0jTc9S10",
    "6_b7RDuLwcI",
    "EE-xtCF3T94",
];

/// AntiRickroll: whether `url` is one of [`RICKROLLS`], however it's
/// written (youtu.be, watch?v=, shorts, embed).
pub fn rickroll(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_start_matches("www.").trim_start_matches("m.");
    if !matches!(
        host,
        "youtube.com" | "youtu.be" | "music.youtube.com" | "youtube-nocookie.com"
    ) {
        return false;
    }
    let from_query = url
        .query_pairs()
        .find(|(name, _)| name == "v")
        .map(|(_, value)| value.into_owned());
    let from_path = url
        .path_segments()
        .and_then(|mut segments| segments.next_back())
        .map(str::to_owned);
    [from_query, from_path]
        .into_iter()
        .flatten()
        .any(|id| RICKROLLS.contains(&id.as_str()))
}

/// Follows `link` a redirect at a time, up to [`MOST_HOPS`].
pub async fn trace(link: &str) -> Report {
    let mut report = Report::default();
    let Ok(mut url) = Url::parse(link) else {
        report.failed = Some("This isn't a link that can be checked.");
        return report;
    };
    let Some(client) = client() else {
        report.failed = Some("BACKCORD couldn't start the check.");
        return report;
    };
    for _ in 0..=MOST_HOPS {
        for warning in warnings_of(&url) {
            if !report.warnings.contains(&warning) {
                report.warnings.push(warning);
            }
        }
        if !crate::safe_fetch::public_url(&url) {
            report.hops.push(Hop {
                url: url.to_string(),
                status: None,
            });
            report.failed = Some(crate::safe_fetch::LOCAL);
            break;
        }
        let mut answer = client.head(url.clone()).send().await;
        if answer
            .as_ref()
            .is_ok_and(|answer| matches!(answer.status().as_u16(), 403 | 405 | 501))
        {
            answer = client.get(url.clone()).send().await;
        }
        let answer = match answer {
            Ok(answer) => answer,
            Err(error) => {
                report.hops.push(Hop {
                    url: url.to_string(),
                    status: None,
                });
                // Its address may have any word in it.
                let error = error.without_url();
                let text = format!("{error:?}").to_ascii_lowercase();
                report.failed = Some(
                    if text.contains("certificate") || text.contains("invalidcert") {
                        "Its certificate isn't valid: the site may not be who it says."
                    } else if error.is_timeout() {
                        "The site didn't answer in time."
                    } else {
                        "The site couldn't be reached."
                    },
                );
                break;
            }
        };
        let status = answer.status();
        report.hops.push(Hop {
            url: url.to_string(),
            status: Some(status.as_u16()),
        });
        if !status.is_redirection() {
            break;
        }
        let Some(next) = answer
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|location| location.to_str().ok())
            .and_then(|location| url.join(location).ok())
        else {
            report.failed = Some("It redirects nowhere.");
            break;
        };
        if report.hops.len() > MOST_HOPS {
            report.failed = Some("Too many redirects.");
            break;
        }
        url = next;
    }
    if report.hops.len() > 2 {
        report.warnings.push("It goes through several redirects.");
    }
    report.scams = crate::scam_links::found(report.hops.iter().map(|hop| hop.url.as_str()));
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rickrolls_are_told_however_written() {
        for link in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ?t=1",
            "https://m.youtube.com/shorts/oHg5SJYRHA0",
        ] {
            assert!(rickroll(&Url::parse(link).unwrap()), "{link}");
        }
        assert!(!rickroll(
            &Url::parse("https://www.youtube.com/watch?v=abcdefghijk").unwrap()
        ));
        assert!(!rickroll(
            &Url::parse("https://example.com/dQw4w9WgXcQ").unwrap()
        ));
    }

    #[test]
    fn links_are_found_once_and_tricks_are_named() {
        assert_eq!(
            links("look (https://a.example/x). and https://a.example/x, http://b.example"),
            ["https://a.example/x", "http://b.example"]
        );
        let url = Url::parse("http://user@xn--pple-43d.com/").unwrap();
        assert_eq!(warnings_of(&url).len(), 3);
        assert!(
            warnings_of(&Url::parse("https://1.2.3.4/").unwrap())
                .contains(&"Goes to a bare IP address, not a domain.")
        );
        assert!(warnings_of(&Url::parse("https://discord.com/").unwrap()).is_empty());
    }

    #[test]
    fn a_links_own_brackets_stay_in_it() {
        let wiki = "https://en.wikipedia.org/wiki/Rust_(programming_language)";
        assert_eq!(links(&format!("see {wiki}, now")), [wiki]);
        assert_eq!(links(&format!("({wiki})")), [wiki]);
        assert_eq!(links("[x](https://a.b/c)"), ["https://a.b/c"]);
        assert_eq!(
            links("[https://a.b/c](https://d.e/f)"),
            ["https://a.b/c", "https://d.e/f"]
        );
    }
}
