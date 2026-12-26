//! Game Activity: the games BACKCORD knows and the ones added by hand.

use backcord_core::application::Action;
use iced::{
    Alignment, Element, Length,
    widget::{column, row, text},
};

use super::{GameDraft, GameEvent};
use crate::settings::{Event, Page, Settings};
use crate::{
    app::Message,
    controls::{Kind, action, choices, slider},
    ctx::Cx,
    form::{self, switch},
    game_rules::{self, Change, GameRule, InputRule, Notices, OverlayRule, StreamRule},
};

/// Status while playing's choices: each label, in the order of
/// `application::STATUSES_WHILE_PLAYING`.
const PLAYING_STATUSES: [&str; 3] = ["Do Not Disturb", "Idle", "Invisible"];

/// Hands Discord's side Ignore Activities' lists.
pub fn ignored_activities(prefs: &crate::layout::Prefs) {
    let only = prefs.only_allowed_activities;
    let names = if only {
        &prefs.allowed_activities
    } else {
        &prefs.ignored_activities
    };
    backcord_core::discord::set_ignored_activities(names, only);
}

/// Whether `name` shows on the profile, as Ignore Activities' lists say.
fn activity_shown(prefs: &crate::layout::Prefs, name: &str) -> bool {
    let same = |listed: &String| backcord_core::discord::same_activity(listed, name);
    if prefs.only_allowed_activities {
        prefs.allowed_activities.iter().any(same)
    } else {
        !prefs.ignored_activities.iter().any(same)
    }
}

/// A custom game's name, at its longest.
pub(super) const GAME_NAME: usize = 128;

pub(super) fn game_message(event: GameEvent) -> Message {
    Message::Settings(Event::Game(event))
}

/// Saves a game: both parts needed, without line breaks, the name at most
/// 128 characters; another entry for the same executable gives way to this
/// one. False when it can't be saved.
pub fn save_game(
    games: &mut Vec<(String, String)>,
    editing: Option<usize>,
    executable: &str,
    name: &str,
) -> bool {
    let (executable, name) = (executable.trim(), name.trim());
    if executable.is_empty()
        || name.is_empty()
        || executable.len() > 4096
        || name.chars().count() > GAME_NAME
        || executable.chars().any(char::is_control)
        || name.chars().any(char::is_control)
    {
        return false;
    }
    let editing = editing.filter(|&index| index < games.len());
    let same = games
        .iter()
        .position(|(other, _)| other == executable)
        .filter(|&same| Some(same) != editing);
    let entry = (executable.to_owned(), name.to_owned());
    match (editing, same) {
        (Some(index), same) => {
            games[index] = entry;
            if let Some(same) = same {
                games.remove(same);
            }
        }
        (None, Some(same)) => games[same] = entry,
        (None, None) => games.push(entry),
    }
    true
}

