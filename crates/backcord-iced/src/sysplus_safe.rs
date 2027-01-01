//! Safe Mode and the culprit finder, in the window.
//!
//! Safe Mode (`--safe-mode`, Plugins' Restart in Safe Mode, or three
//! starts in a row that didn't last: `backcord_core::sysplus_safe`) turns
//! every plugin card and custom plug-in off for the run and shows the
//! default theme, without keeping any of it: `layout.json` holds the
//! switches it turned off as they were, whatever is done to them meanwhile.
//!
//! The culprit finder turns half of the plugins that were on off, asks
//! whether the problem still happens, and goes on with the half the answer
//! leaves until one plugin is left, which it offers to turn off. Those it
//! turns off are off in the settings, so a restart finds them so, with its
//! place in a file; as it ends, or is cancelled, every plugin is as it was.
//! Two starts in a row that don't last while it asks count as "it still
//! happens".

use backcord_core::sysplus_safe::{self as core, CUSTOM, Culprit};
use iced::{
    Alignment, Element, Length, Task,
    widget::{container, row, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    pictures::Icon,
    settings::{Event as Settings, Pref},
    style::fill,
};

/// What the banner says in Safe Mode.
pub const SAFE: &str = "Safe Mode — plugins and themes are off";
/// Plugins' note when the finder has nothing to look among.
pub const NOTHING_ON: &str = "No plugin is on: there's nothing to look among.";
/// What the banner says once the problem stayed with every plugin off.
pub const CLEARED: &str = "The problem happens with every plugin off: no plugin makes it.";

/// Safe Mode, the search, and what Keep Awake in Calls last asked for.
#[derive(Default)]
pub struct State {
    /// This run is in Safe Mode.
    pub safe: bool,
    /// The plugins Safe Mode turned off for the run, by key.
    pub masked: Vec<String>,
    /// The culprit finder's search, while one goes on.
    pub culprit: Option<Culprit>,
    /// The name of the plugin it found.
    pub found_name: String,
    /// What Plugins says under the buttons.
    pub note: Option<&'static str>,
    /// Keep Awake in Calls holds the system awake, and the display too.
    pub awake: Option<bool>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Restarts as usual, out of Safe Mode.
    ExitSafe,
    RestartSafe,
    FindCulprit,
    /// Whether the problem still happens.
    Answer(bool),
    /// Ends the search, every plugin as it was.
    Cancel,
    /// Ends it with the plugin found turned off.
    TurnOff,
    /// Restarts with the search going on.
    Restart,
}

/// A plugin card's name in the finder's lists: its switch's preference
/// without what it sets, the same in every language.
pub fn key(flip: &Pref) -> String {
    format!("{flip:?}").replace("true", "").replace("false", "")
}

/// A plugin card's switch: its key, its name, whether it's on, and the
/// preference that flips it.
struct Switch {
    key: String,
    name: String,
    on: bool,
    flip: Pref,
}

fn switches(app: &App) -> Vec<Switch> {
    crate::settings::plugin_switches(app.ctx())
        .into_iter()
        .map(|switch| Switch {
            key: key(&switch.flip),
            name: switch.name,
            on: switch.on,
            flip: switch.flip,
        })
        .collect()
}

/// Flips the plugin cards that aren't as `wanted` says, by their keys, as
/// their switches do; a card it gives none for stays as it is.
fn flip_to(app: &mut App, wanted: impl Fn(&str) -> Option<bool>) -> Task<Message> {
    let mut tasks = Vec::new();
    // Twice, for a switch another one's change turned back.
    for _ in 0..2 {
        let flips: Vec<Pref> = switches(app)
            .into_iter()
            .filter(|switch| wanted(&switch.key).is_some_and(|on| on != switch.on))
            .map(|switch| switch.flip)
            .collect();
        if flips.is_empty() {
            break;
        }
        for flip in flips {
            tasks.push(app.settings_apply(Settings::Pref(flip)));
        }
    }
    Task::batch(tasks)
}

/// As the window opens: Safe Mode when this start is in it, or else the
/// search a restart left, where it was.
pub fn boot(app: &mut App) -> Task<Message> {
    let root = app.client.root().to_owned();
    // A chat window (Pop Out Chat) follows the main window's: Safe Mode
    // with it, and the custom plug-ins its search keeps off; the search
    // and its file are the main window's, whose settings it read.
    if crate::chatwin::is_child() {
        if core::active() {
            return enter(app);
        }
        let held = Culprit::read(&root)
            .filter(|culprit| culprit.applied)
            .map(|culprit| culprit.custom_off())
            .unwrap_or_default();
        if !held.is_empty() {
            core::hold(held);
            backcord_core::plugins::rescan();
        }
        return Task::none();
    }
    if core::active() {
        // A search that turned nothing off yet is asked for again from here.
        if Culprit::read(&root).is_some_and(|culprit| !culprit.applied) {
            Culprit::forget(&root);
        }
        return enter(app);
    }
    let Some(mut culprit) = Culprit::read(&root) else {
        return Task::none();
    };
    if culprit.applied && culprit.asking() && core::failed_starts() >= 2 {
        tracing::warn!("two starts didn't last: the culprit finder takes it as still happening");
        culprit.answer(true);
        core::settled(&root);
    }
    culprit.applied = true;
    culprit.write(&root);
    app.sysplus.culprit = Some(culprit);
    let task = apply(app);
    name_found(app);
    task
}

/// Turns every plugin card off and shows the default theme, for this run
/// only: nothing of it is written.
pub fn enter(app: &mut App) -> Task<Message> {
    let on: Vec<String> = switches(app)
        .into_iter()
        .filter(|switch| switch.on)
        .map(|switch| switch.key)
        .collect();
    crate::layout::sysplus_hold(true);
    let task = flip_to(app, |_| Some(false));
    crate::layout::sysplus_hold(false);
    app.sysplus.safe = true;
    app.sysplus.masked = on;
    // The default theme, the chosen one and a color theme kept in the file.
    app.themes.chosen = None;
    app.themes.here = None;
    app.layout.prefs.colour_theme = None;
    let theme = app.themes.shown();
    app.show_theme(theme);
    task
}

/// Turns the plugins on and off as the search has them now.
fn apply(app: &mut App) -> Task<Message> {
    let Some(culprit) = app.sysplus.culprit.clone() else {
        return Task::none();
    };
    let task = flip_to(app, |key| culprit.wanted_on(key));
    core::hold(culprit.custom_off());
    backcord_core::plugins::rescan();
    task
}

/// The plugins on, by key: the cards', then the custom plug-ins'.
fn plugins_on(app: &App) -> Vec<String> {
    let mut on: Vec<String> = if app.sysplus.safe {
        app.sysplus.masked.clone()
    } else {
        switches(app)
            .into_iter()
            .filter(|switch| switch.on)
            .map(|switch| switch.key)
            .collect()
    };
    on.extend(
        backcord_core::plugins::list()
            .into_iter()
            .filter(|plugin| plugin.enabled)
            .map(|plugin| format!("{CUSTOM}{}", plugin.id)),
    );
    on
}

/// Keeps the name of the plugin found, as its card or its manifest has it.
fn name_found(app: &mut App) {
    let Some(found) = app
        .sysplus
        .culprit
        .as_ref()
        .and_then(|culprit| culprit.found.clone())
    else {
        app.sysplus.found_name.clear();
        return;
    };
    let name = match found.strip_prefix(CUSTOM) {
        Some(id) => backcord_core::plugins::list()
            .into_iter()
            .find(|plugin| plugin.id == id)
            .map(|plugin| plugin.manifest.name)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| id.to_owned()),
        None => switches(app)
            .into_iter()
            .find(|switch| switch.key == found)
            .map_or(found, |switch| switch.name),
    };
    app.sysplus.found_name = name;
}

