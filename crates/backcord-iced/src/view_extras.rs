//! What the window does for the plug-ins of the missing-features list,
//! part 3 (`settings/pages/view_extras_page.rs`): No Minimum Window Size's
//! least size, Date Viewer's line under the member list and Zoom per
//! Account's levels.

use std::time::Duration;

use iced::{Element, Length, Size, Task, widget::container, widget::text};

use crate::{
    app::{App, Message},
    ctx::Ctx,
    layout::Prefs,
    settings::view_extras_page::{self, ViewExtras, flag, is_on},
};

/// The least the window shrinks to with No Minimum Window Size.
pub const SMALL: Size = Size::new(320.0, 240.0);
/// Date Viewer's line: its height.
const DATE_HEIGHT: f32 = 52.0;
/// What a level of Zoom per Account is kept under in `mp3_text`, before
/// the account's id.
pub const ZOOM: &str = "zoom:";

/// What these plug-ins keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// Whether the window's least size is the small one, as last told to
    /// the desktop.
    small: bool,
    /// The account whose zoom shows.
    zoom_account: Option<String>,
    /// GIF Roulette asked Discord for the favourite GIFs.
    gifs_asked: bool,
    /// Confetti's (`confetti.rs`).
    pub confetti: crate::confetti::State,
}

/// The main window's least size: the usual one, or [`SMALL`] with No
/// Minimum Window Size.
pub fn min_size(prefs: &Prefs) -> Size {
    if is_on(prefs, ViewExtras::SmallWindow) {
        SMALL
    } else {
        crate::shell::MIN_SIZE
    }
}

/// Follows what changed in the settings or the core: the window's least
/// size, and the account whose zoom shows.
pub fn sync(app: &mut App) -> Task<Message> {
    let mut tasks = Vec::new();
    let small = is_on(&app.layout.prefs, ViewExtras::SmallWindow);
    if small != app.view_extras.small {
        app.view_extras.small = small;
        if let Some(window) = app.shell.window.filter(|_| !crate::chatwin::is_child()) {
            tasks.push(iced::window::set_min_size(
                window,
                Some(min_size(&app.layout.prefs)),
            ));
        }
    }
    tasks.push(sync_zoom(app));
    // Audio Scope: the core keeps what plays only while it's on.
    backcord_core::audio_scope::set_on(is_on(&app.layout.prefs, ViewExtras::AudioScope));
    // GIF Roulette: the favourite GIFs, asked for once, ahead of its command.
    if is_on(&app.layout.prefs, ViewExtras::GifRoulette)
        && !app.view_extras.gifs_asked
        && app.client.state().discord_online
        && app.client.state().favorite_gifs.is_none()
    {
        app.view_extras.gifs_asked = true;
        app.client
            .dispatch(backcord_core::application::Action::LoadFavoriteGifs);
    }
    Task::batch(tasks)
}

/// The level Zoom per Account keeps for `account`.
pub fn kept_zoom(prefs: &Prefs, account: &str) -> Option<f32> {
    view_extras_page::text(prefs, &format!("{ZOOM}{account}"))
        .parse::<f32>()
        .ok()
        .filter(|level| level.is_finite())
        .map(|level| backcord_core::zoom::saved(Some(level)))
}

/// Zoom per Account: an account just switched to takes the level kept for
/// it; one with none yet keeps the level the window shows, so it comes back
/// to it after another account's.
fn sync_zoom(app: &mut App) -> Task<Message> {
    if !is_on(&app.layout.prefs, ViewExtras::AccountZoom) {
        app.view_extras.zoom_account = None;
        return Task::none();
    }
    let account = app.client.state().account.clone();
    if account == app.view_extras.zoom_account {
        return Task::none();
    }
    app.view_extras.zoom_account.clone_from(&account);
    let Some(account) = account else {
        return Task::none();
    };
    match kept_zoom(&app.layout.prefs, &account) {
        Some(level) => crate::reading::zoom_to(app, level),
        None => {
            let level = crate::reading::usual_zoom(app);
            zoomed(app, level);
            Task::none()
        }
    }
}

