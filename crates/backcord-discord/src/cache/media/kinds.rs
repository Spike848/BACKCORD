//! What kinds of pictures the cache keeps, for Settings' Storage: each file's
//! first bytes say its kind, as its name doesn't. Read only when Storage
//! counts, off the window's thread; no name or address leaves here.

use std::{io::Read, path::PathBuf};

use super::super::KeptPicture;
use super::{Media, Tier, parse};

/// How much of a file is read: past a colour profile of the usual length.
const HEAD: u64 = 4096;

/// A kind of picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    WebP,
    Lossless,
    MovingWebP,
    Gif,
    MovingPng,
    Other,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::WebP,
        Kind::Lossless,
        Kind::MovingWebP,
        Kind::Gif,
        Kind::MovingPng,
        Kind::Other,
    ];

    /// The kind of a picture that starts with `head`.
    fn of(head: &[u8]) -> Kind {
        if head.starts_with(b"GIF8") {
            return Kind::Gif;
        }
        if let Some(chunks) = head.strip_prefix(b"\x89PNG\r\n\x1a\n") {
            return moving_png(chunks);
        }
        if head.starts_with(b"RIFF") && head.get(8..12) == Some(&b"WEBP"[..]) {
            return webp(&head[12..]);
        }
        Kind::Other
    }
}

/// A PNG's, by its chunks: one that moves says so before its picture.
fn moving_png(mut chunks: &[u8]) -> Kind {
    while let Some((length, rest)) = chunks.split_first_chunk::<4>() {
        match rest.get(..4) {
            Some(b"acTL") => return Kind::MovingPng,
            Some(b"IDAT") | None => break,
            Some(_) => {}
        }
        // Past its name, what it holds and its checksum.
        let end = (u32::from_be_bytes(*length) as usize).saturating_add(8);
        chunks = rest.get(end..).unwrap_or_default();
    }
    Kind::Other
}

/// A WebP's, by its chunks.
fn webp(mut chunks: &[u8]) -> Kind {
    while let Some((name, rest)) = chunks.split_first_chunk::<4>() {
        match name {
            b"VP8L" => return Kind::Lossless,
            b"VP8 " => return Kind::WebP,
            // Its flags, with one for an animation.
            b"VP8X" if rest.get(4).is_some_and(|flags| flags & 2 != 0) => {
                return Kind::MovingWebP;
            }
            _ => {}
        }
        let Some((length, held)) = rest.split_first_chunk::<4>() else {
            break;
        };
        // What it holds, to an even length.
        let length = u32::from_le_bytes(*length) as usize;
        let end = length.saturating_add(length % 2);
        chunks = held.get(end..).unwrap_or_default();
    }
    Kind::WebP
}

/// The bytes on disk and the files of each kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kinds([(u64, u64); Kind::ALL.len()]);

impl Kinds {
    /// The bytes and the files of `kind`.
    pub fn of(&self, kind: Kind) -> (u64, u64) {
        self.0[kind as usize]
    }

    /// Counts a file of `bytes` on disk, read from `picture`; one that
    /// doesn't read is of no kind known.
    fn add(&mut self, bytes: u64, picture: std::io::Result<impl Read>) {
        let mut head = Vec::new();
        let read = picture.and_then(|picture| picture.take(HEAD).read_to_end(&mut head));
        let kind = if read.is_ok() {
            Kind::of(&head)
        } else {
            Kind::Other
        };
        let (taken, files) = &mut self.0[kind as usize];
        *taken += bytes;
        *files += 1;
    }
}

impl Media {
    /// What kinds the pictures kept are of, the login's previews too. It
    /// reads every file's start, so never on the window's thread.
    pub(crate) fn kinds(&self) -> Kinds {
        let mut kinds = Kinds::default();
        for sealed in [false, true] {
            for tier in Tier::ALL {
                let Some(folder) = self.folder(tier, sealed) else {
                    continue;
                };
                for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                    // Not a write that didn't finish.
                    if entry.file_name().to_str().and_then(parse).is_none() {
                        continue;
                    }
                    let Ok(found) = entry.metadata() else {
                        continue;
                    };
                    kinds.add(found.len(), kept(entry.path(), sealed).open());
                }
            }
        }
        kinds
    }
}

