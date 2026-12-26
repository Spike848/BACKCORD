//! Unpacks the smaller file a release carries beside its portable ZIP: the
//! program alone, compressed with zstd, `BACKCORD-0.5.0-windows-x64.exe.zst`,
//! which `scripts/release_package.py` makes (`pack_program`).
//!
//! It runs only on a file whose SHA-256 is among the release's signed sums.
//! Even so it takes one frame alone, that says how large the program is and
//! ends with a checksum, looks no further back than [`WINDOW_LOG`] allows,
//! and holds no more than that window and two small buffers in memory.

use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

use zstd_safe::{DCtx, DParameter, InBuffer, OutBuffer, get_error_name, get_frame_content_size};

use super::install::{Failed, LARGEST_PROGRAM};

/// How far back the file may refer, as a power of two: 8 MiB, zstd level
/// 19's own. One that asks for more is refused rather than given the memory.
const WINDOW_LOG: u32 = 23;

/// How a zstd frame starts.
const MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];
/// The bit of the byte after it that says a checksum ends the frame.
const CHECKSUM: u8 = 0b100;

/// How large the program in the frame `head` starts is, or nothing when it
/// isn't a frame with a size and a checksum.
fn promised(head: &[u8]) -> Option<u64> {
    if !head.starts_with(&MAGIC) || head.get(MAGIC.len())? & CHECKSUM == 0 {
        return None;
    }
    get_frame_content_size(head)
        .ok()
        .flatten()
        .filter(|size| *size > 0)
}

fn bad(why: &str) -> Failed {
    Failed::File(format!("The packed program can't be read: {why}"))
}

fn disk(error: std::io::Error) -> Failed {
    Failed::Update(error.to_string())
}

/// The next piece of `file`, in place of the last; empty at its end.
fn next_piece(file: &File, piece: &mut Vec<u8>) -> Result<(), Failed> {
    piece.clear();
    file.take(DCtx::in_size() as u64)
        .read_to_end(piece)
        .map(drop)
        .map_err(disk)
}

/// Unpacks the program in `packed` to `to`. On a failure nothing is left
/// there.
pub fn unpack(packed: &Path, to: &Path) -> Result<(), Failed> {
    let file = File::open(packed).map_err(disk)?;
    let mut piece = Vec::with_capacity(DCtx::in_size());
    next_piece(&file, &mut piece)?;
    let size = promised(&piece).ok_or_else(|| bad("it isn't one zstd frame"))?;
    if size > LARGEST_PROGRAM {
        return Err(bad("it's too large"));
    }
    let _ = std::fs::remove_file(to);
    let mut out = File::create(to).map_err(disk)?;
    let result =
        write_out(&file, piece, size, &mut out).and_then(|()| out.sync_all().map_err(disk));
    if result.is_err() {
        drop(out);
        let _ = std::fs::remove_file(to);
    }
    result
}

/// Writes the `size` bytes of the frame that starts with `piece`, and goes
/// on in `file`, to `out`.
fn write_out(file: &File, mut piece: Vec<u8>, size: u64, out: &mut File) -> Result<(), Failed> {
    let mut zstd = DCtx::try_create().ok_or_else(|| bad("no memory for it"))?;
    zstd.set_parameter(DParameter::WindowLogMax(WINDOW_LOG))
        .map_err(|code| bad(get_error_name(code)))?;
    let mut unpacked: Vec<u8> = Vec::with_capacity(DCtx::out_size());
    let mut read = 0;
    let mut written = 0u64;
    loop {
        let mut input = InBuffer {
            src: &piece,
            pos: read,
        };
        unpacked.clear();
        let mut output = OutBuffer::around(&mut unpacked);
        let left = zstd
            .decompress_stream(&mut output, &mut input)
            .map_err(|code| bad(get_error_name(code)))?;
        let full = output.pos() == output.capacity();
        read = input.pos();
        written += unpacked.len() as u64;
        if written > size {
            return Err(bad("it holds more than it says"));
        }
        out.write_all(&unpacked).map_err(disk)?;
        if left == 0 {
            break;
        }
        // With its buffer full, zstd may hold more to write already.
        if read == piece.len() && !full {
            next_piece(file, &mut piece)?;
            if piece.is_empty() {
                return Err(bad("it's cut short"));
            }
            read = 0;
        }
    }
    if written != size {
        return Err(bad("it holds less than it says"));
    }
    if read == piece.len() {
        next_piece(file, &mut piece)?;
        read = 0;
    }
    if read < piece.len() {
        return Err(bad("something follows it"));
    }
    Ok(())
}

