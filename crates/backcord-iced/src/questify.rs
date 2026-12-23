//! Questify in the window, ported from Equicord's plugin (Questify by
//! Etorix, Equicord, GPL-3.0-or-later; its texts adapted): an entry of
//! Extra Features, on unless turned off. Its settings
//! ([`Settings`], under `questify_settings` in `layout.json`); the rail's
//! Quests button, its count, its clicks and its menu; the Quests page's
//! tile colours and ignored quests; its notifications' sounds; the video
//! paused when the window loses its focus, unless that's turned off; and
//! the quests read again every so often. The core does the rest
//! (`backcord_core::application::Questify`). Its auto-complete isn't
//! here: see docs/discord/quests.md.

use std::time::Duration;

use backcord_core::{
    application::{Action, QuestFilter, QuestGroup, QuestInput, QuestSort, Subsort},
    chat::{OwnNotice, VideoCommand},
    sounds::Sound,
};
use backcord_iced_kit::i18n::tr;
use iced::{Color, Task};
use serde::{Deserialize, Serialize};

use crate::{
    app::{App, Message},
    layout::Prefs,
    menus::{Menu, MenuAct, MenuRow},
};

/// When the rail shows the Quests button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Display {
    #[default]
    Always,
    /// While there are unclaimed quests that count, or the page is open.
    Unclaimed,
    Never,
}

/// How it marks unclaimed quests: Discord's unread pill, a count, both or
/// nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Indicator {
    Pill,
    Badge,
    #[default]
    Both,
    None,
}

/// What a click on it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Click {
    OpenQuests,
    ContextMenu,
    /// Questify's settings, in Extra Features.
    Settings,
    Nothing,
}

impl Click {
    pub const ALL: [Self; 4] = [
        Self::OpenQuests,
        Self::ContextMenu,
        Self::Settings,
        Self::Nothing,
    ];
}

/// The art's gradient on a quest's card, in its tile colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gradient {
    #[default]
    Intense,
    Default,
    Black,
    Hide,
}

impl Gradient {
    pub const ALL: [Self; 4] = [Self::Intense, Self::Default, Self::Black, Self::Hide];
}

/// Questify's tile colours, as it starts: Unclaimed, Claimed, Ignored and
/// Expired, in [`QuestGroup::ALL`]'s order.
pub const COLORS: [u32; 4] = [0x2b5e7f, 0x5d2b7f, 0x7f2b2c, 0x242429];

/// How often the quests are read again, in seconds; 0 never.
pub const FETCH_EVERY: [u32; 7] = [0, 1800, 2700, 3600, 10_800, 21_600, 43_200];

/// The sounds a notification may play: none, or one of BACKCORD's.
pub const SOUNDS: [Option<Sound>; 5] = [
    None,
    Some(Sound::Message),
    Some(Sound::Mention),
    Some(Sound::Join),
    Some(Sound::StreamStart),
];

/// Questify's settings, as `layout.json` keeps them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// "Disable all Quest features".
    pub off: bool,
    /// The Quest and Orbs badges hidden on profiles.
    pub hide_badge: bool,
    /// The quest's video plays on when the window loses its focus.
    pub keep_playing: bool,
    pub auto_enroll: bool,
    /// Reports progress even when it isn't made: auto-complete.
    pub auto_complete: bool,
    pub display: Display,
    pub indicator: Indicator,
    /// The count's colour (0xRRGGBB); none for Discord's red.
    pub badge_color: Option<u32>,
    /// What a left, middle and right click does.
    pub clicks: [Click; 3],
    /// The task and reward kinds left out of what counts
    /// (`backcord_core::application::TASK_KINDS`, `REWARD_KINDS`).
    pub skipped_tasks: u16,
    pub skipped_rewards: u8,
    /// A quest completed, new quests, new excluded quests: a notification
    /// for each, the sound it plays and its volume.
    pub notify: [bool; 3],
    pub sounds: [Option<Sound>; 3],
    pub volumes: [u8; 3],
    /// How often the quests are read again, in seconds; 0 never.
    pub fetch_every: u32,
    /// Each group's tile colour, and whether it's used.
    pub tinted: [bool; 4],
    pub colors: [u32; 4],
    pub gradient: Gradient,
    pub order: [QuestGroup; 4],
    pub hidden: Vec<QuestGroup>,
    pub subsorts: [Subsort; 4],
    pub remember_sort: bool,
    pub remember_filters: bool,
    /// The page's last sort and filters, by their place in [`SORTS`] and
    /// [`FILTERS`].
    pub last_sort: usize,
    pub last_filters: Vec<usize>,
    /// The quests ignored on this device, by id.
    pub ignored: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            off: false,
            hide_badge: false,
            keep_playing: false,
            auto_enroll: false,
            auto_complete: false,
            display: Display::default(),
            indicator: Indicator::default(),
            badge_color: Some(COLORS[0]),
            clicks: [Click::OpenQuests, Click::Settings, Click::ContextMenu],
            skipped_tasks: 0,
            skipped_rewards: 0,
            notify: [true, true, false],
            sounds: [Some(Sound::Message), Some(Sound::Mention), None],
            volumes: [100; 3],
            fetch_every: 2700,
            tinted: [true; 4],
            colors: COLORS,
            gradient: Gradient::default(),
            order: QuestGroup::ALL,
            hidden: Vec::new(),
            subsorts: Subsort::DEFAULTS,
            remember_sort: true,
            remember_filters: true,
            last_sort: 3,
            last_filters: Vec::new(),
            ignored: Vec::new(),
        }
    }
}

