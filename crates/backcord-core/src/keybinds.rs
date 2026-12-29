//! Keybinds' keys and what they do, as the window keeps, shows and records
//! them: a [`Shortcut`] of up to [`MOST_KEYS`] keys, the [`Action`] it
//! does, the [`Binding`]s `layout.json` keeps, the [`Recorder`] that takes
//! a new one from the keys pressed, and the [`Status`] of where they work.
//! The root crate's watcher watches them in every app.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// The most keys one keybind holds together.
pub const MOST_KEYS: usize = 4;

/// Mouse buttons share the saved scan-code field, tagged above Windows' 16-bit
/// scan codes so keyboard bindings keep their meaning.
#[cfg(windows)]
pub const MOUSE_4: u32 = 0xFFFF_0004;
#[cfg(windows)]
pub const MOUSE_5: u32 = 0xFFFF_0005;

/// Ctrl, Shift, Alt and Super: each side's scan code, as winit gives them,
/// and the XDG shortcuts specification's name for it. In a combination
/// either side holds it.
#[cfg(target_os = "linux")]
const MODIFIERS: [(u32, u32, &str); 4] = [
    (29, 97, "CTRL"),
    (42, 54, "SHIFT"),
    (56, 100, "ALT"),
    (125, 126, "LOGO"),
];
#[cfg(windows)]
const MODIFIERS: [(u32, u32, &str); 4] = [
    (0x1D, 0xE01D, "CTRL"),
    (0x2A, 0x36, "SHIFT"),
    (0x38, 0xE038, "ALT"),
    (0xE05B, 0xE05C, "LOGO"),
];
#[cfg(not(any(target_os = "linux", windows)))]
const MODIFIERS: [(u32, u32, &str); 0] = [];

/// The modifier `code` is a side of, if it's one.
pub fn modifier(code: u32) -> Option<(u32, u32, &'static str)> {
    MODIFIERS
        .iter()
        .copied()
        .find(|&(left, right, _)| code == left || code == right)
}

/// A key recorded in settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    /// winit's scan code for it: evdev's on Linux, which X11 reports 8
    /// higher, and set 1's on Windows, with 0xE000 for an extended key.
    pub scancode: u32,
    /// As settings show it, such as "V" or "Right Ctrl".
    pub name: String,
    /// Its XKB keysym name, such as "v" or "Control_R", from which the
    /// GlobalShortcuts portal gets the shortcut BACKCORD would like.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
}

/// The keys of a keybind, held together: one to [`MOST_KEYS`], modifiers
/// first.
///
/// Saved as the last key, with the others before it in `with`. A single key
/// is saved as before keybinds had more, and a build from then reads a
/// combination as its last key rather than failing on the file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Stored", into = "Stored")]
pub struct Shortcut {
    keys: Vec<Key>,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    #[serde(flatten)]
    last: Key,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    with: Vec<Key>,
}

impl From<Stored> for Shortcut {
    fn from(stored: Stored) -> Self {
        let mut keys = stored.with;
        keys.push(stored.last);
        Self::new(keys).expect("one key at least")
    }
}

impl From<Shortcut> for Stored {
    fn from(shortcut: Shortcut) -> Self {
        let mut with = shortcut.keys;
        let last = with.pop().expect("one key at least");
        Self { last, with }
    }
}

impl Shortcut {
    /// These keys held together, each once, modifiers first; none for none.
    pub fn new(keys: Vec<Key>) -> Option<Self> {
        let mut unique: Vec<Key> = Vec::with_capacity(keys.len().min(MOST_KEYS));
        for key in keys {
            if unique.len() < MOST_KEYS && unique.iter().all(|seen| seen.scancode != key.scancode) {
                unique.push(key);
            }
        }
        unique.sort_by_key(|key| modifier(key.scancode).is_none());
        (!unique.is_empty()).then_some(Self { keys: unique })
    }

    pub fn keys(&self) -> &[Key] {
        &self.keys
    }

    /// As settings show it, such as "Ctrl + Shift + M": in a combination a
    /// modifier goes without its side, as either side holds it.
    pub fn name(&self) -> String {
        names(&self.keys)
    }

