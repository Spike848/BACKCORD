//! This account's profile as it is edited, and the pictures cut for it.

use super::*;

/// This account's profile as its editor shows it, in a Discord server or
/// its main one: what it set, each empty where it goes by `fallback`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnProfile {
    /// The server nickname, or the display name.
    pub name: String,
    pub pronouns: String,
    pub bio: String,
    /// The addresses of its avatar and banner, when set; see
    /// [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    pub banner: Option<String>,
    /// The main profile's banner colour; a server has none of its own.
    pub accent: Option<u32>,
    /// What shows where a field is empty: in a server, the main profile;
    /// in the main profile, the username and Discord's default avatar.
    pub fallback: Profile,
}

/// A picture of a profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfilePicture {
    Avatar,
    Banner,
}

/// How the files the profile editor's cropper writes begin.
const CUT: &str = "backcord-cut-";

/// Where the cropper writes a picture, a `kind` ("avatar", "banner") cut
/// just now, until it's read. Those left there unread go first.
pub fn cut_file(kind: &str, extension: &str) -> PathBuf {
    remove_old_cuts(&std::env::temp_dir(), std::time::SystemTime::now());
    cut_path(kind, extension)
}

/// [`cut_file`]'s path alone, for the window's thread: the folder isn't
/// read.
pub(crate) fn cut_path(kind: &str, extension: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    std::env::temp_dir().join(format!("{CUT}{kind}-{stamp}.{extension}"))
}

/// Removes [`cut_file`]'s in `folder` an hour old: never read, as the cropper
/// or BACKCORD was closed meanwhile, or the disk was full.
fn remove_old_cuts(folder: &std::path::Path, now: std::time::SystemTime) {
    const OLD: std::time::Duration = std::time::Duration::from_secs(60 * 60);
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let ours = file
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(CUT));
        let old = || {
            let written = file.metadata().and_then(|file| file.modified());
            written.is_ok_and(|written| now.duration_since(written).is_ok_and(|age| age > OLD))
        };
        if ours && old() {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

#[cfg(test)]
mod cut_file_tests {
    use super::*;

    #[test]
    fn a_cut_left_behind_goes_after_an_hour() {
        let folder = tempfile::tempdir().unwrap();
        let cut = folder.path().join(format!("{CUT}avatar-1.gif"));
        let other = folder.path().join("avatar-1.gif");
        std::fs::write(&cut, "cut").unwrap();
        std::fs::write(&other, "other").unwrap();
        let now = std::time::SystemTime::now();
        remove_old_cuts(folder.path(), now);
        assert!(cut.exists());
        let later = now + std::time::Duration::from_secs(2 * 60 * 60);
        remove_old_cuts(folder.path(), later);
        assert!(!cut.exists() && other.exists());
        assert!(is_cut(&cut_file("avatar", "gif")));
        assert!(!is_cut(&cut), "of another folder");
    }
}

/// Whether `path` is one of [`cut_file`]'s.
pub fn is_cut(path: &std::path::Path) -> bool {
    path.parent() == Some(std::env::temp_dir().as_path())
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(CUT))
}

/// A picture chosen for a profile: the file Discord takes, by its type and
/// bytes, and a preview at the size the editor shows it.
#[derive(Clone, Debug)]
pub struct PickedPicture {
    pub mime: &'static str,
    pub data: Arc<[u8]>,
    pub preview: Arc<Picture>,
    /// For a new emoji, what its dialog crops, zooms and turns (Emoji
    /// Studio); `data` and `preview` are its first cut.
    pub studio: Option<Arc<crate::emoji_studio::EmojiSource>>,
}

/// What changes in this account's profile: each field that does, a
/// picture to `None` to go by [`OwnProfile::fallback`] again, as an empty
/// text does.
#[derive(Clone, Debug, Default)]
pub struct ProfileChange {
    /// The server nickname, or the display name.
    pub name: Option<String>,
    pub pronouns: Option<String>,
    pub bio: Option<String>,
    pub avatar: Option<Option<PickedPicture>>,
    pub banner: Option<Option<PickedPicture>>,
    /// The main profile's banner colour, `None` for Discord's default.
    pub accent: Option<Option<u32>>,
    /// The main profile's two theme colours, `None` for none.
    pub theme: Option<Option<[u32; 2]>>,
    /// The main profile's name style, `None` for none.
    pub name_style: Option<Option<NameStyle>>,
    /// The server whose tag the main profile wears, `None` for no tag.
    pub primary_server: Option<Option<String>>,
    /// The custom typing indicator (Nitro), `None` for Discord's own line.
    pub typing_style: Option<Option<TypingStyle>>,
    /// One of the last avatars to wear again, by its id: the main profile's.
    pub recent_avatar: Option<String>,
    /// The lists of games that change on the main profile's board.
    pub board: Vec<BoardChange>,
}
