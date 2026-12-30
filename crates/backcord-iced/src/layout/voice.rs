//! Voice's settings in `layout.json`: the microphone, the speakers and the
//! sounds, and what the core is told of them.

use super::*;

/// How tall the camera is over this account's stream unless chosen, in
/// percent of the picture.
pub const CAMERA_SIZE: u8 = 25;

/// [`Voice::stream_shares`], its counts read from the text a JSON key is:
/// serde hands the keys of a flattened struct ([`Layout`]'s) on as text alone,
/// which doesn't read as a number, so the setting was lost at each start.
fn shares_by_count<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> Result<std::collections::BTreeMap<usize, Vec<f32>>, D::Error> {
    let kept: std::collections::BTreeMap<String, Vec<f32>> =
        serde::Deserialize::deserialize(reader)?;
    let counted = kept.into_iter();
    Ok(counted
        .filter_map(|(count, shares)| Some((count.parse().ok()?, shares)))
        .collect())
}

/// Voice's settings in `layout.json`, which the core is told of as the
/// window opens ([`Voice::apply`]), and Settings' Voice & video changes.
#[derive(Default, serde::Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(default)]
pub struct Voice {
    pub noise_suppression: backcord_core::noise::Suppressor,
    pub noise_strength: backcord_core::noise::Strength,
    /// How far calls take the speakers' echo out of the microphone: 0 off,
    /// 1 normal, 2 strong (the default).
    pub echo_reduction: Option<u8>,
    /// Discord calls send the microphone untouched at 320 kbit/s.
    pub studio_voice: bool,
    /// Studio mode's bit rate in kbit/s, 1 to 510; 320 unless chosen.
    pub studio_bitrate: Option<u16>,
    /// Discord calls send the microphone widened: on unless turned off
    /// ([`Voice::microphone_wide`]). Kept under its own key: the old
    /// `microphone_wide`, off by default then, isn't read, so a widener
    /// never touched comes on with the new default.
    pub stereo_widener: Option<bool>,
    /// How wide the widener makes it, in percent; 20 unless set (75, the
    /// old default, was never kept, so it also reads as 20).
    pub microphone_width: Option<u8>,
    /// Where the microphone sounds in the listeners' ears, in percent from
    /// -100 (the left alone) to 100 (the right); the middle unless set.
    pub microphone_pan: Option<i8>,
    /// The bit depth Discord calls send the microphone at, 1 to 32 (float);
    /// 32 unless set.
    pub microphone_bits: Option<u8>,
    /// Streams go out without the computer's sound; with it unless set.
    pub stream_without_sound: bool,
    /// The picture this account's stream shows while it's paused, by its
    /// path; a plain card with a pause sign unless set.
    pub stream_pause_picture: Option<String>,
    /// Pausing the stream leaves its sound going; it stops too unless set.
    pub stream_pause_heard: bool,
    /// This account's stream pauses while the PC is locked, and goes on
    /// after; it doesn't unless set.
    pub stream_pause_locked: bool,
    /// The camera, while it's on, shows over this account's stream; it
    /// doesn't unless set. Its corner, the bottom right unless set, and how
    /// tall it is, in percent of the picture.
    pub stream_camera: bool,
    pub stream_camera_corner: Option<backcord_core::on_air::Corner>,
    pub stream_camera_size: Option<u8>,
    /// What this account last drew over its stream with, but the eraser: the
    /// tool, its colour (0xRRGGBB) and its width, in thousandths of the
    /// picture's height. What's drawn fades by itself unless it `stays`.
    pub stream_ink_tool: Option<backcord_core::ink::Tool>,
    pub stream_ink_colour: Option<u32>,
    pub stream_ink_width: Option<u16>,
    pub stream_ink_stays: bool,
    /// This account's live screen says what limits its quality; it doesn't
    /// unless set.
    pub stream_limit_line: bool,
    /// The one application a shared screen's sound comes from, by program
    /// name; every application's unless set.
    #[serde(default)]
    pub stream_app: Option<String>,
    /// The microphone's pitch in Discord calls, in semitones; as it is
    /// unless set.
    pub microphone_pitch: Option<i8>,
    /// The rate Discord calls sample the microphone down to, in Hz; 48 000
    /// unless set.
    pub microphone_rate: Option<u32>,
    /// The quietest speech Discord calls send, in dBFS.
    pub input_sensitivity: Option<i32>,
    /// Calls find that from the room's noise instead: unless chosen, as
    /// long as none was set ([`Voice::finds_sensitivity`]).
    pub automatic_sensitivity: Option<bool>,
    /// The input profile Custom chosen, though its settings may be another
    /// profile's; and Custom's settings while another profile is on.
    pub input_custom: bool,
    pub custom_input: Option<InputSettings>,
    /// Each microphone keeps its own noise settings, and those of the ones
    /// used, the one in use first (`microphone_noise`); off unless set.
    pub noise_per_microphone: bool,
    pub microphone_noise: Vec<super::microphone_noise::MicrophoneNoise>,
    /// Attenuation: how far other applications, and the streams watched,
    /// go down while people in a call talk, in percent; and whether this
    /// account's talking (off unless set) and the others' (on) do it.
    pub attenuation: Option<u8>,
    pub stream_attenuation: Option<u8>,
    pub attenuate_speaking: bool,
    pub attenuate_others: Option<bool>,
    /// The applications attenuation leaves alone, by program name.
    pub attenuation_spares: Vec<String>,
    /// Quality of Service: calls mark their packets as voice.
    pub quality_of_service: bool,
    /// This account's verification codes stay the same from call to call.
    pub persistent_codes: bool,
    /// Push to talk, its keybind and its release delay in ms.
    pub input_mode: InputMode,
    pub push_to_talk_key: Option<Shortcut>,
    pub push_to_talk_release_delay: Option<u32>,
    /// The microphones and the speakers ranked, the best first: as one is
    /// plugged in or out, the first one present is taken
    /// (`call::new_device`). None ranked, BACKCORD asks instead.
    pub microphone_order: Vec<RankedDevice>,
    pub speaker_order: Vec<RankedDevice>,
    /// The dock says when the microphone sent distorts; off unless set.
    pub clip_hint: bool,
    /// How loud calls send the microphone and play, as sliders'
    /// percentages: the microphone from 0% to 400%, the speakers to 200%;
    /// 100% unless changed.
    pub microphone_volume: Option<u16>,
    pub speaker_volume: Option<u16>,
    /// The voice limiter's ceiling, in dBFS, from -40; off unless set below 0.
    pub voice_limit: Option<i8>,
    /// People's voices in calls are evened out; off unless set.
    pub voice_level: bool,
    /// People's voices go through the voice compressor; off unless set.
    pub voice_compressor: bool,
    /// The compressor's preset: 0 Light, 1 Medium, 2 Strong; Medium unless
    /// set.
    pub voice_compressor_preset: Option<u8>,
    /// People's voices go through the de-esser, after the compressor; off
    /// unless set.
    pub voice_deesser: bool,
    /// People's voices go through noise reduction, before the limiter; off
    /// unless set.
    pub voice_denoise: bool,
    /// That noise reduction is Low latency's RNNoise rather than High
    /// quality's DeepFilterNet; High quality unless set.
    pub voice_denoise_low_latency: bool,
    /// People's voices go through the 100 Hz high-pass; off unless set.
    pub voice_high_pass: bool,
    /// The high-pass's cutoff, in Hz: 100, 150, 200 or 300; 100 unless set.
    pub voice_high_pass_cutoff: Option<u16>,
    /// The level under which the gate silences people's voices, in dBFS,
    /// from -70 to -20; off unless set.
    pub voice_gate: Option<i8>,
    /// The level under which the expander, before the gate, turns people's
    /// voices down, in dBFS, from -70 to -20; off unless set.
    pub voice_expander: Option<i8>,
    /// Those whose voices skip the high-pass, the gate and the compressor.
    pub effects_bypassed_people: BTreeSet<String>,
    /// People's own volumes and their streams', by Discord or Matrix id.
    pub volumes: std::collections::BTreeMap<String, f32>,
    pub stream_volumes: std::collections::BTreeMap<String, f32>,
    /// People's voices' pitch, in semitones, where it isn't 0.
    pub pitches: std::collections::BTreeMap<String, f32>,
    /// Those muted for this account alone, and those whose soundboard
    /// sounds it doesn't hear.
    pub muted_people: BTreeSet<String>,
    pub soundboard_muted_people: BTreeSet<String>,
    /// Those whose cameras this account doesn't show or ask for.
    pub video_off_people: BTreeSet<String>,
    /// Disable Cameras: those whose cameras show anyway.
    pub video_on_people: BTreeSet<String>,
    /// The call's grid: this account's own tile while it films, and those
    /// without a camera showing, each shown unless turned off; the names
    /// on people's tiles, hidden once chosen.
    pub show_self_video: Option<bool>,
    pub show_non_video: Option<bool>,
    pub hide_tile_names: bool,
    /// Turning the camera on in a call asks first, with its preview
    /// (Always preview video); on unless turned off.
    pub camera_preview: Option<bool>,
    /// Those whose streams' sound is muted.
    pub stream_muted_people: BTreeSet<String>,
    /// Encoding a shared screen on the GPU; on unless turned off.
    pub gpu_encoding: Option<bool>,
    /// Decoding watched streams on the GPU, on Windows; as the core has it
    /// unless chosen.
    pub gpu_decoding: Option<bool>,
    /// The limit on the cameras and streams received, from the dock's
    /// button: lines and frames a second, 0 (the default) for none.
    pub receive_height: u32,
    pub receive_fps: u32,
    /// Streams watched side by side: each one's share of the room, by how
    /// many there are; equal unless dragged.
    #[serde(deserialize_with = "shares_by_count")]
    pub stream_shares: std::collections::BTreeMap<usize, Vec<f32>>,
    /// Upscale's Sharpness, in percent of RCAS's most;
    /// `upscale::DEFAULT_SHARPNESS` unless set.
    pub upscale_sharpness: Option<u8>,
    /// AI Upscale's strength, in percent of its network's luma;
    /// `upscale::ai::DEFAULT_STRENGTH` unless set.
    pub ai_upscale_strength: Option<u8>,
    /// Room mode's places, by Discord user id (left -1 to right 1, front -1
    /// to back 1), and its reverb, 0 to 100.
    pub room_places: std::collections::BTreeMap<String, (f32, f32)>,
    pub room_reverb: Option<u8>,
    /// BACKCORD's sounds: how loud as a slider's percentage, each one's own
    /// volume where it isn't 100%, the presets made of files chosen in
    /// place of Discord's, and the preset playing (none: Discord's).
    pub sound_volume: Option<u8>,
    pub each_sound: std::collections::BTreeMap<backcord_core::sounds::Sound, u8>,
    pub sound_presets: Vec<SoundPreset>,
    pub sound_preset: Option<usize>,
}

