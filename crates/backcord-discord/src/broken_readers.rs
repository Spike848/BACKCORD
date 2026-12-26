//! Broken data for this crate's readers that can be reached from outside
//! their modules: calls' packets and Discord's settings. The others' tests
//! are beside them, named `broken_data_...` too. See broken.rs.

use std::time::{Duration, Instant};

use base64::Engine as _;

use crate::{
    broken::{MIB, throw},
    dave::Dave,
    rtp::{self, Assembler, Codec, History, Packetizer, Reorder, Transport},
    transport_cc,
};

const CODECS: [Codec; 4] = [Codec::Vp8, Codec::H264, Codec::H265, Codec::Av1];

/// A keyframe of each codec, large enough to be cut into several packets.
fn frame(codec: Codec) -> Vec<u8> {
    let body = [0x5a; 3000];
    match codec {
        Codec::Vp8 => [&[0x10, 2, 0, 0x9d, 1, 0x2a][..], &body].concat(),
        Codec::H264 => [
            &[
                0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3, 0, 0, 0, 1, 0x65,
            ][..],
            &body,
        ]
        .concat(),
        Codec::H265 => {
            let mut frame = Vec::new();
            for kind in [32, 33, 34, 19] {
                frame.extend([0, 0, 0, 1, kind << 1, 1, 7]);
            }
            frame.extend(body);
            frame
        }
        // A sequence header with its size, then a frame without one.
        Codec::Av1 => [&[0x0a, 3, 1, 2, 3, 0x30][..], &body].concat(),
    }
}

/// Packets of every codec, and one with each kind of extension.
fn packets() -> Vec<Vec<u8>> {
    let mut packets: Vec<Vec<u8>> = CODECS
        .into_iter()
        .flat_map(|codec| Packetizer::new(1, codec).packets(&frame(codec), 9000, true))
        .collect();
    packets.push(rtp::opus_packet(1, 2, 960, true, &[0xf8, 0xff, 0xfe]));
    let mut long = vec![0xb2, 0x80 | 103, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1];
    long.extend([0; 8]);
    long.extend([0x10, 0, 0, 2, 13, 1, 5, 5, 2, 0, 1, 0, 0x65, 9, 9, 2]);
    packets.push(long);
    packets
}

#[test]
fn broken_data_packets_leave_the_pictures_whole() {
    let started = Instant::now();
    let mut assemblers = CODECS.map(Assembler::new);
    let mut reorder = Reorder::default();
    let mut history = History::default();
    let mut packetizer = Packetizer::new(1, Codec::H264);
    let mut came = 0u32;
    throw("rtp packets", packets(), 64 * MIB, move |data| {
        came += 1;
        let now = started + Duration::from_millis(5) * came;
        let _ = rtp::is_rtcp(data);
        let _ = rtp::rtp_clear_len(data);
        let _ = rtp::transport_sequence(data);
        let _ = rtp::received_transport_sequence(data);
        history.remember(data);
        packetizer.retransmit(data, 2);
        let Some(packet) = rtp::parse(data) else {
            return;
        };
        let _ = history.get(packet.sequence);
        rtp::Held::unwrap_rtx(&packet, 1);
        for assembler in &mut assemblers {
            assembler.push(&packet);
        }
        reorder.insert(rtp::Held::new(&packet), now);
        let asked = reorder.to_ask(now);
        rtp::nack(1, 1, &asked);
        for held in reorder.ready(now).0 {
            for assembler in &mut assemblers {
                assembler.push(&held.packet());
            }
        }
        reorder.counts();
    });
}

#[test]
fn broken_data_frames_are_cut_into_packets_or_left() {
    let samples = CODECS.map(frame).to_vec();
    throw("frames to send", samples, 16 * MIB, |data| {
        rtp::nal_units(data);
        rtp::obu_elements(data);
        for codec in CODECS {
            // What goes out comes back.
            let mut assembler = Assembler::new(codec);
            for packet in Packetizer::new(1, codec).packets(data, 9000, true) {
                let packet = rtp::parse(&packet).expect("its own packet");
                assembler.push(&packet);
            }
        }
    });
}

#[test]
fn broken_data_reports_say_nothing_or_what_they_say() {
    let mut feedback = vec![0x8f, 205, 0, 6, 0, 0, 0, 1, 0, 0, 0, 1];
    // From packet 5, seven of them: two chunks, then their times.
    feedback.extend([0, 5, 0, 7, 0, 0, 1, 0, 0x20, 4, 0xd5, 0x50, 4, 4, 4, 4]);
    let mut remb = vec![0x8f, 206, 0, 5, 0, 0, 0, 1, 0, 0, 0, 0];
    remb.extend(b"REMB\x01\x0b\xff\xff\0\0\0\x01");
    let samples = vec![
        feedback,
        remb,
        rtp::nack(1, 1, &[1, 2, 9, 400]),
        rtp::receiver_report(1, 1, (1000, 12, 3), (0, 0)),
        rtp::picture_loss(1, 1),
    ];
    let started = Instant::now();
    let mut detector = transport_cc::Detector::new(started);
    let mut reported = crate::call_stats::Reported::default();
    let stats = crate::call_stats::CallStats::default();
    let mut came = 0u16;
    throw("rtcp reports", samples, 16 * MIB, move |data| {
        came = came.wrapping_add(1);
        detector.sent(came, Instant::now(), 1200);
        for feedback in transport_cc::feedback(data) {
            detector.feedback(&feedback);
        }
        let _ = detector.acked();
        reported.learn(&stats, data, &[1]);
        rtp::wants_keyframe(data);
        rtp::rtcp_kinds(data);
        rtp::bandwidth_estimate(data, 1);
        rtp::nacked(data, 1);
        rtp::reception(data, 1);
    });
}

