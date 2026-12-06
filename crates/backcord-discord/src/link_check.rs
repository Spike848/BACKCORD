//! Link Check, in Plugins: a message's links followed one redirect at a
//! time, without opening them, to show where they really go: each hop and
//! its status, the last address, whether it's encrypted and its
//! certificate holds, and whether the Discord AntiScam list names it. The
//! requests go through Security's proxy and encrypted DNS
//! (`net::configure`), so the site sees the proxy's address if there is one.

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
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
            crate::net::configure(Client::builder())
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
    for word in text.split(|c: char| {
        c.is_whitespace() || matches!(c, '<' | '>' | '"' | '(' | ')' | '[' | ']' | '|')
    }) {
        let lower = word.to_ascii_lowercase();
        if !(lower.starts_with("https://") || lower.starts_with("http://")) {
            continue;
        }
        let link = word.trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '_', '~', '\'']);
        if Url::parse(link).is_ok() && !found.iter().any(|seen| seen == link) {
            found.push(link.to_owned());
        }
        if found.len() == MOST_LINKS {
            break;
        }
    }
    found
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
    warnings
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
}
