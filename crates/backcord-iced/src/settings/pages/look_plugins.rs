//! The look plug-ins of the Testcord list: Custom Folder Icons, Font
//! Loader, Freeze Presence, Living Accent, Metadata Scanner and Panel
//! Layout. Each is off
//! unless turned on. Kept in `layout.json` as `look_on` and
//! `look_text`, by key; what they do is the window's (`crate::look_plugins`).

use backcord_iced_kit::i18n::{t, tr};
use iced::Element;

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::Page;
use crate::{app::Message, ctx::Cx, form, layout::Prefs};

/// A look plug-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    CustomFolderIcons,
    FontLoader,
    FreezePresence,
    LivingAccent,
    MetadataScanner,
    PanelLayout,
}

/// Font Loader's family as typed, and the one loaded with its button.
pub const FONT_TYPED: &str = "font_family";
pub const FONT_CHOSEN: &str = "font_applied";
/// What a folder's picture is kept under, before the folder's id.
pub const FOLDER_ICON: &str = "folder_icon:";

impl Look {
    pub const ALL: [Look; 6] = [
        Look::CustomFolderIcons,
        Look::FontLoader,
        Look::FreezePresence,
        Look::LivingAccent,
        Look::MetadataScanner,
        Look::PanelLayout,
    ];

    /// Its key in `look_on`.
    pub fn key(self) -> &'static str {
        match self {
            Look::CustomFolderIcons => "custom_folder_icons",
            Look::FontLoader => "font_loader",
            Look::FreezePresence => "freeze_presence",
            Look::LivingAccent => "living_accent",
            Look::MetadataScanner => "metadata_scanner",
            Look::PanelLayout => "panel_layout",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Look::CustomFolderIcons => "Custom Folder Icons",
            Look::FontLoader => "Font Loader",
            Look::FreezePresence => "Freeze Presence",
            Look::LivingAccent => "Living Accent",
            Look::MetadataScanner => "Metadata Scanner",
            Look::PanelLayout => "Panel Layout",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Look::CustomFolderIcons => {
                "A picture of your own for a closed server folder, in place of its servers' icons: choose it in the folder's menu, Folder colour. Kept only on this PC."
            }
            Look::FontLoader => {
                "Draws the whole window in a font of Google Fonts you name, downloaded once and kept in BACKCORD's folder."
            }
            Look::FreezePresence => {
                "The member list stops jumping as people come online or go offline: each stays where they were, their status dot changing, until you open the channel again."
            }
            Look::LivingAccent => {
                "While Spotify plays on your account, the window's accent takes the colour of the song's cover; the theme's comes back when it stops."
            }
            Look::PanelLayout => {
                "Chooses the buttons of your account panel, at the foot of the lists: Mute and Deafen shown or hidden, and Settings last or first."
            }
            Look::MetadataScanner => {
                "Adds Scan Metadata to the menu of messages with pictures: what each file says of itself, such as the camera, the program, the dates and where it was taken (GPS)."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            Look::CustomFolderIcons => PluginGroup::Servers,
            Look::FreezePresence => PluginGroup::People,
            Look::LivingAccent => PluginGroup::Activity,
            Look::MetadataScanner => PluginGroup::Media,
            Look::FontLoader | Look::PanelLayout => PluginGroup::Tools,
        }
    }
}

/// Whether `look` is on.
pub fn is_on(prefs: &Prefs, look: Look) -> bool {
    prefs.look_on.get(look.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.look_text.get(key).map_or("", String::as_str)
}

/// The picture chosen for the server folder `folder`, while Custom Folder
/// Icons is on.
pub fn folder_icon<'p>(prefs: &'p Prefs, folder: &str) -> Option<&'p str> {
    if !is_on(prefs, Look::CustomFolderIcons) {
        return None;
    }
    prefs
        .look_text
        .get(&format!("{FOLDER_ICON}{folder}"))
        .map(String::as_str)
        .filter(|path| !path.is_empty())
}

/// The font family Font Loader shows, while it's on and one was loaded.
pub fn font(prefs: &Prefs) -> Option<&str> {
    let family = text(prefs, FONT_CHOSEN).trim();
    (is_on(prefs, Look::FontLoader) && !family.is_empty()).then_some(family)
}

/// Panel Layout's choices: each key in `look_text` (set while chosen)
/// and its switch's label.
pub const PANEL_CHOICES: [(&str, &str); 3] = [
    ("panel_hide_mic", "Hide Mute"),
    ("panel_hide_ear", "Hide Deafen"),
    ("panel_settings_first", "Settings first"),
];

/// The account panel's buttons as Panel Layout lays them out: Mute's
/// shown, Deafen's shown, Settings first. As BACKCORD has them while
/// it's off.
pub fn panel(prefs: &Prefs) -> (bool, bool, bool) {
    if !is_on(prefs, Look::PanelLayout) {
        return (true, true, false);
    }
    let [mic, ear, first] = PANEL_CHOICES.map(|(key, _)| !text(prefs, key).is_empty());
    (!mic, !ear, first)
}

/// A look plug-in's setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(Look, bool),
    Text(String, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(look, on) => {
            prefs.look_on.insert(look.key().to_owned(), on);
            cx.keep("look_on", &cx.layout.prefs.look_on);
        }
        Setting::Text(key, text) => {
            if text.is_empty() && key != FONT_TYPED {
                prefs.look_text.remove(&key);
            } else {
                prefs.look_text.insert(key, text);
            }
            cx.keep("look_text", &cx.layout.prefs.look_text);
        }
    }
    // The window follows on its next sync: the accent, the font, the
    // member list's order.
    *cx.dirty = true;
}

