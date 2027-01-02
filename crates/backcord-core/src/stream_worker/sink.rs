//! Where filmed pictures go: the preview, the encoder and the stream's
//! connection.

use super::*;

impl Drop for Sink {
    fn drop(&mut self) {
        let left = self.showing.waiting.drain(..);
        last_clips(left.chain(self.controls.try_iter()), &self.clips);
    }
}

/// Where each frame goes: the UI's preview, then Discord once the stream
/// has a server.
pub(super) struct Sink {
    pub(super) writer: Writer,
    pub(super) controls: channel::Receiver<Control>,
    /// The server to send to from the next frame, which gives the stream its size.
    pub(super) server: Option<StreamServer>,
    /// Whether to share other applications' sound too: not for the test
    /// pattern.
    pub(super) sound: bool,
    pub(super) video: Option<Video>,
    pub(super) fps: u32,
    pub(super) effort: Effort,
    pub(super) hardware: bool,
    /// A video file decodes on the graphics card, where it can.
    pub(super) decodes: bool,
    pub(super) started: Instant,
    pub(super) streaming: bool,
    /// When the stream's next preview is due: from when it starts.
    pub(super) preview_due: Option<Instant>,
    /// A preview made but not reported yet.
    pub(super) thumbnail: Option<String>,
    /// When the stream connection ended, while Discord may still name a
    /// server it moved the stream to.
    pub(super) lost: Option<Instant>,
    /// The encoder opens again with the next frame: the frame rate or the
    /// effort changed.
    pub(super) reopen: bool,
    /// The size frames now fit, asked for with [`Control::Quality`], for
    /// the capture to take up.
    pub(super) requested: Option<(u32, u32)>,
    /// When BACKCORD's view of it was last drawn, and at what size; none
    /// when a picture since went undrawn as nobody saw it.
    pub(super) previewed: Option<(Instant, (u32, u32))>,
    /// The window shared, whose application alone the stream's sound is
    /// of; none for a screen.
    pub(super) window: Option<u64>,
    /// A video file or BACKCORD's own window is shared: the stream's sound is BACKCORD's own media
    /// alone, no other application's.
    pub(super) media_only: bool,
    /// Frames go out blurred whole ([`Control::Blur`]).
    pub(super) blur: bool,
    /// When the blur was asked for, until a frame goes out so.
    pub(super) veil: Option<Instant>,
    /// What goes out in place of what's filmed: a still picture while the
    /// stream is paused, or a part of it, larger.
    pub(super) showing: Showing,
    /// The pointer drawn into the frames captured.
    pub(super) cursor: bool,
    /// [`Sink::cursor`] changed: what's shared is captured again.
    pub(super) recapture: bool,
    /// What BACKCORD's own players play, for the stream's sound.
    pub(super) media: Option<Arc<stream_media::Mix>>,
    /// The codecs to offer and the first's encoder, opened while Discord
    /// names the stream's server, and the frames taken meanwhile.
    pub(super) prepared: Option<(Vec<Codec>, Encoder)>,
    pub(super) unsent: u32,
    /// The last seconds sent, kept for a clip.
    pub(super) clips: Arc<crate::clips::Recorder>,
}

/// `picture` blurred past reading: scaled down to a few dozen pixels
/// across and back up, which smooths it as it grows, in two quick passes
/// of the scaler rather than a blur over every pixel.
fn blurred(picture: &mut I420Buffer) -> I420Buffer {
    let (width, height) = (picture.width() as i32, picture.height() as i32);
    let even = |size: i32| (size.max(2) + 1) & !1;
    let small_width = even(width / 40);
    let small_height = even(height / 40);
    let mut small = picture.scale(small_width, small_height);
    small.scale(width, height)
}

/// How long after the blur is asked for a frame has to come, before a black
/// one goes in its place.
const VEIL_AFTER: Duration = Duration::from_millis(300);

/// How long after a stream's sound couldn't start it's tried again.
const SOUND_RETRY: Duration = Duration::from_secs(10);

pub(super) struct Video {
    pub(super) sender: StreamSender,
    pub(super) encoder: Encoder,
    /// Other applications' sound, while sharing a screen.
    _sound: Option<stream_audio::Capture>,
    /// The choice of application it hears (`volume::stream_app_turn`).
    sound_turn: u32,
    /// When a sound that couldn't start is tried again.
    sound_retry: Option<Instant>,
    /// When the stream last reported how it goes out, and the bytes it had
    /// sent then.
    measured: (Instant, u64),
}

