//! Broken data for this crate's readers that can be reached from outside
//! their modules: pictures, animations, sounds, videos, themes and small
//! files. The others' tests are beside them, named `broken_data_...` too.
//! See backcord-discord's broken.rs, which makes the data.

#[cfg(feature = "discord")]
use serde_json::json;

use crate::{
    broken::{MIB, throw, throw_json},
    chat,
    decode_limits::BYTES,
};

/// What a picture may take: what a decoder may, and what's made from it.
const PICTURE: usize = 2 * BYTES as usize + 64 * MIB;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testing/fixtures")
            .join(name),
    )
    .expect("the fixture")
}

/// A small picture with some detail, in `format`.
fn still(format: image::ImageFormat) -> Vec<u8> {
    let picture = image::RgbImage::from_fn(24, 16, |x, y| {
        image::Rgb([(x * 10) as u8, (y * 15) as u8, (x * y) as u8])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, format).expect("it encodes");
    out.into_inner()
}

fn stills() -> Vec<Vec<u8>> {
    use image::ImageFormat::{Jpeg, Png, WebP};
    [Jpeg, Png, WebP].map(still).to_vec()
}

/// A GIF of three small frames.
fn gif() -> Vec<u8> {
    let mut data = Vec::new();
    let mut encoder = image::codecs::gif::GifEncoder::new(&mut data);
    for shade in [0, 100, 200] {
        let frame = image::RgbaImage::from_pixel(20, 10, image::Rgba([shade, 9, 9, 255]));
        encoder
            .encode_frame(image::Frame::new(frame))
            .expect("it encodes");
    }
    drop(encoder);
    data
}

/// A PNG chunk: its length, kind, data and checksum.
fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let named = [&kind[..], data].concat();
    let mut crc = flate2::Crc::new();
    crc.update(&named);
    [
        &(data.len() as u32).to_be_bytes()[..],
        &named,
        &crc.sum().to_be_bytes(),
    ]
    .concat()
}

#[test]
fn broken_data_pictures_decode_or_not() {
    let mut samples = stills();
    samples.push(gif());
    samples.push(fixture("gifs/wave.webp"));
    throw("pictures", samples, PICTURE, |data| {
        chat::decode_picture(data, 64, 64);
    });
}

#[test]
fn broken_data_formats_browsers_leave_out_decode_or_not() {
    use image::ImageFormat::{Bmp, Ico, Tiff};
    let mut samples = [Bmp, Ico, Tiff].map(still).to_vec();
    samples.push(
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30">
        <defs><linearGradient id="a"><stop offset="0" stop-color="#f00"/></linearGradient></defs>
        <rect width="9" height="9" fill="url(#a)"/><path d="M0 0L9 9z"/><use href="#a"/></svg>"##
            .to_vec(),
    );
    throw("odd pictures", samples, PICTURE, |data| {
        for name in ["a.bmp", "a.ico", "a.tiff", "a.svg"] {
            crate::image_extras::odd_image(name, data);
        }
    });
}

#[test]
fn broken_data_what_pictures_say_of_themselves_is_found_or_not() {
    let mut samples = stills();
    // EXIF with a camera's name and a place, in a JPEG and in a PNG.
    let mut exif = b"MM\0*\0\0\0\x08\0\x02\x01\x0f\0\x02\0\0\0\x04abc\0".to_vec();
    exif.extend(
        b"\x88\x25\0\x04\0\0\0\x01\0\0\0\x26\0\0\0\0\0\x01\0\x02\0\x05\0\0\0\x03\0\0\0\x38\0\0\0\0",
    );
    exif.extend([0, 0, 0, 1].repeat(6));
    let segment = [&b"Exif\0\0"[..], &exif].concat();
    let length = (segment.len() as u16 + 2).to_be_bytes();
    samples.push(
        [
            &samples[0][..2],
            &[0xff, 0xe1],
            &length,
            &segment,
            &samples[0][2..],
        ]
        .concat(),
    );
    let start = 8 + 25;
    let chunks = [chunk(b"eXIf", &exif), chunk(b"tEXt", b"Comment\0words")].concat();
    samples.push([&samples[1][..start], &chunks, &samples[1][start..]].concat());
    throw("metadata", samples, 8 * MIB, |data| {
        crate::metadata_scan::scan(data);
        #[cfg(feature = "discord")]
        crate::security::without_metadata(data);
    });
}