impl<'a> Page<'a> {
    /// The look plug-ins' cards.
    pub(super) fn look_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Look::ALL
            .iter()
            .map(|look| {
                let on = is_on(prefs, *look);
                let settings = matches!(
                    look,
                    Look::FontLoader | Look::CustomFolderIcons | Look::PanelLayout
                )
                .then_some(Extra::Look(*look));
                self.plugin(
                    tr(look.name()),
                    tr(look.about()),
                    on,
                    Pref::Look(Setting::On(*look, !on)),
                    settings,
                )
            })
            .collect()
    }

    /// A look plug-in's settings, as its dialog shows them.
    pub(super) fn look_extra(
        self,
        look: Look,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let set_text =
            |key: &str, text: String| pref(Pref::Look(Setting::Text(key.to_owned(), text)));
        let mut options = Vec::new();
        match look {
            Look::FontLoader => {
                let typed = text(prefs, FONT_TYPED);
                let chosen = text(prefs, FONT_CHOSEN);
                options.push(form::heading(theme, tr("FONT")));
                options.push(
                    form::field(theme, FONT_TYPED, "Inter", typed)
                        .on_input(move |typed| set_text(FONT_TYPED, typed))
                        .on_submit(set_text(FONT_CHOSEN, typed.trim().to_owned()))
                        .into(),
                );
                options.push(form::note(
                    theme,
                    tr("A family's name as fonts.google.com writes it, such as Inter, Roboto, Nunito or Comic Neue."),
                ));
                options.push(
                    iced::widget::row![
                        action(
                            theme,
                            tr("Load Font"),
                            Kind::Primary,
                            (!typed.trim().is_empty() && typed.trim() != chosen)
                                .then(|| set_text(FONT_CHOSEN, typed.trim().to_owned())),
                        ),
                        action(
                            theme,
                            tr("Theme's Font"),
                            Kind::Plain,
                            (!chosen.is_empty()).then(|| set_text(FONT_CHOSEN, String::new())),
                        ),
                    ]
                    .spacing(8)
                    .into(),
                );
                if !chosen.is_empty() {
                    options.push(form::note(theme, t(format!("Chosen: {chosen}"))));
                }
                options.push(form::note(
                    theme,
                    tr("Only the font's name goes to Google, to download it the first time. The plug-in must be on."),
                ));
            }
            Look::CustomFolderIcons => {
                options.push(form::heading(theme, tr("FOLDERS WITH A PICTURE")));
                let mut any = false;
                for (key, path) in &prefs.look_text {
                    let Some(folder) = key.strip_prefix(FOLDER_ICON) else {
                        continue;
                    };
                    any = true;
                    let name = self
                        .cx
                        .state
                        .servers
                        .iter()
                        .filter_map(|server| server.folder.as_ref())
                        .find(|each| each.id == folder)
                        .and_then(|each| each.name.clone())
                        .unwrap_or_else(|| folder.to_owned());
                    let file = std::path::Path::new(path)
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    options.push(
                        iced::widget::row![
                            iced::widget::text(format!("{name} · {file}"))
                                .size(14)
                                .color(theme.text)
                                .width(iced::Length::Fill),
                            action(
                                theme,
                                tr("Remove"),
                                Kind::Plain,
                                Some(set_text(key, String::new())),
                            ),
                        ]
                        .spacing(8)
                        .align_y(iced::Alignment::Center)
                        .into(),
                    );
                }
                if !any {
                    options.push(form::note(
                        theme,
                        tr("None yet: right-click a folder on the server list, choose Folder colour, then Choose Picture."),
                    ));
                }
            }
            Look::PanelLayout => {
                options.push(form::heading(theme, tr("BUTTONS")));
                for (key, label) in PANEL_CHOICES {
                    let chosen = !text(prefs, key).is_empty();
                    let next = if chosen {
                        String::new()
                    } else {
                        "1".to_owned()
                    };
                    options.push(
                        crate::form::switch(tr(label), chosen, Some(set_text(key, next)))
                            .view(self.cx.look),
                    );
                }
            }
            Look::FreezePresence | Look::LivingAccent | Look::MetadataScanner => {}
        }
        (tr(look.name()), tr(look.about()), options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_plugin_starts_off_with_its_own_key() {
        let mut prefs = Prefs::default();
        for look in Look::ALL {
            assert!(!is_on(&prefs, look), "{look:?}");
        }
        let mut keys: Vec<&str> = Look::ALL.iter().map(|look| look.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Look::ALL.len());
        // A folder's picture and a font count only while their plug-in is on.
        prefs
            .look_text
            .insert(format!("{FOLDER_ICON}f1"), "/tmp/a.png".into());
        prefs.look_text.insert(FONT_CHOSEN.into(), " Inter ".into());
        assert_eq!(folder_icon(&prefs, "f1"), None);
        assert_eq!(font(&prefs), None);
        prefs
            .look_on
            .insert(Look::CustomFolderIcons.key().into(), true);
        prefs.look_on.insert(Look::FontLoader.key().into(), true);
        assert_eq!(folder_icon(&prefs, "f1"), Some("/tmp/a.png"));
        assert_eq!(folder_icon(&prefs, "f2"), None);
        assert_eq!(font(&prefs), Some("Inter"));
    }

    #[test]
    fn the_panel_is_as_usual_until_panel_layout_is_on() {
        let mut prefs = Prefs::default();
        prefs.look_text.insert("panel_hide_mic".into(), "1".into());
        prefs
            .look_text
            .insert("panel_settings_first".into(), "1".into());
        assert_eq!(panel(&prefs), (true, true, false));
        prefs.look_on.insert(Look::PanelLayout.key().into(), true);
        assert_eq!(panel(&prefs), (false, true, true));
    }
}
