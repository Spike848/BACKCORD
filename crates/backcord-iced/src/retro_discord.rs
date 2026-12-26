//! Retro Discord (`settings/pages/fun_extras_page.rs`): Discord as it looked
//! from 2015 to 2018, made a theme of the person's own, "Discord 2017
//! (Retro)", which Themes lists with the others. Turned on, it's added (once)
//! and chosen, with round icons and avatars and smaller corners, and the
//! window's face is Figtree, the nearest BACKCORD has to the Whitney
//! Discord used then; turned off, the theme, color theme and shapes had
//! before come back. The theme stays in Themes either way.

use backcord_core::theme::{self as palette, Colour, Custom, blend::Blend};
use backcord_iced_kit::fonts::UiFace;

use crate::{
    ctx::{Cx, Pref as Shown, Request},
    layout::Prefs,
    settings::fun_extras_page::{self as plugins, FunExtras},
};

/// The theme's name in Themes.
pub const NAME: &str = "Discord 2017 (Retro)";
/// Its corners, in percent of BACKCORD's, and how round avatars are.
const CORNERS: u8 = 50;
const ROUND: u8 = 100;

const fn rgb(hex: u32) -> Colour {
    Colour::rgb(hex)
}

/// The old dark theme's colours, over Discord Phoenix's for the rest.
pub fn colours() -> palette::Theme {
    let base = palette::find("discord").map_or(palette::DISCORD, |found| found.theme);
    palette::Theme {
        dark: true,
        rail: rgb(0x202225),
        sidebar: rgb(0x2f3136),
        panel: rgb(0x2f3136),
        chat: rgb(0x36393f),
        stage: rgb(0x202225),
        raised: rgb(0x2f3136),
        field: rgb(0x40444b),
        sunken: rgb(0x202225),
        hover: rgb(0x34373c),
        active: rgb(0x393c43),
        row_hover: rgb(0x32353b),
        line: rgb(0x42454a),
        edge: rgb(0x202225),
        outline: rgb(0x202225),
        outline_chat: rgb(0x2f3136),
        outline_field: rgb(0x202225),
        text: rgb(0xdcddde),
        secondary: rgb(0xb9bbbe),
        muted: rgb(0x72767d),
        faint: rgb(0x4f545c),
        accent: rgb(0x7289da),
        accent_hover: rgb(0x677bc4),
        on_accent: rgb(0xffffff),
        accent_soft: Colour::rgba(0x7289da3d),
        danger: rgb(0xf04747),
        danger_hover: rgb(0xd84040),
        live: rgb(0x43b581),
        loud: rgb(0x43b581),
        link: rgb(0x00b0f4),
        button_default: rgb(0x4f545c),
        button_default_hover: rgb(0x5d6269),
        tooltip: rgb(0x18191c),
        avatar: rgb(0x2f3136),
        mention: rgb(0x7289da),
        reply_spine: rgb(0x4f545c),
        idle: rgb(0xfaa61a),
        dnd: rgb(0xf04747),
        mention_highlight: Colour::rgba(0xfaa61a1a),
        ..base
    }
}

/// The face the window takes while the retro theme is shown.
pub fn face(prefs: &Prefs, shown: &str) -> Option<UiFace> {
    let id = plugins::text_of(prefs, plugins::RETRO_THEME);
    (plugins::is_on(prefs, FunExtras::Retro) && !id.is_empty() && id == shown)
        .then_some(UiFace::Figtree)
}

fn say(prefs: &mut Prefs, key: &str, words: String) {
    prefs.mr3_text.insert(key.to_owned(), words);
}