/// A device in the order of those to take: its id, and its name to show
/// while it isn't connected and to know it by where the system gave it
/// another id.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct RankedDevice {
    pub id: String,
    pub name: String,
}

/// A preset of sounds: its name, and the files chosen for some of them,
/// the rest playing Discord's.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SoundPreset {
    pub name: String,
    pub files: std::collections::BTreeMap<backcord_core::sounds::Sound, ChosenSound>,
}

/// A file chosen for a sound: its copy in the data folder's sounds, and
/// the name it had, which Settings shows.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ChosenSound {
    pub file: String,
    pub name: String,
    /// The grid of notes it was made on in Settings, to change it there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub made: Option<backcord_core::sound_maker::Notes>,
}

/// How calls decide when to send the microphone, as Discord's Input Mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputMode {
    #[default]
    VoiceActivity,
    PushToTalk,
}

/// What an input profile sets: how calls process the microphone.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct InputSettings {
    pub noise_suppression: backcord_core::noise::Suppressor,
    pub noise_strength: backcord_core::noise::Strength,
    pub echo_reduction: Option<u8>,
    pub studio_voice: bool,
}

/// Discord's input profiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputProfile {
    /// Just the voice: the noise suppression and echo reduction BACKCORD
    /// starts with.
    VoiceIsolation,
    /// The microphone as it is, at studio mode's quality.
    Studio,
    /// The settings chosen one by one.
    Custom,
}

