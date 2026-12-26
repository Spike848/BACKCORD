//! Favourite GIFs, sticker packs, profile frames and effects, and the shop's
//! catalog, so each shows at once.

use super::*;

pub(super) fn favorite_gifs_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-favorite-gifs.json"))
}

/// The favourite GIFs kept for this login. It reads the disk, so the async
/// side calls it off its threads.
pub fn favorite_gifs() -> Option<Vec<crate::gifs::Favorite>> {
    // As Discord's settings carry them: see [`crate::gifs::write_favorites`].
    let settings: String = read_sealed(&favorite_gifs_file()?, "the saved favourite GIFs")?;
    crate::gifs::read_favorites(&settings)
}

/// How many pictures this login has kept, for telling a start that has never
/// shown one from one whose cache was filled before. Until the index is
/// read, the files in the small tier and those kept before.
pub fn pictures_kept() -> usize {
    match media() {
        Some(media) if media.ready() => media.usage().files as usize,
        _ => [
            file().map(|file| file.with_file_name("discord-media").join("small")),
            pictures(),
        ]
        .into_iter()
        .flatten()
        .map(|folder| kept_in(&folder))
        .sum(),
    }
}

/// The files `folder` holds, which is none that isn't there.
fn kept_in(folder: &std::path::Path) -> usize {
    std::fs::read_dir(folder)
        .map(|entries| entries.filter_map(Result::ok).count())
        .unwrap_or(0)
}

/// Keeps the favourite GIFs for this login, as [`favorite_gifs`] reads them.
pub fn keep_favorite_gifs(favorites: &[crate::gifs::Favorite]) {
    let Some(file) = favorite_gifs_file() else {
        return;
    };
    if let Err(error) = write_sealed(&file, &crate::gifs::write_favorites(favorites)) {
        tracing::warn!(%error, "could not save the favourite GIFs");
    }
}

pub(super) fn gifs() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-gifs"))
}

pub(super) fn gif_home() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-gif-home"))
}

pub(super) fn gif_home_answer_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-gif-home.json"))
}

/// How long the home Discord answered is shown before it is asked for again:
/// its terms are trending ones, which move daily.
pub const GIF_HOME_FRESH: u64 = 24 * 60 * 60 * 1000;

/// The GIF picker's home as Discord last answered it: its terms with their first
/// GIF, the Trending GIFs tile's GIF, and when the answer came.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KeptHome {
    /// When Discord's answer came, in Unix milliseconds.
    pub fetched: u64,
    pub terms: Vec<KeptTerm>,
    pub preview: Option<KeptHomeGif>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KeptTerm {
    pub name: String,
    pub src: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KeptHomeGif {
    pub id: Option<String>,
    pub url: String,
    pub src: String,
    pub gif_src: String,
    pub width: u32,
    pub height: u32,
}

/// The home Discord last answered, read from the disk.
pub fn gif_home_answer() -> Option<KeptHome> {
    read_home(&gif_home_answer_file()?)
}

/// [`gif_home_answer`] in the file given, which a test can give it.
fn read_home(file: &std::path::Path) -> Option<KeptHome> {
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

/// Keeps the home Discord just answered, stamped with the time, so a start
/// within [`GIF_HOME_FRESH`] shows it without asking again.
pub fn keep_gif_home_answer(home: &KeptHome) {
    let Some(file) = gif_home_answer_file() else {
        return;
    };
    write_home(&file, home);
}

/// [`keep_gif_home_answer`] into the file given, which a test can give it.
fn write_home(file: &std::path::Path, home: &KeptHome) {
    let Ok(text) = serde_json::to_vec(home) else {
        return;
    };
    if let Err(error) = write_bytes(file, &text) {
        tracing::warn!(%error, "could not keep the GIF picker's home");
    }
}

/// Whether an answer that came at `fetched` is still worth showing.
pub fn gif_home_is_fresh(fetched: u64) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_millis() as u64)
        .unwrap_or_default();
    now.saturating_sub(fetched) < GIF_HOME_FRESH
}

/// Where the thumbnail of the favourite GIF whose picture is at `url` is
/// kept, and where its picture downloads to first.
fn gif_file(url: &str) -> Option<PathBuf> {
    Some(gifs()?.join(hash(url)))
}

/// The thumbnail kept of the favourite GIF whose picture is at `url`.
pub fn kept_gif(url: &str) -> Option<PathBuf> {
    let file = gif_file(url).filter(|file| file.is_file())?;
    // Shown now, so pruning keeps it longer.
    touch(&file);
    Some(file)
}

