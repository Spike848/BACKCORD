//! Questify's dialog in Extra Features: its features, the Quests button,
//! what counts, notifications, tile colours and the order of the Quests
//! page. Its sections and words are Questify's (Questify by Etorix,
//! Equicord, GPL-3.0-or-later), adapted; see `crate::questify`.

use backcord_core::application::{QuestGroup, Subsort};
use backcord_iced_kit::i18n::tr;
use iced::{
    Border, Element, Length,
    widget::{Space, button, row, text},
};

use super::{Page, Pref, pref};
use crate::{
    app::Message,
    controls::{Kind, action, choices_within, slider},
    form::{self, switch},
    pictures::Icon,
    questify::{COLORS, Click, Display, FETCH_EVERY, Gradient, Indicator, SOUNDS, Settings},
};

/// A change to Questify's settings.
#[derive(Clone, Debug)]
pub enum QuestifyChange {
    Off(bool),
    HideBadge(bool),
    KeepPlaying(bool),
    AutoEnroll(bool),
    Display(usize),
    Indicator(usize),
    BadgeColor(Option<u32>),
    /// A click (left, middle, right) and what it does, by place.
    Click(usize, usize),
    /// A task or reward kind counted or left out, by its place.
    Task(usize),
    Reward(usize),
    /// A notification shown, its sound, its volume (and whether it's let
    /// go of), and its sound tried.
    Notify(usize, bool),
    Sound(usize, usize),
    Volume(usize, u32, bool),
    TrySound(usize),
    FetchEvery(usize),
    /// A group's tile colour used, and chosen.
    Tinted(usize, bool),
    Color(usize, u32),
    Gradient(usize),
    /// A group's place in the order (4 hidden), and its subsort.
    Position(usize, usize),
    Subsort(usize, usize),
    RememberSort(bool),
    RememberFilters(bool),
}

/// The groups' names, in `QuestGroup::ALL`'s order.
const GROUPS: [&str; 4] = ["Unclaimed", "Claimed", "Ignored", "Expired"];
const POSITIONS: [&str; 5] = ["First", "Second", "Third", "Fourth", "Hidden"];
const DISPLAYS: [(&str, Display); 3] = [
    ("Always", Display::Always),
    ("Unclaimed", Display::Unclaimed),
    ("Never", Display::Never),
];
const INDICATORS: [(&str, Indicator); 4] = [
    ("Pill", Indicator::Pill),
    ("Badge", Indicator::Badge),
    ("Both", Indicator::Both),
    ("None", Indicator::None),
];
const CLICKS: [&str; 4] = [
    "Open Quests",
    "Context Menu",
    "Questify Settings",
    "Nothing",
];
const CLICK_NAMES: [&str; 3] = ["LEFT CLICK", "MIDDLE CLICK", "RIGHT CLICK"];
/// The task and reward kinds, in `TASK_KINDS`' and `REWARD_KINDS`' order.
const TASKS: [&str; 9] = [
    "Watch Video",
    "Watch Video on Mobile",
    "Achievement in Activity",
    "Achievement in Game",
    "Play on Desktop",
    "Stream on Desktop",
    "Play on PlayStation",
    "Play on Xbox",
    "Play Activity",
];
const REWARDS: [&str; 5] = [
    "Orbs",
    "Nitro Codes",
    "Reward Codes",
    "In Game Items",
    "Profile Collectibles",
];
const SOUND_NAMES: [&str; 5] = [
    "No sound",
    "A message",
    "A mention",
    "Someone joins the call",
    "Someone starts streaming",
];
const FETCH_NAMES: [&str; 7] = [
    "Never",
    "30 Minutes",
    "45 Minutes",
    "1 Hour",
    "3 Hours",
    "6 Hours",
    "12 Hours",
];
const GRADIENTS: [&str; 4] = [
    "Intense Restyle Gradient",
    "Default Restyle Gradient",
    "Subtle Black Gradient",
    "No Gradient",
];
/// The notifications: whether one shows, and its sound.
const TOLD: [(&str, &str, &str); 3] = [
    (
        "Quest Completed",
        "Show a notification when a Quest is completed",
        "Play a sound when a Quest is completed",
    ),
    (
        "New Quests Detected",
        "Show a notification when new Quests are detected",
        "Play a sound when new Quests are detected",
    ),
    (
        "New Excluded Quests Detected",
        "Show a notification when new excluded Quests are detected",
        "Play a sound when new excluded Quests are detected",
    ),
];
/// The colours a tile or the count may take, besides Questify's own.
const SWATCHES: [u32; 6] = [0x5865f2, 0x23a55a, 0xf0b232, 0xeb459e, 0xda373c, 0x80848e];

