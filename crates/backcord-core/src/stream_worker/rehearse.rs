//! Trying the encoder before going live: how many frames a second it really
//! makes at the quality chosen. Nothing is sent, and of what would be shared
//! only the size is taken.

use super::*;

/// How long the encoder is tried for, once it has warmed up.
const TRIED_FOR: Duration = Duration::from_secs(2);
/// The frames it warms up on, which a graphics card starts slower with.
const WARM_UP: u64 = 10;
/// The test picture moves by this many lines a frame, this many times
/// before it turns back. Even, as chroma has half the lines.
const STEP: usize = 8;
const LAPS: usize = 32;
/// What's tried where the source's own size isn't known before it's opened.
const USUAL: (u32, u32) = (1920, 1080);

/// Encodes a moving test picture as fast as the encoder a stream of
/// `source` would get takes it, and reports how fast that was; nothing if
/// it's stopped first.
pub(super) fn rehearse(
    source: &Source,
    (most_width, most_height): (u32, u32),
    fps: u32,
    (effort, hardware): (Effort, bool),
    stop: &AtomicBool,
    report: &mut dyn FnMut(Report),
) -> Result<()> {
    let fps = fps.clamp(1, 60);
    let own = own_size(source, stop);
    let (width, height) = fit(own.0, own.1, most_width, most_height);
    let kbps = stream_connection::max_bitrate(height) / 1000;
    let open = |codec| {
        Encoder::new(
            codec,
            width,
            height,
            fps,
            kbps,
            effort,
            hardware,
            Colours::of_stream(height),
        )
    };
    // The first of the codecs the stream would offer.
    let mut encoder = match GPU_CODECS
        .into_iter()
        .filter(|_| hardware)
        .find_map(|codec| open(codec).ok())
    {
        Some(encoder) => encoder,
        None => open(stream_connection::SEND_CODEC)?,
    };
    let picture = Moving::new(width as usize, height as usize);
    let mut began = Instant::now();
    let mut frame = 0u64;
    while !stop.load(Ordering::Relaxed) {
        if frame == WARM_UP {
            began = Instant::now();
        }
        if frame > WARM_UP && began.elapsed() >= TRIED_FOR {
            let made = (frame - WARM_UP) as f64 / began.elapsed().as_secs_f64();
            report(Report::Rehearsed(Rehearsal {
                engine: encoder.engine().to_owned(),
                codec: encoder.codec().name().to_owned(),
                width,
                height,
                fps: made as u32,
            }));
            return Ok(());
        }
        let pts = frame * encode::CLOCK / u64::from(fps);
        encoder.encode_picture(&picture.at(frame), pts, frame == 0)?;
        frame += 1;
    }
    Ok(())
}

/// The size `source` is captured at.
fn own_size(source: &Source, stop: &AtomicBool) -> (u32, u32) {
    let (id, window) = match source {
        Source::Display(id) => (*id, false),
        Source::Window(id) => (*id, true),
        _ => return USUAL,
    };
    match glance_at(id, window, stop) {
        // Not a minimized window's pixel.
        Ok(Some(picture)) if picture.width() >= 64 && picture.height() >= 64 => {
            (picture.width(), picture.height())
        }
        _ => USUAL,
    }
}

/// A test picture taller than the frames, each of which shows it from
/// another line: it moves without taking any time to draw.
struct Moving {
    width: usize,
    height: usize,
    y: Vec<u8>,
    u: Vec<u8>,
    v: Vec<u8>,
}

impl Moving {
    /// For frames of `width` by `height`, both even.
    fn new(width: usize, height: usize) -> Self {
        let lines = height + STEP * LAPS;
        // Blocks with a grain over them, as text and games have edges and
        // detail.
        let y = (0..width * lines)
            .map(|at| {
                let (x, y) = (at % width, at / width);
                (40 + ((x / 8) ^ (y / 8)) % 128 + (x * 7 + y * 13) % 11) as u8
            })
            .collect();
        let chroma = |from: usize| {
            (0..width / 2 * (lines / 2))
                .map(|at| (from + (at / (width / 2) / 16) % 64) as u8)
                .collect()
        };
        Self {
            width,
            height,
            y,
            u: chroma(90),
            v: chroma(110),
        }
    }

    /// The picture's frame `frame`, down and back up again.
    fn at(&self, frame: u64) -> crate::picture::I420<'_> {
        let turn = (frame % (2 * LAPS as u64)) as usize;
        let line = turn.min(2 * LAPS - turn) * STEP;
        let (row, half) = (self.width, self.width / 2);
        crate::picture::I420 {
            width: self.width as u32,
            height: self.height as u32,
            y: &self.y[line * row..][..self.height * row],
            u: &self.u[line / 2 * half..][..self.height / 2 * half],
            v: &self.v[line / 2 * half..][..self.height / 2 * half],
            strides: [row as u32, half as u32, half as u32],
        }
    }
}
