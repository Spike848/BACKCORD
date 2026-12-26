//! Streams that outlast their device, for calls: Bluetooth headphones that
//! drop out and come back, or a default device the system changes. When a
//! write or read fails, the stream opens again on its device, or on the
//! default while that's gone; every [`LOOK`] it also sees whether it's on the
//! endpoint it would open now, and moves there if not, so it goes back to
//! the chosen device once that returns, and follows the default on Windows,
//! whose streams stay where they opened. A microphone opens again too once
//! [`super::set_windows_effects`] changes. While no device opens at all, the
//! stream keeps time with silence.

use std::time::{Duration, Instant};

use anyhow::Result;

use super::{Input, Output, Sample, windows_effects};

/// How often a stream sees whether it's on the endpoint it should be.
const LOOK: Duration = Duration::from_secs(2);
/// How soon to try again while no device opens.
const RETRY: Duration = Duration::from_millis(500);
/// How soon a device that's there but wouldn't open is tried again, while
/// the stream plays on the default; each failure after doubles it, up to
/// [`FAILED_MOST`]. It used to be tried every [`LOOK`], the stream on the
/// default closed and opened again each time, for as long as the device
/// stayed in another app's hands.
const FAILED_RETRY: Duration = Duration::from_secs(30);
const FAILED_MOST: Duration = Duration::from_secs(8 * 60);

type Open<T> = Box<dyn Fn(Option<&str>) -> Result<T> + Send>;
/// [`super::endpoint`], or a test's stand-in.
type Endpoint = fn(Option<&str>, bool) -> String;

/// A stream, the device it's for, and the endpoint it's on.
struct Lasting<T> {
    device: Option<String>,
    output: bool,
    name: &'static str,
    open: Open<T>,
    endpoint: Endpoint,
    stream: Option<T>,
    /// As `endpoint` names it.
    on: String,
    /// Whether a microphone opened with Windows' effects.
    effects: bool,
    /// When to look again.
    look: Instant,
    /// The endpoint the device was on when it last wouldn't open, so the
    /// stream went to the default; when to try it again, and the wait
    /// that was.
    failed: Option<(String, Instant, Duration)>,
    /// It was on its own device before.
    was_on: bool,
}

impl<T> Lasting<T> {
    fn open(
        device: Option<&str>,
        output: bool,
        name: &'static str,
        open: Open<T>,
        endpoint: Endpoint,
    ) -> Result<Self> {
        let mut lasting = Self::new(device, output, name, open, endpoint);
        lasting.reopen(endpoint(device, output))?;
        Ok(lasting)
    }

    /// As [`Self::open`], but while nothing opens it's tried again later, as
    /// for a stream whose device went.
    fn open_or_wait(
        device: Option<&str>,
        output: bool,
        name: &'static str,
        open: Open<T>,
        endpoint: Endpoint,
    ) -> Self {
        let mut lasting = Self::new(device, output, name, open, endpoint);
        if let Err(error) = lasting.reopen(endpoint(device, output)) {
            tracing::warn!(
                error = format!("{error:#}"),
                stream = name,
                "no device opens yet"
            );
            lasting.look = Instant::now() + RETRY;
        }
        lasting
    }

    /// Not open yet.
    fn new(
        device: Option<&str>,
        output: bool,
        name: &'static str,
        open: Open<T>,
        endpoint: Endpoint,
    ) -> Self {
        Self {
            device: device.map(str::to_owned),
            output,
            name,
            open,
            endpoint,
            stream: None,
            on: String::new(),
            effects: false,
            look: Instant::now() + LOOK,
            failed: None,
            was_on: false,
        }
    }

