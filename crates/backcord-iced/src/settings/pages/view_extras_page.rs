//! The small plug-ins of the missing-features list, part 3: No Minimum Window Size, Date Viewer, Zoom per Account, Chat Bubbles, Server Labels, Confetti, Colour Labels, Muted Badges, GIF Roulette, Audio Scope, Dim Around the Chat.
//! Each is off unless turned on. Kept in `layout.json` as `mp3_on` and
//! `mp3_text`, by key; what they do is the window's (`crate::view_extras` and the
//! other `view_extras_*` modules).

use backcord_iced_kit::i18n::tr;
use iced::Element;

use super::batches::{Backed, BatchPlugin, Rule::Safe};
use super::extras::PluginGroup;
use super::{Pref, pref};
use crate::settings::{Page, Section};
use crate::{app::Message, ctx::Cx, form, layout::Prefs};

/// One of these plug-ins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewExtras {
    SmallWindow,
    DateViewer,
    AccountZoom,
    ChatBubbles,
    ServerLabels,
    Confetti,
    ColorLabels,
    MutedBadges,
    GifRoulette,
    AudioScope,
    ChatDim,
}

/// Date Viewer's options, switches kept in `mp3_text`.
pub const DATE_SECONDS: &str = "date_seconds";
/// Confetti's words, apart by commas.
pub const CONFETTI_WORDS: &str = "confetti_words";
/// Chat Bubbles' shape, one of [`BUBBLE_SHAPES`]' keys, and the corners of
/// [`OWN_SHAPE`], in pixels apart by commas.
pub const BUBBLE_SHAPE: &str = "bubble_shape";
pub const BUBBLE_CORNERS: &str = "bubble_corners";
/// The shape whose corners are the person's own.
pub const OWN_SHAPE: &str = "own";
/// The roundest a corner of one's own is.
pub const ROUNDEST: u32 = 24;
/// The shapes a bubble has: the key kept, its name, and its corners from
/// the top left one round by the right. The first is what it is until
/// chosen; the last one's corners are where one's own start.
pub const BUBBLE_SHAPES: [(&str, &str, [f32; 4]); 6] = [
    ("", "Rounded", [12.0; 4]),
    ("soft", "Soft", [20.0; 4]),
    ("pointed", "Pointed", [2.0, 14.0, 14.0, 14.0]),
    ("leaf", "Leaf", [18.0, 3.0, 18.0, 3.0]),
    ("square", "Square", [3.0; 4]),
    (OWN_SHAPE, "Your own", [12.0; 4]),
];
/// Muted Badges' choices, each a switch kept in `mp3_text` as "1" or "0",
/// with its label and whether it's on until chosen.
pub const MUTED_CHOICES: [(&str, &str, bool); 4] = [
    (
        "muted_no_channel_mentions",
        "Hide mention badges of muted channels",
        true,
    ),
    (
        "muted_no_server_mentions",
        "Hide mention badges of muted servers",
        false,
    ),
    (
        "muted_server_unread",
        "Show the unread dot on muted servers",
        false,
    ),
    (
        "muted_server_voice",
        "Show who is in voice on muted servers",
        false,
    ),
];

impl ViewExtras {
    pub const ALL: [ViewExtras; 11] = [
        ViewExtras::SmallWindow,
        ViewExtras::DateViewer,
        ViewExtras::AccountZoom,
        ViewExtras::ChatBubbles,
        ViewExtras::ServerLabels,
        ViewExtras::Confetti,
        ViewExtras::ColorLabels,
        ViewExtras::MutedBadges,
        ViewExtras::GifRoulette,
        ViewExtras::AudioScope,
        ViewExtras::ChatDim,
    ];