fn change(change: QuestifyChange) -> Message {
    pref(Pref::QuestifySet(change))
}

/// How wide a row of choices may be in the dialog.
const ROW: f32 = 480.0;

/// A row of colours, the one chosen ringed; `none` adds Discord's red as
/// none chosen.
fn swatches<'a>(
    theme: &crate::theme::Theme,
    own: u32,
    chosen: Option<u32>,
    none: bool,
    choose: impl Fn(Option<u32>) -> Message,
) -> Element<'a, Message> {
    let ring = theme.text;
    let swatch = |fill: iced::Color, lit: bool, message: Message| {
        button(Space::new().width(22).height(22))
            .padding(0)
            .on_press(message)
            .style(move |_, _| iced::widget::button::Style {
                background: Some(fill.into()),
                border: Border {
                    color: if lit {
                        ring
                    } else {
                        iced::Color::from_rgba(0.5, 0.5, 0.5, 0.4)
                    },
                    width: if lit { 2.0 } else { 1.0 },
                    radius: 11.0.into(),
                },
                ..Default::default()
            })
    };
    let mut swatches = row![].spacing(8);
    if none {
        swatches = swatches.push(swatch(theme.danger, chosen.is_none(), choose(None)));
    }
    let mut colours = vec![own];
    colours.extend(SWATCHES.iter().copied().filter(|colour| *colour != own));
    for colour in colours {
        swatches = swatches.push(swatch(
            crate::questify::hex(colour),
            chosen == Some(colour),
            choose(Some(colour)),
        ));
    }
    swatches.into()
}

