//! Link Scams, in Settings › Security: the domains the Discord AntiScam
//! project lists as scams (https://github.com/Discord-AntiScam/scam-links),
//! read from its public list, kept on disk and read again after
//! [`FRESH`]. Asked without any login, through the proxy and encrypted DNS
//! when they're set. Held as one block of text and the sorted starts of its
//! lines, so its ~37,000 domains take about the list's own size.

use std::{
    path::PathBuf,
    sync::{
        Arc, OnceLock, RwLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, SystemTime},
};

/// The list, one domain a line.
const SOURCE: &str = "https://raw.githubusercontent.com/Discord-AntiScam/scam-links/main/list.txt";
/// How long the copy on disk is used before it's read again.
const FRESH: Duration = Duration::from_secs(12 * 60 * 60);
/// The most the list may be, so a wrong answer can't fill the memory.
const MOST: usize = 16 * 1024 * 1024;

static FILE: OnceLock<PathBuf> = OnceLock::new();
static DOMAINS: RwLock<Option<Arc<Domains>>> = RwLock::new(None);
/// Counts the lists taken in, so channels render their messages again.
static VERSION: AtomicU32 = AtomicU32::new(0);
/// A load is going on or done.
static STARTED: AtomicBool = AtomicBool::new(false);

/// Keeps the list in `path` across restarts.
pub fn keep_in(path: PathBuf) {
    let _ = FILE.set(path);
}

/// The domains, sorted, in one block of text.
struct Domains {
    text: String,
    /// Where each domain starts in [`Self::text`], in its sorted order;
    /// each ends at a newline.
    starts: Vec<u32>,
}

impl Domains {
    fn new(list: &str) -> Self {
        let mut lines: Vec<String> = list
            .lines()
            .map(|line| {
                let line = line.trim().to_ascii_lowercase();
                line.strip_prefix("www.").map(str::to_owned).unwrap_or(line)
            })
            .filter(|line| !line.is_empty() && !line.starts_with('#') && line.contains('.'))
            .collect();
        lines.sort_unstable();
        lines.dedup();
        let mut text = String::with_capacity(lines.iter().map(|line| line.len() + 1).sum());
        let mut starts = Vec::with_capacity(lines.len());
        for line in lines {
            starts.push(u32::try_from(text.len()).unwrap_or(u32::MAX));
            text.push_str(&line);
            text.push('\n');
        }
        Self { text, starts }
    }

    fn line(&self, start: u32) -> &str {
        let rest = self.text.get(start as usize..).unwrap_or_default();
        rest.split('\n').next().unwrap_or_default()
    }

    fn contains(&self, domain: &str) -> bool {
        self.starts
            .binary_search_by(|start| self.line(*start).cmp(domain))
            .is_ok()
    }
}

/// Starts reading the list, from disk and then from the web when the copy
/// is old or missing, once; it goes on beside everything else.
pub fn start() {
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("scam-links".into())
        .spawn(|| {
            let kept = FILE.get().and_then(|path| {
                let age = std::fs::metadata(path)
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|modified| SystemTime::now().duration_since(modified).ok());
                std::fs::read_to_string(path).ok().map(|list| (list, age))
            });
            let stale = match &kept {
                Some((list, age)) => {
                    take(list);
                    age.is_none_or(|age| age > FRESH)
                }
                None => true,
            };
            if !stale {
                return;
            }
            // Turned on before the window says how BACKCORD connects.
            crate::net::wait_released();
            // On from the start, it can fetch before any other request has
            // chosen rustls' provider.
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let fetched = match runtime {
                Ok(runtime) => runtime.block_on(fetch()),
                Err(error) => Err(error.into()),
            };
            match fetched {
                Ok(list) => {
                    take(&list);
                    if let Some(path) = FILE.get()
                        && let Err(error) = crate::cache::write_bytes(path, list.as_bytes())
                    {
                        tracing::warn!(%error, "could not keep the scam links");
                    }
                }
                Err(error) => {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "could not read the scam links"
                    );
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not start reading the scam links");
        STARTED.store(false, Ordering::Relaxed);
    }
}

async fn fetch() -> anyhow::Result<String> {
    use anyhow::Context;
    let client = crate::net::configure(reqwest::Client::builder())
        .user_agent("BACKCORD")
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(60))
        // Also where a redirect leads, so nobody on the way changes the list.
        .https_only(true)
        .build()?;
    let mut answer = client
        .get(SOURCE)
        .send()
        .await
        .context("GitHub didn't answer")?
        .error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = answer.chunk().await? {
        anyhow::ensure!(bytes.len() + chunk.len() <= MOST, "the list is too big");
        bytes.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn take(list: &str) {
    let domains = Domains::new(list);
    tracing::info!(domains = domains.starts.len(), "scam links");
    *DOMAINS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::new(domains));
    VERSION.fetch_add(1, Ordering::Relaxed);
}

/// Counts the lists taken in: messages rendered before the last show
/// none of its domains.
pub fn version() -> u32 {
    VERSION.load(Ordering::Relaxed)
}

/// The listed scam domains the links in `texts` go to, each once, in
/// the order they come.
pub fn found<'a>(texts: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let Some(domains) = DOMAINS
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
    else {
        return Vec::new();
    };
    let mut found: Vec<String> = Vec::new();
    for text in texts {
        for host in hosts(text) {
            if let Some(listed) = listed(&domains, &host)
                && !found.contains(&listed)
            {
                found.push(listed);
            }
        }
    }
    found
}

