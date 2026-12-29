//! Unpacks the smaller file a release carries beside its portable ZIP: the
//! program alone, `BACKCORD-0.5.0-windows-x64.update`, which
//! `scripts/update_file.py` makes (`pack_program`).
//!
//! It's compressed with zstd, after the numbers in it that hide what repeats
//! are rewritten: the addresses in its code, counted from each instruction,
//! are counted from the program's start, and the rows of its unwind table
//! from the row before. [`Restore`] puts them back as the program is written.
//!
//! It runs only on a file whose SHA-256 is among the release's signed sums.
//! Even so it takes one frame alone, that says how large the program is and
//! ends with a checksum, looks no further back than [`WINDOW_LOG`] allows,
//! and holds no more than that window and three small buffers in memory. What
//! comes out must have the SHA-256 the frame starts with.

use std::{
    fs::File,
    io::{Read, Write},
    ops::Range,
    path::Path,
};

use sha2::{Digest, Sha256};
use zstd_safe::{DCtx, DParameter, InBuffer, OutBuffer, get_error_name, get_frame_content_size};

use super::install::{Failed, LARGEST_PROGRAM};

/// How far back the file may refer, as a power of two: 8 MiB, zstd level
/// 19's own. One that asks for more is refused rather than given the memory.
const WINDOW_LOG: u32 = 23;

/// How a zstd frame starts.
const MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];
/// The bit of the byte after it that says a checksum ends the frame.
const CHECKSUM: u8 = 0b100;

/// How what's in the frame starts, before the program: this; the code's start
/// and length in the program and its address in memory; the program's size in
/// memory; the unwind table's start and length in the program; the program's
/// SHA-256. The numbers are of four bytes, lowest first.
const HEAD_MAGIC: [u8; 8] = *b"BACKUPD1";
const HEAD: usize = HEAD_MAGIC.len() + 6 * 4 + 32;
/// The longest instruction [`operand`] knows, with its address.
const LONGEST: usize = 7;
/// A row of the unwind table: a function's start, its end, its unwind data.
const ROW: usize = 12;

/// How large what's in the frame `head` starts is, or nothing when it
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

/// Unpacks the program in `file`, read from its start, to `to`. On a failure
/// nothing is left there.
pub fn unpack(file: &File, to: &Path) -> Result<(), Failed> {
    let mut piece = Vec::with_capacity(DCtx::in_size());
    next_piece(file, &mut piece)?;
    let size = promised(&piece).ok_or_else(|| bad("it isn't one zstd frame"))?;
    if size <= HEAD as u64 {
        return Err(bad("it holds no program"));
    }
    if size > LARGEST_PROGRAM + HEAD as u64 {
        return Err(bad("it's too large"));
    }
    let _ = std::fs::remove_file(to);
    let mut out = File::create(to).map_err(disk)?;
    let result = write_out(file, piece, size, &mut out).and_then(|()| out.sync_all().map_err(disk));
    if result.is_err() {
        drop(out);
        let _ = std::fs::remove_file(to);
    }
    result
}

/// The little-endian number at `at`.
fn number(bytes: &[u8], at: usize) -> Option<u32> {
    let four = bytes.get(at..)?.first_chunk()?;
    Some(u32::from_le_bytes(*four))
}

/// Where the rewritten numbers are, and what the program must come out as.
struct Head {
    code: Range<u64>,
    /// Where the code starts in memory, and how large the program is there.
    address: i64,
    image: i64,
    table: Range<u64>,
    sum: [u8; 32],
}

impl Head {
    /// The head of a program of `size` bytes, or nothing when it isn't one
    /// or its places aren't in the program.
    fn read(head: &[u8], size: u64) -> Option<Self> {
        let numbers = head.strip_prefix(&HEAD_MAGIC)?;
        let place = |at| -> Option<Range<u64>> {
            let start = u64::from(number(numbers, at)?);
            let end = start + u64::from(number(numbers, at + 4)?);
            (end <= size).then_some(start..end)
        };
        let (code, table) = (place(0)?, place(16)?);
        let address = i64::from(number(numbers, 8)?);
        let image = i64::from(number(numbers, 12)?);
        // So every address in the code fits the four bytes it has.
        let after = address + i64::try_from(code.end - code.start).ok()?;
        if image > i64::from(i32::MAX) || (!code.is_empty() && after > image) {
            return None;
        }
        Some(Self {
            code,
            address,
            image,
            table,
            sum: *numbers.get(24..)?.first_chunk()?,
        })
    }
}

