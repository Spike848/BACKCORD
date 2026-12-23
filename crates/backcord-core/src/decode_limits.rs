//! What a picture may claim before it's decoded, the same for every format:
//! a file of a few hundred bytes can claim any size, and decoding takes that
//! much memory. Video files and streams keep to the same side
//! (`native/video.c`, `native/decode.c`).

use resvg::usvg;

/// The widest or tallest picture anyone sent that's decoded.
pub const SIDE: u32 = 8192;
/// The most memory decoding one takes.
pub const BYTES: u64 = 256 * 1024 * 1024;
/// As [`SIDE`] and [`BYTES`] for a picture of the person's own, chosen from
/// this computer: a camera's or a panorama can be larger.
pub const OWN_SIDE: u32 = 16_384;
pub const OWN_BYTES: u64 = 512 * 1024 * 1024;

fn limits(side: u32, bytes: u64) -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some(bytes);
    limits
}

/// For a picture anyone sent.
pub fn sent() -> image::Limits {
    limits(SIDE, BYTES)
}

/// For a picture of the person's own.
pub fn own() -> image::Limits {
    limits(OWN_SIDE, OWN_BYTES)
}

/// How an SVG is read, whoever made it: a picture it links to isn't loaded,
/// from the disk or anywhere.
pub fn svg() -> usvg::Options<'static> {
    usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    }
}
