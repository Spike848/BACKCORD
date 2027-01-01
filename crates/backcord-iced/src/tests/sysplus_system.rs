//! Safe Mode, the culprit finder and Keep Awake in Calls
//! (`sysplus_safe.rs`, `sysplus_awake.rs`).

use backcord_core::sysplus_safe::Culprit;

use super::{interact, preview, shows, start};
use crate::{
    app::{App, Message},
    settings::{Event, Extra, Pref, Section},
    sysplus_safe::{self, Event as Safe},
};

fn open(app: &mut App, section: Section) {
    app.shell.frame.height = 2400.0;
    crate::window_bar::fit_window(app);
    let _ = app.update(Message::Settings(Event::Open(section)));
}

fn stored(folder: &tempfile::TempDir) -> serde_json::Value {
    crate::layout::flush(folder.path());
    std::fs::read(folder.path().join("layout.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// The plugin cards on, by name.
fn on(app: &App) -> Vec<String> {
    crate::settings::plugin_switches(app.ctx())
        .into_iter()
        .filter(|switch| switch.on)
        .map(|switch| switch.name)
        .collect()
}

fn set(app: &mut App, pref: Pref) {
    let _ = app.settings_apply(Event::Pref(pref));
}

fn safe(app: &mut App, event: Safe) {
    let _ = app.update(Message::SysplusSafe(event));
}

/// Safe Mode turns every card off for the run and says so; the file keeps
/// the switches it turned off as they were, whatever is done to them
/// meanwhile, while any other setting is kept as ever.
#[test]
fn safe_mode_turns_every_plugin_off_and_keeps_none_of_it() {
    let (mut app, folder) = preview();
    set(&mut app, Pref::SendQueue(true));
    set(&mut app, Pref::UniversalVolume(true));
    app.themes.choose(folder.path(), "sakura");
    let before = on(&app);
    assert!(before.len() > 2, "some start on: {before:?}");
    assert_eq!(stored(&folder)["send_queue"], true);
    let kept = stored(&folder);

    let _ = sysplus_safe::enter(&mut app);
    assert!(app.sysplus.safe);
    assert_eq!(on(&app), Vec::<String>::new(), "every card is off");
    assert_eq!(app.layout.prefs.send_queue, Some(false));
    assert_eq!(app.sysplus.masked.len(), before.len());
    assert_eq!(stored(&folder), kept, "nothing of it is written");
    assert!(shows(&app, sysplus_safe::SAFE));
    assert!(shows(&app, "Exit Safe Mode"));
    assert_ne!(app.themes.chosen_id(), "sakura", "the default theme shows");
    assert_eq!(stored(&folder)["theme"], "sakura", "the chosen one is kept");

    // The switch of a plugin it turned off works for the run, and the
    // file still has it on.
    set(&mut app, Pref::SendQueue(true));
    assert_eq!(app.layout.prefs.send_queue, Some(true));
    set(&mut app, Pref::SendQueue(false));
    assert_eq!(stored(&folder), kept);
    // Anything else is kept as ever.
    set(&mut app, Pref::StereoGuard(true));
    set(&mut app, Pref::SysplusAwakeDisplay(false));
    assert_eq!(stored(&folder)["stereo_guard"], true);
    assert_eq!(stored(&folder)["sysplus_awake_display"], false);
    assert_eq!(stored(&folder)["send_queue"], true);
    assert_eq!(stored(&folder)["universal_volume"], true);

    // Plugins says so, with the way out.
    open(&mut app, Section::Extras);
    assert!(shows(&app, "Restart in Safe Mode") || shows(&app, "Exit Safe Mode"));
    assert!(shows(
        &app,
        "Safe Mode turned your plugins off for this run only: they're on again at the next usual start, whatever their switches say now."
    ));
    // The next start, a usual one, has them as they were.
    drop(app);
    let app = start(&folder, true);
    assert!(on(&app).contains(&"Send Queue".to_owned()));
    assert!(on(&app).contains(&"Universal Volume".to_owned()));
}

/// The culprit finder turns half of the plugins on off, halves again with
/// each answer, names the one left and turns only it off; the others are
/// as they were, and its file is gone.
#[test]
fn the_culprit_finder_narrows_down_to_one_plugin_and_turns_it_off() {
    let (mut app, folder) = preview();
    set(&mut app, Pref::SendQueue(true));
    set(&mut app, Pref::UniversalVolume(true));
    set(&mut app, Pref::StereoGuard(true));
    let before = on(&app);
    let guilty = "Universal Volume".to_owned();

    open(&mut app, Section::Extras);
    interact(&mut app, |ui| {
        ui.click("Find the culprit").expect("the button");
    });
    let _ = app.update(Message::Settings(Event::Close));
    let search = app.sysplus.culprit.clone().expect("a search");
    assert_eq!(search.original.len(), before.len());
    assert_eq!(on(&app).len(), before.len() - search.off.len(), "half off");
    assert_eq!(
        Culprit::read(folder.path()),
        Some(search),
        "kept for a restart"
    );
    assert!(shows(&app, "Yes, it still happens"));

    let mut asked = 0;
    while app.sysplus.culprit.as_ref().is_some_and(Culprit::asking) {
        // The problem is there while the guilty one is on.
        let still = on(&app).contains(&guilty);
        safe(&mut app, Safe::Answer(still));
        asked += 1;
        assert!(asked < 20, "the search ends");
    }
    assert_eq!(app.sysplus.found_name, guilty);
    assert!(shows(&app, "The culprit is Universal Volume."));
    interact(&mut app, |ui| {
        ui.click("Turn it off").expect("the button");
    });
    assert!(app.sysplus.culprit.is_none());
    assert_eq!(Culprit::read(folder.path()), None);
    let after: Vec<String> = before.into_iter().filter(|name| *name != guilty).collect();
    assert_eq!(on(&app), after, "only the culprit is off");
    assert_eq!(stored(&folder)["universal_volume"], false);
    assert_eq!(stored(&folder)["send_queue"], true);
}

/// A restart in the middle goes on where the search was; cancelling puts
/// every plugin back; and a problem no plugin makes ends with all on.
#[test]
fn the_culprit_finder_survives_a_restart_and_restores_on_cancel() {
    let (mut app, folder) = preview();
    set(&mut app, Pref::SendQueue(true));
    set(&mut app, Pref::StereoGuard(true));
    let before = on(&app);
    safe(&mut app, Safe::FindCulprit);
    safe(&mut app, Safe::Answer(true));
    let search = app.sysplus.culprit.clone().expect("a search");
    let half = on(&app);
    assert!(half.len() < before.len());
    crate::layout::flush(folder.path());
    drop(app);

    let mut app = start(&folder, true);
    assert_eq!(on(&app), half, "off in the settings, so still off");
    let _ = sysplus_safe::boot(&mut app);
    assert_eq!(app.sysplus.culprit, Some(search));
    assert_eq!(on(&app), half);
    assert!(shows(&app, "No, it's gone"));
    interact(&mut app, |ui| {
        ui.click("Cancel").expect("the button");
    });
    assert_eq!(on(&app), before, "as they were");
    assert_eq!(Culprit::read(folder.path()), None);
    assert!(!shows(&app, "No, it's gone"));

    // It still happens whatever is off: no plugin makes it.
    safe(&mut app, Safe::FindCulprit);
    let mut asked = 0;
    while app.sysplus.culprit.as_ref().is_some_and(Culprit::asking) {
        safe(&mut app, Safe::Answer(true));
        asked += 1;
        assert!(asked < 20, "the search ends");
    }
    assert!(shows(&app, sysplus_safe::CLEARED));
    assert_eq!(on(&app), before, "all on again");
    interact(&mut app, |ui| {
        ui.click("Done").expect("the button");
    });
    assert!(app.sysplus.culprit.is_none());
    assert_eq!(on(&app), before);
}

/// Asked for in Safe Mode, the search is kept for the next start, which
/// turns the first half off.
#[test]
fn the_culprit_finder_asked_in_safe_mode_starts_at_the_next_start() {
    let (mut app, folder) = preview();
    set(&mut app, Pref::SendQueue(true));
    let before = on(&app);
    let kept = stored(&folder);
    let _ = sysplus_safe::enter(&mut app);
    safe(&mut app, Safe::FindCulprit);
    let search = Culprit::read(folder.path()).expect("kept for the next start");
    assert!(!search.applied);
    assert_eq!(search.original.len(), before.len());
    assert_eq!(stored(&folder), kept, "nothing turned off yet");
    drop(app);

    let mut app = start(&folder, true);
    assert_eq!(on(&app), before);
    let _ = sysplus_safe::boot(&mut app);
    assert_eq!(on(&app).len(), before.len() - search.off.len());
    assert!(Culprit::read(folder.path()).is_some_and(|search| search.applied));
    safe(&mut app, Safe::Cancel);
    assert_eq!(on(&app), before);
}

/// Safe Mode works off Plugins' cards, so it covers the plugins of the
/// other families too, each with a key of its own for the culprit finder.
#[test]
fn safe_mode_turns_off_the_newer_plugins_too() {
    const NEWER: [&str; 33] = [
        "Secret Guard",
        "Undo Send",
        "Confirm Mass Mentions",
        "Bot Accounts",
        "Keep Awake in Calls",
        "Status Alerts",
        "Local Edits",
        "Emoji Packs",
        "Twitch Emotes",
        "Pop Out Chat",
        // One of each of the "mp" families.
        "Animated Messages",
        "Auto-Save Files",
        "Confetti",
        "Call Sleep Timer",
        "Mass Mention Shield",
        "Discord Status",
        // And of the "mq" families.
        "Upload Details",
        "JSON Tree",
        "Reply with Quote",
        "DM by User ID",
        "Regex Tester",
        "Soundboard Log",
        "Stream Crop",
        "Channel Statistics",
        "Soften Messages",
        "High Contrast Focus",
        "Startup Integrity Check",
        // And of the "mr" families.
        "Page Preview",
        "Voice Relay",
        "Idle Games",
        "Bot Manager",
        "Developer Portal",
        "IRC Bridge",
    ];
    let (mut app, _folder) = preview();
    for name in NEWER {
        let card = crate::settings::plugin_switches(app.ctx())
            .into_iter()
            .find(|switch| switch.name == name)
            .unwrap_or_else(|| panic!("{name}'s card"));
        if !card.on {
            set(&mut app, card.flip);
        }
    }
    let before = on(&app);
    for name in NEWER {
        assert!(before.contains(&name.to_owned()), "{name} is on");
    }
    let keys: Vec<String> = crate::settings::plugin_switches(app.ctx())
        .iter()
        .map(|switch| sysplus_safe::key(&switch.flip))
        .collect();
    let mut unique = keys.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), keys.len(), "each card has its own key");

    let _ = sysplus_safe::enter(&mut app);
    assert_eq!(on(&app), Vec::<String>::new(), "every card is off");
    let prefs = &app.layout.prefs;
    assert!(crate::settings::sendguard_settings::secret_guard(prefs).is_none());
    assert!(crate::settings::sendguard_settings::undo_send(prefs).is_none());
    assert!(crate::settings::sendguard_settings::confirm_mentions(prefs).is_none());
    assert!(!crate::chatwin::on(prefs));
    assert!(!crate::settings::localedit::edits_on(prefs));
    assert_eq!(prefs.status_alerts, Some(false));
    assert_eq!(crate::sysplus_awake::wanted(prefs, true), None);
    assert_ne!(
        prefs
            .tweaks
            .get(backcord_core::tweaks::Tweak::BotAccounts.key()),
        Some(&true)
    );
    assert_eq!(crate::emojiplus::chosen(prefs), None);
    for (family, key) in [
        (&prefs.mp1_on, "animated_messages"),
        (&prefs.mp2_on, "autosave_files"),
        (&prefs.mp3_on, "confetti"),
        (&prefs.mp4_on, "call_sleep_timer"),
        (&prefs.mp5_on, "mention_shield"),
        (&prefs.mp6_on, "discord_status"),
        (&prefs.mq1_on, "upload_details"),
        (&prefs.mq2_on, "json_tree"),
        (&prefs.mq3_on, "reply_quote"),
        (&prefs.mq4_on, "dm_by_id"),
        (&prefs.mq5_on, "regex_tester"),
        (&prefs.mq6_on, "soundboard_log"),
        (&prefs.mq7_on, "stream_crop"),
        (&prefs.mq8b_on, "channel_stats"),
        (&prefs.mq9_on, "soften"),
        (&prefs.mq10_on, "focus_ring"),
        (&prefs.mq11_on, "startup_integrity"),
        (&prefs.mr2_on, "page_preview"),
        (&prefs.mr1_on, "voice_relay"),
        (&prefs.mr3_on, "idle_games"),
        (&prefs.mr5_on, "bot_manager"),
        (&prefs.mr5_on, "dev_portal"),
        (&prefs.mr4_on, "irc_bridge"),
    ] {
        assert_ne!(family.get(key), Some(&true), "{key} is off");
    }
}

/// Keep Awake in Calls is a card in Voice and calls, off as it starts;
/// its gear has the display's switch, and both are kept. It asks for the
/// system only in a call, with the display unless that's off.
#[test]
fn keep_awake_in_calls_starts_off_and_keeps_its_settings() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::PluginSearch(
        "Keep Awake in Calls".into(),
    )));
    assert!(shows(&app, "Keep Awake in Calls"));
    assert_eq!(app.layout.prefs.sysplus_keep_awake, None);
    assert_eq!(
        crate::settings::PluginGroup::of(&Pref::SysplusKeepAwake(true)),
        Some(crate::settings::PluginGroup::Voice)
    );
    // On until turned off: wanted in a call.
    assert!(crate::sysplus_awake::wanted(&app.layout.prefs, true).is_some());
    set(&mut app, Pref::SysplusKeepAwake(false));
    assert_eq!(crate::sysplus_awake::wanted(&app.layout.prefs, true), None);

    set(&mut app, Pref::SysplusKeepAwake(true));
    assert_eq!(stored(&folder)["sysplus_keep_awake"], true);
    assert_eq!(
        crate::sysplus_awake::wanted(&app.layout.prefs, true),
        Some(true),
        "the display too, unless turned off"
    );
    assert_eq!(
        crate::sysplus_awake::wanted(&app.layout.prefs, false),
        None,
        "only in a call"
    );
    assert_eq!(app.sysplus.awake, None, "no call is on");

    let _ = app.update(Message::Settings(Event::Extra(Some(
        Extra::SysplusKeepAwake,
    ))));
    interact(&mut app, |ui| {
        ui.click("Also keep the display on").expect("the switch");
    });
    assert_eq!(app.layout.prefs.sysplus_awake_display, Some(false));
    assert_eq!(stored(&folder)["sysplus_awake_display"], false);
    assert_eq!(
        crate::sysplus_awake::wanted(&app.layout.prefs, true),
        Some(false)
    );
}

