//! The call's connection in words and lines, as the voice details popout
//! shows it: the pings, the loss, the graph's steps, the privacy code's
//! groups and how a shared screen goes out. No toolkit in it.

use std::fmt::Write;

use crate::voice::{LinkStats, Pacing, SpeakerAudio, StreamStats};

/// The graph's box, and the pings it spans: five minutes of them, as the
/// call keeps.
pub const GRAPH: (f32, f32) = (300.0, 100.0);
pub const SPAN: usize = 60;

/// A ping as people read it: "42 ms".
pub fn milliseconds(ping: u32) -> String {
    format!("{ping} ms")
}

/// The last ping, as the signal's tooltip and the popout say it.
pub fn last_ping(stats: &LinkStats) -> Option<String> {
    stats.pings.last().map(|&ping| milliseconds(ping.into()))
}

/// The share of packets lost, as "1.2%".
pub fn loss(stats: &LinkStats) -> Option<String> {
    stats.loss.map(|loss| format!("{loss:.1}%"))
}

pub fn average(pings: &[u16]) -> Option<u32> {
    let sum: u32 = pings.iter().copied().map(u32::from).sum();
    (!pings.is_empty()).then(|| sum / pings.len() as u32)
}

/// One step of the graph in [`GRAPH`]'s box: from `x0` to `x1` at `y`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
}

/// The pings as steps, the newest at the right edge, and the ping at the
/// top: the smallest 1, 2 or 5 times a power of ten above them all. Each
/// ping holds for the step before it, so even one shows.
pub fn graph(pings: &[u16]) -> (Vec<Step>, u32) {
    let highest = pings.iter().copied().max().map_or(0, u32::from);
    let top = [1, 2, 5]
        .into_iter()
        .flat_map(|step| (1..6).map(move |power| step * 10u32.pow(power)))
        .filter(|&top| top >= highest)
        .min()
        .unwrap_or(highest);
    let step = GRAPH.0 / SPAN as f32;
    let y = |ping: u16| GRAPH.1 - f32::from(ping) / top as f32 * GRAPH.1;
    let first = SPAN.saturating_sub(pings.len());
    let steps = pings
        .iter()
        .rev()
        .take(SPAN)
        .rev()
        .enumerate()
        .map(|(index, &ping)| {
            let x1 = (first + index + 1) as f32 * step;
            Step {
                x0: x1 - step,
                x1,
                y: y(ping),
            }
        })
        .collect();
    (steps, top)
}

/// A privacy code in the groups of five digits it's read in.
pub fn groups(code: &str) -> Vec<String> {
    code.as_bytes()
        .chunks(5)
        .map(|group| String::from_utf8_lossy(group).into_owned())
        .collect()
}

/// Where the stream's encoder runs, by its name: "h264_nvenc" is NVENC on
/// the GPU, "h264_amf" AMD's AMF, "hevc_vaapi (renderD128, radeonsi)"
/// VA-API through Mesa's radeonsi driver, "x264" on the CPU.
pub fn encoder(engine: &str) -> String {
    let (name, place) = engine.split_once(' ').unwrap_or((engine, ""));
    let driver = place
        .trim_matches(['(', ')'])
        .rsplit(", ")
        .next()
        .filter(|driver| !driver.is_empty());
    match name.rsplit_once('_') {
        Some((_, "nvenc")) => "NVENC on the GPU".to_owned(),
        Some((_, "amf")) => "AMF on the GPU".to_owned(),
        Some((_, "vaapi")) => match driver {
            Some(driver) => format!("VA-API on the GPU ({driver})"),
            None => "VA-API on the GPU".to_owned(),
        },
        _ => format!("{name} on the CPU"),
    }
}

/// Where a camera or stream coming in is decoded, by its decoder's name:
/// "Media Foundation H264" is the graphics card's, through Windows, and so
/// is "Direct3D 11 AV1", through FFmpeg; the others run on the CPU.
pub fn decoder(engine: &str) -> String {
    let on_card = ["Media Foundation", "Direct3D 11"];
    let place = if on_card.iter().any(|name| engine.starts_with(name)) {
        "GPU"
    } else {
        "CPU"
    };
    format!("{engine} on the {place}")
}

/// A bitrate as people read it: "3.8 Mbit/s", or "800 kbit/s" below one.
pub fn rate(kbps: u32) -> String {
    if kbps >= 1000 {
        format!("{:.1} Mbit/s", f64::from(kbps) / 1000.0)
    } else {
        format!("{kbps} kbit/s")
    }
}

/// A camera or stream coming in: "1280×720 at 30 fps, 2.1 Mbit/s".
pub fn incoming(video: &crate::voice::IncomingVideo) -> String {
    format!(
        "{}×{} at {} fps, {}",
        video.width,
        video.height,
        video.fps,
        rate(video.kbps)
    )
}

