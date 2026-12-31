//! The frames of a moving WebP or GIF, each read as the still picture it is:
//! wrapped in a file of its own for the still decoders, Blood's among them
//! (`still.rs`), then put on the canvas here. The image crate's own reader
//! never clears a WebP's frame that its file has gone before the next, which
//! left a trail behind stickers that move.

use std::io::{BufRead, Read, Seek, SeekFrom};

use image::{Delay, Frame, ImageResult, RgbaImage};

/// The canvas's `pixels` as a frame that shows for `millis`.
fn frame(size: (u32, u32), pixels: Vec<u8>, millis: u32) -> Option<ImageResult<Frame>> {
    let pixels = RgbaImage::from_raw(size.0, size.1, pixels)?;
    let delay = Delay::from_numer_denom_ms(millis, 1);
    Some(Ok(Frame::from_parts(pixels, 0, 0, delay)))
}

/// Where a frame goes on the canvas: its left, top, width and height.
type Place = (usize, usize, usize, usize);

/// The largest frame's file: one of the largest canvas, uncompressed.
const LARGEST: u32 = 64 * 1024 * 1024;

/// A moving WebP's.
pub(super) struct WebP<R> {
    file: R,
    /// Where the next chunk starts, and the file's last one ends.
    at: u64,
    end: u64,
    width: u32,
    height: u32,
    /// Whether the file says any of it is see-through.
    clear: bool,
    canvas: Vec<u8>,
    /// The last frame's, when it's cleared before the next.
    leaves: Option<Place>,
    /// A frame's own file, as it's read.
    still: Vec<u8>,
}

fn three(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0])
}

impl<R: Read + Seek> WebP<R> {
    /// The moving WebP in `file`, from its start; none for anything else.
    pub(super) fn new(mut file: R) -> Option<Self> {
        let mut head = [0; 30];
        file.read_exact(&mut head).ok()?;
        let moves = head.starts_with(b"RIFF") && &head[8..16] == b"WEBPVP8X" && head[20] & 2 != 0;
        let size = u32::from_le_bytes(head[16..20].try_into().ok()?);
        (moves && size >= 10).then_some(())?;
        let riff = u32::from_le_bytes(head[4..8].try_into().ok()?);
        Some(Self {
            file,
            at: 20 + u64::from(size) + u64::from(size % 2),
            end: 8 + u64::from(riff),
            width: three(&head[24..]) + 1,
            height: three(&head[27..]) + 1,
            clear: head[20] & 0x10 != 0,
            canvas: Vec::new(),
            leaves: None,
            still: Vec::new(),
        })
    }

    pub(super) fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Puts the next frame on the canvas, and gives how long it shows.
    fn advance(&mut self) -> Option<u32> {
        let size = loop {
            (self.at + 8 <= self.end).then_some(())?;
            self.file.seek(SeekFrom::Start(self.at)).ok()?;
            let mut head = [0; 8];
            self.file.read_exact(&mut head).ok()?;
            let size = u32::from_le_bytes(head[4..].try_into().ok()?);
            self.at += 8 + u64::from(size) + u64::from(size % 2);
            if &head[..4] == b"ANMF" {
                break size;
            }
        };
        (24..=LARGEST).contains(&size).then_some(())?;
        let mut head = [0; 16];
        self.file.read_exact(&mut head).ok()?;
        let (left, top) = (three(&head) * 2, three(&head[3..]) * 2);
        let (wide, tall) = (three(&head[6..]) + 1, three(&head[9..]) + 1);
        (left + wide <= self.width && top + tall <= self.height).then_some(())?;
        let (over, leaves) = (head[15] & 2 == 0, head[15] & 1 != 0);
        let seen_through = self.wrap(size - 16, wide, tall)?;
        let new = crate::still::pixels(&self.still, wide, tall)?;

        let row = self.width as usize * 4;
        if self.canvas.is_empty() {
            self.canvas = vec![0; row * self.height as usize];
        }
        if let Some((left, top, wide, tall)) = self.leaves.take() {
            for line in self.canvas.chunks_exact_mut(row).skip(top).take(tall) {
                line[left * 4..][..wide * 4].fill(0);
            }
        }
        let place = [left, top, wide, tall].map(|side| side as usize);
        let [left, top, wide, tall] = place;
        let lines = self.canvas.chunks_exact_mut(row).skip(top);
        for (line, new) in lines.zip(new.chunks_exact(wide * 4)) {
            let line = &mut line[left * 4..][..wide * 4];
            if over && seen_through {
                blend(line, new);
            } else {
                line.copy_from_slice(new);
            }
        }
        self.leaves = leaves.then_some((left, top, wide, tall));
        Some(three(&head[12..]))
    }