/// The retro theme, added if it isn't there, chosen; what was shown kept
/// to put back.
pub fn turn_on(cx: &mut Cx<'_>) {
    let kept = plugins::text_of(&cx.layout.prefs, plugins::RETRO_THEME).to_owned();
    let id = if cx.themes.custom.iter().any(|custom| custom.id == kept) {
        kept
    } else {
        let id = palette::new_id(&cx.themes.custom);
        cx.themes.custom.push(Custom {
            id: id.clone(),
            name: NAME.to_owned(),
            base: "discord",
            theme: colours(),
        });
        cx.keep("custom_themes", &cx.themes.custom);
        id
    };
    let before = cx.themes.chosen_id().to_owned();
    let prefs = &mut cx.layout.prefs;
    // The color theme it's shown in place of, to put back too.
    let blend = prefs
        .colour_theme
        .as_ref()
        .and_then(|blend| serde_json::to_string(blend).ok());
    if before != id || blend.is_some() {
        say(prefs, plugins::RETRO_BLEND, blend.unwrap_or_default());
    }
    if before != id {
        say(prefs, plugins::RETRO_BEFORE, before);
        let corners = prefs
            .corners
            .map(|value| value.to_string())
            .unwrap_or_default();
        let round = prefs
            .round
            .map(|value| value.to_string())
            .unwrap_or_default();
        say(prefs, plugins::RETRO_CORNERS, corners);
        say(prefs, plugins::RETRO_ROUND, round);
    }
    say(prefs, plugins::RETRO_THEME, id.clone());
    plugins::keep_text(cx.client.root(), &cx.layout.prefs);
    shapes(cx, Some(CORNERS), Some(ROUND));
    // Its theme in place of a color theme, as any theme chosen.
    crate::colour_theme::clear(&mut cx.layout.prefs, cx.client.root());
    cx.themes.choose(cx.client.root(), &id);
    cx.request(Request::Changed(Shown::Theme));
}

/// The theme, color theme and shapes had before back. With another theme
/// chosen meanwhile, that one stays, and only the shapes go back, if they
/// are still the retro ones.
pub fn turn_off(cx: &mut Cx<'_>) {
    let prefs = &cx.layout.prefs;
    let id = plugins::text_of(prefs, plugins::RETRO_THEME);
    if id.is_empty() {
        return;
    }
    let shown = cx.themes.chosen_id() == id;
    if !shown && (prefs.corners, prefs.round) != (Some(CORNERS), Some(ROUND)) {
        return;
    }
    let before = plugins::text_of(prefs, plugins::RETRO_BEFORE).to_owned();
    let read = |key: &str| plugins::text_of(prefs, key).parse::<u8>().ok();
    let (corners, round) = (read(plugins::RETRO_CORNERS), read(plugins::RETRO_ROUND));
    let blend: Option<Blend> =
        serde_json::from_str(plugins::text_of(prefs, plugins::RETRO_BLEND)).ok();
    shapes(cx, corners, round);
    if !shown {
        cx.request(Request::Changed(Shown::Theme));
        return;
    }
    // One chosen over the retro theme since stays.
    if cx.layout.prefs.colour_theme.is_none() && blend.is_some() {
        cx.keep("colour_theme", &blend);
        cx.layout.prefs.colour_theme = blend;
    }
    let before = if cx.themes.find(&before).is_some() {
        before
    } else {
        palette::BUILT_IN[0].id.to_owned()
    };
    cx.themes.choose(cx.client.root(), &before);
    cx.request(Request::Changed(Shown::Theme));
}

/// Corner roundness and avatars' roundness, as Themes' sliders set them;
/// `None` for BACKCORD's own.
fn shapes(cx: &mut Cx<'_>, corners: Option<u8>, round: Option<u8>) {
    cx.layout.prefs.corners = corners;
    cx.layout.prefs.round = round;
    crate::set_corners(u32::from(corners.unwrap_or(crate::layout::CORNERS)));
    crate::set_rounds(u32::from(round.unwrap_or(100)));
    match corners {
        Some(value) => cx.keep("corners", value),
        None => cx.keep("corners", serde_json::Value::Null),
    }
    match round {
        Some(value) => cx.keep("round", value),
        None => cx.keep("round", serde_json::Value::Null),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_retro_colours_are_the_old_ones_and_dark() {
        let theme = colours();
        assert!(theme.dark);
        assert_eq!(palette::hex(theme.accent), "#7289da");
        assert_eq!(palette::hex(theme.chat), "#36393f");
        assert_eq!(palette::hex(theme.sidebar), "#2f3136");
        assert_eq!(palette::hex(theme.rail), "#202225");
        // A colour it doesn't name is Phoenix's.
        assert_eq!(theme.code_keyword, palette::DISCORD.code_keyword);
    }
}
