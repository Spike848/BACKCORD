//! A clip as an MP4 file, as Discord shows a video attached to a message:
//! the stream's frames as they were encoded, in an `avc3`, `hev1`, `av01`
//! or `vp08` track, and its Opus sound in an `Opus` track. The index
//! (`moov`) comes first, so a player starts before the file has all
//! arrived, then the frames, then the sound, each in one chunk.
//!
//! H264 and H265 frames come in Annex B form, each unit after a start
//! code; MP4 gives each unit's length instead. Their parameter sets stay
//! in the frames as well as in the track's configuration, which `avc3` and
//! `hev1` allow, so a stream whose encoder opened again still plays. AV1
//! temporal units lose their delimiters, and each OBU gives its size.
//!
//! The pictures keep the times the stream gave them. The sound is laid
//! out by when each frame of it came, 20 ms to a frame, from the first
//! picture on; what the stream left silent is filled with silence.

use std::{collections::HashSet, io::Write, sync::Arc};

use anyhow::{Result, bail};
use backcord_discord::rtp::{self, Codec};

use super::Taken;

/// The pictures' clock, RTP's, and the sound's.
pub(super) const VIDEO_SCALE: u32 = 90_000;
const SOUND_SCALE: u32 = 48_000;
/// An Opus frame's samples: 20 ms.
const SOUND_FRAME: u32 = 960;
/// The movie's own clock: milliseconds.
const MOVIE_SCALE: u32 = 1000;
/// 20 ms of stereo silence in Opus (CELT, a frame of no energy).
pub(super) const SILENCE: [u8; 3] = [0xfc, 0xff, 0xfe];
/// What Opus encoders put before the sound, as Discord's and libopus's.
const PRE_SKIP: u16 = 312;

/// A picture's place in the file.
#[derive(Debug)]
pub(super) struct Sample {
    /// Where its bytes start in the source it was read from.
    pub at: usize,
    pub size: u32,
    pub duration: u32,
    pub keyframe: bool,
}

/// How a picture of the codec is written: its units' lengths instead of
/// Annex B's start codes, or its OBUs with their sizes.
fn sample_bytes(codec: Codec, data: &[u8], out: &mut Vec<u8>) {
    out.clear();
    match codec {
        Codec::H264 | Codec::H265 => {
            for unit in units(data) {
                if is_delimiter(codec, unit) {
                    continue;
                }
                out.extend_from_slice(&(unit.len() as u32).to_be_bytes());
                out.extend_from_slice(unit);
            }
        }
        Codec::Av1 => {
            for element in rtp::obu_elements(data).unwrap_or_default() {
                let header = element[0];
                let header_size = if header & 0x04 != 0 { 2 } else { 1 };
                out.push(header | 0x02);
                out.extend_from_slice(&element[1..header_size]);
                leb128(out, (element.len() - header_size) as u64);
                out.extend_from_slice(&element[header_size..]);
            }
        }
        Codec::Vp8 => out.extend_from_slice(data),
    }
}

/// An access unit delimiter, which MP4 leaves out.
fn is_delimiter(codec: Codec, unit: &[u8]) -> bool {
    match (codec, unit.first()) {
        (Codec::H264, Some(header)) => header & 0x1f == 9,
        (Codec::H265, Some(header)) => (header >> 1) & 0x3f == 35,
        _ => false,
    }
}

fn leb128(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
}

/// The NAL units of an Annex B access unit, without their start codes.
fn units(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut starts = vec![];
    let mut at = 0;
    while at + 3 <= data.len() {
        if data[at] == 0 && data[at + 1] == 0 && data[at + 2] == 1 {
            starts.push(at + 3);
            at += 3;
        } else {
            at += 1;
        }
    }
    let ends: Vec<usize> = starts
        .iter()
        .skip(1)
        .map(|&start| {
            // The start code before, with the zero byte a four-byte one has.
            let mut end = start - 3;
            while end > 0 && data[end - 1] == 0 {
                end -= 1;
            }
            end
        })
        .chain([data.len()])
        .collect();
    starts
        .into_iter()
        .zip(ends)
        .filter(|(start, end)| start < end)
        .map(move |(start, end)| &data[start..end])
}

/// The pictures' codec and size.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shape {
    pub codec: Codec,
    pub width: u32,
    pub height: u32,
}

/// What a file is laid out from: the pictures' samples and the audio
/// tracks' sizes, one per 20 ms slot.
struct Layout<'a> {
    shape: Shape,
    config: &'a [u8],
    samples: &'a [Sample],
    sounds: Vec<(&'a str, Vec<u32>)>,
}

/// The pictures' length on the video clock.
fn ticks(samples: &[Sample]) -> u64 {
    samples
        .iter()
        .map(|sample| u64::from(sample.duration))
        .sum()
}

/// How many 20 ms slots of sound a picture track of `ticks` has.
fn slots_in(ticks: u64) -> usize {
    (ticks * u64::from(SOUND_SCALE) / u64::from(VIDEO_SCALE) / u64::from(SOUND_FRAME)) as usize
}

