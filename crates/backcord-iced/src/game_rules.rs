//! Per-game settings (Registered Games in Settings): what the person chose
//! for one game holds while that game runs: which notifications come, the
//! overlay, how loud people's voices are, push to talk or voice activity, and
//! the preset Go Live starts with. Off unless turned on.
//!
//! Nothing of theirs is changed for it. Each choice is only looked at where
//! it acts, over the person's own setting, and is written nowhere but in the
//! game's own rule: once the game closes, and after a crash too, everything
//! is as they had it. The stream's quality, which the voice worker remembers,
//! is lent (`voice::lend_quality`). Only the microphone is slower to follow:
//! it never opens by itself, so push to talk stays past its game to the
//! call's end, and comes before the first look for games ([`KEEPS`]).
//!
//! The games come from what the account's sharing finds running already
//! (`own_activity::running`), told as they change: nothing is looked for here.

use std::{cell::Cell, sync::Arc};

use backcord_core::{
    application::Action,
    backcord_discord::own_activity::{self, Running},
    chat::Alert,
    voice::{Command, StreamQuality},
};
use backcord_iced_kit::i18n::tr;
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
    /// The session that told of them.
    session: u64,
    /// The rule deciding the input mode, by its game and what it chose. A
    /// mode Toggle VAD put in its place lasts as long.
    decides: Option<(String, InputRule)>,
    wait: Wait,
    /// Counts the waits, so an earlier one's end doesn't end a later one.
    waits: u64,
    /// The quality last offered for a stream was a game's preset.
    offered: bool,
    lent: Option<Lent>,
}

/// The wait for a session's first look for games, in push to talk where a
/// rule may ask for it: a call joined again after a crash would otherwise
/// send before the game is found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Wait {
    #[default]
    Unasked,
    /// On, and whether [`LOOKS_WITHIN`] counts yet.
    On(bool),
    Over,
}

/// The longest the first look is waited for, once online or in a call.
const LOOKS_WITHIN: std::time::Duration = std::time::Duration::from_secs(10);

#[derive(Clone, Debug)]
pub enum Event {
    /// The games running now.
    Running(Running),
    /// The first look for games was waited for long enough, of the wait so
    /// numbered.
    Waited(u64),
}

// The window's thread's, the only one that asks: a call reads what comes of
// both from `backcord_core::push_to_talk`.
thread_local! {
    /// The input mode of the rule in force, by its [`InputRule::index`]:
    /// asked where only the layout is at hand.
    static INPUT: Cell<u8> = const { Cell::new(0) };
    /// What keeps calls in push to talk whatever else decides:
    /// [`AFTER_GAME`], [`FIRST_LOOK`] or both.
    static KEEPS: Cell<u8> = const { Cell::new(0) };
}
/// A game's push to talk ended in a call, until the call does.
const AFTER_GAME: u8 = 1;
/// The first look for games is waited for ([`Wait`]).
const FIRST_LOOK: u8 = 2;

/// Hears of the games running, while a rule waits for one.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let prefs = &app.layout.prefs;
    (prefs.per_game == Some(true) && !prefs.per_game_rules.is_empty())
        .then(|| Subscription::run(games).map(|games| Message::GameRules(Event::Running(games))))
}

/// The games running, at once and then as they change.
fn games() -> impl iced::futures::Stream<Item = Running> {
    let told = own_activity::running();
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
        Event::Running(now) => {
            let playing = &mut app.game_rules;
            if now.session != playing.session {
                playing.session = now.session;
                playing.wait = Wait::Unasked;
            }
            if now.looked {
                playing.wait = Wait::Over;
            }
            playing.running = now.games;
            app.sync()
        }
        Event::Waited(count) => {
            if count != app.game_rules.waits || app.game_rules.wait == Wait::Over {
                return Task::none();
            }
            app.game_rules.wait = Wait::Over;
            app.sync()
        }
    }
}

/// The rules of the games `running`, in their order. Of several, the first
/// that chooses something decides it, but for notifications and the input
/// mode, where the one that holds back more does.
fn in_force<'p>(prefs: &'p Prefs, running: &'p [String]) -> impl Iterator<Item = &'p GameRule> {
    let rules: &'p [GameRule] = if prefs.per_game == Some(true) {
        &prefs.per_game_rules
    } else {
        &[]
    };
    running.iter().filter_map(move |game| {
        rules
            .iter()
            .find(|rule| backcord_core::discord::same_activity(&rule.game, game))
    })
}

