//! The list's rows gliding as a category folds or opens, or a channel comes
//! or goes: those that stay slide to their new places, those that come are
//! uncovered between them and those that go covered. [`Sidebar::take`]
//! works each one's way out once, as the rows change; the list
//! ([`crate::widgets::Rows`]) then moves by redraws alone.

use std::{collections::HashMap, time::Instant};

use backcord_core::application::Navigation;

use super::{SideRow, Sidebar};
use crate::{
    app::key,
    sync::{MARGIN, Scroll},
    widgets::{GLIDE, Glide, Passing, motion::shown, rail_motion},
};

/// Where the rows were made for, and their way to their places.
#[derive(Default)]
pub struct Unfold {
    place: Option<Navigation>,
    filter: String,
    moves: Option<Moves>,
}

/// Rows on their way, by key, and those leaving, each with where it ends.
pub(super) struct Moves {
    pub(super) start: Instant,
    glides: HashMap<u64, Glide>,
    pub(super) leaving: Vec<(SideRow, f32, Glide)>,
}

impl Unfold {
    /// The rows' way, until they're there.
    pub(super) fn playing(&self) -> Option<&Moves> {
        self.moves
            .as_ref()
            .filter(|moves| moves.start.elapsed() < GLIDE)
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
}

impl Sidebar {
    /// Takes the rows just made for `place`. They glide to their places
    /// when they're the same list changed, `glides` says the theme lets
    /// them, and the window's animations play. The DMs, which change order
    /// with each message, don't.
    pub(crate) fn take(&mut self, rows: Vec<SideRow>, place: &Navigation, glides: bool) {
        let same = self.unfold.place.as_ref() == Some(place) && self.unfold.filter == self.filter;
        if !same {
            self.unfold.place = Some(place.clone());
            self.unfold.filter.clone_from(&self.filter);
        }
        let listed = |rows: &[SideRow]| rows.iter().any(|row| matches!(row, SideRow::Room(_)));
        let glides = glides
            && same
            && *place != Navigation::DirectMessages
            && rail_motion::lively()
            && listed(&self.rows)
            && listed(&rows);
        let scrolled = self.viewport().offset;
        let old = std::mem::replace(&mut self.rows, rows);
        if !glides {
            self.unfold.moves = None;
        } else if !same_places(&old, &self.rows) {
            let view = self.viewport();
            let before = self.unfold.playing();
            self.unfold.moves = Some(moves(
                old,
                &self.rows,
                before,
                view,
                view.offset - scrolled,
                Instant::now(),
            ));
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
                    (SideRow::Room(old), SideRow::Room(new)) => old.id == new.id,
                    _ => old.key() == new.key(),
                }
        })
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
    let left = before.map_or(0.0, |moves| 1.0 - shown(moves.start, now, GLIDE));
    for spot in &mut was {
        let shift = before
            .and_then(|moves| moves.glide(spot.key))
            .map_or(0.0, |glide| glide.shift * left);
        spot.top += shift + scrolled;
    }
    let old_at: HashMap<u64, Spot> = was.iter().map(|spot| (spot.key, *spot)).collect();
    let new_at: HashMap<u64, Spot> = is.iter().map(|spot| (spot.key, *spot)).collect();
    // No further than the view is tall: a long category's rows needn't all
    // be built to go by.
    let far = view.height.max(0.0) + MARGIN;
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
    let mut leaving = Vec::new();
    let mut edges = (shift(scrolled, 0.0), 0.0);
    let mut run: Option<(f32, Glide)> = None;
    for (index, (row, spot)) in old.into_iter().zip(&was).enumerate() {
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
        let top = edges.1 + spot.top - first;
        if near(view, glide.reach(top, spot.height)) {
            leaving.push((row, top, glide));
        }
    }
    Moves {
        start: now,
        glides,
        leaving,
    }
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
