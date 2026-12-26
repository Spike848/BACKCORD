//! Small tools other clients have, in Plugins: Discord Status, World
//! Clock, Voice State Export, Copy Spotify Song and Image Colour Picker
//! (`small_tools.rs` does their work). Each is off unless turned on. Their
//! switches and settings are kept in `layout.json` as `mp6_on` and
//! `mp6_text`, by key; what's only for the moment (a key starting with
//! `~`) isn't kept.

use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, widget::text};

use super::batches::{
    Backed, BatchPlugin,
    Rule::{Ask, Safe},
};
use super::extras::PluginGroup;
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::{Page, Section};
use crate::{
    app::Message,
    ctx::Cx,
    form::{self, switch},
    layout::Prefs,
    small_tools::{self, Event},
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmallTools {
    DiscordStatus,
    WorldClock,
    VoiceExport,
    SpotifyCopy,
    ColourPicker,
}

impl SmallTools {
    pub const ALL: [SmallTools; 5] = [
        SmallTools::DiscordStatus,
        SmallTools::WorldClock,
        SmallTools::VoiceExport,
        SmallTools::SpotifyCopy,
        SmallTools::ColourPicker,
    ];

    /// Its key in `mp6_on`.
    pub fn key(self) -> &'static str {
        match self {
            SmallTools::DiscordStatus => "discord_status",
            SmallTools::WorldClock => "world_clock",
            SmallTools::VoiceExport => "voice_export",
            SmallTools::SpotifyCopy => "spotify_copy",
            SmallTools::ColourPicker => "colour_picker",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SmallTools::DiscordStatus => "Discord Status",
            SmallTools::WorldClock => "World Clock",
            SmallTools::VoiceExport => "Voice State Export",
            SmallTools::SpotifyCopy => "Copy Spotify Song",
            SmallTools::ColourPicker => "Image Colour Picker",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            SmallTools::DiscordStatus => {
                "Tells you when Discord itself has an outage, and when it's over: discordstatus.com is asked every 5 minutes, with nothing of your account."
            }
            SmallTools::WorldClock => {
                "A clock in the title bar with the time in the places you choose, each a name and its offset from UTC."
            }
            SmallTools::VoiceExport => {
                "Writes who's in your call and who's speaking to a JSON file on this PC as it changes, for overlays made by others, such as a browser source in OBS."
            }
            SmallTools::SpotifyCopy => {
                "On a Spotify song's card in a profile: Copy Song copies its artist and title, Copy Link its page, and Save Cover saves its cover at 640 px."
            }
            SmallTools::ColourPicker => {
                "An eyedropper in the image viewer, and Pick Colour in a picture's menu: click a point of the picture to copy its colour's code, as #RRGGBB."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            SmallTools::DiscordStatus | SmallTools::WorldClock => PluginGroup::Tools,
            SmallTools::VoiceExport => PluginGroup::Voice,
            SmallTools::SpotifyCopy => PluginGroup::Activity,
            SmallTools::ColourPicker => PluginGroup::Media,
        }
    }
}

impl BatchPlugin for SmallTools {
    const BACKUP: &'static [Backed] = &[
        ("discord_status", Safe, &[("status_over", Safe)]),
        ("world_clock", Safe, &[("clock_zones", Safe)]),
        ("voice_export", Ask, &[("voice_path", Ask)]),
        ("spotify_copy", Safe, &[]),
        ("colour_picker", Safe, &[]),
    ];

    fn has_settings(self) -> bool {
        !matches!(self, SmallTools::SpotifyCopy | SmallTools::ColourPicker)
    }

    fn home(self) -> Option<Section> {
        match self {
            SmallTools::DiscordStatus | SmallTools::WorldClock => Some(Section::Tools),
            SmallTools::VoiceExport => Some(Section::Voice),
            SmallTools::SpotifyCopy | SmallTools::ColourPicker => None,
        }
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: SmallTools) -> bool {
    // Discord Status is on until turned off.
    prefs
        .mp6_on
        .get(plugin.key())
        .copied()
        .unwrap_or(plugin == SmallTools::DiscordStatus)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mp6_text.get(key).map_or("", String::as_str)
}

/// World Clock's places, Voice State Export's file, and Discord Status's
/// "off" when the end of an outage isn't told.
pub const CLOCK_ZONES: &str = "clock_zones";
pub const VOICE_PATH: &str = "voice_path";
/// The file as it's typed, not written to until it's kept: each path on
/// the way would be made, or written over.
const VOICE_TYPED: &str = "~voice_path";
pub const STATUS_OVER: &str = "status_over";

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(SmallTools, bool),
    Text(&'static str, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mp6_on.insert(plugin.key().to_owned(), on);
            cx.keep("mp6_on", &cx.layout.prefs.mp6_on);
        }
        Setting::Text(key, written) => {
            prefs.mp6_text.insert(key.to_owned(), written);
            if !key.starts_with('~') {
                let kept: std::collections::BTreeMap<&String, &String> = cx
                    .layout
                    .prefs
                    .mp6_text
                    .iter()
                    .filter(|(key, _)| !key.starts_with('~'))
                    .collect();
                cx.keep("mp6_text", kept);
            }
        }
    }
}

