//! What this computer alone keeps about the messages someone saved: the
//! folders their bookmarks are in, the messages pinned with Pin for Me, and in
//! a file of their own the birthdays they wrote of people. Discord hears of none of them.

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

/// The birthdays one login wrote. Not in the shelf's file: a BACKCORD from
/// before them would write that one without them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeptBirthdays {
    /// Each one's Discord id and the day, `DD/MM` or `DD/MM/YYYY`. A list
    /// for the same reason as [`BookmarkShelf::placed`].
    pub birthdays: Vec<(String, String)>,
    /// How many days before a birthday its reminder comes too.
    pub ahead: Vec<u8>,
    /// The day (`YYYY-MM-DD`) whose reminders were shown last, and which:
    /// whose, and how many days before.
    pub told: Option<String>,
    pub told_of: Vec<(String, u8)>,
}

impl KeptBirthdays {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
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

pub(super) fn birthdays_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-birthdays.json"))
}

/// The birthdays' file, as [`SHELF`] is.
pub(super) static BIRTHDAYS: Soon<KeptBirthdays> = Soon::new(
    "the birthdays",
    KeptBirthdays::is_empty,
    false,
    NotKept::Birthdays,
);

/// The birthdays kept for this login, as [`read_bookmark_shelf`] reads.
pub fn read_birthdays() -> Option<KeptBirthdays> {
    BIRTHDAYS.read(&birthdays_file().filter(|_| keeps_files())?)
}

/// Changes the birthdays kept for this login soon, as
/// [`change_bookmark_shelf_soon`] does the folders.
pub fn change_birthdays_soon(change: impl Fn(&mut KeptBirthdays) + Send + Sync + 'static) -> bool {
    birthdays_file().is_some_and(|file| BIRTHDAYS.change(file, change))
}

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

    #[test]
    fn birthdays_read_with_whatever_a_version_kept() {
        let read: KeptBirthdays = serde_json::from_str(r#"{"birthdays":[["2","04/05"]]}"#).unwrap();
        assert_eq!(read.birthdays, [("2".to_owned(), "04/05".to_owned())]);
        assert!(read.told_of.is_empty() && !read.is_empty());
        assert!(KeptBirthdays::default().is_empty());
    }
}