impl InputProfile {
    pub const ALL: [Self; 3] = [Self::VoiceIsolation, Self::Studio, Self::Custom];

    /// What it sets; Custom's are the account's own.
    fn settings(self) -> Option<InputSettings> {
        match self {
            Self::VoiceIsolation => Some(InputSettings::default()),
            Self::Studio => Some(InputSettings {
                noise_suppression: backcord_core::noise::Suppressor::Off,
                echo_reduction: Some(0),
                studio_voice: true,
                ..InputSettings::default()
            }),
            Self::Custom => None,
        }
    }
}

/// The settings Reset Voice Settings puts back as they start, each kept in
/// `layout.json` under its field's name.
macro_rules! resettable {
    ($($field:ident),* $(,)?) => {
        /// The keys [`Voice::reset`] puts back.
        pub const RESET: &'static [&'static str] = &[$(stringify!($field)),*];

        /// Reset Voice Settings: everything Voice & video chooses as it
        /// starts, but the keybinds and what's chosen for each person.
        pub fn reset(&mut self) {
            let fresh = Self::default();
            $(self.$field = fresh.$field;)*
        }
    };
}

impl Voice {
    resettable! {
        noise_suppression,
        noise_strength,
        echo_reduction,
        studio_voice,
        studio_bitrate,
        stereo_widener,
        microphone_width,
        microphone_pan,
        microphone_bits,
        microphone_pitch,
        microphone_rate,
        input_sensitivity,
        automatic_sensitivity,
        input_custom,
        custom_input,
        noise_per_microphone,
        microphone_noise,
        attenuation,
        stream_attenuation,
        attenuate_speaking,
        attenuate_others,
        attenuation_spares,
        quality_of_service,
        persistent_codes,
        input_mode,
        push_to_talk_release_delay,
        microphone_volume,
        speaker_volume,
        voice_limit,
        voice_level,
        voice_compressor,
        voice_compressor_preset,
        voice_deesser,
        voice_denoise,
        voice_denoise_low_latency,
        voice_high_pass,
        voice_high_pass_cutoff,
        voice_gate,
        voice_expander,
        clip_hint,
        camera_preview,
        stream_limit_line,
    }

