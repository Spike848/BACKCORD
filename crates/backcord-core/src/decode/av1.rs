//! What an AV1 stream says of its pictures before any is decoded: its
//! keyframes, and the sequence header each comes with. From that the parent
//! module chooses between the graphics card and dav1d.

/// The OBUs read here, by the types the standard gives them.
const SEQUENCE_HEADER: u8 = 1;
const FRAME_HEADER: u8 = 3;
const FRAME: u8 = 6;
/// An OBU header's flags.
const EXTENSION: u8 = 0x04;
const HAS_SIZE: u8 = 0x02;

/// The widest or tallest picture taken, as the processor's decoders have it.
const MAX_SIDE: u32 = 8192;
/// The fewest pixels a stream's pictures have for the graphics card: dav1d
/// takes little of the processor for smaller ones, less than each picture's
/// way back from the card is worth.
const LEAST_PIXELS: u32 = 1280 * 720;

/// What a sequence header says of the pictures after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sequence {
    /// The largest its pictures get.
    pub width: u32,
    pub height: u32,
    /// Main profile's 4:2:0 at 8 bits, in colour.
    plain: bool,
    /// Pictures of several sizes in each unit, for viewers to choose from.
    layered: bool,
    /// Noise the decoder adds to each picture it shows, but not to those it
    /// builds on.
    grain: bool,
}

impl Sequence {
    /// Whether the graphics card may decode its pictures: every card with an
    /// AV1 decoder takes Main profile's. dav1d has what's left: other depths
    /// and layouts, layers, and grain, which FFmpeg has the card write into the
    /// very picture the next ones build on.
    pub fn fits_card(&self) -> bool {
        self.plain
            && !self.layered
            && !self.grain
            && (1..=MAX_SIDE).contains(&self.width)
            && (1..=MAX_SIDE).contains(&self.height)
    }

    /// Whether a live stream's are worth the card.
    pub fn worth_card(&self) -> bool {
        self.fits_card() && self.width * self.height >= LEAST_PIXELS
    }
}

/// The sequence header of a temporal unit decoding can start from: one whose
/// first picture is a keyframe that shows. None for any other.
pub(super) fn fresh(unit: &[u8]) -> Option<Sequence> {
    let (mut sequence, mut reduced) = (None, false);
    for (kind, payload) in (Obus { rest: unit }) {
        match kind {
            SEQUENCE_HEADER => {
                (sequence, reduced) = read(payload).map(|(it, reduced)| (Some(it), reduced))?;
            }
            FRAME_HEADER | FRAME => {
                // It begins with whether it only shows an earlier picture,
                // then its type, 0 for a keyframe, and whether it shows.
                let starts = reduced || payload.first().is_some_and(|bits| bits >> 4 == 0b0001);
                return sequence.filter(|_| starts);
            }
            _ => {}
        }
    }
    None
}

/// The sequence header in a file's `av1C`, and the OBUs it's among, which go
/// before each keyframe's.
#[cfg(any(windows, test))]
pub(super) fn configuration(data: &[u8]) -> Option<(Sequence, &[u8])> {
    // A marker bit and version 1, then three bytes the header repeats.
    let units = data.strip_prefix(&[0x81])?.get(3..)?;
    (Obus { rest: units })
        .find(|(kind, _)| *kind == SEQUENCE_HEADER)
        .and_then(|(_, payload)| read(payload))
        .map(|(sequence, _)| (sequence, units))
}

/// A unit's OBUs, each with its type and payload, up to one that's damaged.
/// The last may give no size, as DAVE leaves it: it goes on to the end.
struct Obus<'a> {
    rest: &'a [u8],
}

impl<'a> Iterator for Obus<'a> {
    type Item = (u8, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let header = *self.rest.first()?;
        let mut at = if header & EXTENSION == 0 { 1 } else { 2 };
        let mut size = None;
        if header & HAS_SIZE != 0 {
            let mut read = 0u64;
            for index in 0..8 {
                let byte = *self.rest.get(at)?;
                at += 1;
                read |= u64::from(byte & 0x7f) << (7 * index);
                if byte & 0x80 == 0 {
                    break;
                }
            }
            size = Some(usize::try_from(read).ok()?);
        }
        let payload = self.rest.get(at..)?;
        let payload = match size {
            Some(size) => payload.get(..size)?,
            None => payload,
        };
        self.rest = &self.rest[at + payload.len()..];
        Some(((header >> 3) & 0x0f, payload))
    }
}

/// The bits of a header, first to last.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn flag(&mut self) -> Option<bool> {
        let byte = self.data.get(self.at / 8)?;
        let bit = (byte >> (7 - self.at % 8)) & 1;
        self.at += 1;
        Some(bit == 1)
    }

    /// The next `count`, 32 at most.
    fn bits(&mut self, count: u32) -> Option<u32> {
        (0..count).try_fold(0, |value, _| Some((value << 1) | u32::from(self.flag()?)))
    }

    /// A number after as many zeros as it has bits.
    fn uvlc(&mut self) -> Option<()> {
        let mut zeros = 0;
        while !self.flag()? {
            zeros += 1;
        }
        // From 32 on the number has no bits of its own.
        if zeros < 32 {
            self.bits(zeros)?;
        }
        Some(())
    }
}