fn kept(file: PathBuf, sealed: bool) -> KeptPicture {
    if sealed {
        KeptPicture::Sealed(file)
    } else {
        KeptPicture::Plain(file)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::super::super::sealed;
    use super::*;

    /// A WebP of `chunks`, each a name and what it holds.
    fn webp_of(chunks: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let mut file = b"RIFF\0\0\0\0WEBP".to_vec();
        for (name, held) in chunks {
            file.extend(*name);
            file.extend((held.len() as u32).to_le_bytes());
            file.extend(*held);
            file.extend(vec![0; held.len() % 2]);
        }
        file
    }

    fn png_of(names: &[&[u8; 4]]) -> Vec<u8> {
        let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
        for name in names {
            file.extend([0, 0, 0, 2]);
            file.extend(*name);
            file.extend([0; 6]);
        }
        file
    }

    #[test]
    fn a_pictures_first_bytes_say_its_kind() {
        let still: &[u8] = &[0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let moving: &[u8] = &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        for (file, kind) in [
            (webp_of(&[(b"VP8 ", b"x")]), Kind::WebP),
            (webp_of(&[(b"VP8L", b"x")]), Kind::Lossless),
            (
                webp_of(&[(b"VP8X", still), (b"ICCP", b"odd"), (b"VP8L", b"x")]),
                Kind::Lossless,
            ),
            (webp_of(&[(b"VP8X", still), (b"VP8 ", b"x")]), Kind::WebP),
            (webp_of(&[(b"VP8X", moving)]), Kind::MovingWebP),
            (b"GIF89a".to_vec(), Kind::Gif),
            (png_of(&[b"IHDR", b"acTL", b"IDAT"]), Kind::MovingPng),
            (png_of(&[b"IHDR", b"IDAT"]), Kind::Other),
            (b"\xff\xd8\xff".to_vec(), Kind::Other),
            (Vec::new(), Kind::Other),
        ] {
            assert_eq!(Kind::of(&file), kind, "{file:?}");
        }
        for (place, kind) in Kind::ALL.into_iter().enumerate() {
            assert_eq!(kind as usize, place);
        }
    }

    #[test]
    fn plain_and_sealed_files_are_counted_by_kind() {
        let folder = tempfile::tempdir().unwrap();
        let media = Media::open(
            folder.path().join("discord-media"),
            [folder.path().join("a"), folder.path().join("b")],
        );
        let small = folder.path().join("discord-media").join("small");
        std::fs::create_dir_all(&small).unwrap();
        for (name, data) in [
            ("00000000000000aa-64", b"GIF89a".to_vec()),
            ("00000000000000ab-64", b"GIF87a..".to_vec()),
            ("00000000000000ac-64", webp_of(&[(b"VP8 ", b"x")])),
            ("half.partial", b"GIF89a".to_vec()),
        ] {
            std::fs::write(small.join(name), data).unwrap();
        }
        let mut kinds = media.kinds();
        assert_eq!(kinds.of(Kind::Gif), (14, 2));
        assert_eq!(kinds.of(Kind::WebP).1, 1);
        assert_eq!(kinds.of(Kind::Other), (0, 0));

        // An encrypted preview is told by what's in it.
        let key = [7; 32];
        let file = folder.path().join("sealed");
        let out = std::fs::File::create(&file).unwrap();
        let mut sealing = sealed::seal(out, &key, &"a".repeat(64)).unwrap();
        sealing
            .write_all(&webp_of(&[(b"VP8L", &[1; 9000])]))
            .unwrap();
        sealing.finish().unwrap();
        kinds.add(9000, sealed::open(&file, &key).map(|(_, opening)| opening));
        assert_eq!(kinds.of(Kind::Lossless), (9000, 1));
        let wrong = sealed::open(&file, &[8; 32]).map(|(_, opening)| opening);
        kinds.add(5, wrong);
        assert_eq!(kinds.of(Kind::Other), (5, 1), "unread, still counted");
    }
}