/// Writes the file for `layout`: its index, then what `video` writes
/// (the pictures' samples, in order) and what `sound` writes for each
/// audio track (its slots, in order).
fn assemble<W: Write>(
    out: &mut W,
    layout: &Layout<'_>,
    video: impl FnOnce(&mut W) -> Result<()>,
    sound: impl Fn(usize, &mut W) -> Result<()>,
) -> Result<()> {
    let Layout {
        shape,
        config,
        samples,
        sounds,
    } = layout;
    let video_ticks = ticks(samples);
    let video_bytes: u64 = samples.iter().map(|sample| u64::from(sample.size)).sum();
    let sound_bytes: Vec<u64> = sounds
        .iter()
        .map(|(_, sizes)| sizes.iter().map(|&size| u64::from(size)).sum())
        .collect();
    let mdat_size = 16 + video_bytes + sound_bytes.iter().sum::<u64>();
    let ftyp = boxed(b"ftyp", |b| {
        b.extend_from_slice(b"isom");
        b.extend_from_slice(&512u32.to_be_bytes());
        for brand in [b"isom", b"iso2", b"iso6", b"mp41"] {
            b.extend_from_slice(brand);
        }
    });
    // The index is the same size whatever the chunks' offsets, so it's
    // made once to measure and again with them.
    let movie = |video_at: u64, sound_ats: &[u64]| {
        moov(
            *shape,
            config,
            samples,
            video_ticks,
            sounds,
            (video_at, sound_ats),
        )
    };
    let measured = movie(0, &vec![0; sounds.len()]).len() as u64;
    let video_at = ftyp.len() as u64 + measured + 16;
    let mut at = video_at + video_bytes;
    let sound_ats: Vec<u64> = sound_bytes
        .iter()
        .map(|bytes| {
            let here = at;
            at += bytes;
            here
        })
        .collect();
    let moov = movie(video_at, &sound_ats);
    out.write_all(&ftyp)?;
    out.write_all(&moov)?;
    // A 64-bit size, so a long clip at a high bitrate fits.
    out.write_all(&1u32.to_be_bytes())?;
    out.write_all(b"mdat")?;
    out.write_all(&mdat_size.to_be_bytes())?;
    video(out)?;
    for index in 0..sounds.len() {
        sound(index, out)?;
    }
    Ok(())
}

/// A sound track's 20 ms slots, each with its Opus frame or none.
type Slots<'a> = Vec<Option<&'a Arc<[u8]>>>;

/// The sound track slots of `frames`, from `first`: 20 ms each, over
/// `slots` of them; a frame that came early or late takes the next slot
/// free. None where nothing came at all.
fn sound_slots(
    frames: &[(std::time::Instant, Arc<[u8]>)],
    first: std::time::Instant,
    slots: usize,
) -> Option<Slots<'_>> {
    let mut sound: Vec<Option<&Arc<[u8]>>> = vec![None; slots];
    let mut next_free = 0;
    for (heard, opus) in frames {
        let Some(since) = heard.checked_duration_since(first) else {
            continue;
        };
        let slot = ((since.as_millis() / 20) as usize).max(next_free);
        if slot >= slots {
            break;
        }
        sound[slot] = Some(opus);
        next_free = slot + 1;
    }
    sound.iter().any(Option::is_some).then_some(sound)
}

