//! The list of plug-in batches (`plugin_batches.rs`): every page of plug-ins
//! is in it, and every plug-in of a batch is everywhere it has to be.

use super::preview;
use crate::settings::{batches::listed, plugin_homes};

#[test]
fn every_page_of_plug_ins_is_in_the_list() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src/settings/pages");
    let mut pages: Vec<String> = std::fs::read_dir(folder)
        .expect("the pages")
        .map(|entry| entry.expect("a page").path())
        .filter(|path| {
            std::fs::read_to_string(path)
                .is_ok_and(|source| source.contains("\nimpl BatchPlugin for "))
        })
        .map(|path| {
            let name = path.file_stem().expect("a name");
            name.to_string_lossy().into_owned()
        })
        .collect();
    let mut batches: Vec<&str> = listed().iter().map(|batch| batch.page).collect();
    pages.sort_unstable();
    batches.sort_unstable();
    assert_eq!(pages, batches);
}

/// Its card is in Plugins, in the list's order and with its name, its home
/// is a page that shows cards, and its page reads its switch from the map
/// the list says.
#[test]
fn every_plug_in_of_a_batch_has_its_card() {
    let (app, _folder) = preview();
    let cards = crate::settings::plugin_switches(app.ctx());
    let keys: Vec<String> = cards
        .iter()
        .map(|card| crate::sysplus_safe::key(&card.flip))
        .collect();
    let mut last = None;
    for batch in listed() {
        assert!(!batch.plugins.is_empty(), "{}", batch.page);
        assert!(
            batch.source.contains(batch.text),
            "{} keeps its settings in {}",
            batch.page,
            batch.text
        );
        for plugin in batch.plugins {
            let key = crate::sysplus_safe::key(&plugin.flip);
            let place = keys.iter().position(|card| *card == key);
            assert!(place.is_some(), "no card for {key}");
            assert!(place > last, "{key} is out of its place");
            last = place;
            let card = &cards[place.expect("just seen")];
            assert_eq!(card.name, backcord_iced_kit::i18n::tr(plugin.name), "{key}");
            assert!(
                card.home
                    .is_none_or(|home| plugin_homes::PAGES.contains(&home)),
                "{key} is at home on a page that shows no cards"
            );
            assert!(plugin.kept, "{key} isn't read from {}", batch.on);
        }
    }
}

/// Renaming one loses what people have set, and nothing else would fail.
#[test]
fn the_names_batches_are_saved_under_stay() {
    const SAVED: [(&str, &str, &str); 26] = [
        ("text_extras_page", "mp2_on", "mp2_text"),
        ("view_extras_page", "mp3_on", "mp3_text"),
        ("call_rules_page", "mp4_on", "mp4_text"),
        ("guard_extras_page", "mp5_on", "mp5_text"),
        ("small_tools_page", "mp6_on", "mp6_text"),
        ("image_extras_page", "mq1_on", "mq1_text"),
        ("compose_extras_page", "mq2_on", "mq2_text"),
        ("reply_extras_page", "mq3_on", "mq3_text"),
        ("outside_services_page", "mq4_on", "mq4_text"),
        ("inspect_tools_page", "mq5_on", "mq5_text"),
        ("call_extras_page", "mq6_on", "mq6_text"),
        ("sound_extras_page", "mq7_on", "mq7_text"),
        ("alert_extras_page", "ma1_on", "ma1_text"),
        ("channel_extras_page", "mq8b_on", "mq8b_text"),
        ("automation_extras_page", "mq9_on", "mq9_text"),
        ("look_extras_page", "mq10_on", "mq10_text"),
        ("system_tools_page", "mq11_on", "mq11_text"),
        ("web_extras_page", "mr2_on", "mr2_text"),
        ("call_tools_page", "mr1_on", "mr1_text"),
        ("fun_extras_page", "mr3_on", "mr3_text"),
        ("developer_tools_page", "mr5_on", "mr5_text"),
        ("outside_window_page", "mr4_on", "mr4_text"),
        ("place_tools_page", "ms1_on", "ms1_text"),
        ("mute_topics_page", "mt1_on", "mt1_text"),
        ("inbox_to_do_page", "mi1_on", "mi1_text"),
        ("ways_around_page", "mw1_on", "mw1_text"),
    ];
    let batches = listed();
    for (page, on, text) in SAVED {
        assert!(
            batches
                .iter()
                .any(|batch| (batch.page, batch.on, batch.text) == (page, on, text)),
            "{page} was saved under {on} and {text}"
        );
    }
}

/// `layout::Prefs` is read by `kept_by_field!`: by the names its fields are
/// kept under, a batch's maps too, with the default for what isn't there, and
/// nothing for a field that isn't kept or a key of another version.
#[test]
fn the_preferences_are_read_into_their_fields() {
    use crate::layout::{Layout, Prefs};
    use serde::Deserialize as _;

    let kept = serde_json::json!({
        "show_reactions": false,
        "reactions": {"👍": 3},
        "spoilers": 2,
        "glass_blur": true,
        "tools_on": {"calendar": true},
        "mr4_text": {"mr4": "written"},
        "localedit_target": 7,
        "defaults": "none",
        "of_a_later_version": [1, 2],
    });
    let layout = Layout::deserialize(&kept).expect("the layout");
    let prefs = &layout.prefs;
    assert_eq!(prefs.reactions, Some(false));
    assert_eq!(prefs.spoilers, 2);
    assert_eq!(prefs.glass_blur, Some(100));
    assert_eq!(prefs.tools_on.get("calendar"), Some(&true));
    assert_eq!(
        prefs.mr4_text.get("mr4").map(String::as_str),
        Some("written")
    );
    assert!(prefs.localedit_target.is_none());
    assert!(prefs.defaults == Prefs::default().defaults);
    assert_eq!(prefs.local_edits, None);

    // A value of the wrong kind is an error, which `Layout` answers by
    // leaving out that key alone.
    for wrong in [
        serde_json::json!({"spoilers": "two"}),
        serde_json::json!({"glass_blur": "deep"}),
        serde_json::json!({"mr4_on": [true]}),
    ] {
        assert!(Layout::deserialize(&wrong).is_err(), "{wrong}");
    }
}
