//! What Settings' Accessibility keeps, applied: reduced motion and high
//! contrast (the system's own choice until one is made here), the colours'
//! saturation, where role colours show, underlined links, marks on the
//! switches and the space between groups of messages. The page is
//! `settings/pages/accessibility.rs`; docs/client/settings.md describes it.

use std::cell::Cell;

use backcord_iced_kit::{access as kit, theme::Theme, widgets::motion};
use iced::{
    Color, Element,
    widget::{Space, container},
};

use crate::{app::Message, layout::Prefs, timeline::GROUP_GAP};

/// What the system asks of every app: Windows' "Animation effects" off, a
/// contrast theme on, and its "Text size" in percent, 0 where it says none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SystemAccess {
    pub still: bool,
    pub contrast: bool,
    pub text: u32,
}

/// Where role colours show, as Discord's "Role colors".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RoleColours {
    #[default]
    InNames,
    /// A dot before the name, which keeps the text's own ink.
    NextToNames,
    Hidden,
}

impl RoleColours {
    fn of(kept: u8) -> Self {
        match kept {
            1 => Self::NextToNames,
            2 => Self::Hidden,
            _ => Self::InNames,
        }
    }
}

/// The space above each group of messages, by the choice's place.
pub const GROUP_GAPS: [f32; 3] = [6.0, GROUP_GAP, 28.0];
/// What the lists' rows gain in height, by the choice's place: the
/// channels', the DMs' and the members'.
const LIST_ROOM: [f32; 3] = [-4.0, 0.0, 4.0];
/// How long an in-app notification shows, in seconds, by the choice's
/// place; the last stays until it's closed.
const NOTICE_SECONDS: [Option<u64>; 4] = [Some(4), Some(6), Some(12), None];

thread_local! {
    static ROLES: Cell<RoleColours> = const { Cell::new(RoleColours::InNames) };
    static CONTRAST: Cell<bool> = const { Cell::new(false) };
    static GROUPS: Cell<f32> = const { Cell::new(GROUP_GAP) };
    static LISTS: Cell<f32> = const { Cell::new(0.0) };
    static NOTICE: Cell<Option<u64>> = const { Cell::new(NOTICE_SECONDS[1]) };
    /// The system's choices as last read.
    static SYSTEM: Cell<Option<SystemAccess>> = const { Cell::new(None) };
    /// A light theme's chat and text, none on a dark one.
    static LIGHT: Cell<Option<(Color, Color)>> = const { Cell::new(None) };
}

/// Takes in the theme shown: on a light one, role colours are deepened as
/// far as they need to read on its chat ([`role`]).
pub fn follow(theme: &Theme) {
    LIGHT.set((!theme.dark).then_some((theme.chat, theme.text)));
}

/// The system's choices, as last read.
fn system() -> SystemAccess {
    SYSTEM.get().unwrap_or_else(|| {
        let read = crate::desktop::desktop().access();
        SYSTEM.set(Some(read));
        read
    })
}

/// Reads the system's choices again; whether any is another now.
pub fn reread() -> bool {
    let read = crate::desktop::desktop().access();
    SYSTEM.replace(Some(read)) != Some(read)
}

/// The zoom the system's text size asks for, until one is chosen here: the
/// level at it or just under, and never smaller than usual.
pub fn system_zoom() -> f32 {
    zoom_for(system().text)
}

fn zoom_for(percent: u32) -> f32 {
    let wanted = percent as f32 / 100.0 + 0.001;
    backcord_core::zoom::LEVELS
        .into_iter()
        .filter(|level| *level <= wanted)
        .fold(1.0, f32::max)
}

/// Whether the window's animations show at once: as chosen, else as the
/// system says. Moving pictures stop only when it's chosen
/// (`pictures::plays`).
pub fn still(prefs: &Prefs) -> bool {
    prefs.reduce_motion.unwrap_or_else(|| system().still)
}

fn contrast(prefs: &Prefs) -> bool {
    prefs.high_contrast.unwrap_or_else(|| system().contrast)
}

/// The place of the choice kept for the space between groups.
pub fn group_choice(prefs: &Prefs) -> usize {
    usize::from(prefs.group_space.unwrap_or(1)).min(GROUP_GAPS.len() - 1)
}

