//! What a room's composer holds beside its text: the message it replies to,
//! the edit under way there and the files waiting to go. Kept on disk with
//! the draft, so a start finds them again; see
//! `discord_text/unfinished.rs` and `application/unfinished.rs`.

use super::{CustomEmoji, Staged};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unfinished {
    pub reply: Option<UnfinishedReply>,
    pub files: Vec<Staged>,
    pub edit: Option<UnfinishedEdit>,
}

/// The message a draft replies to, as the bar over the composer shows it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UnfinishedReply {
    pub item: String,
    pub author: String,
    pub body: String,
    #[serde(default)]
    pub emoji: Vec<CustomEmoji>,
    pub ping: bool,
}

/// An edit begun and not saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnfinishedEdit {
    pub item: String,
    pub text: String,
    /// How many files of its own the message had, which `removed` counts
    /// among.
    pub own_files: usize,
    /// Its own files taken off, by their place.
    pub removed: Vec<usize>,
    pub added: Vec<Staged>,
    /// Silent Edit.
    pub silent: bool,
}