    /// Makes [`Self::still`] of the next `size` bytes, a frame's chunks, and
    /// gives whether it may be see-through.
    fn wrap(&mut self, size: u32, wide: u32, tall: u32) -> Option<bool> {
        self.still.clear();
        self.still
            .extend(*b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0");
        self.still.extend(&(wide - 1).to_le_bytes()[..3]);
        self.still.extend(&(tall - 1).to_le_bytes()[..3]);
        let chunks = self.still.len();
        let read = self.file.by_ref().take(u64::from(size));
        let read = { read }.read_to_end(&mut self.still).ok()?;
        (read == size as usize).then_some(())?;
        // A picture on its own starts with its size.
        let alone = match self.still.get(chunks..chunks + 4)? {
            b"ALPH" => None,
            b"VP8 " => Some(false),
            b"VP8L" => Some(true),
            _ => return None,
        };
        if alone.is_some() {
            self.still.drain(12..chunks);
        } else {
            self.still[20] = 0x10;
        }
        let riff = (self.still.len() - 8) as u32;
        self.still[4..8].copy_from_slice(&riff.to_le_bytes());
        Some(alone.unwrap_or(true))
    }
}

impl<R: Read + Seek> Iterator for WebP<R> {
    type Item = ImageResult<Frame>;

    fn next(&mut self) -> Option<Self::Item> {
        let millis = self.advance()?;
        let mut pixels = self.canvas.clone();
        if !self.clear {
            pixels.chunks_exact_mut(4).for_each(|pixel| pixel[3] = 255);
        }
        frame(self.dimensions(), pixels, millis)
    }
}

/// `new` over `line`, neither premultiplied, as the image crate does it.
fn blend(line: &mut [u8], new: &[u8]) {
    for (under, over) in line.chunks_exact_mut(4).zip(new.chunks_exact(4)) {
        let alpha = u32::from(over[3]);
        if alpha == 255 {
            under.copy_from_slice(over);
        } else if alpha > 0 {
            let part = u32::from(under[3]) * (255 - alpha);
            let kept = (part + 128 + ((part + 128) >> 8)) >> 8;
            let all = alpha + kept;
            let scale = (1 << 24) / all;
            for (under, over) in under[..3].iter_mut().zip(over) {
                let sum = u32::from(*over) * alpha + u32::from(*under) * kept;
                *under = ((sum * scale) >> 24) as u8;
            }
            under[3] = all as u8;
        }
    }
}

/// A GIF's.
pub(super) struct Gif<R> {
    file: R,
    width: u32,
    height: u32,
    /// The colours of the frames that bring none.
    colours: Vec<u8>,
    canvas: Vec<u8>,
    /// A frame's own file, as it's read.
    still: Vec<u8>,
}

/// The bytes of the colours that a GIF's `flags` announce.
fn table(flags: u8) -> usize {
    if flags & 0x80 == 0 {
        0
    } else {
        3 << ((flags & 7) + 1)
    }
}

impl<R: BufRead> Gif<R> {
    /// The GIF in `file`, from its start; none for anything else.
    pub(super) fn new(mut file: R) -> Option<Self> {
        let mut head = [0; 13];
        file.read_exact(&mut head).ok()?;
        matches!(&head[..6], b"GIF87a" | b"GIF89a").then_some(())?;
        let mut colours = vec![0; table(head[10])];
        file.read_exact(&mut colours).ok()?;
        let side = |at: usize| u32::from(u16::from_le_bytes([head[at], head[at + 1]]));
        Some(Self {
            file,
            width: side(6),
            height: side(8),
            colours,
            canvas: Vec::new(),
            still: Vec::new(),
        })
    }

    pub(super) fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let mut bytes = [0; N];
        self.file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }

    /// Adds a run of blocks to [`Self::still`], each its length first, up to
    /// the empty one that ends it.
    fn blocks(&mut self) -> Option<()> {
        loop {
            let [length] = self.bytes()?;
            self.still.push(length);
            if length == 0 {
                return Some(());
            }
            let at = self.still.len();
            (at < LARGEST as usize).then_some(())?;
            self.still.resize(at + usize::from(length), 0);
            self.file.read_exact(&mut self.still[at..]).ok()?;
        }
    }
}

impl<R: BufRead> Iterator for Gif<R> {
    type Item = ImageResult<Frame>;

