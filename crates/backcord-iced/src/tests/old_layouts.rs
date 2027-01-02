//! The settings an earlier BACKCORD kept, read by this one with nothing lost.
//!
//! Each file of `old_layouts/` is a `layout.json` with every key that release
//! read, in the shapes its code had (its tag's `layout.rs`), and invented
//! values, none of them its default. A key or a shape this BACKCORD stops
//! reading fails here, until it's read by its new name or named in [`GONE`]
//! with what became of it.

use serde_json::{Map, Value, json};

use crate::layout::{LAYOUT, Layout, flush, forget, store};

/// The first release there's a tag of, those after which a key or a shape
/// went or many came, and the last one.
const RELEASES: [(&str, &str); 10] = [
    ("1.2.7", include_str!("old_layouts/1.2.7.json")),
    ("1.3.1", include_str!("old_layouts/1.3.1.json")),
    ("1.5.7", include_str!("old_layouts/1.5.7.json")),
    ("1.7.4", include_str!("old_layouts/1.7.4.json")),
    ("1.7.9", include_str!("old_layouts/1.7.9.json")),
    ("1.8.3", include_str!("old_layouts/1.8.3.json")),
    ("1.8.8", include_str!("old_layouts/1.8.8.json")),
    ("1.9.0", include_str!("old_layouts/1.9.0.json")),
    ("1.9.8", include_str!("old_layouts/1.9.8.json")),
    ("1.9.9", include_str!("old_layouts/1.9.9.json")),
];

/// The settings that went with what they set.
const GONE: &[(&str, &str)] = &[
    ("adjust_each_sound", "each sound's volume counts by itself"),
    ("collapse_card", "went with Focus View"),
    ("collapse_channels", "went with Focus View"),
    ("collapsible_ui", "went with Focus View"),
    ("emulation_depth", "Emulate Platforms has one way"),
    ("focus_view", "Focus View went: the lists always show"),
    ("mic_bitrate", "Studio mode has a bit rate of its own"),
    ("mic_bitrate_on", "Studio mode has a bit rate of its own"),
    ("microphone_wide", "on by default now, as `stereo_widener`"),
    ("notification_text", "notifications always say what came"),
    ("sound_set", "sound presets took the sets' place"),
    (
        "windows_microphone_effects",
        "the microphone is taken without them",
    ),
];

fn keys(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(keys) => keys,
        other => panic!("a layout is an object, not {other}"),
    }
}

/// `layout` as `layout.json` would have all of it.
fn written(layout: &Layout) -> Map<String, Value> {
    keys(serde_json::to_value(layout).expect("a layout serializes"))
}

/// What a data folder with `old` as its `layout.json` reads as.
fn read(old: &str) -> (Layout, tempfile::TempDir) {
    let folder = tempfile::tempdir().expect("a folder");
    std::fs::write(folder.path().join(LAYOUT), old).expect("the layout");
    (Layout::read(folder.path()), folder)
}

/// Whether `now` has all that `old` said; it may say more.
fn holds(now: &Value, old: &Value) -> bool {
    match (now, old) {
        (Value::Object(now), Value::Object(old)) => old
            .iter()
            .all(|(key, old)| now.get(key).is_some_and(|now| holds(now, old))),
        (Value::Array(now), Value::Array(old)) => {
            now.len() == old.len() && now.iter().zip(old).all(|(now, old)| holds(now, old))
        }
        // One may have been read as an `f32`.
        (Value::Number(now), Value::Number(old)) => now
            .as_f64()
            .zip(old.as_f64())
            .is_some_and(|(now, old)| (now - old).abs() < 1e-4),
        _ => now == old,
    }
}