/// Whether a thumbnail is kept of the favourite GIF whose picture is at `url`,
/// without counting as showing it.
pub fn has_gif(url: &str) -> bool {
    gif_file(url).is_some_and(|file| file.is_file())
}

/// Remembers that a start shouldn't ask for the favourite GIF at `url` again,
/// being too large to fetch ahead or gone: asking at every start would cost a
/// request each. A tile still asks when it shows.
pub fn skip_gif_ahead(url: &str) {
    if let Some(file) = gif_file(url) {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        let _ = open_in_folder(&options, &file.with_extension("skip"));
    }
}

/// Whether [`skip_gif_ahead`] remembers the favourite GIF at `url`.
pub fn gif_ahead_skipped(url: &str) -> bool {
    gif_file(url).is_some_and(|file| file.with_extension("skip").is_file())
}

/// How many more bytes a start may fetch ahead into `discord-gifs/`.
pub fn gif_room() -> u64 {
    let Some(directory) = gifs() else { return 0 };
    let mut used = 0;
    for_each_file(&directory, |file| {
        used += std::fs::metadata(file).map_or(0, |metadata| metadata.len());
    });
    (GIFS_SIZE / 4 * 3).saturating_sub(used)
}

/// Runs `each` on the files in `directory`.
pub(super) fn for_each_file(directory: &Path, mut each: impl FnMut(&Path)) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        each(&entry.path());
    }
}

pub(super) fn is_gif_download(file: &Path) -> bool {
    file.extension()
        .is_some_and(|extension| extension == "download")
}

/// The home's picture kept for the GIF at `url`, which a tile reads.
pub fn kept_gif_home(url: &str) -> Option<PathBuf> {
    let file = gif_home()?.join(hash(url));
    file.is_file().then_some(file)
}

/// Keeps the home's picture at `url`, downloaded to `from`, as it came, for
/// its tile to animate from.
pub fn keep_gif_home(url: &str, from: &Path) -> Option<PathBuf> {
    let file = gif_home()?.join(hash(url));
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).ok()?;
    }
    match std::fs::rename(from, &file) {
        Ok(()) => Some(file),
        Err(error) => {
            tracing::warn!(%error, "could not keep one of the home's GIFs");
            None
        }
    }
}

/// Keeps the home's pictures of exactly the GIFs at `urls`: the home is what it
/// shows now, so a picture it no longer offers goes.
pub fn retain_gif_home(urls: &[String]) {
    if let Some(directory) = gif_home() {
        retain_gifs_in(&directory, urls);
    }
}

/// Keeps thumbnails of no GIFs but the favourites at `urls`: one of a GIF
/// nobody favourites any more goes, whatever room is left.
pub fn retain_gif_thumbnails(urls: &[String]) {
    if let Some(directory) = gifs() {
        retain_gifs_in(&directory, urls);
    }
}

/// Deletes the pictures in `directory` of GIFs other than those at `urls`,
/// though not a download, which may be in progress.
fn retain_gifs_in(directory: &Path, urls: &[String]) {
    let keep: std::collections::HashSet<PathBuf> =
        urls.iter().map(|url| directory.join(hash(url))).collect();
    for_each_file(directory, |file| {
        if !keep.contains(&file.with_extension("")) && !is_gif_download(file) {
            let _ = std::fs::remove_file(file);
        }
    });
}

/// A new file to download the picture at `url` into, before it becomes the
/// favourite's thumbnail or makes one. It's this download's alone: two of one
/// GIF at once don't write over each other.
pub fn gif_download(url: &str) -> Option<(PathBuf, std::fs::File)> {
    static DOWNLOADS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let number = DOWNLOADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file = gif_file(url)?.with_extension(format!("{number}.download"));
    std::fs::create_dir_all(file.parent()?).ok()?;
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let opened = options.open(&file).ok()?;
    Some((file, opened))
}

/// Keeps `thumbnail` as the favourite's at `url`: a file to move there, as a
/// download from [`gif_download`] is, or bytes to write.
pub fn keep_gif(url: &str, thumbnail: KeptGif<'_>) -> Option<PathBuf> {
    let file = gif_file(url)?;
    let kept = match thumbnail {
        KeptGif::File(from) => std::fs::rename(from, &file).map_err(anyhow::Error::from),
        KeptGif::Bytes(data) => write_bytes(&file, data),
    };
    match kept {
        Ok(()) => Some(file),
        Err(error) => {
            tracing::warn!(%error, "could not keep a favourite GIF's thumbnail");
            None
        }
    }
}

