//! Stalking, as Stalker's own tests and its settings say: who tells and
//! what logs, each switch honoured, those not stalked left out, and the
//! log files sealed, read back and exported as Stalker's `native.ts` writes
//! them.

use serde_json::json;

use super::*;

const SETTLED: u64 = 1_000_000;

/// Settings stalking "1", Stalker's defaults otherwise.
fn stalking(changes: &[(Switch, bool)]) -> Settings {
    let mut settings = Settings {
        targets: vec!["1".into()],
        ..Settings::default()
    };
    for (switch, on) in changes {
        settings.set(*switch, *on);
    }
    settings
}

/// The window looked each second whether there were any.
#[test]
fn a_notice_wakes_the_window_that_waits_for_it() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    runtime.block_on(async {
        push_notice(Notice {
            user: "1".into(),
            name: "one".into(),
            words: "wakes".into(),
            room: None,
        });
        // Kept for one that wasn't waiting yet.
        tokio::time::timeout(std::time::Duration::from_secs(5), notices_come())
            .await
            .expect("woken");
    });
    assert!(take_notices().iter().any(|notice| notice.words == "wakes"));
}

/// An engine connected long enough for presences to tell.
fn settled() -> Engine {
    let mut engine = Engine::default();
    engine.connected(true, 0);
    engine
}

fn presence(user: &str, status: &str) -> Value {
    json!({"user": {"id": user}, "status": status, "activities": []})
}

fn words(out: &Out) -> Vec<&str> {
    out.notices
        .iter()
        .map(|notice| notice.words.as_str())
        .collect()
}

fn actions(out: &Out) -> Vec<&str> {
    out.logs.iter().map(|entry| entry.action.as_str()).collect()
}

#[test]
fn stalker_s_defaults_and_targets() {
    let settings = Settings::default();
    let on: Vec<&str> = Switch::ALL
        .iter()
        .filter(|switch| settings.get(**switch))
        .map(|switch| switch.key())
        .collect();
    assert_eq!(
        on,
        [
            "stalkContext",
            "notifyCallJoin",
            "notifyCallLeave",
            "notifyOffline",
            "notifyOnline",
            "notifyDnd",
            "notifyGoOnline",
            "logMessagePreview",
            "logActivities",
            "logCustomStatus",
            "logClientStatus",
            "logVoiceStateChanges",
        ],
        "idle, logging, messages and activity notices are off"
    );
    assert_eq!(parse_targets("1234, 5678,1234 x 9"), ["1234", "5678", "9"]);
    assert!(parse_targets("").is_empty());
}

#[test]
fn status_changes_notify_as_each_switch_says() {
    let settings = stalking(&[]);
    let mut engine = settled();
    // Seen online, then idle: idle is off by default.
    let out = engine.presence(&settings, "1", "ann", &presence("1", "online"), SETTLED);
    assert_eq!(
        words(&out),
        ["ann is now online"],
        "came online: no presence known after settling is offline"
    );
    let out = engine.presence(&settings, "1", "ann", &presence("1", "idle"), SETTLED);
    assert!(out.notices.is_empty(), "notifyIdle is off");
    let out = engine.presence(&settings, "1", "ann", &presence("1", "dnd"), SETTLED);
    assert_eq!(words(&out), ["ann is now in dnd"]);
    let out = engine.presence(&settings, "1", "ann", &presence("1", "dnd"), SETTLED);
    assert!(out.notices.is_empty(), "no change");
    let out = engine.presence(&settings, "1", "ann", &presence("1", "invisible"), SETTLED);
    assert_eq!(
        words(&out),
        ["ann is now offline"],
        "invisible shows offline"
    );
    assert!(out.logs.is_empty(), "logging is off by default");

    // Each switch alone.
    let quiet = stalking(&[
        (Switch::NotifyOnline, false),
        (Switch::NotifyOffline, false),
        (Switch::NotifyDnd, false),
        (Switch::NotifyGoOnline, false),
        (Switch::NotifyIdle, true),
    ]);
    let mut engine = settled();
    let out = engine.presence(&quiet, "1", "ann", &presence("1", "online"), SETTLED);
    assert!(
        out.notices.is_empty(),
        "notifyOnline and notifyGoOnline off"
    );
    let out = engine.presence(&quiet, "1", "ann", &presence("1", "idle"), SETTLED);
    assert_eq!(words(&out), ["ann is now idle"]);
    let out = engine.presence(&quiet, "1", "ann", &presence("1", "offline"), SETTLED);
    assert!(out.notices.is_empty(), "notifyOffline off");
    // Logging onto Discord tells whatever the four say.
    let back = stalking(&[(Switch::NotifyOnline, false), (Switch::NotifyDnd, false)]);
    let out = engine.presence(&back, "1", "ann", &presence("1", "dnd"), SETTLED);
    assert_eq!(words(&out), ["ann is now in dnd"], "notifyGoOnline");
}