#[test]
fn the_settings_of_every_release_are_read_with_nothing_lost() {
    let defaults = written(&Layout::default());
    let mut lost = Vec::new();
    for (release, old) in RELEASES {
        let kept = keys(serde_json::from_str(old).expect("the file is JSON"));
        assert!(kept.len() > 90, "{release}: {}", kept.len());
        let (layout, _folder) = read(old);
        let now = written(&layout);
        for (key, value) in &kept {
            if GONE.iter().any(|(gone, _)| gone == key) {
                assert!(!now.contains_key(key), "{key} is read again");
                continue;
            }
            let name = match key.as_str() {
                "flash_taskbar" => "taskbar_flashing",
                "reactions" if value.is_boolean() => "show_reactions",
                key => key,
            };
            match now.get(name) {
                Some(now) if holds(now, value) => assert_ne!(
                    Some(now),
                    defaults.get(name),
                    "{release}: {key} says nothing"
                ),
                now => lost.push(format!("{release}: {key} was {value}, reads {now:?}")),
            }
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}

/// Focus View left on, with all its plug-in hid, went with its button: the
/// server list, the channels and the account card are back at the next start.
#[test]
fn focus_view_left_on_shows_the_lists_again() {
    let (layout, _folder) = read(
        r#"{"focus_view": true, "collapsible_ui": true, "collapse_channels": true,
            "collapse_card": true, "members_hidden": true}"#,
    );
    assert!(crate::rail::shown(&layout) > 0.0);
    assert!(!crate::conversation::hides_channels(&layout));
    assert!(!crate::conversation::hides_card(&layout));
    assert!(crate::conversation::navigation(&layout) > crate::rail::shown(&layout));
    assert!(layout.members_hidden, "the rest is read as before");
}

/// "Show emoji reactions" was kept where the reactions' counts are till
/// 1.8.8, and lost; the counts themselves stay counts.
#[test]
fn show_emoji_reactions_is_read_from_its_old_key() {
    let (layout, _folder) = read(r#"{"reactions": false}"#);
    assert_eq!(layout.prefs.reactions, Some(false));
    assert!(layout.reactions.is_empty());
    let (layout, _folder) = read(r#"{"reactions": false, "show_reactions": true}"#);
    assert_eq!(layout.prefs.reactions, Some(true), "the new key wins");
    let (layout, _folder) = read(r#"{"reactions": {"👍": 2}}"#);
    assert_eq!(layout.prefs.reactions, None);
    assert_eq!(layout.reactions.get("👍"), Some(&2));
}

/// `folder`'s `layout.json` once what waits is in it.
fn on_disk(folder: &tempfile::TempDir) -> Value {
    assert!(flush(folder.path()));
    let bytes = std::fs::read(folder.path().join(LAYOUT)).expect("the layout");
    serde_json::from_slice(&bytes).expect("JSON")
}

/// Reading an old name is enough to have the file say the one of now, with
/// nothing else changed.
#[test]
fn an_old_name_is_written_as_the_one_of_now() {
    let (_, folder) = read(
        r#"{"reactions": false, "flash_taskbar": false, "gif_picker_width": 500.0, "later": 1}"#,
    );
    assert_eq!(
        on_disk(&folder),
        json!({
            "show_reactions": false, "taskbar_flashing": false, "picker_width": 500.0, "later": 1
        })
    );
    // The counts have the key by right.
    let (_, folder) = read(r#"{"reactions": {"👍": 2}}"#);
    assert_eq!(on_disk(&folder), json!({"reactions": {"👍": 2}}));
}

/// The first reaction counted is written where the switch was.
#[test]
fn the_reactions_counts_leave_show_emoji_reactions_as_it_was() {
    let (_, folder) = read(r#"{"reactions": false}"#);
    store(folder.path(), "reactions", json!({"👍": 1}));
    assert!(flush(folder.path()));
    let layout = Layout::read(folder.path());
    assert_eq!(layout.prefs.reactions, Some(false));
    assert_eq!(layout.reactions.get("👍"), Some(&1));
}

/// A setting read by its old name goes back to its default for good, and
/// the reactions' counts stay.
#[test]
fn a_reset_forgets_the_old_name_too() {
    let (layout, folder) =
        read(r#"{"reactions": false, "flash_taskbar": false, "gif_picker_width": 500.0}"#);
    assert_eq!(layout.prefs.reactions, Some(false));
    assert_eq!(layout.prefs.taskbar_flashing, Some(false));
    assert_eq!(layout.picker_width, Some(500.0));
    for key in ["show_reactions", "taskbar_flashing", "picker_width"] {
        forget(folder.path(), key);
    }
    assert_eq!(on_disk(&folder), json!({}));
    let layout = Layout::read(folder.path());
    assert_eq!(layout.prefs.reactions, None);
    assert_eq!(layout.prefs.taskbar_flashing, None);
    assert_eq!(layout.picker_width, None);

    let (_, folder) = read(r#"{"reactions": false}"#);
    store(folder.path(), "reactions", json!({"👍": 1}));
    forget(folder.path(), "show_reactions");
    assert_eq!(on_disk(&folder), json!({"reactions": {"👍": 1}}));
    assert_eq!(Layout::read(folder.path()).prefs.reactions, None);
}
