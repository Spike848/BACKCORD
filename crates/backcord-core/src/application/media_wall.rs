//! The media wall: a conversation's pictures, videos and files, found with
//! Discord's own search a page at a time as the wall is scrolled. Nothing is
//! asked while it's closed.

use super::*;
use crate::chat::{WallFound, WallItem};

/// What the wall shows of a conversation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WallKind {
    #[default]
    All,
    Pictures,
    Videos,
    Files,
    /// The links, offered on the wall of one person's alone
    /// ([`Self::PERSON`]).
    Links,
}

impl WallKind {
    /// A conversation's.
    pub const ALL: [Self; 4] = [Self::All, Self::Pictures, Self::Videos, Self::Files];
    /// One person's.
    pub const PERSON: [Self; 5] = [
        Self::All,
        Self::Pictures,
        Self::Videos,
        Self::Links,
        Self::Files,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Pictures => "Images",
            Self::Videos => "Videos",
            Self::Files => "Files",
            Self::Links => "Links",
        }
    }

    /// The search's filter that finds its messages. Discord counts pictures
    /// and videos as files too.
    fn filter(self) -> &'static str {
        match self {
            Self::All | Self::Files => "has: file",
            Self::Pictures => "has: image",
            Self::Videos => "has: video",
            Self::Links => "has: link",
        }
    }

    /// Whether it shows this file or link of a message found.
    fn shows(self, item: &WallItem) -> bool {
        if self == Self::Links {
            return item.link.is_some();
        }
        item.attachment().is_some_and(|file| match self {
            Self::All => true,
            // A GIF linked on its own comes as a video.
            Self::Pictures => file.gif.is_some() || (file.image && !file.video),
            Self::Videos => file.video && file.gif.is_none(),
            Self::Files => !file.image && !file.video && file.gif.is_none(),
            Self::Links => false,
        })
    }
}

/// The wall, while it's open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaWall {
    /// The conversation it shows; for one person's in a server, a channel
    /// of it or its server id.
    pub room: String,
    /// Whose files and links alone it shows: in a DM, or a whole server.
    pub person: Option<WallPerson>,
    /// The rooms its items are in, each once, with the channel of a thread
    /// that isn't listed.
    pub rooms: Vec<(String, Option<String>)>,
    pub kind: WallKind,
    /// What came so far, the newest first.
    pub items: Vec<WallItem>,
    /// How many of its pages came, and how many messages have files in all.
    pub pages: u32,
    pub total: u32,
    pub loading: bool,
    /// Discord is indexing the conversation before it can search it, or
    /// still its older messages.
    pub indexing: bool,
    pub indexing_older: bool,
    pub error: Option<String>,
    /// The small copies near the view, which are all it keeps.
    pub(super) near: Vec<String>,
}

impl MediaWall {
    /// Whether Discord has more than came: as far as its search goes.
    pub fn more(&self) -> bool {
        self.pages > 0
            && self.pages < SEARCH_PAGES
            && self.pages.saturating_mul(SEARCH_PAGE) < self.total
    }

    /// How many messages with files were looked through.
    pub fn looked(&self) -> u32 {
        self.pages.saturating_mul(SEARCH_PAGE).min(self.total)
    }

    /// Where and what the search box would be asked: a DM is searched on its
    /// own, a channel in its server.
    fn search(&self) -> Option<(String, String)> {
        let filter = self.kind.filter();
        if let Some(person) = &self.person {
            return Some((
                person_wall::searched(&self.room),
                format!("from:{} {filter}", person.id),
            ));
        }
        let (guild, channel) = discord::parse_room(&self.room)?;
        Some(if guild == discord::DM_GUILD {
            (self.room.clone(), filter.to_owned())
        } else {
            (discord::server_id(guild), format!("in:{channel} {filter}"))
        })
    }
}

impl Application {
    /// Opens the wall of `room`, a Discord conversation, from its newest.
    pub(super) fn open_media_wall(&mut self, room: String) -> Vec<Effect> {
        if discord::parse_room(&room).is_none() {
            return vec![];
        }
        let mut effects = self.close_media_wall();
        self.state.media_wall = Some(MediaWall {
            room,
            ..MediaWall::default()
        });
        effects.extend(self.more_media_wall());
        effects
    }