/// The window was zoomed to `level`: Zoom per Account keeps it for the
/// account signed in.
pub fn zoomed(app: &mut App, level: f32) {
    if !is_on(&app.layout.prefs, ViewExtras::AccountZoom) {
        return;
    }
    let Some(account) = app.client.state().account.clone() else {
        return;
    };
    app.layout
        .prefs
        .mp3_text
        .insert(format!("{ZOOM}{account}"), level.to_string());
    crate::layout::store(app.client.root(), "mp3_text", &app.layout.prefs.mp3_text);
}

/// Date Viewer's words at `now`: the time, then the weekday and the date.
pub fn date_words(
    now: chrono::DateTime<chrono::Local>,
    seconds: bool,
    twelve: bool,
) -> (String, String) {
    let time = match (twelve, seconds) {
        (true, true) => "%I:%M:%S %p",
        (true, false) => "%I:%M %p",
        (false, true) => "%H:%M:%S",
        (false, false) => "%H:%M",
    };
    let weekday = backcord_iced_kit::i18n::tr(match chrono::Datelike::weekday(&now) {
        chrono::Weekday::Mon => "Monday",
        chrono::Weekday::Tue => "Tuesday",
        chrono::Weekday::Wed => "Wednesday",
        chrono::Weekday::Thu => "Thursday",
        chrono::Weekday::Fri => "Friday",
        chrono::Weekday::Sat => "Saturday",
        chrono::Weekday::Sun => "Sunday",
    });
    (
        now.format(time).to_string(),
        format!("{weekday}, {}", now.format("%d/%m/%Y")),
    )
}

/// Date Viewer's line under the member list, while it's on.
pub fn date_line<'a>(cx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let prefs = &cx.layout.prefs;
    if !is_on(prefs, ViewExtras::DateViewer) {
        return None;
    }
    let theme = cx.look.theme;
    let seconds = flag(prefs, view_extras_page::DATE_SECONDS);
    let twelve = prefs.twelve_hour_clock;
    // Read again as they redraw, each second with seconds shown, else each
    // quarter minute, with no message: the window isn't built again for
    // the clock.
    let every = if seconds {
        Duration::from_secs(1)
    } else {
        Duration::from_secs(15)
    };
    let words = move || date_words(chrono::Local::now(), seconds, twelve);
    let line = theme.outline_chat;
    Some(
        container(
            iced::widget::column![
                crate::widgets::part_text(every, move || words().0)
                    .filling(0.5)
                    .size(14)
                    .color(theme.text),
                crate::widgets::part_text(every, move || words().1)
                    .filling(0.5)
                    .size(12)
                    .color(theme.muted),
            ]
            .spacing(2)
            .align_x(iced::Alignment::Center),
        )
        .width(Length::Fill)
        .height(DATE_HEIGHT)
        .center_x(Length::Fill)
        .center_y(DATE_HEIGHT)
        .style(move |_| container::Style {
            border: iced::Border {
                color: line,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .into(),
    )
}

/// Chat Bubbles: the room a bubble takes before and after the message,
/// out of the row's own.
pub const BUBBLE_SIDE: f32 = 8.0;

/// Chat Bubbles: the ground behind `message` and its corners, in the shape
/// chosen; none for a notice, or while it's off.
pub fn bubble(
    ctx: Ctx<'_>,
    message: &backcord_core::chat::ChatMessage,
) -> Option<(iced::Color, iced::border::Radius)> {
    if !is_on(&ctx.layout.prefs, ViewExtras::ChatBubbles) || message.notice.is_some() {
        return None;
    }
    Some((
        bubble_ground(ctx.look.theme, message.own),
        crate::style::corners(view_extras_page::bubble_corners(&ctx.layout.prefs)),
    ))
}

/// A bubble's ground, this account's in the accent.
pub fn bubble_ground(theme: &crate::theme::Theme, own: bool) -> iced::Color {
    if own {
        iced::Color {
            a: 0.22,
            ..theme.accent
        }
    } else {
        iced::Color {
            a: 0.07,
            ..theme.text
        }
    }
}

/// Dim Around the Chat: whether what's beside the chat is shaded now, while
/// one is open to read and not a call, the friends or the shop.
pub fn dims(app: &App) -> bool {
    is_on(&app.layout.prefs, ViewExtras::ChatDim)
        && crate::friends::dm_screen(app).is_none()
        && !crate::call::stage::voice_selected(app)
        && !crate::call::stage::theatre_shown(app)
        && app.client.state().selected_room().is_some()
}

/// Dim Around the Chat: `part`, which isn't the chat, under its shade while
/// there's one. Always wrapped, so it keeps its state as it's turned on.
pub fn beside_chat<'a>(app: &App, part: Element<'a, Message>) -> Element<'a, Message> {
    backcord_iced_kit::widgets::aside::aside(part, app.theme.chat, dims(app))
}

