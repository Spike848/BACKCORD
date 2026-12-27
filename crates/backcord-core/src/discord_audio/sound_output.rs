//! The soundboard's own speakers, when others than the call's are chosen:
//! the sounds go to a second output, opened as one plays and closed soon
//! after the last. Ones too slow to open for the sound that asked play it
//! with the call, and stay open for those after it. One output opens at a
//! time, whatever is chosen meanwhile. Speakers that aren't there, or go, leave the sounds to
//! the call's. The echo canceller hears the call's speakers alone.

use super::*;
use crate::{audio_io::Output, voice_limiter::Peaks};

/// The 20 ms frames without a sound after which the speakers close: 2 s.
const REST: u32 = 100;
/// The frames of silence written before a sound, so that a call's frame
/// that comes late leaves no gap in it: 40 ms.
const CUSHION: usize = 2;

const OPENING: u32 = 0;
const READY: u32 = 1;
const GONE: u32 = 2;

/// Where a call's frame puts the sounds playing.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Turn {
    /// In the call's mix.
    WithCall,
    /// Nowhere yet: their speakers are opening, and may still be in time.
    Wait,
    /// On their own speakers.
    Here,
}

struct Stream {
    speaker: String,
    frames: SyncSender<Vec<i16>>,
    state: Arc<AtomicU32>,
}

/// The soundboard's speakers, with none chosen the call's.
#[derive(Default)]
pub(super) struct Apart {
    speaker: Option<String>,
    stream: Option<Stream>,
    /// The stream took too long to open for a sound: none waits for it any
    /// more, and once open it stays so.
    late: bool,
    /// Frames since the last sound, or since the speakers opened.
    idle: u32,
    pub(super) peaks: Peaks,
}

impl Apart {
    /// Plays on `speaker` from now on, or with the call for none.
    pub(super) fn choose(&mut self, speaker: Option<&str>) {
        if self.speaker.as_deref() != speaker {
            self.speaker = speaker.map(str::to_owned);
            self.tidy();
        }
    }

    /// Lets go of speakers no longer chosen, but for ones still opening:
    /// their thread can't be stopped, and another would open beside it.
    fn tidy(&mut self) {
        let stale = self
            .stream
            .as_ref()
            .is_some_and(|stream| self.speaker.as_ref() != Some(&stream.speaker));
        if stale && self.state() != Some(OPENING) {
            self.stream = None;
        }
    }

    /// A 20 ms frame of the call, with sounds `playing` or none.
    pub(super) fn turn(&mut self, playing: bool) -> Turn {
        self.tidy();
        if !playing {
            match self.state() {
                Some(OPENING) => self.idle = 0,
                // Speakers that were gone are tried again at the next sound.
                Some(GONE) => self.stream = None,
                _ => {
                    self.idle = self.idle.saturating_add(1);
                    if self.idle > REST && !self.late {
                        self.stream = None;
                    }
                }
            }
            return Turn::WithCall;
        }
        self.idle = 0;
        let Some(speaker) = &self.speaker else {
            return Turn::WithCall;
        };
        if self.stream.is_none() {
            self.late = false;
            self.stream = Some(Stream::open(speaker.clone()));
        }
        // Others chosen before are still opening.
        let stale = self
            .stream
            .as_ref()
            .is_some_and(|stream| stream.speaker != *speaker);
        match self.state() {
            Some(OPENING) if !stale && !self.late => Turn::Wait,
            Some(READY) => Turn::Here,
            _ => Turn::WithCall,
        }
    }

    fn state(&self) -> Option<u32> {
        let stream = self.stream.as_ref()?;
        Some(stream.state.load(Ordering::Relaxed))
    }

    /// They take too long to open: sounds go with the call until they have.
    pub(super) fn give_up(&mut self) {
        self.late = true;
    }

    /// Queues a frame; with the queue full it's dropped, as the call's are.
    pub(super) fn send(&self, frame: Vec<i16>) {
        let Some(stream) = &self.stream else {
            recycle(frame);
            return;
        };
        if let Err(TrySendError::Full(frame) | TrySendError::Disconnected(frame)) =
            stream.frames.try_send(frame)
        {
            recycle(frame);
        }
    }

