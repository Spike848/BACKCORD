//! Pictures that say what they are: an H264 frame's shape, as the packetizer
//! and the assembler take it, holding its film's number and its own. No
//! decoder reads one, but a viewer can tell which picture it was given, and
//! whether all of it came.

use backcord_discord::rtp;

/// A keyframe's picture unit goes out in several packets, any other in one.
const KEYFRAME: usize = 4000;
const BETWEEN: usize = 300;

const SEQUENCE_PARAMETERS: u8 = 0x67;
const PICTURE_PARAMETERS: u8 = 0x68;
const STARTS_ANEW: u8 = 0x65;
const BUILDS_ON_THE_LAST: u8 = 0x41;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Which camera or stream it's of: each one started counts up.
    pub film: u32,
    pub number: u32,
}

impl Picture {
    pub fn encode(self, keyframe: bool) -> Vec<u8> {
        let mut data = Vec::with_capacity(KEYFRAME + 64);
        let mut unit = |header: u8, body: &[u8]| {
            data.extend_from_slice(&[0, 0, 0, 1, header]);
            data.extend_from_slice(body);
        };
        let mut body = format!("film {} picture {};", self.film, self.number).into_bytes();
        if keyframe {
            unit(SEQUENCE_PARAMETERS, b"sequence");
            unit(PICTURE_PARAMETERS, b"picture");
            body.resize(KEYFRAME, b'.');
            unit(STARTS_ANEW, &body);
        } else {
            body.resize(BETWEEN, b'.');
            unit(BUILDS_ON_THE_LAST, &body);
        }
        data
    }

    /// The picture a frame holds; none when any of it is missing or wrong.
    pub fn read(data: &[u8], keyframe: bool) -> Option<Self> {
        let units = rtp::nal_units(data);
        let (&header, body) = units.last()?.split_first()?;
        let whole = if keyframe {
            units.len() == 3 && header == STARTS_ANEW && body.len() == KEYFRAME
        } else {
            units.len() == 1 && header == BUILDS_ON_THE_LAST && body.len() == BETWEEN
        };
        let (name, rest) = std::str::from_utf8(body).ok()?.split_once(';')?;
        if !whole || rest.bytes().any(|byte| byte != b'.') {
            return None;
        }
        let mut words = name.split(' ');
        Some(Self {
            film: words.nth(1)?.parse().ok()?,
            number: words.nth(1)?.parse().ok()?,
        })
    }
}

/// The header and length of each of a frame's units, to say what's wrong
/// with one.
pub fn units(data: &[u8]) -> Vec<(u8, usize)> {
    let sized = |unit: &&[u8]| Some((*unit.first()?, unit.len()));
    rtp::nal_units(data).iter().filter_map(sized).collect()
}
