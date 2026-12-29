//! Pictures kept on disk, in the sizes they show at.

use super::*;

/// Where on Discord's CDN the pictures BACKCORD keeps live.
const PICTURE_PATHS: [&str; 16] = [
    "/assets/",
    "/app-assets/",
    "/app-icons/",
    "/avatars/",
    "/avatar-decoration-presets/",
    "/banners/",
    "/channel-icons/",
    "/clan-badges/",
    "/role-icons/",
    "/splashes/",
    "/embed/avatars/",
    "/guilds/",
    "/icons/",
    "/media/v1/collectibles-shop/",
    "/emojis/",
    "/stickers/",
];
/// The most the favourite GIFs' thumbnails take; the least lately shown go
/// first. A start fetches ahead no further than [`prune`] brings them down to,
/// so it doesn't fetch again what pruning just let go.
pub(super) const GIFS_SIZE: u64 = 200 * 1024 * 1024;
/// Downloads larger than this aren't kept, such as a file being saved.
const LARGEST_PICTURE: usize = 16 * 1024 * 1024;
/// The most bytes of still pictures shown while their files are written; past
/// it one waits for its file, so a slow disk doesn't fill the memory.
const MOST_WRITING: usize = 8 * 1024 * 1024;

/// Where BACKCORD kept the public pictures before [`media`].
pub(super) fn pictures() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-pictures"))
}

/// Where BACKCORD kept the media proxy's previews before [`media`].
pub(super) fn previews() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-previews"))
}

pub(super) fn media() -> Option<Arc<media::Media>> {
    lock(&MEDIA).clone()
}

/// What the kept pictures and previews take on disk; the files kept by
/// BACKCORD before, not moved yet, apart.
pub fn media_usage() -> MediaUsage {
    media().map(|media| media.usage()).unwrap_or_default()
}

/// What kinds of pictures are kept, reading each one's start: slow, so never
/// on the window's thread.
pub fn media_kinds() -> MediaKinds {
    media().map(|media| media.kinds()).unwrap_or_default()
}

/// The bytes the kept pictures and previews may take together.
pub fn media_budget() -> u64 {
    media().map_or(DEFAULT_MEDIA_BUDGET, |media| media.budget())
}

/// Lets the kept pictures and previews take `bytes` from now on, pruning
/// them on a thread of their own if they take more; the next start keeps
/// it. It writes to disk.
pub fn set_media_budget(bytes: u64) {
    if let Some(media) = media() {
        media.set_budget(bytes);
    }
}

/// Deletes every picture and preview kept, at once from the index and on a
/// thread of its own from the disk. They download again as they show.
pub fn clear_media() -> media::Clearing {
    media().map(|media| media.clear()).unwrap_or_default()
}

/// Where the picture at `url` goes, if it's one BACKCORD keeps: plain when
/// it's public on Discord's CDN, else encrypted; and where BACKCORD kept it
/// before [`media`]. The media proxy signs its addresses for a while; the
/// signature isn't part of the key, so a picture signed again is found.
fn picture_address(url: &str) -> Option<(media::Address, Option<PathBuf>)> {
    let (host, path) = url.split_once("://")?.1.split_once('/')?;
    let path = format!("/{path}");
    // The test server stands in for the media proxy.
    let proxied = host == "media.discordapp.net"
        || host.starts_with("images-ext-") && host.ends_with(".discordapp.net")
        || crate::client::test_server().is_some_and(|server| url.starts_with(server));
    let public = PICTURE_PATHS.iter().any(|kept| path.starts_with(kept));
    if !public && !proxied {
        return None;
    }
    let unsigned = unsigned(url);
    let legacy = if public { pictures() } else { previews() };
    let legacy = legacy.map(|folder| folder.join(hash(&unsigned)));
    Some((media::Address::of(&unsigned, !public), legacy))
}

/// The file kept for the picture at `url`, or one that serves it.
fn find(url: &str) -> Option<(Arc<media::Media>, media::Found)> {
    let (address, legacy) = picture_address(url)?;
    let media = media()?;
    let found = media.find(address, legacy.as_deref())?;
    Some((media, found))
}