/// Dim Around the Chat's key: on, or off again.
pub fn turn_dim(app: &mut App) -> Task<Message> {
    let on = !is_on(&app.layout.prefs, ViewExtras::ChatDim);
    app.settings_apply(crate::settings::Event::Pref(
        crate::settings::Pref::ViewExtras(view_extras_page::Setting::On(ViewExtras::ChatDim, on)),
    ))
}

/// Server Labels: how much wider the names make the server list.
pub const LABELS: f32 = 132.0;

/// How much wider Server Labels makes the server list: nothing while off.
pub fn labels_width(prefs: &Prefs) -> f32 {
    if is_on(prefs, ViewExtras::ServerLabels) {
        LABELS
    } else {
        0.0
    }
}

/// Server Labels: a row's name beside its tile of `side`, which a click
/// opens as the tile's.
pub fn server_label<'a>(
    cx: Ctx<'a>,
    item: &'a crate::rail::RailItem,
    side: f32,
    press: Message,
) -> Option<Element<'a, Message>> {
    if !is_on(&cx.layout.prefs, ViewExtras::ServerLabels) {
        return None;
    }
    let theme = cx.look.theme;
    let ink = if item.selected || item.unread {
        theme.text
    } else {
        theme.secondary
    };
    let name = container(
        text(item.name.as_str())
            .size(13)
            .color(ink)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .width(LABELS)
    .height(side)
    .padding(iced::Padding::ZERO.right(8))
    .align_y(iced::Alignment::Center)
    .clip(true);
    Some(
        iced::widget::mouse_area(iced::widget::column![
            iced::widget::Space::new().height(crate::rail::LABEL_TOP),
            name
        ])
        .interaction(iced::mouse::Interaction::Pointer)
        .on_press(press)
        .into(),
    )
}

/// Muted Badges' choices, as the server list and the channel list read
/// them: all off while the plug-in is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MutedBadges {
    /// A muted channel's mentions show no badge.
    pub no_channel_mentions: bool,
    /// Nor do a muted server's.
    pub no_server_mentions: bool,
    /// A muted server shows its unread dot.
    pub server_unread: bool,
    /// A muted server shows its voice speaker.
    pub server_voice: bool,
}

impl MutedBadges {
    pub fn of(prefs: &Prefs) -> Self {
        let on = |key| view_extras_page::muted_choice(prefs, key);
        Self {
            no_channel_mentions: on("muted_no_channel_mentions"),
            no_server_mentions: on("muted_no_server_mentions"),
            server_unread: on("muted_server_unread"),
            server_voice: on("muted_server_voice"),
        }
    }

    /// Whether the mentions of a channel show no badge: it's muted, or its
    /// server is, and that was chosen.
    pub fn quiet(self, server_muted: bool, channel_muted: bool) -> bool {
        (self.no_channel_mentions && channel_muted) || (self.no_server_mentions && server_muted)
    }
}

/// GIF Roulette's commands, as written alone in the composer.
pub const ROULETTE: [&str; 2] = ["/gifroulette", "/roulette"];

/// Whether `text` is GIF Roulette's command and nothing else.
pub fn roulette_asked(text: &str) -> bool {
    let text = text.trim();
    ROULETTE
        .iter()
        .any(|command| text.eq_ignore_ascii_case(command))
}

/// One of `favorites`' pages, by `seed`; none of none.
pub fn roulette_pick(favorites: &[backcord_core::chat::FavoriteGif], seed: u64) -> Option<&str> {
    let count = u64::try_from(favorites.len())
        .ok()
        .filter(|count| *count > 0)?;
    let at = usize::try_from(seed % count).ok()?;
    favorites.get(at).map(|favorite| favorite.url.as_str())
}

