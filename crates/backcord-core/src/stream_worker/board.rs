//! A whiteboard shared as a stream: strokes the window sends, drawn here on
//! a paper, which is captured as a screen is. Only a change makes a frame.

use super::*;
use crate::ink::{Edit, Paint, Stroke};

/// The board's own size, of which a stream may show less.
pub const BOARD: (u32, u32) = (2560, 1440);
/// Its paper, light and easy on the eyes.
pub const PAPER: u32 = 0x00FA_FAF7;

/// A change goes out this many times more, this far apart, as an encoder
/// may hold a frame back; then nothing does.
const AGAIN: u8 = 2;
const AGAIN_AFTER: Duration = Duration::from_millis(50);
/// How far apart they go while the stream can't be encrypted yet, and so
/// reaches nobody.
const WITHHELD_EVERY: Duration = Duration::from_millis(500);

/// What's drawn on the board, and whether it's still to be sent.
pub(super) struct Board {
    strokes: Vec<Stroke>,
    paint: Paint,
    changed: bool,
    again: u8,
    sent: Option<Instant>,
    scratch: Vec<u8>,
}

impl Board {
    pub(super) fn new() -> Self {
        Self {
            strokes: Vec::new(),
            paint: Paint::new(BOARD.0, BOARD.1, Some(PAPER)),
            changed: true,
            again: 0,
            sent: None,
            scratch: Vec::new(),
        }
    }

    pub(super) fn edit(&mut self, edit: Edit) {
        self.paint.change(&mut self.strokes, edit);
        self.changed = true;
    }

    /// It's to be sent again though nothing on it changed.
    pub(super) fn renew(&mut self) {
        self.changed = true;
    }

    /// Whether a frame of it goes out at `now`.
    fn due(&mut self, now: Instant) -> bool {
        if std::mem::take(&mut self.changed) {
            self.again = AGAIN;
        } else if self.again > 0
            && self
                .sent
                .is_none_or(|at| now.saturating_duration_since(at) >= AGAIN_AFTER)
        {
            self.again -= 1;
        } else {
            return false;
        }
        self.sent = Some(now);
        true
    }

    /// The part `view` has, fitting `most`.
    fn picture(&mut self, view: View, most: (u32, u32)) -> I420Buffer {
        self.paint.refresh(&self.strokes);
        cut(
            self.paint.with_spare_row(),
            BOARD.0 * 4,
            BOARD,
            most,
            view,
            &mut self.scratch,
        )
    }
}

impl Sink {
    /// The stream waits for a frame: its server is only known now, someone
    /// comes to watch, or it goes on in another codec. Where nothing moves
    /// none would come. Left as it is, for the frame to answer.
    fn stream_waits(&self) -> bool {
        self.server.is_some()
            || self.video.as_ref().is_some_and(|video| {
                let codec = video.sender.codec();
                self.reopen
                    || video.sender.wants_keyframe()
                    || codec.is_some_and(|codec| codec != video.encoder.codec())
            })
    }

    /// Discord's preview is due, or a browser watching lacks the picture.
    fn copies_wait(&self) -> bool {
        self.preview_due.is_some_and(|due| due <= Instant::now()) || crate::browser_share::missing()
    }

