//! What Channel Templates asks: a set of rooms to make in a server, and those
//! Discord didn't make.

use super::ChannelKind;

/// A room to make, or a category.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedRoom {
    pub kind: ChannelKind,
    pub name: String,
    /// A text channel's; empty for none, and for any other.
    pub topic: String,
    /// The category it goes in, by its place in the same list, before it.
    pub category: Option<usize>,
}

/// A room Discord didn't make, by its name, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomNotMade {
    pub name: String,
    pub why: String,
}