/// Everything measured of a camera or stream coming in, as the Incoming
/// tab lists it under the video's heading.
pub fn incoming_lines(video: &crate::voice::IncomingVideo) -> Vec<Line> {
    let mut lines = Vec::new();
    let inbound = video.inbound.as_ref();
    if let Some(codec) = inbound
        .map(|inbound| &inbound.codec)
        .filter(|codec| !codec.is_empty())
    {
        lines.push(("Codec:", codec.clone()));
    }
    if let Some(decoded) = &video.decoded
        && !decoded.decoder.is_empty()
    {
        lines.push(("Decoder:", decoder(&decoded.decoder)));
    }
    lines.push(("Resolution:", format!("{}×{}", video.width, video.height)));
    lines.push(("Decoded:", format!("{} fps", video.fps)));
    if let Some(decoded) = &video.decoded {
        lines.extend([
            ("Shown:", format!("{} fps", decoded.shown_fps)),
            (
                "Freezes:",
                format!("{} ({} ms)", decoded.freezes, decoded.freeze_ms),
            ),
            ("Decode errors:", decoded.errors.to_string()),
        ]);
    }
    lines.push(("Video bitrate:", rate(video.kbps)));
    let Some(inbound) = inbound else {
        return lines;
    };
    let share = |part: u64, whole: u64| {
        if whole == 0 {
            String::new()
        } else {
            format!(" ({:.1}%)", part as f64 * 100.0 / whole as f64)
        }
    };
    lines.extend([
        ("Received:", rate(inbound.kbps)),
        ("Packets received:", inbound.packets.to_string()),
        ("Bytes received:", bytes(inbound.bytes)),
        (
            "Packets lost:",
            format!(
                "{}{}",
                inbound.lost,
                share(inbound.lost, inbound.packets + inbound.lost)
            ),
        ),
        ("Packets recovered (RTX):", inbound.recovered.to_string()),
        ("Jitter:", milliseconds(inbound.jitter_ms)),
        ("Longest gap between packets:", milliseconds(inbound.gap_ms)),
        ("Frames received:", inbound.frames.to_string()),
        ("Keyframes received:", inbound.keyframes.to_string()),
        ("Frames dropped:", inbound.dropped.to_string()),
        ("Undecryptable frames:", inbound.undecryptable.to_string()),
        ("Keyframe requests sent (PLI):", inbound.plis.to_string()),
        (
            "NACKs sent:",
            format!("{} ({} packets)", inbound.nacks, inbound.nacked),
        ),
    ]);
    lines
}

/// The stream's size and frame rate: "1920×1080 at 60 fps".
pub fn picture(stream: &StreamStats) -> String {
    format!("{}×{} at {} fps", stream.width, stream.height, stream.fps)
}

