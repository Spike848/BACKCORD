//! The DM home's rows, and the Favorites', on the server rail's springs
//! (`rail_motion` in the kit): one picked up lifts and follows the pointer,
//! the one it's held over swells and wobbles, and again as it's let go
//! there; a folder made pops in, those it holds spring out of it or back
//! into it, and each other row springs to its new place. A list changes
//! nothing by itself: it says what came and went, and the rows move by
//! redraws alone.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use backcord_core::application::Navigation;
use backcord_iced_kit::widgets::rail_motion::{Card, Lifted, Start, Tile, drift, lively};
use iced::{Element, Padding, Point};

use super::{GAP, INSET, ROW_RADIUS, SideRow};
use crate::{
    app::{Message, key},
    arrange::{self, DmTarget},
    sync::Scroll,
    widgets::{
        Rows,
        motion::{lasts, moment},
    },
};

/// How long rows that went are still built, how long after one another a
/// folder's come and go, up to so many, and how many may come or go at once
/// before it's another list: as on the rail.
const GHOSTS: Duration = Duration::from_millis(900);
const STAGGER: Duration = Duration::from_millis(22);
const STAGGERED: usize = 8;
const CROWD: usize = 4;
/// The most rows that went still built at once: a view's worth.
const MOST_GHOSTS: usize = 20;
/// How near a row's edges what's held goes in with no one yet.
const EDGE: f32 = 6.0;

/// What came and went with the last change, and what was last let go into.
#[derive(Default)]
pub struct DmMotion {
    arrivals: HashMap<u64, Start>,
    ghosts: Vec<Ghost>,
    kick: Option<(String, Instant)>,
    /// The DMs let go into something, by id, into which row, and when.
    dropped: Option<(Vec<String>, String, Instant)>,
}

/// A row that went: it shrinks away from `at` on, on its way `to` a place.
struct Ghost {
    row: SideRow,
    to: f32,
    at: Instant,
}

/// Whether the list there moves so.
pub(super) fn drifts(place: &Navigation) -> bool {
    matches!(place, Navigation::DirectMessages | Navigation::Favorites)
}

/// Each row's top, by its key.
fn tops(rows: &[SideRow]) -> HashMap<String, f32> {
    let mut top = 0.0;
    rows.iter()
        .map(|row| {
            let at = top;
            top += row.height();
            (row.key(), at)
        })
        .collect()
}

/// The folder a row is listed in.
fn folder_of(row: &SideRow) -> Option<&str> {
    match row {
        SideRow::Room(room) => room.folder.as_deref(),
        _ => None,
    }
}