    /// Whether calls find the gate's sensitivity from the room's noise.
    pub fn finds_sensitivity(&self) -> bool {
        self.automatic_sensitivity
            .unwrap_or(self.input_sensitivity.is_none())
    }

    /// How calls process the microphone now.
    pub fn input_settings(&self) -> InputSettings {
        InputSettings {
            noise_suppression: self.noise_suppression,
            noise_strength: self.noise_strength,
            // Strong is the default, chosen or not.
            echo_reduction: self.echo_reduction.filter(|level| *level != 2),
            studio_voice: self.studio_voice,
        }
    }

    /// The input profile on: the one whose settings these are, or Custom.
    pub fn input_profile(&self) -> InputProfile {
        let now = self.input_settings();
        InputProfile::ALL
            .into_iter()
            .find(|profile| !self.input_custom && profile.settings() == Some(now))
            .unwrap_or(InputProfile::Custom)
    }

    /// Takes an input profile's settings; Custom's are those it last had.
    pub fn choose_profile(&mut self, profile: InputProfile) {
        let now = self.input_settings();
        if self.input_profile() == InputProfile::Custom {
            self.custom_input = Some(now);
        }
        let settings = profile
            .settings()
            .unwrap_or_else(|| self.custom_input.unwrap_or(now));
        self.input_custom = profile == InputProfile::Custom;
        self.noise_suppression = settings.noise_suppression;
        self.noise_strength = settings.noise_strength;
        self.echo_reduction = settings.echo_reduction;
        self.studio_voice = settings.studio_voice;
    }

    /// Tells the core how far talking turns other sound down.
    pub fn attenuate(&self) {
        backcord_core::attenuation::spare(&self.attenuation_spares);
        backcord_core::attenuation::set(
            self.attenuation.unwrap_or(0),
            self.stream_attenuation.unwrap_or(0),
            self.attenuate_speaking,
            self.attenuate_others.unwrap_or(true),
        );
    }

    /// Tells the core how calls process the microphone: its noise, its echo
    /// and its gate.
    pub fn apply_input(&self) {
        use backcord_core::noise;
        noise::set(self.noise_suppression);
        noise::set_strength(self.noise_strength);
        noise::set_echo(self.echo_reduction.unwrap_or(2));
        backcord_core::studio::set(self.studio_voice);
        let sensitivity = self
            .input_sensitivity
            .unwrap_or(noise::DEFAULT_SENSITIVITY as i32)
            .clamp(-80, 0);
        noise::set_sensitivity(sensitivity as f32);
        noise::set_automatic_sensitivity(self.finds_sensitivity());
        self.tell_wide();
    }

