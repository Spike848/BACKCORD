//! Free Layout: where the window's parts go, moved without breaking any:
//! the server list (the rail) and the channel list (the sidebar, with the
//! account panel under it) each at the window's left or right, the account
//! panel at the channel list's foot or top, and the call's voice panel in
//! the account panel or apart, floating at the other side of the chat.
//! Arrange mode shows a bar over the window that moves them while you look;
//! Settings → Themes → Layout has the same choices. Unset, everything is
//! where it always was.

use iced::{
    Alignment, Element, Point, Task,
    widget::{column, container, row, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    layout::Layout,
    widgets::{Anchor, Place},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Arrange mode on or off.
    Arrange(bool),
    /// The server list at the window's right (true) or left.
    RailRight(bool),
    /// The channel list, with the account panel, at the right or left.
    SidebarRight(bool),
    /// The account panel at the channel list's top (true) or foot.
    CardTop(bool),
    /// The voice panel apart from the account panel, floating on the
    /// chat's other side (true), or in it.
    VoiceApart(bool),
    /// Everything back where it always was.
    Reset,
}

/// The keys `layout.json` keeps them under.
const KEYS: [&str; 4] = [
    "ui_rail_right",
    "ui_sidebar_right",
    "ui_card_top",
    "ui_voice_apart",
];

pub fn rail_right(layout: &Layout) -> bool {
    layout.prefs.ui_rail_right.unwrap_or(false)
}

pub fn sidebar_right(layout: &Layout) -> bool {
    layout.prefs.ui_sidebar_right.unwrap_or(false)
}

pub fn card_top(layout: &Layout) -> bool {
    layout.prefs.ui_card_top.unwrap_or(false)
}

pub fn voice_apart(layout: &Layout) -> bool {
    layout.prefs.ui_voice_apart.unwrap_or(false)
}

/// The rail and the sidebar are on the same side, as one block.
pub fn together(layout: &Layout) -> bool {
    rail_right(layout) == sidebar_right(layout)
}

/// Whether anything is moved from where it always was.
pub fn moved(layout: &Layout) -> bool {
    rail_right(layout) || sidebar_right(layout) || card_top(layout) || voice_apart(layout)
}

/// The navigation's width at the window's left.
pub fn left_width(layout: &Layout) -> f32 {
    side_width(layout, false)
}

/// The navigation's width at the window's right.
pub fn right_width(layout: &Layout) -> f32 {
    side_width(layout, true)
}

fn side_width(layout: &Layout, right: bool) -> f32 {
    if crate::conversation::hides_channels(layout) {
        return 0.0;
    }
    let rail = if rail_right(layout) == right {
        crate::rail::shown(layout)
    } else {
        0.0
    };
    let sidebar = if sidebar_right(layout) == right {
        crate::sidebar::width(layout)
    } else {
        0.0
    };
    rail + sidebar
}

/// The sidebar's left edge in a window `window` wide.
pub fn sidebar_x(layout: &Layout, window: f32) -> f32 {
    let rail = crate::rail::shown(layout);
    if sidebar_right(layout) {
        window - crate::sidebar::width(layout) - if rail_right(layout) { rail } else { 0.0 }
    } else if rail_right(layout) {
        0.0
    } else {
        rail
    }
}

/// The width of the column the account panel spans: the rail's and the
/// sidebar's on one side, else the sidebar's.
pub fn card_column(layout: &Layout) -> f32 {
    if together(layout) {
        crate::conversation::navigation(layout)
    } else {
        crate::sidebar::width(layout)
    }
}

/// That column's left edge in a window `window` wide.
pub fn card_column_x(layout: &Layout, window: f32) -> f32 {
    if together(layout) {
        if sidebar_right(layout) {
            window - crate::conversation::navigation(layout)
        } else {
            0.0
        }
    } else {
        sidebar_x(layout, window)
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let root = app.client.root().to_owned();
    let prefs = &mut app.layout.prefs;
    let (key, slot, on) = match event {
        Event::Arrange(on) => {
            app.arranging = on;
            // Settings closes to show the window being arranged.
            return if on && app.win.settings.is_open() {
                Task::done(Message::Settings(crate::settings::Event::Close))
            } else {
                Task::none()
            };
        }
        Event::Reset => {
            crate::settings::backup::copies::before_reset(&root);
            prefs.ui_rail_right = None;
            prefs.ui_sidebar_right = None;
            prefs.ui_card_top = None;
            prefs.ui_voice_apart = None;
            for key in KEYS {
                crate::layout::store(&root, key, Option::<bool>::None);
            }
            return Task::none();
        }
        Event::RailRight(on) => (KEYS[0], &mut prefs.ui_rail_right, on),
        Event::SidebarRight(on) => (KEYS[1], &mut prefs.ui_sidebar_right, on),
        Event::CardTop(on) => (KEYS[2], &mut prefs.ui_card_top, on),
        Event::VoiceApart(on) => (KEYS[3], &mut prefs.ui_voice_apart, on),
    };
    *slot = Some(on);
    crate::layout::store(&root, key, on);
    Task::none()
}

fn message(event: Event) -> Message {
    Message::FreeLayout(event)
}

/// Two choices side by side, the one in force lit: each a button.
fn pair<'a>(
    theme: &'a crate::theme::Theme,
    label: &'static str,
    choices: [&'static str; 2],
    second: bool,
    pick: fn(bool) -> Event,
) -> Element<'a, Message> {
    let tr = backcord_iced_kit::i18n::tr;
    let button = |at: usize| {
        let chosen = (at == 1) == second;
        action(
            theme,
            tr(choices[at]),
            if chosen { Kind::Primary } else { Kind::Plain },
            (!chosen).then(|| message(pick(at == 1))),
        )
        .small()
    };
    column![
        text(tr(label)).size(12).color(theme.muted),
        row![button(0), button(1)].spacing(4),
    ]
    .spacing(4)
    .into()
}

/// Free Layout's choices, as Arrange mode's bar and Settings show them.
pub fn choices<'a>(theme: &'a crate::theme::Theme, layout: &Layout) -> Vec<Element<'a, Message>> {
    vec![
        pair(
            theme,
            "Server list",
            ["Left", "Right"],
            rail_right(layout),
            Event::RailRight,
        ),
        pair(
            theme,
            "Channel list",
            ["Left", "Right"],
            sidebar_right(layout),
            Event::SidebarRight,
        ),
        pair(
            theme,
            "Account panel",
            ["Bottom", "Top"],
            card_top(layout),
            Event::CardTop,
        ),
        pair(
            theme,
            "Voice panel",
            ["In the account panel", "Other side"],
            voice_apart(layout),
            Event::VoiceApart,
        ),
    ]
}