    /// Whether pressing one presses the other: the same keys in any order,
    /// a modifier on either side in a combination, as they're matched.
    pub fn same_keys(&self, other: &Self) -> bool {
        self.keys.len() == other.keys.len() && self.codes() == other.codes()
    }

    /// Its keys' scan codes in order, a combination's modifiers by their
    /// left side.
    fn codes(&self) -> Vec<u32> {
        let combination = self.keys.len() > 1;
        let mut codes: Vec<u32> = self
            .keys
            .iter()
            .map(|key| match modifier(key.scancode) {
                Some((left, _, _)) if combination => left,
                _ => key.scancode,
            })
            .collect();
        codes.sort_unstable();
        codes
    }

    /// The shortcut to offer the portal in the XDG shortcuts specification's
    /// words, such as "CTRL+SHIFT+m": modifiers and then one other key. None
    /// when the keys can't be put that way.
    #[cfg(target_os = "linux")]
    pub fn trigger(&self) -> Option<String> {
        let [modifiers @ .., last] = self.keys.as_slice() else {
            return None;
        };
        let mut trigger = String::new();
        for key in modifiers {
            trigger.push_str(modifier(key.scancode)?.2);
            trigger.push('+');
        }
        trigger.push_str(last.trigger.as_deref()?);
        Some(trigger)
    }
}

fn names(keys: &[Key]) -> String {
    let combination = keys.len() > 1;
    let mut name = String::new();
    for key in keys {
        if !name.is_empty() {
            name.push_str(" + ");
        }
        let sided = key.name.as_str();
        let unsided = sided
            .strip_prefix("Left ")
            .or_else(|| sided.strip_prefix("Right "));
        match unsided {
            Some(unsided) if combination && modifier(key.scancode).is_some() => {
                name.push_str(unsided);
            }
            _ => name.push_str(sided),
        }
    }
    name
}

/// What a keybind does, as Discord's actions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    PushToTalk,
    PushToMute,
    ToggleMute,
    ToggleDeafen,
    /// Switches between push to talk and voice activity.
    ToggleVoiceMode,
    /// Stream Proof turned on or off, as Discord's Toggle Streamer Mode.
    ToggleStreamProof,
    /// Push to talk that sends with Priority Speaker, which lowers the
    /// others while it holds.
    PushToTalkPriority,
    /// Voice activity sending with Priority Speaker while it holds.
    VoiceActivityPriority,
    /// The voice channel's chat beside its call, shown or hidden.
    ToggleVoiceChannelChat,
    ToggleCamera,
    /// Go Live started or stopped.
    ToggleGoLive,
    /// This account's stream paused on a still picture, or going on.
    ToggleStreamPause,
    /// The camera and the microphone off and the stream paused, or what
    /// that changed as it was.
    PauseAll,
    /// Drawing over this account's stream opened, or over.
    ToggleStreamDraw,
    /// Leaves the call.
    DisconnectVoice,
    /// The soundboard opened, or closed.
    Soundboard,
    /// The soundboard open while it holds.
    SoundboardHold,
    /// Saves a clip of the stream shared or watched; see [`crate::clips`].
    SaveClip,
    /// Keeps this moment of this account's stream, with a clip of it where
    /// clipping is on.
    MarkMoment,
    /// Saves a still of the stream shared or watched, a PNG in the clips'
    /// folder; see [`crate::clips`].
    SaveScreenshot,
    /// The in-game overlay shown or hidden.
    ToggleOverlay,
    /// The in-game overlay takes the pointer, or lets it through to the
    /// game.
    ToggleOverlayLock,
    /// Parla con Loquendo's panel opened or closed (`tts_mic`), as
    /// Ctrl+Shift+L does in the window.
    ToggleTtsPanel,
    /// BACKCORD's window brought to the front from any app, opened from
    /// the tray if it was closed there.
    ShowWindow,
    /// The window's command palette opened, or closed, as Ctrl+Shift+K does
    /// in the window.
    ToggleCommandPalette,
    /// The next, or the one before, of the Discord accounts whose login is
    /// kept, in turn.
    NextAccount,
    PreviousAccount,
    /// The call this account is in shown in the window, which comes to
    /// the front: Discord's Navigate to Current Call, a global keybind
    /// beside the window's own Ctrl+Shift+Alt+V.
    NavigateToCall,
    /// Does nothing, as a keybind just added; an action from a later
    /// build reads as this, so it's last.
    #[default]
    #[serde(other)]
    Unassigned,
}