/// Ends the search: every plugin as it was, but the one found when it's to
/// be turned off.
fn finish(app: &mut App, turn_off: bool) -> Task<Message> {
    let Some(mut culprit) = app.sysplus.culprit.take() else {
        return Task::none();
    };
    let found = culprit.found.clone().filter(|_| turn_off);
    culprit.off = found.iter().cloned().collect();
    let task = flip_to(app, |key| culprit.wanted_on(key));
    core::hold(Default::default());
    match found.as_deref().and_then(|key| key.strip_prefix(CUSTOM)) {
        Some(id) => backcord_core::plugins::set_enabled(id, false),
        None => backcord_core::plugins::rescan(),
    }
    Culprit::forget(app.client.root());
    app.sysplus.found_name.clear();
    task
}

fn restart(app: &mut App) -> Task<Message> {
    app.update(Message::Shell(crate::shell::Event::Restart))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    // The way out of Safe Mode and the search are the main window's.
    if crate::chatwin::is_child() {
        return Task::none();
    }
    let root = app.client.root().to_owned();
    match event {
        Event::ExitSafe => {
            core::restart_in(false);
            core::settled(&root);
            restart(app)
        }
        Event::RestartSafe => {
            core::restart_in(true);
            restart(app)
        }
        Event::Restart => {
            core::restart_in(false);
            restart(app)
        }
        Event::FindCulprit => {
            if app.sysplus.culprit.is_some() {
                return Task::none();
            }
            let mut on = plugins_on(app);
            // One under way before this start turned some off: they were on
            // too, and come back as this one ends.
            if app.sysplus.safe
                && let Some(going) = Culprit::read(&root).filter(|going| going.applied)
            {
                on.splice(0..0, going.original);
            }
            let Some(mut culprit) = Culprit::begin(on) else {
                app.sysplus.note = Some(NOTHING_ON);
                return Task::none();
            };
            app.sysplus.note = None;
            if app.sysplus.safe {
                // The next start, a usual one, turns the first half off.
                culprit.write(&root);
                core::restart_in(false);
                core::settled(&root);
                return restart(app);
            }
            culprit.applied = true;
            culprit.write(&root);
            app.sysplus.culprit = Some(culprit);
            apply(app)
        }
        Event::Answer(still) => {
            let Some(culprit) = app.sysplus.culprit.as_mut() else {
                return Task::none();
            };
            culprit.answer(still);
            culprit.write(&root);
            let task = apply(app);
            name_found(app);
            task
        }
        Event::Cancel => finish(app, false),
        Event::TurnOff => finish(app, true),
    }
}

