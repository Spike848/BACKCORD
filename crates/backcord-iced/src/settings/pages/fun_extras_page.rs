//! Five plug-ins for fun and looks, in Plugins: Animated Background,
//! Messenger Skin, Retro Discord, Idle Games and Plugin Playground
//! (`fun_extras.rs` and its `fun_extras_*.rs` do their work). Each is off unless
//! turned on. Their switches and settings are kept in `layout.json` as
//! `mr3_on` and `mr3_text`, by key; what's only for the moment (a key
//! starting with `~`) isn't kept.

use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element,
    widget::{row, text},
};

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
    fun_extras::{self, Event, Panel},
    layout::Prefs,
    shader_background::Pack,
};

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FunExtras {
    Background,
    Messenger,
    Retro,
    IdleGames,
    Playground,
}

impl FunExtras {
    pub const ALL: [FunExtras; 5] = [
        FunExtras::Background,
        FunExtras::Messenger,
        FunExtras::Retro,
        FunExtras::IdleGames,
        FunExtras::Playground,
    ];

    /// Its key in `mr3_on`.
    pub fn key(self) -> &'static str {
        match self {
            FunExtras::Background => "animated_background",
            FunExtras::Messenger => "messenger_skin",
            FunExtras::Retro => "retro_discord",
            FunExtras::IdleGames => "idle_games",
            FunExtras::Playground => "plugin_playground",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            FunExtras::Background => "Animated Background",
            FunExtras::Messenger => "Messenger Skin",
            FunExtras::Retro => "Retro Discord",
            FunExtras::IdleGames => "Idle Games",
            FunExtras::Playground => "Plugin Playground",
        }
    }

    /// What it does.
    pub fn about(self) -> &'static str {
        match self {
            FunExtras::Background => {
                "Moving GPU shader packs under the whole window: silk waves, aurora, bokeh, plasma or a starfield, with a time limit per frame. With software rendering, a still or slow picture instead."
            }
            FunExtras::Messenger => {
                "A messenger-style skin: the DM list becomes a buddy list grouped by your friend groups and by status, conversations open in small windows of their own, and Nudge shakes your friend's window with a sound."
            }
            FunExtras::Retro => {
                "Discord as it looked in 2015-2018: its old greys and blurple, round icons, smaller corners and the nearest font BACKCORD has, as a theme you can pick in Themes."
            }
            FunExtras::IdleGames => {
                "Little games that play themselves: a garden that grows while you're away, relaxed fishing with a fish collection, an aquarium and a fireplace to watch. Progress is kept on this PC."
            }
            FunExtras::Playground => {
                "An editor to write and try a Luau plug-in against a fake BACKCORD, with made-up messages, commands and timers, before installing it. Nothing it does leaves the playground."
            }
        }
    }

    pub fn group(self) -> PluginGroup {
        match self {
            FunExtras::Background | FunExtras::Retro => PluginGroup::Profile,
            FunExtras::Messenger => PluginGroup::People,
            FunExtras::IdleGames => PluginGroup::Activity,
            FunExtras::Playground => PluginGroup::Tools,
        }
    }
}

impl BatchPlugin for FunExtras {
    const BACKUP: &'static [Backed] = &[
        ("animated_background", Safe, &[("fx_*", Safe)]),
        ("messenger_skin", Safe, &[("msn_*", Safe)]),
        ("retro_discord", Safe, &[("retro_*", Safe)]),
        ("idle_games", Safe, &[]),
        (
            "plugin_playground",
            Safe,
            &[("play_name", Safe), ("play_perms", Ask), ("play_code", Ask)],
        ),
    ];

    fn home(self) -> Option<Section> {
        match self {
            FunExtras::Background | FunExtras::Messenger | FunExtras::Retro => {
                Some(Section::Appearance)
            }
            FunExtras::Playground => Some(Section::Tools),
            FunExtras::IdleGames => None,
        }
    }

    /// The background's GPU work is the main window's alone.
    fn main_window_only(self) -> bool {
        self == FunExtras::Background
    }
}

/// Whether `plugin` is on.
pub fn is_on(prefs: &Prefs, plugin: FunExtras) -> bool {
    prefs.mr3_on.get(plugin.key()).copied().unwrap_or(false)
}

/// A setting as written.
pub fn text_of<'p>(prefs: &'p Prefs, key: &str) -> &'p str {
    prefs.mr3_text.get(key).map_or("", String::as_str)
}

