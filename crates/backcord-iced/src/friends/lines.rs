//! The friends list's lines, kept from one view to the next: made from the
//! friends, the voice channels and the list's own settings, they're made
//! again only once one of those changes. A line has its friend's place in
//! the core's list, so what a row shows is always as the core has it now.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    rc::Rc,
};

use backcord_core::application::AppState;
use backcord_iced_kit::i18n::{Language, language, tr};

use super::{
    HEAD, ROW, friends_shown,
    sections::{self, FriendsList, Kind, Placed},
};
use crate::{ctx::Ctx, people::voice_spots};

/// The lines last made, and what they were made from.
#[derive(Default)]
pub struct Memo {
    kept: RefCell<Option<Rc<Lines>>>,
    /// How many times they were made.
    #[cfg(test)]
    pub made: std::cell::Cell<usize>,
}

/// The list's lines, as [`sections::sections`] and [`sections::place`] make
/// them from the friends shown, and their height in all.
pub struct Lines {
    made_from: MadeFrom,
    pub placed: Vec<Placed<Line>>,
    pub total: f32,
    /// No section has a friend.
    pub nobody: bool,
}

pub enum Line {
    Head(Heading),
    /// A friend, by their place in `AppState::friends`, and the voice channel
    /// they're in.
    Friend(usize, Option<Spot>),
}

/// A section's heading.
pub struct Heading {
    /// Its name in [`FriendsList::collapsed`].
    pub key: String,
    pub title: String,
    /// The friend group it's of, by its id.
    pub group: Option<String>,
    /// How many others share its voice channel.
    pub others: usize,
    /// How many friends it has.
    pub count: usize,
    pub folded: bool,
}

/// A voice channel: its room, its name and its server's.
pub struct Spot {
    room: String,
    channel: String,
    server: String,
}

impl Spot {
    pub fn parts(&self) -> sections::Spot<'_> {
        (&self.room, &self.channel, &self.server)
    }
}

/// All the lines are made from: another makes others.
struct MadeFrom {
    lists: Lists,
    all: bool,
    filter: String,
    list: FriendsList,
    by_date: Option<bool>,
    language: Language,
}

/// The core's counts of changes to the people and to the rooms and servers,
/// and where the friends and the rooms are and how many.
type Lists = ([u64; 2], [usize; 4]);

fn lists(state: &AppState) -> Lists {
    (
        [state.people_changes, state.list_changes],
        [
            state.friends.as_ptr() as usize,
            state.friends.len(),
            state.rooms.as_ptr() as usize,
            state.rooms.len(),
        ],
    )
}

fn by_date(ctx: Ctx<'_>) -> Option<bool> {
    crate::settings::call_rules_page::friends_by_date(&ctx.layout.prefs)
}

impl MadeFrom {
    fn now(ctx: Ctx<'_>) -> Self {
        Self {
            lists: lists(ctx.state),
            all: ctx.friends.all,
            filter: ctx.friends.filter.clone(),
            list: ctx.layout.friends_list.clone(),
            by_date: by_date(ctx),
            language: language(),
        }
    }

    /// Whether nothing it's of changed since.
    fn holds(&self, ctx: Ctx<'_>) -> bool {
        self.lists == lists(ctx.state)
            && self.all == ctx.friends.all
            && self.filter == ctx.friends.filter
            && self.by_date == by_date(ctx)
            && self.language == language()
            && self.list == ctx.layout.friends_list
    }
}

impl Memo {
    /// The lines as everything is now.
    pub fn lines(&self, ctx: Ctx<'_>) -> Rc<Lines> {
        if let Some(kept) = &*self.kept.borrow()
            && kept.made_from.holds(ctx)
        {
            return Rc::clone(kept);
        }
        #[cfg(test)]
        self.made.set(self.made.get() + 1);
        let lines = Rc::new(made(ctx));
        *self.kept.borrow_mut() = Some(Rc::clone(&lines));
        lines
    }

    /// They're made again at the next view, as each made them before.
    #[cfg(test)]
    pub fn forget(&self) {
        *self.kept.borrow_mut() = None;
    }
}

fn made(ctx: Ctx<'_>) -> Lines {
    let shown = friends_shown(ctx);
    let spots = voice_spots(ctx.state);
    let people: HashMap<&str, usize> = ctx
        .state
        .rooms
        .iter()
        .filter(|room| room.voice && !room.people.is_empty())
        .map(|room| (room.id.as_str(), room.people.len()))
        .collect();
    let list = &ctx.layout.friends_list;
    let around = sections::Around {
        spots: &spots,
        people: &people,
        rest: if ctx.friends.all {
            tr("All Friends")
        } else {
            tr("Online")
        },
        searching: !ctx.friends.filter.trim().is_empty(),
        by_date: by_date(ctx),
    };
    let made = sections::sections(&shown, list, &around);
    let nobody = made.iter().all(|section| section.friends.is_empty());
    // A search shows whom it finds in folded sections too.
    let none = BTreeSet::new();
    let folded = if around.searching {
        &none
    } else {
        &list.collapsed
    };
    let (placed, total) = sections::place(made, folded, HEAD, ROW);
    let places: HashMap<&str, usize> = ctx
        .state
        .friends
        .iter()
        .enumerate()
        .map(|(place, friend)| (friend.id.as_str(), place))
        .collect();
    let placed = placed
        .into_iter()
        .filter_map(|line| {
            let entry = match line.entry {
                sections::Entry::Head(section, folded) => Line::Head(Heading {
                    key: section.key(),
                    group: match section.kind {
                        Kind::Group(id) => Some(id.to_owned()),
                        _ => None,
                    },
                    others: match section.kind {
                        Kind::Voice { others, .. } => others,
                        _ => 0,
                    },
                    count: section.friends.len(),
                    title: section.title,
                    folded,
                }),
                sections::Entry::Friend(friend) => {
                    let spot = spots.get(friend.id.as_str());
                    let spot = spot.map(|(room, channel, server)| Spot {
                        room: (*room).to_owned(),
                        channel: (*channel).to_owned(),
                        server: (*server).to_owned(),
                    });
                    Line::Friend(*places.get(friend.id.as_str())?, spot)
                }
            };
            Some(Placed {
                top: line.top,
                height: line.height,
                entry,
            })
        })
        .collect();
    Lines {
        made_from: MadeFrom::now(ctx),
        placed,
        total,
        nobody,
    }
}