#[test]
fn those_not_stalked_and_the_first_presences_tell_nothing() {
    let settings = stalking(&[(Switch::EnableLogging, true)]);
    let mut engine = Engine::default();
    // Before Discord settles, a presence only notes it.
    engine.connected(true, 0);
    let out = engine.presence(&settings, "1", "ann", &presence("1", "online"), 10);
    assert_eq!(out, Out::default());
    let out = engine.presence(&settings, "1", "ann", &presence("1", "idle"), 20);
    assert_eq!(actions(&out), ["status_change"], "known: it logs");
    // Someone else, ever.
    let out = engine.presence(&settings, "2", "bob", &presence("2", "online"), SETTLED);
    assert_eq!(out, Out::default());
    let message = json!({"author": {"id": "2", "username": "bob"}, "content": "hi"});
    let all = stalking(&[(Switch::EnableLogging, true), (Switch::LogMessages, true)]);
    assert_eq!(
        engine.message(&all, &message, (None, None), SETTLED),
        Out::default()
    );
    // Someone known online as they're chosen: their next presence notes.
    let mut engine = settled();
    engine.known_online("1");
    let out = engine.presence(&settings, "1", "ann", &presence("1", "online"), SETTLED);
    assert_eq!(out, Out::default());
}

#[test]
fn activities_custom_status_and_devices_log_and_notify_as_switched() {
    let mut engine = settled();
    let logging = stalking(&[(Switch::EnableLogging, true)]);
    let playing = json!({
        "user": {"id": "1"}, "status": "online",
        "client_status": {"mobile": "online", "desktop": "idle"},
        "activities": [
            {"type": 4, "name": "Custom Status", "state": "brb", "emoji": {"name": "☕"}},
            {"type": 0, "name": "Chess", "details": "Ranked", "application_id": "42"},
        ]
    });
    engine.presence(&logging, "1", "ann", &presence("1", "online"), SETTLED);
    let out = engine.presence(&logging, "1", "ann", &playing, SETTLED);
    assert_eq!(
        actions(&out),
        [
            "activity_start",
            "custom_status_change",
            "client_status_change"
        ]
    );
    assert_eq!(out.logs[0].details, "Started playing Chess: Ranked.");
    assert_eq!(out.logs[0].metadata["applicationId"], "42");
    assert_eq!(
        out.logs[1].details,
        "Custom status changed from empty to ☕ brb."
    );
    assert_eq!(
        out.logs[2].details,
        "Client status changed from offline to desktop:idle, mobile:online."
    );
    assert!(out.notices.is_empty(), "notifyActivities is off");

    let mut changed = playing.clone();
    changed["activities"][1]["details"] = json!("Casual");
    changed["activities"][0]["state"] = json!("back");
    let out = engine.presence(&logging, "1", "ann", &changed, SETTLED);
    assert_eq!(actions(&out), ["activity_update", "custom_status_change"]);
    assert_eq!(
        out.logs[0].details,
        "Changed activity from playing Chess: Ranked to playing Chess: Casual."
    );
    let out = engine.presence(&logging, "1", "ann", &presence("1", "online"), SETTLED);
    assert_eq!(
        actions(&out),
        [
            "activity_stop",
            "custom_status_change",
            "client_status_change"
        ]
    );
    assert_eq!(out.logs[1].details, "Cleared custom status: ☕ back.");

    // Off one by one: nothing of each.
    let quiet = stalking(&[
        (Switch::EnableLogging, true),
        (Switch::LogActivities, false),
        (Switch::LogCustomStatus, false),
        (Switch::LogClientStatus, false),
        (Switch::NotifyActivities, true),
    ]);
    let out = engine.presence(&quiet, "1", "ann", &playing, SETTLED);
    assert!(out.logs.is_empty());
    assert_eq!(words(&out), ["ann started playing Chess: Ranked"]);
}