/// Whether [`banner`] shows a line.
pub fn shows_banner(ctx: crate::ctx::Ctx<'_>) -> bool {
    ctx.sysplus.safe || ctx.sysplus.culprit.is_some()
}

/// What Exit Safe Mode, which restarts, says; also in a call.
pub fn exit_label(state: &backcord_core::application::AppState) -> &'static str {
    crate::updates::restart_label(state, "Exit Safe Mode", "Leave the call and exit Safe Mode")
}

/// What Find the culprit says: in Safe Mode it restarts too.
pub fn find_label(state: &backcord_core::application::AppState, safe: bool) -> &'static str {
    let find = "Find the culprit";
    if safe {
        crate::updates::restart_label(state, find, "Leave the call and find the culprit")
    } else {
        find
    }
}

/// The line over the conversation: Safe Mode's, with its way out and the
/// culprit finder, or the finder's question, and what it found.
pub fn banner<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let state = ctx.sysplus;
    let theme = ctx.look.theme;
    let raised = theme.raised;
    let tr = backcord_iced_kit::i18n::tr;
    let t = backcord_iced_kit::i18n::t;
    let button = |label: &'static str, kind, event| -> Element<'a, Message> {
        action(theme, tr(label), kind, Some(Message::SysplusSafe(event)))
            .small()
            .into()
    };
    let (words, buttons): (String, Vec<Element<'a, Message>>) = if state.safe {
        (
            tr(SAFE).to_owned(),
            // A chat window only says so: the way out is the main window's.
            if crate::chatwin::is_child() {
                Vec::new()
            } else {
                vec![
                    button(find_label(ctx.state, true), Kind::Plain, Event::FindCulprit),
                    button(exit_label(ctx.state), Kind::Primary, Event::ExitSafe),
                ]
            },
        )
    } else {
        let culprit = state.culprit.as_ref()?;
        if culprit.found.is_some() {
            (
                t(format!("The culprit is {}.", state.found_name)),
                vec![
                    button("Turn it off", Kind::Primary, Event::TurnOff),
                    button("Keep it on", Kind::Plain, Event::Cancel),
                ],
            )
        } else if culprit.cleared {
            (
                tr(CLEARED).to_owned(),
                vec![button("Done", Kind::Primary, Event::Cancel)],
            )
        } else {
            (
                t(format!(
                    "Finding the culprit: {} of {} suspected plugins are off. Does the problem still happen?",
                    culprit.off.len(),
                    culprit.suspects.len()
                )),
                vec![
                    button("Yes, it still happens", Kind::Primary, Event::Answer(true)),
                    button("No, it's gone", Kind::Primary, Event::Answer(false)),
                    button(
                        crate::updates::restart_backcord(ctx.state),
                        Kind::Plain,
                        Event::Restart,
                    ),
                    button("Cancel", Kind::Ghost, Event::Cancel),
                ],
            )
        }
    };
    let mut line = row![
        ctx.look.glyph(Icon::TriangleAlert, 18, theme.accent),
        text(words).size(16).color(theme.text).width(Length::Fill),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    // More than two go under the words, which they'd leave no room, nor the
    // last ones any.
    let line: Element<'_, Message> = if buttons.len() > 2 {
        iced::widget::column![
            line,
            iced::widget::Row::with_children(buttons)
                .spacing(8)
                .wrap()
                .vertical_spacing(8),
        ]
        .spacing(6)
        .into()
    } else {
        for button in buttons {
            line = line.push(button);
        }
        line.into()
    };
    Some(
        container(line)
            .padding(iced::Padding {
                top: 6.0,
                bottom: 6.0,
                left: 16.0,
                right: 8.0,
            })
            .width(Length::Fill)
            .style(move |_| fill(raised))
            .into(),
    )
}