/// A favourite GIF's thumbnail to keep.
pub enum KeptGif<'a> {
    File(&'a Path),
    Bytes(&'a [u8]),
}

pub(super) fn profile_frames_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-profile-frames.json"))
}

/// How long the shop's list of profile frames is used before it is asked
/// again: it changes when Discord sells new ones.
pub const PROFILE_FRAMES_FRESH: u64 = 24 * 60 * 60 * 1000;

/// The profile frames the shop described, by SKU (none for a SKU that
/// isn't a frame), and when the shop's list last came.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct KeptFrames {
    /// When the shop's list came, in Unix milliseconds; 0 for never.
    pub fetched: u64,
    pub frames: std::collections::HashMap<String, Option<Vec<crate::profile::FrameLayer>>>,
}

/// The profile frames kept. It reads the disk, so the async side calls it
/// off its threads.
pub fn profile_frames() -> Option<KeptFrames> {
    read_frames(&profile_frames_file()?)
}

/// [`profile_frames`] from `file`, which a test can give it.
fn read_frames(file: &Path) -> Option<KeptFrames> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// Keeps the profile frames, for the next start.
pub fn keep_profile_frames(kept: &KeptFrames) {
    let Some(file) = profile_frames_file() else {
        return;
    };
    write_frames(&file, kept);
}

/// [`keep_profile_frames`] into `file`, which a test can give it.
fn write_frames(file: &Path, kept: &KeptFrames) {
    let Ok(text) = serde_json::to_vec(kept) else {
        return;
    };
    if let Err(error) = write_bytes(file, &text) {
        tracing::warn!(%error, "could not keep the profile frames");
    }
}

/// Whether the shop's list that came at `fetched` is still worth using
/// without asking again.
pub fn profile_frames_are_fresh(fetched: u64) -> bool {
    now().saturating_sub(fetched) < PROFILE_FRAMES_FRESH
}

pub(super) fn profile_effects_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-profile-effects.json"))
}

/// The profile effect the shop's catalog sold as `sku`, as it was kept: the
/// file holds every effect, read only for one not shown lately. It reads
/// the disk, so the async side calls it off its threads.
pub fn profile_effect(sku: &str) -> Option<crate::profile_effect::Kept> {
    read_effect(&profile_effects_file()?, sku)
}

/// Whether the catalog's profile effects are kept, as they are once it came.
pub fn profile_effects_kept() -> bool {
    profile_effects_file().is_some_and(|file| file.is_file())
}

/// [`profile_effect`] from `file`, which a test can give it.
fn read_effect(file: &Path, sku: &str) -> Option<crate::profile_effect::Kept> {
    let mut effects: std::collections::HashMap<String, crate::profile_effect::Kept> =
        serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    effects.remove(sku)
}

/// Keeps the catalog's profile effects, for the next ones shown.
pub fn keep_profile_effects(effects: &[(String, crate::profile_effect::Kept)]) {
    let Some(file) = profile_effects_file() else {
        return;
    };
    write_effects(&file, effects);
}

/// [`keep_profile_effects`] into `file`, which a test can give it.
fn write_effects(file: &Path, effects: &[(String, crate::profile_effect::Kept)]) {
    let by_sku: std::collections::BTreeMap<&str, &crate::profile_effect::Kept> = effects
        .iter()
        .map(|(sku, effect)| (sku.as_str(), effect))
        .collect();
    let Ok(text) = serde_json::to_vec(&by_sku) else {
        return;
    };
    if let Err(error) = write_bytes(file, &text) {
        tracing::warn!(%error, "could not keep the profile effects");
    }
}

fn shop_catalog_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-shop-catalog.json"))
}

/// How long the Shop's catalog, as Discord last answered it, is used
/// without asking again in the background: Discord changes it when it
/// sells something new, at most a few times a day.
pub const SHOP_CATALOG_FRESH: u64 = 6 * 60 * 60 * 1000;
/// How old a kept catalog may be and still show while the Shop asks for
/// the latest; an older one is deleted rather than shown.
pub const SHOP_CATALOG_EXPIRES: u64 = 7 * 24 * 60 * 60 * 1000;

/// The Shop's catalog as Discord last answered it
/// (`GET /collectibles-categories/v2`), kept as it came, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptShopCatalog {
    /// When it came, in Unix milliseconds.
    pub fetched: u64,
    pub answer: Vec<u8>,
}

impl KeptShopCatalog {
    /// Whether it's recent enough not to ask Discord again in the
    /// background.
    pub fn fresh(&self) -> bool {
        now().saturating_sub(self.fetched) < SHOP_CATALOG_FRESH
    }
}

