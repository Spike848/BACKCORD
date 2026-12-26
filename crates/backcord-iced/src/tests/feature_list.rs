//! `docs/FUNZIONI.md`, the list of everything BACKCORD does: every plug-in is
//! in it by the name its card shows, and the number it and the README give is
//! the number of its rows. A plug-in added and not written there fails here.

use std::collections::HashMap;

use backcord_iced_kit::i18n;

use super::preview;

const LIST: &str = include_str!("../../../../docs/FUNZIONI.md");
const README: &str = include_str!("../../../../README.md");

/// The plug-ins whose row has another name than their card, by the card's
/// name in English.
const LISTED_AS: &[(&str, &str)] = &[
    // Content Warning's card has the same name in Italian.
    ("Trigger Warning", "Avviso contenuti media"),
    // One row tells of both.
    ("Media Only", "Solo media e Solo testo"),
    ("Text Only", "Solo media e Solo testo"),
];

/// The name of each row, in every table of the list.
fn features() -> impl Iterator<Item = &'static str> {
    LIST.lines()
        .filter_map(|line| line.strip_prefix("| **")?.split_once("** |"))
        .map(|(name, _)| name)
}

#[test]
fn every_plug_in_is_in_the_list_of_features() {
    let (app, _folder) = preview();
    let names = || -> Vec<String> {
        crate::settings::plugin_switches(app.ctx())
            .into_iter()
            .map(|card| card.name)
            .collect()
    };
    let english = names();
    let italian = {
        let _italian = i18n::italian_here();
        names()
    };
    assert_eq!(english.len(), italian.len());
    assert!(english.len() > 400, "the cards are listed");

    // How many rows each name has, less the cards found: two cards of one
    // name need two rows.
    let mut rows: HashMap<String, usize> = HashMap::new();
    for name in features() {
        *rows.entry(name.to_lowercase()).or_default() += 1;
    }
    let mut missing = Vec::new();
    for (english, italian) in english.iter().zip(&italian) {
        if let Some((_, row)) = LISTED_AS.iter().find(|(card, _)| card == english) {
            if !rows.contains_key(&row.to_lowercase()) {
                missing.push(format!("{english}, as {row:?}"));
            }
            continue;
        }
        // Some rows keep the English name, which Plugins' search finds too.
        let row = [italian, english].into_iter().find_map(|name| {
            let name = name.to_lowercase();
            rows.get(&name)
                .is_some_and(|left| *left > 0)
                .then_some(name)
        });
        match row.and_then(|name| rows.get_mut(&name)) {
            Some(left) => *left -= 1,
            None => missing.push(format!("{english} ({italian})")),
        }
    }
    assert!(
        missing.is_empty(),
        "give these a row in docs/FUNZIONI.md: {missing:#?}"
    );
}

/// `scripts/feature-pictures.py` writes the number.
#[test]
fn the_number_of_features_is_that_of_the_rows() {
    let count = features().count();
    let title = format!("# Tutte le funzioni ({count})");
    assert_eq!(
        LIST.lines().next(),
        Some(title.as_str()),
        "run scripts/feature-pictures.py"
    );
    for words in [
        format!(">{count} funzioni<"),
        format!("tutte le {count} funzioni"),
    ] {
        assert!(
            README.contains(&words),
            "the README doesn't say {words:?}: run scripts/feature-pictures.py"
        );
    }
}
