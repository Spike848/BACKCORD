//! The list's rows gliding as a category folds or opens, or a channel comes
//! or goes: those that stay slide to their new places, those that come are
//! uncovered between them and those that go covered. [`Sidebar::take`]
//! works each one's way out once, as the rows change; the list
//! ([`crate::widgets::Rows`]) then moves by redraws alone. The people
//! under a voice channel do the same among themselves as they join and
//! leave ([`People`]), in step with the rows under them, and one who goes
//! from a channel to another flies there over the list ([`Flight`]).

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use backcord_core::{application::Navigation, chat::VoicePerson};

use super::{PERSON, Room, SideRow, Sidebar};
use crate::{
    app::key,
    sync::{MARGIN, Scroll},
    widgets::{GLIDE, Glide, Passing, motion::lasts, rail_motion, way_left},
};

/// Where the rows were made for, and their way to their places.
#[derive(Default)]
pub struct Unfold {
    place: Option<Navigation>,
    filter: String,
    moves: Option<Moves>,
    /// The people under each voice channel as the view last drew them, by
    /// the channel's key: the call's order is only known there.
    drawn: RefCell<HashMap<u64, Vec<Drawn>>>,
}

/// Someone under a voice channel as last drawn: their key, their place's
/// top among them, and how far off it they started, while they moved.
#[derive(Clone, Copy)]
struct Drawn {
    key: u64,
    top: f32,
    shift: f32,
}

/// Rows on their way, by key, and those leaving, each with where it ends.
pub(super) struct Moves {
    pub(super) start: Instant,
    /// How long the way takes.
    pub(super) lasts: Duration,
    glides: Ways,
    pub(super) leaving: Vec<(SideRow, f32, Glide)>,
    people: HashMap<u64, People>,
    pub(super) flights: Vec<Flight>,
}

/// Someone who went from a voice channel to another.
pub(super) struct Flight {
    pub(super) person: VoicePerson,
    /// The channel they went to.
    pub(super) room: String,
    /// Where they were drawn, from the list's top.
    from: f32,
    /// Where they're going, as the view last found it.
    to: Cell<f32>,
}

impl Flight {
    /// Their way to `to`.
    pub(super) fn glide(&self, to: f32) -> Glide {
        self.to.set(to);
        Glide {
            shift: self.from - to,
            within: None,
            passing: Passing::Flies,
        }
    }
}

/// How long the people in voice take to their places: a little longer than
/// a fold, so one who changes channel can be followed.
const PEOPLE: Duration = Duration::from_millis(320);

/// The people of a voice channel someone joined or left: where each was,
/// and those who left.
pub(super) struct People {
    was: Vec<Spot>,
    left: Vec<VoicePerson>,
}

/// The ways of rows, by key.
type Ways = HashMap<u64, Glide>;

/// The most people drawn leaving one channel at once.
const MOST_LEAVING: usize = 32;

impl People {
    /// The way of each of those in it now, by key, for `keys` in the order
    /// they show, and those who left, each with where they end.
    pub(super) fn ways(&self, keys: &[u64]) -> (Ways, Vec<(&VoicePerson, f32, Glide)>) {
        let is: Vec<Spot> = keys
            .iter()
            .enumerate()
            .map(|(index, key)| Spot {
                key: *key,
                top: index as f32 * PERSON,
                height: PERSON,
            })
            .collect();
        let ends = |spots: &[Spot]| spots.len() as f32 * PERSON;
        let (glides, going) = ways(
            (&self.was, ends(&self.was)),
            (&is, ends(&is)),
            0.0,
            f32::INFINITY,
        );
        let leaving = going
            .into_iter()
            .filter_map(|(index, top, glide)| {
                let gone = self.was.get(index)?.key;
                let person = self.left.iter().find(|person| key(&person.id) == gone)?;
                Some((person, top, glide))
            })
            .take(MOST_LEAVING)
            .collect();
        (glides, leaving)
    }
}

impl Unfold {
    /// The rows that come next are another list's: none moves there.
    pub(super) fn forget(&mut self) {
        self.place = None;
    }

    /// The rows' way, until they're there.
    pub(super) fn playing(&self) -> Option<&Moves> {
        self.moves
            .as_ref()
            .filter(|moves| moves.start.elapsed() < moves.lasts)
    }