/// Arrange mode's bar, over the top of the window while it's on.
pub fn bar(app: &App) -> Option<Element<'_, Message>> {
    if !app.arranging {
        return None;
    }
    let theme = &app.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let mut line = row![text(tr("Arrange the window")).size(16).color(theme.text)]
        .spacing(16)
        .align_y(Alignment::End);
    for choice in choices(theme, &app.layout) {
        line = line.push(choice);
    }
    line = line
        .push(
            action(
                theme,
                tr("Reset"),
                Kind::Plain,
                moved(&app.layout).then(|| message(Event::Reset)),
            )
            .small(),
        )
        .push(
            action(
                theme,
                tr("Done"),
                Kind::Primary,
                Some(message(Event::Arrange(false))),
            )
            .small(),
        );
    let (ground, edge) = (theme.raised, theme.line);
    let card = container(line)
        .padding(12)
        .style(move |_| crate::style::panel(ground, edge, 8.0));
    let at = Point::new(16.0, crate::header::HEIGHT + 8.0);
    Some(Place::new(card, at, 8.0).into())
}

/// The voice panel apart from the account panel: the call's dock floating
/// over the chat at the side away from the channel list, above the
/// composer.
pub fn voice_card(app: &App) -> Option<Element<'_, Message>> {
    if !voice_apart(&app.layout) || crate::conversation::hides_card(&app.layout) {
        return None;
    }
    let ctx = crate::pictures::lit(app.ctx());
    let dock = crate::call::dock::view(ctx)?;
    let theme = ctx.look.theme;
    let (ground, edge) = (theme.raised, crate::account::seam(theme));
    let width = (crate::sidebar::width(&app.layout) - 2.0 * crate::account::INSET).max(200.0);
    let card = container(container(dock).padding(1).clip(true))
        .width(width)
        .style(move |_| crate::style::panel(ground, edge, 8.0));
    let x = if sidebar_right(&app.layout) {
        crate::conversation::chat_left(app) + 16.0
    } else {
        crate::conversation::chat_right(app) - width - 16.0
    };
    let bottom = crate::composer::composer_buttons_top(app) - 12.0;
    Some(
        Place::new(card, Point::new(x.max(0.0), bottom), 8.0)
            .anchor(Anchor::Bottom)
            .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_everything_is_where_it_was() {
        let layout = Layout::default();
        assert!(!moved(&layout));
        let rail = crate::rail::shown(&layout);
        let sidebar = crate::sidebar::width(&layout);
        assert_eq!(left_width(&layout), rail + sidebar);
        assert_eq!(right_width(&layout), 0.0);
        assert_eq!(sidebar_x(&layout, 1200.0), rail);
        assert_eq!(card_column(&layout), rail + sidebar);
        assert_eq!(card_column_x(&layout, 1200.0), 0.0);
    }

    #[test]
    fn each_part_goes_to_its_side() {
        let mut layout = Layout::default();
        let rail = crate::rail::shown(&layout);
        let sidebar = crate::sidebar::width(&layout);
        // The channel list right, the server list left: apart.
        layout.prefs.ui_sidebar_right = Some(true);
        assert_eq!(left_width(&layout), rail);
        assert_eq!(right_width(&layout), sidebar);
        assert_eq!(sidebar_x(&layout, 1200.0), 1200.0 - sidebar);
        assert_eq!(card_column(&layout), sidebar);
        assert_eq!(card_column_x(&layout, 1200.0), 1200.0 - sidebar);
        // Both right: one block, the server list at the window's edge.
        layout.prefs.ui_rail_right = Some(true);
        assert_eq!(left_width(&layout), 0.0);
        assert_eq!(right_width(&layout), rail + sidebar);
        assert_eq!(sidebar_x(&layout, 1200.0), 1200.0 - rail - sidebar);
        assert_eq!(card_column_x(&layout, 1200.0), 1200.0 - rail - sidebar);
        // The server list right, the channel list left.
        layout.prefs.ui_sidebar_right = Some(false);
        assert_eq!(left_width(&layout), sidebar);
        assert_eq!(right_width(&layout), rail);
        assert_eq!(sidebar_x(&layout, 1200.0), 0.0);
    }
}