impl Action {
    /// The actions settings offer, in Discord's order.
    pub const OFFERED: [Action; 29] = [
        Action::Unassigned,
        Action::PushToTalk,
        Action::PushToTalkPriority,
        Action::PushToMute,
        Action::VoiceActivityPriority,
        Action::ToggleMute,
        Action::ToggleDeafen,
        Action::ToggleVoiceMode,
        Action::ToggleStreamProof,
        Action::ToggleVoiceChannelChat,
        Action::NavigateToCall,
        Action::ToggleCamera,
        Action::ToggleGoLive,
        Action::ToggleStreamPause,
        Action::PauseAll,
        Action::ToggleStreamDraw,
        Action::DisconnectVoice,
        Action::Soundboard,
        Action::SoundboardHold,
        Action::SaveClip,
        Action::MarkMoment,
        Action::SaveScreenshot,
        Action::ToggleOverlay,
        Action::ToggleOverlayLock,
        Action::ToggleTtsPanel,
        Action::ShowWindow,
        Action::ToggleCommandPalette,
        Action::NextAccount,
        Action::PreviousAccount,
    ];

    /// Its name, as Discord's settings give it; the portal shows it.
    pub fn label(self) -> &'static str {
        match self {
            Action::Unassigned => "Unassigned",
            Action::PushToTalk => "Push to Talk (Normal)",
            Action::PushToMute => "Push to Mute",
            Action::ToggleMute => "Toggle Mute",
            Action::ToggleDeafen => "Toggle Deafen",
            Action::ToggleVoiceMode => "Toggle VAD",
            Action::ToggleStreamProof => "Toggle Stream Proof",
            Action::PushToTalkPriority => "Push to Talk (Priority)",
            Action::VoiceActivityPriority => "Voice Activity Priority",
            Action::ToggleVoiceChannelChat => "Toggle Voice Channel Chat",
            Action::ToggleCamera => "Toggle Camera",
            Action::ToggleGoLive => "Toggle Screen Share",
            Action::ToggleStreamPause => "Toggle Stream Pause",
            Action::PauseAll => "Pause Camera, Mic and Stream",
            Action::ToggleStreamDraw => "Toggle Drawing on the Stream",
            Action::DisconnectVoice => "Disconnect From Voice Channel",
            Action::Soundboard => "Open Soundboard",
            Action::SoundboardHold => "Open Soundboard (Hold)",
            Action::SaveClip => "Save Clip",
            Action::MarkMoment => "Mark a Moment",
            Action::SaveScreenshot => "Save Screenshot",
            Action::ToggleOverlay => "Toggle Overlay",
            Action::ToggleOverlayLock => "Toggle Overlay Lock",
            Action::ToggleTtsPanel => "Toggle Speak with Loquendo",
            Action::ShowWindow => "Show BACKCORD",
            Action::ToggleCommandPalette => "Toggle Command Palette",
            Action::NextAccount => "Switch to Next Account",
            Action::PreviousAccount => "Switch to Previous Account",
            Action::NavigateToCall => "Navigate to Current Call",
        }
    }

    /// What it does, as Discord's settings say under it.
    pub fn description(self) -> &'static str {
        match self {
            Action::Unassigned => {
                "This action doesn't do anything! Please choose one from the drop down."
            }
            Action::PushToTalk => {
                "Hold to temporarily enable your microphone while in Push to Talk mode."
            }
            Action::PushToMute => {
                "Hold to temporarily disable your microphone while in Voice Activity mode."
            }
            Action::ToggleMute => "Toggle your microphone's transmission on and off.",
            Action::ToggleDeafen => {
                "Toggle your speaker's playback on and off. Also disables your microphone while deafened."
            }
            Action::ToggleVoiceMode => {
                "Toggle to switch between Push To Talk and Voice Activity mode."
            }
            Action::PushToTalkPriority => {
                "Hold to temporarily enable your microphone while in Push to Talk mode. Other speakers who are not also transmitting with priority will temporarily have their volume lowered while you are speaking."
            }
            Action::VoiceActivityPriority => {
                "Hold to transmit your voice with priority in Voice Activity mode. Other speakers who are not also transmitting with priority will temporarily have their volume lowered while you are speaking."
            }
            Action::ToggleStreamProof => "Toggle to enable/disable Stream Proof.",
            Action::ToggleVoiceChannelChat => {
                "Toggle the text chat panel for the voice channel you are connected to."
            }
            Action::ToggleCamera => "Toggle your camera's on while in a voice channel.",
            Action::ToggleGoLive => {
                "Toggle to start/stop streaming in your current voice channel. Starting shares what you shared last, or opens the share window."
            }
            Action::ToggleStreamPause => {
                "Toggle your stream between what you share and a still picture."
            }
            Action::PauseAll => {
                "Turn your camera and microphone off and pause your stream, all at once. Pressed again, only what it changed goes back as it was."
            }
            Action::ToggleStreamDraw => {
                "Start or stop drawing over your stream, for all who watch."
            }
            Action::DisconnectVoice => "Disconnect from the voice channel you are connected to.",
            Action::Soundboard => "Open the soundboard while in a voice channel.",
            Action::SoundboardHold => "Hold to open the soundboard while in a voice channel.",
            Action::MarkMoment => {
                "Keep this moment of your stream, with its time, on the Clips page. With clipping on, it saves a clip too."
            }
            Action::SaveClip => {
                "Clips the last 30 seconds to 2 minutes of your stream, depending on your settings."
            }
            Action::SaveScreenshot => "Captures a screenshot of the current stream.",
            Action::ToggleOverlay => "Show or hide the in-game overlay.",
            Action::ToggleOverlayLock => "Toggle overlay interactivity lock.",
            Action::ToggleTtsPanel => {
                "Open or close the panel where Loquendo says what you type, into the call through your microphone."
            }
            Action::ShowWindow => {
                "Bring BACKCORD's window to the front from any app, opening it from the tray if it was closed there."
            }
            Action::ToggleCommandPalette => {
                "Open or close the command palette, which does any action or setting you type, bringing BACKCORD's window to the front."
            }
            Action::NextAccount => {
                "Switch to the next of the Discord accounts BACKCORD keeps signed in, in turn."
            }
            Action::PreviousAccount => {
                "Switch to the previous of the Discord accounts BACKCORD keeps signed in, in turn."
            }
            Action::NavigateToCall => {
                "Show the call you are in, bringing BACKCORD's window to the front."
            }
        }
    }

    /// It lasts while its keys are held, rather than happening once a press.
    pub fn holds(self) -> bool {
        self.hold_slot().is_some()
    }

    /// Its place among those that hold.
    pub fn hold_slot(self) -> Option<usize> {
        match self {
            Action::PushToTalk => Some(0),
            Action::PushToMute => Some(1),
            Action::PushToTalkPriority => Some(2),
            Action::VoiceActivityPriority => Some(3),
            Action::SoundboardHold => Some(4),
            _ => None,
        }
    }

    /// How many hold slots there are; see [`Action::hold_slot`].
    pub const HOLD_SLOTS: usize = 5;

    /// Whether the same keys for both do two things at once: not for the
    /// same holding action twice, which is only held. A toggle twice undoes
    /// itself.
    pub fn clashes(self, other: Self) -> bool {
        self != other || !self.holds()
    }

    /// It talks: push to talk, either kind, watched only in push to talk.
    pub fn talks(self) -> bool {
        matches!(self, Action::PushToTalk | Action::PushToTalkPriority)
    }
}