/// A search from Safe Mode, with another under way, starts from what was on
/// before that one: what it had turned off comes back too.
#[test]
fn a_search_asked_in_safe_mode_takes_over_the_one_under_way() {
    let (mut app, folder) = preview();
    set(&mut app, Pref::SendQueue(true));
    set(&mut app, Pref::StereoGuard(true));
    let before = on(&app);
    safe(&mut app, Safe::FindCulprit);
    assert!(on(&app).len() < before.len());
    crate::layout::flush(folder.path());
    drop(app);

    let mut app = start(&folder, true);
    let _ = sysplus_safe::enter(&mut app);
    safe(&mut app, Safe::FindCulprit);
    drop(app);

    let mut app = start(&folder, true);
    let _ = sysplus_safe::boot(&mut app);
    safe(&mut app, Safe::Cancel);
    assert_eq!(on(&app), before);
}

/// Emulate Platforms turned off and on again is on the platform chosen.
#[test]
fn emulate_platforms_comes_back_on_the_platform_chosen() {
    let (mut app, folder) = preview();
    set(&mut app, Pref::EmulatePlatforms(true));
    let own = app.layout.prefs.emulated_platform;
    let other = if own == Some(1) { 2 } else { 1 };
    set(&mut app, Pref::EmulatedPlatform(other));
    set(&mut app, Pref::EmulatePlatforms(false));
    assert_eq!(app.layout.prefs.emulated_platform, Some(0));
    crate::layout::flush(folder.path());
    drop(app);
    let mut app = start(&folder, true);
    set(&mut app, Pref::EmulatePlatforms(true));
    assert_eq!(app.layout.prefs.emulated_platform, Some(other));
    set(&mut app, Pref::EmulatePlatforms(false));
}