impl<'a> Page<'a> {
    /// Questify's settings, in its dialog.
    pub(super) fn questify_options(self) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let settings = &self.cx.layout.prefs.questify_settings;
        let flip = |label: &'static str,
                    description: &'static str,
                    on: bool,
                    make: fn(bool) -> QuestifyChange| {
            switch(tr(label), on, Some(change(make(!on))))
                .description(tr(description))
                .view(look)
        };
        let mut options = vec![
            form::heading(theme, tr("QUEST FEATURES")),
            form::note(
                theme,
                tr("Modify how Quests behave to enhance or remove functionality."),
            ),
            flip(
                "Disable all Quest features",
                "Hides the Quests button and page, and Discord's Quests aren't read.",
                settings.off,
                QuestifyChange::Off,
            ),
            flip(
                "Hide the Quest badge on profiles",
                "Quest & Orbs Badges are badges on user profiles for when someone has completed at least one Quest or bought the Orbs badge respectively.",
                settings.hide_badge,
                QuestifyChange::HideBadge,
            ),
            flip(
                "Prevent Video Quests from pausing when losing focus",
                "Discord pauses a Quest's video when its window loses focus. This keeps it playing; only what really plays counts.",
                settings.keep_playing,
                QuestifyChange::KeepPlaying,
            ),
            flip(
                "Automatically enroll in compatible Quests",
                "Enroll in eligible, unclaimed, unignored, and unexpired Quests included by your reward and Quest type filters that are detected while Discord is running. Stops at the first error.",
                settings.auto_enroll,
                QuestifyChange::AutoEnroll,
            ),
            form::note(
                theme,
                tr(
                    "Questify's auto-complete isn't here: BACKCORD counts only the progress you really make.",
                ),
            ),
        ];
        options.extend(self.questify_button(settings));
        options.extend(self.questify_relevancy(settings));
        options.extend(self.questify_notifications(settings));
        options.extend(self.questify_tiles(settings));
        options.extend(self.questify_order(settings));
        options
    }

    fn questify_button(self, settings: &'a Settings) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let display = DISPLAYS
            .iter()
            .position(|(_, known)| *known == settings.display)
            .unwrap_or(0);
        let indicator = INDICATORS
            .iter()
            .position(|(_, known)| *known == settings.indicator)
            .unwrap_or(0);
        let mut options = vec![
            form::heading(theme, tr("QUEST BUTTON")),
            form::note(
                theme,
                tr(
                    "Show a Quest Button in the server list with an optional indicator for unclaimed and unignored Quests.",
                ),
            ),
            form::note(
                theme,
                tr(
                    "Always shows the Quest Button. Unclaimed only shows it while you have relevant unclaimed Quests. Never hides it.",
                ),
            ),
            choices_within(
                theme,
                &DISPLAYS.map(|(name, _)| tr(name)),
                display,
                ROW,
                |at| change(QuestifyChange::Display(at)),
            ),
            form::note(
                theme,
                tr(
                    "Pill shows Discord's unread-style marker beside the Quest Button. Badge shows the number of relevant unclaimed Quests. Both shows the pill and badge together. None hides unclaimed indicators.",
                ),
            ),
            choices_within(
                theme,
                &INDICATORS.map(|(name, _)| tr(name)),
                indicator,
                ROW,
                |at| change(QuestifyChange::Indicator(at)),
            ),
            text(tr("Badge color"))
                .size(14)
                .color(theme.secondary)
                .into(),
            swatches(theme, COLORS[0], settings.badge_color, true, |colour| {
                change(QuestifyChange::BadgeColor(colour))
            }),
        ];
        for (button, name) in CLICK_NAMES.iter().enumerate() {
            let current = Click::ALL
                .iter()
                .position(|click| *click == settings.clicks[button])
                .unwrap_or(0);
            options.push(form::heading(theme, tr(name)));
            options.push(choices_within(
                theme,
                &CLICKS.map(tr),
                current,
                ROW,
                move |at| change(QuestifyChange::Click(button, at)),
            ));
        }
        options
    }

    fn questify_relevancy(self, settings: &'a Settings) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let toggles = |names: &[&'static str], skipped: u16, make: fn(usize) -> QuestifyChange| {
            let mut toggles = row![].spacing(8);
            for (at, name) in names.iter().enumerate() {
                let counted = skipped & (1 << at) == 0;
                toggles = toggles.push(action(
                    theme,
                    tr(name),
                    if counted { Kind::Primary } else { Kind::Plain },
                    Some(change(make(at))),
                ));
            }
            Element::from(toggles.wrap().vertical_spacing(8))
        };
        vec![
            form::heading(theme, tr("QUEST RELEVANCY")),
            form::note(
                theme,
                tr(
                    "Only count Quests with these reward types as unclaimed when determining button visibility, badge count, and alert behavior.",
                ),
            ),
            toggles(
                &REWARDS,
                u16::from(settings.skipped_rewards),
                QuestifyChange::Reward,
            ),
            form::note(
                theme,
                tr(
                    "Only count Quests with these task types as unclaimed when determining button visibility, badge count, and alert behavior.",
                ),
            ),
            toggles(&TASKS, settings.skipped_tasks, QuestifyChange::Task),
        ]
    }

    fn questify_notifications(self, settings: &'a Settings) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let mut options = vec![
            form::heading(theme, tr("QUEST NOTIFICATIONS")),
            form::note(
                theme,
                tr("Configure Quest completed and new Quest detected notifications and alerts."),
            ),
        ];
        for (kind, (title, notify, sound)) in TOLD.into_iter().enumerate() {
            let on = settings.notify[kind];
            options.push(text(tr(title)).size(16).color(theme.text).into());
            let mut shown = switch(
                tr(notify),
                on,
                Some(change(QuestifyChange::Notify(kind, !on))),
            );
            if kind == 2 {
                shown = shown.description(tr("Some Quests are excluded from your available Quests list due to region or platform restrictions. Their configs are read to tell you of those that count."));
            }
            options.push(shown.view(look));
            options.push(text(tr(sound)).size(14).color(theme.secondary).into());
            let chosen = SOUNDS
                .iter()
                .position(|known| *known == settings.sounds[kind])
                .unwrap_or(0);
            options.push(choices_within(
                theme,
                &SOUND_NAMES.map(tr),
                chosen,
                ROW,
                move |at| change(QuestifyChange::Sound(kind, at)),
            ));
            if settings.sounds[kind].is_some() {
                let volume = u32::from(settings.volumes[kind]);
                options.push(
                    row![
                        iced::widget::container(
                            slider(tr("Volume"), volume, 100, move |value| {
                                change(QuestifyChange::Volume(kind, value, false))
                            })
                            .on_release(change(QuestifyChange::Volume(kind, volume, true)))
                            .view(theme)
                        )
                        .width(Length::Fill),
                        look.icon_button(
                            Icon::Play,
                            tr("Play"),
                            change(QuestifyChange::TrySound(kind))
                        )
                        .size(32.0, 18),
                    ]
                    .spacing(8)
                    .align_y(iced::Alignment::Center)
                    .into(),
                );
            }
        }
        let every = FETCH_EVERY
            .iter()
            .position(|known| *known == settings.fetch_every)
            .unwrap_or(0);
        options.push(form::heading(theme, tr("FETCH INTERVAL")));
        options.push(form::note(theme, tr("Discord only fetches Quests on load and when you visit the Quests page. This interval periodically fetches Quests for you while the client stays open, so Quest Button indicators and new Quest alerts can stay up to date throughout the day.")));
        options.push(choices_within(
            theme,
            &FETCH_NAMES.map(tr),
            every,
            ROW,
            |at| change(QuestifyChange::FetchEvery(at)),
        ));
        options
    }

    fn questify_tiles(self, settings: &'a Settings) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let mut options = vec![
            form::heading(theme, tr("QUEST TILES")),
            form::note(
                theme,
                tr("Highlight Quests with optional theme colors for visibility."),
            ),
        ];
        for (at, name) in GROUPS.iter().enumerate() {
            let on = settings.tinted[at];
            options.push(
                switch(tr(name), on, Some(change(QuestifyChange::Tinted(at, !on)))).view(look),
            );
            if on {
                options.push(swatches(
                    theme,
                    COLORS[at],
                    Some(settings.colors[at]),
                    false,
                    move |colour| change(QuestifyChange::Color(at, colour.unwrap_or(COLORS[at]))),
                ));
            }
        }
        let gradient = Gradient::ALL
            .iter()
            .position(|known| *known == settings.gradient)
            .unwrap_or(0);
        options.push(form::note(theme, tr("Intense and Default use the selected tile color in the asset gradient. Subtle Black keeps a darker neutral gradient for contrast. No Gradient removes the asset gradient, which can make some Quest artwork harder to read.")));
        options.push(choices_within(
            theme,
            &GRADIENTS.map(tr),
            gradient,
            ROW,
            |at| change(QuestifyChange::Gradient(at)),
        ));
        options
    }

    fn questify_order(self, settings: &'a Settings) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let mut options = vec![
            form::heading(theme, tr("REORDER QUESTS")),
            form::note(
                theme,
                tr(
                    "Sort Quests by their status when the Questify sort option is selected on the Quests page. Hidden statuses are filtered out with any sort option.",
                ),
            ),
            form::note(
                theme,
                tr(
                    "Selecting an occupied position swaps the two statuses. Hidden statuses are removed from the Quest lists.",
                ),
            ),
        ];
        for (at, group) in QuestGroup::ALL.into_iter().enumerate() {
            let position = if settings.hidden.contains(&group) {
                4
            } else {
                settings
                    .order
                    .iter()
                    .position(|known| *known == group)
                    .unwrap_or(0)
            };
            options.push(text(tr(GROUPS[at])).size(14).color(theme.secondary).into());
            options.push(choices_within(
                theme,
                &POSITIONS.map(tr),
                position,
                ROW,
                move |to| change(QuestifyChange::Position(at, to)),
            ));
        }
        options.push(form::heading(theme, tr("SUBSORTS")));
        let notes = [
            "Completed but unclaimed Quests stay below incomplete unclaimed Quests, then this subsort is applied within those groups.",
            "Claimed Quests can be sorted by claim time or by when the Quest was added.",
            "Ignored Quests still keep their ignored group position, then this subsort controls their order inside that group.",
            "Expired Quests can be sorted by expiration time or by when the Quest was added.",
        ];
        for (at, note) in notes.into_iter().enumerate() {
            let subsorts = subsorts(at);
            let current = subsorts
                .iter()
                .position(|(_, subsort)| *subsort == settings.subsorts[at])
                .unwrap_or(0);
            options.push(text(tr(GROUPS[at])).size(14).color(theme.secondary).into());
            options.push(form::note(theme, tr(note)));
            options.push(choices_within(
                theme,
                &subsorts.map(|(name, _)| tr(name)),
                current,
                ROW,
                move |to| change(QuestifyChange::Subsort(at, to)),
            ));
        }
        options.push(form::heading(theme, tr("QUEST PAGE MEMORY")));
        let (sort, filters) = (settings.remember_sort, settings.remember_filters);
        options.push(
            switch(
                tr("Remember the selected Quest page sort"),
                sort,
                Some(change(QuestifyChange::RememberSort(!sort))),
            )
            .description(tr(
                "When disabled, the Quests page opens with the Questify sort option each time.",
            ))
            .view(look),
        );
        options.push(
            switch(
                tr("Remember the selected Quest page filters"),
                filters,
                Some(change(QuestifyChange::RememberFilters(!filters))),
            )
            .description(tr(
                "When disabled, the Quests page opens without task or reward filters each time.",
            ))
            .view(look),
        );
        options
    }
}