/// Whether the picture at `url` is kept on disk, without reading it: what a
/// prefetch checks before asking for one again. One whose file is being
/// written counts. It looks at the disk for one the index lacks, so never
/// on the window's thread for a list of them.
pub fn picture_is_kept(url: &str) -> bool {
    being_written(url).is_some() || find(url).is_some()
}

/// The picture at `url`, while its file is written.
pub(super) fn being_written(url: &str) -> Option<Arc<Vec<u8>>> {
    lock(&WRITING).get(&unsigned(url)).cloned()
}

/// A picture kept on disk: plain, or encrypted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeptPicture {
    Plain(PathBuf),
    Sealed(PathBuf),
}

impl KeptPicture {
    pub(super) fn file(&self) -> &Path {
        match self {
            Self::Plain(file) | Self::Sealed(file) => file,
        }
    }

    /// How long the picture is, without its encryption.
    pub fn length(&self) -> Option<u64> {
        let size = std::fs::metadata(self.file()).ok()?.len();
        match self {
            Self::Plain(_) => Some(size),
            Self::Sealed(_) => sealed::length(size),
        }
    }

    /// The picture, read as it's needed, from wherever it seeks.
    pub fn open(&self) -> std::io::Result<KeptReader> {
        Ok(match self {
            Self::Plain(file) => KeptReader::Plain(std::fs::File::open(file)?),
            Self::Sealed(file) => KeptReader::Sealed(open_sealed(file)?),
        })
    }

    /// The whole picture.
    pub(super) fn read(&self) -> std::io::Result<Vec<u8>> {
        match self {
            Self::Plain(file) => std::fs::read(file),
            Self::Sealed(file) => {
                let mut opening = open_sealed(file)?;
                let mut data = Vec::with_capacity(opening.length() as usize);
                opening.read_to_end(&mut data)?;
                Ok(data)
            }
        }
    }

    /// Keeps `data` as the picture. Without a key, an encrypted one isn't.
    pub(super) fn write(&self, data: &[u8]) -> anyhow::Result<()> {
        match self {
            Self::Plain(file) => write_bytes(file, data),
            Self::Sealed(file) => {
                write_sealed_with(file, false, |sealing| Ok(sealing.write_all(data)?))
            }
        }
    }
}

/// A kept picture as it's read.
pub enum KeptReader {
    Plain(std::fs::File),
    Sealed(sealed::Opening<std::fs::File>),
}

impl KeptReader {
    /// How long the picture is, without its encryption.
    pub fn length(&self) -> Option<u64> {
        match self {
            Self::Plain(file) => file.metadata().ok().map(|kept| kept.len()),
            Self::Sealed(opening) => Some(opening.length()),
        }
    }
}

impl Read for KeptReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(file) => file.read(out),
            Self::Sealed(opening) => opening.read(out),
        }
    }
}

impl Seek for KeptReader {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        match self {
            Self::Plain(file) => file.seek(to),
            Self::Sealed(opening) => opening.seek(to),
        }
    }
}

/// `url` without the media proxy's signature: its `ex`, `is` and `hm`.
fn unsigned(url: &str) -> String {
    let Some((address, query)) = url.split_once('?') else {
        return url.to_owned();
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            !["ex=", "is=", "hm="]
                .iter()
                .any(|signed| pair.starts_with(signed))
        })
        .collect();
    if kept.is_empty() {
        address.to_owned()
    } else {
        format!("{address}?{}", kept.join("&"))
    }
}

/// The picture at `url`, if it was kept.
pub(crate) async fn picture(url: &str) -> Option<Vec<u8>> {
    // Looked for before the disk: it leaves here only once it's there.
    if let Some(data) = being_written(url) {
        return Some(Vec::clone(&data));
    }
    let (media, found) = find(url).or_else(|| find(&as_png(url)?))?;
    tokio::task::spawn_blocking(move || {
        let read = KeptPicture::from(&found).read();
        if read.is_err() {
            media::place::failed(&media);
        }
        let data = read.ok()?;
        // Shown lately, so pruning keeps it longer.
        media.shown(&found);
        Some(data)
    })
    .await
    .ok()?
}

/// The picture at `url` as it's kept, if it is: for an avatar, icon or
/// banner asked for as WebP, the PNG kept before BACKCORD asked for WebP
/// will do, so updating doesn't download every picture again.
pub fn kept_picture(url: &str) -> Option<KeptPicture> {
    let (_, found) = find(url).or_else(|| find(&as_png(url)?))?;
    Some(KeptPicture::from(&found))
}

