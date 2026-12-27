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
    /// The theme of the server open (`server_themes.rs`), over the one
    /// chosen and never kept as it.
    pub here: Option<String>,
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
            here: None,
        }
    }

    /// The theme to show.
    pub fn shown(&self) -> Theme {
        let shown = self.here().or(self.chosen.as_deref()).or(Some(DEFAULT));
        let (id, found) = palette::chosen(shown, &self.custom);
        crate::access::theme(theme(id, &found))
    }

    /// The chosen theme's id, as Appearance marks it.
    pub fn chosen_id(&self) -> &str {
        palette::chosen(self.chosen.as_deref().or(Some(DEFAULT)), &self.custom).0
    }

    /// The theme of the server open, by id, if it's still one there is.
    pub fn here(&self) -> Option<&str> {
        self.here.as_deref().filter(|id| self.has(id))
    }

    /// The id of the theme shown: the server's own, else the one chosen.
    pub fn shown_id(&self) -> &str {
        self.here().unwrap_or_else(|| self.chosen_id())
    }

    /// The theme what isn't colours or icons follows (the wallpaper, the
    /// face, the emoji, Terminal's layout) while `id` shows: the one
    /// chosen under a server's own, else itself.
    pub fn usual_of<'a>(&'a self, id: &'a str) -> &'a str {
        if self.here() == Some(id) {
            self.chosen_id()
        } else {
            id
        }
    }

    /// Whether `id` is a theme BACKCORD has or the person made.
    pub fn has(&self, id: &str) -> bool {
        palette::lookup(id, &self.custom).is_some()
    }

    /// The built-in theme whose look beyond its colours (face, icons, emoji,
    /// logo) `id` has: for one of the person's own the one it was copied
    /// from, else itself.
    pub fn look_id<'a>(&'a self, id: &'a str) -> &'a str {
        self.custom
            .iter()
            .find(|custom| custom.id == id)
            .map_or(id, |custom| custom.base)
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

    /// What's well never looks like what's wrong: in a theme whose rings
    /// are red, Discord's green stands for it, and orange in Backdoor.
    #[test]
    fn the_green_of_whats_well_is_no_red() {
        for built_in in &palette::BUILT_IN {
            let theme = theme(built_in.id, &built_in.theme);
            let good = crate::style::good(&theme);
            // Backdoor's owner wants its rings' own orange there.
            assert!(
                built_in.id == "backdoor" || good.r <= 0.6 || good.g >= 0.35,
                "{}: {good:?} reads as red",
                built_in.id
            );
        }
        let backdoor = theme("backdoor", &palette::BACKDOOR);
        assert_eq!(
            crate::style::good(&backdoor),
            backdoor.live,
            "the connection matches the rings"
        );
        let inferno = theme("inferno-red", &palette::INFERNO_RED);
        assert_eq!(crate::style::good(&inferno), crate::style::hex(0x23a55a));
        let discord = theme("discord", &palette::DISCORD);
        assert_eq!(crate::style::good(&discord), discord.live);
    }

    /// Words on the accent and on the danger colour read in every built-in
    /// theme, at rest and under the pointer; the grounds stay the theme's,
    /// and so does the ink but in these places: white on red stays white.
    #[test]
    fn words_on_the_accent_and_on_danger_read_in_every_theme() {
        use crate::theme::{READS_BOLD, contrast, ink_on};
        let mut changed = Vec::new();
        for built_in in &palette::BUILT_IN {
            let theme = theme(built_in.id, &built_in.theme);
            let (rest, lit, ink) = theme.accent_face();
            assert_eq!(rest, theme.accent, "{}: its own accent", built_in.id);
            assert_eq!(lit, theme.accent_hover, "{}: and lit", built_in.id);
            // A refused drop and LarpCord's Imported pill draw the accent's
            // ink on the danger colour and on the green.
            let good = crate::style::good(&theme);
            for (place, ground, ink, own) in [
                ("accent", rest, ink, theme.on_accent),
                ("lit", lit, ink, ink),
                ("danger", theme.danger, theme.danger_ink(), theme.on_danger),
                (
                    "refused drop",
                    theme.danger,
                    ink_on(theme.danger, theme.on_accent),
                    theme.on_accent,
                ),
                ("good", good, ink_on(good, theme.on_accent), theme.on_accent),
            ] {
                let found = contrast(ground, ink);
                assert!(found >= READS_BOLD, "{} {place}: {found:.2}:1", built_in.id);
                if ink != own {
                    changed.push((built_in.id, place));
                }
            }
        }
        assert_eq!(
            changed,
            [
                ("discord-ash", "good"),
                ("windows-xp", "accent"),
                ("windows-xp", "good"),
                ("black-glass", "accent"),
                ("black-glass", "good"),
            ]
        );
    }

    /// Accessibility's saturation leaves Backdoor its orange: its softened
    /// rings are still its own.
    #[test]
    fn a_less_saturated_backdoor_turns_no_green() {
        use backcord_iced_kit::access::{set_saturation, soften};
        for percent in [90, 50, 10] {
            set_saturation(percent);
            let mut backdoor = theme("backdoor", &palette::BACKDOOR);
            backdoor.live = soften(backdoor.live);
            let good = crate::style::good(&backdoor);
            set_saturation(100);
            assert!(good.r > good.g && good.g > good.b, "{percent}: {good:?}");
        }
        let backdoor = theme("backdoor", &palette::BACKDOOR);
        assert_eq!(crate::style::green(&backdoor, 0x5eb479), backdoor.live);
        let discord = theme("discord", &palette::DISCORD);
        assert_eq!(
            crate::style::green(&discord, 0x5eb479),
            crate::style::hex(0x5eb479)
        );
    }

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
        let mut light = palette::BACKDOOR;
        palette::set_dark(&mut light, false);
        let light = theme("light", &light);
        assert_eq!(light.menu, light.raised);
        assert_eq!(light.danger_text, light.danger);
    }
}