/// `host` or the domain it's under, the first that's listed.
fn listed(domains: &Domains, host: &str) -> Option<String> {
    let mut rest = host;
    loop {
        if domains.contains(rest) {
            return Some(rest.to_owned());
        }
        let (_, parent) = rest.split_once('.')?;
        // A bare top-level domain is never one.
        if !parent.contains('.') {
            return None;
        }
        rest = parent;
    }
}

/// The hosts of the web links in `text`, lowercased, without `www.`.
fn hosts(text: &str) -> impl Iterator<Item = String> + '_ {
    let lower = text.to_ascii_lowercase();
    let mut at = 0;
    let mut hosts = Vec::new();
    while let Some(found) = lower[at..].find("http") {
        let begin = at + found;
        at = begin + 4;
        let link: String = text[begin..]
            .chars()
            .take_while(|character| {
                !character.is_whitespace()
                    && !matches!(
                        character,
                        '<' | '>' | '"' | '\'' | '|' | '(' | ')' | '[' | ']'
                    )
            })
            .collect();
        // Bytes, not characters: a character past `http` may be several
        // bytes long, and a slice inside it would panic.
        let bytes = link.as_bytes();
        if !(bytes.len() > 8
            && (bytes[..8].eq_ignore_ascii_case(b"https://")
                || bytes[..7].eq_ignore_ascii_case(b"http://")))
        {
            continue;
        }
        if let Ok(url) = url::Url::parse(&link)
            && let Some(host) = url.host_str()
        {
            // `scam.example.` is the same site, written whole.
            let host = host.trim_end_matches('.').trim_start_matches("www.");
            hosts.push(host.to_ascii_lowercase());
        }
    }
    hosts.into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listed_domain_and_those_under_it_are_found_in_links() {
        let domains = Domains::new("# comment\nscam.example\nWWW.Free-Nitro.test\n\nother.test\n");
        assert!(domains.contains("scam.example"));
        assert!(domains.contains("free-nitro.test"));
        assert!(!domains.contains("example"));
        assert_eq!(
            listed(&domains, "gift.scam.example").as_deref(),
            Some("scam.example")
        );
        assert_eq!(listed(&domains, "notscam.example"), None);
        let hosts: Vec<String> = hosts(
            "see https://www.Free-Nitro.test/claim and (http://a.scam.example) or scam.example, not httpx://x.y",
        )
        .collect();
        assert_eq!(hosts, ["free-nitro.test", "a.scam.example"]);
    }

    #[test]
    fn a_dot_after_the_site_doesnt_hide_it() {
        let hosts: Vec<String> = hosts("https://www.scam.example./claim").collect();
        assert_eq!(hosts, ["scam.example"]);
    }

    #[test]
    fn text_with_wide_characters_after_http_reads_no_link() {
        // "é" and "€" put a character's middle at bytes 7 and 8.
        assert_eq!(hosts("httpé€ and httpé").count(), 0);
        assert_eq!(
            hosts("é€ https://scam.example/é").collect::<Vec<_>>(),
            ["scam.example"]
        );
    }
}