/// A group's subsorts, by [`QuestGroup::index`]: Questify's names, which
/// read "Expired" and "Claimed" for those groups.
fn subsorts(group: usize) -> [(&'static str, Subsort); 4] {
    let added = [
        ("Added (Newest)", Subsort::AddedNewest),
        ("Added (Oldest)", Subsort::AddedOldest),
    ];
    let [newest, oldest] = added;
    match group {
        1 => [
            newest,
            oldest,
            ("Claimed (Most Recent)", Subsort::ClaimedRecent),
            ("Claimed (Least Recent)", Subsort::ClaimedOldest),
        ],
        3 => [
            newest,
            oldest,
            ("Expired (Most Recent)", Subsort::ExpiringLatest),
            ("Expired (Least Recent)", Subsort::ExpiringSoonest),
        ],
        _ => [
            newest,
            oldest,
            ("Expiring (Soonest)", Subsort::ExpiringSoonest),
            ("Expiring (Latest)", Subsort::ExpiringLatest),
        ],
    }
}

/// Carries out a change to Questify's settings: kept, and handed the core.
pub(super) fn apply(cx: &mut crate::ctx::Cx<'_>, change: QuestifyChange) {
    let settings = &mut cx.layout.prefs.questify_settings;
    let mut kept = true;
    match change {
        QuestifyChange::Off(off) => settings.off = off,
        QuestifyChange::HideBadge(on) => settings.hide_badge = on,
        QuestifyChange::KeepPlaying(on) => settings.keep_playing = on,
        QuestifyChange::AutoEnroll(on) => settings.auto_enroll = on,
        QuestifyChange::Display(at) => {
            settings.display = DISPLAYS
                .get(at)
                .map_or(Display::Always, |(_, display)| *display);
        }
        QuestifyChange::Indicator(at) => {
            settings.indicator = INDICATORS
                .get(at)
                .map_or(Indicator::Both, |(_, indicator)| *indicator);
        }
        QuestifyChange::BadgeColor(colour) => settings.badge_color = colour,
        QuestifyChange::Click(button, at) => {
            if let (Some(click), Some(chosen)) =
                (settings.clicks.get_mut(button), Click::ALL.get(at))
            {
                *click = *chosen;
            }
        }
        QuestifyChange::Task(at) => settings.skipped_tasks ^= 1 << at,
        QuestifyChange::Reward(at) => settings.skipped_rewards ^= 1 << at,
        QuestifyChange::Notify(kind, on) => settings.notify[kind] = on,
        QuestifyChange::Sound(kind, at) => {
            settings.sounds[kind] = SOUNDS.get(at).copied().flatten();
        }
        QuestifyChange::Volume(kind, volume, let_go) => {
            settings.volumes[kind] = volume.min(100) as u8;
            kept = let_go;
        }
        QuestifyChange::TrySound(kind) => {
            if let Some(sound) = settings.sounds[kind] {
                let volume = settings.volumes[kind];
                let root = cx.client.root();
                backcord_core::sounds::play(
                    root,
                    cx.layout.voice.sound_file(root, sound),
                    sound,
                    backcord_core::sounds::gain(volume),
                    cx.client.state().voice.speaker.as_deref(),
                );
            }
            return;
        }
        QuestifyChange::FetchEvery(at) => {
            settings.fetch_every = FETCH_EVERY.get(at).copied().unwrap_or(0);
        }
        QuestifyChange::Tinted(at, on) => settings.tinted[at] = on,
        QuestifyChange::Color(at, colour) => settings.colors[at] = colour,
        QuestifyChange::Gradient(at) => {
            settings.gradient = Gradient::ALL.get(at).copied().unwrap_or_default();
        }
        QuestifyChange::Position(at, to) => {
            let group = QuestGroup::ALL[at];
            if to >= settings.order.len() {
                if !settings.hidden.contains(&group) {
                    settings.hidden.push(group);
                }
            } else {
                settings.hidden.retain(|hidden| *hidden != group);
                // An occupied place: the two swap.
                if let Some(from) = settings.order.iter().position(|known| *known == group) {
                    settings.order.swap(from, to);
                }
            }
        }
        QuestifyChange::Subsort(at, to) => {
            if let Some((_, subsort)) = subsorts(at).get(to) {
                settings.subsorts[at] = *subsort;
            }
        }
        QuestifyChange::RememberSort(on) => settings.remember_sort = on,
        QuestifyChange::RememberFilters(on) => settings.remember_filters = on,
    }
    if kept {
        let settings = settings.clone();
        cx.keep("questify_settings", settings);
    }
    crate::questify::apply(cx.client, &cx.layout.prefs);
    cx.touch();
}