    /// Its key in `mp3_on`.
    pub fn key(self) -> &'static str {
        match self {
            ViewExtras::SmallWindow => "small_window",
            ViewExtras::DateViewer => "date_viewer",
            ViewExtras::AccountZoom => "account_zoom",
            ViewExtras::ChatBubbles => "chat_bubbles",
            ViewExtras::ServerLabels => "server_labels",
            ViewExtras::Confetti => "confetti",
            ViewExtras::ColorLabels => "color_labels",
            ViewExtras::MutedBadges => "muted_badges",
            ViewExtras::GifRoulette => "gif_roulette",
            ViewExtras::AudioScope => "audio_scope",
            ViewExtras::ChatDim => "chat_dim",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ViewExtras::SmallWindow => "No Minimum Window Size",
            ViewExtras::DateViewer => "Date Viewer",
            ViewExtras::AccountZoom => "Zoom per Account",
            ViewExtras::ChatBubbles => "Chat Bubbles",
            ViewExtras::ServerLabels => "Server Labels",
            ViewExtras::Confetti => "Confetti",
            ViewExtras::ColorLabels => "Colour Labels",
            ViewExtras::MutedBadges => "Muted Badges",
            ViewExtras::GifRoulette => "GIF Roulette",
            ViewExtras::AudioScope => "Audio Scope",
            ViewExtras::ChatDim => "Dim Around the Chat",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            ViewExtras::SmallWindow => {
                "The window shrinks below its usual least size of 1000 by 600, down to 320 by 240."
            }
            ViewExtras::DateViewer => {
                "Shows the time, the weekday and the date at the foot of the member list."
            }
            ViewExtras::AccountZoom => {
                "Each account keeps its own zoom: switching accounts brings back the level you last set with it."
            }
            ViewExtras::ChatBubbles => {
                "Draws a bubble behind each message, yours in the accent's colour, in the shape you choose."
            }
            ViewExtras::ServerLabels => {
                "Shows each server's name beside its icon on the server list, which grows wider for them."
            }
            ViewExtras::Confetti => {
                "A burst of confetti falls over the window when a new message in the open chat says one of the words you choose."
            }
            ViewExtras::ColorLabels => {
                "Gives a server, a channel or a DM a colour of your own from its menu, Colour Label: a dot on a server's icon, the name's colour for a channel or DM. Only you see them."
            }
            ViewExtras::MutedBadges => {
                "Chooses what muted channels and servers still show: their mention badges, a muted server's unread dot and its voice speaker. Its settings say which."
            }
            ViewExtras::GifRoulette => {
                "Write /gifroulette (or /roulette) alone and press Enter: one of your favourite GIFs, picked at random, is sent in its place."
            }
            ViewExtras::AudioScope => {
                "While a voice message or a sound file plays, an oscilloscope of its sound moves over its bar."
            }
            ViewExtras::ChatDim => {
                "Fades the lists, the panels and the title bar while you read a chat; each lights up again under the pointer. Ctrl+Alt+D turns it on and off."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            ViewExtras::SmallWindow | ViewExtras::AccountZoom => PluginGroup::Tools,
            ViewExtras::DateViewer => PluginGroup::People,
            ViewExtras::ChatBubbles | ViewExtras::Confetti | ViewExtras::ChatDim => {
                PluginGroup::Reading
            }
            ViewExtras::ServerLabels | ViewExtras::ColorLabels => PluginGroup::Servers,
            ViewExtras::MutedBadges => PluginGroup::Notifications,
            ViewExtras::GifRoulette => PluginGroup::Writing,
            ViewExtras::AudioScope => PluginGroup::Media,
        }
    }
}

impl BatchPlugin for ViewExtras {
    const BACKUP: &'static [Backed] = &[
        ("small_window", Safe, &[]),
        ("date_viewer", Safe, &[("date_seconds", Safe)]),
        ("account_zoom", Safe, &[("zoom:*", Safe)]),
        (
            "chat_bubbles",
            Safe,
            &[("bubble_shape", Safe), ("bubble_corners", Safe)],
        ),
        ("server_labels", Safe, &[]),
        ("confetti", Safe, &[("confetti_words", Safe)]),
        ("color_labels", Safe, &[("label:*", Safe)]),
        (
            "muted_badges",
            Safe,
            &[
                ("muted_no_channel_mentions", Safe),
                ("muted_no_server_mentions", Safe),
                ("muted_server_unread", Safe),
                ("muted_server_voice", Safe),
            ],
        ),
        ("gif_roulette", Safe, &[]),
        ("audio_scope", Safe, &[]),
        ("chat_dim", Safe, &[]),
    ];

    fn has_settings(self) -> bool {
        matches!(
            self,
            ViewExtras::DateViewer
                | ViewExtras::ChatBubbles
                | ViewExtras::Confetti
                | ViewExtras::MutedBadges
        )
    }

    fn home(self) -> Option<Section> {
        match self {
            ViewExtras::SmallWindow
            | ViewExtras::AccountZoom
            | ViewExtras::ChatBubbles
            | ViewExtras::ServerLabels
            | ViewExtras::ChatDim => Some(Section::Appearance),
            ViewExtras::MutedBadges => Some(Section::Notifications),
            ViewExtras::DateViewer
            | ViewExtras::Confetti
            | ViewExtras::ColorLabels
            | ViewExtras::GifRoulette
            | ViewExtras::AudioScope => None,
        }
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: ViewExtras) -> bool {
    prefs.mp3_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mp3_text.get(key).map_or("", String::as_str)
}