    /// Opens the device, or the default if it won't, for a stream that
    /// should be on `should`.
    fn reopen(&mut self, should: String) -> Result<()> {
        // Let go of the old one first: some devices take one stream at a time.
        self.stream = None;
        let (stream, on) = match (self.open)(self.device.as_deref()) {
            Ok(stream) => {
                self.failed = None;
                self.was_on = true;
                (stream, should)
            }
            Err(error) if self.device.is_some() => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    stream = self.name,
                    "using the default device"
                );
                // With no default either, as on waking from sleep, it's tried
                // again soon, and those tries don't lengthen its wait.
                let stream = (self.open)(None)?;
                let wait = match &self.failed {
                    Some((endpoint, _, wait)) if *endpoint == should => {
                        (*wait * 2).min(FAILED_MOST)
                    }
                    _ => FAILED_RETRY,
                };
                self.failed = Some((should, Instant::now() + wait, wait));
                (stream, (self.endpoint)(None, self.output))
            }
            Err(error) => return Err(error),
        };
        self.stream = Some(stream);
        self.on = on;
        self.effects = self.effects_wanted();
        Ok(())
    }

    /// The stream to use now, after opening it again if it's gone or on
    /// another endpoint than it should be; none while no device opens.
    fn stream(&mut self) -> Option<&mut T> {
        let now = Instant::now();
        if now >= self.look {
            let should = (self.endpoint)(self.device.as_deref(), self.output);
            // A device that wouldn't open isn't tried again on the same
            // endpoint until its wait is over.
            let waiting = self
                .failed
                .as_ref()
                .is_some_and(|(endpoint, until, _)| *endpoint == should && now < *until);
            let moved = should != self.on && !waiting;
            if self.stream.is_none() || moved || self.effects != self.effects_wanted() {
                match self.reopen(should) {
                    Ok(()) => tracing::info!(stream = self.name, "device opened again"),
                    Err(error) => tracing::debug!(
                        error = format!("{error:#}"),
                        stream = self.name,
                        "no device opens yet"
                    ),
                }
            }
            self.look = Instant::now() + if self.stream.is_some() { LOOK } else { RETRY };
        }
        self.stream.as_mut()
    }

    /// Its device went away while it was on it, and it's on the default one
    /// until it's back.
    fn away(&self) -> bool {
        self.was_on && self.device.is_some() && self.failed.is_some() && self.stream.is_some()
    }

    /// Whether the stream should be open with Windows' effects: only a
    /// microphone has a choice.
    fn effects_wanted(&self) -> bool {
        !self.output && windows_effects()
    }

    /// The stream is for `device` from now on, and moves there at its next
    /// use.
    fn switch(&mut self, device: Option<String>) {
        if device == self.device {
            return;
        }
        self.device = device;
        self.failed = None;
        self.was_on = false;
        self.look = Instant::now();
    }

    /// The stream failed: it opens again at the next use.
    fn lost(&mut self, error: &anyhow::Error) {
        tracing::warn!(
            error = format!("{error:#}"),
            stream = self.name,
            "device stopped; opening it again"
        );
        self.stream = None;
        self.look = Instant::now();
    }
}

/// How long `samples` of interleaved `channels` at `rate` take to play.
fn length(samples: usize, channels: u16, rate: u32) -> Duration {
    // A format of no channels or no rate plays nothing, rather than
    // panicking on what dividing by none makes.
    Duration::try_from_secs_f64(samples as f64 / f64::from(channels) / f64::from(rate))
        .unwrap_or_default()
}

/// Speakers that outlast their device; see the [module](self).
pub struct LastingOutput<S: Sample> {
    lasting: Lasting<Output<S>>,
    channels: u16,
    rate: u32,
}

impl<S: Sample> LastingOutput<S> {
    /// As [`Output::open_or_default`]: fails only if neither the speakers
    /// nor the default open.
    pub fn open(
        speaker: Option<&str>,
        name: &'static str,
        rate: u32,
        channels: u16,
        queue: Option<Duration>,
    ) -> Result<Self> {
        let open = move |speaker: Option<&str>| Output::open(speaker, name, rate, channels, queue);
        Ok(Self {
            lasting: Lasting::open(speaker, true, name, Box::new(open), super::endpoint)?,
            channels,
            rate,
        })
    }

    /// As [`Self::open`], but silent while neither opens, until one does.
    pub fn open_or_wait(
        speaker: Option<&str>,
        name: &'static str,
        rate: u32,
        channels: u16,
        queue: Option<Duration>,
    ) -> Self {
        let open = move |speaker: Option<&str>| Output::open(speaker, name, rate, channels, queue);
        Self {
            lasting: Lasting::open_or_wait(speaker, true, name, Box::new(open), super::endpoint),
            channels,
            rate,
        }
    }

    /// Queues interleaved samples to play, as [`Output::write`]; while no
    /// speakers open, waits as long as they'd have played instead.
    pub fn write(&mut self, samples: &[S]) {
        match self.lasting.stream() {
            Some(stream) => {
                if let Err(error) = stream.write(samples) {
                    self.lasting.lost(&error);
                }
            }
            None => std::thread::sleep(length(samples.len(), self.channels, self.rate)),
        }
    }