fn lounge(others: &[(&str, &str)]) -> Voice {
    Voice {
        channel_id: "12".into(),
        room: "discord:10:12".into(),
        channel: "Lounge".into(),
        guild: Some("Test".into()),
        guild_id: Some("10".into()),
        others: others
            .iter()
            .map(|(id, name)| ((*id).to_owned(), (*name).to_owned()))
            .collect(),
        ..Voice::default()
    }
}

fn in_voice(voice: Option<Voice>) -> HashMap<String, Voice> {
    voice
        .into_iter()
        .map(|voice| ("1".to_owned(), voice))
        .collect()
}

#[test]
fn voice_joins_and_leaves_notify_as_switched_and_states_log() {
    let names = |user: &str| format!("user{user}");
    let settings = stalking(&[(Switch::EnableLogging, true)]);
    let mut engine = settled();
    // The first snapshot notes where they are.
    assert_eq!(
        engine.voice(&settings, in_voice(None), &names, 1),
        Out::default()
    );
    let out = engine.voice(
        &settings,
        in_voice(Some(lounge(&[("5", "eve")]))),
        &names,
        2,
    );
    assert_eq!(words(&out), ["user1 joined VC: Lounge from Test"]);
    assert_eq!(out.notices[0].room.as_deref(), Some("discord:10:12"));
    assert_eq!(actions(&out), ["voice_join"]);
    assert_eq!(
        out.logs[0].details,
        "Joined voice channel: Lounge from Test. People in voice: @eve | 5."
    );
    assert_eq!(out.logs[0].channel_name.as_deref(), Some("Lounge"));
    assert_eq!(out.logs[0].guild_name.as_deref(), Some("Test"));
    // Someone else coming tells nothing; muting and a camera log.
    let out = engine.voice(&settings, in_voice(Some(lounge(&[]))), &names, 3);
    assert_eq!(out, Out::default());
    let mut muted = lounge(&[]);
    muted.self_mute = true;
    muted.self_video = true;
    let out = engine.voice(&settings, in_voice(Some(muted.clone())), &names, 4);
    assert!(out.notices.is_empty());
    assert_eq!(
        out.logs[0].details,
        "Voice state changed in Lounge from Test: Muted, Enabled video. People in voice: No one else."
    );
    // Moving tells as joining; leaving tells.
    let den = Voice {
        channel_id: "13".into(),
        channel: "Den".into(),
        ..muted.clone()
    };
    let out = engine.voice(&settings, in_voice(Some(den)), &names, 5);
    assert_eq!(words(&out), ["user1 joined VC: Den from Test"]);
    assert_eq!(
        out.logs[0].details,
        "Moved from Lounge from Test to Den from Test. People in voice: No one else."
    );
    let out = engine.voice(&settings, in_voice(None), &names, 6);
    assert_eq!(words(&out), ["user1 left VC: Den from Test"]);
    assert_eq!(actions(&out), ["voice_leave"]);

    // Each switch alone.
    let quiet = stalking(&[
        (Switch::NotifyCallJoin, false),
        (Switch::LogVoiceStateChanges, false),
        (Switch::EnableLogging, true),
    ]);
    let out = engine.voice(&quiet, in_voice(Some(lounge(&[]))), &names, 7);
    assert!(out.notices.is_empty(), "notifyCallJoin off");
    assert_eq!(actions(&out), ["voice_join"]);
    let out = engine.voice(&quiet, in_voice(Some(muted)), &names, 8);
    assert_eq!(out, Out::default(), "logVoiceStateChanges off");
    let no_leave = stalking(&[(Switch::NotifyCallLeave, false)]);
    let out = engine.voice(&no_leave, in_voice(None), &names, 9);
    assert_eq!(out, Out::default(), "notifyCallLeave off, logging off");
    // Someone not stalked, in voice, is nothing.
    let other: HashMap<String, Voice> = HashMap::from([("2".to_owned(), lounge(&[]))]);
    assert_eq!(engine.voice(&settings, other, &names, 10), Out::default());
}