/// The page's sorts and filters, by the place [`Settings::last_sort`] and
/// [`Settings::last_filters`] keep.
pub const SORTS: [QuestSort; 4] = [
    QuestSort::Suggested,
    QuestSort::MostRecent,
    QuestSort::ExpiringSoon,
    QuestSort::Questify,
];
pub const FILTERS: [QuestFilter; 5] = [
    QuestFilter::Watch,
    QuestFilter::Play,
    QuestFilter::AvatarDecoration,
    QuestFilter::InGame,
    QuestFilter::Orbs,
];

/// Something done with Questify outside its settings.
#[derive(Clone, Debug)]
pub enum Event {
    /// The rail's Quests button clicked: left, middle or right.
    Click(usize),
    /// The fetch interval came round.
    Refresh,
    /// A quest's card right-clicked: its menu.
    CardMenu(String),
    /// Questify's auto-complete ticks.
    AutoTick,
    /// The Quest bar (`quest_bar.rs`) clicked, for this quest: the page on
    /// it; or closed.
    OpenBar(String),
    CloseBar(String),
}

/// Questify is on (Extra Features), whether or not all of it is disabled.
pub fn on(prefs: &Prefs) -> bool {
    prefs.questify.unwrap_or(false)
}

/// Questify is on and not disabled whole.
pub fn active(prefs: &Prefs) -> bool {
    on(prefs) && !prefs.questify_settings.off
}

/// What the core keeps of Questify's settings; none while it's off.
pub fn core(prefs: &Prefs) -> Option<backcord_core::application::Questify> {
    if !on(prefs) {
        return None;
    }
    let settings = &prefs.questify_settings;
    let told = |at: usize| settings.notify[at] || settings.sounds[at].is_some();
    Some(backcord_core::application::Questify {
        off: settings.off,
        hide_badge: settings.hide_badge,
        ignored: settings.ignored.clone(),
        skipped_tasks: settings.skipped_tasks,
        skipped_rewards: settings.skipped_rewards,
        order: settings.order,
        hidden: settings.hidden.clone(),
        subsorts: settings.subsorts,
        remember_sort: settings.remember_sort,
        remember_filters: settings.remember_filters,
        told: [told(0), told(1), told(2)],
        auto_enroll: settings.auto_enroll,
        auto_complete: settings.auto_complete,
    })
}

/// Hands the core Questify's settings; disabled whole, the Quests page
/// closes and Discord's quests aren't read at the next connection.
pub fn apply(client: &mut crate::client::Client, prefs: &Prefs) {
    let core = core(prefs);
    let off = core.as_ref().is_some_and(|questify| questify.off);
    backcord_core::extras::set_quests_off(off);
    if off && client.state().quests.open {
        client.dispatch(Action::Quests(QuestInput::Close));
    }
    client.dispatch(Action::Quests(QuestInput::Questify(core.map(Box::new))));
}