    /// The people under the voice channel `room`, by key in the order they
    /// show, are drawn with `glides`: where they go from when it changes.
    pub(super) fn drew(&self, room: &str, keys: &[u64], glides: Option<&Ways>) {
        if !rail_motion::lively() {
            return;
        }
        let mut drawn = self.drawn.borrow_mut();
        let people = drawn.entry(key(room)).or_default();
        people.clear();
        people.extend(keys.iter().enumerate().map(|(index, key)| {
            Drawn {
                key: *key,
                top: index as f32 * PERSON,
                shift: glides
                    .and_then(|glides| glides.get(key))
                    .map_or(0.0, |glide| glide.shift),
            }
        }));
    }

    /// Where someone is drawn among those under the voice channel `room`.
    pub(super) fn place_in(&self, room: &str, person: &str) -> Option<f32> {
        let (drawn, person) = (self.drawn.borrow(), key(person));
        let mut people = drawn.get(&key(room))?.iter();
        people
            .find(|drawn| drawn.key == person)
            .map(|drawn| drawn.top)
    }

    /// Who last flew to another voice channel, and to which, by id.
    #[cfg(test)]
    pub(crate) fn flew(&self) -> Vec<(String, String)> {
        self.moves.as_ref().map_or_else(Vec::new, |moves| {
            let flights = moves.flights.iter();
            flights
                .map(|flight| (flight.person.id.clone(), flight.room.clone()))
                .collect()
        })
    }

    /// Who last left the voice channel `room`, by id.
    #[cfg(test)]
    pub(crate) fn left(&self, room: &str) -> Vec<String> {
        let people = self.moves.as_ref().and_then(|moves| moves.people(room));
        people.map_or_else(Vec::new, |people| {
            people.left.iter().map(|person| person.id.clone()).collect()
        })
    }

    /// The keys of the rows last sent on their way out.
    #[cfg(test)]
    pub(crate) fn sent_out(&self) -> Vec<String> {
        self.moves.as_ref().map_or_else(Vec::new, |moves| {
            moves.leaving.iter().map(|(row, ..)| row.key()).collect()
        })
    }
}

impl Moves {
    pub(super) fn glide(&self, key: u64) -> Option<Glide> {
        self.glides.get(&key).copied()
    }

    /// Whether someone is on their way to the voice channel `room`.
    pub(super) fn awaits(&self, room: &str, person: &str) -> bool {
        self.flights
            .iter()
            .any(|flight| flight.room == room && flight.person.id == person)
    }

    /// Whether someone is on their way from the voice channel `room`.
    pub(super) fn flown(&self, room: &str, person: &str) -> bool {
        self.flights
            .iter()
            .any(|flight| flight.room != room && flight.person.id == person)
    }

    /// Where `room`'s row ends, when it's one on its way out.
    pub(super) fn leaves(&self, room: &Room) -> Option<f32> {
        self.leaving.iter().find_map(|(row, top, _)| {
            room_of(row)
                .is_some_and(|leaving| std::ptr::eq(leaving, room))
                .then_some(*top)
        })
    }

    /// The people of the voice channel `room`, while they move.
    pub(super) fn people(&self, room: &str) -> Option<&People> {
        self.people.get(&key(room))
    }
}

