//! The link a video or sound downloads from. Discord signs its attachments'
//! links for about a day: one in a message loaded before that, as in BACKCORD left
//! open overnight, is renewed once when it has run out, so what it names still
//! plays, and so are the previews of a channel's pictures, together
//! ([`fresh`]).

use std::{
    collections::HashMap,
    ops::Deref,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::Result;
use backcord_discord::{
    api::{FilePart, Refused},
    service::Discord,
};
use futures_util::Stream;
use tokio::sync::oneshot;

/// A file's link while it plays. Its clones share what it's renewed to.
#[derive(Clone)]
pub(super) struct Link {
    discord: Discord,
    now: Arc<Mutex<Now>>,
}

#[derive(Clone)]
struct Now {
    url: String,
    /// It was renewed, or that was tried: once is enough.
    renewed: bool,
}

impl Link {
    pub(super) fn new(discord: Discord, url: String) -> Self {
        Self {
            discord,
            now: Arc::new(Mutex::new(Now {
                url,
                renewed: false,
            })),
        }
    }

    fn now(&self) -> Now {
        self.now
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Asks for the file's bytes from `from`, up to `to` when given.
    pub(super) async fn part(
        &self,
        from: u64,
        to: Option<u64>,
    ) -> Result<
        FilePart<
            impl Stream<Item = Result<impl Deref<Target = [u8]> + Send + use<>>> + Send + Unpin + use<>,
        >,
    > {
        let mut now = self.now();
        if !now.renewed && ran_out(&now.url, SystemTime::now()) {
            now = self.renew(&now.url).await;
        }
        // One loop, so both answers are of one type.
        loop {
            let answer = self
                .discord
                .download_part(&now.url, from, to, super::MAX_PLAYED_BYTES)
                .await;
            let gone = answer
                .as_ref()
                .is_err_and(|error| error.downcast_ref::<Refused>().is_some_and(Refused::gone));
            if !gone || now.renewed || ends(&now.url).is_none() {
                return answer;
            }
            now = self.renew(&now.url).await;
        }
    }

    /// Asks Discord for the link anew; when it gives none, the old one stays.
    async fn renew(&self, url: &str) -> Now {
        let url = fresh(&self.discord, url)
            .await
            .unwrap_or_else(|| url.to_owned());
        let now = Now { url, renewed: true };
        *self
            .now
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = now.clone();
        now
    }
}

/// Downloads the file at `url` whole, as [`Discord::download_now`] does; an
/// attachment's link that Discord answers is gone, as one that ran out is, is
/// renewed once.
pub(super) async fn download_now(discord: &Discord, url: &str, limit: usize) -> Result<Vec<u8>> {
    let answer = discord.download_now(url, limit).await;
    let other = renewed(discord, url, answer.as_ref().err()).await;
    match other {
        Some(url) => discord.download_now(&url, limit).await,
        None => answer,
    }
}

/// Downloads the file at `url` into a new one at `path` as it arrives, its
/// link renewed as [`download_now`] does.
pub(super) async fn download_into(
    discord: &Discord,
    url: &str,
    path: &Path,
    limit: u64,
) -> Result<()> {
    let answer = fill(discord, url, path, limit).await;
    let other = renewed(discord, url, answer.as_ref().err()).await;
    match other {
        Some(url) => fill(discord, &url, path, limit).await,
        None => answer,
    }
}

/// Downloads the file at `url` into a new one at `path`.
async fn fill(discord: &Discord, url: &str, path: &Path, limit: u64) -> Result<()> {
    let mut file = std::fs::File::create(path)?;
    discord.download_into(url, &mut file, limit).await?;
    Ok(())
}

/// A new link for the attachment at `url`, whose download failed with
/// `error`: none when it wasn't for being gone, or Discord gives no other.
async fn renewed(discord: &Discord, url: &str, error: Option<&anyhow::Error>) -> Option<String> {
    let gone = error?.downcast_ref::<Refused>().is_some_and(Refused::gone);
    if !gone || ends(url).is_none() {
        return None;
    }
    fresh(discord, url).await
}

/// How long links that ran out gather before Discord is asked for them
/// together: those of the pictures that came on screen at once.
const TOGETHER: Duration = Duration::from_millis(40);
/// The most links Discord signs anew in one request.
const MOST_TOGETHER: usize = 50;
/// The most signatures kept, before the oldest are forgotten with the rest.
const SIGNATURES: usize = 512;

/// The signatures Discord gave anew, by the file's address without one: its
/// preview's link and its own take the same.
static SIGNED: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);

/// A link to sign anew, and who waits for it.
type Asked = (String, oneshot::Sender<Option<String>>);

/// The links gathering for the next request.
#[derive(Default)]
struct Gathering {
    asked: Vec<Asked>,
    /// A task sends them.
    sending: bool,
}

static GATHERING: LazyLock<Mutex<Gathering>> = LazyLock::new(Mutex::default);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The attachment's link or its preview's at `url`, signed anew: none when
/// Discord gives no other signature.
pub(super) async fn fresh(discord: &Discord, url: &str) -> Option<String> {
    let old = signature(url)?;
    let file = file_of(url)?;
    let known = lock(&SIGNED).get(&file).cloned();
    let known = known
        .filter(|known| *known != old && !ran_out(&format!("{file}?{known}"), SystemTime::now()));
    let new = match known {
        Some(known) => known,
        None => {
            let renewed = ask(discord, format!("{file}?{old}")).await?;
            let new = signature(&renewed)?;
            let mut signed = lock(&SIGNED);
            if signed.len() >= SIGNATURES {
                signed.clear();
            }
            signed.insert(file, new.clone());
            new
        }
    };
    (new != old).then(|| signed_with(url, &new))
}

/// Asks Discord for `link` signed anew, with the others asked for about now.
async fn ask(discord: &Discord, link: String) -> Option<String> {
    let (answer, answered) = oneshot::channel();
    let first = {
        let mut gathering = lock(&GATHERING);
        gathering.asked.push((link, answer));
        !std::mem::replace(&mut gathering.sending, true)
    };
    if first {
        tokio::spawn(send_gathered(discord.clone(), Sending { done: false }));
    }
    answered.await.ok().flatten()
}

/// Has the links gathered so far go unanswered, rather than wait for ever,
/// should the task that sends them be dropped before it's done.
struct Sending {
    done: bool,
}

impl Drop for Sending {
    fn drop(&mut self) {
        if !self.done {
            *lock(&GATHERING) = Gathering::default();
        }
    }
}

/// Sends the links gathered, some at a time, until none is left.
async fn send_gathered(discord: Discord, mut sending: Sending) {
    loop {
        tokio::time::sleep(TOGETHER).await;
        let asked: Vec<Asked> = {
            let mut gathering = lock(&GATHERING);
            let count = gathering.asked.len().min(MOST_TOGETHER);
            if count == 0 {
                gathering.sending = false;
                sending.done = true;
                return;
            }
            gathering.asked.drain(..count).collect()
        };
        let mut links: Vec<String> = asked.iter().map(|(link, _)| link.clone()).collect();
        links.sort_unstable();
        links.dedup();
        let renewed = discord
            .renew_attachments(&links)
            .await
            .unwrap_or_else(|error| {
                tracing::debug!(error = format!("{error:#}"), "links weren't renewed");
                Vec::new()
            });
        for (link, answer) in asked {
            let new = renewed
                .iter()
                .find(|(original, _)| file_of(original) == file_of(&link))
                .map(|(_, new)| new.clone());
            // Its row may have left the view meanwhile.
            answer.send(new).ok();
        }
    }
}

/// A link's file, without its query: a preview's is the file it shows.
fn file_of(url: &str) -> Option<String> {
    const PROXY: &str = "https://media.discordapp.net/";
    let (file, _) = url.split_once('?')?;
    Some(match file.strip_prefix(PROXY) {
        Some(path) => format!("https://cdn.discordapp.com/{path}"),
        None => file.to_owned(),
    })
}

/// Whether a part of a link's query is of its signature.
fn signs(pair: &str) -> bool {
    ["ex=", "is=", "hm="]
        .iter()
        .any(|name| pair.starts_with(name))
}

/// A signed attachment link's signature: its `ex`, `is` and `hm`.
fn signature(url: &str) -> Option<String> {
    ends(url)?;
    let (_, query) = url.split_once('?')?;
    let parts: Vec<&str> = query.split('&').filter(|pair| signs(pair)).collect();
    (parts.len() == 3).then(|| parts.join("&"))
}

/// The link at `url` with `signature` in its own's place, the rest of its
/// query (a preview's size and format) as it was.
fn signed_with(url: &str, signature: &str) -> String {
    let (file, query) = url.split_once('?').unwrap_or((url, ""));
    let mut signed = format!("{file}?{signature}");
    for pair in query.split('&') {
        if !pair.is_empty() && !signs(pair) {
            signed.push('&');
            signed.push_str(pair);
        }
    }
    signed
}

/// Whether the attachment's link at `url` ran out by now.
pub(crate) fn has_run_out(url: &str) -> bool {
    ran_out(url, SystemTime::now())
}

/// Where a file saved at `path` is written until it's whole: beside it, under
/// a name no other file has.
pub(super) fn partial(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.part", backcord_discord::message::nonce()));
    path.with_file_name(name)
}

/// Writes `data` at `path` whole or not at all: a full disk leaves the file
/// that was there as it was. What it writes came from Discord, so it's
/// marked as from the internet.
pub(super) async fn write_whole(path: &Path, data: Vec<u8>) -> std::io::Result<()> {
    let partial = partial(path);
    let written = async {
        tokio::fs::write(&partial, data).await?;
        crate::saved_files::mark(&partial);
        tokio::fs::rename(&partial, path).await
    }
    .await;
    if written.is_err() {
        let _ = tokio::fs::remove_file(&partial).await;
    }
    written
}

/// When an attachment's link runs out, in Unix seconds: its `ex`, in hex. None
/// for a link that isn't signed.
fn ends(url: &str) -> Option<u64> {
    let (path, query) = url.split_once('?')?;
    if !path.contains("/attachments/") {
        return None;
    }
    let ends = query.split('&').find_map(|pair| pair.strip_prefix("ex="))?;
    u64::from_str_radix(ends, 16).ok()
}

fn ran_out(url: &str, now: SystemTime) -> bool {
    let now = now
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    ends(url).is_some_and(|ends| ends <= now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_previews_link_takes_its_files_new_signature() {
        let preview = "https://media.discordapp.net/attachments/1/2/a.png?ex=1&is=2&hm=3&=&format=webp&width=550";
        assert_eq!(signature(preview).as_deref(), Some("ex=1&is=2&hm=3"));
        assert_eq!(
            file_of(preview).as_deref(),
            Some("https://cdn.discordapp.com/attachments/1/2/a.png")
        );
        assert_eq!(
            signed_with(preview, "ex=7&is=8&hm=9"),
            "https://media.discordapp.net/attachments/1/2/a.png?ex=7&is=8&hm=9&=&format=webp&width=550"
        );
        // One that isn't signed, or isn't an attachment's, stays as it is.
        assert_eq!(
            signature("https://cdn.discordapp.com/attachments/1/2/a.png"),
            None
        );
        assert_eq!(
            signature("https://cdn.discordapp.com/avatars/1/a.png?ex=1&is=2&hm=3"),
            None
        );
    }

    #[tokio::test]
    async fn a_file_is_written_whole_or_left_as_it_was() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("notes.txt");
        write_whole(&path, b"first".to_vec()).await.unwrap();
        write_whole(&path, b"second".to_vec()).await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        // A folder is where the file goes: nothing is left beside it.
        let taken = folder.path().join("taken");
        std::fs::create_dir(&taken).unwrap();
        std::fs::write(taken.join("kept"), "kept").unwrap();
        assert!(write_whole(&taken, b"x".to_vec()).await.is_err());
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 2);
    }

    #[test]
    fn a_signed_link_runs_out_when_it_says() {
        let link = "https://cdn.discordapp.com/attachments/1/2/a.mp4?ex=6000&is=5000&hm=ab&";
        assert_eq!(ends(link), Some(0x6000));
        let at = |seconds| UNIX_EPOCH + Duration::from_secs(seconds);
        assert!(!ran_out(link, at(0x5fff)));
        assert!(ran_out(link, at(0x6000)));
        for unsigned in [
            "https://cdn.discordapp.com/attachments/1/2/a.mp4",
            "https://media.discordapp.net/external/x/a.mp4?ex=1",
            "https://cdn.discordapp.com/attachments/1/2/a.mp4?ex=later",
        ] {
            assert!(!ran_out(unsigned, at(u64::from(u32::MAX))), "{unsigned}");
        }
    }
}