/// The place of the choice kept for the lists' density.
pub fn list_choice(prefs: &Prefs) -> usize {
    usize::from(prefs.list_space.unwrap_or(1)).min(LIST_ROOM.len() - 1)
}

/// The place of the choice kept for how long notifications show.
pub fn notice_choice(prefs: &Prefs) -> usize {
    usize::from(prefs.notice_time.unwrap_or(1)).min(NOTICE_SECONDS.len() - 1)
}

/// Takes what `prefs` keep, before anything is drawn and at each change.
pub fn apply(prefs: &Prefs) {
    motion::set_reduce_motion(still(prefs));
    kit::set_underline_links(prefs.underline_links == Some(true));
    kit::set_switch_marks(prefs.switch_marks == Some(true));
    kit::set_saturation(prefs.saturation.unwrap_or(100));
    ROLES.set(RoleColours::of(prefs.role_colours));
    CONTRAST.set(contrast(prefs));
    GROUPS.set(GROUP_GAPS[group_choice(prefs)]);
    LISTS.set(LIST_ROOM[list_choice(prefs)]);
    NOTICE.set(NOTICE_SECONDS[notice_choice(prefs)]);
}

/// What a list's row is taller by, as its density is chosen.
pub fn list_room() -> f32 {
    LISTS.get()
}

/// How long an in-app notification shows; none until it's closed.
pub fn notice_time() -> Option<std::time::Duration> {
    NOTICE.get().map(std::time::Duration::from_secs)
}

/// The space above a group's first message.
pub fn group_gap() -> f32 {
    GROUPS.get()
}

/// A role's colour less saturated, as chosen, and read on a light theme.
fn soft(rgb: u32) -> u32 {
    use backcord_iced_kit::theme;
    let light = LIGHT.get();
    if kit::saturation() >= 100 && light.is_none() {
        return rgb;
    }
    let color = kit::soften(crate::style::hex(rgb));
    theme::rgb(match light {
        Some((ground, text)) => theme::legible(color, ground, text),
        None => color,
    })
}

/// The colour a name takes from its role: none unless they show in names.
pub fn role(color: Option<u32>) -> Option<u32> {
    color
        .filter(|_| ROLES.get() == RoleColours::InNames)
        .map(soft)
}

/// A gradient role's other colours, as [`role`] takes its first.
pub fn role_gradient(gradient: Option<(u32, Option<u32>)>) -> Option<(u32, Option<u32>)> {
    gradient
        .filter(|_| ROLES.get() == RoleColours::InNames)
        .map(|(second, third)| (soft(second), third.map(soft)))
}

/// What fills a role's dot, `ink` or the gradient of a role with more
/// colours, at `alpha`, from left to right.
pub fn role_paint(
    ink: Color,
    gradient: Option<(u32, Option<u32>)>,
    alpha: f32,
) -> iced::Background {
    let first = crate::style::faded(ink, alpha);
    let Some((second, third)) = gradient else {
        return first.into();
    };
    let stop = |rgb: u32| crate::style::faded(crate::style::hex(rgb), alpha);
    let linear = iced::gradient::Linear::new(iced::Degrees(90.0)).add_stop(0.0, first);
    let linear = match third {
        Some(third) => linear
            .add_stop(0.5, stop(second))
            .add_stop(1.0, stop(third)),
        None => linear.add_stop(1.0, stop(second)),
    };
    iced::Background::Gradient(linear.into())
}

/// The dot of a role's colour before a name, where they show so.
pub fn role_dot<'a>(color: Option<u32>) -> Option<Element<'a, Message>> {
    let ink = crate::style::hex(soft(
        color.filter(|_| ROLES.get() == RoleColours::NextToNames)?,
    ));
    Some(
        container(Space::new())
            .width(8)
            .height(8)
            .style(move |_| crate::style::rounded(ink, 4.0))
            .into(),
    )
}

/// Every colour of a theme less saturated.
macro_rules! soften_all {
    ($($name:ident,)*) => {
        fn softened(theme: &mut Theme) {
            $(theme.$name = kit::soften(theme.$name);)*
        }
    };
}

backcord_iced_kit::for_theme_colours!(soften_all);

/// `color` moved `by` of the way to `to`, its alpha kept.
fn towards(color: Color, to: Color, by: f32) -> Color {
    let step = |from: f32, to: f32| from + (to - from) * by;
    Color {
        r: step(color.r, to.r),
        g: step(color.g, to.g),
        b: step(color.b, to.b),
        a: color.a,
    }
}