    fn next(&mut self) -> Option<Self::Item> {
        // What the block before a frame says: its flags, how it leaves the
        // canvas among them, its see-through colour, and how long it shows.
        let (mut flags, mut through, mut millis) = (0, 0, 0);
        loop {
            match self.bytes()? {
                [0x21] => {
                    let [kind] = self.bytes()?;
                    self.still.clear();
                    self.blocks()?;
                    if let (0xf9, [4, says, low, high, colour, ..]) = (kind, &self.still[..]) {
                        (flags, through) = (*says, *colour);
                        millis = u32::from(u16::from_le_bytes([*low, *high])) * 10;
                    }
                }
                [0x2c] => break,
                _ => return None,
            }
        }
        let head: [u8; 9] = self.bytes()?;
        let side = |at: usize| u32::from(u16::from_le_bytes([head[at], head[at + 1]]));
        let [left, top, wide, tall] = [0, 2, 4, 6].map(side);
        let most = crate::decode_limits::SIDE;
        (wide > 0 && tall > 0 && wide <= most && tall <= most).then_some(())?;
        (u64::from(wide) * u64::from(tall) <= super::pictures::MAX_CANVAS).then_some(())?;

        let own = table(head[8]);
        let colours = if own > 0 { own } else { self.colours.len() };
        (colours > 0).then_some(())?;
        // The colours' number, as the flags have it.
        let number = (colours / 3).ilog2() as u8 - 1;
        self.still.clear();
        self.still.extend(b"GIF89a");
        self.still.extend(&head[4..8]);
        self.still.extend([0x80 | number, 0, 0]);
        if own > 0 {
            let at = self.still.len();
            self.still.resize(at + own, 0);
            self.file.read_exact(&mut self.still[at..]).ok()?;
        } else {
            self.still.extend(&self.colours);
        }
        self.still
            .extend([0x21, 0xf9, 4, flags & 1, 0, 0, through, 0]);
        self.still.extend([0x2c, 0, 0, 0, 0]);
        self.still.extend(&head[4..8]);
        self.still.push(head[8] & 0x40);
        let [codes] = self.bytes()?;
        self.still.push(codes);
        self.blocks()?;
        self.still.push(0x3b);
        let new = crate::still::pixels(&self.still, wide, tall)?;

        let row = self.width as usize * 4;
        if self.canvas.is_empty() {
            self.canvas = vec![0; row * self.height as usize];
        }
        let [left, top, wide] = [left, top, wide].map(|side| side as usize);
        // A frame's part past the canvas isn't shown.
        let shown = wide.min((self.width as usize).saturating_sub(left)) * 4;
        let over = |canvas: &mut [u8], leaves: bool| {
            let lines = canvas.chunks_exact_mut(row.max(1)).skip(top);
            for (line, new) in lines.zip(new.chunks_exact(wide * 4)) {
                if shown == 0 {
                    return;
                }
                let line = &mut line[left * 4..][..shown];
                if leaves {
                    line.fill(0);
                    continue;
                }
                for (under, over) in line.chunks_exact_mut(4).zip(new.chunks_exact(4)) {
                    if over[3] != 0 {
                        under.copy_from_slice(over);
                    }
                }
            }
        };
        let pixels = match flags >> 2 & 7 {
            // The canvas as it was before it.
            3 => {
                let mut pixels = self.canvas.clone();
                over(&mut pixels, false);
                pixels
            }
            leaves => {
                over(&mut self.canvas, false);
                let pixels = self.canvas.clone();
                if leaves == 2 {
                    over(&mut self.canvas, true);
                }
                pixels
            }
        };
        frame(self.dimensions(), pixels, millis)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{AnimationDecoder as _, codecs, codecs::webp::WebPEncoder};

    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const NONE: [u8; 4] = [0; 4];

    fn shown(frames: impl Iterator<Item = ImageResult<Frame>>) -> Vec<(u32, RgbaImage)> {
        frames
            .map(|frame| {
                let frame = frame.expect("read");
                let (millis, one) = frame.delay().numer_denom_ms();
                (millis / one, frame.into_buffer())
            })
            .collect()
    }

    /// A moving WebP, `side` square, of plain squares: each its left and top,
    /// its side, its colour, and its flags.
    fn webp(side: u32, frames: &[(u32, u32, u32, [u8; 4], u8)]) -> Vec<u8> {
        let mut data = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x12\0\0\0".to_vec();
        data.extend(&(side - 1).to_le_bytes()[..3]);
        data.extend(&(side - 1).to_le_bytes()[..3]);
        data.extend(b"ANIM\x06\0\0\0\0\0\0\0\0\0");
        for (left, top, side, colour, flags) in frames {
            let mut still = Vec::new();
            RgbaImage::from_pixel(*side, *side, image::Rgba(*colour))
                .write_with_encoder(WebPEncoder::new_lossless(&mut still))
                .expect("written");
            let picture = &still[12..];
            data.extend(b"ANMF");
            data.extend((picture.len() as u32 + 16).to_le_bytes());
            for number in [left / 2, top / 2, side - 1, side - 1, 40] {
                data.extend(&number.to_le_bytes()[..3]);
            }
            data.push(*flags);
            data.extend(picture);
        }
        let riff = data.len() as u32 - 8;
        data[4..8].copy_from_slice(&riff.to_le_bytes());
        data
    }

    /// The image crate's reader left the square that had moved on behind.
    #[test]
    fn a_webps_frame_that_goes_leaves_no_trail() {
        let data = webp(80, &[(0, 0, 70, RED, 1), (10, 10, 70, BLUE, 0)]);
        let frames = shown(WebP::new(Cursor::new(&data)).expect("moves"));
        assert_eq!(frames.len(), 2);
        assert_eq!((frames[0].0, frames[0].1.get_pixel(4, 4).0), (40, RED));
        assert_eq!(frames[1].1.get_pixel(4, 4).0, NONE);
        assert_eq!(frames[1].1.get_pixel(20, 20).0, BLUE);
    }

    #[test]
    fn a_webps_frame_that_stays_shows_through_the_next() {
        let half = [0, 0, 255, 128];
        // Over what's there, then in its place.
        let data = webp(
            80,
            &[(0, 0, 80, RED, 0), (0, 0, 70, half, 0), (0, 0, 70, half, 2)],
        );
        let frames = shown(WebP::new(Cursor::new(&data)).expect("moves"));
        let over = frames[1].1.get_pixel(4, 4).0;
        assert!(over[0].abs_diff(127) <= 1 && over[2].abs_diff(128) <= 1 && over[3] == 255);
        assert_eq!(frames[1].1.get_pixel(75, 75).0, RED);
        assert_eq!(frames[2].1.get_pixel(4, 4).0, half);
    }

    /// Every way a frame leaves the canvas, with colours of its own or the
    /// file's, see-through or not, in rows out of order, and past the edge.
    #[test]
    fn a_gifs_frames_are_the_image_crates() {
        use gif::DisposalMethod::{Any, Background, Keep, Previous};
        let colours = [255, 0, 0, 0, 255, 0, 0, 0, 255, 9, 9, 9];
        let mut data = Vec::new();
        let mut encoder = gif::Encoder::new(&mut data, 90, 70, &colours).expect("begun");
        for turn in 0..16u16 {
            let (width, height) = (90 - turn * 3, 70 - turn * 4);
            let pixels = (0..width * height).map(|at| ((at / 7 + at / width + turn) % 4) as u8);
            let frame = gif::Frame {
                delay: turn + 2,
                dispose: [Keep, Background, Previous, Any][usize::from(turn % 4)],
                transparent: (turn % 3 > 0).then_some(1),
                left: turn * 4,
                top: turn * 2,
                width,
                height,
                interlaced: false,
                palette: (turn % 5 == 0).then(|| colours.iter().rev().copied().collect()),
                buffer: pixels.collect::<Vec<_>>().into(),
                ..gif::Frame::default()
            };
            encoder.write_frame(&frame).expect("written");
        }
        drop(encoder);
        let hello = include_bytes!("../../../../testing/fixtures/gifs/hello.gif");
        for data in [&data[..], hello] {
            let theirs = codecs::gif::GifDecoder::new(Cursor::new(data)).expect("a GIF");
            let theirs = shown(theirs.into_frames());
            let ours = shown(Gif::new(Cursor::new(data)).expect("a GIF"));
            assert_eq!(ours.len(), theirs.len());
            for (at, (ours, theirs)) in ours.iter().zip(&theirs).enumerate() {
                assert!(ours == theirs, "frame {at}");
            }
        }
    }

    #[test]
    fn a_file_cut_short_gives_the_frames_it_has() {
        let data = webp(80, &[(0, 0, 80, RED, 0), (0, 0, 70, BLUE, 0)]);
        let hello = include_bytes!("../../../../testing/fixtures/gifs/hello.gif");
        for end in 0..data.len() {
            if let Some(frames) = WebP::new(Cursor::new(&data[..end])) {
                assert!(frames.count() < 2);
            }
        }
        for end in (0..hello.len()).step_by(37) {
            if let Some(frames) = Gif::new(Cursor::new(&hello[..end])) {
                assert!(frames.count() <= 8);
            }
        }
        assert!(WebP::new(Cursor::new(&hello[..])).is_none());
        assert!(Gif::new(Cursor::new(&data)).is_none());
    }
}