    /// Closes it: its pictures go at once, and those on their way are
    /// called off, as its search is.
    pub(super) fn close_media_wall(&mut self) -> Vec<Effect> {
        let Some(wall) = self.state.media_wall.take() else {
            return vec![];
        };
        let mut effects = self.let_go_or_call_off(wall.near);
        if wall.loading {
            effects.push(Effect::Backend(Command::Discord(
                DiscordCommand::StopMediaWall,
            )));
        }
        effects
    }

    /// Shows one kind of file alone, from the newest.
    pub(super) fn media_wall_kind(&mut self, kind: WallKind) -> Vec<Effect> {
        let Some(wall) = self
            .state
            .media_wall
            .as_ref()
            .filter(|wall| wall.kind != kind)
        else {
            return vec![];
        };
        let (room, person) = (wall.room.clone(), wall.person.clone());
        let mut effects = self.close_media_wall();
        self.state.media_wall = Some(MediaWall {
            room,
            person,
            kind,
            ..MediaWall::default()
        });
        effects.extend(self.more_media_wall());
        effects
    }

    /// Asks for the next page, or the one that failed again: one at a time.
    pub(super) fn more_media_wall(&mut self) -> Vec<Effect> {
        let preview = self.state.preview;
        let Some(wall) = self
            .state
            .media_wall
            .as_mut()
            .filter(|wall| !wall.loading && !preview && (wall.pages == 0 || wall.more()))
        else {
            return vec![];
        };
        let Some((place, query)) = wall.search() else {
            return vec![];
        };
        wall.loading = true;
        wall.indexing = false;
        wall.error = None;
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::MediaWall {
                place,
                query,
                offset: wall.pages * SEARCH_PAGE,
            },
        ))]
    }

    /// Takes a page for the wall on screen, if it's the one it waits for.
    pub(super) fn media_wall_found(
        &mut self,
        place: &str,
        query: &str,
        offset: u32,
        result: Result<WallFound, String>,
    ) {
        let Some(wall) = self.state.media_wall.as_mut().filter(|wall| {
            wall.loading
                && wall.pages * SEARCH_PAGE == offset
                && wall
                    .search()
                    .is_some_and(|(at, asked)| at == place && asked == query)
        }) else {
            return;
        };
        match result {
            Ok(WallFound::Indexing { again }) => {
                wall.indexing = true;
                wall.loading = again;
            }
            Ok(WallFound::Page {
                total,
                items,
                indexing_older,
            }) => {
                wall.loading = false;
                wall.indexing = false;
                wall.indexing_older = indexing_older;
                wall.total = total;
                wall.pages += 1;
                // Messages sent since the last page moved some of its own
                // into this one.
                let known: HashSet<(String, usize)> = wall
                    .items
                    .iter()
                    .rev()
                    .take(items.len() + SEARCH_PAGE as usize)
                    .map(|item| (item.message.item.clone(), item.index))
                    .collect();
                for item in &items {
                    if !wall.rooms.iter().any(|(room, _)| *room == item.room) {
                        wall.rooms.push((item.room.clone(), item.above.clone()));
                    }
                }
                let kind = wall.kind;
                wall.items.extend(items.into_iter().filter(|item| {
                    kind.shows(item) && !known.contains(&(item.message.item.clone(), item.index))
                }));
            }
            Err(error) => {
                wall.loading = false;
                wall.indexing = false;
                wall.error = Some(error);
            }
        }
    }

    /// The small copies near the view, the nearest first: they're asked for
    /// ahead of others, and those scrolled away from go, or are called off.
    pub(super) fn media_wall_near(&mut self, near: Vec<String>) -> Vec<Effect> {
        let Some(wall) = &mut self.state.media_wall else {
            return vec![];
        };
        if wall.near == near {
            return vec![];
        }
        let kept: HashSet<&str> = near.iter().map(String::as_str).collect();
        let gone: Vec<String> = wall
            .near
            .iter()
            .filter(|url| !kept.contains(url.as_str()))
            .cloned()
            .collect();
        wall.near.clone_from(&near);
        let mut effects = self.let_go_or_call_off(gone);
        effects.extend(self.load_pictures_first(near));
        effects
    }
}
