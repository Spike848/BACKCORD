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

/// How long changing the shelf waits for another BACKCORD that is: the
/// window's thread changes it.
const SHELF_WAIT: Duration = Duration::from_millis(300);

/// The folders and pins kept for this login; none when there may be some
/// that can't be read now, so what's missing isn't taken for removed.
pub fn read_bookmark_shelf() -> Option<BookmarkShelf> {
    let file = bookmark_shelf_file().filter(|_| keeps_files())?;
    let read = read_sealed(&file, "the bookmarks' folders");
    let place = mine(&file);
    if unread(&place) || (read.is_none() && place.exists()) {
        return None;
    }
    Some(read.unwrap_or_default())
}

/// Changes the folders and pins kept for this login: read, changed and kept
/// again, encrypted, with no other BACKCORD on this folder doing so in
/// between. What they are now, or none when they couldn't be kept.
pub fn change_bookmark_shelf(change: impl FnOnce(&mut BookmarkShelf)) -> Option<BookmarkShelf> {
    let file = bookmark_shelf_file().filter(|_| keeps_files())?;
    // Until this returns; without the lock, they're changed all the same.
    let _held = hold_file(&file.with_extension("lock"), SHELF_WAIT);
    let read: Option<BookmarkShelf> = read_sealed(&file, "the bookmarks' folders");
    let place = mine(&file);
    // One the system wouldn't read isn't taken for empty; one that doesn't
    // decrypt is kept under another name, not written over.
    if unread(&place) || (read.is_none() && place.exists() && !set_damaged_aside(&place)) {
        return None;
    }
    let mut kept = read.unwrap_or_default();
    change(&mut kept);
    let written = if kept.is_empty() {
        delete_mine(&file).map_err(anyhow::Error::from)
    } else {
        write_sealed(&file, &kept)
    };
    if let Err(error) = written {
        tracing::warn!(%error, "could not keep the bookmarks' folders");
        return None;
    }
    keeps_files().then_some(kept)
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
