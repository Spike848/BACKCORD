//! Each microphone's own noise settings: with "Each microphone keeps its own
//! noise settings" on, those of a microphone left are put by, and those it
//! last had come back as it's taken again, by hand or as it's plugged in.
//! `layout.json`'s usual keys are always the settings in force.

use backcord_core::voice::{Device, NAMED, State};

use super::{Voice, voice::InputSettings};
use crate::app::App;

/// The most microphones kept, the one used longest ago going first.
const MOST: usize = 16;

/// What the system's own default microphone is listed as: whichever it
/// stands for, it keeps settings of its own.
const DEFAULT: &str = "default: ";

/// How calls processed a microphone when it was last in use. The first of
/// the list is the one in use, whose settings are those in force.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MicrophoneNoise {
    pub id: String,
    pub name: String,
    pub settings: InputSettings,
    pub input_custom: bool,
    pub custom_input: Option<InputSettings>,
    pub input_sensitivity: Option<i32>,
    pub automatic_sensitivity: Option<bool>,
}

fn is_default(id: &str, name: &str) -> bool {
    name.starts_with(DEFAULT)
        || id
            .strip_prefix(NAMED)
            .is_some_and(|name| name.starts_with(DEFAULT))
}

impl MicrophoneNoise {
    /// Whether this is the microphone `id`.
    fn is(&self, id: &str, name: &str) -> bool {
        self.id == id || (is_default(&self.id, &self.name) && is_default(id, name))
    }

    /// Whether this is `name` under an id the system no longer lists, as it
    /// gives another after some ports and updates.
    fn was(&self, name: &str, listed: &[Device]) -> bool {
        !name.is_empty() && self.name == name && listed.iter().all(|device| device.id != self.id)
    }
}

/// The microphone in use, its id and its name, empty while it isn't listed:
/// the one chosen, or the first listed with none chosen.
fn in_use(state: &State) -> Option<(&str, &str)> {
    let Some(chosen) = state.microphone.as_deref() else {
        let first = state.microphones.first()?;
        return Some((&first.id, &first.name));
    };
    let name = state
        .microphones
        .iter()
        .find(|device| device.id == chosen)
        .map_or("", |device| device.name.as_str());
    Some((chosen, name))
}

impl Voice {
    /// The settings in force, as the microphone's.
    fn noise_of(&self, id: &str, name: &str) -> MicrophoneNoise {
        MicrophoneNoise {
            id: id.to_owned(),
            name: name.to_owned(),
            settings: self.input_settings(),
            input_custom: self.input_custom,
            custom_input: self.custom_input,
            input_sensitivity: self.input_sensitivity,
            automatic_sensitivity: self.automatic_sensitivity,
        }
    }

    /// Puts `kept` first, as the microphone in use, in place of what was
    /// kept of it.
    fn put_first(&mut self, kept: MicrophoneNoise) {
        self.microphone_noise
            .retain(|other| !other.is(&kept.id, &kept.name));
        self.microphone_noise.insert(0, kept);
        self.microphone_noise.truncate(MOST);
    }

    /// The settings in force become the microphone's in use, as the switch
    /// comes on.
    pub(crate) fn own_noise(&mut self, state: &State) {
        if let Some((id, name)) = in_use(state) {
            let kept = self.noise_of(id, name);
            self.put_first(kept);
        }
    }

