//! BACKCORD port (patch 6): puts a fallback font's glyphs in place of those
//! the fonts before it had none for. Stock looked for each cluster's place
//! from the run's start and moved the rest of the run over for each, so one
//! word of thousands of Arabic letters took a time that grew with the square
//! of its length. The glyphs come out as stock has them, one for one.
//!
//! It names none of the crate's types, so `crates/backcord-iced-kit` tests
//! it (`src/swap_glyphs_tests.rs`): the tests of a patched dependency don't
//! run with the workspace's.

extern crate alloc;

use self::alloc::vec::Vec;

/// Whether each cluster, by the `span` of text its glyphs are of, is whole
/// before the next, the way the text runs.
fn in_order<G>(glyphs: &[G], rtl: bool, span: &impl Fn(&G) -> (usize, usize)) -> bool {
    let filled = glyphs.iter().map(span).all(|(start, end)| start < end);
    filled
        && glyphs.windows(2).all(|pair| {
            let (one, next) = (span(&pair[0]), span(&pair[1]));
            one == next
                || if rtl {
                    next.1 <= one.0
                } else {
                    one.1 <= next.0
                }
        })
}

/// Puts the glyphs of `fallback` in `glyphs`, from its `from` on, for each
/// cluster that starts at one of `missing` and isn't one the fallback lacks
/// too (`lacking`), and takes what it covers out of `missing`.
pub(super) fn swap_in<G>(
    glyphs: &mut Vec<G>,
    from: usize,
    fallback: Vec<G>,
    missing: &mut Vec<usize>,
    lacking: &[usize],
    rtl: bool,
    span: impl Fn(&G) -> (usize, usize),
) {
    if !in_order(&glyphs[from..], rtl, &span) || !in_order(&fallback, rtl, &span) {
        return one_by_one(glyphs, from, fallback, missing, lacking, span);
    }
    let mut wanted = missing.clone();
    wanted.sort_unstable();
    let mut lacking = lacking.to_vec();
    lacking.sort_unstable();
    // The clusters it gives, and where their glyphs are in it.
    let mut given = Vec::new();
    let mut first = 0;
    while first < fallback.len() {
        let cluster = span(&fallback[first]);
        let same = fallback[first..]
            .iter()
            .take_while(|glyph| span(glyph) == cluster);
        let next = first + same.count();
        if wanted.binary_search(&cluster.0).is_ok() && lacking.binary_search(&cluster.0).is_err() {
            given.push((cluster, first..next));
        }
        first = next;
    }
    if given.is_empty() {
        return;
    }
    let mut covered: Vec<(usize, usize)> = given.iter().map(|(cluster, _)| *cluster).collect();
    covered.sort_unstable();
    missing.retain(|at| {
        let next = covered.partition_point(|(_, end)| end <= at);
        !covered.get(next).is_some_and(|(start, _)| start <= at)
    });
    let mut before = glyphs.split_off(from).into_iter().peekable();
    let mut fallback = fallback.into_iter().enumerate();
    // A cluster that ends inside one of the glyphs before has no place among
    // them, and goes last.
    let mut last = Vec::new();
    for ((start, end), places) in given {
        let within = |glyph: &G| {
            let (first, after) = span(glyph);
            first >= start && after <= end
        };
        let ahead = |glyph: &G| {
            let (first, after) = span(glyph);
            if rtl { after > end } else { first < start }
        };
        while let Some(glyph) = before.next_if(ahead) {
            glyphs.push(glyph);
        }
        let placed = before.next_if(within).is_some();
        while before.next_if(within).is_some() {}
        let new = fallback
            .by_ref()
            .skip_while(|(place, _)| *place < places.start)
            .take(places.len())
            .map(|(_, glyph)| glyph);
        if placed {
            glyphs.extend(new);
        } else {
            last.extend(new);
        }
    }
    glyphs.extend(before);
    glyphs.append(&mut last);
}

/// [`swap_in`] as stock does it, for clusters that aren't in order: those
/// left by one that had no place.
pub(super) fn one_by_one<G>(
    glyphs: &mut Vec<G>,
    from: usize,
    mut fallback: Vec<G>,
    missing: &mut Vec<usize>,
    lacking: &[usize],
    span: impl Fn(&G) -> (usize, usize),
) {
    let mut next = 0;
    while next < fallback.len() {
        let (start, end) = span(&fallback[next]);
        if !missing.contains(&start) || lacking.contains(&start) {
            next += 1;
            continue;
        }
        missing.retain(|at| *at < start || *at >= end);
        let within = |glyph: &G| {
            let (first, after) = span(glyph);
            first >= start && after <= end
        };
        let mut place = from;
        while place < glyphs.len() && !within(&glyphs[place]) {
            place += 1;
        }
        while place < glyphs.len() && within(&glyphs[place]) {
            glyphs.remove(place);
        }
        while next < fallback.len() && within(&fallback[next]) {
            glyphs.insert(place, fallback.remove(next));
            place += 1;
        }
    }
}
