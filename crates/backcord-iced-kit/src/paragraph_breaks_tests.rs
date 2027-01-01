//! The vendored cosmic-text's patch 7: a line that holds a paragraph's end
//! other than a line break, and two directions, is shaped.

use iced::advanced::graphics::text::{
    cosmic_text::{Attrs, Buffer, Metrics, Shaping},
    font_system,
};

/// A link's site name or an embed's footer, which somebody else writes, ended
/// BACKCORD as it was laid out, each time its channel was opened.
#[test]
fn two_directions_around_a_paragraphs_end_are_laid_out() {
    let mut fonts = font_system().write().expect("the fonts");
    for end in ['\u{2029}', '\u{85}', '\u{1c}', '\u{1d}', '\u{1e}'] {
        for text in [
            format!("abc{end}\u{5d0}\u{5d1}"),
            format!("\u{5d0}\u{5d1}{end}abc"),
            format!("abc{end}\u{627}\u{628}{end}def"),
        ] {
            let mut buffer = Buffer::new(fonts.raw(), Metrics::new(16.0, 20.0));
            buffer.set_text(fonts.raw(), &text, &Attrs::new(), Shaping::Advanced, None);
            buffer.shape_until_scroll(fonts.raw(), false);
            assert!(buffer.layout_runs().next().is_some(), "{text:?}");
        }
    }
}