/// The Shop's catalog kept, unless it has expired. It reads the disk, so
/// the async side calls it off its threads.
pub fn shop_catalog() -> Option<KeptShopCatalog> {
    read_shop_catalog(&shop_catalog_file()?, now())
}

/// [`shop_catalog`] from `file` at `now`, which a test can give it. The
/// file's own time says when it came; one past [`SHOP_CATALOG_EXPIRES`] is
/// deleted.
fn read_shop_catalog(file: &Path, now: u64) -> Option<KeptShopCatalog> {
    let fetched = std::fs::metadata(file)
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    if now.saturating_sub(fetched) >= SHOP_CATALOG_EXPIRES {
        let _ = std::fs::remove_file(file);
        return None;
    }
    Some(KeptShopCatalog {
        fetched,
        answer: std::fs::read(file).ok()?,
    })
}

/// Keeps the Shop's catalog as Discord just answered it, for the next
/// start's Shop to show at once.
pub fn keep_shop_catalog(answer: &[u8]) {
    let Some(file) = shop_catalog_file() else {
        return;
    };
    if let Err(error) = write_bytes(&file, answer) {
        tracing::warn!(%error, "could not keep the Shop's catalog");
    }
}

/// This moment, in Unix milliseconds, for a list just fetched.
pub fn now_millis() -> u64 {
    now()
}

pub(super) fn sticker_packs_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-sticker-packs.json"))
}

/// How long Discord's default sticker packs, as it last answered them, are
/// shown before it is asked again: they change when it ships new ones.
pub const STICKER_PACKS_FRESH: u64 = 24 * 60 * 60 * 1000;

/// Discord's default sticker packs as the picker last had them, with when
/// they came.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct KeptStickerPacks {
    /// When Discord's answer came, in Unix milliseconds.
    pub fetched: u64,
    pub packs: Vec<crate::stickers::Collection>,
}

/// Discord's default sticker packs as the picker last had them. It reads the
/// disk, so the async side calls it off its threads.
pub fn sticker_packs() -> Option<KeptStickerPacks> {
    read_packs(&sticker_packs_file()?)
}