#[test]
fn someone_added_while_in_voice_did_not_just_join() {
    let names = |user: &str| format!("user{user}");
    let settings = stalking(&[(Switch::EnableLogging, true)]);
    let mut engine = settled();
    // Stalking someone else first: "1" was in voice before being added.
    engine.voice(&stalking(&[]), HashMap::new(), &names, 1);
    engine.already_in_voice(in_voice(Some(lounge(&[]))));
    assert_eq!(
        engine.voice(&settings, in_voice(Some(lounge(&[]))), &names, 2),
        Out::default()
    );
    let out = engine.voice(&settings, in_voice(None), &names, 3);
    assert_eq!(words(&out), ["user1 left VC: Lounge from Test"]);
}

#[test]
fn messages_log_only_while_logged_with_or_without_their_preview() {
    let engine = Engine::default();
    let long = "x".repeat(150);
    let message = json!({
        "id": "77", "channel_id": "11", "guild_id": "10",
        "author": {"id": "1", "username": "ann"}, "content": long,
    });
    let place = || (Some("general".to_owned()), Some("Test".to_owned()));
    assert_eq!(
        engine.message(&stalking(&[]), &message, place(), 1),
        Out::default(),
        "logging off"
    );
    assert_eq!(
        engine.message(
            &stalking(&[(Switch::EnableLogging, true)]),
            &message,
            place(),
            1
        ),
        Out::default(),
        "logMessages off"
    );
    let logged = stalking(&[(Switch::EnableLogging, true), (Switch::LogMessages, true)]);
    let out = engine.message(&logged, &message, place(), 1);
    assert_eq!(
        out.logs[0].details,
        format!("Sent message: {}...", "x".repeat(100))
    );
    assert_eq!(out.logs[0].channel_name.as_deref(), Some("general"));
    assert_eq!(out.logs[0].metadata["messageId"], "77");
    assert_eq!(out.logs[0].metadata["hasContent"], true);
    let hidden = stalking(&[
        (Switch::EnableLogging, true),
        (Switch::LogMessages, true),
        (Switch::LogMessagePreview, false),
    ]);
    let out = engine.message(&hidden, &message, place(), 1);
    assert_eq!(out.logs[0].details, "Sent a message.");
    assert!(out.notices.is_empty());
}

/// A key of the tests' own.
fn key(byte: u8) -> LogKey {
    LogKey::from([byte; 32])
}

/// An entry of the person "1" at `at`.
fn entry(at: u64, details: &str) -> Entry {
    let mut entry = Entry::new(at, "1", "a/n:n", "status_change", details.to_owned());
    entry.metadata.insert("guildId".into(), Value::Null);
    entry
}

/// 2025-12-06T05:46:40Z.
const DAY: u64 = 1_765_000_000_000;

fn details(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.details.as_str()).collect()
}