impl Settings {
    pub(in crate::settings) fn game_event(&mut self, event: GameEvent, cx: &mut Cx<'_>) {
        let draft = &mut self.game;
        match event {
            GameEvent::Show(on) => cx.dispatch(Action::ShowGame(on)),
            GameEvent::StatusWhilePlaying(on) => {
                cx.layout.prefs.status_while_playing = on;
                cx.keep("status_while_playing", on);
                cx.dispatch(Action::StatusWhilePlaying(
                    cx.layout.prefs.status_while_playing(),
                ));
            }
            GameEvent::PlayingStatus(at) => {
                let Some(status) = backcord_core::application::STATUSES_WHILE_PLAYING.get(at)
                else {
                    return;
                };
                cx.layout.prefs.playing_status = Some((*status).to_owned());
                cx.keep("playing_status", status);
                cx.dispatch(Action::StatusWhilePlaying(
                    cx.layout.prefs.status_while_playing(),
                ));
            }
            GameEvent::ShowActivity(name, show) => {
                let prefs = &mut cx.layout.prefs;
                let (list, key, listed) = if prefs.only_allowed_activities {
                    (&mut prefs.allowed_activities, "allowed_activities", show)
                } else {
                    (&mut prefs.ignored_activities, "ignored_activities", !show)
                };
                list.retain(|other| !backcord_core::discord::same_activity(other, &name));
                if listed {
                    list.push(name);
                }
                let kept = list.clone();
                ignored_activities(prefs);
                cx.keep(key, kept);
            }
            GameEvent::OnlyAllowed(on) => {
                cx.layout.prefs.only_allowed_activities = on;
                ignored_activities(&cx.layout.prefs);
                cx.keep("only_allowed_activities", on);
            }
            GameEvent::PerGame(on) => {
                self.game_rule = None;
                cx.layout.prefs.per_game = Some(on);
                cx.keep("per_game", on);
                cx.touch();
            }
            GameEvent::AddRule(name) => {
                let rules = &mut cx.layout.prefs.per_game_rules;
                let name = name.trim();
                let known =
                    |rule: &GameRule| backcord_core::discord::same_activity(&rule.game, name);
                if name.is_empty() || rules.iter().any(known) {
                    return;
                }
                rules.push(GameRule {
                    game: name.to_owned(),
                    ..GameRule::default()
                });
                self.game_rule = Some(rules.len() - 1);
                cx.keep("per_game_rules", &cx.layout.prefs.per_game_rules);
                cx.touch();
            }
            GameEvent::OpenRule(index) => self.game_rule = index,
            GameEvent::Rule(index, change) => {
                let Some(rule) = cx.layout.prefs.per_game_rules.get_mut(index) else {
                    return;
                };
                if rule.change(change) {
                    cx.keep("per_game_rules", &cx.layout.prefs.per_game_rules);
                }
                cx.touch();
            }
            GameEvent::RemoveRule(index) => {
                self.game_rule = None;
                let rules = &mut cx.layout.prefs.per_game_rules;
                if index < rules.len() {
                    rules.remove(index);
                    cx.keep("per_game_rules", &cx.layout.prefs.per_game_rules);
                    cx.touch();
                }
            }
            GameEvent::Executable(text) => draft.executable = text,
            GameEvent::Name(text) => draft.name = text,
            GameEvent::Edit(index) => {
                if let Some((executable, name)) = cx.layout.prefs.game_executables.get(index) {
                    *draft = GameDraft {
                        executable: executable.clone(),
                        name: name.clone(),
                        editing: Some(index),
                        invalid: false,
                    };
                }
            }
            GameEvent::Remove(index) => {
                *draft = GameDraft::default();
                let games = &mut cx.layout.prefs.game_executables;
                if index < games.len() {
                    games.remove(index);
                    games_changed(cx);
                }
            }
            GameEvent::Cancel => *draft = GameDraft::default(),
            GameEvent::Save => {
                let editing = draft.editing;
                let saved = save_game(
                    &mut cx.layout.prefs.game_executables,
                    editing,
                    &draft.executable,
                    &draft.name,
                );
                if saved {
                    *draft = GameDraft::default();
                    games_changed(cx);
                } else {
                    draft.invalid = true;
                }
            }
        }
    }
}

/// Keeps the custom games, and detection takes them at once.
fn games_changed(cx: &Cx<'_>) {
    let games = &cx.layout.prefs.game_executables;
    cx.keep("game_executables", games);
    backcord_core::discord::set_custom_games(games);
}