/// A label and its value, as a row of the details shows them and the
/// copied stats list them.
pub type Line = (&'static str, String);

/// Packets lost out of 256, as a receiver report counts them, as "1.2%".
fn lost_share(lost: u8) -> String {
    format!("{:.1}%", f32::from(lost) * 100.0 / 256.0)
}

/// What the whole call sends and receives, once measured.
pub fn totals(stats: &LinkStats) -> Vec<Line> {
    let mut lines = Vec::new();
    if let Some(sent) = stats.sent_kbps {
        lines.push(("Total sent:", rate(sent)));
    }
    if let Some(received) = stats.received_kbps {
        lines.push(("Total received:", rate(received)));
    }
    lines
}

/// How the shared screen goes out, as the Stream tab lists it.
pub fn stream(stream: &StreamStats) -> Vec<Line> {
    vec![
        ("Encoder:", encoder(&stream.engine)),
        ("Codec:", stream.codec.clone()),
        ("Resolution:", picture(stream)),
        ("Sending:", rate(stream.sent_kbps)),
        ("Aiming for:", rate(stream.target_kbps)),
        (
            "Keyframes viewers asked for:",
            stream.keyframe_requests.to_string(),
        ),
        ("Packets resent:", stream.resent.to_string()),
    ]
}

/// How a camera's or a stream's uplink does, as the Bandwidth tab lists it:
/// what the encoder is told and makes (a stream's worker says both; a
/// camera's encoder is told the controller's target), and what the
/// controller measured, as far as it has.
pub fn bandwidth(pacing: Option<&Pacing>, encoder: Option<&StreamStats>) -> Vec<Line> {
    let mut lines = Vec::new();
    match (encoder, pacing) {
        (Some(stream), _) => {
            lines.push(("Encoder target:", rate(stream.target_kbps)));
            lines.push(("Encoder output:", rate(stream.sent_kbps)));
        }
        (None, Some(pacing)) => lines.push(("Encoder target:", rate(pacing.target_kbps))),
        (None, None) => {}
    }
    let Some(pacing) = pacing else {
        return lines;
    };
    if let Some(sending) = pacing.sending_kbps {
        lines.push(("Sent, with resends:", rate(sending)));
    }
    if let Some(received) = pacing.received_kbps {
        lines.push(("Server received:", rate(received)));
    }
    if let Some(estimate) = pacing.estimate_kbps {
        lines.push(("Server estimate (REMB):", rate(estimate)));
    }
    if let Some(lost) = pacing.lost {
        lines.push(("Loss in the last report:", lost_share(lost)));
    }
    if let Some(trip) = pacing.round_trip_ms {
        lines.push(("Round trip:", milliseconds(trip)));
    }
    if let Some(lowest) = pacing.lowest_ms {
        lines.push(("Lowest round trip:", milliseconds(lowest)));
    }
    lines
}

/// The packets lost of those expected, as "3 (0.2%)".
fn lost_of(speaker: &SpeakerAudio) -> String {
    let expected = speaker.received.saturating_sub(speaker.duplicates) + speaker.lost;
    if expected == 0 {
        return "0".to_owned();
    }
    format!(
        "{} ({:.1}%)",
        speaker.lost,
        speaker.lost as f64 * 100.0 / expected as f64
    )
}

/// One speaker's audio, line by line, as the copied stats list it.
pub fn speaker(speaker: &SpeakerAudio) -> Vec<Line> {
    vec![
        ("Packets received:", speaker.received.to_string()),
        ("Packets lost:", lost_of(speaker)),
        ("Too late to play:", speaker.late.to_string()),
        ("Duplicates:", speaker.duplicates.to_string()),
        ("Bytes received:", bytes(speaker.bytes)),
        ("Buffered:", milliseconds(speaker.buffered_ms)),
        ("Buffer target:", milliseconds(speaker.cushion_ms)),
        ("Rebuffers:", speaker.rebuffers.to_string()),
        (
            "Level:",
            speaker
                .level
                .map_or_else(|| "–".to_owned(), |level| format!("{level} dBFS")),
        ),
        ("Frames concealed:", speaker.concealed.to_string()),
        ("Recovered by FEC:", speaker.recovered.to_string()),
        ("Bitrate:", rate(speaker.kbps)),
    ]
}

/// A count of bytes as people read it: "812 B", "4.2 kB", "13.0 MB".
pub fn bytes(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{:.1} kB", bytes as f64 / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.2} GB", bytes as f64 / 1e9),
    }
}

/// Yes or no, as the debug panel says it.
fn yes(on: bool) -> String {
    if on { "Yes" } else { "No" }.to_owned()
}

/// On or off, as the debug panel says it.
fn on(on: bool) -> String {
    if on { "On" } else { "Off" }.to_owned()
}