impl DmMotion {
    /// The rows went from `old`, seen through `view`, to `new`; none move
    /// with `glides` off, as when another list opened.
    pub(super) fn regroup(
        &mut self,
        old: Vec<SideRow>,
        new: &[SideRow],
        view: Scroll,
        glides: bool,
    ) {
        // The same rows, whatever they show: what's moving goes on.
        if old.len() == new.len() && old.iter().zip(new).all(|(old, new)| old.key() == new.key()) {
            return;
        }
        self.arrivals.clear();
        self.ghosts.clear();
        if !glides || !lively() || old.is_empty() {
            return;
        }
        let now = moment();
        let (was, is) = (tops(&old), tops(new));
        let wait = |place: usize| lasts(STAGGER) * place.min(STAGGERED) as u32;
        let moves = |row: &SideRow| matches!(row, SideRow::Room(_) | SideRow::DmFolder { .. });
        let mut crowd = 0;
        let mut place = 0_usize;
        for row in new.iter().filter(|row| moves(row)) {
            let id = row.key();
            place = if folder_of(row).is_some() {
                place + 1
            } else {
                0
            };
            if was.contains_key(&id) {
                continue;
            }
            let from = folder_of(row).and_then(|folder| was.get(folder)).copied();
            crowd += usize::from(from.is_none());
            let start = Start {
                at: from.map_or(now, |_| now + wait(place.saturating_sub(1))),
                from,
            };
            self.arrivals.insert(key(&id), start);
        }
        let dropped = self
            .dropped
            .take()
            .filter(|(.., at)| now.saturating_duration_since(*at) < GHOSTS);
        // A category's too, while channels are put in an order of one's own.
        let closed: HashSet<String> = new
            .iter()
            .filter(|row| {
                matches!(
                    row,
                    SideRow::DmFolder {
                        collapsed: true,
                        ..
                    } | SideRow::Heading {
                        collapsed: true,
                        ..
                    }
                )
            })
            .map(SideRow::key)
            .collect();
        let mut went = 0;
        let mut place = 0_usize;
        for row in old.into_iter().rev().filter(moves) {
            let id = row.key();
            let top = was[&id];
            let seen = top + row.height() > view.offset && top < view.offset + view.height;
            place = if folder_of(&row).is_some() {
                place + usize::from(seen)
            } else {
                0
            };
            if is.contains_key(&id) {
                continue;
            }
            // Into the folder it was let go in, or the one that closed, the
            // last first.
            let landed = dropped
                .as_ref()
                .filter(|(rooms, ..)| rooms.contains(&id))
                .and_then(|(_, onto, _)| is.get(onto));
            let folder = folder_of(&row).filter(|folder| closed.contains(*folder));
            let into = landed.or_else(|| is.get(folder?)).copied();
            went += usize::from(into.is_none());
            // One nobody saw isn't built to shrink away: a folder may hold
            // thousands. One let go was carried in view.
            if !seen && landed.is_none() {
                continue;
            }
            self.ghosts.push(Ghost {
                to: into.unwrap_or(top),
                at: match (landed, into) {
                    (None, Some(_)) => now + wait(place.saturating_sub(1)),
                    _ => now,
                },
                row,
            });
        }
        // Many at once are another list, not a change to look at.
        if crowd > CROWD || went > CROWD {
            self.arrivals.retain(|_, start| start.from.is_some());
            self.ghosts.clear();
        }
        // The nearest the list's top stay, which came last.
        let over = self.ghosts.len().saturating_sub(MOST_GHOSTS);
        self.ghosts.drain(..over);
    }

    /// `rooms` were let go into the row with this key.
    pub(super) fn knock(&mut self, row: String, rooms: Vec<String>) {
        let now = moment();
        self.dropped = Some((rooms, row.clone(), now));
        self.kick = Some((row, now));
    }

    /// What came and went last, by key, for tests.
    #[cfg(test)]
    pub(crate) fn changed(&self) -> (Vec<u64>, Vec<String>) {
        let came = self.arrivals.keys().copied().collect();
        (came, self.ghosts.iter().map(|it| it.row.key()).collect())
    }
}

/// What a held row lands on with its middle at `middle` down the list: a
/// conversation's row or a folder's heading, or the "Direct Messages" one;
/// none over those held.
pub(crate) fn target_at(rows: &[SideRow], held: &[String], middle: f32) -> Option<DmTarget> {
    let mut top = 0.0;
    for row in rows {
        let height = row.height();
        if (top + EDGE..top + height - EDGE).contains(&middle) {
            return match row {
                SideRow::Room(room) if !room.voice && !held.contains(&room.id) => {
                    Some(DmTarget::Room(room.id.clone()))
                }
                SideRow::DmFolder { id, .. } if id != crate::quiet_chats::FOLDER => {
                    Some(DmTarget::Folder(id.clone()))
                }
                SideRow::DmHeading => Some(DmTarget::Loose),
                _ => None,
            };
        }
        top += height;
    }
    None
}

