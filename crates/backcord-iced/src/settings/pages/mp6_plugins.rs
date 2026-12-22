//! Small tools other clients have, in Plugins: Discord Status, World
//! Clock, Voice State Export, Copy Spotify Song and Image Colour Picker
//! (`mp6.rs` does their work). Each is off unless turned on. Their
//! switches and settings are kept in `layout.json` as `mp6_on` and
//! `mp6_text`, by key; what's only for the moment (a key starting with
//! `~`) isn't kept.

use backcord_iced_kit::i18n::{t, tr};
use iced::{Element, widget::text};

use super::extras::{Card, Extra, PluginGroup};
use super::{Pref, pref};
use crate::controls::{Kind, action};
use crate::settings::Page;
use crate::{
    app::Message,
    ctx::Cx,
    form::{self, switch},
    layout::Prefs,
    mp6::{self, Event},
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mp6 {
    DiscordStatus,
    WorldClock,
    VoiceExport,
    SpotifyCopy,
    ColourPicker,
}

impl Mp6 {
    pub const ALL: [Mp6; 5] = [
        Mp6::DiscordStatus,
        Mp6::WorldClock,
        Mp6::VoiceExport,
        Mp6::SpotifyCopy,
        Mp6::ColourPicker,
    ];

    /// Its key in `mp6_on`.
    pub fn key(self) -> &'static str {
        match self {
            Mp6::DiscordStatus => "discord_status",
            Mp6::WorldClock => "world_clock",
            Mp6::VoiceExport => "voice_export",
            Mp6::SpotifyCopy => "spotify_copy",
            Mp6::ColourPicker => "colour_picker",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mp6::DiscordStatus => "Discord Status",
            Mp6::WorldClock => "World Clock",
            Mp6::VoiceExport => "Voice State Export",
            Mp6::SpotifyCopy => "Copy Spotify Song",
            Mp6::ColourPicker => "Image Colour Picker",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            Mp6::DiscordStatus => {
                "Tells you when Discord itself has an outage, and when it's over: discordstatus.com is asked every 5 minutes, with nothing of your account."
            }
            Mp6::WorldClock => {
                "A clock in the title bar with the time in the places you choose, each a name and its offset from UTC."
            }
            Mp6::VoiceExport => {
                "Writes who's in your call and who's speaking to a JSON file on this PC as it changes, for overlays made by others, such as a browser source in OBS."
            }
            Mp6::SpotifyCopy => {
                "On a Spotify song's card in a profile: Copy Song copies its artist and title, Copy Link its page, and Save Cover saves its cover at 640 px."
            }
            Mp6::ColourPicker => {
                "An eyedropper in the image viewer, and Pick Colour in a picture's menu: click a point of the picture to copy its colour's code, as #RRGGBB."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            Mp6::DiscordStatus | Mp6::WorldClock => PluginGroup::Tools,
            Mp6::VoiceExport => PluginGroup::Voice,
            Mp6::SpotifyCopy => PluginGroup::Activity,
            Mp6::ColourPicker => PluginGroup::Media,
        }
    }

    /// Whether its gear opens settings.
    fn has_settings(self) -> bool {
        !matches!(self, Mp6::SpotifyCopy | Mp6::ColourPicker)
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: Mp6) -> bool {
    // Discord Status is on until turned off.
    prefs
        .mp6_on
        .get(plugin.key())
        .copied()
        .unwrap_or(plugin == Mp6::DiscordStatus)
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
    On(Mp6, bool),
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
        .on_input(move |typed| pref(Pref::Mp6(Setting::Text(key, typed))))
}

impl<'a> Page<'a> {
    /// Their cards.
    pub(super) fn mp6_cards(self) -> Vec<Option<Card<'a>>> {
        let prefs = &self.cx.layout.prefs;
        Mp6::ALL
            .iter()
            .map(|plugin| {
                let on = is_on(prefs, *plugin);
                self.plugin(
                    tr(plugin.name()),
                    tr(plugin.about()),
                    on,
                    Pref::Mp6(Setting::On(*plugin, !on)),
                    plugin.has_settings().then_some(Extra::Mp6(*plugin)),
                )
            })
            .collect()
    }

    /// One's settings, as its dialog shows them.
    pub(super) fn mp6_extra(
        self,
        plugin: Mp6,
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
            Mp6::DiscordStatus => {
                options.push(form::heading(theme, tr("NOW")));
                let said = text_of(prefs, mp6::STATUS_SAID);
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
                        on.then_some(Message::Mp6(Event::StatusDue)),
                    )
                    .into(),
                    action(
                        theme,
                        tr("Open discordstatus.com"),
                        Kind::Plain,
                        Some(Message::Link(
                            mp6::STATUS_PAGE.to_owned(),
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
                        Some(pref(Pref::Mp6(Setting::Text(
                            STATUS_OVER,
                            if over { "off".into() } else { String::new() },
                        )))),
                    )
                    .view(self.cx.look),
                );
            }
            Mp6::WorldClock => {
                options.push(form::heading(theme, tr("PLACES")));
                options.push(
                    field(theme, prefs, CLOCK_ZONES, "Rome +1, Tokyo +9, New York -5").into(),
                );
                options.push(form::note(
                    theme,
                    tr("A name and its hours from UTC, such as +1, -5 or +5:30, apart by commas; the first four show. The hours don't follow daylight saving time: change them when the clocks do. The clock is in the title bar BACKCORD draws."),
                ));
                let now = mp6::clock_line(
                    text_of(prefs, CLOCK_ZONES),
                    backcord_core::clock::now_ms(),
                    prefs.twelve_hour_clock,
                );
                if let Some(now) = now {
                    options.push(small(now));
                }
            }
            Mp6::VoiceExport => {
                options.push(form::heading(theme, tr("FILE")));
                let kept = text_of(prefs, VOICE_PATH);
                let typed = prefs.mp6_text.get(VOICE_TYPED).map_or(kept, String::as_str);
                let keep = pref(Pref::Mp6(Setting::Text(VOICE_PATH, typed.to_owned())));
                options.push(
                    form::field(
                        theme,
                        VOICE_TYPED,
                        tr("Where to write it (empty: BACKCORD's data folder)"),
                        typed,
                    )
                    .on_input(|typed| pref(Pref::Mp6(Setting::Text(VOICE_TYPED, typed))))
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
                let written = text_of(prefs, mp6::VOICE_WRITTEN);
                if !written.is_empty() {
                    options.push(small(t(format!("Written to {written}"))));
                    options.push(
                        action(
                            theme,
                            tr("Copy Path"),
                            Kind::Plain,
                            Some(Message::Mp6(Event::Copy(written.to_owned()))),
                        )
                        .into(),
                    );
                }
                options.push(form::note(
                    theme,
                    tr("The file says whether you're in a call, its channel, your mute and deafen, and each person there: id, name, speaking, muted, deafened, streaming, camera and avatar. It's written again only when one of these changes."),
                ));
            }
            Mp6::SpotifyCopy | Mp6::ColourPicker => {}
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
        let mut keys: Vec<&str> = Mp6::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Mp6::ALL.len());
        for plugin in Mp6::ALL {
            assert_eq!(
                is_on(&prefs, plugin),
                plugin == Mp6::DiscordStatus,
                "{plugin:?} starts off, but Discord Status"
            );
            prefs.mp6_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