#[test]
fn broken_data_sealed_packets_do_not_open() {
    let modes = ["aead_aes256_gcm_rtpsize", "aead_xchacha20_poly1305_rtpsize"];
    let mut sealers = modes.map(|mode| Transport::new(mode, &[7; 32]).expect("a cipher"));
    let mut samples = Vec::new();
    for sealer in &mut sealers {
        for mut packet in packets().into_iter().take(3) {
            let clear = rtp::rtp_clear_len(&packet).expect("a packet");
            sealer.seal(&mut packet, clear).expect("it seals");
            samples.push(packet);
        }
    }
    let whole = samples.clone();
    throw("sealed packets", samples, 4 * MIB, move |data| {
        let clear = rtp::rtp_clear_len(data).unwrap_or(8);
        for sealer in &sealers {
            let opened = sealer.open(data, clear);
            assert!(opened.is_none() || whole.iter().any(|whole| whole == data));
        }
    });
}

#[test]
fn broken_data_proxied_datagrams_are_unwrapped_or_dropped() {
    let samples = vec![
        vec![0, 0, 0, 1, 127, 0, 0, 1, 0, 80, 1, 2, 3],
        [&[0, 0, 0, 4][..], &[0; 18], &[1, 2]].concat(),
        b"\0\0\0\x03\x09localhost\0\x50hello".to_vec(),
    ];
    throw("socks datagrams", samples, MIB, |data| {
        crate::voice_relay::unwrapped(data);
    });
}

/// Frames from someone whose keys never came, in a call that is and isn't
/// end-to-end encrypted.
#[test]
fn broken_data_encrypted_frames_are_dropped() {
    let samples = CODECS
        .map(|codec| {
            let mut frame = frame(codec);
            // DAVE's end: a tag, a nonce, no clear ranges, a size, a marker.
            frame.extend([1, 2, 3, 4, 5, 6, 7, 8, 9, 0, 1, 12, 0xfa, 0xfa]);
            frame
        })
        .to_vec();
    let mut dave = Dave::new(1, 2);
    throw("dave frames", samples, 16 * MIB, move |data| {
        dave.decrypt(3, data.to_vec());
        dave.decrypt_opus(3, data);
        dave.encrypt_opus(data);
    });
}

/// Discord's settings come as protobuf in base64.
#[test]
fn broken_data_settings_are_read_as_far_as_they_go() {
    use crate::settings;
    let text = base64::engine::general_purpose::STANDARD;
    let bytes = |encoded: &str| text.decode(encoded).expect("its own base64");
    let custom = settings::write_status(&[], "dnd", 1);
    let samples = vec![
        bytes(&settings::write_server_order(&[&[1, 2], &[3]])),
        bytes(&settings::encode_status(&custom)),
        bytes(&settings::write_reaction_notifications("", 1)),
        bytes(&settings::write_clips_voice_allowed("", true)),
        bytes(&crate::frecency::write_favorite_emojis(&[
            "wave".into(),
            "1".into(),
        ])),
        crate::frecency::write_uses(&crate::frecency::Uses::default()),
        // Tags and lengths of every kind, some past the end.
        vec![
            0x0a, 4, 0x0a, 2, 8, 1, 0x11, 1, 2, 3, 4, 5, 6, 7, 8, 0x1d, 1, 2, 3, 4,
        ],
    ];
    throw("settings", samples, 16 * MIB, move |data| {
        crate::client_theme::read(data);
        settings::write_status(data, "idle", 1);
        settings::write_custom(data, None, 1);
        settings::write_show_game(data, false);
        let encoded = text.encode(data);
        settings::read(&encoded);
        settings::server_list(&encoded);
        settings::status_field(&encoded);
        settings::status_until(&encoded);
        settings::write_reaction_notifications(&encoded, 2);
        settings::clips_voice_allowed(&encoded);
        settings::write_clips_voice_allowed(&encoded, false);
        settings::stream_previews_hidden(&encoded);
        settings::write_stream_previews_hidden(&encoded, true);
        crate::frecency::read_places(&encoded);
        crate::frecency::read_commands(&encoded);
        crate::frecency::read_emojis(&encoded);
        if let Some(favorites) = crate::favorites::read(&encoded) {
            crate::favorites::write(&favorites);
        }
    });
}
