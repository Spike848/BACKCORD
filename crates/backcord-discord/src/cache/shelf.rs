//! What this computer alone keeps about the messages someone saved: the
//! folders their bookmarks are in, and the messages pinned with Pin for Me.
//! Discord hears of neither.

use super::*;

/// The folders of the bookmarks and Pin for Me's messages, of one login.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BookmarkShelf {
    /// The folders' names, in the order they were made.
    pub folders: Vec<String>,
    /// The bookmarks in a folder: each one's item and its folder's name. A
    /// list, so two logins' join with neither losing any
    /// (`logins::take_back`); of two for one item the last holds.
    pub placed: Vec<(String, String)>,
    /// The messages pinned for this account alone, as they read then.
    pub pins: Vec<PrivateBookmark>,
}

impl BookmarkShelf {
    /// The folder the bookmark `item` is in.
    pub fn folder_of(&self, item: &str) -> Option<&str> {
        self.placed
            .iter()
            .rev()
            .find(|(placed, _)| placed == item)
            .map(|(_, folder)| folder.as_str())
    }

    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

pub(super) fn bookmark_shelf_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-bookmark-shelf.json"))
}

/// The shelf's file, which the window's thread changes. One the system
/// wouldn't read isn't taken for empty: a change waits for it.
pub(super) static SHELF: Soon<BookmarkShelf> = Soon::new(
    "the bookmarks' folders",
    BookmarkShelf::is_empty,
    false,
    NotKept::Bookmarks,
);

/// The folders and pins kept for this login, the changes not on disk yet
/// among them; none when there may be some that can't be read now, so what's
/// missing isn't taken for removed.
pub fn read_bookmark_shelf() -> Option<BookmarkShelf> {
    SHELF.read(&bookmark_shelf_file().filter(|_| keeps_files())?)
}

/// Changes the folders and pins kept for this login soon, off this thread
/// ([`Soon::change`]): to what the disk has by then, which another BACKCORD
/// may have changed. Whether a login's are kept.
pub fn change_bookmark_shelf_soon(
    change: impl Fn(&mut BookmarkShelf) + Send + Sync + 'static,
) -> bool {
    bookmark_shelf_file().is_some_and(|file| SHELF.change(file, change))
}

/// Changes the folders and pins kept for this login: read, changed and kept
/// again, encrypted, with no other BACKCORD on this folder doing so in
/// between. What they are now, or none when they couldn't be kept.
#[cfg(test)]
pub(super) fn change_bookmark_shelf(
    change: impl FnOnce(&mut BookmarkShelf),
) -> Option<BookmarkShelf> {
    let file = bookmark_shelf_file()?;
    let (owner, key) = keeping()?;
    SHELF
        .change_now(&file, &owner, &key, false, change)
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bookmark_is_in_the_folder_it_was_last_put_in() {
        let placed = |item: &str, folder: &str| (item.to_owned(), folder.to_owned());
        let shelf = BookmarkShelf {
            placed: vec![
                placed("d:1", "Trips"),
                placed("d:2", "Work"),
                placed("d:1", "Work"),
            ],
            ..BookmarkShelf::default()
        };
        assert_eq!(shelf.folder_of("d:1"), Some("Work"));
        assert_eq!(shelf.folder_of("d:3"), None);
    }

    #[test]
    fn a_shelf_of_an_older_version_reads() {
        let read: BookmarkShelf = serde_json::from_str(r#"{"folders":["Trips"]}"#).unwrap();
        assert_eq!(read.folders, ["Trips"]);
        assert!(read.pins.is_empty() && read.placed.is_empty());
    }
}
