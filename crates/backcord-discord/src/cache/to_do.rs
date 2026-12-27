//! What this computer alone keeps for the inbox's To do and the search box:
//! the searches saved, the chats put off to read later, the tasks made from
//! messages or typed, and the conversations said to need no reply. Discord
//! hears of none of them.

use super::*;

/// One login's, each in a list, so two logins' join with neither losing any
/// (`logins::take_back`); of two for one thing the last holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeptToDo {
    /// The searches saved, in the order they were.
    pub searches: Vec<KeptSearch>,
    /// The chats to read later, in the order they were put off.
    pub later: Vec<KeptLater>,
    /// The tasks, in the order they were made.
    pub tasks: Vec<KeptTask>,
    /// The conversations that need no reply: each one's room, and when its
    /// latest message came then, in Unix milliseconds.
    pub answered: Vec<(String, u64)>,
}

/// A search saved: where, what's searched, and the name given it, if any.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeptSearch {
    pub place: String,
    pub text: String,
    pub name: String,
}

/// A chat to read later: its room, the message reached (its item), if it was
/// opened since, and when it was put off, in Unix milliseconds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeptLater {
    pub room: String,
    pub reached: Option<String>,
    pub added_at: u64,
}

/// A task: its text, when it was made and done, in Unix milliseconds, and a
/// copy of the message it was made from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeptTask {
    pub id: String,
    pub text: String,
    pub made_at: u64,
    pub done_at: Option<u64>,
    pub message: Option<PrivateBookmark>,
}

impl KeptToDo {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

pub(super) fn to_do_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-to-do.json"))
}

/// Its file, which the window's thread changes. One the system wouldn't read
/// isn't taken for empty: a change waits for it.
pub(super) static TO_DO: Soon<KeptToDo> = Soon::new(
    "the saved searches and the inbox's To do",
    KeptToDo::is_empty,
    false,
    NotKept::ToDo,
);

/// What's kept for this login, the changes not on disk yet among it; none
/// when there may be some that can't be read now, so what's missing isn't
/// taken for removed.
pub fn read_to_do() -> Option<KeptToDo> {
    TO_DO.read(&to_do_file().filter(|_| keeps_files())?)
}

/// Changes what's kept for this login soon, off this thread
/// ([`Soon::change`]): to what the disk has by then, which another BACKCORD
/// may have changed. Whether a login's is kept.
pub fn change_to_do_soon(change: impl Fn(&mut KeptToDo) + Send + Sync + 'static) -> bool {
    to_do_file().is_some_and(|file| TO_DO.change(file, change))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_of_an_older_version_reads() {
        let read: KeptToDo =
            serde_json::from_str(r#"{"searches":[{"place":"dm","text":"cat"}]}"#).unwrap();
        assert_eq!(read.searches[0].text, "cat");
        assert!(read.searches[0].name.is_empty() && read.tasks.is_empty());
        assert!(!read.is_empty() && KeptToDo::default().is_empty());
    }
}