/// The sections of what the call measures, from its stats (`read`), what
/// this process sent and received since joining (`since`), its rates over
/// the last second, and the sound system's glitches where it counts them.
#[cfg(feature = "discord")]
pub fn sections(
    read: &backcord_discord::call_stats::Stats,
    since: backcord_discord::traffic::Totals,
    rates: Option<backcord_discord::traffic::Rates>,
    (glitches, udp): (Option<Pair>, Option<Pair>),
) -> Vec<crate::voice::Section> {
    use crate::voice::{Place, Section};
    let transport = &read.transport;
    let mut lines = vec![("Protocol:", "UDP".to_owned())];
    if let Some(local) = &transport.local {
        lines.push(("Local address:", local.clone()));
    }
    if let Some(external) = &transport.external {
        lines.push(("Address the server sees:", external.clone()));
    }
    if !transport.mode.is_empty() {
        lines.push(("Transport encryption:", transport.mode.clone()));
    }
    lines.push(("Audio codec:", "Opus".to_owned()));
    if transport.ssrc != 0 {
        lines.push(("Audio SSRC:", transport.ssrc.to_string()));
    }
    let mut sections = vec![Section {
        title: "Transport",
        place: Place::Overview,
        lines,
    }];
    let mut network = Vec::new();
    if let Some(rates) = rates {
        network.push(("Packets out:", format!("{}/s", rates.sent_packets)));
        network.push(("Packets in:", format!("{}/s", rates.received_packets)));
    }
    network.push(("Packets sent:", since.sent_packets.to_string()));
    network.push(("Packets received:", since.received_packets.to_string()));
    network.push(("Bytes sent:", bytes(since.sent)));
    network.push(("Bytes received:", bytes(since.received)));
    network.push((
        "RTCP packets received:",
        transport.rtcp_received.to_string(),
    ));
    if let Some(report) = transport.last_report {
        network.push((
            "Last receiver report:",
            format!("{} ms ago", report.elapsed().as_millis()),
        ));
    }
    sections.push(Section {
        title: "Network",
        place: Place::Overview,
        lines: network,
    });
    let mut failures = vec![
        (
            "Undecryptable packets:",
            transport.undecryptable.to_string(),
        ),
        ("Audio DAVE dropped:", transport.dave_dropped.to_string()),
        ("Send errors:", since.send_errors.to_string()),
        ("Sends refused, buffers full:", since.send_full.to_string()),
        ("Receive errors:", since.receive_errors.to_string()),
    ];
    if let Some((errors, ports)) = udp {
        failures.push(("UDP dropped on receipt (whole system):", errors.to_string()));
        failures.push(("UDP to closed ports (whole system):", ports.to_string()));
    }
    if let Some((underruns, overruns)) = glitches {
        failures.push(("Speaker underruns:", underruns.to_string()));
        failures.push(("Microphone overruns:", overruns.to_string()));
    }
    sections.push(Section {
        title: "Failures",
        place: Place::Overview,
        lines: failures,
    });
    let microphone = &read.microphone;
    sections.push(Section {
        title: "Audio out",
        place: Place::AudioOut,
        lines: vec![
            ("Codec:", "Opus".to_owned()),
            ("Encoder bitrate:", rate(microphone.bitrate)),
            ("Sending:", rate(microphone.kbps)),
            ("Packets sent:", microphone.packets.to_string()),
            ("Bytes sent:", bytes(microphone.bytes)),
            ("Speaking:", yes(microphone.speaking)),
            ("Studio mode:", on(microphone.studio)),
            ("Forward error correction:", on(microphone.fec)),
        ],
    });
    if let Some(camera) = &read.camera_out {
        let mut lines = vec![("Codec:", camera.codec.clone())];
        if !camera.engine.is_empty() {
            lines.push(("Encoder:", encoder(&camera.engine)));
        }
        lines.extend([
            (
                "Resolution:",
                format!("{}×{} at {} fps", camera.width, camera.height, camera.fps),
            ),
            ("Sending:", rate(camera.kbps)),
            ("Frames encoded:", camera.encoded.to_string()),
            ("Frames dropped:", camera.dropped.to_string()),
            ("Frames sent:", camera.sent.to_string()),
            ("Keyframes sent:", camera.keyframes.to_string()),
            (
                "Keyframe requests (PLI/FIR):",
                camera.keyframe_requests.to_string(),
            ),
            ("NACKs received:", camera.nacks.to_string()),
            ("Packets resent:", camera.resent.to_string()),
        ]);
        sections.push(Section {
            title: "Video out",
            place: Place::VideoOut,
            lines,
        });
    }
    let dave = &read.dave;
    let mut lines = vec![(
        "Protocol version:",
        if dave.version == 0 {
            "Off".to_owned()
        } else {
            dave.version.to_string()
        },
    )];
    if dave.version != 0 {
        lines.push(("Group ready:", yes(dave.ready)));
        if dave.holding {
            lines.push(("Waiting for a new group:", yes(true)));
        }
        if !dave.strangers.is_empty() {
            let strangers: Vec<String> = dave.strangers.iter().map(u64::to_string).collect();
            lines.push(("In the group, not in the call:", strangers.join(", ")));
        }
        if let Some(epoch) = dave.epoch {
            lines.push(("Epoch:", epoch.to_string()));
        }
        lines.extend([
            ("People in the group:", dave.members.to_string()),
            ("Encrypt failures:", dave.encrypt_failures.to_string()),
            (
                "Audio decrypt failures:",
                dave.audio_decrypt_failures.to_string(),
            ),
            (
                "Video decrypt failures:",
                dave.video_decrypt_failures.to_string(),
            ),
        ]);
    }
    sections.push(Section {
        title: "End-to-end encryption",
        place: Place::Encryption,
        lines,
    });
    sections
}

/// Two counts that go together, as the sound system's underruns and
/// overruns, or the system's UDP datagrams dropped and to closed ports.
pub type Pair = (u64, u64);

/// A level's smoothed RMS and peak, in dBFS.
pub type Level = (f32, f32);