/// GIF Roulette, at Enter in a Discord conversation's composer: its
/// command becomes one of the favourite GIFs' links, which goes as the
/// message. True when it was asked with no favourite to send: the command
/// stays written, and the favourites are asked for.
pub fn roulette(app: &mut App, text: &mut String) -> bool {
    if !is_on(&app.layout.prefs, ViewExtras::GifRoulette) || !roulette_asked(text) {
        return false;
    }
    let picked = app
        .client
        .state()
        .favorite_gifs
        .as_deref()
        .and_then(|favorites| roulette_pick(favorites, backcord_core::fun_text::seed()))
        .map(str::to_owned);
    match picked {
        Some(link) => {
            *text = link;
            false
        }
        None => {
            app.client
                .dispatch(backcord_core::application::Action::LoadFavoriteGifs);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_least_size_is_the_usual_one_until_the_plugin_is_on() {
        let mut prefs = Prefs::default();
        assert_eq!(min_size(&prefs), crate::shell::MIN_SIZE);
        prefs
            .mp3_on
            .insert(ViewExtras::SmallWindow.key().into(), true);
        assert_eq!(min_size(&prefs), SMALL);
    }

    #[test]
    fn the_date_reads_on_either_clock() {
        use chrono::TimeZone as _;
        let at = chrono::Local
            .with_ymd_and_hms(2026, 12, 9, 15, 4, 5)
            .single()
            .expect("a time");
        assert_eq!(date_words(at, false, false).0, "15:04");
        assert_eq!(date_words(at, true, false).0, "15:04:05");
        assert_eq!(date_words(at, false, true).0, "03:04 PM");
        assert_eq!(date_words(at, false, false).1, "Wednesday, 09/12/2026");
    }

    #[test]
    fn an_accounts_zoom_is_one_of_the_levels() {
        let mut prefs = Prefs::default();
        assert_eq!(kept_zoom(&prefs, "a"), None);
        prefs.mp3_text.insert(format!("{ZOOM}a"), "1.25".into());
        assert_eq!(kept_zoom(&prefs, "a"), Some(1.25));
        prefs.mp3_text.insert(format!("{ZOOM}b"), "what".into());
        assert_eq!(kept_zoom(&prefs, "b"), None);
    }

    #[test]
    fn the_server_list_widens_only_with_server_labels() {
        let mut prefs = Prefs::default();
        assert_eq!(labels_width(&prefs), 0.0);
        prefs
            .mp3_on
            .insert(ViewExtras::ServerLabels.key().into(), true);
        assert_eq!(labels_width(&prefs), LABELS);
    }

    #[test]
    fn muted_badges_quiets_only_what_was_chosen() {
        let mut prefs = Prefs::default();
        assert_eq!(MutedBadges::of(&prefs), MutedBadges::default());
        assert!(!MutedBadges::of(&prefs).quiet(true, true));
        prefs
            .mp3_on
            .insert(ViewExtras::MutedBadges.key().into(), true);
        let chosen = MutedBadges::of(&prefs);
        assert!(chosen.quiet(false, true), "a muted channel's, as it starts");
        assert!(!chosen.quiet(true, false), "not a muted server's");
        prefs
            .mp3_text
            .insert("muted_no_server_mentions".into(), "1".into());
        assert!(MutedBadges::of(&prefs).quiet(true, false));
    }

    #[test]
    fn gif_roulette_reads_its_command_alone_and_picks_a_favourite() {
        assert!(roulette_asked(" /GifRoulette "));
        assert!(roulette_asked("/roulette"));
        assert!(!roulette_asked("/roulette now"));
        assert!(!roulette_asked("roulette"));
        let favourite = |url: &str| backcord_core::chat::FavoriteGif {
            url: url.into(),
            ..Default::default()
        };
        assert_eq!(roulette_pick(&[], 5), None);
        let kept = [favourite("a"), favourite("b"), favourite("c")];
        assert_eq!(roulette_pick(&kept, 0), Some("a"));
        assert_eq!(roulette_pick(&kept, 5), Some("c"));
    }
}
