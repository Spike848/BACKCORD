//! Every key of `layout.json` this BACKCORD reads, one by one: written, read
//! back, put back to its default, and taken by a backup as [`rules`] says.
//! The keys are those [`Layout`] itself writes in the tests, so one added to
//! it is tried with nothing else to do, unless no value here fits it: then
//! this says so, and [`SAMPLES`] takes one.
//!
//! That each is found in Settings, by a name with its Italian, is
//! `tests/every_setting.rs`'s.

use super::*;

/// A value for each setting none of [`plain`]'s fits.
const SAMPLES: &[(&str, &str)] = &[
    (
        "custom_themes",
        r#"[{"id": "custom:1", "name": "Harbour", "base": "backdoor"}]"#,
    ),
    ("last_voice", r#"{"user": "1", "room": "2"}"#),
    ("lost_call", r#"{"user": "1", "room": "2", "at": 3}"#),
    ("hushed", r#"{"1": {"muted": true}}"#),
    (
        "game_before",
        r#"{"account": "1", "before": "online", "until": null, "set": "dnd"}"#,
    ),
    ("channel_tabs", r#"{"open": [{"room": "1"}]}"#),
    ("mention_filters", r#"{"everyone": false}"#),
    ("dm_folders", r#"[{"id": "dm-folder:1"}]"#),
    ("friends_list", r#"{"collapsed": ["online"]}"#),
    (
        "placement",
        r#"{"width": 1000, "height": 700, "maximized": false}"#,
    ),
    ("call_summaries", r#"[{"name": "Lounge", "seconds": 90}]"#),
    ("stream_moments", r#"[{"at": 5, "into": 90}]"#),
    ("sticker_uses", r#"[{"id": "1"}]"#),
    ("command_uses", r#"{"1": [["2", 3]]}"#),
    ("sticker_favorites", r#"[{"id": "1"}]"#),
    ("keybinds", r#"[{"id": 1}]"#),
    ("clips", r#"{"enabled": true}"#),
    ("overlay", r#"{"enabled": true}"#),
    ("push_to_talk_key", r#"{"scancode": 30, "name": "A"}"#),
    ("microphone_order", r#"[{"id": "1", "name": "Mic"}]"#),
    ("speaker_order", r#"[{"id": "1", "name": "Speakers"}]"#),
    ("custom_input", r#"{"studio_voice": true}"#),
    ("microphone_noise", r#"[{"id": "1", "name": "Mic"}]"#),
    ("noise_suppression", r#""off""#),
    ("noise_strength", r#""max""#),
    ("input_mode", r#""push_to_talk""#),
    ("sound_presets", r#"[{"name": "Mine"}]"#),
    ("stream_shares", r#"{"2": [0.75, 0.25]}"#),
    ("stream_ink_tool", r#""arrow""#),
    ("stream_camera_corner", r#""top_left""#),
    ("each_sound", r#"{"join": 50}"#),
    ("room_places", r#"{"1": [0.5, 0.5]}"#),
    ("modes", r#"[{"label": "Work"}]"#),
    ("profile_set_list", r#"[{"label": "Work"}]"#),
    ("animate", r#""never""#),
    (
        "colour_theme",
        r##"{"dark": true, "colours": ["#112233", "#445566"]}"##,
    ),
    ("new_servers", r#"{"mute": true}"#),
    (
        "per_game_rules",
        r#"[{"game": "Chess", "notices": "mentions", "voices": 60}]"#,
    ),
    ("activity_grants", r#"{"1": {"name": "App"}}"#),
    ("status_alert_people", r#"{"1": ["Ann", 1]}"#),
    ("text_replace_rules", r#"[{"find": "a"}]"#),
    ("custom_activity_data", r#"{"name": "App"}"#),
    ("music_presence_data", r#"{"username": "ann"}"#),
    ("larpcord_profiles", r#"{"1": {"on": true}}"#),
    ("larpcord_saved", r#"[{"name": "Mine"}]"#),
    ("questify_settings", r#"{"hide_badge": true}"#),
    ("questify_settings", r#"{"hide_badge": false}"#),
    (
        "image_framings",
        r#"{"1": {"path": "x", "zoom": 1.5, "center": [0.5, 0.5]}}"#,
    ),
    (
        "auto_purges",
        r#"[{"room": "1", "mode": "media_only", "every_min": 5}]"#,
    ),
    ("data_month", r#"{"month": "2026-12", "bytes": 5}"#),
    ("compared_programs", r#"[{"path": "x"}]"#),
    ("boost_warned", r#"{"1": {"ends": 5, "days": 1}}"#),
    ("shape_own", "[20, 2, 2]"),
];

/// Values of the shapes most settings have.
fn plain() -> [Value; 14] {
    [
        json!(true),
        json!(1),
        json!("x"),
        json!(["x"]),
        json!({"x": true}),
        json!({"x": "x"}),
        json!({"x": 1}),
        json!({"x": ["x"]}),
        json!([["x", "x"]]),
        json!([["x", ["x"]]]),
        json!(false),
        json!(0),
        json!([]),
        json!({}),
    ]
}

/// `layout` as `layout.json` would have all of it.
fn written(layout: &Layout) -> Map<String, Value> {
    match serde_json::to_value(layout).expect("a layout serializes") {
        Value::Object(keys) => keys,
        other => panic!("a layout is an object, not {other}"),
    }
}

/// What `key` is once `value` is read for it; none when it can't be.
fn taken(key: &str, value: &Value) -> Option<Value> {
    let one = Map::from_iter([(key.to_owned(), value.clone())]);
    let layout = Layout::deserialize(&Value::Object(one)).ok()?;
    written(&layout).remove(key)
}

/// A value for `key` that isn't its default, and what it reads as.
fn sample(key: &str, default: &Value) -> Option<(Value, Value)> {
    let given = if rules::family(key) {
        // Every plugin of the map, each on, or with something written.
        let all = |value: Value| {
            let names = rules::plugins_in(key).into_iter();
            Value::Object(
                names
                    .filter(|name| !secret(name))
                    .map(|name| (name.to_owned(), value.clone()))
                    .collect(),
            )
        };
        vec![all(json!(true)), all(json!("x"))]
    } else {
        SAMPLES
            .iter()
            .filter(|(name, _)| *name == key)
            .map(|(_, value)| serde_json::from_str::<Value>(value).expect("a sample is JSON"))
            .chain(plain())
            .collect()
    };
    given.into_iter().find_map(|value| {
        let read = taken(key, &value).filter(|read| read != default)?;
        Some((value, read))
    })
}

/// A data folder whose `layout.json` is `layout`.
fn folder_with(layout: &Map<String, Value>) -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("a folder");
    let bytes = serde_json::to_vec(layout).expect("JSON");
    std::fs::write(folder.path().join(layout::LAYOUT), bytes).expect("the layout");
    folder
}

/// The keys whose value in `found` isn't what `expected` says, for a test
/// to name them all at once.
fn wrong<'a>(
    keys: impl IntoIterator<Item = &'a String>,
    found: &Map<String, Value>,
    expected: impl Fn(&str) -> Value,
) -> Vec<String> {
    keys.into_iter()
        .filter_map(|key| {
            let (found, expected) = (found.get(key), expected(key));
            (found != Some(&expected)).then(|| format!("{key}: {found:?}, not {expected}"))
        })
        .collect()
}

/// The part of the family `key`'s `value` whose rule is one of `rules`.
fn part(key: &str, value: &Value, rules: &[Rule]) -> Value {
    let keys = value.as_object().into_iter().flatten();
    Value::Object(
        keys.filter(|(inner, _)| rules.contains(&rules::rule(key, Some(inner))))
            .map(|(inner, value)| (inner.clone(), value.clone()))
            .collect(),
    )
}

#[test]
fn every_setting_is_kept_reset_and_backed_up() {
    let defaults = written(&Layout::default());
    assert!(defaults.len() > 700, "{}", defaults.len());
    let mut without = Vec::new();
    // Each setting's value as a file has it, and as it reads.
    let mut given = Map::new();
    let mut read_as = Map::new();
    for (key, default) in &defaults {
        match sample(key, default) {
            Some((value, read)) => {
                given.insert(key.clone(), value);
                read_as.insert(key.clone(), read);
            }
            None => without.push(key),
        }
    }
    assert!(without.is_empty(), "give SAMPLES one for {without:?}");
    let unnamed: Vec<&String> = defaults
        .keys()
        .filter(|key| !LEFT_OUT.contains(&key.as_str()) && !rules::is_named(key))
        .collect();
    assert!(unnamed.is_empty(), "name these in rules.rs: {unnamed:?}");

    // Written and read back, then put back to its default.
    let home = tempfile::tempdir().expect("a folder");
    for (key, value) in &given {
        layout::store(home.path(), key, value);
    }
    assert!(layout::flush(home.path()));
    let kept = written(&Layout::read(home.path()));
    let lost = wrong(defaults.keys(), &kept, |key| read_as[key].clone());
    assert!(lost.is_empty(), "not kept: {lost:#?}");

    // In a backup if the rules let it out, and never otherwise.
    let backup = export(home.path()).expect("a backup");
    let goes = |key: &str| {
        !LEFT_OUT.contains(&key)
            && !secret(key)
            && (rules::family(key) || rules::rule(key, None) != Rule::Here)
    };
    let mut astray = Vec::new();
    for key in defaults.keys() {
        let expected = goes(key).then(|| {
            let mut value = given[key].clone();
            if rules::family(key) {
                value = part(key, &value, &[Rule::Safe, Rule::Ask]);
            }
            value
        });
        let found = backup["settings"].get(key);
        if found != expected.as_ref() {
            astray.push(format!("{key}: {found:?}, not {expected:?}"));
        }
    }
    assert!(astray.is_empty(), "in the backup: {astray:#?}");

    // Restored elsewhere: the safe ones by themselves, the others once
    // chosen; what never leaves isn't taken from a file that has it.
    let mut whole = backup;
    whole["settings"] = Value::Object(given.clone());
    let whole = whole.to_string();
    let after = |choose: bool, rules: &[Rule]| {
        let there = folder_with(&Map::new());
        let restore = read(there.path(), whole.as_bytes()).expect("a backup");
        let chosen = (0..restore.asked.len()).filter(|_| choose).collect();
        apply(there.path(), &restore, &chosen).expect("applied");
        let found = written(&Layout::read(there.path()));
        wrong(defaults.keys(), &found, |key| {
            if rules::family(key) {
                let inner = part(key, &given[key], rules);
                return taken(key, &inner).expect("a map reads");
            }
            if goes(key) && rules.contains(&rules::rule(key, None)) {
                read_as[key].clone()
            } else {
                defaults[key].clone()
            }
        })
    };
    let bad = after(false, &[Rule::Safe]);
    assert!(bad.is_empty(), "restored with nothing chosen: {bad:#?}");
    let bad = after(true, &[Rule::Safe, Rule::Ask]);
    assert!(bad.is_empty(), "restored with all chosen: {bad:#?}");

    // A backup with nothing set puts back the safe ones, and those alone.
    let nothing = export(folder_with(&Map::new()).path()).expect("a backup");
    let there = folder_with(&given);
    let restore = read(there.path(), nothing.to_string().as_bytes()).expect("a backup");
    apply(there.path(), &restore, &BTreeSet::new()).expect("applied");
    let found = written(&Layout::read(there.path()));
    let bad = wrong(defaults.keys(), &found, |key| {
        if rules::family(key) {
            let inner = part(key, &given[key], &[Rule::Ask, Rule::Here]);
            return taken(key, &inner).expect("a map reads");
        }
        if goes(key) && rules::rule(key, None) == Rule::Safe {
            defaults[key].clone()
        } else {
            read_as[key].clone()
        }
    });
    assert!(bad.is_empty(), "after an empty backup: {bad:#?}");

    for key in defaults.keys() {
        layout::forget(home.path(), key);
    }
    assert!(layout::flush(home.path()));
    let reset = written(&Layout::read(home.path()));
    let left = wrong(defaults.keys(), &reset, |key| defaults[key].clone());
    assert!(left.is_empty(), "not reset: {left:#?}");
}