fn rules(app: &App) -> impl Iterator<Item = &GameRule> {
    in_force(&app.layout.prefs, &app.game_rules.running)
}

fn notices(app: &App) -> Notices {
    let chosen = |wanted| rules(app).any(|rule| rule.notices == wanted);
    if chosen(Notices::Nothing) {
        Notices::Nothing
    } else if chosen(Notices::Mentions) {
        Notices::Mentions
    } else {
        Notices::Usual
    }
}

fn overlay_rule(app: &App) -> OverlayRule {
    rules(app)
        .map(|rule| rule.overlay)
        .find(|overlay| *overlay != OverlayRule::Usual)
        .unwrap_or_default()
}

/// Whether the game running holds `alert` back.
pub fn holds(app: &App, alert: &Alert) -> bool {
    match notices(app) {
        Notices::Usual => false,
        Notices::Nothing => true,
        Notices::Mentions => !alert.call && !alert.mention,
    }
}

/// Whether the game running keeps calls from ringing.
pub fn holds_calls(app: &App) -> bool {
    notices(app) == Notices::Nothing
}

/// Whether calls have the overlay: as the game running says, else as
/// Settings do.
pub fn overlay(app: &App) -> bool {
    match overlay_rule(app) {
        OverlayRule::Usual => app.layout.overlay.enabled,
        OverlayRule::Shown => true,
        OverlayRule::Hidden => false,
    }
}

/// Whether the game running takes the overlay away.
pub fn hides_overlay(app: &App) -> bool {
    overlay_rule(app) == OverlayRule::Hidden
}

/// Whether the game running shows the overlay whatever Settings say.
pub fn shows_overlay(app: &App) -> bool {
    overlay_rule(app) == OverlayRule::Shown
}

