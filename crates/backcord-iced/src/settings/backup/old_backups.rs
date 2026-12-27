//! The files Export settings wrote in earlier releases, imported for real in
//! an empty data folder with nothing lost. Their settings are those of
//! `tests/old_layouts/`: every key the release had, with invented values. The
//! daily copies' are [`copies`]'s own tests.

use super::*;

/// The releases with a file of settings that had Export settings.
const RELEASES: [(&str, &str); 3] = [
    ("1.8.8", include_str!("../../tests/old_layouts/1.8.8.json")),
    ("1.9.0", include_str!("../../tests/old_layouts/1.9.0.json")),
    ("1.9.8", include_str!("../../tests/old_layouts/1.9.8.json")),
];

/// The file `release` made of `layout`: its settings as they were, without
/// this computer's use and the secrets.
fn exported(release: &str, layout: &str) -> Value {
    let layout: Map<String, Value> = serde_json::from_str(layout).expect("the file is JSON");
    let settings: Map<String, Value> = layout
        .into_iter()
        .filter(|(key, _)| !LEFT_OUT.contains(&key.as_str()) && !secret(key))
        .collect();
    json!({
        "format": FORMAT,
        "version": 1,
        "app": release,
        "settings": settings,
        "pictures": {},
        "sounds": {},
    })
}

/// What `key` should be once imported: none for what a file mustn't bring,
/// which others test.
fn expected(key: &str, value: &Value) -> Option<Value> {
    if rules::family(key) || !setting(key) {
        return None;
    }
    let clean = cleaned(key, value.clone())?;
    let asks = rules::rule(key, None) == Rule::Ask;
    let whole = asks || WRITING.contains(&key) || placeless(&clean).as_ref() == Some(&clean);
    whole.then_some(clean)
}

#[test]
fn an_earlier_releases_export_opens_with_nothing_lost() {
    let now = serde_json::to_value(Layout::default()).expect("a layout serializes");
    for (release, layout) in RELEASES {
        let mut file = exported(release, layout);
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let restore = read(root, file.to_string().as_bytes()).expect("a backup");
        let all = (0..restore.asked.len()).collect();
        apply(root, &restore, &all).expect("applied");
        let back = current(root).expect("the settings");

        layout::take_old_names(&mut file["settings"]);
        let given = file["settings"].as_object().expect("the settings");
        let mut compared = 0;
        let mut lost = Vec::new();
        for (key, value) in given {
            let Some(expected) = expected(key, value) else {
                continue;
            };
            compared += 1;
            if back.get(key) != Some(&expected) {
                lost.push(format!("{key}: {:?}, not {expected}", back.get(key)));
            }
        }
        assert!(compared > 50, "{release}: only {compared} compared");
        assert!(lost.is_empty(), "{release}: {lost:#?}");

        // What it says it left out is what this version hasn't any more.
        let gone: Vec<String> = given
            .keys()
            .filter(|key| now.get(key.as_str()).is_none())
            .map(|key| setting_name(key))
            .collect();
        assert_eq!(restore.unread, gone, "{release}");
    }
}

#[test]
fn an_import_names_what_it_leaves_out() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = json!({
        "format": FORMAT,
        "version": VERSION,
        "settings": {
            "adjust_each_sound": true,
            "compact": "neither on nor off",
            "seen_new": ["voice"],
            "deepl_key": "a key",
            "zoom": 1.25,
        },
    });
    let restore = read(folder.path(), file.to_string().as_bytes()).expect("a backup");
    assert_eq!(restore.unread, ["Adjust each sound", "Compact"]);
    assert_eq!(names_of(&restore.unread), "Adjust each sound, Compact");
    let many = vec!["x".repeat(100); 12];
    let names = names_of(&many);
    assert!(
        names.ends_with(", …") && names.chars().count() < 700,
        "{names}"
    );
}