/// At start: Questify's settings, the quests closed on the bar, and the page's last sort and filters
/// when they're remembered.
pub fn start(client: &mut crate::client::Client, prefs: &Prefs) {
    apply(client, prefs);
    if !prefs.quest_bar_closed.is_empty() {
        client.dispatch(Action::Quests(QuestInput::BarClosed(
            prefs.quest_bar_closed.clone(),
        )));
    }
    if !active(prefs) {
        return;
    }
    let settings = &prefs.questify_settings;
    let sort = if settings.remember_sort {
        SORTS
            .get(settings.last_sort)
            .copied()
            .unwrap_or(QuestSort::Questify)
    } else {
        QuestSort::Questify
    };
    client.dispatch(Action::Quests(QuestInput::Sort(sort)));
    if settings.remember_filters {
        for filter in settings
            .last_filters
            .iter()
            .filter_map(|at| FILTERS.get(*at))
        {
            client.dispatch(Action::Quests(QuestInput::Filter(*filter)));
        }
    }
}

/// The page's sort or filters changed: kept, for the next start.
pub fn remember_page(cx: &mut crate::ctx::Cx<'_>) {
    if !active(&cx.layout.prefs) {
        return;
    }
    let page = &cx.state().quests;
    let sort = SORTS
        .iter()
        .position(|sort| *sort == page.sort)
        .unwrap_or(3);
    let filters: Vec<usize> = page
        .filters
        .iter()
        .filter_map(|filter| FILTERS.iter().position(|known| known == filter))
        .collect();
    let settings = &mut cx.layout.prefs.questify_settings;
    settings.last_sort = sort;
    settings.last_filters = filters;
    let kept = settings.clone();
    cx.keep("questify_settings", kept);
}

/// The rail's Quests button as Questify shows it: gone while disabled or as
/// its display says, with the unread pill and the count of unclaimed
/// quests as its indicator says.
pub fn rail_tile(
    items: &mut Vec<crate::rail::RailItem>,
    state: &backcord_core::application::AppState,
    prefs: &Prefs,
) {
    let Some(at) = items
        .iter()
        .position(|item| item.kind == crate::rail::Kind::Quests)
    else {
        return;
    };
    if !on(prefs) {
        return;
    }
    let settings = &prefs.questify_settings;
    let count = state.quests.unclaimed(backcord_core::clock::now_ms());
    let shown = !settings.off
        && match settings.display {
            Display::Always => true,
            Display::Unclaimed => count > 0 || state.quests.open,
            Display::Never => false,
        };
    if !shown {
        items.remove(at);
        return;
    }
    let item = &mut items[at];
    item.unread = count > 0 && matches!(settings.indicator, Indicator::Pill | Indicator::Both);
    if count > 0 && matches!(settings.indicator, Indicator::Badge | Indicator::Both) {
        item.badge = backcord_iced_kit::controls::count_badge(count as u64);
    }
}

/// What the rail's Quests button is made from, for when the rail is made
/// again.
pub fn rail_key(state: &backcord_core::application::AppState, prefs: &Prefs) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    let settings = &prefs.questify_settings;
    (
        on(prefs),
        settings.off,
        settings.display,
        settings.indicator,
        state.quests.open,
        state.quests.unclaimed(backcord_core::clock::now_ms()),
    )
        .hash(&mut hasher);
    hasher.finish()
}

/// The count's colour on the Quests button, when Questify gives it one.
pub fn badge_color(prefs: &Prefs) -> Option<Color> {
    active(prefs)
        .then_some(prefs.questify_settings.badge_color)
        .flatten()
        .map(hex)
}

/// A quest card's colour, by its group, when its tile colour is used.
pub fn tile_color(prefs: &Prefs, group: QuestGroup) -> Option<Color> {
    let settings = &prefs.questify_settings;
    let at = group.index();
    (active(prefs) && settings.tinted[at]).then(|| hex(settings.colors[at]))
}

/// 0xRRGGBB as a colour.
pub fn hex(colour: u32) -> Color {
    Color::from_rgb8((colour >> 16) as u8, (colour >> 8) as u8, colour as u8)
}

/// Black or white, whichever reads on `ground`.
pub fn ink_on(ground: Color) -> Color {
    let light = 0.299 * ground.r + 0.587 * ground.g + 0.114 * ground.b;
    if light > 0.6 {
        Color::BLACK
    } else {
        Color::WHITE
    }
}

/// Which of Questify's notifications `notice` is: a quest completed, new
/// quests or new excluded ones.
pub fn told(notice: Option<OwnNotice>) -> Option<usize> {
    match notice? {
        OwnNotice::QuestCompleted => Some(backcord_core::application::TOLD_COMPLETED),
        OwnNotice::NewQuests => Some(backcord_core::application::TOLD_NEW),
        OwnNotice::NewExcludedQuests => Some(backcord_core::application::TOLD_EXCLUDED),
        _ => None,
    }
}

