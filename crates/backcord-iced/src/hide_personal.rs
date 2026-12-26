//! Hide Personal Info (`settings/pages/guard_extras_page.rs`): what Settings
//! shows of this account's sessions (where and when) and linked accounts'
//! names is drawn as dots, and shows in full while the pointer is on it.
//! The email and the phone number are masked until revealed already.

use iced::{
    Color, Element,
    widget::{text, tooltip},
};

use crate::{app::Message, controls, settings::guard_extras_page};

/// Whether Hide Personal Info is on.
pub fn on(prefs: &crate::layout::Prefs) -> bool {
    guard_extras_page::is_on(prefs, guard_extras_page::GuardExtras::PrivateInfo)
}

/// Whether Stream Proof hides personal info now: it's on, and Hide
/// Personal Information with it.
pub fn streaming(cx: crate::ctx::Ctx<'_>) -> bool {
    cx.stream_proof && cx.layout.prefs.stream_proof_private.unwrap_or(true)
}

/// Whether what Hide Personal Info covers is covered now: by it, or by
/// Stream Proof.
pub fn covered(cx: crate::ctx::Ctx<'_>) -> bool {
    on(&cx.layout.prefs) || streaming(cx)
}

/// `value` as dots: as many as its characters, twelve at most, so its
/// length tells little.
pub fn dots(value: &str) -> String {
    "•".repeat(value.chars().count().clamp(4, 12))
}

/// `label`, which says `value`, covered while `covered`: dots in its
/// place, and the value under the pointer.
pub fn veil<'a>(
    theme: &crate::theme::Theme,
    covered: bool,
    value: &str,
    label: iced::widget::Text<'a>,
    size: f32,
    ink: Color,
) -> Element<'a, Message> {
    if !covered || value.is_empty() {
        return label.into();
    }
    tooltip(
        text(dots(value)).size(size).color(ink),
        controls::tip(theme, value.to_owned()),
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

#[cfg(test)]
mod tests {
    use super::dots;

    #[test]
    fn dots_say_little_of_the_length() {
        assert_eq!(dots("ab"), "••••");
        assert_eq!(
            dots("Milan, Lombardy, Italy · 2 hours ago").chars().count(),
            12
        );
    }
}