impl Video {
    /// How the stream goes out, with the kbit/s sent since it last said.
    fn sending(&mut self, fps: u32) -> StreamStats {
        let sent = self.sender.sent();
        let (since, before) = self.measured;
        let bits = sent.video_bytes.saturating_sub(before) * 8;
        let milliseconds = since.elapsed().as_millis().max(1) as u64;
        self.measured = (Instant::now(), sent.video_bytes);
        let (width, height) = self.encoder.size();
        StreamStats {
            engine: self.encoder.engine().to_owned(),
            codec: self.encoder.codec().name().to_owned(),
            width,
            height,
            fps,
            target_kbps: self.encoder.bitrate(),
            sent_kbps: (bits / milliseconds) as u32,
            keyframe_requests: sent.keyframe_requests,
            resent: sent.resent,
            pacing: self.sender.pacing().map(Into::into),
            privacy_code: self.sender.privacy_code(),
            cap_kbps: stream_connection::max_bitrate(height) / 1000,
            better_codec: self.sender.chose_lesser(),
        }
    }
}

/// The codecs only a GPU encodes, most wanted first, offered before H264
/// where the GPU's encoder for them opens.
pub(super) const GPU_CODECS: [Codec; 2] = [Codec::Av1, Codec::H265];

fn log_encoder(encoder: &Encoder) {
    let (width, height) = encoder.size();
    tracing::info!(
        engine = encoder.engine(),
        codec = ?encoder.codec(),
        width,
        height,
        "encoding the stream"
    );
}

/// Whose sound goes with `source`: a window's application's, and whether
/// BACKCORD's own media's alone. That's all its `own` windows' sound has, as a
/// video file's: the rest is the call, which whoever watches hears already.
pub(super) fn heard_of(source: &Source, own: impl Fn(u64) -> bool) -> (Option<u64>, bool) {
    match source {
        Source::Window(id) if own(*id) => (None, true),
        Source::Window(id) => (Some(*id), false),
        source => (None, matches!(source, Source::File(_))),
    }
}

impl Sink {
    /// The size a picture of `width` by `height` is previewed at: its tile's
    /// on screen, up to [`PREVIEW_WIDTH`] by [`PREVIEW_HEIGHT`]. More pixels
    /// than the tile has would be made, copied and scaled away again.
    fn preview_size(&self, width: u32, height: u32) -> (u32, u32) {
        let (tile_width, tile_height) = self
            .writer
            .shown()
            .map_or((PREVIEW_WIDTH, PREVIEW_HEIGHT), |(tile, _)| tile);
        fit(
            width,
            height,
            tile_width.min(PREVIEW_WIDTH),
            tile_height.min(PREVIEW_HEIGHT),
        )
    }

    /// Whether the preview may need `picture` again though no other comes:
    /// nobody saw it, or it was drawn for a tile that may still grow.
    pub(super) fn keeps(&self, picture: &I420Buffer) -> bool {
        let most = fit(
            picture.width(),
            picture.height(),
            PREVIEW_WIDTH,
            PREVIEW_HEIGHT,
        );
        self.writer.unseen() || self.previewed.is_none_or(|(_, drawn)| drawn != most)
    }

    /// Draws `picture` in the preview, scaled down to fit; the copy that took,
    /// if it did.
    fn draw_preview(&mut self, picture: &mut I420Buffer) -> Option<I420Buffer> {
        let (width, height) = (picture.width(), picture.height());
        let preview = self.preview_size(width, height);
        self.previewed = Some((Instant::now(), preview));
        let smaller =
            (preview != (width, height)).then(|| picture.scale(preview.0 as i32, preview.1 as i32));
        let shown = smaller.as_ref().unwrap_or(picture);
        let colours = Colours::of_stream(height);
        self.writer.write(preview.0, preview.1, |pixels| {
            to_rgba(shown, pixels, colours);
        });
        smaller
    }