impl Sidebar {
    /// Takes the rows just made for `place`. They glide to their places
    /// when they're the same list changed, `glides` says the theme lets
    /// them, and the window's animations play. The DMs' and the Favorites'
    /// are on springs of their own (`dm_motion.rs`).
    pub(crate) fn take(&mut self, rows: Vec<SideRow>, place: &Navigation, glides: bool) {
        let same = self.unfold.place.as_ref() == Some(place) && self.unfold.filter == self.filter;
        if !same {
            self.unfold.place = Some(place.clone());
            self.unfold.filter.clone_from(&self.filter);
            self.unfold.drawn.get_mut().clear();
            // What's held is a row of the list that was there.
            self.dm_moving = None;
        }
        let listed = |rows: &[SideRow]| rows.iter().any(|row| matches!(row, SideRow::Room(_)));
        let drifts = super::dm_motion::drifts(place) || self.own.is_some();
        let springs = drifts && glides && same;
        let glides = glides
            && same
            && !drifts
            && rail_motion::lively()
            && listed(&self.rows)
            && listed(&rows);
        let seen = self.viewport();
        let scrolled = seen.offset;
        let old = std::mem::replace(&mut self.rows, rows);
        if !glides {
            // The people in a favorite's voice still come and go.
            let now = Instant::now();
            let people = if springs && rail_motion::lively() {
                let drawn = self.unfold.drawn.borrow();
                people(&old, &self.rows, self.unfold.playing(), &drawn, now)
            } else {
                HashMap::new()
            };
            if !people.is_empty() {
                self.unfold.moves = Some(Moves {
                    start: now,
                    lasts: lasts(PEOPLE),
                    glides: HashMap::new(),
                    leaving: Vec::new(),
                    people,
                    flights: Vec::new(),
                });
            } else if !springs || self.unfold.playing().is_none() {
                self.unfold.moves = None;
            }
            self.dms.regroup(old, &self.rows, seen, springs);
        } else if !same_places(&old, &self.rows) {
            let view = self.viewport();
            let before = self.unfold.playing();
            let now = Instant::now();
            let drawn = self.unfold.drawn.borrow();
            let mut people = people(&old, &self.rows, before, &drawn, now);
            let by = view.offset - scrolled;
            let flights = flights(&old, &self.rows, before, &drawn, &people, (view, by), now);
            drop(drawn);
            // They're drawn once, on their way.
            for moved in people.values_mut() {
                moved
                    .left
                    .retain(|person| !flights.iter().any(|flight| flight.person.id == person.id));
            }
            let mut next = moves(old, &self.rows, before, view, by, now);
            if !people.is_empty() {
                next.lasts = lasts(PEOPLE);
            }
            next.people = people;
            next.flights = flights;
            self.unfold.moves = Some(next);
        }
    }
}

/// Whether both lists hold the same rows in the same places, whatever they
/// show: nothing moves, and what's moving goes on.
fn same_places(old: &[SideRow], new: &[SideRow]) -> bool {
    old.len() == new.len()
        && old.iter().zip(new).all(|(old, new)| {
            old.height() == new.height()
                && match (old, new) {
                    (SideRow::Room(old), SideRow::Room(new)) => {
                        old.id == new.id && same_people(old, new)
                    }
                    _ => old.key() == new.key(),
                }
        })
}

/// Whether the same people are listed under both, in the same order.
fn same_people(old: &Room, new: &Room) -> bool {
    old.people.len() == new.people.len()
        && old
            .people
            .iter()
            .zip(&new.people)
            .all(|(old, new)| old.id == new.id)
}

/// The channel a row shows, if it's one's.
fn room_of(row: &SideRow) -> Option<&Room> {
    match row {
        SideRow::Room(room) => Some(room),
        _ => None,
    }
}

/// How much of `before`'s way is left at `now`.
fn left_of(before: Option<&Moves>, now: Instant) -> f32 {
    before.map_or(0.0, |moves| way_left(moves.start, now, moves.lasts))
}

/// The people of each voice channel of `new` who joined or left since
/// `old`, or still moved as `before` has them, from where they were
/// `drawn`.
fn people(
    old: &[SideRow],
    new: &[SideRow],
    before: Option<&Moves>,
    drawn: &HashMap<u64, Vec<Drawn>>,
    now: Instant,
) -> HashMap<u64, People> {
    let were: HashMap<&str, &Room> = old
        .iter()
        .filter_map(room_of)
        .map(|room| (room.id.as_str(), room))
        .collect();
    let left = left_of(before, now);
    let mut moving = HashMap::new();
    for room in new.iter().filter_map(room_of) {
        let Some(were) = were.get(room.id.as_str()) else {
            continue;
        };
        let still = before.is_some_and(|moves| moves.people(&room.id).is_some());
        if !still && same_people(were, room) {
            continue;
        }
        let at = key(&room.id);
        let was: Vec<Spot> = match drawn.get(&at) {
            _ if were.people.is_empty() => Vec::new(),
            Some(drawn) if drawn.len() == were.people.len() => drawn
                .iter()
                .map(|drawn| Spot {
                    key: drawn.key,
                    top: drawn.top + drawn.shift * left,
                    height: PERSON,
                })
                .collect(),
            // Never drawn: out of view.
            _ => continue,
        };
        let here: HashSet<&str> = room
            .people
            .iter()
            .map(|person| person.id.as_str())
            .collect();
        let gone = were
            .people
            .iter()
            .filter(|person| !here.contains(person.id.as_str()))
            .cloned()
            .collect();
        moving.insert(at, People { was, left: gone });
    }
    moving
}