/// A colour profile of a wide gamut, as phones' pictures carry.
#[test]
fn broken_data_colour_profiles_are_read_or_left() {
    let mut profile = vec![0; 128];
    profile[16..24].copy_from_slice(b"RGB XYZ ");
    let tags: [(&[u8; 4], Vec<u8>); 6] = [
        (
            b"rXYZ",
            [
                &b"XYZ \0\0\0\0"[..],
                &[0, 0, 0x83, 0xdf, 0, 0, 0x3d, 0xbf, 0, 0, 0, 0],
            ]
            .concat(),
        ),
        (
            b"gXYZ",
            [
                &b"XYZ \0\0\0\0"[..],
                &[0, 0, 0x4a, 0xbf, 0, 0, 0xb1, 0x37, 0, 0, 0x0a, 0xb9],
            ]
            .concat(),
        ),
        (
            b"bXYZ",
            [
                &b"XYZ \0\0\0\0"[..],
                &[0, 0, 0x28, 0x38, 0, 0, 0x11, 0x0b, 0, 0, 0xc8, 0xb9],
            ]
            .concat(),
        ),
        (b"rTRC", b"para\0\0\0\0\0\0\0\0\0\x02\x33\x33".to_vec()),
        (b"gTRC", b"curv\0\0\0\0\0\0\0\x01\x02\x33".to_vec()),
        (
            b"bTRC",
            b"curv\0\0\0\0\0\0\0\x03\0\0\x7f\xff\xff\xff".to_vec(),
        ),
    ];
    profile.extend((tags.len() as u32).to_be_bytes());
    let mut at = profile.len() + 12 * tags.len();
    for (name, data) in &tags {
        profile.extend(*name);
        profile.extend((at as u32).to_be_bytes());
        profile.extend((data.len() as u32).to_be_bytes());
        at += data.len();
    }
    profile.extend(tags.iter().flat_map(|(_, data)| data));
    throw("colour profiles", vec![profile], 4 * MIB, |data| {
        crate::icc::ToSrgb::read(data);
    });
}

#[test]
fn broken_data_files_shown_as_text_are() {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for name in ["a.txt", "folder/b.txt"] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .expect("a file");
        std::io::Write::write_all(&mut zip, &[b'a'; 300]).expect("its words");
    }
    let zip = zip.finish().expect("a zip").into_inner();
    let samples = vec![zip, "words, è, 💥\n".repeat(20).into_bytes()];
    throw("previewed files", samples, 16 * MIB, |data| {
        chat::zip_listing(data);
        chat::file_preview_text(data);
    });
}

#[test]
fn broken_data_small_files_of_every_kind_are_read_or_left() {
    use std::io::Write;
    let mut tar = tar_of("pack/a.png", &still(image::ImageFormat::Png));
    tar.extend([0; 1024]);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&tar).expect("packed");
    let samples = vec![
        gz.finish().expect("packed"),
        include_bytes!("facefinder.bin")[..4000].to_vec(),
        // LZ-UTF8, with a piece said again.
        b"hello hello \xc5\x06 and \xe5\x01\x02 more".to_vec(),
        r#"{"syncedLyrics": "[00:01.00] one\n[99:59.999][01:02] two é\n[00:03]"}"#.into(),
    ];
    throw("small files", samples, 300 * MIB, |data| {
        #[cfg(feature = "discord")]
        crate::emojiplus_packs::archive_files(data, ".png");
        crate::hide_eyes::Cascade::parse(data);
        #[cfg(feature = "discord")]
        crate::invisible_chat::lzutf8_decompress(data);
        let _ = crate::lyrics_status::synced(data);
    });
}