/// Writes `taken` as an MP4 file.
pub(super) fn write(taken: &Taken, out: &mut impl Write) -> Result<()> {
    let Some(first) = taken.frames.first() else {
        bail!("Nothing to clip yet");
    };
    let config = config(taken)?;
    // The pictures: their sizes and how long each shows, from the RTP
    // clock, or from when they came where it jumps.
    let mut scratch = Vec::new();
    let mut samples: Vec<Sample> = Vec::with_capacity(taken.frames.len());
    for (index, frame) in taken.frames.iter().enumerate() {
        sample_bytes(taken.codec, &frame.data, &mut scratch);
        let duration = match taken.frames.get(index + 1) {
            Some(next) => {
                let ticks = next.rtp.wrapping_sub(frame.rtp);
                if ticks == 0 || ticks > VIDEO_SCALE * 5 {
                    let shown = next.at.saturating_duration_since(frame.at);
                    (shown.as_micros() as u64 * u64::from(VIDEO_SCALE) / 1_000_000).max(1) as u32
                } else {
                    ticks
                }
            }
            None => samples
                .last()
                .map_or(VIDEO_SCALE / 30, |last| last.duration),
        };
        samples.push(Sample {
            at: 0,
            size: scratch.len() as u32,
            duration,
            keyframe: frame.keyframe,
        });
    }
    // The sound, in 20 ms slots from the first picture, a track for each
    // kind that came; what the stream left silent is filled with silence.
    let slots = slots_in(ticks(&samples));
    let laid: Vec<(&str, Slots<'_>)> = taken
        .audio
        .iter()
        .filter_map(|audio| {
            Some((
                audio.name.as_str(),
                sound_slots(&audio.frames, first.at, slots)?,
            ))
        })
        .collect();
    let layout = Layout {
        shape: Shape {
            codec: taken.codec,
            width: taken.width,
            height: taken.height,
        },
        config: &config,
        samples: &samples,
        sounds: laid
            .iter()
            .map(|(name, sound)| {
                (
                    *name,
                    sound
                        .iter()
                        .map(|opus| opus.map_or(SILENCE.len(), |opus| opus.len()) as u32)
                        .collect(),
                )
            })
            .collect(),
    };
    assemble(
        out,
        &layout,
        |out| {
            for frame in &taken.frames {
                sample_bytes(taken.codec, &frame.data, &mut scratch);
                out.write_all(&scratch)?;
            }
            Ok(())
        },
        |index, out| {
            for opus in &laid[index].1 {
                out.write_all(opus.map_or(&SILENCE[..], |opus| opus))?;
            }
            Ok(())
        },
    )
}

/// A box: its size, its type, then what `fill` writes.
fn boxed(kind: &[u8; 4], fill: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut b = vec![0, 0, 0, 0];
    b.extend_from_slice(kind);
    fill(&mut b);
    let size = b.len() as u32;
    b[..4].copy_from_slice(&size.to_be_bytes());
    b
}

/// A full box: a box with a version and flags first.
fn full(kind: &[u8; 4], version: u8, flags: u32, fill: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    boxed(kind, |b| {
        b.extend_from_slice(&((u32::from(version) << 24) | flags).to_be_bytes());
        fill(b);
    })
}

fn u16_be(b: &mut Vec<u8>, value: u16) {
    b.extend_from_slice(&value.to_be_bytes());
}

fn u32_be(b: &mut Vec<u8>, value: u32) {
    b.extend_from_slice(&value.to_be_bytes());
}

/// The unity matrix of a track or movie.
fn matrix(b: &mut Vec<u8>) {
    for value in [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
        u32_be(b, value);
    }
}

fn moov(
    shape: Shape,
    config: &[u8],
    samples: &[Sample],
    video_ticks: u64,
    sounds: &[(&str, Vec<u32>)],
    (video_at, sound_ats): (u64, &[u64]),
) -> Vec<u8> {
    let in_movie =
        |ticks: u64, scale: u32| (ticks * u64::from(MOVIE_SCALE) / u64::from(scale)) as u32;
    let video_ms = in_movie(video_ticks, VIDEO_SCALE);
    let sound_ticks = sounds
        .first()
        .map_or(0, |(_, sizes)| sizes.len() as u64 * u64::from(SOUND_FRAME));
    let sound_ms = in_movie(sound_ticks, SOUND_SCALE);
    boxed(b"moov", |b| {
        b.extend(full(b"mvhd", 0, 0, |b| {
            u32_be(b, 0);
            u32_be(b, 0);
            u32_be(b, MOVIE_SCALE);
            u32_be(b, video_ms.max(sound_ms));
            u32_be(b, 0x0001_0000);
            u16_be(b, 0x0100);
            b.extend_from_slice(&[0; 10]);
            matrix(b);
            b.extend_from_slice(&[0; 24]);
            u32_be(b, sounds.len() as u32 + 2);
        }));
        b.extend(track(
            1,
            video_ms,
            Some((shape.width, shape.height)),
            VIDEO_SCALE,
            video_ticks,
            "BACKCORD clip",
            &video_table(shape, config, samples, video_at),
        ));
        for (index, ((name, sizes), at)) in sounds.iter().zip(sound_ats).enumerate() {
            b.extend(track(
                index as u32 + 2,
                sound_ms,
                None,
                SOUND_SCALE,
                sound_ticks,
                name,
                &sound_table(sizes, *at),
            ));
        }
    })
}

/// A track, with its sample table `stbl`: a picture's of `size`, or the
/// sound's.
fn track(
    id: u32,
    duration_ms: u32,
    size: Option<(u32, u32)>,
    scale: u32,
    ticks: u64,
    name: &str,
    stbl: &[u8],
) -> Vec<u8> {
    boxed(b"trak", |b| {
        b.extend(full(b"tkhd", 0, 3, |b| {
            u32_be(b, 0);
            u32_be(b, 0);
            u32_be(b, id);
            u32_be(b, 0);
            u32_be(b, duration_ms);
            b.extend_from_slice(&[0; 8]);
            u16_be(b, 0);
            u16_be(b, 0);
            u16_be(b, if size.is_some() { 0 } else { 0x0100 });
            u16_be(b, 0);
            matrix(b);
            let (width, height) = size.unwrap_or_default();
            u32_be(b, width << 16);
            u32_be(b, height << 16);
        }));
        b.extend(boxed(b"mdia", |b| {
            b.extend(full(b"mdhd", 0, 0, |b| {
                u32_be(b, 0);
                u32_be(b, 0);
                u32_be(b, scale);
                u32_be(b, ticks.min(u64::from(u32::MAX)) as u32);
                // "und", packed as ISO 639-2 letters.
                u16_be(b, 0x55c4);
                u16_be(b, 0);
            }));
            let handler: &[u8; 4] = if size.is_some() { b"vide" } else { b"soun" };
            b.extend(full(b"hdlr", 0, 0, |b| {
                u32_be(b, 0);
                b.extend_from_slice(handler);
                b.extend_from_slice(&[0; 12]);
                b.extend_from_slice(name.as_bytes());
                b.push(0);
            }));
            b.extend(boxed(b"minf", |b| {
                if size.is_some() {
                    b.extend(full(b"vmhd", 0, 1, |b| b.extend_from_slice(&[0; 8])));
                } else {
                    b.extend(full(b"smhd", 0, 0, |b| b.extend_from_slice(&[0; 4])));
                }
                b.extend(boxed(b"dinf", |b| {
                    b.extend(full(b"dref", 0, 0, |b| {
                        u32_be(b, 1);
                        b.extend(full(b"url ", 0, 1, |_| {}));
                    }));
                }));
                b.extend_from_slice(stbl);
            }));
        }));
    })
}

/// Durations as `stts` keeps them: runs of the same.
fn stts(durations: impl Iterator<Item = u32>) -> Vec<u8> {
    let mut runs: Vec<(u32, u32)> = vec![];
    for duration in durations {
        match runs.last_mut() {
            Some((count, last)) if *last == duration => *count += 1,
            _ => runs.push((1, duration)),
        }
    }
    full(b"stts", 0, 0, |b| {
        u32_be(b, runs.len() as u32);
        for (count, duration) in runs {
            u32_be(b, count);
            u32_be(b, duration);
        }
    })
}

/// One chunk of `count` samples at `at`, with their sizes.
fn chunk(sizes: impl ExactSizeIterator<Item = u32>, at: u64) -> Vec<u8> {
    let count = sizes.len() as u32;
    let mut b = full(b"stsc", 0, 0, |b| {
        u32_be(b, 1);
        u32_be(b, 1);
        u32_be(b, count);
        u32_be(b, 1);
    });
    b.extend(full(b"stsz", 0, 0, |b| {
        u32_be(b, 0);
        u32_be(b, count);
        for size in sizes {
            u32_be(b, size);
        }
    }));
    b.extend(full(b"co64", 0, 0, |b| {
        u32_be(b, 1);
        b.extend_from_slice(&at.to_be_bytes());
    }));
    b
}

fn video_table(shape: Shape, config: &[u8], samples: &[Sample], at: u64) -> Vec<u8> {
    let fourcc: &[u8; 4] = match shape.codec {
        Codec::H264 => b"avc3",
        Codec::H265 => b"hev1",
        Codec::Av1 => b"av01",
        Codec::Vp8 => b"vp08",
    };
    boxed(b"stbl", |b| {
        b.extend(full(b"stsd", 0, 0, |b| {
            u32_be(b, 1);
            b.extend(boxed(fourcc, |b| {
                b.extend_from_slice(&[0; 6]);
                u16_be(b, 1);
                b.extend_from_slice(&[0; 16]);
                u16_be(b, shape.width as u16);
                u16_be(b, shape.height as u16);
                u32_be(b, 0x0048_0000);
                u32_be(b, 0x0048_0000);
                u32_be(b, 0);
                u16_be(b, 1);
                b.extend_from_slice(&[0; 32]);
                u16_be(b, 0x0018);
                u16_be(b, 0xffff);
                b.extend_from_slice(config);
            }));
        }));
        b.extend(stts(samples.iter().map(|sample| sample.duration)));
        let keyframes: Vec<u32> = samples
            .iter()
            .enumerate()
            .filter(|(_, sample)| sample.keyframe)
            .map(|(index, _)| index as u32 + 1)
            .collect();
        b.extend(full(b"stss", 0, 0, |b| {
            u32_be(b, keyframes.len() as u32);
            for number in keyframes {
                u32_be(b, number);
            }
        }));
        b.extend(chunk(samples.iter().map(|sample| sample.size), at));
    })
}

fn sound_table(sizes: &[u32], at: u64) -> Vec<u8> {
    boxed(b"stbl", |b| {
        b.extend(full(b"stsd", 0, 0, |b| {
            u32_be(b, 1);
            b.extend(boxed(b"Opus", |b| {
                b.extend_from_slice(&[0; 6]);
                u16_be(b, 1);
                b.extend_from_slice(&[0; 8]);
                u16_be(b, 2);
                u16_be(b, 16);
                u16_be(b, 0);
                u16_be(b, 0);
                u32_be(b, SOUND_SCALE << 16);
                b.extend(boxed(b"dOps", |b| {
                    b.push(0);
                    b.push(2);
                    u16_be(b, PRE_SKIP);
                    u32_be(b, SOUND_SCALE);
                    u16_be(b, 0);
                    b.push(0);
                }));
            }));
        }));
        b.extend(stts(std::iter::repeat_n(SOUND_FRAME, sizes.len())));
        b.extend(chunk(sizes.iter().copied(), at));
    })
}

/// The track's codec configuration box, from the first keyframe's
/// parameter sets or sequence header.
fn config(taken: &Taken) -> Result<Vec<u8>> {
    let keyframe = &taken.frames[0].data;
    Ok(match taken.codec {
        Codec::H264 => {
            let sets: Vec<&[u8]> = units(keyframe).collect();
            let of = |kind: u8| -> Vec<&[u8]> {
                sets.iter()
                    .copied()
                    .filter(|unit| unit.first().is_some_and(|header| header & 0x1f == kind))
                    .collect()
            };
            let (sps, pps) = (of(7), of(8));
            let Some(first) = sps.first().filter(|sps| sps.len() >= 4) else {
                bail!("The stream's first frame has no H264 parameters");
            };
            boxed(b"avcC", |b| {
                b.extend_from_slice(&[1, first[1], first[2], first[3], 0xff]);
                b.push(0xe0 | sps.len() as u8);
                for unit in &sps {
                    u16_be(b, unit.len() as u16);
                    b.extend_from_slice(unit);
                }
                b.push(pps.len() as u8);
                for unit in &pps {
                    u16_be(b, unit.len() as u16);
                    b.extend_from_slice(unit);
                }
            })
        }
        Codec::H265 => {
            let sets: Vec<&[u8]> = units(keyframe).collect();
            let of = |kind: u8| -> Vec<&[u8]> {
                sets.iter()
                    .copied()
                    .filter(|unit| {
                        unit.first()
                            .is_some_and(|header| (header >> 1) & 0x3f == kind)
                    })
                    .collect()
            };
            let (vps, sps, pps) = (of(32), of(33), of(34));
            let Some(first) = sps.first() else {
                bail!("The stream's first frame has no H265 parameters");
            };
            // The general profile, tier and level, 12 bytes after the
            // unit's header and the byte of ids before them.
            let rbsp = unescape(first);
            let Some(profile) = rbsp.get(3..15) else {
                bail!("The stream's H265 parameters are cut short");
            };
            // Main 10 is the only profile here at more than 8 bits.
            let depth = if profile[0] & 0x1f == 2 { 2 } else { 0 };
            boxed(b"hvcC", |b| {
                b.push(1);
                b.extend_from_slice(profile);
                b.extend_from_slice(&[0xf0, 0x00, 0xfc, 0xfd, 0xf8 | depth, 0xf8 | depth]);
                u16_be(b, 0);
                b.push(0x0f);
                let arrays = [(32u8, &vps), (33, &sps), (34, &pps)];
                b.push(arrays.iter().filter(|(_, units)| !units.is_empty()).count() as u8);
                for (kind, units) in arrays {
                    if units.is_empty() {
                        continue;
                    }
                    b.push(kind);
                    u16_be(b, units.len() as u16);
                    for unit in units {
                        u16_be(b, unit.len() as u16);
                        b.extend_from_slice(unit);
                    }
                }
            })
        }
        Codec::Av1 => {
            let elements = rtp::obu_elements(keyframe).unwrap_or_default();
            let Some(header) = elements
                .iter()
                .find(|element| (element[0] >> 3) & 0x0f == 1)
            else {
                bail!("The stream's first frame has no AV1 sequence header");
            };
            let header_size = if header[0] & 0x04 != 0 { 2 } else { 1 };
            let fields = av1_fields(&header[header_size..]).unwrap_or_default();
            boxed(b"av1C", |b| {
                b.extend_from_slice(&fields);
                // The sequence header itself, with its size.
                b.push(header[0] | 0x02);
                b.extend_from_slice(&header[1..header_size]);
                leb128(b, (header.len() - header_size) as u64);
                b.extend_from_slice(&header[header_size..]);
            })
        }
        Codec::Vp8 => full(b"vpcC", 1, 0, |b| {
            // Profile 0, level 1, 8 bits in 4:2:0, BT.709 colours.
            b.extend_from_slice(&[0, 10, 0x82, 1, 1, 1]);
            u16_be(b, 0);
        }),
    })
}

/// An H26x unit's bytes without the emulation-prevention bytes its
/// encoder put after two zeros.
fn unescape(unit: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(unit.len());
    let mut zeros = 0;
    for &byte in unit {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        out.push(byte);
    }
    out
}

/// Reads bits from the front.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bits(&mut self, count: u32) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..count {
            let byte = *self.data.get(self.at / 8)?;
            let bit = (byte >> (7 - self.at % 8)) & 1;
            value = (value << 1) | u32::from(bit);
            self.at += 1;
        }
        Some(value)
    }

    fn flag(&mut self) -> Option<bool> {
        Some(self.bits(1)? == 1)
    }

    fn uvlc(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while !self.flag()? {
            zeros += 1;
            if zeros >= 32 {
                return None;
            }
        }
        Some(self.bits(zeros)? + ((1u32 << zeros) - 1))
    }
}

