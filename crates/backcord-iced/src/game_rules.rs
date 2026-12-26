//! Per-game settings (Registered Games in Settings): what the person chose
//! for one game holds while that game runs: which notifications come, the
//! overlay, how loud people's voices are, push to talk or voice activity, and
//! the preset Go Live starts with. Off unless turned on.
//!
//! Nothing of theirs is changed for it. Each choice is only looked at where
//! it acts, over the person's own setting, and is written nowhere but in the
//! game's own rule: once the game closes, and after a crash too, everything
//! is as they had it. The stream's quality, which the voice worker remembers,
//! is lent (`voice::lend_quality`).
//!
//! The games come from what the account's sharing finds running already
//! (`own_activity::running`), told as they change: nothing is looked for here.

use std::sync::Arc;

use backcord_core::{
    application::Action,
    chat::Alert,
    voice::{Command, StreamQuality},
};
use backcord_iced_kit::{i18n::tr, shared::Shared};
use iced::{Subscription, Task};

use crate::{
    app::{App, Message},
    call::popups::share::Preset,
    layout::{InputMode, Layout, Prefs},
};

/// How loud voices are unless chosen, and at most, as people's own volumes
/// go on their sliders.
pub const USUAL_VOICES: u16 = 100;
pub const MOST_VOICES: u16 = 200;

/// A choice of a rule: its values, each with its label, the first of which
/// leaves the person's own setting as it is.
macro_rules! choice {
    ($(#[$about:meta])* $name:ident { $first:ident = $usual:literal, $($other:ident = $label:literal),+ $(,)? }) => {
        $(#[$about])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            #[default]
            $first,
            $($other),+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[Self::$first, $(Self::$other),+];
            const LABELS: &'static [&'static str] = &[$usual, $($label),+];

            pub fn index(self) -> usize {
                self as usize
            }

            /// The one at `index` of [`Self::ALL`]; the first past its end.
            pub fn at(index: usize) -> Self {
                Self::ALL.get(index).copied().unwrap_or_default()
            }

            /// Every label, translated.
            pub fn labels() -> Vec<&'static str> {
                Self::LABELS.iter().copied().map(tr).collect()
            }

            /// Its label, translated; none for the person's own setting.
            pub fn chosen(self) -> Option<&'static str> {
                (self != Self::default()).then(|| tr(Self::LABELS[self.index()]))
            }
        }
    };
}

choice! {
    /// Which notifications come.
    Notices {
        Usual = "As usual",
        Nothing = "No notifications",
        Mentions = "Only mentions and calls",
    }
}

choice! {
    /// The overlay in calls.
    OverlayRule {
        Usual = "As usual",
        Shown = "Shown",
        Hidden = "Hidden",
    }
}

choice! {
    /// How calls decide when to send the microphone.
    InputRule {
        Usual = "As usual",
        VoiceActivity = "Voice activity",
        PushToTalk = "Push to talk",
    }
}

choice! {
    /// The preset Go Live starts with.
    StreamRule {
        Usual = "As usual",
        Game = "Game",
        Film = "Film",
        Text = "Text",
    }
}

impl StreamRule {
    fn preset(self) -> Option<Preset> {
        match self {
            Self::Usual => None,
            Self::Game => Some(Preset::Game),
            Self::Film => Some(Preset::Film),
            Self::Text => Some(Preset::Text),
        }
    }
}

/// What's chosen for one game, as `per_game_rules` in `layout.json` keeps it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct GameRule {
    /// The game's name, as detection gives it; compared without case.
    pub game: String,
    pub notices: Notices,
    pub overlay: OverlayRule,
    /// How loud people's voices are, 0 to [`MOST_VOICES`], over each one's
    /// own volume.
    pub voices: u16,
    pub input: InputRule,
    pub stream: StreamRule,
}

impl Default for GameRule {
    fn default() -> Self {
        Self {
            game: String::new(),
            notices: Notices::default(),
            overlay: OverlayRule::default(),
            voices: USUAL_VOICES,
            input: InputRule::default(),
            stream: StreamRule::default(),
        }
    }
}

/// One of a rule's choices, by its place, or its voices' loudness and whether
/// the slider was let go of.
#[derive(Clone, Copy, Debug)]
pub enum Change {
    Notices(usize),
    Overlay(usize),
    Input(usize),
    Stream(usize),
    Voices(u32, bool),
}

impl GameRule {
    /// Takes `change` in; whether it's to be kept, or still being dragged.
    pub fn change(&mut self, change: Change) -> bool {
        match change {
            Change::Notices(at) => self.notices = Notices::at(at),
            Change::Overlay(at) => self.overlay = OverlayRule::at(at),
            Change::Input(at) => self.input = InputRule::at(at),
            Change::Stream(at) => self.stream = StreamRule::at(at),
            Change::Voices(value, done) => {
                self.voices = u16::try_from(value).map_or(MOST_VOICES, |v| v.min(MOST_VOICES));
                return done;
            }
        }
        true
    }