impl<'a> super::View<'a> {
    /// The list's rows, each on its way to its place.
    pub(super) fn dm_rows(self, mut rows: Rows<'a, Message>) -> Rows<'a, Message> {
        let view = self.s.viewport();
        let near = |top: f32, height: f32| super::unfold::near(view, (top, top + height));
        let now = moment();
        // A conversation in both lists, or listed whatever is searched for,
        // is another row in each: it doesn't slide from one to the other.
        let favorites = self.cx.state.navigation == Navigation::Favorites;
        let list_key = |id: &str| key(&format!("{favorites}/{}/{id}", self.s.filter));
        // Rows that went shrink away under those there.
        for ghost in &self.s.dms.ghosts {
            let height = ghost.row.height();
            if now.saturating_duration_since(ghost.at) > GHOSTS || !near(ghost.to, height) {
                continue;
            }
            let row = drift(ghost.to, ghost.to, middle(&ghost.row))
                .shown(false)
                .start(Some(Start {
                    at: ghost.at,
                    from: None,
                }))
                .card(self.dm_card(self.cx.look.theme.raised))
                .wrap(self.dm_tile(&ghost.row));
            rows.push(list_key(&ghost.row.key()), ghost.to, height, row);
        }
        let moving = self.s.dm_moving.as_ref();
        let mut carried = None;
        let mut top = 0.0;
        for row in &self.s.rows {
            let (to, height) = (top, row.height());
            top += height;
            let lifted = if self.s.own.as_ref().is_some_and(|own| own.holds(row)) {
                self.own_lifted()
            } else {
                moving
                    .filter(|moving| matches!(row, SideRow::Room(room) if room.id == moving.held))
                    .map(|moving| self.dm_lifted(moving))
            };
            let held = lifted.is_some();
            if !held && !near(to, height) {
                continue;
            }
            let id = row.key();
            // The one carried is always in view, wherever its place is;
            // the others picked with it go into it until it's let go.
            let at = if held {
                view.offset + view.height / 2.0
            } else {
                to
            };
            let along = moving.is_some_and(|moving| moving.rooms.contains(&id));
            let face = drift(at, to, middle(row))
                .shown(held || !along)
                .quiet(moving.is_some() || self.s.own_held())
                .start(self.s.dms.arrivals.get(&key(&id)).copied())
                .lifted(lifted)
                .card(self.dm_card(self.cx.look.theme.raised))
                .wrap(self.dm_tile(row));
            if held {
                carried = Some((list_key(&id), at, height, face));
            } else {
                rows.push(list_key(&id), at, height, face);
            }
        }
        if let Some((key, at, height, face)) = carried {
            rows.push(key, at, height, face);
        }
        rows
    }

    fn dm_card(self, color: iced::Color) -> Card {
        Card {
            inset: Padding {
                left: INSET,
                right: INSET,
                top: 0.0,
                bottom: GAP,
            },
            radius: ROW_RADIUS,
            color,
        }
    }

    /// A row, which swells and wobbles as something is held over it or let
    /// go into it.
    fn dm_tile(self, row: &'a SideRow) -> Element<'a, Message> {
        if self.s.own.is_some() {
            return self.own_row(row);
        }
        let id = row.key();
        let theme = self.cx.look.theme;
        let target = match row {
            SideRow::Room(room) => Some(DmTarget::Room(room.id.clone())),
            // Nothing is let go into the muted and quiet ones.
            SideRow::DmFolder { id, .. } if id != crate::quiet_chats::FOLDER => {
                Some(DmTarget::Folder(id.clone()))
            }
            SideRow::DmHeading => Some(DmTarget::Loose),
            _ => None,
        };
        let moving = self.s.dm_moving.as_ref();
        let kick = self.s.dms.kick.as_ref().filter(|(row, _)| *row == id);
        let face = self.side_row(row, None);
        // The shortcuts over the list, and its words with nothing in it,
        // take nothing and stay still.
        let Some(target) = target else {
            return face;
        };
        Tile {
            radius: ROW_RADIUS,
            accent: theme.accent,
            bright: 1.0,
            into: self.s.dm_aimed(&target),
            knocked: kick.map(|(_, at)| *at),
            held: moving.is_some_and(|moving| moving.held == id),
            picture: None,
            card: Some(self.dm_card(theme.active)),
        }
        .wrap(face)
    }

    /// What the row held needs to be carried.
    fn dm_lifted(self, moving: &'a arrange::DmMoving) -> Lifted<'a, Message> {
        let rows = &self.s.rows;
        Lifted {
            moved: true,
            tucked: moving.hovered.is_some(),
            start: Message::Nothing,
            aim: Box::new(move |middle, outside| {
                let next = if outside {
                    None
                } else {
                    target_at(rows, &moving.rooms, middle)
                };
                if next == moving.hovered {
                    return None;
                }
                let (target, over) = match next {
                    Some(target) => (target, true),
                    None => (moving.hovered.clone()?, false),
                };
                Some(Message::Arrange(arrange::Event::OntoDm(target, over)))
            }),
        }
    }
}

/// The middle of a row's picture, which it grows and shrinks about.
fn middle(row: &SideRow) -> Point {
    let head = match row {
        SideRow::Room(room) => room.row_height(),
        _ => row.height() - GAP,
    };
    Point::new(INSET + 8.0 + 16.0, head / 2.0)
}
