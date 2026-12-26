//! The first steps: four small ones shown once, after the first sign-in on
//! a new BACKCORD, over the window it opens: the look, what others see, how
//! one speaks in calls, and where every function is found. Any of them
//! skips the rest, as Escape or a click outside does.
//!
//! `Layout::open` marks them due only where it starts with no
//! `layout.json` ([`DUE`]): who already uses BACKCORD never sees them.
//! Skipped or done, they're kept as seen ([`SEEN`]) and never come back.
//! What they change is changed as Settings changes it.

use backcord_core::theme as palette;
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Border, Element, Length, Task,
    widget::{Id, button, column, container, operation, row, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action, choices, lights},
    ctx::Ctx,
    dialog,
    fonts::{BOLD, MEDIUM},
    form::{self, switch},
    layout::InputMode,
    pictures::Icon,
    settings::{Event as SettingsEvent, Pref, appearance, voice},
    widgets::{motion, press},
};

/// `first_guide` in `layout.json`: to be shown once signed in, and shown.
pub const KEY: &str = "first_guide";
pub const DUE: &str = "due";
pub const SEEN: &str = "seen";

/// How many there are.
const STEPS: u8 = 4;
/// The dialog's width, its padding, and what's between its parts.
const WIDTH: f32 = 480.0;
const PADDING: f32 = 20.0;
const GAP: f32 = 16.0;
/// The tallest step, the looks: about its line and two rows of tiles.
const PAGE: f32 = 280.0;
/// Between two themes, three to a row.
const TILE_GAP: f32 = 8.0;
const TILE: f32 = 141.0;

/// The themes offered first: BACKCORD's own, Discord's dark, light and
/// black, and two more. Settings has them all.
const THEMES: [&str; 6] = [
    "backdoor",
    "discord",
    "discord-light",
    "discord-onyx",
    "frost-blue",
    "cyberpunk-purple",
];

/// The step shown, from 0.
#[derive(Debug, Default)]
pub struct Shown {
    step: u8,
}