    /// Draws the last `picture` taken while nobody saw the preview, once
    /// somebody does or its second is over, and again as its tile grows: with
    /// nothing moving in what's shared, no other may come. Whether it may be
    /// needed still: not once drawn as large as it can be.
    pub(super) fn draw_again(&mut self, picture: &mut I420Buffer) -> bool {
        // Paused, what's filmed isn't shown here either.
        if self.showing.paused() {
            return false;
        }
        if self.writer.unseen() {
            return true;
        }
        let size = self.preview_size(picture.width(), picture.height());
        let due = self.previewed.is_none_or(|(at, drawn)| {
            at.elapsed() >= PREVIEW_EVERY && (size.0 > drawn.0 || size.1 > drawn.1)
        });
        if due {
            if self.blur {
                self.draw_preview(&mut blurred(picture));
            } else {
                let view = self.showing.part_drawn();
                if !self.hidden_in(picture, view) {
                    return false;
                }
                self.showing.over.lay(picture, view, Instant::now());
                self.draw_preview(picture);
                self.showing.over.lift(picture);
            }
        }
        self.keeps(picture)
    }

    /// Starts or stops the stream's sound as asked. Looked at with each frame
    /// and each check: a minimized window gives no frame, and its sound went
    /// on to who watched after it was turned off.
    pub(super) fn follow_sound(&mut self) {
        // The sound shared or not, as asked while the stream goes on. One
        // that couldn't start is tried again a while later, not every frame.
        let restart = self.video.as_mut().and_then(|video| {
            let wanted =
                self.sound && !self.showing.silent() && crate::volume::share_stream_sound();
            let due = video.sound_retry.is_none_or(|at| Instant::now() >= at);
            // Another application chosen: heard anew.
            let turn = crate::volume::stream_app_turn();
            let rechosen = wanted && turn != video.sound_turn;
            video.sound_turn = turn;
            if (wanted != video._sound.is_some() && (due || !wanted)) || rechosen {
                video._sound = None;
                return wanted.then(|| video.sender.sound());
            }
            None
        });
        if let Some(sound) = restart {
            let started = self.start_sound(sound);
            if let Some(video) = self.video.as_mut() {
                video.sound_retry = started.is_none().then(|| Instant::now() + SOUND_RETRY);
                video._sound = started;
            }
        }
    }

    /// A black picture in place of what's shared, once it's time: the blur was
    /// asked for and no frame came to be blurred, so who watches was left with
    /// the last sharp one.
    fn draw_veil(&mut self) -> Result<()> {
        if self.veil.is_none_or(|at| at.elapsed() < VEIL_AFTER) {
            return Ok(());
        }
        self.veil = None;
        let Some((width, height)) = self.video.as_ref().map(|video| video.encoder.size()) else {
            return Ok(());
        };
        let mut black = I420Buffer::new(width, height);
        let (y, u, v) = black.data_mut();
        y.fill(16);
        u.fill(128);
        v.fill(128);
        self.put(&mut black, Instant::now())
    }