    /// Speakers opening, for a test to have ready or gone, and what they're
    /// sent.
    #[cfg(test)]
    pub(super) fn stand_in(&mut self) -> (Receiver<Vec<i16>>, Arc<AtomicU32>) {
        let (frames, sent) = mpsc::sync_channel(QUEUE);
        let state = Arc::new(AtomicU32::new(OPENING));
        self.late = false;
        self.stream = Some(Stream {
            speaker: self.speaker.clone().unwrap_or_default(),
            frames,
            state: state.clone(),
        });
        (sent, state)
    }
}

impl Stream {
    /// Opens `speaker` on a thread of its own, which plays what's sent
    /// until this is dropped.
    fn open(speaker: String) -> Self {
        let (frames, sent) = mpsc::sync_channel(QUEUE);
        let state = Arc::new(AtomicU32::new(OPENING));
        let told = state.clone();
        let device = speaker.clone();
        let started = thread::Builder::new()
            .name("backcord-soundboard-out".into())
            .spawn(move || {
                crate::audio_io::raise_thread_priority("soundboard");
                if let Err(error) = play(&device, &sent, &told) {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "the soundboard's speakers don't play; its sounds go with the call"
                    );
                }
                told.store(GONE, Ordering::Relaxed);
            });
        if let Err(error) = started {
            tracing::warn!(%error, "could not start the soundboard's speakers");
            state.store(GONE, Ordering::Relaxed);
        }
        Self {
            speaker,
            frames,
            state,
        }
    }
}