/// Discord's default clipping keybind, Alt + C, where BACKCORD knows its
/// keys' scan codes.
pub fn clip_default() -> Option<Shortcut> {
    #[cfg(windows)]
    let (alt, c, triggers): (u32, u32, [Option<&str>; 2]) = (0x38, 0x2E, [None, None]);
    #[cfg(target_os = "linux")]
    let (alt, c, triggers): (u32, u32, [Option<&str>; 2]) = (56, 46, [Some("Alt_L"), Some("c")]);
    #[cfg(not(any(windows, target_os = "linux")))]
    return None;
    #[cfg(any(windows, target_os = "linux"))]
    Shortcut::new(vec![
        Key {
            scancode: alt,
            name: "Left Alt".into(),
            trigger: triggers[0].map(Into::into),
        },
        Key {
            scancode: c,
            name: "C".into(),
            trigger: triggers[1].map(Into::into),
        },
    ])
}

/// A keybind in settings, as `layout.json` keeps them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    /// Its own number, which the desktop's shortcut for it is named after,
    /// so the desktop keeps what it allowed when others go.
    pub id: u32,
    #[serde(default)]
    pub action: Action,
    /// None until recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<Shortcut>,
    /// Turned off by its switch, keeping its action and keys, as Discord's
    /// "Disable keybind"; it isn't watched meanwhile.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
}