/// A field of a dialog: its key in `mp6_text`, what it shows empty.
fn field<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    key: &'static str,
    example: &'a str,
) -> iced::widget::TextInput<'a, Message> {
    form::field(theme, key, example, text_of(prefs, key))
        .on_input(move |typed| pref(Pref::SmallTools(Setting::Text(key, typed))))
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn small_tools_extra(
        self,
        plugin: SmallTools,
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
            SmallTools::DiscordStatus => {
                options.push(form::heading(theme, tr("NOW")));
                let said = text_of(prefs, small_tools::STATUS_SAID);
                options.push(small(if said.is_empty() {
                    tr("Not asked yet.").to_owned()
                } else {
                    said.to_owned()
                }));
                options.push(form::buttons([
                    action(
                        theme,
                        tr("Ask Now"),
                        Kind::Primary,
                        on.then_some(Message::SmallTools(Event::StatusDue)),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Open discordstatus.com"),
                        Kind::Plain,
                        Some(Message::Link(
                            small_tools::STATUS_PAGE.to_owned(),
                            iced::Point::ORIGIN,
                        )),
                    )
                    .into(),
                ]));
                let over = text_of(prefs, STATUS_OVER) != "off";
                options.push(
                    switch(
                        tr("Also tell when it's over"),
                        over,
                        Some(pref(Pref::SmallTools(Setting::Text(
                            STATUS_OVER,
                            if over { "off".into() } else { String::new() },
                        )))),
                    )
                    .view(self.cx.look),
                );
            }
            SmallTools::WorldClock => {
                options.push(form::heading(theme, tr("PLACES")));
                options.push(
                    field(theme, prefs, CLOCK_ZONES, "Rome +1, Tokyo +9, New York -5").into(),
                );
                options.push(form::note(
                    theme,
                    tr("A name and its hours from UTC, such as +1, -5 or +5:30, apart by commas; the first four show. The hours don't follow daylight saving time: change them when the clocks do. The clock is in the title bar BACKCORD draws."),
                ));
                let now = small_tools::clock_line(
                    text_of(prefs, CLOCK_ZONES),
                    backcord_core::clock::now_ms(),
                    prefs.twelve_hour_clock,
                );
                if let Some(now) = now {
                    options.push(small(now));
                }
            }
            SmallTools::VoiceExport => {
                options.push(form::heading(theme, tr("FILE")));
                let kept = text_of(prefs, VOICE_PATH);
                let typed = prefs.mp6_text.get(VOICE_TYPED).map_or(kept, String::as_str);
                let keep = pref(Pref::SmallTools(Setting::Text(
                    VOICE_PATH,
                    typed.to_owned(),
                )));
                options.push(
                    form::field(
                        theme,
                        VOICE_TYPED,
                        tr("Where to write it (empty: BACKCORD's data folder)"),
                        typed,
                    )
                    .on_input(|typed| pref(Pref::SmallTools(Setting::Text(VOICE_TYPED, typed))))
                    .on_submit(keep.clone())
                    .into(),
                );
                options.push(
                    action(
                        theme,
                        tr("Save"),
                        Kind::Primary,
                        (typed != kept).then_some(keep),
                    )
                    .into(),
                );
                let written = text_of(prefs, small_tools::VOICE_WRITTEN);
                if !written.is_empty() {
                    options.push(small(t(format!("Written to {written}"))));
                    options.push(
                        action(
                            theme,
                            tr("Copy Path"),
                            Kind::Plain,
                            Some(Message::SmallTools(Event::Copy(written.to_owned()))),
                        )
                        .into(),
                    );
                }
                options.push(form::note(
                    theme,
                    tr("The file says whether you're in a call, its channel, your mute and deafen, and each person there: id, name, speaking, muted, deafened, streaming, camera and avatar. It's written again only when one of these changes."),
                ));
            }
            SmallTools::SpotifyCopy | SmallTools::ColourPicker => {}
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
        let mut keys: Vec<&str> = SmallTools::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), SmallTools::ALL.len());
        for plugin in SmallTools::ALL {
            assert_eq!(
                is_on(&prefs, plugin),
                plugin == SmallTools::DiscordStatus,
                "{plugin:?} starts off, but Discord Status"
            );
            prefs.mp6_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