/// Where the address is in the instruction `bytes` start with, when it's one
/// whose address is rewritten: `call` and `jmp`, and `mov` and `lea` of a
/// 64-bit register from a place in the program.
fn operand(bytes: &[u8]) -> Option<usize> {
    match bytes {
        [0xe8 | 0xe9, ..] => Some(1),
        [0x48 | 0x4c, 0x8b | 0x8d, place, ..] if place & 0xc7 == 0x05 => Some(3),
        _ => None,
    }
}

/// Puts back the addresses in `code`, whose first byte is at `address` in a
/// program of `image` bytes, and returns how much of it is done. All is when
/// the code ends there (`last`); else what may be the start of an instruction
/// waits for the rest.
fn restore_code(code: &mut [u8], address: i64, image: i64, last: bool) -> usize {
    let mut at = 0;
    while at < code.len() {
        if !last && code.len() - at < LONGEST {
            break;
        }
        let place = at + operand(&code[at..]).unwrap_or(0);
        let four = code[place..].first_chunk_mut::<4>();
        let (true, Some(four)) = (place > at, four) else {
            at += 1;
            continue;
        };
        at = place + four.len();
        // Where the address is counted from: the end of the instruction. The
        // numbers from -here to image had changed places among themselves, and
        // the others stayed.
        let here = address + at as i64;
        let written = i32::from_be_bytes(*four);
        let was = match i64::from(written) {
            value if (0..image).contains(&value) => value - here,
            value if (-here..0).contains(&value) => value + image,
            value => value,
        };
        // It fits: `here` is at most `image`, which does.
        *four = i32::try_from(was).unwrap_or(written).to_le_bytes();
    }
    at
}

/// Puts back the rows of the unwind table in `table`, and returns how much of
/// it is done, as [`restore_code`] does. `before` is the end and the unwind
/// data of the row before.
fn restore_table(table: &mut [u8], before: &mut [u32; 2], last: bool) -> usize {
    let mut done = 0;
    for row in table.chunks_exact_mut(ROW) {
        let (numbers, _) = row.as_chunks_mut::<4>();
        if let [start, end, data] = numbers {
            let first = u32::from_le_bytes(*start).wrapping_add(before[0]);
            before[0] = u32::from_le_bytes(*end).wrapping_add(first);
            before[1] = u32::from_le_bytes(*data).wrapping_add(before[1]);
            *start = first.to_le_bytes();
            *end = before[0].to_le_bytes();
            *data = before[1].to_le_bytes();
        }
        done += ROW;
    }
    if last { table.len() } else { done }
}

/// Puts the program back as it was while it's unpacked, a piece at a time,
/// and sees that it is.
struct Restore {
    /// How large the program is.
    size: u64,
    head: Option<Head>,
    /// What came and isn't done: less than an instruction or a row, or less
    /// than the head.
    held: Vec<u8>,
    /// Where `held` is in the program.
    at: u64,
    before: [u32; 2],
    sha: Sha256,
}

impl Restore {
    fn new(size: u64) -> Self {
        Self {
            size,
            head: None,
            held: Vec::with_capacity(DCtx::out_size() + HEAD),
            at: 0,
            before: [0; 2],
            sha: Sha256::new(),
        }
    }

    /// Takes the next `piece` of what's unpacked, and writes to `out` what's
    /// done of the program.
    fn take(&mut self, piece: &[u8], out: &mut impl Write) -> Result<(), Failed> {
        self.held.extend_from_slice(piece);
        if self.head.is_none() {
            if self.held.len() < HEAD {
                return Ok(());
            }
            let head = Head::read(&self.held[..HEAD], self.size);
            self.head = Some(head.ok_or_else(|| bad("its head makes no sense"))?);
            self.held.drain(..HEAD);
        }
        let done = self.restore();
        self.sha.update(&self.held[..done]);
        out.write_all(&self.held[..done]).map_err(disk)?;
        self.held.drain(..done);
        self.at += done as u64;
        Ok(())
    }

    /// Puts back what it can of `held`, and returns how much that is.
    fn restore(&mut self) -> usize {
        let Some(head) = &self.head else { return 0 };
        let mut done = 0;
        while done < self.held.len() {
            let at = self.at + done as u64;
            let (in_code, in_table) = (head.code.contains(&at), head.table.contains(&at));
            let end = if in_code {
                head.code.end
            } else if in_table {
                head.table.end
            } else {
                let starts = [head.code.start, head.table.start];
                let next = starts.into_iter().filter(|start| *start > at).min();
                next.unwrap_or(u64::MAX)
            };
            let rest = &mut self.held[done..];
            let length = usize::try_from(end - at).unwrap_or(usize::MAX);
            let last = length <= rest.len();
            let length = length.min(rest.len());
            let part = &mut rest[..length];
            let ready = if in_code {
                let address = head.address + (at - head.code.start) as i64;
                restore_code(part, address, head.image, last)
            } else if in_table {
                restore_table(part, &mut self.before, last)
            } else {
                length
            };
            done += ready;
            if ready < length {
                break;
            }
        }
        done
    }

