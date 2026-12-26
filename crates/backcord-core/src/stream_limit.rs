//! What holds a shared screen's quality back now, told from the figures its
//! worker reports anyway: nothing is measured for it.

use crate::voice::{StreamStats, Timing};

/// What limits the quality a shared screen goes out at.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Limit {
    /// Converting and encoding a frame takes the processor all the time
    /// there is until the next.
    Processor,
    /// The same, on the graphics card's encoder.
    GraphicsCard,
    /// The connection carries less than the stream may take.
    Line,
    /// Someone watching doesn't decode the best codec offered, so Discord
    /// chose a lesser one, which shows less at the same bitrate.
    Viewers,
}

/// The share of a frame's time, in hundredths, that making it takes from
/// where the next ones begin to come late.
const BUSY: u64 = 90;

/// What limits the stream now, if anything does. `timings` are the call's
/// tasks, the worker's among them ("stream out: encode").
pub fn limit(stream: &StreamStats, timings: &[Timing]) -> Option<Limit> {
    let turn = |name: &str| {
        timings
            .iter()
            .find(|timing| !timing.timer && timing.name == name)
            // Fewer than a second's say little, as of a picture that rests.
            .filter(|timing| timing.count >= u64::from(stream.fps.max(1)))
            .map_or(0, |timing| timing.total_us / timing.count)
    };
    let (convert, encode) = (turn("stream out: convert"), turn("stream out: encode"));
    let frame = 1_000_000 / u64::from(stream.fps.max(1));
    if (convert + encode) * 100 >= frame * BUSY {
        let on_the_cpu = crate::call_details::encoder(&stream.engine).ends_with("on the CPU");
        return Some(if on_the_cpu || convert > encode {
            Limit::Processor
        } else {
            Limit::GraphicsCard
        });
    }
    if line(stream) {
        return Some(Limit::Line);
    }
    stream.better_codec.then_some(Limit::Viewers)
}

/// Whether the connection keeps the bitrate under the most the stream may
/// take: not while it still climbs from its start, nor while the picture
/// itself needs less than it's given.
fn line(stream: &StreamStats) -> bool {
    let under = |kbps: u32| u64::from(kbps) * 10 < u64::from(stream.cap_kbps) * 9;
    let used = u64::from(stream.sent_kbps) * 10 >= u64::from(stream.target_kbps) * 8;
    let found = stream
        .pacing
        .is_some_and(|pacing| pacing.backed_off || pacing.estimate_kbps.is_some_and(under));
    under(stream.target_kbps) && used && found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::Pacing;

    fn stream() -> StreamStats {
        StreamStats {
            engine: "h264_nvenc".into(),
            codec: "H264".into(),
            fps: 60,
            target_kbps: 9000,
            sent_kbps: 8500,
            cap_kbps: 9000,
            pacing: Some(Pacing::default()),
            ..StreamStats::default()
        }
    }

    fn turns(name: &str, each_us: u64, count: u64) -> Timing {
        Timing {
            name: name.into(),
            count,
            total_us: each_us * count,
            ..Timing::default()
        }
    }

    #[test]
    fn a_stream_at_its_best_has_no_limit() {
        let timings = [
            turns("stream out: convert", 2000, 600),
            turns("stream out: encode", 4000, 600),
        ];
        assert_eq!(limit(&stream(), &timings), None);
        assert_eq!(limit(&StreamStats::default(), &[]), None);
    }

    #[test]
    fn frames_that_take_too_long_say_whose_work_it_is() {
        // 60 a second leaves 16.7 ms each.
        let slow = [
            turns("stream out: convert", 3000, 600),
            turns("stream out: encode", 13_000, 600),
        ];
        assert_eq!(limit(&stream(), &slow), Some(Limit::GraphicsCard));
        let on_cpu = StreamStats {
            engine: "x264".into(),
            ..stream()
        };
        assert_eq!(limit(&on_cpu, &slow), Some(Limit::Processor));
        let converting = [
            turns("stream out: convert", 13_000, 600),
            turns("stream out: encode", 3000, 600),
        ];
        assert_eq!(limit(&stream(), &converting), Some(Limit::Processor));
        let few = [turns("stream out: encode", 40_000, 5)];
        assert_eq!(limit(&stream(), &few), None, "a handful says little");
        let relaxed = StreamStats {
            fps: 30,
            ..stream()
        };
        assert_eq!(limit(&relaxed, &slow), None, "twice the time at 30");
    }

    #[test]
    fn the_line_limits_only_once_it_was_found_to() {
        let climbing = StreamStats {
            target_kbps: 4000,
            sent_kbps: 3900,
            ..stream()
        };
        assert_eq!(limit(&climbing, &[]), None, "still climbing");
        let found = |pacing| StreamStats {
            pacing: Some(pacing),
            ..climbing.clone()
        };
        let backed_off = Pacing {
            backed_off: true,
            ..Pacing::default()
        };
        assert_eq!(limit(&found(backed_off), &[]), Some(Limit::Line));
        let estimated = Pacing {
            estimate_kbps: Some(4000),
            ..Pacing::default()
        };
        assert_eq!(limit(&found(estimated), &[]), Some(Limit::Line));
        let calm = StreamStats {
            sent_kbps: 600,
            ..found(backed_off)
        };
        assert_eq!(limit(&calm, &[]), None, "the picture needs no more");
    }

    #[test]
    fn a_lesser_codec_is_the_viewers() {
        let lesser = StreamStats {
            better_codec: true,
            ..stream()
        };
        assert_eq!(limit(&lesser, &[]), Some(Limit::Viewers));
    }
}