#[test]
fn logs_are_sealed_a_day_in_each_target_s_folder() {
    let folder = tempfile::tempdir().unwrap();
    append(folder.path(), &key(1), &entry(DAY, "one")).unwrap();
    append(folder.path(), &key(1), &entry(DAY + 1, "two")).unwrap();
    let file = folder
        .path()
        .join("@a_n_n_1")
        .join("stalker-log-2025-12-06.sealed");
    let written = std::fs::read(&file).unwrap();
    for words in ["userId", "status_change", "guildId"] {
        assert!(
            !written
                .windows(words.len())
                .any(|window| window == words.as_bytes()),
            "{words} in the clear"
        );
    }
    let read = read_logs(folder.path(), Some(&key(1)), 10);
    assert_eq!(details(&read), ["two", "one"]);
    assert_eq!(read[1], entry(DAY, "one"));
    assert!(read.iter().all(|entry| entry.matches("a/n")));
    // Without their key none reads, and they stay.
    assert!(read_logs(folder.path(), None, 10).is_empty());
    assert!(read_logs(folder.path(), Some(&key(2)), 10).is_empty());
    assert_eq!(std::fs::read(&file).unwrap(), written);
    // An entry cut short takes no other with it.
    std::fs::write(&file, &written[..written.len() - 3]).unwrap();
    append(folder.path(), &key(1), &entry(DAY + 2, "three")).unwrap();
    let read = read_logs(folder.path(), Some(&key(1)), 10);
    assert_eq!(details(&read), ["three", "one"]);
    assert_eq!(sanitize("a\\b?c*d|e<f>g:h\"i'j"), "a_b_c_d_e_f_g_h_i_j");
}

#[test]
fn plain_logs_are_read_then_sealed_with_nothing_lost() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("9");
    let target = folder.join("@a_n_n_1");
    std::fs::create_dir_all(&target).unwrap();
    let plain = target.join("stalker-log-2025-12-06.json");
    let text = serde_json::to_string(&[entry(DAY, "one"), entry(DAY + 1, "two")]).unwrap();
    std::fs::write(&plain, &text).unwrap();
    // One that isn't a log stays as it is.
    let nonsense = target.join("stalker-log-2025-12-05.json");
    std::fs::write(&nonsense, "nonsense").unwrap();
    assert_eq!(details(&read_logs(&folder, None, 10)), ["two", "one"]);

    append(&folder, &key(1), &entry(DAY + 2, "three")).unwrap();
    assert_eq!(seal_plain_logs(root.path(), &key(1)), 1);
    assert!(!plain.exists());
    assert_eq!(std::fs::read_to_string(&nonsense).unwrap(), "nonsense");
    let all = ["three", "two", "one"];
    assert_eq!(details(&read_logs(&folder, Some(&key(1)), 10)), all);

    // Closed before the plain one went: nothing shows twice.
    std::fs::write(&plain, &text).unwrap();
    assert_eq!(details(&read_logs(&folder, Some(&key(1)), 10)), all);
    assert_eq!(seal_plain_logs(root.path(), &key(1)), 1);
    assert_eq!(details(&read_logs(&folder, Some(&key(1)), 10)), all);
}

#[test]
fn an_export_is_a_plain_json_array_of_every_entry() {
    let folder = tempfile::tempdir().unwrap();
    let logs = folder.path().join("9");
    let day = 24 * 60 * 60 * 1000;
    append(&logs, &key(1), &entry(DAY + day, "three")).unwrap();
    append(&logs, &key(1), &entry(DAY, "one")).unwrap();
    append(&logs, &key(1), &entry(DAY + 1, "two")).unwrap();
    let to = folder.path().join("out.json");
    let done = export(&logs, Some(&key(1)), &to).unwrap();
    assert_eq!((done.entries, done.missed), (3, 0));
    let text = std::fs::read_to_string(&to).unwrap();
    let written: Vec<Value> = serde_json::from_str(&text).unwrap();
    assert_eq!(written[0]["userId"], "1");
    assert_eq!(written[0]["timestamp"], "2025-12-06T05:46:40.000Z");
    assert!(written[0].get("channelName").is_none());
    let read: Vec<Entry> = serde_json::from_str(&text).unwrap();
    assert_eq!(details(&read), ["one", "two", "three"]);
    // What couldn't be read is told of, and an empty one is an array still.
    let done = export(&logs, None, &to).unwrap();
    assert_eq!((done.entries, done.missed), (0, 2));
    let none: Vec<Value> = serde_json::from_slice(&std::fs::read(&to).unwrap()).unwrap();
    assert!(none.is_empty());
}