/// The four bytes `av1C` starts with, read from an AV1 sequence header's
/// payload, as the AV1 ISOBMFF binding lays them out.
fn av1_fields(payload: &[u8]) -> Option<[u8; 4]> {
    let mut r = Bits {
        data: payload,
        at: 0,
    };
    let profile = r.bits(3)?;
    let _still = r.flag()?;
    let reduced = r.flag()?;
    let (level, tier);
    if reduced {
        level = r.bits(5)?;
        tier = 0;
    } else {
        let mut decoder_model = false;
        let mut buffer_delay = 0;
        if r.flag()? {
            r.bits(32)?;
            r.bits(32)?;
            if r.flag()? {
                r.uvlc()?;
            }
            decoder_model = r.flag()?;
            if decoder_model {
                buffer_delay = r.bits(5)? + 1;
                r.bits(32)?;
                r.bits(5)?;
                r.bits(5)?;
            }
        }
        let display_delay = r.flag()?;
        let points = r.bits(5)? + 1;
        let mut first = None;
        for _ in 0..points {
            r.bits(12)?;
            let point_level = r.bits(5)?;
            let point_tier = if point_level > 7 { r.bits(1)? } else { 0 };
            if decoder_model && r.flag()? {
                r.bits(buffer_delay)?;
                r.bits(buffer_delay)?;
                r.bits(1)?;
            }
            if display_delay && r.flag()? {
                r.bits(4)?;
            }
            first.get_or_insert((point_level, point_tier));
        }
        (level, tier) = first?;
    }
    let width_bits = r.bits(4)? + 1;
    let height_bits = r.bits(4)? + 1;
    r.bits(width_bits)?;
    r.bits(height_bits)?;
    if !reduced && r.flag()? {
        r.bits(4)?;
        r.bits(3)?;
    }
    r.bits(3)?;
    if !reduced {
        r.bits(4)?;
        let order_hint = r.flag()?;
        if order_hint {
            r.bits(2)?;
        }
        let force_screen_tools = if r.flag()? { 2 } else { r.bits(1)? };
        if force_screen_tools > 0 && !r.flag()? {
            r.bits(1)?;
        }
        if order_hint {
            r.bits(3)?;
        }
    }
    r.bits(3)?;
    // The colour configuration.
    let high_bitdepth = r.flag()?;
    let twelve_bit = profile == 2 && high_bitdepth && r.flag()?;
    let mono = profile != 1 && r.flag()?;
    let (mut primaries, mut transfer, mut coefficients) = (2, 2, 2);
    if r.flag()? {
        primaries = r.bits(8)?;
        transfer = r.bits(8)?;
        coefficients = r.bits(8)?;
    }
    let (subsampling_x, subsampling_y, position);
    if mono {
        (subsampling_x, subsampling_y, position) = (1, 1, 0);
    } else if primaries == 1 && transfer == 13 && coefficients == 0 {
        (subsampling_x, subsampling_y, position) = (0, 0, 0);
    } else {
        r.bits(1)?;
        (subsampling_x, subsampling_y) = match profile {
            0 => (1, 1),
            1 => (0, 0),
            _ if twelve_bit => {
                let x = r.bits(1)?;
                (x, if x == 1 { r.bits(1)? } else { 0 })
            }
            _ => (1, 0),
        };
        position = if subsampling_x == 1 && subsampling_y == 1 {
            r.bits(2)?
        } else {
            0
        };
    }
    Some([
        0x81,
        ((profile as u8) << 5) | level as u8,
        ((tier as u8) << 7)
            | (u8::from(high_bitdepth) << 6)
            | (u8::from(twelve_bit) << 5)
            | (u8::from(mono) << 4)
            | ((subsampling_x as u8) << 3)
            | ((subsampling_y as u8) << 2)
            | position as u8,
        0,
    ])
}