/// Plays the sound chosen for the notification `kind`, at its volume.
pub fn play(app: &App, kind: usize) {
    let settings = &app.layout.prefs.questify_settings;
    let (Some(Some(sound)), Some(volume)) = (settings.sounds.get(kind), settings.volumes.get(kind))
    else {
        return;
    };
    let root = app.client.root();
    backcord_core::sounds::play(
        root,
        app.layout.voice.sound_file(root, *sound),
        *sound,
        backcord_core::sounds::gain(*volume),
        app.client.state().voice.speaker.as_deref(),
    );
}

/// Whether the notification `kind` shows, besides its sound.
pub fn notifies(prefs: &Prefs, kind: usize) -> bool {
    prefs
        .questify_settings
        .notify
        .get(kind)
        .copied()
        .unwrap_or(false)
}

/// The window lost its focus: the quest's video pauses, as Discord's does,
/// unless Questify keeps it playing. It's paused, so nothing more counts.
pub fn window_left(app: &mut App) {
    let prefs = &app.layout.prefs;
    if on(prefs) && prefs.questify_settings.keep_playing {
        return;
    }
    let playing = app.client.state().video.as_ref().is_some_and(|video| {
        video.room == backcord_core::quests::VIDEO_ROOM && video.playing && !video.ended
    });
    if playing {
        app.client.dispatch(Action::Video(VideoCommand::Pause));
    }
}

/// The quests read again every so often, as Questify's fetch interval
/// says, while Discord is connected, and auto-complete's reports every five
/// seconds while it or auto-enroll is on.
pub fn subscription(app: &App) -> Option<iced::Subscription<Message>> {
    let prefs = &app.layout.prefs;
    let state = app.client.state();
    if !active(prefs) || !state.discord_online || state.preview {
        return None;
    }
    let settings = &prefs.questify_settings;
    let mut ticks = Vec::new();
    if settings.fetch_every > 0 {
        ticks.push(
            iced::time::every(Duration::from_secs(u64::from(settings.fetch_every)))
                .map(|_| Message::Questify(Event::Refresh)),
        );
    }
    if settings.auto_complete || settings.auto_enroll {
        ticks.push(
            iced::time::every(Duration::from_secs(5)).map(|_| Message::Questify(Event::AutoTick)),
        );
    }
    (!ticks.is_empty()).then(|| iced::Subscription::batch(ticks))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Refresh => app.client.dispatch(Action::Quests(QuestInput::Refresh)),
        Event::Click(button) => {
            let click = app
                .layout
                .prefs
                .questify_settings
                .clicks
                .get(button)
                .copied()
                .unwrap_or(Click::Nothing);
            match click {
                Click::OpenQuests => app.client.dispatch(Action::Quests(QuestInput::Open)),
                Click::ContextMenu => return button_menu(app),
                Click::Settings => {
                    use crate::settings::{Event as Settings, Extra, Section};
                    let open = app.update(Message::Settings(Settings::Open(Section::Extras)));
                    let shown =
                        app.update(Message::Settings(Settings::Extra(Some(Extra::Questify))));
                    return Task::batch([open, shown]);
                }
                Click::Nothing => return Task::none(),
            }
        }
        Event::CardMenu(quest) => return card_menu(app, &quest),
        Event::AutoTick => app.client.dispatch(Action::Quests(QuestInput::AutoTick)),
        Event::OpenBar(quest) => app.client.dispatch(Action::Quests(QuestInput::Show(quest))),
        Event::CloseBar(quest) => close_bar(app, quest),
    }
    app.sync()
}

/// The Quest bar closed for `quest`, for the next starts too; those Discord
/// no longer lists aren't kept.
fn close_bar(app: &mut App, quest: String) {
    let mut closed = std::mem::take(&mut app.layout.prefs.quest_bar_closed);
    let page = &app.client.state().quests;
    closed.retain(|id| *id != quest && page.quest(id).is_some());
    closed.push(quest);
    crate::layout::store(app.client.root(), "quest_bar_closed", &closed);
    app.client
        .dispatch(Action::Quests(QuestInput::BarClosed(closed.clone())));
    app.layout.prefs.quest_bar_closed = closed;
}