/// Whether `key`, one of a plug-in's switches kept in `mp3_text`, is on.
pub fn flag(prefs: &Prefs, key: &str) -> bool {
    !text(prefs, key).is_empty()
}

/// Which of [`BUBBLE_SHAPES`] the bubbles have: the first for one BACKCORD
/// doesn't know.
pub fn bubble_shape(prefs: &Prefs) -> usize {
    let chosen = text(prefs, BUBBLE_SHAPE);
    BUBBLE_SHAPES
        .iter()
        .position(|(key, ..)| *key == chosen)
        .unwrap_or(0)
}

/// A bubble's corners, from the top left one round by the right.
pub fn bubble_corners(prefs: &Prefs) -> [f32; 4] {
    let (key, _, mut corners) = BUBBLE_SHAPES[bubble_shape(prefs)];
    if key == OWN_SHAPE {
        for (corner, kept) in corners
            .iter_mut()
            .zip(text(prefs, BUBBLE_CORNERS).split(','))
        {
            if let Ok(kept) = kept.trim().parse::<u32>() {
                *corner = kept.min(ROUNDEST) as f32;
            }
        }
    }
    corners
}

/// Whether Muted Badges' choice `key` is on: as chosen, else as it starts.
/// Off while the plug-in is.
pub fn muted_choice(prefs: &Prefs, key: &str) -> bool {
    if !is_on(prefs, ViewExtras::MutedBadges) {
        return false;
    }
    match text(prefs, key) {
        "1" => true,
        "0" => false,
        _ => MUTED_CHOICES
            .iter()
            .any(|(choice, _, starts)| *choice == key && *starts),
    }
}