/// Where each sample of a track lies in the file, and how big it is.
type Placed = Vec<(usize, u32)>;

/// An audio track read back: its name, and where each 20 ms Opus frame is.
#[derive(Debug)]
pub(super) struct Track {
    pub name: String,
    pub slots: Vec<(usize, u32)>,
}

/// A clip read back from a file BACKCORD wrote: the whole file, and where
/// each picture and each frame of sound lies in it.
#[derive(Debug)]
pub(super) struct Movie {
    pub shape: Shape,
    /// The picture track's configuration box (`avcC` and the like).
    pub config: Vec<u8>,
    pub bytes: Vec<u8>,
    pub samples: Vec<Sample>,
    pub audio: Vec<Track>,
}

/// The boxes in `data`, by type.
fn children(mut data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut found = vec![];
    while data.len() >= 8 {
        let size = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
        let kind = [data[4], data[5], data[6], data[7]];
        let (head, size) = match size {
            1 if data.len() >= 16 => {
                let big = u64::from_be_bytes(data[8..16].try_into().expect("8 bytes"));
                (16, usize::try_from(big).unwrap_or(usize::MAX))
            }
            0 => (8, data.len()),
            size => (8, size),
        };
        if size < head || size > data.len() {
            break;
        }
        found.push((kind, &data[head..size]));
        data = &data[size..];
    }
    found
}

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    children(data)
        .into_iter()
        .find_map(|(found, payload)| (found == *kind).then_some(payload))
}

fn be32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// The most samples read from one clip, all its tracks together: hours of
/// pictures and of everyone's sound. A forged file can claim billions in a
/// few bytes.
const MOST_SAMPLES: usize = 8_000_000;
/// The longest clip read, in seconds.
const LONGEST: u64 = 24 * 60 * 60;

