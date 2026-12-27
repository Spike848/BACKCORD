//! What shows nothing of this PC, so hides no chat.

use super::Source;

#[test]
fn only_a_whiteboard_and_a_video_file_show_nothing_of_this_pc() {
    assert!(Source::Board.apart());
    assert!(Source::File("film.mp4".into()).apart());
    for source in [Source::Screen, Source::TestPattern, Source::Blank] {
        assert!(!source.apart(), "{source:?}");
    }
}
