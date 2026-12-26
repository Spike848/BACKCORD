//! What a large kept file holds, compressed with zstd as it's written,
//! before [`super::sealed`] encrypts it: the account's names repeat the same
//! ids, so it takes a fraction of the disk and of what's written each time
//! it's saved. Reading tells a compressed file from a plain one by how it
//! starts, so every kept file reads the same way.

use std::io::{Error, ErrorKind, Read, Result, Write};

use zstd_safe::{
    CCtx, CParameter, DCtx, ErrorCode, InBuffer, OutBuffer, get_error_name,
    zstd_sys::ZSTD_EndDirective,
};

/// How a zstd frame starts, which JSON never does.
const MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];
/// zstd's fastest usual level: more would save little of the ids.
const LEVEL: i32 = 1;
/// How much is gathered before it's compressed, and compressed at once.
const GATHERED: usize = 128 * 1024;

/// Compresses what's written to it into `out`; [`Packing::finish`] writes
/// the end.
pub struct Packing<W> {
    out: W,
    zstd: CCtx<'static>,
    gathered: Vec<u8>,
    packed: Vec<u8>,
}

impl<W: Write> Packing<W> {
    pub fn new(out: W) -> Result<Self> {
        let mut zstd = CCtx::create();
        zstd.set_parameter(CParameter::CompressionLevel(LEVEL))
            .map_err(failed)?;
        Ok(Self {
            out,
            zstd,
            gathered: Vec::with_capacity(GATHERED),
            packed: Vec::with_capacity(GATHERED),
        })
    }

    fn pack(&mut self, last: bool) -> Result<()> {
        let mut input = InBuffer::around(&self.gathered);
        loop {
            let directive = if last {
                ZSTD_EndDirective::ZSTD_e_end
            } else {
                ZSTD_EndDirective::ZSTD_e_continue
            };
            self.packed.clear();
            let mut output = OutBuffer::around(&mut self.packed);
            let left = self
                .zstd
                .compress_stream2(&mut output, &mut input, directive)
                .map_err(failed)?;
            self.out.write_all(&self.packed)?;
            let done = if last {
                left == 0
            } else {
                input.pos() == self.gathered.len()
            };
            if done {
                break;
            }
        }
        self.gathered.clear();
        Ok(())
    }

    /// Writes the rest, and gives back what it wrote to.
    pub fn finish(mut self) -> Result<W> {
        self.pack(true)?;
        Ok(self.out)
    }
}

impl<W: Write> Write for Packing<W> {
    fn write(&mut self, data: &[u8]) -> Result<usize> {
        let taken = data.len().min(GATHERED - self.gathered.len());
        self.gathered.extend_from_slice(&data[..taken]);
        if self.gathered.len() == GATHERED {
            self.pack(false)?;
        }
        Ok(taken)
    }

    fn flush(&mut self) -> Result<()> {
        self.out.flush()
    }
}

/// All `input` holds, `length` bytes, decompressed if it's compressed.
pub fn read(mut input: impl Read, length: u64) -> Result<Vec<u8>> {
    let mut held = Vec::with_capacity(usize::try_from(length).unwrap_or_default());
    input.read_to_end(&mut held)?;
    if held.starts_with(&MAGIC) {
        unpack(&held)
    } else {
        Ok(held)
    }
}

fn unpack(data: &[u8]) -> Result<Vec<u8>> {
    let mut zstd = DCtx::create();
    let mut out = Vec::with_capacity(data.len().saturating_mul(4).max(GATHERED));
    let mut input = InBuffer::around(data);
    loop {
        if out.len() == out.capacity() {
            out.reserve(out.len());
        }
        let at = out.len();
        let mut output = OutBuffer::around_pos(&mut out, at);
        let left = zstd
            .decompress_stream(&mut output, &mut input)
            .map_err(|code| Error::new(ErrorKind::InvalidData, get_error_name(code)))?;
        let full = output.pos() == output.capacity();
        if left == 0 {
            return Ok(out);
        }
        if input.pos() == data.len() && !full {
            return Err(Error::new(ErrorKind::InvalidData, "cut short"));
        }
    }
}

fn failed(code: ErrorCode) -> Error {
    Error::other(get_error_name(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packed(data: &[u8]) -> Vec<u8> {
        let mut packing = Packing::new(Vec::new()).unwrap();
        packing.write_all(data).unwrap();
        packing.finish().unwrap()
    }

    #[test]
    fn reads_what_it_packed_and_what_was_never_packed() {
        // Empty, short, what's gathered at once exactly, and several times it.
        for length in [0, 10, GATHERED, GATHERED * 5 + 7] {
            let data: Vec<u8> = (0..length).map(|at| (at / 7 % 251) as u8).collect();
            let small = packed(&data);
            assert_eq!(read(small.as_slice(), small.len() as u64).unwrap(), data);
            assert!(read(&small[..small.len() - 1], 0).is_err(), "cut short");
        }
        let many = packed(&vec![b'7'; GATHERED * 5]);
        assert!(many.len() < GATHERED / 10, "{} bytes", many.len());
        assert_eq!(read(&b"{\"a\":1}"[..], 7).unwrap(), b"{\"a\":1}");
    }
}

/// Broken data for what's kept compressed. See broken.rs.
#[cfg(test)]
mod broken_data {
    use super::*;
    use crate::broken::{MIB, throw};

    #[test]
    fn broken_data_packed_files_do_not_read() {
        let mut packing = Packing::new(Vec::new()).unwrap();
        packing.write_all(&b"kept words ".repeat(3000)).unwrap();
        let samples = vec![packing.finish().unwrap(), b"{\"a\":1}".to_vec()];
        throw("packed files", samples, 256 * MIB, |data| {
            let _ = read(data, data.len() as u64);
        });
    }
}