/// One of these plug-ins' settings changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(ViewExtras, bool),
    Text(String, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    let prefs = &mut cx.layout.prefs;
    match setting {
        Setting::On(plugin, on) => {
            prefs.mp3_on.insert(plugin.key().to_owned(), on);
            cx.keep("mp3_on", &cx.layout.prefs.mp3_on);
        }
        Setting::Text(key, text) => {
            if text.is_empty() {
                prefs.mp3_text.remove(&key);
            } else {
                prefs.mp3_text.insert(key, text);
            }
            cx.keep("mp3_text", &cx.layout.prefs.mp3_text);
        }
    }
    // The window follows on its next sync (`view_extras::sync`).
    *cx.dirty = true;
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    pub(super) fn view_extras_extra(
        self,
        plugin: ViewExtras,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let set_text =
            |key: &str, text: String| pref(Pref::ViewExtras(Setting::Text(key.to_owned(), text)));
        let switch_row = |key: &'static str, label: &'static str| -> Element<'a, Message> {
            let chosen = flag(prefs, key);
            let next = if chosen {
                String::new()
            } else {
                "1".to_owned()
            };
            crate::form::switch(tr(label), chosen, Some(set_text(key, next))).view(self.cx.look)
        };
        let mut options = Vec::new();
        match plugin {
            ViewExtras::DateViewer => {
                options.push(switch_row(DATE_SECONDS, "Show seconds"));
                options.push(form::note(
                    theme,
                    tr("The clock follows 12-hour or 24-hour time as Settings → Chat has it."),
                ));
            }
            ViewExtras::ChatBubbles => {
                let shape = bubble_shape(prefs);
                let corners = bubble_corners(prefs);
                options.push(form::heading(theme, tr("SHAPE")));
                options.push(crate::controls::choices_within(
                    theme,
                    &BUBBLE_SHAPES.map(|(_, name, _)| tr(name)),
                    shape,
                    520.0,
                    move |index| set_text(BUBBLE_SHAPE, BUBBLE_SHAPES[index].0.to_owned()),
                ));
                if BUBBLE_SHAPES[shape].0 == OWN_SHAPE {
                    for (at, name) in ["Top left", "Top right", "Bottom right", "Bottom left"]
                        .into_iter()
                        .enumerate()
                    {
                        options.push(
                            crate::controls::slider(
                                tr(name),
                                corners[at] as u32,
                                ROUNDEST,
                                move |value| {
                                    let mut corners = corners.map(|corner| corner as u32);
                                    corners[at] = value;
                                    let kept = corners.map(|corner| corner.to_string()).join(",");
                                    set_text(BUBBLE_CORNERS, kept)
                                },
                            )
                            .step(1)
                            .unit("px")
                            .view(theme),
                        );
                    }
                }
                // How they look, someone's and this account's.
                for (own, words) in [
                    (false, "Someone else's message looks like this."),
                    (true, "Yours looks like this."),
                ] {
                    let ground = crate::view_extras::bubble_ground(theme, own);
                    options.push(
                        iced::widget::container(
                            iced::widget::text(tr(words)).size(15).color(theme.text),
                        )
                        .padding([8, 12])
                        .style(move |_| {
                            crate::style::rounded(ground, crate::style::corners(corners))
                        })
                        .into(),
                    );
                }
            }
            ViewExtras::Confetti => {
                options.push(form::heading(theme, tr("WORDS")));
                options.push(
                    form::field(
                        theme,
                        CONFETTI_WORDS,
                        crate::confetti::WORDS,
                        text(prefs, CONFETTI_WORDS),
                    )
                    .on_input(move |typed| set_text(CONFETTI_WORDS, typed))
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("Words or emoji apart by commas; a word counts as a whole word, in capitals or not. Empty, the ones shown. Your own messages count too."),
                ));
            }
            ViewExtras::MutedBadges => {
                options.push(form::heading(theme, tr("MUTED CHANNELS AND SERVERS")));
                for (key, label, _) in MUTED_CHOICES {
                    let chosen = muted_choice(prefs, key);
                    let next = if chosen { "0" } else { "1" };
                    options.push(
                        crate::form::switch(
                            tr(label),
                            chosen,
                            Some(set_text(key, next.to_owned())),
                        )
                        .view(self.cx.look),
                    );
                }
                options.push(form::note(
                    theme,
                    tr("They change the server list and the channel list. To count unread messages on muted servers, see Unread Count Badge."),
                ));
            }
            ViewExtras::SmallWindow
            | ViewExtras::AccountZoom
            | ViewExtras::ServerLabels
            | ViewExtras::ColorLabels
            | ViewExtras::GifRoulette
            | ViewExtras::AudioScope
            | ViewExtras::ChatDim => {}
        }
        (tr(plugin.name()), tr(plugin.about()), options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_view_extras_plugin_starts_off_with_its_own_key() {
        let prefs = Prefs::default();
        for plugin in ViewExtras::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?}");
        }
        let mut keys: Vec<&str> = ViewExtras::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), ViewExtras::ALL.len());
    }

    #[test]
    fn a_bubble_is_rounded_until_a_shape_is_chosen_and_takes_ones_own_corners() {
        let mut prefs = Prefs::default();
        assert_eq!(bubble_corners(&prefs), [12.0; 4], "as it always was");
        let mut keep = |key: &str, text: &str| {
            prefs.mp3_text.insert(key.into(), text.into());
            bubble_corners(&prefs)
        };
        assert_eq!(keep(BUBBLE_SHAPE, "leaf"), [18.0, 3.0, 18.0, 3.0]);
        assert_eq!(keep(BUBBLE_SHAPE, "of a newer BACKCORD"), [12.0; 4]);
        assert_eq!(keep(BUBBLE_SHAPE, OWN_SHAPE), [12.0; 4]);
        // One too round is held, one that's no number stays as it started.
        assert_eq!(keep(BUBBLE_CORNERS, "0, 99,x"), [0.0, 24.0, 12.0, 12.0]);
        assert_eq!(
            keep(BUBBLE_SHAPE, "square"),
            [3.0; 4],
            "only its own shape's"
        );
    }

    #[test]
    fn muted_badges_choices_start_as_listed_and_only_while_on() {
        let mut prefs = Prefs::default();
        assert!(!muted_choice(&prefs, "muted_no_channel_mentions"));
        prefs
            .mp3_on
            .insert(ViewExtras::MutedBadges.key().into(), true);
        assert!(muted_choice(&prefs, "muted_no_channel_mentions"));
        assert!(!muted_choice(&prefs, "muted_server_unread"));
        prefs
            .mp3_text
            .insert("muted_no_channel_mentions".into(), "0".into());
        prefs
            .mp3_text
            .insert("muted_server_unread".into(), "1".into());
        assert!(!muted_choice(&prefs, "muted_no_channel_mentions"));
        assert!(muted_choice(&prefs, "muted_server_unread"));
    }
}