    /// The board's next frame, fitting `most`: its `first`, or where it
    /// changed, viewers are moved about it or one is waited for; none
    /// otherwise.
    pub(super) fn board_frame(
        &mut self,
        most: (u32, u32),
        first: bool,
    ) -> Option<Result<I420Buffer>> {
        self.heed();
        let now = Instant::now();
        let turned = self.showing.turned(now);
        let paused = self.showing.paused();
        let withheld = |video: &Video| video.sender.withheld();
        let withheld = self.video.as_ref().is_some_and(withheld);
        let waited = !paused && self.stream_waits();
        let copied = !paused && self.copies_wait();
        let board = self.showing.board.as_mut()?;
        let late = |at: Instant| now.saturating_duration_since(at) >= WITHHELD_EVERY;
        if waited || (withheld && board.sent.is_none_or(late)) {
            board.renew();
        }
        // Not renewed for a copy: its repeats would come too soon to be
        // copied, and have another waited for.
        let due = board.due(now) || copied;
        if !first && !due && turned.is_none() {
            return None;
        }
        let view = turned
            .or_else(|| self.showing.take_view(now))
            .unwrap_or(View::WHOLE);
        let mut picture = self.showing.board.as_mut()?.picture(view, most);
        Some(self.frame(&mut picture, now).map(|()| picture))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ink::{Tool, spot};

    fn line() -> Stroke {
        Stroke {
            tool: Tool::Line,
            colour: 0,
            width: 200,
            spots: vec![spot(0.0, 0.5), spot(1.0, 0.5)],
        }
    }

    /// The middle's brightness in a picture.
    fn middle(picture: &I420Buffer) -> u8 {
        let (width, height) = (picture.width() as usize, picture.height() as usize);
        picture.data().0[height / 2 * picture.strides().0 as usize + width / 2]
    }

    #[test]
    fn a_board_is_sent_as_it_changes_and_never_at_rest() {
        let mut board = Board::new();
        let start = Instant::now();
        assert!(board.due(start), "empty, at first");
        assert!(!board.due(start));
        let mut at = start;
        let mut sent = 0;
        for _ in 0..100 {
            at += AGAIN_AFTER;
            sent += u32::from(board.due(at));
        }
        assert_eq!(sent, u32::from(AGAIN));
        board.edit(Edit::Add(line()));
        assert!(board.due(at));
        assert!(!board.due(at));
        at += Duration::from_secs(60);
        assert!(board.due(at) && !board.due(at));
    }

    #[test]
    fn only_another_size_takes_the_board_anew() {
        assert!(captured_again(&Source::Board, true, false, false, false));
        assert!(!captured_again(&Source::Board, false, true, true, false));
    }

    #[test]
    fn what_is_drawn_is_in_the_picture_at_the_size_asked() {
        let mut board = Board::new();
        let empty = board.picture(View::WHOLE, (1280, 720));
        assert_eq!((empty.width(), empty.height()), (1280, 720));
        assert!(middle(&empty) > 200);
        board.edit(Edit::Show(vec![line()]));
        assert!(middle(&board.picture(View::WHOLE, (1280, 720))) < 40);
        // Parts of it off the line, its last rows and columns too.
        let near = |x, y| View { x, y, zoom: 4.0 };
        let above = board.picture(near(0.125, 0.125), (1920, 1080));
        assert_eq!((above.width(), above.height()), (1920, 1080));
        assert!(middle(&above) > 200);
        let last = board.picture(near(0.875, 0.875), (1280, 720));
        assert!(middle(&last) > 200);
        board.edit(Edit::Undo);
        assert!(middle(&board.picture(View::WHOLE, (1280, 720))) > 200);
    }

    /// Discord names the server seconds after the first frame, once the
    /// board has come to rest: one more goes out, for the stream to start.
    #[test]
    fn a_board_at_rest_gives_the_frame_the_stream_waits_for() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (mut sink, controls) = super::super::showing::tests::sink(&frames);
        sink.showing.start_board();
        let most = (640, 360);
        assert!(sink.board_frame(most, true).is_some());
        let rest = |sink: &mut Sink| {
            let board = sink.showing.board.as_mut().unwrap();
            (board.changed, board.again) = (false, 0);
        };
        rest(&mut sink);
        assert!(sink.board_frame(most, false).is_none());
        // One of no user, which the frame finds as it starts the stream.
        let server = StreamServer {
            stream_key: String::new(),
            user_id: String::new(),
            session_id: String::new(),
            rtc_server_id: String::new(),
            token: String::new(),
            endpoint: String::new(),
            dave_key: None,
        };
        controls.send(Control::Send(server)).unwrap();
        sink.check(&mut |_| {}).unwrap();
        let sent = sink.board_frame(most, false);
        assert!(sent.is_some_and(|sent| sent.is_err()));
        assert!(sink.server.is_none(), "taken");
        rest(&mut sink);
        // The preview Discord shows is made of a board at rest too.
        sink.preview_due = Some(Instant::now());
        assert!(sink.board_frame(most, false).is_some());
        assert!(sink.thumbnail.is_some());
        rest(&mut sink);
        assert!(sink.board_frame(most, false).is_none());
    }
}