/// Those of `old` who went to another voice channel of `new`, from where
/// they were drawn, or are on their way still as `before` has them, where
/// `view` may show them, its offset changed by as much with the rows. A channel not in `moved` was never drawn: its
/// people are just there.
fn flights(
    old: &[SideRow],
    new: &[SideRow],
    before: Option<&Moves>,
    drawn: &HashMap<u64, Vec<Drawn>>,
    moved: &HashMap<u64, People>,
    (view, scrolled): (Scroll, f32),
    now: Instant,
) -> Vec<Flight> {
    if moved.is_empty() {
        return Vec::new();
    }
    let left = left_of(before, now);
    // Where each was: their channel, and their row's top.
    let mut were: HashMap<&str, (&str, f32)> = HashMap::new();
    let (spots, _) = spots(old);
    for (row, spot) in old.iter().zip(spots) {
        let Some(room) = room_of(row) else {
            continue;
        };
        let glide = before.and_then(|moves| moves.glide(spot.key));
        let top = spot.top + room.people_offset() + glide.map_or(0.0, |glide| glide.shift * left);
        let drawn = drawn.get(&key(&room.id));
        for (index, person) in room.people.iter().enumerate() {
            let at = key(&person.id);
            let place = drawn.and_then(|drawn| drawn.iter().find(|drawn| drawn.key == at));
            let place = place.map_or(index as f32 * PERSON, |drawn| {
                drawn.top + drawn.shift * left
            });
            were.insert(&person.id, (&room.id, top + place));
        }
    }
    let flying = before.map_or(&[][..], |moves| &moves.flights[..]);
    let (spots, _) = self::spots(new);
    let mut flights = Vec::new();
    for (row, spot) in new.iter().zip(spots) {
        let Some(room) = room_of(row).filter(|room| moved.contains_key(&key(&room.id))) else {
            continue;
        };
        let to = spot.top + room.people_offset();
        for (index, person) in room.people.iter().enumerate() {
            let Some(&(was, from)) = were.get(person.id.as_str()) else {
                continue;
            };
            let still = flying
                .iter()
                .find(|flight| flight.person.id == person.id && flight.room == was);
            let from = still.map_or(from, |flight| {
                let to = flight.to.get();
                to + (flight.from - to) * left
            });
            if was == room.id && still.is_none() {
                continue;
            }
            let from = from + scrolled;
            let to = to + index as f32 * PERSON;
            if near(view, (from.min(to), from.max(to) + PERSON)) && flights.len() < MOST_LEAVING {
                flights.push(Flight {
                    person: person.clone(),
                    room: room.id.clone(),
                    from,
                    to: Cell::new(to),
                });
            }
        }
    }
    flights
}

/// A row's place in its list.
#[derive(Clone, Copy)]
struct Spot {
    key: u64,
    top: f32,
    height: f32,
}

/// Each row's place, one after another, and the last one's bottom.
fn spots(rows: &[SideRow]) -> (Vec<Spot>, f32) {
    let mut top = 0.0;
    let spots = rows
        .iter()
        .map(|row| {
            let spot = Spot {
                key: key(&row.key()),
                top,
                height: row.height(),
            };
            top += spot.height;
            spot
        })
        .collect();
    (spots, top)
}

/// The way of the rows of `old`, drawn as `before` has them, to those of
/// `new`, seen in `view`, whose offset changed by `scrolled` with them.
fn moves(
    old: Vec<SideRow>,
    new: &[SideRow],
    before: Option<&Moves>,
    view: Scroll,
    scrolled: f32,
    now: Instant,
) -> Moves {
    let (mut was, was_end) = spots(&old);
    let (is, is_end) = spots(new);
    // From where they're drawn now, when they were still on their way.
    let left = left_of(before, now);
    for spot in &mut was {
        let shift = before
            .and_then(|moves| moves.glide(spot.key))
            .map_or(0.0, |glide| glide.shift * left);
        spot.top += shift + scrolled;
    }
    // No further than the view is tall: a long category's rows needn't all
    // be built to go by.
    let far = view.height.max(0.0) + MARGIN;
    let (glides, going) = ways((&was, was_end), (&is, is_end), scrolled, far);
    let mut going = going.into_iter().peekable();
    let mut leaving = Vec::new();
    for (index, row) in old.into_iter().enumerate() {
        if let Some((_, top, glide)) = going.next_if(|(gone, ..)| *gone == index)
            && near(view, glide.reach(top, row.height()))
        {
            leaving.push((row, top, glide));
        }
    }
    Moves {
        start: now,
        lasts: lasts(GLIDE),
        glides,
        leaving,
        people: HashMap::new(),
        flights: Vec::new(),
    }
}

