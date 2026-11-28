//! The themes the window shows: one of the core's (`backcord_core::theme`)
//! made the kit's [`Theme`]. See docs/themes.md.
//!
//! The theme is the one `layout.json` names: a built-in id or one of the
//! person's own (`custom_themes`), BACKDOOR when it names none or one
//! BACKCORD doesn't know, and in place of the retired Vencord and Testcord.
//! The window-control command `theme ID` chooses another and saves it, as
//! Appearance does; Appearance itself is Settings' (`settings/appearance.rs`).

use std::path::Path;

use backcord_core::theme::{self as palette, Colour, Custom};
use iced::Color;

use crate::{
    layout::{self, Layout},
    theme::Theme,
};

/// The theme shown when `layout.json` names none.
const DEFAULT: &str = "backdoor";

/// The themes this data folder offers and the one it chose.
pub struct Themes {
    pub custom: Vec<Custom>,
    pub chosen: Option<String>,
}

impl Themes {
    /// The themes `layout` keeps.
    pub fn read(layout: &Layout) -> Self {
        let mut custom = layout.custom_themes.clone();
        palette::tidy(&mut custom);
        Self {
            custom,
            chosen: layout
                .theme
                .as_deref()
                .map(|id| palette::current_id(id).to_owned()),
        }
    }

    /// The theme to show.
    pub fn shown(&self) -> Theme {
        let (id, found) = palette::chosen(self.chosen.as_deref().or(Some(DEFAULT)), &self.custom);
        theme(id, &found)
    }

    /// The chosen theme's id, as Appearance marks it.
    pub fn chosen_id(&self) -> &str {
        palette::chosen(self.chosen.as_deref().or(Some(DEFAULT)), &self.custom).0
    }

    /// `id`'s theme, if it's one BACKCORD has or the person made.
    pub fn find(&self, id: &str) -> Option<Theme> {
        palette::lookup(id, &self.custom).map(|(id, found)| theme(id, &found))
    }

    /// Keeps `id` as the chosen theme in `layout.json`, leaving the rest of
    /// what's kept there as it is.
    pub fn choose(&mut self, root: &Path, id: &str) {
        self.chosen = Some(id.to_owned());
        layout::store(root, "theme", id);
    }
}

/// Fills the kit's theme from the core's.
macro_rules! from_palette {
    ($($name:ident,)*) => {
        /// The core's `theme`, named `id`, as the window paints with it.
        pub fn theme(id: &str, theme: &palette::Theme) -> Theme {
            let mut shown = Theme::new(id, theme.dark);
            $(shown.$name = color(theme.$name);)*
            shown.mention = color(theme.link);
            shown.worked_out()
        }
    };
}

backcord_iced_kit::for_theme_colours!(from_palette);

/// A core colour as iced's.
pub fn color(colour: Colour) -> Color {
    Color::from_rgba8(
        colour.red(),
        colour.green(),
        colour.blue(),
        f32::from(colour.alpha()) / 255.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::LAYOUT;

    #[test]
    fn a_layout_without_a_theme_or_with_an_unknown_one_shows_backdoor() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(
            Themes::read(&Layout::read(folder.path())).shown().id,
            "backdoor"
        );
        std::fs::write(
            folder.path().join(LAYOUT),
            r#"{"theme": "gone", "zoom": 1.2}"#,
        )
        .unwrap();
        assert_eq!(
            Themes::read(&Layout::read(folder.path())).shown().id,
            "backdoor"
        );
    }

    /// A layout that chose Vencord or Testcord, no longer built in, shows
    /// BACKDOOR and marks its card; a custom theme copied from one keeps
    /// the colours it had.
    #[test]
    fn a_retired_theme_chosen_becomes_backdoor() {
        for retired in ["vencord", "testcord"] {
            let folder = tempfile::tempdir().unwrap();
            std::fs::write(
                folder.path().join(LAYOUT),
                format!(
                    r##"{{"theme": "{retired}", "custom_themes": [{{"id": "custom:1",
                    "name": "Mine", "base": "{retired}", "colours": {{"chat": "#2a1a3a"}}}}]}}"##
                ),
            )
            .unwrap();
            let themes = Themes::read(&Layout::read(folder.path()));
            assert_eq!(themes.chosen.as_deref(), Some("backdoor"));
            assert_eq!(themes.chosen_id(), "backdoor");
            assert_eq!(themes.shown().id, "backdoor");
            let mine = themes.find("custom:1").unwrap();
            assert_eq!(mine.chat, crate::style::hex(0x2a1a3a));
            assert_ne!(
                mine.accent,
                color(palette::BACKDOOR.accent),
                "its own accent"
            );
        }
    }

    #[test]
    fn choosing_a_theme_keeps_the_rest_of_the_layout() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(
            folder.path().join(LAYOUT),
            r##"{"zoom": 1.2, "custom_themes": [{"id": "custom:1", "name": "Plum",
                "base": "backdoor", "dark": false, "colours": {"chat": "#2a1a3a"}}]}"##,
        )
        .unwrap();
        let mut themes = Themes::read(&Layout::read(folder.path()));
        let plum = themes.find("custom:1").unwrap();
        assert!(!plum.dark);
        assert_eq!(plum.chat, crate::style::hex(0x2a1a3a));
        themes.choose(folder.path(), "custom:1");
        crate::layout::flush(folder.path());
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(folder.path().join(LAYOUT)).unwrap()).unwrap();
        assert_eq!(written["theme"], "custom:1");
        assert_eq!(written["zoom"], 1.2);
        assert_eq!(Themes::read(&Layout::read(folder.path())).shown(), plum);
    }

    #[test]
    fn the_worked_out_colours_follow_the_theme() {
        let dark = theme("backdoor", &palette::BACKDOOR);
        // A menu is a step over the raised ground on a dark theme.
        let [r, g, b, _] = dark.menu.into_rgba8();
        assert!(r > 0x08 && g > 0x08 && b > 0x08);
        assert_eq!(dark.danger_text, crate::style::hex(0xfa777c));
        let light = theme(
            "light",
            &palette::Theme {
                dark: false,
                ..palette::BACKDOOR
            },
        );
        assert_eq!(light.menu, light.raised);
        assert_eq!(light.danger_text, light.danger);
    }
}