    /// What it changes, in few words.
    pub fn summary(&self) -> String {
        let voices = (self.voices != USUAL_VOICES)
            .then(|| format!("{}: {}%", tr("People's voices"), self.voices));
        let overlay = self
            .overlay
            .chosen()
            .map(|chosen| format!("{}: {chosen}", tr("Game Overlay")));
        let stream = self
            .stream
            .chosen()
            .map(|chosen| format!("{}: {chosen}", tr("Stream preset")));
        let parts: Vec<String> = [
            self.notices.chosen().map(str::to_owned),
            overlay,
            voices,
            self.input.chosen().map(str::to_owned),
            stream,
        ]
        .into_iter()
        .flatten()
        .collect();
        if parts.is_empty() {
            tr("As usual").to_owned()
        } else {
            parts.join(" · ")
        }
    }
}

/// The person's own stream quality, while a game's preset stands in for it.
struct Lent {
    own: StreamQuality,
    /// The stream was seen going on, so its end is one.
    seen: bool,
}

/// The games running, and what the rule in force borrowed.
#[derive(Default)]
pub struct Playing {
    running: Arc<[String]>,
    /// The quality last offered for a stream was a game's preset.
    offered: bool,
    lent: Option<Lent>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// The games running now, by name.
    Running(Arc<[String]>),
}

/// The input mode of the rule in force, by its [`InputRule::index`]: asked
/// where only the layout is at hand.
static INPUT: Shared<u8> = Shared::<u8>::new(0);

/// Hears of the games running, while a rule waits for one.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let prefs = &app.layout.prefs;
    (prefs.per_game == Some(true) && !prefs.per_game_rules.is_empty())
        .then(|| Subscription::run(games).map(|games| Message::GameRules(Event::Running(games))))
}

/// The games running, at once and then as they change.
fn games() -> impl iced::futures::Stream<Item = Arc<[String]>> {
    let told = backcord_core::backcord_discord::own_activity::running();
    iced::futures::stream::unfold((told, true), |(mut told, first)| async move {
        if !first {
            told.changed().await.ok()?;
        }
        let games = told.borrow_and_update().clone();
        Some((games, (told, false)))
    })
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Running(games) => {
            if app.game_rules.running == games {
                return Task::none();
            }
            app.game_rules.running = games;
            app.sync()
        }
    }
}

/// The rule of the first game `running` that has one.
fn in_force<'p>(prefs: &'p Prefs, running: &[String]) -> Option<&'p GameRule> {
    if prefs.per_game != Some(true) {
        return None;
    }
    running.iter().find_map(|game| {
        prefs
            .per_game_rules
            .iter()
            .find(|rule| backcord_core::discord::same_activity(&rule.game, game))
    })
}

fn rule(app: &App) -> Option<&GameRule> {
    in_force(&app.layout.prefs, &app.game_rules.running)
}

/// Whether the game running holds `alert` back.
pub fn holds(app: &App, alert: &Alert) -> bool {
    match rule(app).map(|rule| rule.notices) {
        None | Some(Notices::Usual) => false,
        Some(Notices::Nothing) => true,
        Some(Notices::Mentions) => !alert.call && !alert.mention,
    }
}

/// Whether the game running keeps calls from ringing.
pub fn holds_calls(app: &App) -> bool {
    rule(app).is_some_and(|rule| rule.notices == Notices::Nothing)
}

/// Whether calls have the overlay: as the game running says, else as
/// Settings do.
pub fn overlay(app: &App) -> bool {
    match rule(app).map(|rule| rule.overlay) {
        None | Some(OverlayRule::Usual) => app.layout.overlay.enabled,
        Some(OverlayRule::Shown) => true,
        Some(OverlayRule::Hidden) => false,
    }
}

/// Whether the game running takes the overlay away.
pub fn hides_overlay(app: &App) -> bool {
    rule(app).is_some_and(|rule| rule.overlay == OverlayRule::Hidden)
}

/// Whether calls are in push to talk, `own` being what they'd be with no
/// game: the game's rule goes before the call's and Voice's.
pub fn push_to_talk(own: bool) -> bool {
    match InputRule::at(usize::from(INPUT.load())) {
        InputRule::Usual => own,
        InputRule::VoiceActivity => false,
        InputRule::PushToTalk => true,
    }
}

/// Whether a key talks in push to talk. Without one a rule's push to talk
/// would only mute.
pub fn has_talk_key(layout: &Layout) -> bool {
    layout.voice.push_to_talk_key.is_some()
        || layout
            .keybinds
            .iter()
            .any(|binding| !binding.disabled && binding.keys.is_some() && binding.action.talks())
}