/// A track's samples: where each starts, how big it is, how long it lasts,
/// in a file of `length` bytes. Its samples come out of `left`; none with
/// more than those, or than the file can hold.
fn sample_table(stbl: &[u8], length: usize, left: &mut usize) -> Option<(Placed, Vec<u32>)> {
    let stsz = child(stbl, b"stsz")?;
    let (constant, count) = (be32(stsz, 4)?, be32(stsz, 8)? as usize);
    *left = left.checked_sub(count)?;
    if count as u64 * u64::from(constant) > length as u64 {
        return None;
    }
    let sizes: Vec<u32> = (0..count)
        .map(|index| {
            if constant != 0 {
                Some(constant)
            } else {
                be32(stsz, 12 + index * 4)
            }
        })
        .collect::<Option<_>>()?;
    let stsc = child(stbl, b"stsc")?;
    let runs: Vec<(u32, u32)> = (0..be32(stsc, 4)? as usize)
        .map(|run| Some((be32(stsc, 8 + run * 12)?, be32(stsc, 12 + run * 12)?)))
        .collect::<Option<_>>()?;
    let offsets: Vec<u64> = if let Some(stco) = child(stbl, b"stco") {
        (0..be32(stco, 4)? as usize)
            .map(|chunk| be32(stco, 8 + chunk * 4).map(u64::from))
            .collect::<Option<_>>()?
    } else {
        let co64 = child(stbl, b"co64")?;
        (0..be32(co64, 4)? as usize)
            .map(|chunk| {
                let at = 8 + chunk * 8;
                Some(u64::from_be_bytes(co64.get(at..at + 8)?.try_into().ok()?))
            })
            .collect::<Option<_>>()?
    };
    let mut placed = Vec::with_capacity(sizes.len());
    let mut next = 0;
    // The runs come in the order of their first chunks.
    let mut runs = runs.into_iter().peekable();
    let mut per_chunk = 0;
    for (chunk, &start) in offsets.iter().enumerate() {
        while let Some((_, per)) = runs.next_if(|(first, _)| *first as usize <= chunk + 1) {
            per_chunk = per;
        }
        let mut at = start;
        for _ in 0..per_chunk {
            let Some(&size) = sizes.get(next) else { break };
            placed.push((usize::try_from(at).ok()?, size));
            at = at.checked_add(u64::from(size))?;
            next += 1;
        }
    }
    if placed.len() != sizes.len() {
        return None;
    }
    let stts = child(stbl, b"stts")?;
    let mut durations = Vec::with_capacity(sizes.len());
    for run in 0..be32(stts, 4)? as usize {
        let (many, each) = (be32(stts, 8 + run * 8)?, be32(stts, 12 + run * 8)?);
        let many = (many as usize).min(sizes.len() - durations.len());
        durations.extend(std::iter::repeat_n(each, many));
        if durations.len() == sizes.len() {
            break;
        }
    }
    durations.resize(sizes.len(), durations.last().copied().unwrap_or(0));
    Some((placed, durations))
}

/// Reads a clip from `bytes`, an MP4 BACKCORD wrote: one picture track in
/// H264, H265, AV1 or VP8, and Opus tracks of 20 ms frames.
pub(super) fn read(bytes: Vec<u8>) -> Result<Movie> {
    let unreadable = || anyhow::anyhow!("That isn't a clip BACKCORD can edit");
    let tracks: Vec<Vec<u8>> = {
        let moov = child(&bytes, b"moov").ok_or_else(unreadable)?;
        children(moov)
            .into_iter()
            .filter(|(kind, _)| kind == b"trak")
            .map(|(_, payload)| payload.to_vec())
            .collect()
    };
    let mut picture: Option<(Shape, Vec<u8>, Vec<Sample>)> = None;
    let mut audio = vec![];
    let mut left = MOST_SAMPLES;
    for trak in &tracks {
        let mdia = child(trak, b"mdia").ok_or_else(unreadable)?;
        let hdlr = child(mdia, b"hdlr").ok_or_else(unreadable)?;
        let stbl =
            child(child(mdia, b"minf").ok_or_else(unreadable)?, b"stbl").ok_or_else(unreadable)?;
        let stsd = child(stbl, b"stsd").ok_or_else(unreadable)?;
        let entry = stsd.get(8..).ok_or_else(unreadable)?;
        let Some((entry_kind, entry_body)) = children(entry).into_iter().next() else {
            return Err(unreadable());
        };
        let Some((placed, durations)) = sample_table(stbl, bytes.len(), &mut left) else {
            return Err(unreadable());
        };
        if placed.iter().any(|&(at, size)| {
            at.checked_add(size as usize)
                .is_none_or(|end| end > bytes.len())
        }) {
            return Err(unreadable());
        }
        match hdlr.get(8..12) {
            Some(b"vide") if picture.is_none() => {
                let codec = match &entry_kind {
                    b"avc1" | b"avc3" => Codec::H264,
                    b"hvc1" | b"hev1" => Codec::H265,
                    b"av01" => Codec::Av1,
                    b"vp08" => Codec::Vp8,
                    _ => return Err(unreadable()),
                };
                let size = |at: usize| {
                    entry_body
                        .get(at..at + 2)
                        .map(|pair| u32::from(u16::from_be_bytes([pair[0], pair[1]])))
                };
                let (width, height) = (
                    size(24).ok_or_else(unreadable)?,
                    size(26).ok_or_else(unreadable)?,
                );
                // The editor makes a picture of this size.
                if [width, height]
                    .iter()
                    .any(|side| !(1..=crate::decode_limits::SIDE).contains(side))
                {
                    return Err(unreadable());
                }
                // The configuration box follows the visual sample entry's 78 bytes.
                let config_box = entry_body.get(78..).ok_or_else(unreadable)?;
                let (config_kind, config_body) = children(config_box)
                    .into_iter()
                    .next()
                    .ok_or_else(unreadable)?;
                let config = boxed(&config_kind, |b| b.extend_from_slice(config_body));
                let keyframes: Option<HashSet<u32>> = child(stbl, b"stss").map(|stss| {
                    (0..be32(stss, 4).unwrap_or(0) as usize)
                        .filter_map(|at| be32(stss, 8 + at * 4))
                        .collect()
                });
                let samples = placed
                    .iter()
                    .zip(&durations)
                    .enumerate()
                    .map(|(index, (&(at, size), &duration))| Sample {
                        at,
                        size,
                        duration,
                        keyframe: keyframes
                            .as_ref()
                            .is_none_or(|keys| keys.contains(&(index as u32 + 1))),
                    })
                    .collect();
                picture = Some((
                    Shape {
                        codec,
                        width,
                        height,
                    },
                    config,
                    samples,
                ));
            }
            Some(b"soun") if &entry_kind == b"Opus" => {
                if durations.iter().any(|&each| each != SOUND_FRAME) {
                    return Err(unreadable());
                }
                let name = hdlr
                    .get(24..)
                    .map(|name| name.split(|&byte| byte == 0).next().unwrap_or_default())
                    .map(|name| String::from_utf8_lossy(name).into_owned())
                    .unwrap_or_default();
                audio.push(Track {
                    name,
                    slots: placed,
                });
            }
            _ => {}
        }
    }
    let (shape, config, samples) = picture.ok_or_else(unreadable)?;
    if samples.first().is_none_or(|sample| !sample.keyframe)
        || ticks(&samples) > LONGEST * u64::from(VIDEO_SCALE)
    {
        return Err(unreadable());
    }
    Ok(Movie {
        shape,
        config,
        bytes,
        samples,
        audio,
    })
}