/// The Quests button's menu: Mark All Ignored, Reset Ignored List and
/// Fetch Quests.
fn button_menu(app: &mut App) -> Task<Message> {
    let now = backcord_core::clock::now_ms();
    let page = &app.client.state().quests;
    let ignorable = page
        .list
        .value
        .iter()
        .flat_map(|list| &list.quests)
        .any(|quest| {
            !quest.claimed()
                && (quest.completed() || !quest.expired(now))
                && !app
                    .layout
                    .prefs
                    .questify_settings
                    .ignored
                    .contains(&quest.id)
        });
    let rows = vec![
        MenuRow {
            disabled: !ignorable,
            ..MenuRow::plain(MenuAct::Quest, tr("Mark All Ignored")).key("ignore-all")
        },
        MenuRow {
            disabled: app.layout.prefs.questify_settings.ignored.is_empty(),
            ..MenuRow::plain(MenuAct::Quest, tr("Reset Ignored List")).key("reset-ignored")
        },
        MenuRow::plain(MenuAct::Quest, tr("Fetch Quests")).key("fetch"),
    ];
    let at = app.pressed.get();
    app.win.menu = Some(Menu::new(at, rows));
    iced::widget::operation::focus(crate::app::NOBODY)
}

/// A quest card's menu: Enroll in Quest, and Mark as Ignored or Unmark as
/// Ignored.
fn card_menu(app: &mut App, quest: &str) -> Task<Message> {
    let now = backcord_core::clock::now_ms();
    let page = &app.client.state().quests;
    let Some(found) = page.quest(quest) else {
        return Task::none();
    };
    let blocked = page
        .list
        .value
        .as_ref()
        .and_then(|list| list.blocked_until_ms)
        .is_some_and(|until| until > now);
    let mut rows = Vec::new();
    if !found.accepted() {
        rows.push(MenuRow {
            disabled: blocked || found.expired(now) || page.busy.contains_key(quest),
            ..MenuRow::plain(MenuAct::Quest, tr("Enroll in Quest")).key(format!("enroll:{quest}"))
        });
    }
    let ignored = app
        .layout
        .prefs
        .questify_settings
        .ignored
        .iter()
        .any(|id| id == quest);
    rows.push(if ignored {
        MenuRow::plain(MenuAct::Quest, tr("Unmark as Ignored")).key(format!("unignore:{quest}"))
    } else {
        MenuRow::plain(MenuAct::Quest, tr("Mark as Ignored")).key(format!("ignore:{quest}"))
    });
    let at = app.pressed.get();
    app.win.menu = Some(Menu::new(at, rows));
    iced::widget::operation::focus(crate::app::NOBODY)
}

/// A row of Questify's menus chosen, by its key.
pub fn menu_act(app: &mut App, key: &str) -> Task<Message> {
    let now = backcord_core::clock::now_ms();
    let state = app.client.state();
    let list = state.quests.list.value.as_ref();
    let mut ignored = app.layout.prefs.questify_settings.ignored.clone();
    match key.split_once(':') {
        Some(("enroll", quest)) => {
            app.client
                .dispatch(Action::Quests(QuestInput::Accept(quest.to_owned())));
            return app.sync();
        }
        Some(("ignore", quest)) => ignored.push(quest.to_owned()),
        Some(("unignore", quest)) => ignored.retain(|id| id != quest),
        _ => match key {
            "ignore-all" => ignored.extend(
                list.iter()
                    .flat_map(|list| &list.quests)
                    .filter(|quest| !quest.claimed() && (quest.completed() || !quest.expired(now)))
                    .map(|quest| quest.id.clone()),
            ),
            "reset-ignored" => ignored.clear(),
            "fetch" => {
                app.client.dispatch(Action::Quests(QuestInput::Refresh));
                return app.sync();
            }
            _ => return Task::none(),
        },
    }
    // As Questify: only quests Discord still lists stay ignored.
    if let Some(list) = list {
        ignored.retain(|id| {
            list.quests.iter().any(|quest| quest.id == *id) || list.excluded.contains(id)
        });
    }
    ignored.sort();
    ignored.dedup();
    app.layout.prefs.questify_settings.ignored = ignored;
    crate::layout::store(
        app.client.root(),
        "questify_settings",
        &app.layout.prefs.questify_settings,
    );
    apply(&mut app.client, &app.layout.prefs);
    app.lists_shown = None;
    app.sync()
}