    /// Plays on `speaker` from the next write on, or the default for none.
    pub fn switch(&mut self, speaker: Option<String>) {
        self.lasting.switch(speaker);
    }

    /// The speakers chosen went away, and the default ones play until
    /// they're back.
    pub fn away(&self) -> bool {
        self.lasting.away()
    }

    /// Drops everything queued and not yet played, as [`Output::flush`].
    pub fn flush(&mut self) {
        if let Some(stream) = self.lasting.stream.as_mut() {
            stream.flush();
        }
    }

    /// Nothing is written for a while: the device is let sleep, as a stream
    /// left started plays silence, which keeps the computer awake. The next
    /// write plays on. PulseAudio's simple streams can't stop, so there it
    /// closes and opens again.
    pub fn rest(&mut self) {
        #[cfg(windows)]
        if let Some(stream) = self.lasting.stream.as_mut() {
            stream.rest();
        }
        #[cfg(not(windows))]
        {
            self.lasting.stream = None;
            self.lasting.look = Instant::now();
        }
    }

    /// How long until what's written now is heard, as [`Output::latency`];
    /// nothing waits while no speakers open.
    pub fn latency(&self) -> Duration {
        self.lasting
            .stream
            .as_ref()
            .map_or(Duration::ZERO, Output::latency)
    }

    /// Waits until everything queued has played.
    pub fn drain(&mut self) {
        if let Some(stream) = self.lasting.stream.as_mut() {
            let _ = stream.drain();
        }
    }
}

/// A microphone that outlasts its device; see the [module](self).
pub struct LastingInput<S: Sample> {
    lasting: Lasting<Input<S>>,
    channels: u16,
    rate: u32,
}

impl<S: Sample> LastingInput<S> {
    /// As [`Input::open`], or the default microphone if that won't open.
    pub fn open(
        microphone: Option<&str>,
        name: &'static str,
        rate: u32,
        channels: u16,
        fragment: Duration,
    ) -> Result<Self> {
        let open =
            move |microphone: Option<&str>| Input::open(microphone, name, rate, channels, fragment);
        Ok(Self {
            lasting: Lasting::open(microphone, false, name, Box::new(open), super::endpoint)?,
            channels,
            rate,
        })
    }

    /// The microphone chosen went away, and the default one is heard until
    /// it's back.
    pub fn away(&self) -> bool {
        self.lasting.away()
    }

    /// Fills `samples` with what the microphone hears next, as
    /// [`Input::read`]; with silence, as slowly as it would come, while no
    /// microphone opens.
    pub fn read(&mut self, samples: &mut [S]) {
        if let Some(stream) = self.lasting.stream() {
            match stream.read(samples) {
                Ok(()) => return,
                Err(error) => self.lasting.lost(&error),
            }
        }
        samples.fill(S::default());
        std::thread::sleep(length(samples.len(), self.channels, self.rate));
    }
}

#[cfg(test)]
mod tests {
    /// A format of no channels or no rate plays for no time, never a
    /// panic.
    #[test]
    fn a_format_of_nothing_lasts_no_time() {
        use std::time::Duration;
        assert_eq!(super::length(480, 0, 48_000), Duration::ZERO);
        assert_eq!(super::length(480, 2, 0), Duration::ZERO);
        assert_eq!(super::length(0, 0, 0), Duration::ZERO);
        assert_eq!(super::length(96_000, 2, 48_000), Duration::from_secs(1));
    }

    use std::sync::Mutex;

    use anyhow::bail;

    use super::*;

    /// The devices connected, as the test's sound server has them: the
    /// headphones and the speakers, which are the default.
    static CONNECTED: Mutex<Vec<&str>> = Mutex::new(Vec::new());

    fn connected(device: &str) -> bool {
        CONNECTED.lock().unwrap().contains(&device)
    }

    /// The headphones while they're connected, each time anew, as
    /// PulseAudio numbers them; the default speakers otherwise.
    fn endpoint(device: Option<&str>, _: bool) -> String {
        match device {
            Some(device) if connected(device) => {
                format!("{device}#{}", CONNECTED.lock().unwrap().len())
            }
            _ => "speakers".into(),
        }
    }