impl<'a> Page<'a> {
    pub(in crate::settings) fn games_page(self) -> Element<'a, Message> {
        let settings = self.s;
        let theme = self.cx.look.theme;
        let state = self.cx.state;
        let linked = self.linked();
        let draft = &settings.game;
        let shown = state.discord_show_game;
        let mut parts = vec![
            form::title(theme, backcord_iced_kit::i18n::tr("Registered Games")),
            switch(
                backcord_iced_kit::i18n::tr("Share the game you play"),
                shown,
                linked.then(|| Message::Settings(Event::Game(GameEvent::Show(!shown)))),
            )
            .description(backcord_iced_kit::i18n::tr("BACKCORD looks for games among the programs running, and on Linux takes the Rich Presence games send. Your Discord account keeps this setting, so it's the same in Discord's apps."))
            .locked(backcord_iced_kit::i18n::tr("Link a Discord account first."))
            .view(self.cx.look),
        ];
        self.playing_parts(&mut parts, linked);
        parts.extend([
            form::heading(theme, backcord_iced_kit::i18n::tr("CUSTOM GAMES")),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr("Name a game by its executable, a file name or a full path, and what to show after Playing. These come before the games BACKCORD knows, but a game's Rich Presence comes first."),
            ),
        ]);
        for (index, (executable, name)) in self.cx.layout.prefs.game_executables.iter().enumerate()
        {
            parts.push(
                column![
                    row![
                        iced::widget::container(
                            crate::elide::elide(name.as_str())
                                .size(16)
                                .color(theme.text)
                        )
                        .width(Length::Fill),
                        action(
                            theme,
                            backcord_iced_kit::i18n::tr("Edit"),
                            Kind::Plain,
                            Some(game_message(GameEvent::Edit(index)))
                        )
                        .small(),
                        action(
                            theme,
                            backcord_iced_kit::i18n::tr("Remove"),
                            Kind::Plain,
                            Some(game_message(GameEvent::Remove(index)))
                        )
                        .small()
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    // A path has no space to wrap at.
                    text(executable.as_str())
                        .size(12)
                        .color(theme.muted)
                        .wrapping(text::Wrapping::WordOrGlyph)
                ]
                .spacing(4)
                .into(),
            );
        }
        parts.push(
            form::field(
                theme,
                "settings-game-executable",
                backcord_iced_kit::i18n::tr("Executable name or full path"),
                &draft.executable,
            )
            .on_input(|text| game_message(GameEvent::Executable(text)))
            .into(),
        );
        parts.push(
            form::field(
                theme,
                "settings-game-name",
                backcord_iced_kit::i18n::tr("Text after Playing (up to 128 characters)"),
                &draft.name,
            )
            .on_input(|text| game_message(GameEvent::Name(text)))
            .into(),
        );
        if draft.invalid {
            parts.push(form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Enter an executable and a name of up to 128 characters, without line breaks.",
                ),
            ));
        }
        let ready = !draft.executable.is_empty() && !draft.name.is_empty();
        let mut buttons = vec![
            action(
                theme,
                if draft.editing.is_some() {
                    backcord_iced_kit::i18n::tr("Save game")
                } else {
                    backcord_iced_kit::i18n::tr("Add game")
                },
                Kind::Plain,
                ready.then(|| game_message(GameEvent::Save)),
            )
            .into(),
        ];
        if draft.editing.is_some() {
            buttons.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Cancel"),
                    Kind::Plain,
                    Some(game_message(GameEvent::Cancel)),
                )
                .into(),
            );
        }
        parts.push(form::buttons(buttons));
        parts.push(self.page_reset(crate::settings::Section::Games));
        form::page(parts)
    }

    /// Per-game settings: its switch, a row for each game with its choices
    /// under the one open, and the games found or named that have none yet,
    /// each to add.
    fn rule_parts(&self, parts: &mut Vec<Element<'a, Message>>) {
        let tr = backcord_iced_kit::i18n::tr;
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = prefs.per_game == Some(true);
        parts.push(
            switch(
                tr("Per-game settings"),
                on,
                Some(game_message(GameEvent::PerGame(!on))),
            )
            .description(tr("What you choose for a game holds while it runs, and once it closes everything is as you had it: your own settings never change. It needs Share the game you play, which is what finds games."))
            .view(self.cx.look),
        );
        if !on {
            return;
        }
        let rules = &prefs.per_game_rules;
        for (index, rule) in rules.iter().enumerate() {
            let open = self.s.game_rule == Some(index);
            let (label, next) = if open {
                (tr("Done"), None)
            } else {
                (tr("Edit"), Some(index))
            };
            let mut game: Vec<Element<'a, Message>> = vec![
                row![
                    iced::widget::container(
                        crate::elide::elide(rule.game.as_str())
                            .size(16)
                            .color(theme.text)
                    )
                    .width(Length::Fill),
                    action(
                        theme,
                        label,
                        Kind::Plain,
                        Some(game_message(GameEvent::OpenRule(next)))
                    )
                    .small(),
                    action(
                        theme,
                        tr("Remove"),
                        Kind::Plain,
                        Some(game_message(GameEvent::RemoveRule(index)))
                    )
                    .small()
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
                form::note(theme, rule.summary()),
            ];
            if open {
                self.rule_choices(index, rule, &mut game);
            }
            parts.push(form::group(game));
        }
        // Those to add: found running since the start, or named by hand.
        let seen = backcord_core::discord::seen_activities();
        let named = prefs.game_executables.iter().map(|(_, name)| name);
        let mut names: Vec<&str> = Vec::new();
        for name in seen.iter().chain(named).map(|name| name.trim()) {
            let same = |known: &str| backcord_core::discord::same_activity(known, name);
            if !name.is_empty()
                && !names.iter().any(|known| same(known))
                && !rules.iter().any(|rule| same(&rule.game))
            {
                names.push(name);
            }
        }
        parts.push(form::note(
            theme,
            if names.is_empty() {
                tr("Start a game, and it shows here to add. One BACKCORD doesn't know can be named under Custom games.")
            } else {
                tr("Games seen since BACKCORD started, and those you named:")
            },
        ));
        for name in names {
            parts.push(
                row![
                    iced::widget::container(
                        crate::elide::elide(name.to_owned())
                            .size(16)
                            .color(theme.text)
                    )
                    .width(Length::Fill),
                    action(
                        theme,
                        tr("Add"),
                        Kind::Plain,
                        Some(game_message(GameEvent::AddRule(name.to_owned())))
                    )
                    .small()
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
            );
        }
    }

    /// The choices of the game at `index`, each with its name over it.
    fn rule_choices(&self, index: usize, rule: &GameRule, game: &mut Vec<Element<'a, Message>>) {
        let tr = backcord_iced_kit::i18n::tr;
        let theme = self.cx.look.theme;
        let change = move |change: Change| game_message(GameEvent::Rule(index, change));
        let name = |label: &'static str| -> Element<'a, Message> {
            text(tr(label)).size(14).color(theme.text).into()
        };
        game.push(name("Notifications"));
        game.push(choices(
            theme,
            &Notices::labels(),
            rule.notices.index(),
            move |at| change(Change::Notices(at)),
        ));
        if rule.notices == Notices::Nothing {
            game.push(form::note(
                theme,
                tr("Calls don't ring either. They still show in BACKCORD's window."),
            ));
        }
        game.push(name("Game Overlay"));
        game.push(choices(
            theme,
            &OverlayRule::labels(),
            rule.overlay.index(),
            move |at| change(Change::Overlay(at)),
        ));
        let voices = u32::from(rule.voices);
        game.push(
            slider(
                tr("People's voices"),
                voices,
                u32::from(game_rules::MOST_VOICES),
                move |value| change(Change::Voices(value, false)),
            )
            .on_release(change(Change::Voices(voices, true)))
            .typed(move |value| change(Change::Voices(value, true)))
            .resets(u32::from(game_rules::USUAL_VOICES))
            .view(theme),
        );
        game.push(name("Input mode"));
        game.push(choices(
            theme,
            &InputRule::labels(),
            rule.input.index(),
            move |at| change(Change::Input(at)),
        ));
        if rule.input == InputRule::PushToTalk && !game_rules::has_talk_key(self.cx.layout) {
            game.push(form::note(
                theme,
                tr("Push to talk has no key yet, so your input mode stays as it is. Choose a key in Voice & Video."),
            ));
        }
        game.push(name("Stream preset"));
        game.push(choices(
            theme,
            &StreamRule::labels(),
            rule.stream.index(),
            move |at| change(Change::Stream(at)),
        ));
        if rule.stream != StreamRule::Usual {
            game.push(form::note(
                theme,
                tr("Go Live starts with it. What you change there is for that stream alone, and your own quality comes back after it."),
            ));
        }
    }

    /// Status while playing, and Ignore Activities' list: each game and
    /// activity seen this run or listed, with a switch that shows it.
    fn playing_parts(&self, parts: &mut Vec<Element<'a, Message>>, linked: bool) {
        let tr = backcord_iced_kit::i18n::tr;
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = prefs.status_while_playing;
        parts.push(
            switch(
                tr("Status while playing"),
                on,
                linked.then(|| game_message(GameEvent::StatusWhilePlaying(!on))),
            )
            .description(tr("While a game plays, your status turns to the one chosen here, and goes back to the one before once it stops, unless you changed it meanwhile. Invisible stays invisible. It needs Share the game you play."))
            .locked(tr("Link a Discord account first."))
            .view(self.cx.look),
        );
        if on {
            let chosen = prefs.status_while_playing().unwrap_or_default();
            let current = backcord_core::application::STATUSES_WHILE_PLAYING
                .iter()
                .position(|status| *status == chosen)
                .unwrap_or(0);
            parts.push(choices(theme, &PLAYING_STATUSES.map(tr), current, |at| {
                game_message(GameEvent::PlayingStatus(at))
            }));
        }
        self.rule_parts(parts);
        parts.push(form::heading(theme, tr("ACTIVITIES SHOWN")));
        parts.push(form::note(
            theme,
            tr("The games and activities seen since BACKCORD started, and those you chose. One turned off never shows on your profile: the next game found shows instead. Your Custom Activity always shows."),
        ));
        let only = prefs.only_allowed_activities;
        parts.push(
            switch(
                tr("Show only the ones turned on"),
                only,
                Some(game_message(GameEvent::OnlyAllowed(!only))),
            )
            .description(tr("Every other game and activity stays off your profile."))
            .view(self.cx.look),
        );
        let seen = backcord_core::discord::seen_activities();
        let mut names: Vec<&str> = Vec::new();
        let listed = prefs
            .ignored_activities
            .iter()
            .chain(&prefs.allowed_activities);
        for name in seen.iter().chain(listed).map(|name| name.trim()) {
            if !name.is_empty()
                && !names
                    .iter()
                    .any(|known| backcord_core::discord::same_activity(known, name))
            {
                names.push(name);
            }
        }
        if names.is_empty() {
            parts.push(form::note(theme, tr("No game seen yet.")));
        }
        for name in names {
            let shown = activity_shown(prefs, name);
            parts.push(
                switch(
                    name.to_owned(),
                    shown,
                    Some(game_message(GameEvent::ShowActivity(
                        name.to_owned(),
                        !shown,
                    ))),
                )
                .view(self.cx.look),
            );
        }
    }
}