/// The ways of the rows drawn at `was` to those at `is`, each list with its
/// end, once it scrolled by `scrolled`, none further than `far`: of those in
/// `is`, by key, and of those gone from it, by their place in `was`, in
/// order, each with where it ends.
fn ways(
    (was, was_end): (&[Spot], f32),
    (is, is_end): (&[Spot], f32),
    scrolled: f32,
    far: f32,
) -> (Ways, Vec<(usize, f32, Glide)>) {
    let old_at: HashMap<u64, Spot> = was.iter().map(|spot| (spot.key, *spot)).collect();
    let new_at: HashMap<u64, Spot> = is.iter().map(|spot| (spot.key, *spot)).collect();
    let shift = |from: f32, to: f32| (from - to).clamp(-far, far);
    let end_shift = shift(was_end + scrolled, is_end);
    let mut glides = HashMap::new();

    // Those that stay, and between them those that come.
    let mut edge = shift(scrolled, 0.0);
    let mut index = 0;
    while let Some(spot) = is.get(index) {
        if let Some(from) = old_at.get(&spot.key) {
            let shift = shift(from.top, spot.top);
            let start = spot.top + shift;
            let grows = spot.height > from.height;
            if shift != 0.0 || grows {
                glides.insert(
                    spot.key,
                    Glide {
                        shift,
                        within: grows.then_some([
                            (start, start + from.height),
                            (spot.top, spot.top + spot.height),
                        ]),
                        passing: Passing::Stays,
                    },
                );
            }
            edge = start + from.height;
            index += 1;
            continue;
        }
        let end = is[index..]
            .iter()
            .position(|spot| old_at.contains_key(&spot.key))
            .map_or(is.len(), |run| index + run);
        let (next_from, next_to) = match is.get(end) {
            Some(next) => (next.top + shift(old_at[&next.key].top, next.top), next.top),
            None => (is_end + end_shift, is_end),
        };
        let glide = Glide {
            shift: edge - spot.top,
            within: Some([(edge, next_from.max(edge)), (spot.top, next_to)]),
            passing: Passing::Comes,
        };
        glides.extend(is[index..end].iter().map(|spot| (spot.key, glide)));
        index = end;
    }

    // Those that go, between the ones that stay around them.
    let mut going = Vec::new();
    let mut edges = (shift(scrolled, 0.0), 0.0);
    let mut run: Option<(f32, Glide)> = None;
    for (index, spot) in was.iter().enumerate() {
        if let Some(to) = new_at.get(&spot.key) {
            let start = to.top + shift(spot.top, to.top);
            edges = (start + spot.height, to.top + to.height);
            run = None;
            continue;
        }
        let (first, glide) = *run.get_or_insert_with(|| {
            let next = was[index..].iter().find_map(|spot| {
                let to = new_at.get(&spot.key)?;
                Some((to.top + shift(spot.top, to.top), to.top))
            });
            let (next_from, next_to) = next.unwrap_or((is_end + end_shift, is_end));
            let glide = Glide {
                shift: edges.0 - edges.1,
                within: Some([
                    (edges.0, next_from.max(edges.0)),
                    (edges.1, next_to.max(edges.1)),
                ]),
                passing: Passing::Leaves,
            };
            (spot.top, glide)
        });
        going.push((index, edges.1 + spot.top - first, glide));
    }
    (glides, going)
}

