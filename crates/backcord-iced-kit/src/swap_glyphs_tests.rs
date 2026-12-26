//! The vendored cosmic-text's patch 6: a fallback font's glyphs put in the
//! missing ones' places in one walk are those its own way puts there.

#[path = "../../../vendor/cosmic-text/src/shape/swap_glyphs.rs"]
mod swap_glyphs;

use swap_glyphs::{one_by_one, swap_in};

/// A glyph: the start and end of its cluster, its font, and its place in the
/// cluster.
type Glyph = (usize, usize, usize, usize);

fn span(glyph: &Glyph) -> (usize, usize) {
    (glyph.0, glyph.1)
}

/// Numbers that look random, the same each run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).expect("31 bits") % most
    }
}

/// A run of `length` bytes as `font` shapes it: clusters of one to four
/// bytes, a ligature's or a letter's with its marks, of one to three glyphs
/// each, and where those it has no glyph for start, one in `lacks`.
fn shaped(
    dice: &mut Dice,
    (length, font, lacks): (usize, usize, usize),
    rtl: bool,
) -> (Vec<Glyph>, Vec<usize>) {
    let mut clusters = Vec::new();
    let mut start = 7;
    while start < 7 + length {
        let end = (start + 1 + dice.below(4)).min(7 + length);
        clusters.push((start, end));
        start = end;
    }
    if rtl {
        clusters.reverse();
    }
    let (mut glyphs, mut missing) = (Vec::new(), Vec::new());
    for (start, end) in clusters {
        let lacking = dice.below(lacks) == 0;
        for place in 0..=dice.below(3) {
            glyphs.push((start, end, font, place));
            if lacking {
                missing.push(start);
            }
        }
    }
    (glyphs, missing)
}

/// Fonts whose clusters differ, some without a place among those before, over
/// several fallbacks, left to right and right to left.
#[test]
fn fallback_glyphs_swapped_in_one_walk_are_those_swapped_one_by_one() {
    let mut dice = Dice(19);
    let mut swapped = 0;
    for round in 0..4_000 {
        let rtl = round % 2 == 1;
        let length = 1 + dice.below(40);
        let before = (0, 7, 99, 0);
        let (glyphs, mut missing) = shaped(&mut dice, (length, 0, 2), rtl);
        let mut one: Vec<Glyph> = std::iter::once(before).chain(glyphs).collect();
        let mut other = one.clone();
        let mut left = missing.clone();
        for font in 1..5 {
            let (fallback, lacking) = shaped(&mut dice, (length, font, 3), rtl);
            let given = fallback.clone();
            swap_in(&mut one, 1, given, &mut missing, &lacking, rtl, span);
            one_by_one(&mut other, 1, fallback, &mut left, &lacking, span);
            assert_eq!(one, other, "round {round}, font {font}");
            assert_eq!(missing, left, "round {round}, font {font}");
        }
        swapped += one.iter().filter(|glyph| (1..5).contains(&glyph.2)).count();
    }
    assert!(swapped > 4_000, "{swapped} glyphs of a fallback's");
}

/// Every letter another font's, as in Arabic under a Latin font.
#[test]
fn a_very_long_word_takes_a_fallback_fonts_glyphs_at_once() {
    let letters = 200_000;
    let word = |font| -> Vec<Glyph> {
        let starts = (0..letters).rev().map(|letter| letter * 2);
        starts.map(|start| (start, start + 2, font, 0)).collect()
    };
    let mut glyphs = word(0);
    let mut missing: Vec<usize> = glyphs.iter().map(|glyph| glyph.0).collect();
    let started = std::time::Instant::now();
    swap_in(&mut glyphs, 0, word(1), &mut missing, &[], true, span);
    let took = started.elapsed();
    assert!(took.as_secs() < 3, "{took:?}");
    assert!(missing.is_empty() && glyphs == word(1));
}