/// What the microphone and speakers are set to, which the window knows:
/// the devices' names, the noise suppressor, the echo canceller, Windows'
/// microphone effects, and whether the voice gate hears speech now.
pub fn audio_setup(
    microphone: &str,
    speaker: &str,
    noise: &'static str,
    echo: u8,
    windows_effects: bool,
    voice_detected: bool,
    (input, sent): (Option<Level>, Option<Level>),
) -> crate::voice::Section {
    let echo = match echo {
        0 => "Off",
        1 => "Echo canceller",
        _ => "Echo canceller and leftover turned down",
    };
    let level = |(rms, peak): (f32, f32)| format!("{rms:.1} dBFS (peak {peak:.1})");
    let mut lines = vec![
        ("Microphone:", microphone.to_owned()),
        ("Speakers:", speaker.to_owned()),
        ("Sample rate:", "48000 Hz".to_owned()),
        ("Noise suppression:", noise.to_owned()),
        ("Echo cancellation:", echo.to_owned()),
        ("Windows effects:", on(windows_effects)),
        ("Voice detected:", yes(voice_detected)),
    ];
    if let Some(input) = input {
        lines.push(("Input level:", level(input)));
    }
    if let Some(sent) = sent {
        lines.push(("Sent level:", level(sent)));
    }
    crate::voice::Section {
        title: "Audio devices",
        place: crate::voice::Place::AudioOut,
        lines,
    }
}