    /// Sends a picture at its size: the preview shows it, scaled down to
    /// fit, and Discord gets it once the stream has a server.
    pub(super) fn put(&mut self, picture: &mut I420Buffer, captured: Instant) -> Result<()> {
        self.veil = None;
        // Blurred before the preview and the encoder alike, so what's
        // hidden never leaves, and the preview shows it hidden. A paused
        // stream's still picture hides nothing.
        let mut hidden;
        let picture = if self.blur && !self.showing.paused() {
            hidden = blurred(picture);
            &mut hidden
        } else {
            picture
        };
        let (width, height) = (picture.width(), picture.height());
        // Share to a Browser: a smaller copy for whoever watches its link.
        if let Some((small_width, small_height)) = crate::browser_share::wanted(width, height) {
            let small = picture.scale(small_width as i32, small_height as i32);
            let mut rgba = vec![0; (small_width * small_height * 4) as usize];
            to_rgba(&small, &mut rgba, Colours::of_stream(height));
            crate::browser_share::offer(small_width, small_height, rgba);
        }
        let thumbnail_due = self.preview_due.is_some_and(|due| due <= Instant::now());
        // Nor while nobody sees it, as behind the game being shared.
        let unseen = self.writer.unseen();
        let drawn = self
            .previewed
            .is_none_or(|(at, _)| at.elapsed() >= PREVIEW_EVERY)
            && !unseen;
        if unseen && !thumbnail_due {
            self.previewed = None;
        }
        if drawn || thumbnail_due {
            let mut smaller = self.draw_preview(picture);
            // Discord's preview is no poorer for a small tile's.
            let least = fit(width, height, THUMBNAIL_WIDTH, THUMBNAIL_HEIGHT);
            let shown = match smaller.as_mut() {
                Some(smaller) if smaller.width() >= least.0 && smaller.height() >= least.1 => {
                    smaller
                }
                _ => &mut *picture,
            };
            let colours = Colours::of_stream(height);
            // The person's own picture goes even black: it takes the place
            // of what was filmed.
            if thumbnail_due && (self.showing.paused() || !is_black(shown)) {
                match thumbnail(shown, colours) {
                    Ok(thumbnail) => self.thumbnail = Some(thumbnail),
                    Err(error) => {
                        tracing::warn!(error = format!("{error:#}"), "could not make a preview");
                    }
                }
                self.showing.pictured = Some(Instant::now());
                self.preview_due = Some(Instant::now() + THUMBNAIL_EVERY);
            }
        }
        // Discord takes a moment to name the server: the encoders, which take
        // a while to open on a GPU, open meanwhile. Not with the first frame,
        // which asking Discord waits for. One that won't open now is tried
        // again, and says why, once the server is known.
        if self.server.is_none() && self.video.is_none() {
            if self.unsent == 1 {
                self.prepared = self.offers(width, height).ok();
            }
            self.unsent = self.unsent.saturating_add(1);
        }
        if let Some(server) = self.server.take() {
            // At another size or rate by now, the block below opens it again.
            let (offers, encoder) = match self.prepared.take() {
                Some(prepared) => prepared,
                None => self.offers(width, height)?,
            };
            let sender = StreamSender::start(server, width, height, self.fps, offers)?;
            // A stream moved to another server: the old sound stops before
            // the new one starts, which would otherwise lose BACKCORD's media.
            if let Some(old) = self.video.as_mut() {
                old._sound = None;
            }
            // The block below starts its sound, as for any stream without.
            self.video = Some(Video {
                sender,
                encoder,
                _sound: None,
                sound_turn: crate::volume::stream_app_turn(),
                sound_retry: None,
                measured: (Instant::now(), 0),
            });
        }
        self.follow_sound();
        let Some(video) = self.video.as_ref() else {
            return Ok(());
        };
        // Discord's choice of codec changes as viewers come and go.
        let codec = video.sender.codec().unwrap_or(video.encoder.codec());
        let resized = video.encoder.size() != (width, height);
        if resized || self.reopen || codec != video.encoder.codec() {
            self.reopen = false;
            let opened = self.encoder(codec, width, height);
            let video = self.video.as_mut().expect("checked above");
            match opened {
                Ok(encoder) => {
                    video.encoder = encoder;
                    if resized {
                        video.sender.resize(width, height);
                    }
                    video.sender.retime(self.fps);
                }
                // A GPU codec that opened at the start may not open again,
                // or at another size: Discord then chooses another, which
                // the next frame opens.
                Err(error) if codec != stream_connection::SEND_CODEC => {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        ?codec,
                        "the GPU's encoder didn't open again"
                    );
                    video.sender.withdraw(codec);
                    return Ok(());
                }
                Err(error) => return Err(error),
            }
        }
        let video = self.video.as_mut().expect("checked above");
        let wanted = (video.sender.target() / 1000) as u32;
        let aimed = video.encoder.bitrate();
        // Not on every wobble, which would churn the rate control.
        if wanted.abs_diff(aimed) > aimed / 10 {
            match video.encoder.set_bitrate(wanted) {
                Ok(()) => tracing::debug!(kbps = wanted, "the encoder follows the stream's target"),
                Err(error) => {
                    tracing::warn!(error = format!("{error:#}"), "could not change the bitrate");
                }
            }
        }
        let pts = self.started.elapsed().as_micros() as u64 * encode::CLOCK / 1_000_000;
        let keyframe = video.sender.take_keyframe_request();
        let codec = video.encoder.codec();
        let encoded = backcord_discord::timing::time("encode", || {
            video.encoder.encode_i420(picture, pts, keyframe)
        });
        match encoded {
            Ok(Some(frame)) => {
                if self.clips.frame(
                    codec,
                    (width, height),
                    (pts as u32, frame.keyframe),
                    captured,
                    frame.data,
                ) {
                    video.sender.request_keyframe();
                }
                video.sender.send(stream_connection::Frame {
                    data: frame.data.to_vec(),
                    codec,
                    timestamp: pts as u32,
                    keyframe: frame.keyframe,
                    captured: Some(captured),
                });
            }
            Ok(None) => {}
            // Only the GPU encodes AV1 and H265: Discord chooses another
            // codec instead, which the next frame encodes.
            Err(error) if codec != stream_connection::SEND_CODEC => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    ?codec,
                    "the GPU's encoder failed"
                );
                video.sender.withdraw(codec);
            }
            Err(error) => return Err(error),
        }
        Ok(())
    }

    /// The codecs to offer Discord, most wanted first, and an encoder for
    /// the first: AV1, then H265, where the GPU's encoder for each opens,
    /// then H264. Discord streams the first every viewer decodes. Each is
    /// opened to see that it opens, and only the first kept.
    pub(super) fn offers(&self, width: u32, height: u32) -> Result<(Vec<Codec>, Encoder)> {
        let mut offers = vec![];
        let mut first = None;
        for codec in GPU_CODECS.iter().copied().filter(|_| self.hardware) {
            if let Ok(encoder) = self.open(codec, width, height) {
                offers.push(codec);
                first.get_or_insert(encoder);
            }
        }
        offers.push(stream_connection::SEND_CODEC);
        let encoder = match first {
            Some(encoder) => encoder,
            None => self.open(stream_connection::SEND_CODEC, width, height)?,
        };
        log_encoder(&encoder);
        Ok((offers, encoder))
    }

    /// An encoder for the stream in `codec`, as [`Self::open`] opens it.
    fn encoder(&self, codec: Codec, width: u32, height: u32) -> Result<Encoder> {
        let encoder = self.open(codec, width, height)?;
        log_encoder(&encoder);
        Ok(encoder)
    }

    /// An encoder in `codec`, at the stream's target, or what a stream of
    /// `height` lines starts at before it has one.
    fn open(&self, codec: Codec, width: u32, height: u32) -> Result<Encoder> {
        let target = self.video.as_ref().map_or_else(
            || congestion::start(stream_connection::max_bitrate(height).into()),
            |video| video.sender.target(),
        );
        Encoder::new(
            codec,
            width,
            height,
            self.fps,
            (target / 1000) as u32,
            self.effort,
            self.hardware,
            Colours::of_stream(height),
        )
    }

    /// What's shared is now `source`: a window's sound is its application's
    /// alone, a video file's BACKCORD's own media alone, a screen's every
    /// application's, heard again when that changes.
    pub(super) fn sound_of(&mut self, source: &Source) {
        self.showing.shares(source);
        let (window, media_only) = heard_of(source, crate::audio_io::own_window);
        if (window, media_only) == (self.window, self.media_only) {
            return;
        }
        (self.window, self.media_only) = (window, media_only);
        // The old capture stops before the new one starts.
        let restart = self
            .video
            .as_mut()
            .filter(|video| video._sound.is_some())
            .map(|video| {
                video._sound = None;
                video.sender.sound()
            });
        if let Some(sound) = restart {
            let started = self.start_sound(sound);
            if let Some(video) = self.video.as_mut() {
                video._sound = started;
            }
        }
    }

    /// Starts sharing the sound of what's shared into `sound`; none if it
    /// can't start.
    fn start_sound(&self, sound: stream_connection::SoundSender) -> Option<stream_audio::Capture> {
        stream_audio::Capture::start(
            sound,
            self.window,
            self.media_only,
            self.media.clone(),
            Some(self.clips.clone()),
        )
        .inspect_err(|error| {
            tracing::warn!(error = format!("{error:#}"), "sharing without sound");
        })
        .ok()
    }

    /// [`Sink::check`] for [`Source::Blank`]: its rate (one frame a second),
    /// size and effort stay as they began whatever quality real streams are
    /// given, which would have it send the frames it's behind on to catch up.
    pub(super) fn check_blank(&mut self, report: &mut dyn FnMut(Report)) -> Result<()> {
        let (fps, effort) = (self.fps, self.effort);
        // Nothing else to share: a switch asked for is let go.
        if self.check(report)?.is_some() {
            self.switched();
            report(Report::Shares {
                board: false,
                apart: false,
                another: false,
                done: self.done(),
            });
        }
        self.fps = fps;
        self.effort = effort;
        self.requested = None;
        self.reopen = false;
        Ok(())
    }

    /// Takes BACKCORD's controls, reports the stream starting, and fails once
    /// its connection ended. Gives the source a [`Control::Switch`] asked for.
    pub(super) fn check(&mut self, report: &mut dyn FnMut(Report)) -> Result<Option<Source>> {
        let mut switch = None;
        self.heed();
        while let Some(control) = self.showing.waiting.pop_front() {
            match control {
                Control::Send(server) => self.server = Some(server),
                Control::Switch(source) => switch = Some(source),
                Control::Quality {
                    width,
                    height,
                    fps,
                    effort,
                    cursor,
                } => {
                    let fps = fps.clamp(1, 60);
                    self.reopen |= fps != self.fps || effort != self.effort;
                    self.fps = fps;
                    self.effort = effort;
                    self.requested = Some((width, height));
                    self.recapture |= cursor != self.cursor;
                    self.cursor = cursor;
                }
                // Taken up below.
                Control::Sound(sound) => sound.apply(),
                Control::ClipLength(seconds) => self.clips.set_seconds(seconds),
                Control::ClipWith { quality, voice } => {
                    crate::clips::set_quality(quality);
                    self.clips.give_voice(&voice);
                }
                Control::Clip(path) => self.clips.save(path),
                _ => {}
            }
        }
        self.follow_sound();
        self.draw_veil()?;
        self.draw_still()?;
        self.draw_ink()?;
        for outcome in self.clips.results() {
            report(Report::clipped(outcome));
        }
        match self.video.as_ref().map(|video| video.sender.link()) {
            Some(Link::Connected) if !self.streaming => {
                self.streaming = true;
                self.preview_due = Some(Instant::now());
                report(Report::Streaming);
            }
            // Discord ends the connection when it moves the stream to
            // another server, which then arrives as another Send.
            Some(Link::Ended(reason)) => {
                let lost = *self.lost.get_or_insert_with(Instant::now);
                // Once live, as long as the call waits for Discord's
                // gateway: back in a new session, it asks for the stream
                // again and another Send comes.
                let grace = if self.streaming {
                    Duration::from_secs(75)
                } else {
                    MOVE_GRACE
                };
                if lost.elapsed() >= grace {
                    bail!("Lost the stream connection: {reason}");
                }
            }
            _ => self.lost = None,
        }
        if let Some(thumbnail) = self.thumbnail.take() {
            let still = self.showing.paused();
            report(Report::Preview { thumbnail, still });
        }
        if let Some(video) = self.video.as_mut()
            && self.streaming
            && video.measured.0.elapsed() >= SENDING_EVERY
        {
            report(Report::Sending(video.sending(self.fps)));
            if let Some(traffic) = traffic() {
                report(traffic);
            }
        }
        Ok(switch)
    }
}