/// [`sticker_packs`] from `file`, which a test can give it.
fn read_packs(file: &Path) -> Option<KeptStickerPacks> {
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

/// Keeps Discord's default sticker packs as they just came, stamped with the
/// time, so a start shows them without asking.
pub fn keep_sticker_packs(packs: Vec<crate::stickers::Collection>) {
    let Some(file) = sticker_packs_file() else {
        return;
    };
    write_packs(&file, packs);
}

/// [`keep_sticker_packs`] into `file`, which a test can give it.
fn write_packs(file: &Path, packs: Vec<crate::stickers::Collection>) {
    let kept = KeptStickerPacks {
        fetched: now(),
        packs,
    };
    let Ok(text) = serde_json::to_vec(&kept) else {
        return;
    };
    if let Err(error) = write_bytes(file, &text) {
        tracing::warn!(%error, "could not keep Discord's default sticker packs");
    }
}

/// Whether the packs that came at `fetched` are still worth showing as they
/// are, without asking Discord again.
pub fn sticker_packs_are_fresh(fetched: u64) -> bool {
    now().saturating_sub(fetched) < STICKER_PACKS_FRESH
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_home_and_shows_it_for_a_day() {
        let file = std::env::temp_dir().join(format!(
            "backcord-discord-gif-home-{}.json",
            std::process::id()
        ));
        let home = KeptHome {
            fetched: 1_700_000_000_000,
            terms: vec![KeptTerm {
                name: "happy".into(),
                src: "https://static.klipy.com/happy.webp".into(),
            }],
            preview: Some(KeptHomeGif {
                url: "https://klipy.com/gifs/trend".into(),
                src: "https://static.klipy.com/trend.webp".into(),
                ..Default::default()
            }),
        };
        write_home(&file, &home);
        assert_eq!(read_home(&file), Some(home));
        // A day makes it stale; a moment ago does not.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        assert!(gif_home_is_fresh(now), "an answer from now is fresh");
        assert!(
            !gif_home_is_fresh(now.saturating_sub(GIF_HOME_FRESH)),
            "one from a day ago is not"
        );
        std::fs::remove_file(&file).ok();
    }

    #[test]
    fn keeps_only_the_thumbnails_of_the_favourites_it_is_given() {
        let one = "https://media.tenor.com/one.gif";
        let two = "https://media.tenor.com/two.gif";
        let directory = std::env::temp_dir().join(format!(
            "backcord-discord-favourites-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let kept = |url: &str| directory.join(hash(url));
        std::fs::write(kept(one), [1, 2, 3]).unwrap();
        std::fs::write(kept(two), [4, 5, 6]).unwrap();
        let downloading = kept(one).with_extension("7.download");
        std::fs::write(&downloading, [7]).unwrap();
        std::fs::write(kept(one).with_extension("skip"), []).unwrap();
        std::fs::write(kept(two).with_extension("skip"), []).unwrap();
        // One nobody favourites any more goes; a download in progress doesn't.
        retain_gifs_in(&directory, &[one.to_owned()]);
        assert!(kept(one).is_file(), "a favourite's thumbnail stays");
        assert!(!kept(two).exists(), "an unfavourited one goes");
        assert!(downloading.is_file(), "a download stays");
        assert!(
            kept(one).with_extension("skip").is_file(),
            "a favourite's note stays"
        );
        assert!(
            !kept(two).with_extension("skip").exists(),
            "an unfavourited one's goes"
        );
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn keeps_the_profile_frames_and_tells_when_the_list_goes_stale() {
        let file = std::env::temp_dir().join(format!(
            "backcord-profile-frames-{}.json",
            std::process::id()
        ));
        let layer = crate::profile::FrameLayer {
            src: "https://cdn.discordapp.com/media/v1/collectibles-shop/1/2/static".into(),
            kind: "staple".into(),
            anchor: "top".into(),
            front: true,
        };
        let kept = KeptFrames {
            fetched: now(),
            frames: [("1".to_owned(), Some(vec![layer])), ("9".to_owned(), None)].into(),
        };
        write_frames(&file, &kept);
        assert_eq!(read_frames(&file), Some(kept.clone()));
        assert!(profile_frames_are_fresh(kept.fetched));
        assert!(!profile_frames_are_fresh(0), "never asked is stale");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn keeps_the_profile_effects_and_reads_back_the_one_asked() {
        let file = std::env::temp_dir().join(format!(
            "backcord-profile-effects-{}.json",
            std::process::id()
        ));
        let effect = crate::profile_effect::Kept {
            layers: vec![crate::profile_effect::KeptLayer {
                sources: vec!["https://cdn.discordapp.com/media/v1/collectibles-shop/a".into()],
                duration: 2000,
                looped: true,
                ..Default::default()
            }],
            still: None,
        };
        write_effects(&file, &[("1".to_owned(), effect.clone())]);
        assert_eq!(read_effect(&file, "1"), Some(effect));
        assert_eq!(read_effect(&file, "2"), None);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn keeps_the_sticker_packs_and_tells_when_they_go_stale() {
        let file = std::env::temp_dir().join(format!(
            "backcord-discord-sticker-packs-{}.json",
            std::process::id()
        ));
        let packs = vec![crate::stickers::Collection {
            id: "1".into(),
            name: "Wumpus".into(),
            stickers: vec![crate::stickers::Sticker {
                id: "10".into(),
                name: "Wave".into(),
                format: 1,
                unavailable: false,
            }],
        }];
        write_packs(&file, packs.clone());
        let kept = read_packs(&file).expect("the packs read back");
        assert_eq!(kept.packs, packs);
        assert!(
            sticker_packs_are_fresh(kept.fetched),
            "packs from a moment ago are fresh"
        );
        assert!(
            !sticker_packs_are_fresh(kept.fetched.saturating_sub(STICKER_PACKS_FRESH + 1)),
            "one from over a day ago is stale"
        );
        std::fs::remove_file(&file).ok();
    }

    #[test]
    fn keeps_the_shops_catalog_until_it_expires() {
        let file = std::env::temp_dir().join(format!(
            "backcord-discord-shop-catalog-{}.json",
            std::process::id()
        ));
        let answer = br#"{"categories": []}"#;
        write_bytes(&file, answer).unwrap();
        let kept = read_shop_catalog(&file, now()).expect("the catalog reads back");
        assert_eq!(kept.answer, answer);
        assert!(kept.fresh(), "a catalog from a moment ago is fresh");
        let stale = KeptShopCatalog {
            fetched: kept.fetched.saturating_sub(SHOP_CATALOG_FRESH + 1),
            ..kept.clone()
        };
        assert!(!stale.fresh(), "one from hours ago is asked for again");
        assert!(
            read_shop_catalog(&file, kept.fetched + SHOP_CATALOG_EXPIRES - 1).is_some(),
            "still shown a little under a week on"
        );
        assert_eq!(
            read_shop_catalog(&file, kept.fetched + SHOP_CATALOG_EXPIRES),
            None,
            "a week on it has expired"
        );
        assert!(!file.exists(), "and is deleted");
    }
}