impl Binding {
    /// Its shortcut's name for the portal.
    pub fn shortcut_id(&self) -> String {
        format!("keybind-{}", self.id)
    }
}

/// A keybind to watch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watched {
    /// The portal's name for it, which stays the same from run to run.
    pub id: String,
    pub action: Action,
    pub keys: Shortcut,
}

/// The shortcut id of the Voice page's push-to-talk key, as before there
/// were other keybinds, so the desktop keeps what it allowed for it.
pub const TALK_SHORTCUT: &str = "push-to-talk";

/// Records a keybind from the keys pressed while settings record one: each
/// key pressed joins it, and it's done once they're all up again.
#[derive(Default)]
pub struct Recorder {
    keys: Vec<Key>,
    /// Keys down now, of those pressed since recording began.
    down: Vec<u32>,
}

impl Recorder {
    /// A key went down or up; the keybind once every key is up again.
    pub fn key(&mut self, key: Key, pressed: bool) -> Option<Shortcut> {
        if pressed {
            if !self.down.contains(&key.scancode) {
                self.down.push(key.scancode);
            }
            if self.keys.len() < MOST_KEYS && self.keys.iter().all(|k| k.scancode != key.scancode) {
                self.keys.push(key);
            }
            return None;
        }
        // A key held from before recording began coming up changes nothing.
        let at = self.down.iter().position(|&code| code == key.scancode)?;
        self.down.swap_remove(at);
        if self.down.is_empty() {
            self.finish()
        } else {
            None
        }
    }

    /// The keys so far, as settings show them while recording.
    pub fn shown(&self) -> String {
        let mut keys = self.keys.clone();
        keys.sort_by_key(|key| modifier(key.scancode).is_none());
        names(&keys)
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The keys pressed so far, as when the window loses the focus while
    /// they're held; none if none were.
    pub fn finish(&mut self) -> Option<Shortcut> {
        self.down.clear();
        Shortcut::new(std::mem::take(&mut self.keys))
    }
}

/// Where keybinds work.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Reach {
    /// Asking the desktop for them.
    #[default]
    Asking,
    /// In every app, as BACKCORD hears every key.
    Everywhere,
    /// In every app but this program, met in front, which runs as
    /// administrator: Windows keeps its keys from BACKCORD.
    EverywhereBut(String),
    /// In every app, as the desktop runs them: it may give them other keys,
    /// or none until it's asked to allow them; see [`Status::given`].
    Desktop,
    /// Only while BACKCORD's window has the focus, for this reason, which
    /// the note goes on from.
    Focused(&'static str),
}

/// Where keybinds work, and what the desktop gave each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub reach: Reach,
    /// Each keybind's shortcut in the desktop's words, by its id, while the
    /// desktop runs them; empty for one it hasn't allowed yet.
    pub given: HashMap<String, String>,
}

impl Status {
    /// What the Voice page says under the push-to-talk key.
    pub fn talk_note(&self) -> String {
        match &self.reach {
            Reach::Asking => {
                "Asking your desktop to let BACKCORD use the key in every app...".into()
            }
            Reach::Everywhere => "Hold the key in any app to talk.".into(),
            Reach::EverywhereBut(program) => administrator_note(program),
            Reach::Desktop => match self.given.get(TALK_SHORTCUT) {
                Some(shortcut) if !shortcut.is_empty() => format!(
                    "Your desktop gave push to talk the shortcut {shortcut}. Hold it in any app to talk; change it in your system's global shortcuts settings."
                ),
                _ => "Your desktop hasn't allowed this shortcut yet. Approve it in your system's global shortcuts settings.".into(),
            },
            Reach::Focused(why) => format!(
                "{why}, so push to talk works only while BACKCORD's window is in front."
            ),
        }
    }