impl Shown {
    /// The step after this one, if there is one: whether there was.
    pub fn go_on(&mut self) -> bool {
        let more = self.step + 1 < STEPS;
        self.step += u8::from(more);
        more
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    Next,
    Back,
    /// No more of them, now or ever.
    Skip,
    /// A theme, by its id.
    Theme(String),
    /// One of the switches, as Settings has it.
    Flip(Pref),
    /// How the microphone opens: by voice, or 1 by a key held.
    Speak(usize),
    /// Settings, ready to search.
    Search,
}

fn message(event: Event) -> Message {
    Message::FirstSteps(event)
}

/// Shows the steps when they're due and someone has signed in, and puts
/// them away, still due, when they sign out. After every message.
pub fn follow(app: &mut App) {
    let signed_in = crate::signin::workspace(app) && !app.client.state().preview;
    if !signed_in {
        app.first_steps = None;
    } else if app.first_steps.is_none()
        && app.layout.first_guide.as_deref() == Some(DUE)
        && !app.lock.locked
        && !crate::chatwin::is_child()
    {
        app.first_steps = Some(Shown::default());
    }
}

/// Puts them away for good.
fn done(app: &mut App) {
    app.first_steps = None;
    app.layout.first_guide = Some(SEEN.to_owned());
    crate::layout::store(app.client.root(), KEY, SEEN);
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let Some(shown) = app.first_steps.as_mut() else {
        return Task::none();
    };
    match event {
        Event::Next => {
            if !shown.go_on() {
                done(app);
            }
        }
        Event::Back => shown.step = shown.step.saturating_sub(1),
        Event::Skip => done(app),
        Event::Theme(id) => {
            return app.settings_apply(SettingsEvent::Theme(appearance::Event::Choose(id)));
        }
        Event::Flip(pref) => return app.settings_apply(SettingsEvent::Pref(pref)),
        Event::Speak(index) => {
            return app.settings_apply(SettingsEvent::Voice(voice::Event::InputMode(index)));
        }
        Event::Search => {
            done(app);
            let section = app.win.settings_section;
            return app
                .open_settings(section)
                .chain(operation::focus(Id::new(crate::settings::SEARCH)));
        }
    }
    Task::none()
}

/// The step shown, over the dimmed window; none when there's none.
pub fn view<'a>(shown: Option<&'a Shown>, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let step = shown?.step;
    let theme = ctx.look.theme;
    let skip = message(Event::Skip);
    let (title, about, body) = match step {
        0 => (
            tr("Choose your look"),
            tr("You can change it whenever you like: Settings, Themes has more."),
            looks(ctx),
        ),
        1 => (
            tr("What others see"),
            tr("Three switches worth knowing from the start. Settings has many more."),
            seen(ctx),
        ),
        2 => (
            tr("How you speak in calls"),
            tr("You can try your microphone before a call in Settings, Voice & Video."),
            speaking(ctx),
        ),
        _ => (
            tr("Find any function here"),
            tr(
                "Settings has a search that knows every function by its name, in English and Italian, even mistyped.",
            ),
            finding(ctx),
        ),
    };
    let words = text(about)
        .size(14)
        .color(theme.secondary)
        .width(Length::Fill);
    // Each step rises into the place of the one before; the dialog and its
    // buttons stay where they are.
    let page = motion::enter(
        // As tall as the tallest: Next is under the pointer again.
        row![
            column![words, body].spacing(GAP).width(Length::Fill),
            iced::widget::Space::new().height(PAGE),
        ],
        motion::key(&step),
    );
    let parts = column![ctx.look.dialog_head(title, skip.clone()), page];
    let last = step + 1 == STEPS;
    let mut buttons: Vec<Element<'a, Message>> = Vec::new();
    if !last {
        buttons.push(action(theme, tr("Skip"), Kind::Ghost, Some(skip.clone())).into());
    }
    if step > 0 {
        buttons.push(action(theme, tr("Back"), Kind::Plain, Some(message(Event::Back))).into());
    }
    buttons.push(
        action(
            theme,
            if last { tr("Done") } else { tr("Next") },
            Kind::Primary,
            Some(message(Event::Next)),
        )
        .into(),
    );
    let foot = row![
        text(t(format!("{} of {STEPS}", step + 1)))
            .size(13)
            .color(theme.muted),
        dialog::buttons(buttons),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    Some(dialog::dialog(
        theme,
        dialog::footed(parts, foot, GAP, PADDING),
        WIDTH,
        skip,
    ))
}

/// Six themes to choose from, each a small window in its colours.
fn looks(ctx: Ctx<'_>) -> Element<'_, Message> {
    let mut rows = column![].spacing(TILE_GAP);
    for ids in THEMES.chunks(3) {
        let mut line = row![].spacing(TILE_GAP);
        for id in ids {
            if let Some(built_in) = palette::BUILT_IN.iter().find(|each| each.id == *id) {
                line = line.push(tile(ctx, built_in));
            }
        }
        rows = rows.push(line);
    }
    rows.into()
}

/// A theme: its window, its name, and a tick on the one chosen.
fn tile<'a>(ctx: Ctx<'a>, built_in: &'static palette::BuiltIn) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let current = ctx.themes.chosen_id() == built_in.id;
    let (ink, faint, line, hover) = (theme.text, theme.faint, theme.line, theme.hover);
    let mut name = row![
        container(
            crate::elide::elide(built_in.name)
                .size(13)
                .font(if current { BOLD } else { MEDIUM })
                .color(if current { ink } else { theme.secondary })
        )
        .width(Length::Fill)
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .height(18);
    if current {
        name = name.push(ctx.look.glyph(Icon::Check, 14, ink));
    }
    let choose = message(Event::Theme(built_in.id.to_owned()));
    press::press(
        built_in.name,
        press::Role::Option { chosen: current },
        ink,
        Some(choose.clone()),
    )
    .round(10.0, -1.0)
    .wrap(
        button(
            column![appearance::preview(&built_in.theme, TILE - 16.0), name]
                .spacing(6)
                .padding(8),
        )
        .padding(0)
        .width(TILE)
        .on_press(choose)
        .style(move |_, status| {
            let lit = lights(status);
            button::Style {
                background: lit.then(|| hover.into()),
                border: Border {
                    // The ink, not the accent, which a theme may have red.
                    color: if current {
                        ink
                    } else if lit {
                        faint
                    } else {
                        line
                    },
                    width: if current { 2.0 } else { 1.0 },
                    radius: 10.0.into(),
                },
                ..Default::default()
            }
        }),
    )
}

/// The switches of what others see, as Settings has them.
fn seen(ctx: Ctx<'_>) -> Element<'_, Message> {
    let prefs = &ctx.layout.prefs;
    let flip = |label: &'static str, about: &'static str, on: bool, flip: Pref| {
        switch(label, on, Some(message(Event::Flip(flip))))
            .description(about)
            .view(ctx.look)
    };
    let silent = !prefs.share_typing.unwrap_or(false);
    let tracking = prefs.strip_tracking.unwrap_or(true);
    let metadata = prefs.strip_metadata.unwrap_or(false);
    column![
        flip(
            tr("Silent Typing"),
            tr("Hide that you are typing."),
            silent,
            Pref::ShareTyping(silent),
        ),
        flip(
            tr("Remove tracking from links you send"),
            tr("Takes out the parts that say who shared a link. It still goes to the same page."),
            tracking,
            Pref::StripTracking(!tracking),
        ),
        flip(
            tr("Image Metadata"),
            tr("Takes the place, the date and the camera out of the pictures you send."),
            metadata,
            Pref::StripMetadata(!metadata),
        ),
    ]
    .spacing(GAP)
    .into()
}

/// By voice or by a key held.
fn speaking(ctx: Ctx<'_>) -> Element<'_, Message> {
    let theme = ctx.look.theme;
    let push = ctx.layout.voice.input_mode == InputMode::PushToTalk;
    column![
        choices(
            theme,
            &[tr("Voice activity"), tr("Push to talk")],
            usize::from(push),
            |index| message(Event::Speak(index)),
        ),
        form::note(
            theme,
            if push {
                tr("BACKCORD sends your microphone only while you hold a key.")
            } else {
                tr("BACKCORD sends your voice when it hears you speak.")
            },
        ),
    ]
    .spacing(form::TIGHT)
    .into()
}

/// Where the search is, and what may be typed in it.
fn finding(ctx: Ctx<'_>) -> Element<'_, Message> {
    let theme = ctx.look.theme;
    let ground = theme.sidebar;
    let mut examples = column![].spacing(form::TIGHT);
    for words in [tr("noise"), tr("delete messages"), tr("overlay")] {
        examples = examples.push(
            row![
                ctx.look.glyph(Icon::Search, 14, theme.muted),
                text(words).size(14).color(theme.text),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    column![
        container(examples)
            .padding(12)
            .width(Length::Fill)
            .style(move |_| crate::style::rounded(ground, 8)),
        action(
            theme,
            tr("Search settings"),
            Kind::Plain,
            Some(message(Event::Search)),
        )
        .wide(36.0),
        form::note(
            theme,
            tr("Ctrl + Shift + K finds commands, plugins and pages from anywhere."),
        ),
    ]
    .spacing(12)
    .into()
}