/// Plays the frames `sent` on `speaker` alone, never on others in its
/// place, until nobody sends any more.
fn play(speaker: &str, sent: &Receiver<Vec<i16>>, state: &AtomicU32) -> Result<()> {
    let mut output = Output::<i16>::open(
        Some(speaker),
        "Discord soundboard",
        SAMPLE_RATE,
        CHANNELS,
        Some(SPEAKER_QUEUE),
    )?;
    state.store(READY, Ordering::Relaxed);
    let mut dry = true;
    loop {
        match sent.recv_timeout(Duration::from_millis(100)) {
            Ok(frame) => {
                if std::mem::take(&mut dry) {
                    output.write(&[0; FRAME_SAMPLES * CUSHION])?;
                }
                let written = output.write(&frame);
                recycle(frame);
                written?;
            }
            Err(RecvTimeoutError::Timeout) => dry = true,
            Err(RecvTimeoutError::Disconnected) => return output.drain(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hearing() -> (Hearing, Receiver<Vec<i16>>) {
        let (ended, _) = tokio::sync::mpsc::unbounded_channel();
        let hearing = Hearing::new(ended);
        let (send, call) = mpsc::sync_channel(64);
        hearing.set_output(Some(send));
        (hearing, call)
    }

    fn loudest(frame: &[i16]) -> i16 {
        frame.iter().copied().max().unwrap_or(0)
    }

    /// Two frames of a sound, then of nothing.
    fn sound() -> Vec<i16> {
        vec![1_000; FRAME_SAMPLES * 2]
    }

    #[test]
    fn with_none_chosen_sounds_play_with_the_call() {
        let (hearing, call) = hearing();
        hearing.play(sound(), 1.0);
        hearing.tick(&[]);
        assert!(loudest(&call.try_recv().unwrap()) > 0);
        assert!(hearing.apart.lock().unwrap().stream.is_none(), "not opened");
    }

    #[test]
    fn sounds_alone_go_to_their_own_speakers() {
        let (hearing, call) = hearing();
        hearing.set_sound_speaker(Some("desk"));
        hearing.tick(&[]);
        assert!(
            hearing.apart.lock().unwrap().stream.is_none(),
            "no sound yet"
        );
        let (board, state) = hearing.apart.lock().unwrap().stand_in();
        call.try_recv().unwrap();

        // While they open the sound waits, and starts from its start.
        hearing.play(sound(), 1.0);
        hearing.tick(&[]);
        assert_eq!(loudest(&call.try_recv().unwrap()), 0);
        assert!(board.try_recv().is_err());
        assert_eq!(hearing.sounds.lock().unwrap()[0].at, 0);
        state.store(READY, Ordering::Relaxed);
        for _ in 0..2 {
            hearing.tick(&[]);
            assert!(loudest(&board.try_recv().unwrap()) > 0);
            assert_eq!(loudest(&call.try_recv().unwrap()), 0, "not in the call's");
        }
        // Voices never go there; nor does anything once deafened.
        let speech = vec![8_000i16; FRAME_SAMPLES];
        hearing.tick(&[(990_103, &speech)]);
        assert!(loudest(&call.try_recv().unwrap()) > 0);
        assert!(board.try_recv().is_err());
        hearing.play(sound(), 1.0);
        hearing.set_deafened(true);
        hearing.tick(&[]);
        assert!(board.try_recv().is_err());
    }

    #[test]
    fn speakers_that_go_leave_the_rest_of_the_sound_to_the_call() {
        let (hearing, call) = hearing();
        hearing.set_sound_speaker(Some("desk"));
        let (board, state) = hearing.apart.lock().unwrap().stand_in();
        state.store(READY, Ordering::Relaxed);
        hearing.play(sound(), 1.0);
        hearing.tick(&[]);
        assert!(board.try_recv().is_ok());
        call.try_recv().unwrap();
        state.store(GONE, Ordering::Relaxed);
        hearing.tick(&[]);
        assert!(loudest(&call.try_recv().unwrap()) > 0);
        hearing.tick(&[]);
        assert!(
            hearing.apart.lock().unwrap().stream.is_none(),
            "the next sound tries them again"
        );
        // Ones that never open hold a sound for a moment only.
        let (_board, _opening) = hearing.apart.lock().unwrap().stand_in();
        hearing.play(sound(), 1.0);
        while call.try_recv().is_ok() {}
        for _ in 0..=SOUND_WAITS {
            hearing.tick(&[]);
            while let Ok(frame) = call.try_recv() {
                if loudest(&frame) > 0 {
                    return;
                }
            }
        }
        panic!("the sound never played");
    }

    #[test]
    fn they_close_soon_after_the_last_sound() {
        let mut apart = Apart::default();
        apart.choose(Some("desk"));
        let (_board, state) = apart.stand_in();
        state.store(READY, Ordering::Relaxed);
        assert_eq!(apart.turn(true), Turn::Here);
        for _ in 0..REST {
            apart.turn(false);
        }
        assert!(apart.stream.is_some());
        apart.turn(false);
        assert!(apart.stream.is_none());
        // Others chosen close them at once.
        let (_kept, state) = apart.stand_in();
        state.store(READY, Ordering::Relaxed);
        apart.choose(Some("desk"));
        assert!(apart.stream.is_some());
        apart.choose(None);
        assert!(apart.stream.is_none());
        assert_eq!(apart.turn(true), Turn::WithCall);
    }

    /// Speakers that took more than 2 s to open never played, and each
    /// sound had another thread open them.
    #[test]
    fn slow_speakers_are_used_once_open_and_opened_once() {
        let mut apart = Apart::default();
        apart.choose(Some("desk"));
        let (_board, state) = apart.stand_in();
        assert_eq!(apart.turn(true), Turn::Wait);
        apart.give_up();
        assert_eq!(apart.turn(true), Turn::WithCall);
        for _ in 0..=REST {
            apart.turn(false);
        }
        assert_eq!(apart.turn(true), Turn::WithCall, "not waited for again");
        state.store(READY, Ordering::Relaxed);
        assert_eq!(apart.turn(true), Turn::Here);
        for _ in 0..=REST * 2 {
            apart.turn(false);
        }
        assert_eq!(apart.turn(true), Turn::Here, "open for the next");
    }

    #[test]
    fn others_chosen_wait_for_the_ones_opening() {
        let mut apart = Apart::default();
        apart.choose(Some("desk"));
        let (_board, state) = apart.stand_in();
        let opening = |apart: &Apart| apart.stream.as_ref().map(|one| one.speaker.clone());
        apart.choose(Some("shelf"));
        assert_eq!(apart.turn(true), Turn::WithCall);
        assert_eq!(opening(&apart).as_deref(), Some("desk"), "no second one");
        // Chosen again meanwhile, they're the ones.
        apart.choose(Some("desk"));
        assert_eq!(apart.turn(true), Turn::Wait);
        apart.choose(Some("shelf"));
        state.store(READY, Ordering::Relaxed);
        apart.turn(false);
        assert_eq!(opening(&apart), None, "let go once open");
    }
}