/// Animated Background's pack, speed and how much shows through (in
/// percent), its time limit per frame in milliseconds, frames a second,
/// and what software rendering shows ("slow", else still).
pub const FX_PACK: &str = "fx_pack";
pub const FX_SPEED: &str = "fx_speed";
pub const FX_SHOW: &str = "fx_show";
pub const FX_BUDGET: &str = "fx_budget";
pub const FX_FPS: &str = "fx_fps";
pub const FX_CPU: &str = "fx_cpu";
/// Its Follow the music ("on"), off unless turned on.
pub const FX_MUSIC: &str = "fx_music";
/// Messenger Skin: the nudge's sound and shake ("off" turns one off), the
/// classic DM list shown in place of the buddies ("on"), and conversations
/// in the main window rather than windows of their own ("off"), and its
/// sections folded or opened by hand (`messenger_skin::folded`).
pub const MSN_SOUND: &str = "msn_sound";
pub const MSN_SHAKE: &str = "msn_shake";
pub const MSN_CLASSIC: &str = "msn_classic";
pub const MSN_WINDOWS: &str = "msn_windows";
pub const MSN_FOLDS: &str = "msn_folds";
/// Retro Discord's theme, and what it replaced, to put back.
pub const RETRO_THEME: &str = "retro_theme";
pub const RETRO_BEFORE: &str = "retro_before";
pub const RETRO_CORNERS: &str = "retro_corners";
pub const RETRO_ROUND: &str = "retro_round";
pub const RETRO_BLEND: &str = "retro_blend";
/// Plugin Playground's plug-in: its name, permissions (by comma) and code.
pub const PLAY_NAME: &str = "play_name";
pub const PLAY_PERMS: &str = "play_perms";
pub const PLAY_CODE: &str = "play_code";

/// A setting changed.
#[derive(Clone, Debug)]
pub enum Setting {
    On(FunExtras, bool),
    Text(&'static str, String),
}

pub fn set(setting: Setting, cx: &mut Cx<'_>) {
    match setting {
        Setting::On(plugin, on) => {
            cx.layout.prefs.mr3_on.insert(plugin.key().to_owned(), on);
            cx.keep("mr3_on", &cx.layout.prefs.mr3_on);
            fun_extras::switched(cx, plugin, on);
        }
        Setting::Text(key, written) => {
            cx.layout.prefs.mr3_text.insert(key.to_owned(), written);
            if !key.starts_with('~') {
                keep_text(cx.client.root(), &cx.layout.prefs);
            }
            if key == FX_SHOW {
                // The grounds let more or less of it through.
                cx.request(crate::ctx::Request::Changed(crate::ctx::Pref::Theme));
            }
        }
    }
}

/// Keeps `mr3_text` but what's only for the moment.
pub fn keep_text(root: &std::path::Path, prefs: &Prefs) {
    let kept: std::collections::BTreeMap<&String, &String> = prefs
        .mr3_text
        .iter()
        .filter(|(key, _)| !key.starts_with('~'))
        .collect();
    crate::layout::store(root, "mr3_text", kept);
}

/// A field of a dialog: its key in `mr3_text`, what it shows empty.
fn field<'a>(
    theme: &crate::theme::Theme,
    prefs: &'a Prefs,
    key: &'static str,
    example: &'a str,
) -> iced::widget::TextInput<'a, Message> {
    form::field(theme, key, example, text_of(prefs, key))
        .on_input(move |typed| pref(Pref::FunExtras(Setting::Text(key, typed))))
}

/// A switch kept as "off" when off, on otherwise.
fn on_unless_off(prefs: &Prefs, key: &str) -> bool {
    text_of(prefs, key) != "off"
}