    /// Tells the core how calls send and play.
    pub fn apply(&self) {
        use backcord_core::{push_to_talk, volume};
        // All of it, not only what `play_volumes` sets.
        #[cfg(test)]
        let _held = tests::hold_to_play();
        self.apply_input();
        backcord_core::studio::set_bitrate(
            self.studio_bitrate
                .unwrap_or(backcord_core::studio::DEFAULT_KBPS),
        );
        // Windows' and the driver's own microphone effects always run.
        backcord_core::set_windows_effects(true);
        self.attenuate();
        push_to_talk::set_on(self.input_mode == InputMode::PushToTalk);
        push_to_talk::set_release_delay(
            self.push_to_talk_release_delay
                .unwrap_or(push_to_talk::DEFAULT_RELEASE_DELAY)
                .min(push_to_talk::MOST_RELEASE_DELAY),
        );
        self.play_volumes();
        for (person, semitones) in &self.pitches {
            volume::set_pitch(person, *semitones);
        }
        for (person, (x, y)) in &self.room_places {
            backcord_core::room::set_place(person, *x, *y);
        }
        backcord_core::room::set_reverb(f32::from(self.room_reverb.unwrap_or(0).min(100)) / 100.0);
        for (person, gain) in &self.volumes {
            volume::set(volume::Kind::Voice, person, *gain);
        }
        for (person, gain) in &self.stream_volumes {
            volume::set(volume::Kind::Stream, person, *gain);
        }
        for person in &self.muted_people {
            volume::mute(person, true);
        }
        for person in &self.soundboard_muted_people {
            volume::mute_soundboard(person, true);
        }
        for person in &self.effects_bypassed_people {
            volume::bypass_effects(person, true);
        }
        for person in &self.stream_muted_people {
            volume::mute_stream(person, true);
        }
        backcord_core::stream_worker::set_hardware_encoding(self.gpu_encoding.unwrap_or(true));
        backcord_core::stream_worker::set_hardware_decoding(self.gpu_decoding);
        backcord_core::voice::set_receive_limit(self.receive_limit());
        backcord_core::voice::set_quality_of_service(self.quality_of_service);
        backcord_core::voice::set_persistent_codes(self.persistent_codes);
    }

    /// Whether watched streams decode on the GPU, where it can: until it's
    /// chosen, once the graphics card passed BACKCORD's check.
    pub fn decodes_on_gpu(&self) -> bool {
        self.gpu_decoding
            .unwrap_or_else(backcord_core::stream_worker::card_proved)
    }

    /// Whether Discord calls send the microphone widened: on unless turned
    /// off.
    pub fn microphone_wide(&self) -> bool {
        self.stereo_widener.unwrap_or(true) && self.input_profile() != InputProfile::Studio
    }

    /// Tells the core whether calls widen the microphone, after a change to
    /// what the input profile is made of.
    pub fn tell_wide(&self) {
        backcord_core::volume::set_microphone_wide(self.microphone_wide());
    }

    /// Where the camera shows over this account's stream, if it's to.
    pub fn stream_inset(&self) -> Option<backcord_core::on_air::Inset> {
        self.stream_camera.then(|| backcord_core::on_air::Inset {
            corner: self.stream_camera_corner.unwrap_or_default(),
            percent: self.stream_camera_size.unwrap_or(CAMERA_SIZE).clamp(5, 50),
        })
    }

    /// The limit on the video received, as kept.
    pub fn receive_limit(&self) -> backcord_core::voice::ReceiveLimit {
        backcord_core::voice::ReceiveLimit {
            height: self.receive_height,
            fps: self.receive_fps,
        }
    }

