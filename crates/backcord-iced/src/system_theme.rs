//! Themes' "Match Windows' light or dark": while it's on, a light theme
//! shows while Windows' apps are light and a dark one while they're dark.
//! The two are the light theme and the dark one last shown, Discord Light
//! and Discord Phoenix before there's one. The theme turns only when
//! Windows does, so another chosen meanwhile stays until then. Windows is
//! asked as BACKCORD's window comes to the front and as it says one of its
//! settings changed, never on a timer.

use iced::Task;

use crate::{
    app::{App, Message},
    layout::Prefs,
    themes::Themes,
};

/// The themes shown before one of that kind was.
const LIGHT: &str = "discord-light";
const DARK: &str = "discord";

/// Whether the system says which it is, so the setting can be offered.
pub fn offered() -> bool {
    static OFFERED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OFFERED.get_or_init(|| crate::desktop::desktop().dark_apps().is_some())
}

/// The theme to show now that the system's apps are `dark` or not, if it's
/// another than the one shown: `prefs` remember what the system was and
/// which theme is left, to come back to. None while the setting is off or
/// Auto Theme Switcher goes by the clock.
pub fn turn(prefs: &mut Prefs, themes: &Themes, dark: bool) -> Option<String> {
    if prefs.theme_system != Some(true)
        || crate::settings::Tweak::AutoTheme.on(prefs)
        || prefs.theme_system_dark == Some(dark)
    {
        return None;
    }
    prefs.theme_system_dark = Some(dark);
    let shown = themes.chosen_id().to_owned();
    let is = |id: &str| themes.find(id).map(|theme| theme.dark);
    if is(&shown) == Some(dark) {
        return None;
    }
    let (left, next) = if dark {
        (&mut prefs.theme_light, &prefs.theme_dark)
    } else {
        (&mut prefs.theme_dark, &prefs.theme_light)
    };
    // One deleted or changed to the other kind since is passed over.
    let next = next
        .clone()
        .filter(|id| is(id) == Some(dark))
        .unwrap_or_else(|| if dark { DARK } else { LIGHT }.to_owned());
    *left = Some(shown);
    Some(next)
}

/// What [`turn`] remembers, by its keys in `layout.json`.
pub fn kept(prefs: &Prefs) -> [(&'static str, serde_json::Value); 3] {
    [
        ("theme_system_dark", prefs.theme_system_dark.into()),
        ("theme_light", prefs.theme_light.clone().into()),
        ("theme_dark", prefs.theme_dark.clone().into()),
    ]
}

/// The window came to the front: shows the other theme if Windows turned
/// since, softly.
pub fn follow(app: &mut App) -> Task<Message> {
    if app.layout.prefs.theme_system != Some(true) {
        return Task::none();
    }
    let Some(dark) = crate::desktop::desktop().dark_apps() else {
        return Task::none();
    };
    let was = app.layout.prefs.theme_system_dark;
    let next = turn(&mut app.layout.prefs, &app.themes, dark);
    if app.layout.prefs.theme_system_dark == was {
        return Task::none();
    }
    for (key, value) in kept(&app.layout.prefs) {
        crate::layout::store(app.client.root(), key, value);
    }
    match next {
        Some(id) => app.turn_theme_softly(&id),
        None => Task::none(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn themes(chosen: &str) -> Themes {
        Themes {
            custom: Vec::new(),
            chosen: Some(chosen.to_owned()),
            here: None,
        }
    }

    #[test]
    fn the_theme_turns_with_windows_and_back_to_the_one_left() {
        let mut prefs = Prefs::default();
        assert_eq!(turn(&mut prefs, &themes("backdoor"), false), None, "off");
        prefs.theme_system = Some(true);
        assert_eq!(
            turn(&mut prefs, &themes("backdoor"), false).as_deref(),
            Some(LIGHT)
        );
        // Still light: another theme chosen meanwhile stays.
        assert_eq!(turn(&mut prefs, &themes("frost-blue"), false), None);
        assert_eq!(
            turn(&mut prefs, &themes(LIGHT), true).as_deref(),
            Some("backdoor"),
            "the dark one left"
        );
        // Already the right kind: nothing to change.
        assert_eq!(turn(&mut prefs, &themes(LIGHT), false), None);
        // The one kept is gone.
        prefs.theme_dark = Some("custom:9".into());
        assert_eq!(
            turn(&mut prefs, &themes(LIGHT), true).as_deref(),
            Some(DARK)
        );
    }

    #[test]
    fn the_clocks_themes_go_before_windows() {
        let mut prefs = Prefs {
            theme_system: Some(true),
            auto_theme: Some(true),
            ..Prefs::default()
        };
        assert_eq!(turn(&mut prefs, &themes("backdoor"), false), None);
    }
}