    /// A stream opened on a device, or on the default speakers.
    fn open(device: Option<&str>) -> Result<&'static str> {
        match device {
            Some("headphones") if connected("headphones") => Ok("headphones"),
            Some(device) => bail!("{device} aren't connected"),
            None if connected("speakers") => Ok("speakers"),
            None => bail!("no speakers"),
        }
    }

    fn look_now(lasting: &mut Lasting<&'static str>) -> Option<&'static str> {
        lasting.look = Instant::now();
        lasting.stream().copied()
    }

    #[test]
    fn follows_headphones_away_and_back() {
        *CONNECTED.lock().unwrap() = vec!["speakers", "headphones"];
        let mut lasting =
            Lasting::open(Some("headphones"), true, "Test", Box::new(open), endpoint).unwrap();
        assert_eq!(lasting.stream().copied(), Some("headphones"));
        // They go away: the stream fails, and plays on the default meanwhile.
        CONNECTED
            .lock()
            .unwrap()
            .retain(|device| *device != "headphones");
        lasting.lost(&anyhow::anyhow!("gone"));
        assert_eq!(lasting.stream().copied(), Some("speakers"));
        // They come back, and the stream goes back to them.
        CONNECTED.lock().unwrap().push("headphones");
        assert_eq!(look_now(&mut lasting), Some("headphones"));
        // A server that moved the stream rather than failing it, as
        // PulseAudio does, numbers them anew when they return.
        CONNECTED.lock().unwrap().push("other");
        assert_eq!(look_now(&mut lasting), Some("headphones"), "opened again");
        assert_eq!(lasting.on, "headphones#3");
        // With nothing at all, there's no stream, and it tries again later.
        CONNECTED.lock().unwrap().clear();
        lasting.lost(&anyhow::anyhow!("gone"));
        assert_eq!(lasting.stream().copied(), None);
        assert!(lasting.look > Instant::now(), "waits before trying again");
    }

    #[test]
    fn one_begun_while_nothing_opens_plays_once_something_does() {
        static THERE: Mutex<bool> = Mutex::new(false);
        let open = |_: Option<&str>| -> Result<&'static str> {
            if *THERE.lock().unwrap() {
                Ok("speakers")
            } else {
                bail!("no speakers")
            }
        };
        let endpoint = |_: Option<&str>, _: bool| String::from("speakers");
        let mut lasting = Lasting::open_or_wait(None, true, "Test", Box::new(open), endpoint);
        assert_eq!(lasting.stream().copied(), None);
        assert_eq!(look_now(&mut lasting), None);
        *THERE.lock().unwrap() = true;
        assert_eq!(look_now(&mut lasting), Some("speakers"));
    }

    #[test]
    fn a_microphone_opens_again_as_windows_effects_change() {
        static OPENED: Mutex<u32> = Mutex::new(0);
        let open = |_: Option<&str>| {
            *OPENED.lock().unwrap() += 1;
            Ok("microphone")
        };
        let endpoint = |_: Option<&str>, _: bool| String::from("microphone");
        let mut microphone = Lasting::open(None, false, "Test", Box::new(open), endpoint).unwrap();
        let mut speakers = Lasting::open(None, true, "Test", Box::new(open), endpoint).unwrap();
        look_now(&mut microphone);
        look_now(&mut speakers);
        assert_eq!(*OPENED.lock().unwrap(), 2, "nothing changed");
        super::super::set_windows_effects(true);
        look_now(&mut microphone);
        look_now(&mut speakers);
        super::super::set_windows_effects(false);
        assert_eq!(*OPENED.lock().unwrap(), 3, "only the microphone");
        assert!(microphone.effects);
    }

    #[test]
    fn moves_to_another_device_chosen_at_its_next_use() {
        static TRIED: Mutex<u32> = Mutex::new(0);
        let open = |device: Option<&str>| -> Result<String> {
            *TRIED.lock().unwrap() += 1;
            match device {
                Some("busy") => bail!("in use"),
                device => Ok(device.unwrap_or("default").to_owned()),
            }
        };
        let endpoint = |device: Option<&str>, _: bool| device.unwrap_or("default").to_owned();
        let mut lasting =
            Lasting::open(Some("busy"), true, "Test", Box::new(open), endpoint).unwrap();
        assert_eq!(lasting.stream().cloned().as_deref(), Some("default"));
        assert!(lasting.failed.is_some());
        lasting.switch(Some("headphones".into()));
        assert_eq!(lasting.stream().cloned().as_deref(), Some("headphones"));
        assert!(!lasting.away(), "on the device chosen");
        // Chosen again, it plays on without opening.
        let tried = *TRIED.lock().unwrap();
        lasting.switch(Some("headphones".into()));
        assert_eq!(lasting.stream().cloned().as_deref(), Some("headphones"));
        assert_eq!(*TRIED.lock().unwrap(), tried);
        lasting.switch(None);
        assert_eq!(lasting.stream().cloned().as_deref(), Some("default"));
    }

    #[test]
    fn a_device_that_wont_open_is_tried_again_less_and_less_often() {
        static TRIED: Mutex<u32> = Mutex::new(0);
        // The headphones are there, but another app holds them.
        let open = |device: Option<&str>| -> Result<&'static str> {
            match device {
                Some(device) => {
                    *TRIED.lock().unwrap() += 1;
                    bail!("{device} are in use")
                }
                None => Ok("speakers"),
            }
        };
        let endpoint = |device: Option<&str>, _: bool| device.unwrap_or("speakers").to_owned();
        let mut lasting =
            Lasting::open(Some("headphones"), true, "Test", Box::new(open), endpoint).unwrap();
        assert_eq!(*TRIED.lock().unwrap(), 1);
        assert_eq!(look_now(&mut lasting), Some("speakers"));
        assert_eq!(look_now(&mut lasting), Some("speakers"));
        assert_eq!(*TRIED.lock().unwrap(), 1, "not again before its wait");
        // Its wait over, it's tried again, and waits twice as long after.
        if let Some((_, until, _)) = &mut lasting.failed {
            *until = Instant::now();
        }
        assert_eq!(look_now(&mut lasting), Some("speakers"));
        assert_eq!(*TRIED.lock().unwrap(), 2);
        assert_eq!(
            lasting.failed.as_ref().map(|(_, _, wait)| *wait),
            Some(FAILED_RETRY * 2)
        );
    }

    #[test]
    fn a_device_isnt_made_to_wait_while_nothing_opens() {
        static DEFAULT: Mutex<bool> = Mutex::new(true);
        let open = |device: Option<&str>| -> Result<&'static str> {
            match device {
                None if *DEFAULT.lock().unwrap() => Ok("speakers"),
                _ => bail!("not yet"),
            }
        };
        let endpoint = |device: Option<&str>, _: bool| device.unwrap_or("speakers").to_owned();
        let mut lasting =
            Lasting::open(Some("headphones"), true, "Test", Box::new(open), endpoint).unwrap();
        lasting.failed = None;
        *DEFAULT.lock().unwrap() = false;
        lasting.lost(&anyhow::anyhow!("asleep"));
        for _ in 0..8 {
            assert_eq!(look_now(&mut lasting), None);
        }
        *DEFAULT.lock().unwrap() = true;
        assert_eq!(look_now(&mut lasting), Some("speakers"));
        assert_eq!(
            lasting.failed.as_ref().map(|(_, _, wait)| *wait),
            Some(FAILED_RETRY)
        );
    }

    #[test]
    fn says_when_the_default_stands_in_for_a_device_that_went() {
        static THERE: Mutex<bool> = Mutex::new(true);
        let open = |device: Option<&str>| -> Result<&'static str> {
            match device {
                None => Ok("speakers"),
                Some(_) if *THERE.lock().unwrap() => Ok("headphones"),
                Some(_) => bail!("gone"),
            }
        };
        let endpoint = |device: Option<&str>, _: bool| match device {
            Some(device) if *THERE.lock().unwrap() => device.to_owned(),
            _ => "speakers".to_owned(),
        };
        let open_now =
            || Lasting::open(Some("headphones"), true, "Test", Box::new(open), endpoint).unwrap();
        let mut lasting = open_now();
        assert!(!lasting.away());
        *THERE.lock().unwrap() = false;
        lasting.lost(&anyhow::anyhow!("unplugged"));
        assert_eq!(look_now(&mut lasting), Some("speakers"));
        assert!(lasting.away());
        // One that wasn't there to begin with isn't news.
        assert!(!open_now().away());
        *THERE.lock().unwrap() = true;
        assert_eq!(look_now(&mut lasting), Some("headphones"));
        assert!(!lasting.away());
    }

    #[test]
    fn silence_takes_as_long_as_the_samples_would() {
        assert_eq!(length(4_800, 2, 48_000), Duration::from_millis(50));
        assert_eq!(length(480, 1, 48_000), Duration::from_millis(10));
    }
}