/// Whether a picture is black, as a screen is before what's shared draws:
/// Discord's client waits for one that isn't before sending a preview.
pub(super) fn is_black(picture: &I420Buffer) -> bool {
    let (y, _, _) = picture.data();
    // Black's luma is 16; some of a picture of anything is brighter.
    y.iter().step_by(7).all(|&luma| luma <= 24)
}

/// A preview of a picture as Discord's client makes one: scaled down to fit
/// 512 by 288, a JPEG as a data URI.
pub(super) fn thumbnail(picture: &mut I420Buffer, colours: Colours) -> Result<String> {
    use base64::Engine;
    use image::{ExtendedColorType, codecs::jpeg::JpegEncoder};
    let (width, height) = fit(
        picture.width(),
        picture.height(),
        THUMBNAIL_WIDTH,
        THUMBNAIL_HEIGHT,
    );
    let small = picture.scale(width as i32, height as i32);
    let mut rgba = vec![0; (width * height * 4) as usize];
    to_rgba(&small, &mut rgba, colours);
    let rgb: Vec<u8> = rgba
        .chunks_exact(4)
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    let mut jpeg = vec![];
    JpegEncoder::new_with_quality(&mut jpeg, 92).encode(
        &rgb,
        width,
        height,
        ExtendedColorType::Rgb8,
    )?;
    Ok(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(jpeg)
    ))
}

/// How a watched stream plays: its sound, and what its pictures decode on.
pub(super) struct Sound {
    pub(super) speakers: Option<String>,
    pub(super) volume: Arc<stream_audio::Volume>,
    pub(super) controls: channel::Receiver<Control>,
    /// The last seconds watched, kept for a clip.
    pub(super) clips: Arc<crate::clips::Recorder>,
    /// Its pictures decode on the graphics card, where it can.
    pub(super) hardware: bool,
}