impl From<&media::Found> for KeptPicture {
    fn from(found: &media::Found) -> Self {
        if found.sealed {
            Self::Sealed(found.file.clone())
        } else {
            Self::Plain(found.file.clone())
        }
    }
}

/// A WebP avatar's, icon's or banner's address as the PNG BACKCORD asked
/// for until 1.6.3.
fn as_png(url: &str) -> Option<String> {
    let (path, query) = url.split_once(".webp?")?;
    let kinds = [
        "/avatars/",
        "/icons/",
        "/banners/",
        "/splashes/",
        "/role-icons/",
        "/channel-icons/",
        "/app-icons/",
    ];
    (path.starts_with(crate::ready::cdn()) && kinds.iter().any(|kind| path.contains(kind)))
        .then(|| format!("{path}.png?{query}"))
}

/// Whether `data` is surely a picture that doesn't move: a JPEG, or a WebP or
/// PNG that says so. Anything else may play from its file once it's kept.
fn is_still(data: &[u8]) -> bool {
    if data.starts_with(&[0xff, 0xd8, 0xff]) {
        return true;
    }
    if data.starts_with(b"RIFF") && data.get(8..12) == Some(&b"WEBP"[..]) {
        return match data.get(12..16) {
            Some(b"VP8 " | b"VP8L") => true,
            // Its flags, with one for an animation.
            Some(b"VP8X") => data.get(20).is_some_and(|flags| flags & 2 == 0),
            _ => false,
        };
    }
    let Some(mut chunks) = data.strip_prefix(b"\x89PNG\r\n\x1a\n") else {
        return false;
    };
    // An animated PNG says so before its first picture.
    while let Some((length, rest)) = chunks.split_first_chunk::<4>() {
        match rest.get(..4) {
            Some(b"IDAT") => return true,
            Some(b"acTL") | None => return false,
            Some(_) => {}
        }
        // Past its name, what it holds and its checksum.
        let Some(next) = (u32::from_be_bytes(*length) as usize)
            .checked_add(8)
            .and_then(|end| rest.get(end..))
        else {
            return false;
        };
        chunks = next;
    }
    false
}

/// A still picture's place in [`WRITING`], which it leaves when dropped:
/// written, failed, or never begun as BACKCORD closes.
struct Writing(String);

impl Drop for Writing {
    fn drop(&mut self) {
        lock(&WRITING).remove(&self.0);
    }
}

/// Writes `data` as the picture at `address`, and has the index know it.
fn write_picture(
    media: &Arc<media::Media>,
    address: media::Address,
    data: &[u8],
) -> anyhow::Result<()> {
    let bytes = data.len() as u64;
    // An encrypted one, before there's a login or without a key: it
    // can't be written, so the index mustn't take it for kept.
    let Some(file) = media
        .place(address, bytes)
        .filter(|_| !address.sealed() || current_key().is_some())
    else {
        return Ok(());
    };
    let kept = if address.sealed() {
        KeptPicture::Sealed(file)
    } else {
        KeptPicture::Plain(file)
    };
    kept.write(data)?;
    media.kept(address, bytes);
    Ok(())
}

/// Keeps the picture downloaded from `url`, if it's one BACKCORD keeps, and
/// gives it back; none only when keeping it panicked. A still picture comes
/// back at once, its file written meanwhile; one that may move waits for the
/// file, which its frames are read from.
pub(crate) async fn keep_picture(url: &str, data: Vec<u8>) -> Option<Vec<u8>> {
    let address = picture_address(url)
        .filter(|_| data.len() <= LARGEST_PICTURE)
        .map(|(address, _)| address);
    let (Some(address), Some(media)) = (address, media()) else {
        return Some(data);
    };
    if is_still(&data) {
        let name = unsigned(url);
        let begun = {
            let mut writing = lock(&WRITING);
            // Downloaded twice at once: the first is being written.
            if writing.contains_key(&name) {
                return Some(data);
            }
            let held: usize = writing.values().map(|data| data.len()).sum();
            (held + data.len() <= MOST_WRITING).then(|| {
                let copy = Arc::new(data.clone());
                writing.insert(name.clone(), copy.clone());
                (Writing(name), copy)
            })
        };
        if let Some((place, copy)) = begun {
            tokio::task::spawn_blocking(move || {
                // Leaves once the index has the file, not before.
                let _place = place;
                if let Err(error) = write_picture(&media, address, &copy) {
                    tracing::warn!(%error, "could not keep a Discord picture");
                    media::place::failed(&media);
                }
            });
            return Some(data);
        }
    }
    let (data, written) = tokio::task::spawn_blocking(move || {
        let written = write_picture(&media, address, &data);
        if written.is_err() {
            media::place::failed(&media);
        }
        (data, written)
    })
    .await
    .ok()?;
    if let Err(error) = written {
        tracing::warn!(%error, "could not keep a Discord picture");
    }
    Some(data)
}