/// After each change: the voices' loudness and the input mode follow the
/// rule in force, or go back to the person's own without one.
pub fn follow(app: &mut App) -> Task<Message> {
    let (voices, input) = match rule(app) {
        None => (1.0, InputRule::Usual),
        Some(rule) => (
            backcord_core::volume::from_slider(f32::from(rule.voices.min(MOST_VOICES))),
            match rule.input {
                InputRule::PushToTalk if !has_talk_key(&app.layout) => InputRule::Usual,
                input => input,
            },
        ),
    };
    backcord_core::volume::set_game(voices);
    give_back(app);
    let input = input as u8;
    if INPUT.load() == input {
        // The voice settings applied anew (an input profile) say their own.
        if input != InputRule::Usual as u8 {
            backcord_core::push_to_talk::set_on(push_to_talk(false));
        }
        return Task::none();
    }
    INPUT.store(input);
    let own = app.layout.voice.input_mode == InputMode::PushToTalk;
    backcord_core::push_to_talk::set_on(crate::call_rules::push_to_talk(own));
    crate::keybinds::watch_keybinds(app)
}

/// The person's own stream quality, whatever is lent; whether the pointer
/// shows is no preset's, so it stays as it's chosen now.
fn own_quality(app: &App) -> StreamQuality {
    let now = app.client.state().voice.quality;
    app.game_rules
        .lent
        .as_ref()
        .map_or(now, |lent| StreamQuality {
            cursor: now.cursor,
            ..lent.own
        })
}

/// The quality a stream about to be chosen starts with: the preset of the
/// game running over the person's own, or that of the stream going on.
pub fn offered(app: &mut App) -> StreamQuality {
    let voice = &app.client.state().voice;
    if voice.sharing.is_some() {
        let quality = voice.quality;
        // Should it end meanwhile, what's lent goes live anew as lent.
        app.game_rules.offered = app.game_rules.lent.is_some();
        return quality;
    }
    let own = own_quality(app);
    let preset = rule(app).and_then(|rule| rule.stream.preset());
    app.game_rules.offered = preset.is_some();
    preset.map_or(own, |preset| preset.over(own))
}

/// A stream goes live at the quality [`offered`], or as changed since. From a
/// game's preset it's that stream's alone, and the person's own is kept.
pub fn going_live(app: &mut App) {
    let lends = std::mem::take(&mut app.game_rules.offered);
    app.game_rules.lent = lends.then(|| Lent {
        own: own_quality(app),
        seen: false,
    });
    backcord_core::voice::lend_quality(lends);
}

/// Once the stream a preset was lent to is over, or its call is, the
/// person's own quality is back.
fn give_back(app: &mut App) {
    let voice = &app.client.state().voice;
    let (sharing, active) = (voice.sharing.is_some(), voice.active());
    let Some(lent) = &mut app.game_rules.lent else {
        return;
    };
    if sharing {
        lent.seen = true;
        return;
    }
    if active && !lent.seen {
        return;
    }
    let own = own_quality(app);
    app.game_rules.lent = None;
    backcord_core::voice::lend_quality(false);
    app.client
        .dispatch(Action::Voice(Command::StreamQuality(own)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_games_rule_holds_only_while_on_and_it_runs() {
        let rule = GameRule {
            game: "Chess".into(),
            ..GameRule::default()
        };
        let mut prefs = Prefs {
            per_game_rules: vec![rule.clone()],
            ..Prefs::default()
        };
        let running = ["Other".to_owned(), " chess ".to_owned()];
        assert_eq!(in_force(&prefs, &running), None, "off unless turned on");
        prefs.per_game = Some(true);
        assert_eq!(in_force(&prefs, &running), Some(&rule), "case aside");
        assert_eq!(in_force(&prefs, &running[..1]), None);
        assert_eq!(in_force(&prefs, &[]), None);
    }

    #[test]
    fn a_rule_reads_with_what_it_leaves_out_as_usual() {
        let rule: GameRule =
            serde_json::from_str(r#"{"game": "Chess", "notices": "mentions"}"#).unwrap();
        assert_eq!(
            rule,
            GameRule {
                game: "Chess".into(),
                notices: Notices::Mentions,
                ..GameRule::default()
            }
        );
        assert_eq!(rule.voices, USUAL_VOICES);
    }

    #[test]
    fn every_choice_is_found_by_its_place() {
        for (index, notices) in Notices::ALL.iter().enumerate() {
            assert_eq!(notices.index(), index);
            assert_eq!(Notices::at(index), *notices);
        }
        assert_eq!(StreamRule::at(99), StreamRule::Usual);
        assert_eq!(StreamRule::ALL.len(), StreamRule::labels().len());
        assert_eq!(InputRule::Usual.chosen(), None);
        assert_eq!(InputRule::PushToTalk.chosen(), Some(tr("Push to talk")));
    }
}