/// `theme` as Accessibility has it: less saturated, and with High
/// contrast its inks and lines plainer against their grounds.
pub fn theme(mut theme: Theme) -> Theme {
    follow(&theme);
    let contrast = CONTRAST.get();
    if !contrast && kit::saturation() >= 100 {
        return theme;
    }
    softened(&mut theme);
    if contrast {
        let ink = if theme.dark {
            Color::WHITE
        } else {
            Color::BLACK
        };
        theme.text = ink;
        theme.secondary = towards(theme.secondary, ink, 0.75);
        theme.muted = towards(theme.muted, ink, 0.6);
        theme.faint = towards(theme.faint, ink, 0.5);
        theme.link = towards(theme.link, ink, 0.35);
        theme.danger_text = towards(theme.danger_text, ink, 0.35);
        let line = |color: Color| Color {
            a: color.a.max(0.7),
            ..towards(color, ink, 0.4)
        };
        theme.line = line(theme.line);
        theme.edge = line(theme.edge);
        theme.outline = line(theme.outline);
        theme.outline_chat = line(theme.outline_chat);
        theme.outline_field = line(theme.outline_field);
        theme.scrollbar = line(theme.scrollbar);
        theme.scrollbar_hover = line(theme.scrollbar_hover);
    }
    theme.worked_out()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_systems_text_size_is_a_zoom_level_and_never_a_smaller_one() {
        assert_eq!(zoom_for(0), 1.0);
        assert_eq!(zoom_for(100), 1.0);
        for percent in [125, 160, 225] {
            let level = zoom_for(percent);
            assert!(backcord_core::zoom::LEVELS.contains(&level));
            assert!(level > 1.0 && level <= percent as f32 / 100.0 + 0.001);
        }
    }

    #[test]
    fn lists_and_notifications_are_as_chosen() {
        apply(&Prefs::default());
        assert_eq!(list_room(), 0.0);
        assert_eq!(notice_time(), Some(crate::notices::LASTS));
        apply(&Prefs {
            list_space: Some(0),
            notice_time: Some(3),
            ..Prefs::default()
        });
        assert!(list_room() < 0.0);
        assert_eq!(notice_time(), None);
        apply(&Prefs::default());
    }

    #[test]
    fn a_role_of_several_colours_has_a_dot_of_them_all() {
        let plain = role_paint(Color::BLACK, None, 1.0);
        assert_eq!(plain, iced::Background::Color(Color::BLACK));
        let stops = |gradient| match role_paint(Color::BLACK, Some(gradient), 1.0) {
            iced::Background::Gradient(iced::Gradient::Linear(linear)) => {
                linear.stops.iter().flatten().count()
            }
            iced::Background::Color(_) => 0,
        };
        assert_eq!(stops((0xff_00_00, None)), 2);
        assert_eq!(stops((0xff_00_00, Some(0x00_ff_00))), 3);
    }

    #[test]
    fn role_colours_show_in_names_beside_them_or_nowhere() {
        let red = Some(0xff_00_00);
        let mut prefs = Prefs::default();
        apply(&prefs);
        assert_eq!(role(red), red);
        assert!(role_dot(red).is_none());
        prefs.role_colours = 1;
        apply(&prefs);
        assert_eq!(role(red), None);
        assert!(role_dot(red).is_some());
        assert!(role_dot(None).is_none(), "no role, no dot");
        prefs.role_colours = 2;
        apply(&prefs);
        assert_eq!(role(red), None);
        assert!(role_dot(red).is_none());
        apply(&Prefs::default());
    }

    #[test]
    fn high_contrast_makes_the_text_plain_and_the_default_changes_nothing() {
        let plain = {
            let mut theme = Theme::new("test", true);
            theme.text = Color::from_rgb8(0xdb, 0xde, 0xe1);
            theme.muted = Color::from_rgb8(0x80, 0x84, 0x8e);
            theme.worked_out()
        };
        apply(&Prefs::default());
        assert_eq!(theme(plain.clone()), plain);
        apply(&Prefs {
            high_contrast: Some(true),
            ..Prefs::default()
        });
        let strong = theme(plain.clone());
        assert_eq!(strong.text, Color::WHITE);
        assert!(strong.muted.r > plain.muted.r);
        apply(&Prefs::default());
    }
}