pub(super) fn touch(file: &Path) {
    if let Ok(kept) = std::fs::File::options().write(true).open(file) {
        let _ = kept.set_modified(std::time::SystemTime::now());
    }
}

/// Deletes the least lately used files until those left take under three
/// quarters of `size` and number under three quarters of `count`, once
/// they pass either.
pub(super) fn prune(directory: &Path, size: u64, count: usize) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let mut kept: Vec<_> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let metadata = entry.metadata().ok()?;
            Some((metadata.modified().ok()?, metadata.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = kept.iter().map(|(_, length, _)| length).sum();
    let mut left = kept.len();
    if total <= size && left <= count {
        return;
    }
    kept.sort();
    for (_, length, path) in kept {
        if total <= size / 4 * 3 && left <= count.saturating_mul(3) / 4 {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= length;
            left -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webp_pictures_fall_back_to_the_png_kept_before() {
        let cdn = crate::ready::cdn();
        assert_eq!(
            as_png(&format!("{cdn}/avatars/1/abc.webp?size=128")),
            Some(format!("{cdn}/avatars/1/abc.png?size=128"))
        );
        assert_eq!(as_png(&format!("{cdn}/emojis/1.webp?size=48")), None);
        assert_eq!(
            as_png("https://media.discordapp.net/x/avatars/a.webp?size=1"),
            None
        );
    }

    #[test]
    fn only_pictures_that_surely_hold_still_skip_waiting_for_their_file() {
        let webp = |kind: &[u8], flags: u8| {
            [&b"RIFF\0\0\0\0WEBP"[..], kind, &[10, 0, 0, 0, flags]].concat()
        };
        let png = |chunks: &[&[u8]]| {
            let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
            for kind in chunks {
                file.extend([0, 0, 0, 2]);
                file.extend(*kind);
                file.extend([0; 6]);
            }
            file
        };
        assert!(is_still(b"\xff\xd8\xff\xe0"));
        assert!(is_still(&webp(b"VP8 ", 0)) && is_still(&webp(b"VP8L", 0)));
        assert!(is_still(&webp(b"VP8X", 0x10)) && !is_still(&webp(b"VP8X", 0x12)));
        assert!(is_still(&png(&[b"IHDR", b"IDAT"])));
        assert!(!is_still(&png(&[b"IHDR", b"acTL", b"IDAT"])));
        assert!(!is_still(&png(&[b"IHDR"])));
        assert!(!is_still(b"GIF89a") && !is_still(b"") && !is_still(b"{}"));
    }

    #[test]
    fn prunes_the_least_lately_used_files() {
        let directory =
            std::env::temp_dir().join(format!("backcord-discord-pictures-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let now = std::time::SystemTime::now();
        for (index, name) in ["a", "b", "c", "d", "e"].iter().enumerate() {
            let file = directory.join(name);
            std::fs::write(&file, [0; 100]).unwrap();
            std::fs::File::options()
                .write(true)
                .open(&file)
                .unwrap()
                .set_modified(now - Duration::from_secs(100 - index as u64 * 10))
                .unwrap();
        }
        let left = || {
            let mut left: Vec<_> = std::fs::read_dir(&directory)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            left.sort();
            left
        };
        // Over 480 bytes, down to 360: the two oldest go.
        prune(&directory, 480, usize::MAX);
        assert_eq!(left(), ["c", "d", "e"]);
        // Over 2 files, down to 1.
        prune(&directory, u64::MAX, 2);
        assert_eq!(left(), ["e"]);
        std::fs::remove_dir_all(&directory).unwrap();
    }
}