impl<'a> Page<'a> {
    /// One's settings, as its dialog shows them.
    #[allow(
        clippy::too_many_lines,
        reason = "one dialog for each of five plugins, each short"
    )]
    pub(super) fn fun_extras_extra(
        self,
        plugin: FunExtras,
    ) -> (&'static str, &'static str, Vec<Element<'a, Message>>) {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = is_on(prefs, plugin);
        let small = |words: String| -> Element<'a, Message> {
            text(words).size(13).color(theme.secondary).into()
        };
        let flip = |key: &'static str, label: &'static str| -> Element<'a, Message> {
            let now = on_unless_off(prefs, key);
            switch(
                tr(label),
                now,
                Some(pref(Pref::FunExtras(Setting::Text(
                    key,
                    if now { "off".into() } else { String::new() },
                )))),
            )
            .view(self.cx.look)
        };
        let mut options: Vec<Element<'a, Message>> = Vec::new();
        if !on {
            options.push(form::note(theme, tr("Turn it on to use this.")));
        }
        match plugin {
            FunExtras::Background => {
                options.push(form::heading(theme, tr("PACK")));
                let chosen = crate::shader_background::pack(prefs);
                let mut packs = row![].spacing(8);
                for pack in Pack::ALL {
                    packs = packs.push(action(
                        theme,
                        tr(pack.name()),
                        if pack == chosen {
                            Kind::Primary
                        } else {
                            Kind::Plain
                        },
                        Some(pref(Pref::FunExtras(Setting::Text(
                            FX_PACK,
                            pack.key().into(),
                        )))),
                    ));
                }
                options.push(packs.wrap().into());
                options.push(form::heading(theme, tr("MOTION")));
                options.push(
                    field(theme, prefs, FX_SPEED, tr("Speed in percent (empty: 100)")).into(),
                );
                options.push(
                    field(
                        theme,
                        prefs,
                        FX_SHOW,
                        tr("How much shows through the window, in percent (empty: 40)"),
                    )
                    .into(),
                );
                options.push(
                    field(
                        theme,
                        prefs,
                        FX_FPS,
                        tr("Frames a second (empty: the screen's own)"),
                    )
                    .into(),
                );
                let music = text_of(prefs, FX_MUSIC) == "on";
                options.push(
                    switch(
                        tr("Follow the music"),
                        music,
                        Some(pref(Pref::FunExtras(Setting::Text(
                            FX_MUSIC,
                            if music { String::new() } else { "on".into() },
                        )))),
                    )
                    .description(tr("The pack moves and lights up as loud as the sound BACKCORD plays: songs, videos, streams you watch, music bots and what your shared screen sends. Silent, it stands still. It never opens a microphone, nor listens to other programs by itself."))
                    .view(self.cx.look),
                );
                options.push(form::heading(theme, tr("TIME LIMIT")));
                options.push(
                    field(
                        theme,
                        prefs,
                        FX_BUDGET,
                        tr("Milliseconds a frame may take (empty: 8)"),
                    )
                    .into(),
                );
                let slow = text_of(prefs, FX_CPU) == "slow";
                options.push(
                    switch(
                        tr("Software rendering: move slowly instead of standing still"),
                        slow,
                        Some(pref(Pref::FunExtras(Setting::Text(
                            FX_CPU,
                            if slow { String::new() } else { "slow".into() },
                        )))),
                    )
                    .view(self.cx.look),
                );
                options.push(small(tr(crate::shader_background::status()).to_owned()));
                options.push(form::note(
                    theme,
                    tr("The GPU draws the pack each frame under the window, whose grounds let it through. When frames come later than the time limit allows, the pack drops its detail, then its frame rate, and at the end stands still until BACKCORD starts again. With software rendering (Settings → Advanced), a still picture of the pack is drawn instead, or one that moves once a second. It stands still while moving pictures are paused, and isn't drawn in Pop Out Chat windows."),
                ));
            }
            FunExtras::Messenger => {
                options.push(form::heading(theme, tr("NUDGE")));
                options.push(flip(MSN_SHAKE, "Shake the window"));
                options.push(flip(MSN_SOUND, "Play a sound"));
                options.push(form::heading(theme, tr("CONVERSATIONS")));
                options.push(flip(
                    MSN_WINDOWS,
                    "Open conversations in windows of their own",
                ));
                options.push(form::note(
                    theme,
                    t(format!(
                        "In Direct Messages the list shows your friends and DMs as buddies: first your friend groups (made in Friends), then Online, Away, Busy and Offline. A click opens the conversation in a small window of its own (Pop Out Chat), and the buzzer sends a nudge: the message {} which shakes the window of anyone with this skin, and plays a sound. Others see it as a normal message.",
                        fun_extras::NUDGE
                    )),
                ));
            }
            FunExtras::Retro => {
                options.push(form::heading(theme, tr("LOOK")));
                options.push(small(tr("Colours: Discord's 2017 greys (#202225, #2f3136, #36393f) and blurple #7289da; round server icons and avatars; smaller corners; Figtree, the nearest BACKCORD has to the Whitney Discord used then.").to_owned()));
                options.push(
                    action(
                        theme,
                        tr("Choose the Retro Theme Again"),
                        Kind::Primary,
                        on.then_some(Message::FunExtras(Event::RetroApply)),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("Turning it on adds the theme \"Discord 2017 (Retro)\" to Themes and chooses it, remembering the theme and corners you had; turning it off puts them back. The theme stays in Themes to pick again."),
                ));
            }
            FunExtras::IdleGames => {
                options.push(form::heading(theme, tr("PLAY")));
                options.push(small(crate::idle_games::summary()));
                options.push(
                    action(
                        theme,
                        tr("Open Idle Games"),
                        Kind::Primary,
                        on.then_some(Message::FunExtras(Event::Open(Panel::Idle))),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("The garden grows by the clock, so it grows while BACKCORD is closed too. Fish bite after a while and wait for you to reel them in. Progress is kept in mr3-idle.json in BACKCORD's data folder."),
                ));
            }
            FunExtras::Playground => {
                options.push(
                    action(
                        theme,
                        tr("Open Plugin Playground"),
                        Kind::Primary,
                        on.then_some(Message::FunExtras(Event::Open(Panel::Playground))),
                    )
                    .into(),
                );
                options.push(form::note(
                    theme,
                    tr("The playground runs your plug-in as BACKCORD's plug-ins run, with the same backcord API, permissions, time limit and memory limit, against a fake server, channel and friend. What it sends, reacts, notifies, reads or fetches is only written in its console. Install puts it in Plugins, off until you turn it on. See docs/PLUGINS.md for the API."),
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
        let mut keys: Vec<&str> = FunExtras::ALL.iter().map(|plugin| plugin.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), FunExtras::ALL.len());
        for plugin in FunExtras::ALL {
            assert!(!is_on(&prefs, plugin), "{plugin:?} starts off");
            prefs.mr3_on.insert(plugin.key().to_owned(), true);
            assert!(is_on(&prefs, plugin));
        }
    }
}