impl Movie {
    /// How long the pictures run from the start to picture `index`, in
    /// milliseconds.
    pub fn ms_at(&self, index: usize) -> u64 {
        ticks(&self.samples[..index.min(self.samples.len())]) * 1000 / u64::from(VIDEO_SCALE)
    }

    /// The first picture from `from` on whose start ([`Self::ms_at`]) is as
    /// `wanted` says, the clip's end counted as one more. The time is added up
    /// once: asking [`Self::ms_at`] for each adds up all those before it.
    pub fn first_at(&self, from: usize, wanted: impl Fn(u64) -> bool) -> Option<usize> {
        let mut before = ticks(&self.samples[..from.min(self.samples.len())]);
        (from..=self.samples.len()).find(|&index| {
            let found = wanted(before * 1000 / u64::from(VIDEO_SCALE));
            if let Some(sample) = self.samples.get(index) {
                before += u64::from(sample.duration);
            }
            found
        })
    }

    /// The whole clip's length in milliseconds.
    pub fn length_ms(&self) -> u64 {
        self.ms_at(self.samples.len())
    }

    /// Writes pictures `cut`, which start on a keyframe, and the audio
    /// tracks in `keep`, those of them with any sound in the part.
    pub fn write_cut(
        &self,
        cut: std::ops::Range<usize>,
        keep: &[usize],
        out: &mut impl Write,
    ) -> Result<()> {
        let Some(part) = self
            .samples
            .get(cut.clone())
            .filter(|part| part.first().is_some_and(|first| first.keyframe))
        else {
            bail!("The part to keep doesn't start on a keyframe");
        };
        let from = slots_in(ticks(&self.samples[..cut.start]));
        let slots = slots_in(ticks(part));
        let sounds: Vec<(&str, Vec<(usize, u32)>)> = keep
            .iter()
            .filter_map(|&index| {
                let track = self.audio.get(index)?;
                let end = (from + slots).min(track.slots.len());
                let mut part: Vec<(usize, u32)> = track
                    .slots
                    .get(from.min(end)..end)
                    .unwrap_or_default()
                    .to_vec();
                part.resize(slots, (usize::MAX, SILENCE.len() as u32));
                let silent = part
                    .iter()
                    .all(|&(at, size)| self.sound_bytes(at, size) == SILENCE);
                (!silent).then_some((track.name.as_str(), part))
            })
            .collect();
        let layout = Layout {
            shape: self.shape,
            config: &self.config,
            samples: part,
            sounds: sounds
                .iter()
                .map(|(name, slots)| (*name, slots.iter().map(|&(_, size)| size).collect()))
                .collect(),
        };
        assemble(
            out,
            &layout,
            |out| {
                for sample in part {
                    out.write_all(&self.bytes[sample.at..sample.at + sample.size as usize])?;
                }
                Ok(())
            },
            |index, out| {
                for &(at, size) in &sounds[index].1 {
                    out.write_all(self.sound_bytes(at, size))?;
                }
                Ok(())
            },
        )
    }

