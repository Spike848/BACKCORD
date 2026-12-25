//! Look and access plug-ins from other clients, in Plugins: High Contrast
//! Focus, Settings Theme, Nitro Client Themes, Wallpaper Colours, Window
//! Material and Controller Navigation (`mq10.rs` does their work). Each
//! is off unless turned on. Their switches and settings are kept in
//! `layout.json` as `mq10_on` and `mq10_text`, by key.

use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, widget::text};

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::ctx::{Cx, Pref as Shown, Request};
use crate::settings::Page;
use crate::{
    app::Message,
    form::{self, Choice},
    layout::Prefs,
    mq10,
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mq10 {
    FocusRing,
    SettingsTheme,
    NitroThemes,
    WallpaperColours,
    WindowMaterial,
    Controller,
}

impl Mq10 {
    pub const ALL: [Mq10; 6] = [
        Mq10::FocusRing,
        Mq10::SettingsTheme,
        Mq10::NitroThemes,
        Mq10::WallpaperColours,
        Mq10::WindowMaterial,
        Mq10::Controller,
    ];

    /// Its key in `mq10_on`.
    pub fn key(self) -> &'static str {
        match self {
            Mq10::FocusRing => "focus_ring",
            Mq10::SettingsTheme => "settings_theme",
            Mq10::NitroThemes => "nitro_themes",
            Mq10::WallpaperColours => "wallpaper_colours",
            Mq10::WindowMaterial => "window_material",
            Mq10::Controller => "controller",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mq10::FocusRing => "High Contrast Focus",
            Mq10::SettingsTheme => "Settings Theme",
            Mq10::NitroThemes => "Nitro Client Themes",
            Mq10::WallpaperColours => "Wallpaper Colours",
            Mq10::WindowMaterial => "Window Material",
            Mq10::Controller => "Controller Navigation",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            Mq10::FocusRing => {
                "Rings whatever has the keys, a field or a button picked with Tab or the arrows, in a thick line of a strong colour, for finding your place by keyboard."
            }
            Mq10::SettingsTheme => {
                "Shows your Nitro client theme's gradient, or your profile's theme colours, behind Settings and every page in it."
            }
            Mq10::NitroThemes => {
                "Discord's Nitro client themes on the whole window: Chroma Glow, Neon Nights, Sunset and the other gradients, or the one your account has chosen."
            }
            Mq10::WallpaperColours => {
                "Takes the window's accent and a tint of its grounds from your wallpaper, as Material You does: your desktop's, BACKCORD's own background picture, or a Matugen colours file."
            }
            Mq10::WindowMaterial => {
                "Lets Windows 11's Mica, Acrylic or Tabbed material show through the window's grounds, blurred from what's behind it."
            }
            Mq10::Controller => {
                "Moves through channels, servers and unread channels with a game controller's D-pad and bumpers, and mutes, deafens and leaves a call with its buttons."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            Mq10::Controller => PluginGroup::Voice,
            _ => PluginGroup::Tools,
        }
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: Mq10) -> bool {
    prefs.mq10_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mq10_text.get(key).map_or("", String::as_str)
}

/// High Contrast Focus's colour (`#rrggbb`) and width in pixels; Settings
/// Theme's dimming in percent; Nitro Client Themes' preset, by Discord's
/// id or `account`; Wallpaper Colours' source; Window Material's material
/// and how solid its grounds are, in percent.
pub const FOCUS_COLOUR: &str = "focus_colour";
pub const FOCUS_WIDTH: &str = "focus_width";
pub const SETTINGS_DIM: &str = "settings_dim";
pub const NITRO_PRESET: &str = "nitro_preset";
pub const WALL_SOURCE: &str = "wall_source";
pub const MATERIAL: &str = "material";
pub const MATERIAL_SOLID: &str = "material_solid";

/// Their choices, as kept.
const WIDTHS: [&str; 3] = ["2", "3", "4"];
const DIMS: [&str; 4] = ["0", "25", "50", "75"];
const MATERIALS: [&str; 3] = ["mica", "acrylic", "tabbed"];
const SOLIDS: [&str; 4] = ["30", "50", "70", "85"];

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(Mq10, bool),
    Text(&'static str, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    let plugin = match &setting {
        Setting::On(plugin, _) => Some(*plugin),
        Setting::Text(..) => None,
    };
    match setting {
        Setting::On(plugin, on) => {
            prefs.mq10_on.insert(plugin.key().to_owned(), on);
            cx.keep("mq10_on", &cx.layout.prefs.mq10_on);
        }
        Setting::Text(key, written) => {
            prefs.mq10_text.insert(key.to_owned(), written);
            cx.keep("mq10_text", &cx.layout.prefs.mq10_text);
        }
    }
    backcord_iced_kit::mq10_focus::set(mq10::wanted_ring(&cx.layout.prefs));
    // The window's colours follow at once; Window Material at the next
    // start, as the window is made.
    if plugin != Some(Mq10::Controller) {
        cx.request(Request::Changed(Shown::Theme));
    }
}

fn plain<'a>(titles: &[&'static str]) -> Vec<Choice<'a>> {
    titles
        .iter()
        .map(|title| Choice {
            title: tr(title).into(),
            description: "".into(),
            colour: None,
            offered: true,
        })
        .collect()
}