    /// Puts by the settings of the microphone left and takes those of the
    /// one in use; one never used before keeps those in force. Whether the
    /// microphone changed.
    fn follow_microphone(&mut self, state: &State) -> bool {
        let Some((id, name)) = in_use(state) else {
            return false;
        };
        let Some(left) = self.microphone_noise.first() else {
            self.own_noise(state);
            return true;
        };
        if left.is(id, name) {
            // Taken before the devices were listed.
            if left.name.is_empty() {
                name.clone_into(&mut self.microphone_noise[0].name);
            }
            return false;
        }
        // The same one under another id has its settings in force already;
        // with settings of its own under this id, it's another alike.
        let known = self.microphone_noise.iter().any(|kept| kept.id == id);
        if known || !left.was(name, &state.microphones) {
            self.microphone_noise[0] = self.noise_of(&left.id, &left.name);
            let known = self
                .microphone_noise
                .iter()
                .find(|kept| kept.is(id, name))
                .or_else(|| {
                    self.microphone_noise
                        .iter()
                        .find(|kept| kept.was(name, &state.microphones))
                })
                .cloned();
            if let Some(kept) = known {
                self.take_noise(&kept);
                // Under its old id it would be kept twice.
                self.microphone_noise.retain(|other| other.id != kept.id);
            }
        } else {
            self.microphone_noise.remove(0);
        }
        self.own_noise(state);
        true
    }

    fn take_noise(&mut self, kept: &MicrophoneNoise) {
        self.noise_suppression = kept.settings.noise_suppression;
        self.noise_strength = kept.settings.noise_strength;
        self.echo_reduction = kept.settings.echo_reduction;
        self.studio_voice = kept.settings.studio_voice;
        self.input_custom = kept.input_custom;
        self.custom_input = kept.custom_input;
        self.input_sensitivity = kept.input_sensitivity;
        self.automatic_sensitivity = kept.automatic_sensitivity;
    }

    /// Keeps the settings in force, and every microphone's.
    fn store_noise(&self, root: &std::path::Path) {
        use super::store;
        store(root, "noise_suppression", self.noise_suppression);
        store(root, "noise_strength", self.noise_strength);
        store(root, "echo_reduction", self.echo_reduction);
        store(root, "studio_voice", self.studio_voice);
        store(root, "input_custom", self.input_custom);
        store(root, "custom_input", self.custom_input);
        store(root, "input_sensitivity", self.input_sensitivity);
        store(root, "automatic_sensitivity", self.automatic_sensitivity);
        store(root, "microphone_noise", &self.microphone_noise);
    }
}

/// After the core's state changed: another microphone in use brings its own
/// settings, a call going on switching straight away. A chat window does it
/// for the call it holds, and leaves keeping them to the main window.
pub(crate) fn microphone_noise_sync(app: &mut App) {
    follow(app, !crate::chatwin::is_child());
}

/// [`microphone_noise_sync`], writing what changed if it `keeps` it.
pub(crate) fn follow(app: &mut App, keeps: bool) {
    if !app.layout.voice.noise_per_microphone {
        return;
    }
    let voice = &mut app.layout.voice;
    if !voice.follow_microphone(&app.client.state().voice) {
        return;
    }
    voice.apply_input();
    if keeps {
        voice.store_noise(app.client.root());
    }
    let suppressor = voice.noise_suppression;
    if suppressor != backcord_core::noise::Suppressor::Off {
        app.call.noise_last = suppressor;
    }
}

#[cfg(test)]
mod tests {
    use backcord_core::noise::Suppressor;

    use super::*;

    fn state(chosen: Option<&str>, listed: &[(&str, &str)]) -> State {
        State {
            microphone: chosen.map(str::to_owned),
            microphones: listed
                .iter()
                .map(|(id, name)| Device {
                    id: (*id).to_owned(),
                    name: (*name).to_owned(),
                })
                .collect(),
            ..State::default()
        }
    }

    const LISTED: [(&str, &str); 3] = [
        ("name:default: Yeti", "default: Yeti"),
        ("1", "Yeti"),
        ("2", "Headset"),
    ];