/// Each sound stream's device health, a section for the Audio tab, or none
/// where the sound system doesn't say.
pub fn device_health(
    streams: &[(&'static str, crate::audio_io::Health)],
) -> Option<crate::voice::Section> {
    let mut lines = Vec::new();
    for (name, health) in streams {
        let kind = if health.output {
            "Playback:"
        } else {
            "Capture:"
        };
        let mut said = format!(
            "{name} · {} Hz · buffer {} ms · latency {} ms · opened {}×",
            health.rate, health.buffer_ms, health.latency_ms, health.opens
        );
        if let Some(first) = health.first_ms {
            let _ = write!(said, " · first sound after {first} ms");
        }
        lines.push((kind, said));
    }
    (!lines.is_empty()).then_some(crate::voice::Section {
        title: "Device health",
        place: crate::voice::Place::AudioOut,
        lines,
    })
}

/// A timing as one compact row: "512 · 0.3 ms · 4.1 ms · 0 slow", then
/// "· p50 0.2 ms · p95 1.0 ms" where its percentiles are kept.
pub fn timing(task: &crate::voice::Timing) -> String {
    let ms = |us: u64| format!("{:.1} ms", us as f64 / 1000.0);
    let mut said = format!(
        "{} · {} · {} · {} slow",
        task.count,
        ms(task.total_us / task.count.max(1)),
        ms(task.max_us),
        task.slow
    );
    if let (Some(p50), Some(p95)) = (task.p50_us, task.p95_us) {
        let _ = write!(said, " · p50 {} · p95 {}", ms(p50), ms(p95));
    }
    said
}

/// The stages a picture goes through to leave, as timed: the camera's, or
/// this account's stream's, in its worker, by their names' `prefix`
/// ("camera: ", "stream out: "), each with the prefix taken off.
pub fn stages(timings: &[crate::voice::Timing], prefix: &str) -> Vec<(String, String)> {
    timings
        .iter()
        .filter(|task| !task.timer)
        .filter_map(|task| {
            let stage = task.name.strip_prefix(prefix)?;
            Some((stage.to_owned(), timing(task)))
        })
        .collect()
}

/// Everything the details show, every tab, as plain text for the
/// clipboard, with each person's name as `name` gives it for a Discord
/// user id.
pub fn dump(
    stats: &LinkStats,
    extra: &[crate::voice::Section],
    name: impl Fn(&str) -> String,
) -> String {
    let mut text = String::new();
    let mut section = |title: &str, lines: &[Line]| {
        if lines.is_empty() {
            return;
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(title);
        text.push('\n');
        for (label, value) in lines {
            let _ = writeln!(text, "  {label} {value}");
        }
    };
    let mut connection = vec![(
        "Average ping:",
        average(&stats.pings).map_or_else(|| "Unknown".to_owned(), milliseconds),
    )];
    if let Some(ping) = last_ping(stats) {
        connection.push(("Last ping:", ping));
    }
    if let Some(loss) = loss(stats) {
        connection.push(("Outbound packet loss rate:", loss));
    }
    connection.extend(totals(stats));
    if let Some(server) = &stats.server {
        connection.push(("Voice server:", server.clone()));
    }
    if !stats.pings.is_empty() {
        let pings: Vec<String> = stats.pings.iter().map(u16::to_string).collect();
        connection.push(("Pings (ms, oldest first):", pings.join(" ")));
    }
    section("Connection", &connection);
    if let Some(code) = stats
        .privacy_code
        .as_deref()
        .filter(|code| !code.is_empty())
    {
        section(
            "Privacy",
            &[("Voice privacy code:", groups(code).join(" "))],
        );
    }
    if let Some(shared) = &stats.stream {
        section("Stream", &stream(shared));
    }
    if let Some(camera) = &stats.camera {
        section("Bandwidth: camera", &bandwidth(Some(camera), None));
    }
    if let Some(shared) = &stats.stream {
        section(
            "Bandwidth: stream",
            &bandwidth(shared.pacing.as_ref(), Some(shared)),
        );
    }
    let incoming: Vec<Line> = stats
        .incoming
        .iter()
        .map(|video| {
            let what = if video.stream { "stream:" } else { "camera:" };
            (
                what,
                format!("{} · {}", name(&video.user), self::incoming(video)),
            )
        })
        .collect();
    section("Incoming", &incoming);
    for video in &stats.incoming {
        let what = if video.stream { "stream" } else { "camera" };
        section(
            &format!("Incoming {what}: {}", name(&video.user)),
            &incoming_lines(video),
        );
    }
    for heard in &stats.speakers {
        section(&format!("Audio: {}", name(&heard.user)), &speaker(heard));
    }
    for part in stats.sections.iter().chain(extra) {
        section(part.title, &part.lines);
    }
    if !stats.timings.is_empty() {
        text.push_str("\nEngine (count · mean · max · slow)\n");
        for task in &stats.timings {
            let kind = if task.timer { "late" } else { "turn" };
            let _ = writeln!(text, "  {} ({kind}): {}", task.name, timing(task));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphs_the_pings_up_to_a_round_top() {
        assert_eq!(graph(&[]), (Vec::new(), 10));
        let (steps, top) = graph(&[40, 80]);
        assert_eq!(top, 100);
        let rounded: Vec<_> = steps
            .iter()
            .map(|step| (step.x0.round(), step.x1.round(), step.y.round()))
            .collect();
        assert_eq!(rounded, [(290.0, 295.0, 60.0), (295.0, 300.0, 20.0)]);
        assert_eq!(graph(&[260]).1, 500);
        assert_eq!(graph(&[1500]).1, 2000);
    }

    #[test]
    fn says_where_the_stream_is_encoded() {
        assert_eq!(encoder("h264_nvenc"), "NVENC on the GPU");
        assert_eq!(encoder("av1_amf"), "AMF on the GPU");
        assert_eq!(
            encoder("hevc_vaapi (renderD128, radeonsi)"),
            "VA-API on the GPU (radeonsi)"
        );
        assert_eq!(encoder("x264"), "x264 on the CPU");
        assert_eq!(decoder("dav1d"), "dav1d on the CPU");
        assert_eq!(
            decoder("Media Foundation H264"),
            "Media Foundation H264 on the GPU"
        );
        assert_eq!(decoder("Direct3D 11 AV1"), "Direct3D 11 AV1 on the GPU");
        assert_eq!(rate(3812), "3.8 Mbit/s");
        assert_eq!(rate(800), "800 kbit/s");
    }

    fn stats() -> LinkStats {
        LinkStats {
            pings: vec![40, 80],
            loss: Some(1.5),
            privacy_code: Some("123456789012345678901234567890".into()),
            peers: vec![],
            stream: Some(StreamStats {
                engine: "h264_nvenc".into(),
                codec: "H264".into(),
                width: 1920,
                height: 1080,
                fps: 60,
                target_kbps: 4000,
                sent_kbps: 3812,
                keyframe_requests: 2,
                resent: 5,
                pacing: Some(Pacing {
                    target_kbps: 4000,
                    sending_kbps: Some(3900),
                    received_kbps: Some(3700),
                    estimate_kbps: Some(6000),
                    lost: Some(3),
                    round_trip_ms: Some(48),
                    lowest_ms: Some(40),
                    ..Default::default()
                }),
                privacy_code: None,
                ..Default::default()
            }),
            incoming: vec![crate::voice::IncomingVideo {
                user: "8".into(),
                stream: false,
                width: 1280,
                height: 720,
                fps: 30,
                kbps: 2100,
                decoded: Some(crate::voice::Decoded {
                    decoder: "FFmpeg H264".into(),
                    shown_fps: 24,
                    errors: 1,
                    freezes: 2,
                    freeze_ms: 650,
                }),
                inbound: Some(backcord_discord::inbound::InboundStats {
                    codec: "H264".into(),
                    packets: 990,
                    lost: 10,
                    jitter_ms: 4,
                    gap_ms: 180,
                    nacks: 3,
                    nacked: 12,
                    ..Default::default()
                }),
            }],
            server: Some("c-mxp06-1a2b3c4d.discord.media:443".into()),
            sent_kbps: Some(4200),
            received_kbps: Some(2300),
            camera: Some(Pacing {
                target_kbps: 900,
                ..Pacing::default()
            }),
            speakers: vec![SpeakerAudio {
                user: "8".into(),
                received: 998,
                lost: 2,
                late: 1,
                duplicates: 0,
                cushion_ms: 60,
                concealed: 7,
                recovered: 2,
                kbps: 40,
                bytes: 120_000,
                buffered_ms: 40,
                rebuffers: 3,
                level: Some(-24),
            }],
            sections: vec![crate::voice::Section {
                title: "Transport",
                place: crate::voice::Place::Overview,
                lines: vec![("Protocol:", "UDP".to_owned())],
            }],
            timings: vec![crate::voice::Timing {
                name: "20 ms audio tick".into(),
                timer: true,
                count: 500,
                total_us: 200_000,
                max_us: 3_000,
                slow: 0,
                ..Default::default()
            }],
        }
    }

    #[test]
    fn says_everything_measured_of_a_video_coming_in() {
        let video = &stats().incoming[0];
        let lines = incoming_lines(video);
        for line in [
            ("Codec:", "H264"),
            ("Decoder:", "FFmpeg H264 on the CPU"),
            ("Shown:", "24 fps"),
            ("Freezes:", "2 (650 ms)"),
            ("Packets lost:", "10 (1.0%)"),
            ("Jitter:", "4 ms"),
            ("Longest gap between packets:", "180 ms"),
            ("NACKs sent:", "3 (12 packets)"),
        ] {
            assert!(lines.contains(&(line.0, line.1.to_owned())), "{line:?}");
        }
        // Nothing measured, nothing said but its size and rates.
        let bare = crate::voice::IncomingVideo {
            decoded: None,
            inbound: None,
            ..video.clone()
        };
        let labels: Vec<_> = incoming_lines(&bare)
            .into_iter()
            .map(|(label, _)| label)
            .collect();
        assert_eq!(labels, ["Resolution:", "Decoded:", "Video bitrate:"]);
    }

    #[test]
    fn says_each_devices_health() {
        assert_eq!(device_health(&[]), None);
        let health = crate::audio_io::Health {
            output: true,
            opens: 2,
            rate: 48_000,
            buffer_ms: 40,
            latency_ms: 10,
            first_ms: Some(12),
        };
        let section = device_health(&[("Discord voice", health)]).expect("one stream");
        assert_eq!(
            section.lines,
            [(
                "Playback:",
                "Discord voice · 48000 Hz · buffer 40 ms · latency 10 ms · opened 2× · first sound after 12 ms"
                    .to_owned()
            )]
        );
    }

    #[test]
    fn says_bytes_and_timings_compactly() {
        assert_eq!(bytes(812), "812 B");
        assert_eq!(bytes(4_200), "4.2 kB");
        assert_eq!(bytes(13_000_000), "13.0 MB");
        assert_eq!(
            timing(&stats().timings[0]),
            "500 · 0.4 ms · 3.0 ms · 0 slow"
        );
        let glass = crate::voice::Timing {
            name: "camera: picture to sent".into(),
            count: 30,
            total_us: 300_000,
            max_us: 25_000,
            p50_us: Some(9_000),
            p95_us: Some(20_000),
            ..Default::default()
        };
        assert_eq!(
            timing(&glass),
            "30 · 10.0 ms · 25.0 ms · 0 slow · p50 9.0 ms · p95 20.0 ms"
        );
        let timings = [glass, stats().timings[0].clone()];
        let camera = stages(&timings, "camera: ");
        assert_eq!(camera.len(), 1);
        assert_eq!(camera[0].0, "picture to sent");
        assert!(stages(&timings, "stream out: ").is_empty());
    }

    #[test]
    #[cfg(feature = "discord")]
    fn sections_say_only_what_was_measured() {
        use backcord_discord::call_stats::{CameraOutStats, DaveStats, Stats, TransportStats};
        let mut read = Stats {
            transport: TransportStats {
                local: Some("0.0.0.0:50000".into()),
                external: Some("203.0.113.7:50000".into()),
                mode: "aead_aes256_gcm_rtpsize".into(),
                ssrc: 42,
                rtcp_received: 9,
                last_report: None,
                undecryptable: 1,
                dave_dropped: 2,
            },
            ..Stats::default()
        };
        let since = backcord_discord::traffic::Totals {
            sent: 2_000,
            received: 3_000,
            sent_packets: 20,
            received_packets: 30,
            ..Default::default()
        };
        let first = sections(&read, since, None, (None, None));
        let titles: Vec<_> = first.iter().map(|section| section.title).collect();
        assert_eq!(
            titles,
            [
                "Transport",
                "Network",
                "Failures",
                "Audio out",
                "End-to-end encryption"
            ],
            "no camera, no video out"
        );
        let all: Vec<_> = first.iter().flat_map(|section| &section.lines).collect();
        assert!(all.contains(&&(
            "Transport encryption:",
            "aead_aes256_gcm_rtpsize".to_owned()
        )));
        assert!(all.contains(&&("Audio SSRC:", "42".to_owned())));
        assert!(all.contains(&&("Bytes received:", "3.0 kB".to_owned())));
        assert!(all.contains(&&("Protocol version:", "Off".to_owned())));
        // Unmeasured, unsaid: no rates yet, no report yet, no glitch count.
        for absent in [
            "Packets out:",
            "Last receiver report:",
            "Speaker underruns:",
            "Epoch:",
            "UDP dropped on receipt (whole system):",
        ] {
            assert!(all.iter().all(|(label, _)| *label != absent), "{absent}");
        }
        read.camera_out = Some(CameraOutStats {
            codec: "H264".into(),
            engine: "x264".into(),
            width: 1280,
            height: 720,
            fps: 30,
            ..CameraOutStats::default()
        });
        read.dave = DaveStats {
            version: 1,
            ready: true,
            epoch: Some(4),
            members: 3,
            ..DaveStats::default()
        };
        let second = sections(&read, since, None, (Some((1, 2)), Some((3, 4))));
        let video = second
            .iter()
            .find(|section| section.title == "Video out")
            .expect("video out");
        assert!(
            video
                .lines
                .contains(&("Encoder:", "x264 on the CPU".to_owned()))
        );
        let all: Vec<_> = second.iter().flat_map(|section| &section.lines).collect();
        assert!(all.contains(&&("Epoch:", "4".to_owned())));
        assert!(all.contains(&&("Speaker underruns:", "1".to_owned())));
        assert!(all.contains(&&("UDP to closed ports (whole system):", "4".to_owned())));
    }

    #[test]
    fn says_how_the_uplink_does() {
        let stats = stats();
        let stream = stats.stream.as_ref().expect("streaming");
        let lines = bandwidth(stream.pacing.as_ref(), Some(stream));
        assert_eq!(lines[0], ("Encoder target:", "4.0 Mbit/s".to_owned()));
        assert_eq!(lines[1], ("Encoder output:", "3.8 Mbit/s".to_owned()));
        assert!(lines.contains(&("Server estimate (REMB):", "6.0 Mbit/s".to_owned())));
        assert!(lines.contains(&("Loss in the last report:", "1.2%".to_owned())));
        assert!(lines.contains(&("Lowest round trip:", "40 ms".to_owned())));
        // A camera's controller has measured nothing yet: its target alone.
        assert_eq!(
            bandwidth(stats.camera.as_ref(), None),
            [("Encoder target:", "900 kbit/s".to_owned())]
        );
        assert_eq!(
            totals(&stats),
            [
                ("Total sent:", "4.2 Mbit/s".to_owned()),
                ("Total received:", "2.3 Mbit/s".to_owned())
            ]
        );
    }

    #[test]
    fn says_how_each_speaker_comes_in() {
        let stats = stats();
        let heard = &stats.speakers[0];
        assert!(speaker(heard).contains(&("Packets lost:", "2 (0.2%)".to_owned())));
        assert_eq!(lost_of(&SpeakerAudio::default()), "0");
    }

    #[test]
    fn the_copied_stats_have_every_tab() {
        let extra = [audio_setup(
            "Mic",
            "Speakers",
            "DeepFilterNet",
            2,
            false,
            true,
            (Some((-32.04, -20.0)), None),
        )];
        let text = dump(&stats(), &extra, |user| format!("user {user}"));
        for words in [
            "Connection\n",
            "  Average ping: 60 ms\n",
            "  Total sent: 4.2 Mbit/s\n",
            "  Voice server: c-mxp06-1a2b3c4d.discord.media:443\n",
            "  Pings (ms, oldest first): 40 80\n",
            "Privacy\n  Voice privacy code: 12345 67890",
            "Stream\n  Encoder: NVENC on the GPU\n",
            "Bandwidth: camera\n  Encoder target: 900 kbit/s\n",
            "Bandwidth: stream\n",
            "Incoming\n  camera: user 8 · 1280×720 at 30 fps, 2.1 Mbit/s\n",
            "Audio: user 8\n  Packets received: 998\n",
            "  Buffer target: 60 ms\n",
            "Transport\n  Protocol: UDP\n",
            "Audio devices\n  Microphone: Mic\n",
            "  Input level: -32.0 dBFS (peak -20.0)\n",
            "Engine (count · mean · max · slow)\n  20 ms audio tick (late): 500 · 0.4 ms · 3.0 ms · 0 slow\n",
        ] {
            assert!(text.contains(words), "{words:?} in {text}");
        }
        let empty = dump(&LinkStats::default(), &[], str::to_owned);
        assert_eq!(empty, "Connection\n  Average ping: Unknown\n");
    }

    #[test]
    fn reads_the_code_in_groups_of_five() {
        let groups = groups("123456789012345678901234567890");
        assert_eq!(groups.len(), 6);
        assert_eq!(groups[1], "67890");
        assert_eq!(average(&[10, 20, 31]), Some(20));
        assert_eq!(average(&[]), None);
    }
}
