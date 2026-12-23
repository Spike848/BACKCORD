//! H264 and H265 as MP4 and Matroska files hold them, each unit after its
//! length and the parameter sets apart, turned into Annex B, each after a
//! start code, which Windows' decoders take.

const START: [u8; 4] = [0, 0, 0, 1];

/// What a file's configuration (`avcC` or `hvcC`) says.
pub(super) struct Configuration {
    /// The parameter sets, in Annex B, to go before each keyframe.
    pub sets: Vec<u8>,
    /// The bytes each unit's length takes.
    pub length: usize,
    /// Its pictures are 10 bits deep, as HDR phones film.
    pub deep: bool,
}

/// The next `count` bytes of `rest`, which goes on after them.
fn take<'a>(rest: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
    let (taken, left) = rest.split_at_checked(count)?;
    *rest = left;
    Some(taken)
}

fn number(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .fold(0, |number, byte| (number << 8) | usize::from(*byte))
}

/// Reads `data`. None when it's damaged or in Annex B already, and for a
/// profile other than 4:2:0's at 8 bits, or H265's at 10, which cards may not
/// decode.
pub(super) fn configuration(hevc: bool, data: &[u8]) -> Option<Configuration> {
    let mut rest = data;
    let mut sets = Vec::new();
    let mut deep = false;
    let length = if hevc {
        let header = take(&mut rest, 23)?;
        // Main and Main 10. The bytes after the profile say how deep luma
        // and chroma are, past 8 bits.
        if header[0] != 1 {
            return None;
        }
        deep = match (header[1] & 0x1f, header[17] & 7, header[18] & 7) {
            (1, _, _) | (2, 0, 0) => false,
            (2, 2, 2) => true,
            _ => return None,
        };
        for _ in 0..header[22] {
            let kind = take(&mut rest, 1)?[0] & 0x3f;
            let count = number(take(&mut rest, 2)?);
            for _ in 0..count {
                let size = number(take(&mut rest, 2)?);
                let unit = take(&mut rest, size)?;
                // The VPS, SPS and PPS, without any SEI.
                if (32..=34).contains(&kind) {
                    sets.extend(START);
                    sets.extend(unit);
                }
            }
        }
        header[21] & 3
    } else {
        let header = take(&mut rest, 5)?;
        // Baseline, Main and High.
        if header[0] != 1 || !matches!(header[1], 66 | 77 | 100) {
            return None;
        }
        // The SPSs, then the PPSs.
        for mask in [0x1f, 0xff] {
            let count = take(&mut rest, 1)?[0] & mask;
            for _ in 0..count {
                let size = number(take(&mut rest, 2)?);
                sets.extend(START);
                sets.extend(take(&mut rest, size)?);
            }
        }
        header[4] & 3
    };
    (!sets.is_empty()).then_some(Configuration {
        sets,
        length: usize::from(length) + 1,
        deep,
    })
}

/// Adds `packet`'s units to `out`, but for access unit delimiters, which
/// would come after the parameter sets put before them, and H265's units of
/// no standard kind, as Dolby Vision's. None when a length runs past the
/// packet.
pub(super) fn append(hevc: bool, length: usize, packet: &[u8], out: &mut Vec<u8>) -> Option<()> {
    let mut rest = packet;
    while !rest.is_empty() {
        let size = number(take(&mut rest, length)?);
        let unit = take(&mut rest, size)?;
        let Some(first) = unit.first() else { continue };
        let left_out = if hevc {
            matches!((first >> 1) & 0x3f, 35 | 48..)
        } else {
            first & 0x1f == 9
        };
        if !left_out {
            out.extend(START);
            out.extend(unit);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_h264_becomes_annex_b() {
        let avcc = [
            1, 100, 0, 40, 0xff, 0xe1, 0, 3, 0x67, 1, 2, 1, 0, 2, 0x68, 3,
        ];
        let read = configuration(false, &avcc).unwrap();
        assert_eq!(read.length, 4);
        assert_eq!(read.sets, [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3]);
        // A delimiter, then a picture.
        let packet = [0, 0, 0, 2, 9, 0xf0, 0, 0, 0, 2, 0x65, 7];
        let mut out = Vec::new();
        append(false, read.length, &packet, &mut out).unwrap();
        assert_eq!(out, [0, 0, 0, 1, 0x65, 7]);
        assert!(append(false, 4, &[0, 0, 0, 9, 1], &mut out).is_none());
        // High 10, one cut short, and Annex B.
        let mut deep = avcc;
        deep[1] = 110;
        assert!(configuration(false, &deep).is_none());
        assert!(configuration(false, &avcc[..10]).is_none());
        assert!(configuration(false, &[0, 0, 0, 1, 0x67, 1, 2]).is_none());
    }

    #[test]
    fn a_files_h265_becomes_annex_b() {
        let mut hvcc = vec![0; 23];
        (hvcc[0], hvcc[1], hvcc[21], hvcc[22]) = (1, 1, 0xff, 2);
        hvcc.extend([0xa1, 0, 1, 0, 2, 0x42, 1]);
        // An SEI, left out.
        hvcc.extend([39, 0, 1, 0, 2, 0x4e, 1]);
        let read = configuration(true, &hvcc).unwrap();
        assert_eq!(
            (read.length, read.sets.as_slice()),
            (4, &[0, 0, 0, 1, 0x42, 1][..])
        );
        assert!(!read.deep);
        // Main 10, at 10 bits and at depths that don't match; then a
        // profile no card may take.
        hvcc[1] = 2;
        (hvcc[17], hvcc[18]) = (0xfa, 0xfa);
        assert!(configuration(true, &hvcc).unwrap().deep);
        hvcc[18] = 0xf8;
        assert!(configuration(true, &hvcc).is_none());
        hvcc[1] = 4;
        assert!(configuration(true, &hvcc).is_none());
        // A picture, then Dolby Vision's own unit.
        let packet = [0, 0, 0, 2, 2, 1, 0, 0, 0, 2, 62 << 1, 1];
        let mut out = Vec::new();
        append(true, 4, &packet, &mut out).unwrap();
        assert_eq!(out, [0, 0, 0, 1, 2, 1]);
    }
}