/// `program` packed as a release's is, with a window of `window_log`.
#[cfg(test)]
pub fn pack(program: &[u8], window_log: u32, checksum: bool) -> Vec<u8> {
    use zstd_safe::{CCtx, CParameter};
    let mut zstd = CCtx::create();
    for parameter in [
        CParameter::CompressionLevel(1),
        CParameter::WindowLog(window_log),
        CParameter::ChecksumFlag(checksum),
    ] {
        zstd.set_parameter(parameter).unwrap();
    }
    let mut packed = Vec::with_capacity(zstd_safe::compress_bound(program.len()));
    zstd.compress2(&mut packed, program).unwrap();
    packed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `packed` unpacks to, or why it doesn't; a refused one leaves
    /// nothing.
    fn unpacked(packed: &[u8]) -> Result<Vec<u8>, String> {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("a.zst"), folder.path().join("a.exe"));
        std::fs::write(&from, packed).unwrap();
        std::fs::write(&to, b"left by an earlier try").unwrap();
        match unpack(&from, &to) {
            Ok(()) => Ok(std::fs::read(&to).unwrap()),
            Err(failed) => {
                assert!(matches!(failed, Failed::File(_)), "the ZIP may still do");
                Err(failed.words())
            }
        }
    }

    /// Bytes that don't compress to nothing, so several pieces are read.
    fn program(length: usize) -> Vec<u8> {
        let mut state = 7u32;
        (0..length)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 24) as u8 & 0x3f
            })
            .collect()
    }

    #[test]
    fn a_packed_program_comes_out_as_it_was() {
        for length in [1, DCtx::out_size(), 3 * DCtx::out_size() + 11] {
            let program = program(length);
            assert!(unpacked(&pack(&program, WINDOW_LOG, true)).unwrap() == program);
        }
        // Larger than the window, and packed to almost nothing.
        let zeros = vec![0; (9 << 20) + 5];
        assert!(unpacked(&pack(&zeros, WINDOW_LOG, true)).unwrap() == zeros);
    }

    #[test]
    fn one_that_asks_for_a_larger_window_is_refused() {
        let zeros = vec![0; 17 << 20];
        let error = unpacked(&pack(&zeros, WINDOW_LOG + 1, true)).unwrap_err();
        assert!(error.contains("memory"), "{error}");
    }

    #[test]
    fn a_broken_or_odd_file_is_refused_and_leaves_nothing() {
        let good = pack(&program(500_000), WINDOW_LOG, true);
        let mut changed = good.clone();
        let middle = changed.len() / 2;
        changed[middle] ^= 0x10;
        // Its checksum, the last four bytes.
        let mut other_sum = good.clone();
        *other_sum.last_mut().unwrap() ^= 1;
        let odd = [
            ("empty", Vec::new()),
            ("not zstd", b"MZ a program as it is".to_vec()),
            ("a frame to skip", b"\x50\x2a\x4d\x18\x01\0\0\0x".to_vec()),
            ("an empty program", pack(b"", WINDOW_LOG, true)),
            ("no checksum", pack(&program(500), WINDOW_LOG, false)),
            ("cut short", good[..good.len() - 1].to_vec()),
            ("cut in half", good[..good.len() / 2].to_vec()),
            ("changed", changed),
            ("another checksum", other_sum),
            ("a byte more", [&good[..], b"x"].concat()),
            ("twice", [&good[..], &good[..]].concat()),
        ];
        for (what, packed) in odd {
            assert!(unpacked(&packed).is_err(), "{what}");
        }
        assert!(unpacked(&good).is_ok());
    }

    #[test]
    fn one_that_says_it_is_huge_is_refused_before_it_is_unpacked() {
        // A frame's head: a checksum, a size of eight bytes, an 8 MiB window.
        let mut head = MAGIC.to_vec();
        head.push(0b1100_0000 | CHECKSUM);
        head.push(13 << 3);
        head.extend((LARGEST_PROGRAM + 1).to_le_bytes());
        head.extend([0; 16]);
        assert_eq!(promised(&head), Some(LARGEST_PROGRAM + 1));
        assert!(unpacked(&head).unwrap_err().contains("too large"));
    }
}