    /// Whether all of the program came, and is the one that was packed.
    fn finish(self) -> Result<(), Failed> {
        let sum: [u8; 32] = self.sha.finalize().into();
        match self.head {
            Some(head) if head.sum == sum => Ok(()),
            _ => Err(bad("it isn't the program that was packed")),
        }
    }
}

/// Writes the program in the frame of `size` bytes that starts with `piece`,
/// and goes on in `file`, to `out`.
fn write_out(file: &File, mut piece: Vec<u8>, size: u64, out: &mut File) -> Result<(), Failed> {
    let mut zstd = DCtx::try_create().ok_or_else(|| bad("no memory for it"))?;
    zstd.set_parameter(DParameter::WindowLogMax(WINDOW_LOG))
        .map_err(|code| bad(get_error_name(code)))?;
    let mut unpacked: Vec<u8> = Vec::with_capacity(DCtx::out_size());
    let mut restore = Restore::new(size - HEAD as u64);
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
        restore.take(&unpacked, out)?;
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
    restore.finish()
}

/// The start of what's compressed for `program`: `places` are the six numbers
/// of the head.
#[cfg(test)]
fn head_of(program: &[u8], places: [u32; 6]) -> Vec<u8> {
    let mut head = HEAD_MAGIC.to_vec();
    head.extend(places.into_iter().flat_map(u32::to_le_bytes));
    head.extend(Sha256::digest(program));
    head
}

/// `program` packed as a release's is, with a window of `window_log`. It has
/// no code or table to rewrite.
#[cfg(test)]
pub fn pack(program: &[u8], window_log: u32, checksum: bool) -> Vec<u8> {
    let prepared = [&head_of(program, [0; 6])[..], program].concat();
    compress(&prepared, window_log, checksum)
}