    /// A frame of sound at `at`, or silence for a slot with none.
    fn sound_bytes(&self, at: usize, size: u32) -> &[u8] {
        self.bytes
            .get(at..at.saturating_add(size as usize))
            .unwrap_or(&SILENCE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annex_b_units_take_their_lengths() {
        let frame = [
            0, 0, 0, 1, 0x09, 0xf0, 0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x65, 7, 0,
        ];
        let units: Vec<&[u8]> = units(&frame).collect();
        assert_eq!(units, [&[0x09, 0xf0][..], &[0x67, 1, 2], &[0x65, 7, 0]]);
        let mut out = vec![];
        sample_bytes(Codec::H264, &frame, &mut out);
        // The delimiter goes; the rest keep their order.
        assert_eq!(out, [0, 0, 0, 3, 0x67, 1, 2, 0, 0, 0, 3, 0x65, 7, 0]);
    }

    #[test]
    fn emulation_prevention_bytes_go() {
        assert_eq!(
            unescape(&[0x42, 0, 0, 3, 1, 0, 0, 3, 0]),
            [0x42, 0, 0, 1, 0, 0, 0]
        );
    }

    #[test]
    fn reads_an_av1_sequence_header() {
        // Main profile, level 8 (4.0), reduced: still picture off, 8 bits,
        // 4:2:0, written as libaom's realtime encoder writes one.
        let mut bits: Vec<u8> = vec![];
        let mut push = |value: u32, count: u32| {
            for at in (0..count).rev() {
                bits.push(((value >> at) & 1) as u8);
            }
        };
        push(0, 3); // profile
        push(0, 1); // still picture
        push(1, 1); // reduced still picture header
        push(8, 5); // level
        push(10, 4); // width bits - 1
        push(10, 4); // height bits - 1
        push(1279, 11);
        push(719, 11);
        push(0, 3); // 128x128, filter intra, intra edge
        push(0, 3); // superres, cdef, restoration
        push(0, 1); // high bitdepth
        push(0, 1); // mono
        push(0, 1); // colour description
        push(0, 1); // colour range
        push(0, 2); // chroma sample position
        let bytes: Vec<u8> = bits
            .chunks(8)
            .map(|byte| {
                byte.iter()
                    .enumerate()
                    .fold(0, |value, (at, bit)| value | (bit << (7 - at)))
            })
            .collect();
        assert_eq!(av1_fields(&bytes), Some([0x81, 8, 0x0c, 0]));
    }

    /// A clip of one track: its `side`, its samples' one size and how many
    /// it says there are, where they start, and how many last how long.
    fn forged(side: u16, sizes: (u32, u32), start: u32, times: (u32, u32)) -> Result<Movie> {
        let tables = [
            full(b"stsz", 0, 0, |b| {
                u32_be(b, sizes.0);
                u32_be(b, sizes.1);
            }),
            full(b"stsc", 0, 0, |b| {
                for value in [1, 1, u32::MAX, 1] {
                    u32_be(b, value);
                }
            }),
            full(b"stco", 0, 0, |b| {
                u32_be(b, 1);
                u32_be(b, start);
            }),
        ];
        forged_with(side, &tables.concat(), times)
    }

    /// As [`forged`], its samples placed by the boxes in `tables`.
    fn forged_with(side: u16, tables: &[u8], times: (u32, u32)) -> Result<Movie> {
        let stbl = boxed(b"stbl", |b| {
            b.extend(full(b"stsd", 0, 0, |b| {
                u32_be(b, 1);
                b.extend(boxed(b"avc1", |b| {
                    b.extend([0; 24]);
                    u16_be(b, side);
                    u16_be(b, side);
                    b.extend([0; 50]);
                    b.extend(boxed(b"avcC", |b| b.push(1)));
                }));
            }));
            b.extend_from_slice(tables);
            b.extend(full(b"stts", 0, 0, |b| {
                u32_be(b, 1);
                u32_be(b, times.0);
                u32_be(b, times.1);
            }));
        });
        read(boxed(b"moov", |b| {
            b.extend(boxed(b"trak", |b| {
                b.extend(boxed(b"mdia", |b| {
                    b.extend(full(b"hdlr", 0, 0, |b| {
                        u32_be(b, 0);
                        b.extend_from_slice(b"vide");
                    }));
                    b.extend(boxed(b"minf", |b| b.extend(stbl)));
                }));
            }));
        }))
    }

    /// Numbers a forged file claims are checked before anything is made of
    /// their size.
    #[test]
    fn a_forged_clip_is_refused_before_it_takes_memory() {
        let movie = forged(64, (8, 2), 0, (2, 3000)).expect("a sound one reads");
        assert_eq!((movie.samples.len(), movie.samples[1].at), (2, 8));
        // Billions of samples, of a byte or of none.
        assert!(forged(64, (1, u32::MAX), 0, (1, 3000)).is_err());
        assert!(forged(64, (0, u32::MAX), 0, (1, 3000)).is_err());
        // More durations than samples: only the samples' are read.
        let movie = forged(64, (8, 2), 0, (u32::MAX, 3000)).expect("it reads");
        assert_eq!(movie.samples.len(), 2);
        // Outside the file, too large a picture or none, and days long.
        assert!(forged(64, (8, 2), u32::MAX, (2, 3000)).is_err());
        assert!(forged(u16::MAX, (8, 2), 0, (2, 3000)).is_err());
        assert!(forged(0, (8, 2), 0, (2, 3000)).is_err());
        assert!(forged(64, (8, 2), 0, (2, u32::MAX)).is_err());
    }

    /// Clips that a crash cut, or that aren't BACKCORD's, are refused or
    /// read. See backcord-discord's broken.rs.
    #[test]
    fn broken_data_clips_are_refused_or_read() {
        use crate::broken::{MIB, throw};
        let frame = [
            &[0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x1f, 0x8c][..],
            &[0, 0, 0, 1, 0x68, 0xce, 0x3c, 0x80, 0, 0, 0, 1, 0x65],
            &[7; 60],
        ]
        .concat();
        let base = std::time::Instant::now();
        let taken = Taken {
            codec: Codec::H264,
            width: 64,
            height: 48,
            frames: (0..6)
                .map(|index| super::super::Frame {
                    at: base + std::time::Duration::from_millis(index * 33),
                    rtp: index as u32 * 2970,
                    keyframe: index % 3 == 0,
                    data: Arc::from(frame.as_slice()),
                })
                .collect(),
            audio: Vec::new(),
        };
        let mut clip = vec![];
        write(&taken, &mut clip).expect("a clip");
        throw("clips", vec![clip], 64 * MIB, |data| {
            if let Ok(movie) = read(data.to_vec()) {
                movie.length_ms();
                movie.ms_at(1);
            }
            for codec in [Codec::H264, Codec::H265, Codec::Av1, Codec::Vp8] {
                sample_bytes(codec, data, &mut vec![]);
            }
            av1_fields(data);
            unescape(data);
        });
    }

    /// A clip of a chunk and a keyframe for each picture, and a run for each
    /// chunk, takes a time its size explains.
    #[test]
    fn a_clip_of_many_chunks_reads_at_once() {
        const MANY: u32 = 300_000;
        let table = |kind: &[u8; 4], each: &dyn Fn(&mut Vec<u8>, u32)| {
            full(kind, 0, 0, |b| {
                u32_be(b, MANY);
                (1..=MANY).for_each(|number| each(b, number));
            })
        };
        let stbl = [
            full(b"stsz", 0, 0, |b| {
                u32_be(b, 1);
                u32_be(b, MANY);
            }),
            table(b"stsc", &|b, number| {
                [number, 1, 1]
                    .into_iter()
                    .for_each(|value| u32_be(b, value));
            }),
            table(b"stco", &|b, number| u32_be(b, number)),
            table(b"stss", &|b, number| u32_be(b, number)),
        ]
        .concat();
        let started = std::time::Instant::now();
        let movie = forged_with(64, &stbl, (MANY, 3000)).expect("it reads");
        assert_eq!(movie.samples.len(), MANY as usize);
        assert_eq!(movie.samples[7].at, 8);
        assert!(movie.samples.iter().all(|sample| sample.keyframe));
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(10), "{took:?}");
    }
}