/// A tar of one file.
fn tar_of(name: &str, data: &[u8]) -> Vec<u8> {
    let mut header = vec![0; 512];
    header[..name.len()].copy_from_slice(name.as_bytes());
    header[100..108].copy_from_slice(b"0000644\0");
    header[124..136].copy_from_slice(format!("{:011o}\0", data.len()).as_bytes());
    header[156] = b'0';
    header[257..265].copy_from_slice(b"ustar\x0000");
    header[148..156].fill(b' ');
    let sum: u32 = header.iter().map(|&byte| u32::from(byte)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    header.extend(data);
    header.resize(header.len().next_multiple_of(512), 0);
    header
}

#[test]
fn broken_data_themes_are_taken_as_far_as_they_go() {
    let shared = String::from_utf8(fixture("backcord_spark_4_themes.json")).expect("text");
    let samples = vec![serde_json::from_str(&shared).expect("themes")];
    throw_json("themes", samples, 16 * MIB, |value| {
        crate::theme::import(&value.to_string(), "a theme.json");
    });
    throw("theme files", vec![shared.into_bytes()], 16 * MIB, |data| {
        crate::theme::import(&String::from_utf8_lossy(data), "a theme.json");
    });
}

#[cfg(feature = "discord")]
#[test]
fn broken_data_panel_requests_are_refused() {
    let samples = vec![
        b"GET /?key=abc%20d HTTP/1.1\r\nHost: 127.0.0.1\r\nCookie: key=abc\r\n\r\n".to_vec(),
        b"POST /stop HTTP/1.1\r\nContent-Length: 9\r\n\r\nkey=%zz%4".to_vec(),
    ];
    throw("panel requests", samples, MIB, |data| {
        crate::headless_panel::parse(data);
    });
}

/// Stickers: their numbers and shapes of the wrong kind, and files cut.
#[cfg(feature = "discord")]
#[test]
fn broken_data_stickers_draw_or_not() {
    let sticker = fixture("sticker.json");
    let small = json!({"v": "5.5.2", "fr": 30, "ip": 0, "op": 9, "w": 64, "h": 64, "layers": [
        {"ty": 4, "ip": 0, "op": 9, "st": 0, "ks": {"p": {"a": 0, "k": [32, 32]}}, "shapes": [
            {"ty": "rc", "p": {"a": 0, "k": [0, 0]}, "s": {"a": 0, "k": [20, 20]}, "r": {"a": 0, "k": 3}},
            {"ty": "fl", "c": {"a": 0, "k": [1, 0, 0, 1]}, "o": {"a": 0, "k": 100}}]}]});
    // One with a bit of all a sticker can have.
    let everything = include_bytes!("lottie/everything.json");
    assert!(chat::decode_lottie(everything, 32, 32).is_some());
    let samples = vec![
        serde_json::from_slice(&sticker).expect("json"),
        small,
        serde_json::from_slice(everything).expect("json"),
    ];
    throw_json("stickers", samples, PICTURE, |value| {
        chat::decode_lottie(value.to_string().as_bytes(), 32, 32);
    });
    throw(
        "sticker files",
        vec![sticker, everything.to_vec()],
        PICTURE,
        |data| {
            chat::decode_lottie(data, 32, 32);
            chat::decode_svg(data, 32, 32);
        },
    );
}

/// Pictures that move, as they come: from the file so far, and whole.
#[cfg(feature = "discord")]
#[test]
fn broken_data_animations_give_their_frames_or_not() {
    let samples = vec![gif(), fixture("gifs/hello.gif"), fixture("gifs/wave.webp")];
    throw("animations", samples, PICTURE, |data| {
        chat::has_first_frame(data);
        chat::first_frame(data, 48, 48);
        if let Some((_, _, frames)) = chat::moving_frames(data) {
            frames.take(5).take_while(Result::is_ok).for_each(drop);
        }
    });
}

#[cfg(feature = "discord")]
#[test]
fn broken_data_videos_play_or_not() {
    use crate::video::{Next, Video};
    let samples = [
        "video-clip.mp4",
        "video-aac.mp4",
        "video-fragmented.mp4",
        "video-h264.mkv",
        "video-opus.webm",
        "video-hevc.mov",
        "gif-av1.mp4",
    ];
    throw("videos", samples.map(fixture).to_vec(), PICTURE, |data| {
        crate::video::is_video(data);
        let Some(mut video) = Video::open(std::io::Cursor::new(data), true) else {
            return;
        };
        for _ in 0..12 {
            match video.decode() {
                Ok(Next::Sound(_)) => {
                    video.sound();
                }
                Ok(Next::End) | Err(_) => break,
                Ok(_) => {}
            }
        }
    });
}

#[cfg(feature = "discord")]
#[test]
fn broken_data_sounds_play_or_not() {
    // 0.1 s of a mono WAV of 16 bits.
    let mut wav = b"RIFF\xe4\x12\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    wav.extend(24_000u32.to_le_bytes());
    wav.extend(48_000u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data\xc0\x12\0\0");
    wav.extend((0..4800).map(|at| (at % 200) as u8));
    let samples = vec![
        fixture("soundboard-tone.mp3"),
        fixture("voice-tone.ogg"),
        wav,
    ];
    let mut came = 0u32;
    throw("sounds", samples, 128 * MIB, move |data| {
        came += 1;
        let _ = crate::tts_mic::wave(data);
        let _ = crate::soundboard::decode_up_to(data, 1);
        // Encodes the whole of it again: some of them.
        if came.is_multiple_of(16) {
            let _ = crate::recorder::from_file(std::io::Cursor::new(data));
        }
    });
}