/// Whether calls are in push to talk, `own` being what they'd be with no
/// game: the game's rule goes before the call's and Voice's.
pub fn push_to_talk(own: bool) -> bool {
    if KEEPS.get() != 0 {
        return true;
    }
    match InputRule::at(usize::from(INPUT.get())) {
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

/// Lets push to talk go where it was only kept: the person chose a mode by
/// hand.
pub fn release() {
    KEEPS.set(0);
}

/// Toggle VAD puts calls in push to talk, or takes them out, in place of
/// what a game decides, and changes no setting; false where no game decides.
pub fn toggle(talks: bool) -> bool {
    let kept = KEEPS.get() != 0;
    release();
    if INPUT.get() != InputRule::Usual as u8 {
        let mode = if talks {
            InputRule::PushToTalk
        } else {
            InputRule::VoiceActivity
        };
        INPUT.set(mode as u8);
        return true;
    }
    // Let go of, it may be enough.
    kept && !talks
}

/// After each change: the voices' loudness and the input mode follow the
/// rule in force, or go back to the person's own without one.
pub fn follow(app: &mut App) -> Task<Message> {
    let voices = rules(app)
        .map(|rule| rule.voices.min(MOST_VOICES))
        .find(|voices| *voices != USUAL_VOICES)
        .map_or(1.0, |voices| {
            backcord_core::volume::from_slider(f32::from(voices))
        });
    backcord_core::volume::set_game(voices);
    give_back(app);
    follow_input(app)
}

/// The rule deciding the input mode, by its game and choice.
fn input_rule(app: &App) -> Option<(&str, InputRule)> {
    let chosen = |input| {
        rules(app)
            .find(|rule| rule.input == input)
            .map(|rule| (rule.game.as_str(), input))
    };
    chosen(InputRule::PushToTalk)
        .filter(|_| has_talk_key(&app.layout))
        .or_else(|| chosen(InputRule::VoiceActivity))
}

fn follow_input(app: &mut App) -> Task<Message> {
    let before = (KEEPS.get(), INPUT.get());
    let mut tasks = vec![wait(app)];
    let own = app.layout.voice.input_mode == InputMode::PushToTalk;
    // Dropped, and about to be joined again by Anti-Disconnect, it's the
    // same call: its microphone mustn't come back open.
    let state = app.client.state();
    let calling = state.voice.active() || state.rejoining.is_some();
    if app.game_rules.decides.is_none() {
        INPUT.set(InputRule::Usual as u8);
    }
    let now = input_rule(app);
    let decided = &app.game_rules.decides;
    if decided
        .as_ref()
        .map(|(game, input)| (game.as_str(), *input))
        != now
    {
        // Voice activity chosen for the very game being played is the
        // person's word; anything else that ends push to talk isn't.
        let by_hand = now.is_some_and(|(game, input)| {
            input == InputRule::VoiceActivity
                && decided.as_ref().is_some_and(|(before, _)| before == game)
        });
        let now = now.map(|(game, input)| (game.to_owned(), input));
        INPUT.set(now.as_ref().map_or(InputRule::Usual, |(_, input)| *input) as u8);
        app.game_rules.decides = now;
        // What calls would be in with nothing keeping them.
        let kept = KEEPS.get();
        KEEPS.set(0);
        let under = crate::call_rules::push_to_talk(own);
        KEEPS.set(kept);
        if before.1 == InputRule::PushToTalk as u8
            && calling
            && !by_hand
            && kept & AFTER_GAME == 0
            && !under
        {
            KEEPS.set(kept | AFTER_GAME);
            tasks.push(app.shell.notices.note(
                tr("Still in push to talk"),
                tr("Your microphone never opens by itself, so this call stays in push to talk until it ends. Choose Voice activity in Voice & Video to switch now.").into(),
            ));
        }
    }
    if !calling {
        KEEPS.set(KEEPS.get() & !AFTER_GAME);
    }
    let after = (KEEPS.get(), INPUT.get());
    // Each time while something here decides: the voice settings applied
    // anew (an input profile) say their own.
    if after != (0, 0) || before != after {
        backcord_core::push_to_talk::set_on(crate::call_rules::push_to_talk(own));
    }
    if before != after {
        tasks.push(crate::keybinds::watch_keybinds(app));
    }
    Task::batch(tasks)
}

/// Waits in push to talk for a session's first look for games, where a rule
/// may ask for it, and no longer than [`LOOKS_WITHIN`].
fn wait(app: &mut App) -> Task<Message> {
    let state = app.client.state();
    let online = state.discord_online;
    let prefs = &app.layout.prefs;
    let may_ask = prefs.per_game == Some(true)
        && prefs
            .per_game_rules
            .iter()
            .any(|rule| rule.input == InputRule::PushToTalk)
        && has_talk_key(&app.layout)
        // Nothing is looked for with the game not shared.
        && !(online && !state.discord_show_game);
    let counts = online || state.voice.active();
    let let_go = KEEPS.get() & FIRST_LOOK == 0;
    let playing = &mut app.game_rules;
    match playing.wait {
        Wait::Unasked if may_ask => {
            KEEPS.set(KEEPS.get() | FIRST_LOOK);
            playing.wait = Wait::On(false);
        }
        Wait::On(_) if may_ask && !let_go => {}
        _ => {
            KEEPS.set(KEEPS.get() & !FIRST_LOOK);
            playing.wait = Wait::Over;
        }
    }
    if playing.wait != Wait::On(false) || !counts {
        return Task::none();
    }
    playing.wait = Wait::On(true);
    playing.waits += 1;
    let count = playing.waits;
    Task::perform(
        async { tokio::time::sleep(LOOKS_WITHIN).await },
        move |()| Message::GameRules(Event::Waited(count)),
    )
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
    let preset = rules(app).find_map(|rule| rule.stream.preset());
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

/// A quality was chosen by hand. With no stream going on it's the person's
/// own from now on, and nothing is lent over it any more.
pub fn quality_chosen(app: &mut App) {
    if app.client.state().voice.sharing.is_none() && app.game_rules.lent.take().is_some() {
        backcord_core::voice::lend_quality(false);
    }
}

/// Once the stream a preset was lent to is over, or its call is, the
/// person's own quality is back; at once where it never went live.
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
    let seen = lent.seen;
    let own = own_quality(app);
    // The call takes the quality lent and the stream in together: one
    // without the other is a stream that didn't start.
    if active && !seen && app.client.state().voice.quality == own {
        return;
    }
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
        assert_eq!(in_force(&prefs, &running).next(), None, "off at first");
        prefs.per_game = Some(true);
        assert_eq!(in_force(&prefs, &running).next(), Some(&rule), "case aside");
        assert_eq!(in_force(&prefs, &running[..1]).next(), None);
        assert_eq!(in_force(&prefs, &[]).next(), None);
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