    /// Every one of the settings goes with its microphone and comes back,
    /// one never used before keeps those in force, and the system's default
    /// has its own whichever it stands for.
    #[test]
    fn each_microphone_comes_back_as_it_was_left() {
        let mut voice = Voice::default();
        assert!(!voice.follow_microphone(&state(None, &[])), "none known");
        voice.own_noise(&state(Some("1"), &LISTED));
        voice.noise_suppression = Suppressor::RNNoise;
        voice.echo_reduction = Some(0);
        voice.studio_voice = true;
        voice.input_custom = true;
        voice.custom_input = Some(InputSettings::default());
        voice.input_sensitivity = Some(-30);
        voice.automatic_sensitivity = Some(false);
        let yeti = voice.noise_of("1", "Yeti");
        assert!(!voice.follow_microphone(&state(Some("1"), &LISTED)));

        assert!(voice.follow_microphone(&state(Some("2"), &LISTED)));
        assert_eq!(voice.noise_of("1", "Yeti"), yeti, "kept in force");
        voice.take_noise(&MicrophoneNoise::default());
        voice.noise_suppression = Suppressor::Off;
        assert!(voice.follow_microphone(&state(None, &LISTED)));
        voice.noise_suppression = Suppressor::DeepFilterNet;
        voice.input_sensitivity = Some(-70);

        assert!(voice.follow_microphone(&state(Some("1"), &LISTED)));
        assert_eq!(voice.noise_of("1", "Yeti"), yeti);
        assert!(voice.follow_microphone(&state(Some("2"), &LISTED)));
        assert_eq!(voice.noise_suppression, Suppressor::Off);
        assert_eq!(voice.input_sensitivity, None);
        // The default stands for the headset by now.
        let now = [("name:default: Headset", "default: Headset"), LISTED[1]];
        assert!(voice.follow_microphone(&state(None, &now)));
        assert_eq!(voice.input_sensitivity, Some(-70));
        assert_eq!(voice.microphone_noise.len(), 3, "each once");
    }

    /// The system gave a microphone another id: its settings follow its
    /// name, in use or not, and it's kept once.
    #[test]
    fn a_microphone_under_another_id_is_the_same_one() {
        let mut voice = Voice::default();
        voice.own_noise(&state(Some("1"), &LISTED));
        voice.noise_suppression = Suppressor::RNNoise;
        let moved = [("9", "Yeti"), LISTED[2]];
        assert!(voice.follow_microphone(&state(Some("9"), &moved)));
        assert_eq!(voice.noise_suppression, Suppressor::RNNoise);
        assert_eq!(voice.microphone_noise.len(), 1);
        voice.follow_microphone(&state(Some("2"), &moved));
        voice.noise_suppression = Suppressor::Off;
        voice.follow_microphone(&state(Some("1"), &LISTED));
        assert_eq!(voice.noise_suppression, Suppressor::RNNoise);
        assert_eq!(voice.microphone_noise.len(), 2);
        // Two alike, both plugged in, are two.
        let twins = [("1", "Yeti"), ("3", "Yeti")];
        voice.follow_microphone(&state(Some("3"), &twins));
        assert_eq!(voice.microphone_noise.len(), 3);
    }

    /// Two of one name, each with its own settings: the one plugged in as
    /// the other goes isn't the other under a new id.
    #[test]
    fn a_twin_known_by_its_id_has_its_own_settings() {
        let mut voice = Voice::default();
        let twins = [("1", "Yeti"), ("3", "Yeti")];
        voice.own_noise(&state(Some("1"), &twins));
        voice.noise_suppression = Suppressor::RNNoise;
        voice.follow_microphone(&state(Some("3"), &twins));
        voice.noise_suppression = Suppressor::Off;
        assert!(voice.follow_microphone(&state(Some("1"), &twins[..1])));
        assert_eq!(voice.noise_suppression, Suppressor::RNNoise);
        assert!(voice.follow_microphone(&state(Some("3"), &twins[1..])));
        assert_eq!(voice.noise_suppression, Suppressor::Off);
        assert_eq!(voice.microphone_noise.len(), 2);
    }

    #[test]
    fn the_one_used_longest_ago_goes_first() {
        let mut voice = Voice::default();
        for id in 0..=MOST {
            voice.follow_microphone(&state(Some(&id.to_string()), &[]));
        }
        assert_eq!(voice.microphone_noise.len(), MOST);
        assert!(voice.microphone_noise.iter().all(|kept| kept.id != "0"));
    }
}