/// Radio choices kept as `values` under `key`, `fallback` while unset.
fn choices<'a>(
    theme: &crate::theme::Theme,
    prefs: &Prefs,
    key: &'static str,
    titles: &[&'static str],
    values: &'static [&'static str],
    fallback: usize,
) -> Element<'a, Message> {
    let written = text_of(prefs, key);
    let chosen = values
        .iter()
        .position(|value| *value == written)
        .unwrap_or(fallback);
    form::options(theme, plain(titles), Some(chosen), true, move |index| {
        pref(Pref::Mq10(Setting::Text(key, values[index].to_owned())))
    })
}

impl<'a> Page<'a> {
    /// Their cards.
    pub(super) fn mq10_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Mq10::ALL
            .iter()
            .map(|plugin| {
                let on = is_on(prefs, *plugin);
                self.plugin(
                    tr(plugin.name()),
                    tr(plugin.about()),
                    on,
                    Pref::Mq10(Setting::On(*plugin, !on)),
                    Some(Extra::Mq10(*plugin)),
                )
            })
            .collect()
    }

    /// One's settings, as its dialog shows them.
    pub(super) fn mq10_extra(
        self,
        plugin: Mq10,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = is_on(prefs, plugin);
        let small = |words: String| -> Element<'a, Message> {
            text(words).size(13).color(theme.secondary).into()
        };
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !on {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            Mq10::FocusRing => {
                options.push(form::heading(theme, tr("COLOUR")));
                options.push(
                    form::field(
                        theme,
                        FOCUS_COLOUR,
                        mq10::FOCUS_DEFAULT,
                        text_of(prefs, FOCUS_COLOUR),
                    )
                    .on_input(|typed| pref(Pref::Mq10(Setting::Text(FOCUS_COLOUR, typed))))
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("A colour as #RRGGBB; empty is a bright yellow, which reads on dark and light themes alike."),
                ));
                options.push(form::heading(theme, tr("THICKNESS")));
                options.push(choices(
                    theme,
                    prefs,
                    FOCUS_WIDTH,
                    &["2 px", "3 px", "4 px"],
                    &WIDTHS,
                    1,
                ));
            }
            Mq10::SettingsTheme => {
                options.push(form::heading(theme, tr("DIM")));
                options.push(choices(
                    theme,
                    prefs,
                    SETTINGS_DIM,
                    &["None", "A quarter", "Half", "Three quarters"],
                    &DIMS,
                    0,
                ));
                options.push(form::note(
                    theme,
                    tr("With Nitro Client Themes on, its gradient; else your profile's theme colours, once your profile has been opened; else the accent."),
                ));
            }
            Mq10::NitroThemes => {
                let chosen = text_of(prefs, NITRO_PRESET);
                options.push(form::heading(theme, tr("THEME")));
                let mut names: Vec<(String, &'static str)> =
                    vec![("account".to_owned(), "Your Account's")];
                names.extend(
                    mq10::PRESETS
                        .iter()
                        .map(|preset| (preset.id.to_string(), preset.name)),
                );
                for row in names.chunks(3) {
                    options.push(form::buttons(row.iter().map(|(value, name)| {
                        let picked =
                            chosen == value || (chosen.is_empty() && value == mq10::NITRO_DEFAULT);
                        action(
                            theme,
                            tr(name),
                            if picked { Kind::Primary } else { Kind::Plain },
                            Some(pref(Pref::Mq10(Setting::Text(NITRO_PRESET, value.clone())))),
                        )
                        .small()
                        .into()
                    })));
                }
                let account = backcord_core::backcord_discord::mq10_client_theme::preset()
                    .and_then(mq10::preset)
                    .map_or_else(
                        || tr("none").to_owned(),
                        |preset| tr(preset.name).to_owned(),
                    );
                options.push(small(t(format!("Your account's theme: {account}"))));
            }
            Mq10::WallpaperColours => {
                options.push(form::heading(theme, tr("SOURCE")));
                options.push(
                    form::field(
                        theme,
                        WALL_SOURCE,
                        tr("A picture, or Matugen's colors.json (empty: automatic)"),
                        text_of(prefs, WALL_SOURCE),
                    )
                    .on_input(|typed| pref(Pref::Mq10(Setting::Text(WALL_SOURCE, typed))))
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("Left empty, BACKCORD's own background picture if Themes has one, else your desktop's wallpaper. The colours are read again every few minutes, so a new wallpaper is followed."),
                ));
                if let Some(colour) = mq10::wall_colour() {
                    options.push(small(t(format!("Found: #{colour:06X}"))));
                }
            }
            Mq10::WindowMaterial => {
                options.push(form::heading(theme, tr("MATERIAL")));
                options.push(choices(
                    theme,
                    prefs,
                    MATERIAL,
                    &["Mica", "Acrylic", "Tabbed"],
                    &MATERIALS,
                    0,
                ));
                options.push(form::heading(theme, tr("GROUNDS")));
                options.push(choices(
                    theme,
                    prefs,
                    MATERIAL_SOLID,
                    &["Clearest", "Clear", "Balanced", "Nearly solid"],
                    &SOLIDS,
                    2,
                ));
                options.push(form::note(
                    theme,
                    tr("Windows 11 only. The window is made see-through as BACKCORD starts, so turning it on or off or changing the material takes a restart; how solid the grounds are follows at once."),
                ));
                options.push(form::buttons([action(
                    theme,
                    tr(crate::updates::restart_backcord(self.cx.state)),
                    Kind::Plain,
                    Some(Message::Settings(crate::settings::Event::Restart)),
                )
                .into()]));
            }
            Mq10::Controller => {
                options.push(form::heading(theme, tr("BUTTONS")));
                for line in [
                    "D-pad up and down: the channel above or below",
                    "D-pad left and right: the last or next unread channel",
                    "LB and RB: the server above or below",
                    "A: the oldest unread message",
                    "B: close what's open, else mark the channel read",
                    "X: mute; Y: deafen",
                    "View (Back): leave the call",
                    "Menu (Start): the inbox",
                ] {
                    options.push(small(tr(line).to_owned()));
                }
                options.push(form::note(
                    theme,
                    tr("Any XInput controller on Windows (Xbox and most others, Steam Input too); on Linux the first joystick device. Only while BACKCORD's window is in front."),
                ));
            }
        }
        (tr(plugin.name()), tr(plugin.about()), options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_one_starts_off_with_a_key_of_its_own() {
        let mut prefs = Prefs::default();
        let mut keys: Vec<&str> = Mq10::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Mq10::ALL.len());
        for plugin in Mq10::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mq10_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