/// Reads a sequence header's payload, as section 5.5 of the AV1 standard lays
/// it out, and whether it's one for still pictures, whose frame headers are
/// shorter. None when it's cut short.
fn read(payload: &[u8]) -> Option<(Sequence, bool)> {
    let mut r = Bits {
        data: payload,
        at: 0,
    };
    let profile = r.bits(3)?;
    let _still = r.flag()?;
    let reduced = r.flag()?;
    let mut layered = false;
    if reduced {
        r.bits(5)?;
    } else {
        let mut decoder_model = false;
        let mut delay_bits = 0;
        // Its timing.
        if r.flag()? {
            r.bits(32)?;
            r.bits(32)?;
            if r.flag()? {
                r.uvlc()?;
            }
            decoder_model = r.flag()?;
            if decoder_model {
                delay_bits = r.bits(5)? + 1;
                r.bits(32)?;
                r.bits(10)?;
            }
        }
        let display_delay = r.flag()?;
        // The choices of layers, the first of which is decoded.
        for point in 0..=r.bits(5)? {
            let layers = r.bits(12)?;
            if point == 0 {
                layered = (layers >> 8).count_ones() > 1;
            }
            // The level, and from 4.0 on its tier.
            if r.bits(5)? > 7 {
                r.bits(1)?;
            }
            if decoder_model && r.flag()? {
                r.bits(delay_bits)?;
                r.bits(delay_bits)?;
                r.bits(1)?;
            }
            if display_delay && r.flag()? {
                r.bits(4)?;
            }
        }
    }
    let width_bits = r.bits(4)? + 1;
    let height_bits = r.bits(4)? + 1;
    let width = r.bits(width_bits)? + 1;
    let height = r.bits(height_bits)? + 1;
    // Frame ids.
    if !reduced && r.flag()? {
        r.bits(7)?;
    }
    // Large superblocks and two of intra's tools.
    r.bits(3)?;
    if !reduced {
        // Inter's tools, then those that go by the order pictures show in.
        r.bits(4)?;
        let order_hint = r.flag()?;
        if order_hint {
            r.bits(2)?;
        }
        // Screen content's tools: 2 leaves them to each picture.
        let screen_tools = if r.flag()? { 2 } else { r.bits(1)? };
        if screen_tools > 0 && !r.flag()? {
            r.bits(1)?;
        }
        if order_hint {
            r.bits(3)?;
        }
    }
    // Superres, CDEF and restoration.
    r.bits(3)?;
    // The colours.
    let deep = r.flag()?;
    if profile == 2 && deep {
        r.bits(1)?;
    }
    let mono = profile != 1 && r.flag()?;
    let described = if r.flag()? {
        Some((r.bits(8)?, r.bits(8)?, r.bits(8)?))
    } else {
        None
    };
    // Main profile has 4:2:0 alone, but for sRGB, which a stream may still say.
    let srgb = described == Some((1, 13, 0));
    let plain = profile == 0 && !deep && !mono && !srgb;
    if plain {
        // The range, where chroma sits, and whether U and V differ in their
        // quantizers.
        r.bits(4)?;
    }
    // Only a plain one's matters: the rest don't go to the card.
    let grain = plain && r.flag()?;
    let sequence = Sequence {
        width,
        height,
        plain,
        layered,
        grain,
    };
    Some((sequence, reduced))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sequence header's payload written bit by bit, as a live encoder's:
    /// Main profile, 8 bits, 4:2:0, but for what each test changes.
    struct Header {
        size: (u32, u32),
        layers: u32,
        deep: bool,
        mono: bool,
        grain: bool,
        timing: bool,
    }

    const PLAIN: Header = Header {
        size: (1920, 1080),
        layers: 0,
        deep: false,
        mono: false,
        grain: false,
        timing: false,
    };

    impl Header {
        fn write(&self) -> Vec<u8> {
            let mut bits: Vec<u8> = vec![];
            let mut push = |value: u32, count: u32| {
                bits.extend((0..count).rev().map(|at| ((value >> at) & 1) as u8));
            };
            push(0, 3); // profile
            push(0, 2); // still picture, reduced header
            push(self.timing.into(), 1);
            if self.timing {
                push(1001, 32);
                push(60_000, 32);
                push(1, 1); // equal intervals
                push(0b010, 3); // one tick a picture: uvlc 1
                push(0, 1); // decoder model
            }
            push(0, 1); // display delay
            push(0, 5); // one operating point
            push(self.layers, 12);
            push(8, 5); // level 4.0, whose tier follows
            push(0, 1);
            push(13, 4); // width bits - 1
            push(13, 4);
            push(self.size.0 - 1, 14);
            push(self.size.1 - 1, 14);
            push(0, 1); // frame ids
            push(0, 3); // superblocks, intra's tools
            push(0, 4); // inter's tools
            push(1, 1); // order hint
            push(0, 2);
            push(1, 1); // screen content's tools, as each picture says
            push(1, 1); // integer motion too
            push(6, 3); // order hint bits - 1
            push(0b010, 3); // superres, CDEF, restoration
            push(self.deep.into(), 1);
            push(self.mono.into(), 1);
            push(0, 1); // colours described
            push(0, 1); // range
            if !self.mono {
                push(0, 3); // chroma's place, separate quantizers
            }
            push(self.grain.into(), 1);
            push(1, 1); // the trailing bit
            bits.chunks(8)
                .map(|byte| {
                    byte.iter()
                        .enumerate()
                        .fold(0, |value, (at, bit)| value | (bit << (7 - at)))
                })
                .collect()
        }

        fn read(&self) -> Sequence {
            read(&self.write()).unwrap().0
        }
    }

    fn obu(kind: u8, payload: &[u8]) -> Vec<u8> {
        let mut obu = vec![(kind << 3) | HAS_SIZE, payload.len() as u8];
        obu.extend(payload);
        obu
    }

    #[test]
    fn a_header_says_what_the_card_may_decode() {
        let plain = PLAIN.read();
        assert_eq!((plain.width, plain.height), (1920, 1080));
        assert!(plain.fits_card() && plain.worth_card());
        let timed = Header {
            timing: true,
            ..PLAIN
        };
        assert_eq!(timed.read(), plain, "its timing is passed over");
        let one_layer = Header {
            layers: 0x103,
            ..PLAIN
        };
        assert!(one_layer.read().worth_card(), "layers in time alone");
        for (what, header) in [
            (
                "10 bits",
                Header {
                    deep: true,
                    ..PLAIN
                },
            ),
            (
                "greys",
                Header {
                    mono: true,
                    ..PLAIN
                },
            ),
            (
                "grain",
                Header {
                    grain: true,
                    ..PLAIN
                },
            ),
            (
                "layers of two sizes",
                Header {
                    layers: 0x301,
                    ..PLAIN
                },
            ),
        ] {
            assert!(!header.read().fits_card(), "{what}");
        }
    }

    #[test]
    fn small_streams_stay_on_the_processor() {
        let sized = |size| Header { size, ..PLAIN }.read();
        assert!(sized((1280, 720)).worth_card());
        assert!(sized((720, 1280)).worth_card());
        assert!(!sized((854, 480)).worth_card());
        assert!(sized((854, 480)).fits_card(), "a file's may still go");
        assert!(sized((8192, 8192)).worth_card());
        assert!(!sized((8192, 8193)).fits_card());
    }

    #[test]
    fn a_unit_starts_afresh_at_a_keyframe_that_shows() {
        let header = obu(SEQUENCE_HEADER, &PLAIN.write());
        let unit = |frame: &[u8]| [&[0x12, 0][..], &header, frame].concat();
        assert_eq!(fresh(&unit(&obu(FRAME, &[0x10, 0]))), Some(PLAIN.read()));
        assert!(fresh(&unit(&obu(FRAME_HEADER, &[0x10]))).is_some());
        // As DAVE leaves it, without a size; and with an extension.
        assert!(fresh(&unit(&[FRAME << 3, 0x10, 0])).is_some());
        assert!(fresh(&unit(&[(FRAME << 3) | EXTENSION, 0, 0x10])).is_some());
        // One that stays hidden, an inter picture, and an earlier one shown
        // again.
        for first in [0x00, 0x30, 0x80] {
            assert_eq!(fresh(&unit(&obu(FRAME, &[first, 0]))), None, "{first:#x}");
        }
        assert_eq!(fresh(&obu(FRAME, &[0x10, 0])), None, "no header");
        assert_eq!(fresh(&header), None, "no picture");
        assert_eq!(fresh(&[]), None);
    }

    #[test]
    fn a_files_configuration_gives_its_header() {
        let header = obu(SEQUENCE_HEADER, &PLAIN.write());
        let file = [&[0x81, 8, 0x0c, 0][..], &header].concat();
        assert_eq!(configuration(&file), Some((PLAIN.read(), &header[..])));
        assert_eq!(configuration(&file[..4]), None, "without one");
        assert_eq!(configuration(&[0x01, 8, 0x0c, 0]), None, "no marker");
        assert_eq!(configuration(&[0x81, 8]), None);
    }

    #[test]
    fn broken_data_av1_headers_are_read_or_left() {
        use crate::broken::{MIB, throw};
        let header = obu(SEQUENCE_HEADER, &PLAIN.write());
        let unit = [&header[..], &obu(FRAME, &[0x10, 0])].concat();
        let file = [&[0x81, 8, 0x0c, 0][..], &header].concat();
        throw("av1 headers", vec![unit, file], 4 * MIB, |data| {
            let _ = (fresh(data), configuration(data));
        });
    }
}