#[cfg(test)]
fn compress(program: &[u8], window_log: u32, checksum: bool) -> Vec<u8> {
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
        match unpack(&File::open(&from).unwrap(), &to) {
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
            ("nothing", compress(b"", WINDOW_LOG, true)),
            (
                "a program as it is",
                compress(&program(500), WINDOW_LOG, true),
            ),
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
        let size = LARGEST_PROGRAM + HEAD as u64 + 1;
        head.extend(size.to_le_bytes());
        head.extend([0; 16]);
        assert_eq!(promised(&head), Some(size));
        assert!(unpacked(&head).unwrap_err().contains("too large"));
    }

    /// The program and the places testing/test_update_file.py makes too, and
    /// the SHA-256 of what the script makes of it.
    const PLACES: [u32; 6] = [100, 3007, 4096, 1 << 20, 3200, 1205];
    const PREPARED: &str = "9722092c97dada5d6b2bfcbe4de65cdfbe7aa854e9ac6fa2aac017bce38fb60e";

    fn sample() -> Vec<u8> {
        let mut state = 7u32;
        (0..5000)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                b"\xe8\xe9\x48\x4c\x8b\x8d\x05\x3d\x00\x00\xff\xff\x00\xff\x01\x7f"
                    [(state >> 28) as usize]
            })
            .collect()
    }

    /// What the script makes of `program` before it's compressed.
    fn prepare(program: &[u8], places: [u32; 6]) -> Vec<u8> {
        let mut out = program.to_vec();
        let [start, length, address, image, table, table_length] = places;
        let code = &mut out[start as usize..][..length as usize];
        let mut at = 0;
        while at < code.len() {
            let place = operand(&code[at..]).map(|operand| at + operand);
            let Some(place) = place.filter(|place| place + 4 <= code.len()) else {
                at += 1;
                continue;
            };
            at = place + 4;
            let here = i64::from(address) + at as i64;
            let image = i64::from(image);
            let four: [u8; 4] = code[place..at].try_into().unwrap();
            let mut value = i64::from(i32::from_le_bytes(four));
            if (-here..image - here).contains(&value) {
                value += here;
            } else if (image - here..image).contains(&value) {
                value -= image;
            }
            let value = i32::try_from(value).unwrap();
            code[place..at].copy_from_slice(&value.to_be_bytes());
        }
        let (mut end, mut data) = (0u32, 0u32);
        for row in out[table as usize..][..table_length as usize].chunks_exact_mut(ROW) {
            let [a, b, c] = [0, 4, 8].map(|at| number(row, at).unwrap());
            let new = [a.wrapping_sub(end), b.wrapping_sub(a), c.wrapping_sub(data)];
            row.copy_from_slice(&new.map(u32::to_le_bytes).concat());
            (end, data) = (b, c);
        }
        [head_of(program, places), out].concat()
    }

    /// What `prepared` is put back to, taken `piece` bytes at a time.
    fn restored(prepared: &[u8], piece: usize) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let mut restore = Restore::new((prepared.len() - HEAD) as u64);
        for piece in prepared.chunks(piece) {
            restore
                .take(piece, &mut out)
                .map_err(|failed| failed.words())?;
        }
        restore.finish().map_err(|failed| failed.words())?;
        Ok(out)
    }

    #[test]
    fn what_the_script_rewrites_is_put_back_wherever_the_pieces_end() {
        let sample = sample();
        let prepared = prepare(&sample, PLACES);
        let sum = super::super::install::hex(&Sha256::digest(&prepared));
        assert_eq!(sum, PREPARED, "the script and the app agree");
        assert!(prepared[HEAD..] != sample);
        for piece in (1..=40).chain([HEAD, 1000, prepared.len()]) {
            assert!(restored(&prepared, piece).unwrap() == sample, "{piece}");
        }
        // The code and the table up to the program's last byte, and the table first.
        for places in [
            [0, 5000, 4096, 1 << 20, 0, 0],
            [3000, 2000, 4096, 1 << 20, 0, 3000],
        ] {
            assert!(restored(&prepare(&sample, places), 11).unwrap() == sample);
        }
        assert!(unpacked(&compress(&prepared, WINDOW_LOG, true)).unwrap() == sample);
    }

    #[test]
    fn every_address_comes_back() {
        let (here, image) = (4096 + 5, 1 << 20);
        for value in [
            0,
            1,
            -1,
            -here - 1,
            -here,
            -here + 1,
            image - here - 1,
            image - here,
            image - 1,
            image,
            i32::MIN,
            i32::MAX,
        ] {
            let program = [&[0xe8][..], &value.to_le_bytes()].concat();
            let prepared = prepare(&program, [0, 5, 4096, 1 << 20, 0, 0]);
            assert_eq!(restored(&prepared, 3).unwrap(), program, "{value}");
        }
    }

    #[test]
    fn a_head_that_makes_no_sense_or_another_program_is_refused() {
        let sample = sample();
        let refused =
            |prepared: &[u8]| unpacked(&compress(prepared, WINDOW_LOG, true)).unwrap_err();
        for places in [
            [0, 5001, 4096, 1 << 20, 0, 0],
            [u32::MAX, u32::MAX, 0, 1 << 20, 0, 0],
            [0, 0, 0, 0, 4999, 2],
            // An address past the program, and a program past what four bytes say.
            [0, 5000, 4096, 5000, 0, 0],
            [0, 5000, 4096, u32::MAX, 0, 0],
        ] {
            let error = refused(&[head_of(&sample, places), sample.clone()].concat());
            assert!(error.contains("no sense"), "{places:?}: {error}");
        }
        let mut other = prepare(&sample, PLACES);
        other[0] ^= 1;
        assert!(refused(&other).contains("no sense"));
        // One byte of the sum, of the places and of the program.
        for at in [HEAD - 1, HEAD_MAGIC.len(), HEAD + 50, HEAD + 4999] {
            let mut other = prepare(&sample, PLACES);
            other[at] ^= 1;
            assert!(refused(&other).contains("isn't the program"), "{at}");
        }
    }

    /// Says how long a release's own file takes to unpack.
    #[test]
    #[ignore = "reads the update file named in BACKCORD_UPDATE_FILE"]
    fn time_a_real_update_file() {
        let path = std::env::var_os("BACKCORD_UPDATE_FILE").expect("BACKCORD_UPDATE_FILE");
        let folder = tempfile::tempdir().unwrap();
        let started = std::time::Instant::now();
        let to = folder.path().join("a.exe");
        unpack(&File::open(path).unwrap(), &to)
            .unwrap_or_else(|failed| panic!("{}", failed.words()));
        let size = std::fs::metadata(&to).unwrap().len();
        eprintln!("{size} bytes in {:?}", started.elapsed());
    }
}