    /// Calls send the microphone and play at the volume sliders' values,
    /// with voices under the voice limiter's.
    pub fn play_volumes(&self) {
        // The tests make many windows at once, and each plays its volumes
        // as it opens: one checking them holds them meanwhile.
        #[cfg(test)]
        let _held = tests::hold_to_play();
        let gain = |value: Option<u16>| {
            let most = backcord_core::volume::MOST as u16;
            backcord_core::volume::from_slider(f32::from(value.unwrap_or(100).min(most)))
        };
        backcord_core::volume::set_microphone(gain(self.microphone_volume));
        backcord_core::volume::set_speakers(gain(self.speaker_volume));
        crate::upscale::set_sharpness(
            self.upscale_sharpness
                .unwrap_or(crate::upscale::DEFAULT_SHARPNESS),
        );
        crate::upscale::ai::set_strength(
            self.ai_upscale_strength
                .unwrap_or(crate::upscale::ai::DEFAULT_STRENGTH),
        );
        backcord_core::volume::set_voice_limit(f32::from(self.voice_limit.unwrap_or(0)));
        backcord_core::volume::set_voice_level(self.voice_level);
        backcord_core::volume::set_voice_compressor(self.voice_compressor);
        backcord_core::volume::set_voice_deesser(self.voice_deesser);
        backcord_core::volume::set_voice_denoise(self.voice_denoise);
        backcord_core::volume::set_clip_hint(self.clip_hint);
        backcord_core::volume::set_voice_denoise_low_latency(self.voice_denoise_low_latency);
        backcord_core::volume::set_voice_compressor_preset(
            backcord_core::voice_compressor::Preset::ALL
                [usize::from(self.voice_compressor_preset.unwrap_or(1)).min(2)],
        );
        backcord_core::volume::set_microphone_wide(self.microphone_wide());
        backcord_core::volume::set_share_stream_sound(!self.stream_without_sound);
        backcord_core::volume::set_stream_app(self.stream_app.clone());
        backcord_core::stream_camera::choose(self.stream_inset());
        backcord_core::volume::set_microphone_pitch(f32::from(self.microphone_pitch.unwrap_or(0)));
        backcord_core::volume::set_microphone_width(
            f32::from(
                self.microphone_width
                    .unwrap_or(crate::settings::voice::DEFAULT_WIDTH)
                    .min(100),
            ) / 100.0,
        );
        backcord_core::volume::set_microphone_bits(u32::from(
            self.microphone_bits
                .unwrap_or(crate::settings::voice::FLOAT_BITS),
        ));
        backcord_core::volume::set_microphone_sample_rate(
            self.microphone_rate
                .unwrap_or(crate::settings::voice::FULL_RATE),
        );
        backcord_core::volume::set_microphone_pan(
            f32::from(self.microphone_pan.unwrap_or(0).clamp(-100, 100)) / 100.0,
        );
        backcord_core::volume::set_voice_high_pass(self.voice_high_pass);
        backcord_core::volume::set_voice_high_pass_cutoff(f32::from(
            self.voice_high_pass_cutoff.unwrap_or(100),
        ));
        backcord_core::volume::set_voice_gate(f32::from(self.voice_gate.unwrap_or(0)));
        backcord_core::volume::set_voice_expander(f32::from(self.voice_expander.unwrap_or(0)));
    }

    /// The volume of one of BACKCORD's sounds, in percent of them all's.
    pub fn sound_percent(&self, sound: backcord_core::sounds::Sound) -> u8 {
        self.each_sound
            .get(&sound)
            .copied()
            .unwrap_or(sound.default_percent())
    }

    /// How loud one of BACKCORD's sounds plays, as a gain.
    pub fn sound_gain(&self, sound: backcord_core::sounds::Sound) -> f32 {
        use backcord_core::sounds::gain;
        gain(self.sound_volume.unwrap_or(100)) * gain(self.sound_percent(sound))
    }

    /// The preset playing, when it's one of those made.
    pub fn preset(&self) -> Option<&SoundPreset> {
        self.sound_presets.get(self.sound_preset?)
    }

    /// The file chosen for `sound` in the preset playing, in the data folder
    /// `root`; none plays Discord's.
    pub fn sound_file(
        &self,
        root: &Path,
        sound: backcord_core::sounds::Sound,
    ) -> Option<std::path::PathBuf> {
        let chosen = self.preset()?.files.get(&sound)?;
        Some(root.join(backcord_core::sounds::FOLDER).join(&chosen.file))
    }
}

#[cfg(test)]
mod voice_tests {
    /// A `layout.json` from before "Even out your voice" and "Take out your
    /// room's echo" went still loads, the rest of its voice kept.
    #[test]
    fn voice_settings_load_with_the_switches_that_went() {
        let voice: super::Voice = serde_json::from_str(
            r#"{"level_voice": false, "reduce_room_echo": true, "studio_voice": true, "echo_reduction": 1}"#,
        )
        .unwrap();
        assert!(voice.studio_voice);
        assert_eq!(voice.echo_reduction, Some(1));
    }

    /// The widener came on by default at 20%: a `layout.json` with the old
    /// `microphone_wide`, off by default then, turns it on, and only the
    /// new key, set since, keeps it off. A width other than the old 75%
    /// stays.
    #[test]
    fn the_widener_comes_on_at_a_fifth_over_the_old_default() {
        let read = |json| serde_json::from_str::<super::Voice>(json).unwrap();
        let untouched = read(r#"{"microphone_wide": false}"#);
        assert!(untouched.microphone_wide());
        assert_eq!(
            crate::settings::voice::width_value(&untouched),
            (20, 4),
            "the old 75% was never kept"
        );
        assert!(!read(r#"{"microphone_wide": true, "stereo_widener": false}"#).microphone_wide());
        assert!(read(r#"{"stereo_widener": true}"#).microphone_wide());
        let set = read(r#"{"microphone_width": 50}"#);
        assert_eq!(crate::settings::voice::width_value(&set), (50, 10));
    }
}