/// Whether what goes from `top` to `bottom` comes near the view.
pub(super) fn near(view: Scroll, (top, bottom): (f32, f32)) -> bool {
    bottom >= view.offset - MARGIN && top <= view.offset + view.height + MARGIN
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn rows(names: &[&str]) -> Vec<SideRow> {
        names
            .iter()
            .map(|name| SideRow::Heading {
                name: (*name).into(),
                fold: (*name).into(),
                collapsed: false,
            })
            .collect()
    }

    fn of(moves: &Moves, name: &str) -> Option<Glide> {
        moves.glide(key(&format!("heading:{name}")))
    }

    fn view() -> Scroll {
        Scroll::new(600.0)
    }

    #[test]
    fn what_folds_is_covered_as_the_rows_under_it_slide_up() {
        let (old, new) = (rows(&["a", "b", "c", "d"]), rows(&["a", "d"]));
        let tall = old[0].height();
        let moves = moves(old, &new, None, view(), 0.0, Instant::now());
        assert_eq!(of(&moves, "a"), None, "over it, still");
        let below = of(&moves, "d").expect("slides");
        assert_eq!((below.shift, below.passing), (2.0 * tall, Passing::Stays));
        let gone: Vec<_> = moves
            .leaving
            .iter()
            .map(|(row, top, glide)| (row.key(), *top, glide.shift, glide.within))
            .collect();
        let part = Some([(tall, 3.0 * tall), (tall, tall)]);
        assert_eq!(
            gone,
            [
                ("heading:b".to_owned(), tall, 0.0, part),
                ("heading:c".to_owned(), 2.0 * tall, 0.0, part),
            ]
        );
    }

    #[test]
    fn what_opens_is_uncovered_as_the_rows_under_it_slide_down() {
        let (old, new) = (rows(&["a", "d"]), rows(&["a", "b", "c", "d"]));
        let tall = old[0].height();
        let moves = moves(old, &new, None, view(), 0.0, Instant::now());
        assert!(moves.leaving.is_empty());
        assert_eq!(of(&moves, "d").expect("slides").shift, -2.0 * tall);
        let comes = of(&moves, "c").expect("comes");
        assert_eq!((comes.shift, comes.passing), (0.0, Passing::Comes));
        assert_eq!(comes.within, Some([(tall, tall), (tall, 3.0 * tall)]));
    }

    #[test]
    fn a_fold_turned_back_goes_on_from_where_the_rows_are() {
        let start = Instant::now();
        let (open, shut) = (rows(&["a", "b", "d"]), rows(&["a", "d"]));
        let tall = open[0].height();
        let first = moves(open.clone(), &shut, None, view(), 0.0, start);
        let half = start + Duration::from_millis(80);
        let back = moves(shut, &open, Some(&first), view(), 0.0, half);
        let shift = of(&back, "d").expect("slides back").shift;
        assert!(shift < 0.0 && shift > -tall, "{shift}");
    }

    #[test]
    fn a_long_category_goes_no_further_than_the_view_is_tall() {
        let names: Vec<String> = (0..500).map(|at| format!("n{at}")).collect();
        let mut long = vec!["a"];
        long.extend(names.iter().map(String::as_str));
        long.push("d");
        let moves = moves(
            rows(&long),
            &rows(&["a", "d"]),
            None,
            view(),
            0.0,
            Instant::now(),
        );
        assert_eq!(of(&moves, "d").expect("slides").shift, 600.0 + MARGIN);
        assert!(moves.leaving.len() < 100, "{}", moves.leaving.len());
    }

    fn keys(names: &[&str]) -> Vec<u64> {
        names.iter().map(|name| key(name)).collect()
    }

    /// Someone leaves from between two and someone else joins last: the one
    /// under slides up as they fade where they were, the new one fades in.
    #[test]
    fn who_leaves_a_voice_channel_fades_as_those_under_close_the_gap() {
        let was = keys(&["ann", "bob", "cid"]);
        let was = was.into_iter().enumerate().map(|(index, key)| Spot {
            key,
            top: index as f32 * PERSON,
            height: PERSON,
        });
        let bob = VoicePerson {
            id: "bob".into(),
            ..Default::default()
        };
        let people = People {
            was: was.collect(),
            left: vec![bob],
        };
        let (glides, leaving) = people.ways(&keys(&["ann", "cid", "dee"]));
        assert_eq!(glides.get(&key("ann")), None, "over them, still");
        let cid = glides[&key("cid")];
        assert_eq!((cid.shift, cid.passing), (PERSON, Passing::Stays));
        assert_eq!(glides[&key("dee")].passing, Passing::Comes);
        let [(person, top, glide)] = leaving[..] else {
            panic!("one leaves");
        };
        assert_eq!((person.id.as_str(), top), ("bob", PERSON));
        assert_eq!((glide.shift, glide.passing), (0.0, Passing::Leaves));
    }

    #[test]
    fn rows_that_only_look_different_dont_move() {
        let mut marked = rows(&["a", "b"]);
        if let SideRow::Heading { collapsed, .. } = &mut marked[1] {
            *collapsed = true;
        }
        assert!(same_places(&rows(&["a", "b"]), &marked));
        assert!(!same_places(&rows(&["a", "b"]), &rows(&["b", "a"])));
    }
}