    /// What the Keybinds page says above the keybinds.
    pub fn page_note(&self) -> String {
        match &self.reach {
            Reach::Asking => {
                "Asking your desktop to let BACKCORD use these keybinds in every app...".into()
            }
            Reach::Everywhere => "Keybinds work in any app.".into(),
            Reach::EverywhereBut(program) => administrator_note(program),
            Reach::Desktop => "Your desktop runs these keybinds in every app: it may ask you to allow each, or give one other keys. Change them in your system's global shortcuts settings.".into(),
            Reach::Focused(why) => {
                format!("{why}, so keybinds work only while BACKCORD's window is in front.")
            }
        }
    }

    /// What the desktop did with keybind `id`, while it runs them.
    pub fn given_note(&self, id: &str) -> Option<String> {
        if self.reach != Reach::Desktop {
            return None;
        }
        Some(match self.given.get(id) {
            Some(shortcut) if !shortcut.is_empty() => {
                format!("Your desktop gave it the shortcut {shortcut}.")
            }
            _ => "Your desktop hasn't allowed it yet.".into(),
        })
    }
}

/// Why keybinds don't work over `program`, and what helps.
pub fn administrator_note(program: &str) -> String {
    format!(
        "Keybinds don't work while {program} is in front, as it runs as administrator. Run it without, or BACKCORD as administrator too."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(scancode: u32, name: &str) -> Key {
        Key {
            scancode,
            name: name.into(),
            trigger: Some(name.to_lowercase()),
        }
    }

    const V: u32 = 47;
    const M: u32 = 50;
    const D: u32 = 32;
    #[cfg(target_os = "linux")]
    const LEFT_CTRL: u32 = 29;
    #[cfg(target_os = "linux")]
    const RIGHT_CTRL: u32 = 97;
    #[cfg(target_os = "linux")]
    const SHIFT: u32 = 42;
    #[cfg(windows)]
    const LEFT_CTRL: u32 = 0x1D;

    #[test]
    fn the_same_keys_are_told_in_any_order_and_on_either_side() {
        let keys = |keys: Vec<Key>| Shortcut::new(keys).unwrap();
        assert!(
            keys(vec![key(M, "M"), key(V, "V")]).same_keys(&keys(vec![key(V, "V"), key(M, "M")]))
        );
        assert!(!keys(vec![key(M, "M")]).same_keys(&keys(vec![key(V, "V")])));
        assert!(!keys(vec![key(M, "M")]).same_keys(&keys(vec![key(M, "M"), key(V, "V")])));
        #[cfg(target_os = "linux")]
        {
            let left = keys(vec![key(LEFT_CTRL, "Left Ctrl"), key(M, "M")]);
            let right = keys(vec![key(RIGHT_CTRL, "Right Ctrl"), key(M, "M")]);
            assert!(left.same_keys(&right));
            // Alone, a modifier is the side recorded.
            assert!(
                !keys(vec![key(LEFT_CTRL, "Left Ctrl")])
                    .same_keys(&keys(vec![key(RIGHT_CTRL, "Right Ctrl")]))
            );
        }
    }

    #[test]
    fn only_actions_that_run_together_clash() {
        assert!(Action::ToggleMute.clashes(Action::ToggleDeafen));
        // Pressed once, it would toggle twice.
        assert!(Action::ToggleMute.clashes(Action::ToggleMute));
        assert!(Action::PushToTalk.clashes(Action::ToggleMute));
        assert!(!Action::PushToTalk.clashes(Action::PushToTalk));
    }

    #[test]
    fn recording_takes_the_keys_held_together_once_they_come_up() {
        let mut recorder = Recorder::default();
        // A key held from before recording began coming up changes nothing.
        assert_eq!(recorder.key(key(28, "Enter"), false), None);
        assert_eq!(recorder.key(key(M, "M"), true), None);
        #[cfg(any(target_os = "linux", windows))]
        {
            assert_eq!(recorder.key(key(LEFT_CTRL, "Left Ctrl"), true), None);
            assert_eq!(recorder.key(key(M, "M"), true), None, "a repeat");
            assert_eq!(recorder.shown(), "Ctrl + M", "either side holds it");
            assert_eq!(recorder.key(key(M, "M"), false), None);
            let shortcut = recorder.key(key(LEFT_CTRL, "Left Ctrl"), false).unwrap();
            assert_eq!(shortcut.name(), "Ctrl + M", "modifiers first");
            let alone = Shortcut::new(vec![key(LEFT_CTRL, "Left Ctrl")]).unwrap();
            assert_eq!(alone.name(), "Left Ctrl", "a key alone is its side");
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        assert!(recorder.key(key(M, "M"), false).is_some());
        assert!(recorder.is_empty());
    }

    #[test]
    fn recording_keeps_four_keys_at_most() {
        let mut recorder = Recorder::default();
        for code in 1..=6 {
            recorder.key(key(code, &code.to_string()), true);
        }
        for code in 1..6 {
            assert_eq!(recorder.key(key(code, &code.to_string()), false), None);
        }
        let shortcut = recorder.key(key(6, "6"), false).unwrap();
        assert_eq!(shortcut.keys().len(), MOST_KEYS);
    }

    #[test]
    fn a_single_key_saves_as_before_and_a_combination_as_its_last_key_with_others() {
        let single = Shortcut::new(vec![key(V, "V")]).unwrap();
        let saved = serde_json::to_value(&single).unwrap();
        assert_eq!(
            saved,
            serde_json::json!({ "scancode": V, "name": "V", "trigger": "v" })
        );
        let old: Shortcut =
            serde_json::from_value(serde_json::json!({ "scancode": 47, "name": "V" })).unwrap();
        assert_eq!(old.keys()[0].scancode, 47);
        assert_eq!(old.keys()[0].trigger, None);

        let both = Shortcut::new(vec![key(M, "M"), key(D, "D")]).unwrap();
        let saved = serde_json::to_value(&both).unwrap();
        assert_eq!(saved["scancode"], D);
        assert_eq!(saved["with"][0]["scancode"], M);
        let read: Shortcut = serde_json::from_value(saved).unwrap();
        assert_eq!(read, both);
    }

    #[test]
    fn an_action_from_a_later_build_reads_as_unassigned() {
        let binding: Binding = serde_json::from_value(serde_json::json!({
            "id": 4, "action": "activate_overlay_chat", "keys": { "scancode": 47, "name": "V" }
        }))
        .unwrap();
        assert_eq!(binding.action, Action::Unassigned);
        assert_eq!(binding.shortcut_id(), "keybind-4");
        let unrecorded: Binding = serde_json::from_value(serde_json::json!({ "id": 1 })).unwrap();
        assert_eq!(unrecorded.keys, None);
        assert_eq!(
            serde_json::to_value(Binding {
                id: 2,
                action: Action::ToggleDeafen,
                keys: None,
                disabled: false,
            })
            .unwrap(),
            serde_json::json!({ "id": 2, "action": "toggle_deafen" })
        );
    }

    #[test]
    fn the_voice_and_video_actions_keep_their_names_and_holds() {
        for (action, saved) in [
            (Action::PushToTalkPriority, "push_to_talk_priority"),
            (Action::VoiceActivityPriority, "voice_activity_priority"),
            (Action::ToggleVoiceChannelChat, "toggle_voice_channel_chat"),
            (Action::ToggleCamera, "toggle_camera"),
            (Action::ToggleGoLive, "toggle_go_live"),
            (Action::ToggleStreamPause, "toggle_stream_pause"),
            (Action::PauseAll, "pause_all"),
            (Action::ToggleStreamDraw, "toggle_stream_draw"),
            (Action::ToggleStreamProof, "toggle_stream_proof"),
            (Action::DisconnectVoice, "disconnect_voice"),
            (Action::Soundboard, "soundboard"),
            (Action::SoundboardHold, "soundboard_hold"),
            (Action::SaveClip, "save_clip"),
            (Action::MarkMoment, "mark_moment"),
            (Action::SaveScreenshot, "save_screenshot"),
            (Action::ToggleOverlay, "toggle_overlay"),
            (Action::ToggleOverlayLock, "toggle_overlay_lock"),
            (Action::ToggleTtsPanel, "toggle_tts_panel"),
            (Action::ShowWindow, "show_window"),
            (Action::ToggleCommandPalette, "toggle_command_palette"),
            (Action::NextAccount, "next_account"),
            (Action::PreviousAccount, "previous_account"),
            (Action::NavigateToCall, "navigate_to_call"),
        ] {
            assert_eq!(serde_json::to_value(action).unwrap(), saved);
            let read: Action = serde_json::from_value(saved.into()).unwrap();
            assert_eq!(read, action);
            assert!(Action::OFFERED.contains(&action), "{saved} is offered");
            assert!(!action.description().is_empty());
        }
        let holding: Vec<Action> = Action::OFFERED
            .into_iter()
            .filter(|action| action.holds())
            .collect();
        assert_eq!(
            holding,
            [
                Action::PushToTalk,
                Action::PushToTalkPriority,
                Action::PushToMute,
                Action::VoiceActivityPriority,
                Action::SoundboardHold,
            ]
        );
        // Each holding action has a slot of its own.
        let mut slots: Vec<usize> = holding.iter().filter_map(|a| a.hold_slot()).collect();
        slots.sort_unstable();
        slots.dedup();
        assert_eq!(slots.len(), Action::HOLD_SLOTS);
        assert!(slots.iter().all(|&slot| slot < Action::HOLD_SLOTS));
        assert!(Action::PushToTalkPriority.talks() && !Action::VoiceActivityPriority.talks());
        let mut labels: Vec<&str> = Action::OFFERED.iter().map(|a| a.label()).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), Action::OFFERED.len(), "no two alike");
    }

    #[test]
    fn a_disabled_keybind_keeps_its_keys_and_an_enabled_one_saves_as_before() {
        let disabled: Binding = serde_json::from_value(serde_json::json!({
            "id": 3, "action": "toggle_camera", "keys": { "scancode": 47, "name": "V" },
            "disabled": true
        }))
        .unwrap();
        assert!(disabled.disabled);
        assert_eq!(disabled.action, Action::ToggleCamera);
        assert!(disabled.keys.is_some());
        let saved = serde_json::to_value(&disabled).unwrap();
        assert_eq!(saved["disabled"], true);
        let enabled = Binding {
            disabled: false,
            ..disabled
        };
        let saved = serde_json::to_value(&enabled).unwrap();
        assert!(saved.get("disabled").is_none(), "{saved}");
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn the_portal_is_offered_modifiers_then_one_key() {
        let shortcut = |keys: Vec<Key>| Shortcut::new(keys).unwrap().trigger();
        assert_eq!(shortcut(vec![key(V, "V")]), Some("v".into()));
        let ctrl = Key {
            scancode: RIGHT_CTRL,
            name: "Right Ctrl".into(),
            trigger: Some("Control_R".into()),
        };
        assert_eq!(shortcut(vec![ctrl.clone()]), Some("Control_R".into()));
        assert_eq!(
            shortcut(vec![key(M, "M"), ctrl, key(SHIFT, "Shift")]),
            Some("CTRL+SHIFT+m".into())
        );
        assert_eq!(shortcut(vec![key(M, "M"), key(V, "V")]), None);
    }

    #[test]
    fn notes_say_where_keybinds_work() {
        let mut status = Status {
            reach: Reach::Desktop,
            given: HashMap::from([
                (TALK_SHORTCUT.to_owned(), "Ctrl+V".to_owned()),
                ("keybind-2".to_owned(), String::new()),
            ]),
        };
        assert!(status.talk_note().contains("the shortcut Ctrl+V."));
        assert_eq!(
            status.given_note("keybind-2").as_deref(),
            Some("Your desktop hasn't allowed it yet.")
        );
        status.reach = Reach::Focused("Your desktop doesn't offer BACKCORD global shortcuts");
        assert_eq!(status.given_note("keybind-2"), None);
        assert_eq!(
            status.page_note(),
            "Your desktop doesn't offer BACKCORD global shortcuts, so keybinds work only while BACKCORD's window is in front."
        );
        status.reach = Reach::EverywhereBut("game.exe".into());
        assert!(status.talk_note().contains("while game.exe is in front"));
        assert_eq!(status.page_note(), status.talk_note());
    }
}
