//! Colour Labels (`settings/pages/view_extras_page.rs`): a colour of your own
//! for a server, a channel or a DM, chosen in its menu. A server shows it
//! as a dot on its icon, a channel or DM as its name's colour. Kept only
//! in `layout.json` (`mp3_text`, as `label:` and the place's id): nobody
//! else sees them.

use backcord_iced_kit::i18n::tr;
use iced::{Color, Element, widget::Space, widget::container, widget::stack};

use crate::{
    app::{App, Message},
    layout::Prefs,
    menus::{MenuAct, MenuRow},
    settings::view_extras_page::{ViewExtras, is_on},
};

/// What a place's label is kept under, before its id.
pub const LABEL: &str = "label:";
/// The colours offered, each with its name.
pub const COLOURS: [(&str, u32); 8] = [
    ("Red", 0xe74c3c),
    ("Orange", 0xe67e22),
    ("Yellow", 0xf1c40f),
    ("Green", 0x2ecc71),
    ("Blue", 0x3498db),
    ("Purple", 0x9b59b6),
    ("Pink", 0xe91e63),
    ("Grey", 0x95a5a6),
];
/// A server's dot, and the ring round it in the server list's colour.
const DOT: f32 = 10.0;
const RING: f32 = 2.0;

/// The colour chosen for the place `id`, while Colour Labels is on.
pub fn colour(prefs: &Prefs, id: &str) -> Option<u32> {
    if !is_on(prefs, ViewExtras::ColorLabels) {
        return None;
    }
    let code = prefs.mp3_text.get(&format!("{LABEL}{id}"))?;
    u32::from_str_radix(code, 16)
        .ok()
        .filter(|_| code.len() == 6)
}

/// A channel's or DM's name in its label's colour, if it has one.
pub fn ink(prefs: &Prefs, id: &str) -> Option<Color> {
    colour(prefs, id).map(crate::style::hex)
}

/// A server's tile with its label's dot at its top left, if it has one.
pub fn dotted<'a>(
    prefs: &Prefs,
    id: &str,
    face: Element<'a, Message>,
    ground: Color,
) -> Element<'a, Message> {
    let Some(colour) = colour(prefs, id) else {
        return face;
    };
    let ink = crate::style::hex(colour);
    let dot = container(Space::new())
        .width(DOT + RING * 2.0)
        .height(DOT + RING * 2.0)
        .style(move |_| container::Style {
            background: Some(ink.into()),
            border: iced::Border {
                color: ground,
                width: RING,
                radius: ((DOT + RING * 2.0) / 2.0).into(),
            },
            ..Default::default()
        });
    stack![face, dot].into()
}

/// Colour Labels' row in the menu of the server, channel or DM `id`: its
/// colours in a submenu, the one chosen ticked, and None.
pub fn rows(prefs: &Prefs, id: &str) -> Vec<MenuRow> {
    if !is_on(prefs, ViewExtras::ColorLabels) {
        return Vec::new();
    }
    let chosen = colour(prefs, id);
    let mut submenu = vec![MenuRow {
        disabled: chosen.is_none(),
        ..MenuRow::plain(MenuAct::ViewExtrasLabel, tr("None")).key(format!("{id}|"))
    }];
    for (name, code) in COLOURS {
        submenu.push(MenuRow {
            check: if chosen == Some(code) {
                crate::controls::Check::Current
            } else {
                crate::controls::Check::None
            },
            ..MenuRow::plain(MenuAct::ViewExtrasLabel, tr(name)).key(format!("{id}|{code:06x}"))
        });
    }
    vec![MenuRow {
        separated: true,
        submenu,
        ..MenuRow::new(
            MenuAct::ViewExtrasLabel,
            tr("Colour Label"),
            crate::pictures::Icon::Pencil,
        )
    }]
}

/// A row of the submenu was chosen: `key` is the place's id, a bar and
/// the colour's code, or nothing after the bar for None.
pub fn chosen(app: &mut App, key: &str) {
    let Some((id, code)) = key.split_once('|') else {
        return;
    };
    if id.is_empty() {
        return;
    }
    let kept = &mut app.layout.prefs.mp3_text;
    if code.is_empty() {
        kept.remove(&format!("{LABEL}{id}"));
    } else {
        kept.insert(format!("{LABEL}{id}"), code.to_owned());
    }
    crate::layout::store(app.client.root(), "mp3_text", &app.layout.prefs.mp3_text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_counts_only_while_the_plugin_is_on() {
        let mut prefs = Prefs::default();
        prefs.mp3_text.insert(format!("{LABEL}s1"), "e74c3c".into());
        prefs.mp3_text.insert(format!("{LABEL}s2"), "nope".into());
        assert_eq!(colour(&prefs, "s1"), None);
        assert!(rows(&prefs, "s1").is_empty());
        prefs
            .mp3_on
            .insert(ViewExtras::ColorLabels.key().into(), true);
        assert_eq!(colour(&prefs, "s1"), Some(0xe74c3c));
        assert_eq!(colour(&prefs, "s2"), None, "not a colour's code");
        assert_eq!(colour(&prefs, "s3"), None);
    }

    #[test]
    fn the_menu_offers_none_and_each_colour_with_the_chosen_one_ticked() {
        let mut prefs = Prefs::default();
        prefs
            .mp3_on
            .insert(ViewExtras::ColorLabels.key().into(), true);
        prefs.mp3_text.insert(format!("{LABEL}c1"), "3498db".into());
        let rows = rows(&prefs, "c1");
        assert_eq!(rows.len(), 1);
        let submenu = &rows[0].submenu;
        assert_eq!(submenu.len(), COLOURS.len() + 1);
        assert_eq!(submenu[0].key, "c1|");
        let ticked: Vec<&str> = submenu
            .iter()
            .filter(|row| row.check == crate::controls::Check::Current)
            .map(|row| row.key.as_str())
            .collect();
        assert_eq!(ticked, ["c1|3498db"]);
    }
}
