//! Every plugin card switched on and off again, as its switch does, and
//! what the window wakes for at rest with every one off and every one on:
//! the ticks of its timers (subscriptions) and the redraws its widgets ask
//! for.

use std::{
    collections::BTreeMap,
    hash::Hasher as _,
    time::{Duration, Instant},
};

use iced::{
    advanced::subscription::into_recipes,
    futures::{StreamExt, stream},
    window::RedrawRequest,
};
use iced_runtime::user_interface::{self, UserInterface};

use super::{preview, start};
use crate::{
    app::{App, Message},
    settings::{Event, Pref},
    sysplus_safe,
};

/// Plugin from URL turned off let its download finish, and held it.
#[test]
fn plugin_from_url_turned_off_lets_its_download_go() {
    use crate::settings::tool_plugins::{Job, Setting, Tool};
    let (mut app, _folder) = preview();
    let on = |on| Event::Pref(Pref::Tools(Setting::On(Tool::PluginInstaller, on)));
    // As the card's switch does, Settings being closed here.
    let _ = app.settings_apply(on(true));
    let address = "https://example.com/plugin.zip".to_owned();
    app.layout
        .prefs
        .tools_text
        .insert("~plugin_url".into(), address.clone());
    // The download itself is the task, which nothing here runs.
    let _ = app.update(Message::ToolJob(Job::FetchPlugin));
    assert!(app.layout.prefs.tools_text.contains_key("~plugin_fetching"));
    let _ = app.settings_apply(on(false));
    let _ = app.update(Message::ToolJob(Job::PluginFetched(
        address,
        Err("too late".into()),
    )));
    let kept = &app.layout.prefs.tools_text;
    assert!(!kept.keys().any(|key| key.starts_with("~plugin_")));
}

/// A plugin card's switch: its name, whether it's on, and what flips it.
struct Switch {
    name: String,
    on: bool,
    flip: Pref,
}

/// The plugin cards' switches, by the key Safe Mode knows them by.
fn switches(app: &App) -> BTreeMap<String, Switch> {
    crate::settings::plugin_switches(app.ctx())
        .into_iter()
        .map(|switch| {
            (
                sysplus_safe::key(&switch.flip),
                Switch {
                    name: switch.name,
                    on: switch.on,
                    flip: switch.flip,
                },
            )
        })
        .collect()
}

/// Flips every card that isn't as `on` wants, as its switch does; a
/// second pass for a switch another one's change turned back.
fn set_all(app: &mut App, on: bool) {
    for _ in 0..3 {
        let flips: Vec<_> = switches(app)
            .into_values()
            .filter(|switch| switch.on != on)
            .map(|switch| switch.flip)
            .collect();
        if flips.is_empty() {
            return;
        }
        for flip in flips {
            let _ = app.settings_apply(Event::Pref(flip));
        }
    }
}

/// What the window wakes for, at rest.
#[derive(Debug, Default)]
struct Wakes {
    /// The subscriptions it holds, timers and listeners.
    subscriptions: usize,
    /// The ticks they gave in the window of time measured, by subscription.
    ticks: Vec<usize>,
    /// How long that was.
    window: Duration,
    /// The redraws the view asks for in a second with nothing happening.
    redraws: usize,
    /// The CPU time the whole process used meanwhile.
    cpu: Duration,
}

impl Wakes {
    fn ticks_per_second(&self) -> f64 {
        self.ticks.iter().sum::<usize>() as f64 / self.window.as_secs_f64()
    }
}

/// The window's subscriptions run for `window` of real time with no events,
/// each one's ticks counted, and what they give handed to the window as
/// iced would, so each plugin's tick runs too.
pub(super) fn ticks(app: &mut App, window: Duration) -> (Vec<usize>, Duration) {
    let recipes = into_recipes(app.subscription());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let (counts, cpu) = runtime.block_on(async {
        let streams = recipes.into_iter().enumerate().map(|(index, recipe)| {
            recipe
                .stream(stream::pending().boxed())
                .map(move |message| (index, message))
        });
        let mut all = stream::select_all(streams);
        let mut counts = BTreeMap::<usize, usize>::new();
        let end = tokio::time::Instant::now() + window;
        let before = cpu_time();
        while let Ok(Some((index, message))) = tokio::time::timeout_at(end, all.next()).await {
            *counts.entry(index).or_default() += 1;
            // As iced does: the message taken in, the view built again.
            let _ = app.update(message);
            let _ = app.view();
        }
        (counts, cpu_time().saturating_sub(before))
    });
    runtime.shutdown_background();
    (counts.into_values().collect(), cpu)
}

/// The CPU time this process has used, user and system (Linux).
fn cpu_time() -> Duration {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    // After the command's name, in brackets: user time is the 12th field
    // and system time the 13th, in clock ticks of 1/100 s.
    let fields: Vec<u64> = stat
        .rsplit_once(')')
        .map(|(_, rest)| {
            rest.split_whitespace()
                .filter_map(|field| field.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    let ticks = fields.get(11).copied().unwrap_or(0) + fields.get(12).copied().unwrap_or(0);
    Duration::from_millis(ticks * 10)
}

/// The redraws the view asks for in the second after it's drawn, with
/// nothing happening: each frame drawn when it asks for it.
fn redraws(app: &App) -> usize {
    let mut renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::Font::with_name("Fira Sans"),
            iced::Pixels(16.0),
            None,
        ),
    )
    .expect("a renderer");
    let mut ui = UserInterface::build(
        app.view(),
        app.shell.frame,
        user_interface::Cache::default(),
        &mut renderer,
    );
    let start = Instant::now();
    let mut now = start;
    let mut count: usize = 0;
    let mut messages: Vec<Message> = Vec::new();
    // The first frame starts what moves; the second's is the first counted.
    while now < start + Duration::from_secs(1) {
        let (state, _) = ui.update(
            &[iced::Event::Window(iced::window::Event::RedrawRequested(
                now,
            ))],
            iced::mouse::Cursor::Unavailable,
            &mut renderer,
            &mut iced::advanced::clipboard::Null,
            &mut messages,
        );
        let next = match state {
            user_interface::State::Updated { redraw_request, .. } => redraw_request,
            user_interface::State::Outdated => RedrawRequest::NextFrame,
        };
        now = match next {
            RedrawRequest::Wait => break,
            RedrawRequest::NextFrame => now + Duration::from_millis(16),
            RedrawRequest::At(at) => at.max(now + Duration::from_millis(1)),
        };
        count += 1;
    }
    count.saturating_sub(1)
}

/// What moves in a window that can't be seen has it redrawn once a second,
/// not with every frame of the screen, and at its own pace as it's back.
#[test]
fn a_window_that_cant_be_seen_redraws_once_a_second() {
    use crate::{desktop::Heard, shell::Event};
    let (mut app, _folder) = super::preview();
    let id = iced::window::Id::unique();
    app.shell.window = Some(id);
    app.layout.prefs.snowfall = Some(true);
    let _ = app.sync();
    assert!(redraws(&app) > 30, "it snows: {}", redraws(&app));
    let hear = |app: &mut App, unseen| {
        let _ = app.update(Message::Shell(Event::Heard(Heard::Unseen(unseen))));
    };
    hear(&mut app, true);
    // The first moments as ever, for what may still be coming in.
    let resting = redraws(&app);
    hear(&mut app, false);
    let shown = redraws(&app);
    assert!(resting < 45 && shown > 55, "{resting} of {shown}");
    hear(&mut app, true);
    let _ = app.update(Message::Shell(Event::Focused(id, true)));
    assert!(!app.shell.unseen, "in front, it's seen");
}

/// What friends are up to gathers longer once nobody looks at the window:
/// behind other programs' windows and minimized too, not only out of sight.
#[test]
fn a_window_behind_others_isnt_looked_at() {
    use crate::app::unhurried::looked_at;
    let (mut app, _folder) = preview();
    app.shell.focused = true;
    app.shell.unseen = false;
    assert!(looked_at(&app));
    app.shell.unseen = true;
    assert!(!looked_at(&app), "locked");
    app.shell.unseen = false;
    app.shell.focused = false;
    assert!(!looked_at(&app), "behind others, minimized or in the tray");
}

fn wakes(app: &mut App, window: Duration) -> Wakes {
    let subscriptions = into_recipes(app.subscription()).len();
    // In the tray there's no window: iced asks for no view, and nothing is
    // drawn (`App::view_of`).
    let redraws = if app.shell.window.is_some() {
        redraws(app)
    } else {
        0
    };
    let (ticks, cpu) = ticks(app, window);
    Wakes {
        subscriptions,
        ticks,
        window,
        redraws,
        cpu,
    }
}

/// The measurement's window: `BACKCORD_WAKES_SECONDS`, else a few seconds.
fn window() -> Duration {
    let seconds = std::env::var("BACKCORD_WAKES_SECONDS")
        .ok()
        .and_then(|seconds| seconds.parse().ok())
        .unwrap_or(3);
    Duration::from_secs(seconds)
}

/// Every card switches on, reads on, is kept in layout.json across a
/// restart, draws and ticks with all the others on without a panic, and
/// switches off again, kept off; with all of them off again the window
/// holds what it held before any was on.
#[test]
fn every_plugin_switches_on_and_off_and_is_kept() {
    let (mut app, folder) = preview();
    // Each card on its own: on, then off again.
    let mut wrong = Vec::new();
    for (key, switch) in switches(&app) {
        let was = switch.on;
        let _ = app.settings_apply(Event::Pref(switch.flip.clone()));
        let now = switches(&app).get(&key).map(|switch| switch.on);
        if now != Some(!was) {
            wrong.push(format!(
                "{} didn't switch {}",
                switch.name,
                if was { "off" } else { "on" }
            ));
        }
        let _ = app.view();
        let _ = app.subscription();
        let back = switches(&app).get(&key).map(|switch| switch.flip.clone());
        if let Some(back) = back {
            let _ = app.settings_apply(Event::Pref(back));
        }
        if switches(&app).get(&key).map(|switch| switch.on) != Some(was) {
            wrong.push(format!("{} didn't switch back", switch.name));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    // All of them on, kept across a restart.
    set_all(&mut app, true);
    let on = switches(&app);
    let stuck: Vec<_> = on
        .values()
        .filter(|switch| !switch.on)
        .map(|switch| &switch.name)
        .collect();
    assert!(stuck.is_empty(), "these stay off: {stuck:?}");
    super::redraw(&app);
    let _ = ticks(&mut app, Duration::from_millis(1500));
    drop(app);
    crate::layout::flush(folder.path());
    let mut app = start(&folder, true);
    let lost: Vec<_> = switches(&app)
        .values()
        .filter(|switch| !switch.on)
        .map(|switch| switch.name.clone())
        .collect();
    assert!(lost.is_empty(), "not kept on: {lost:?}");
    super::redraw(&app);

    // All of them off, kept across a restart.
    set_all(&mut app, false);
    drop(app);
    crate::layout::flush(folder.path());
    let app = start(&folder, true);
    let lost: Vec<_> = switches(&app)
        .values()
        .filter(|switch| switch.on)
        .map(|switch| switch.name.clone())
        .collect();
    assert!(lost.is_empty(), "not kept off: {lost:?}");
}

/// "Reset this page" says the plug-ins on the page stay: no page's takes one
/// with it, on or off.
#[test]
fn no_pages_reset_touches_a_plugin() {
    let (mut app, _folder) = preview();
    for on in [true, false] {
        set_all(&mut app, on);
        for (page, title, _) in crate::settings::pages() {
            let _ = app.settings_apply(Event::ResetPage(page));
            let changed: Vec<String> = switches(&app)
                .into_values()
                .filter(|switch| switch.on != on)
                .map(|switch| switch.name)
                .collect();
            assert!(changed.is_empty(), "{title}'s reset changes {changed:?}");
        }
    }
}

/// What the window wakes for at rest, with every plugin off and with every
/// one on; `cargo test -- --ignored --nocapture wakes_at_rest` prints it,
/// `BACKCORD_WAKES_SECONDS` long.
#[test]
#[ignore = "a measurement: real time, printed"]
fn wakes_at_rest() {
    let (mut app, _folder) = preview();
    let window = window();
    let default = wakes(&mut app, window);
    set_all(&mut app, false);
    app.layout.prefs.perf_bar = Some(false);
    app.layout.prefs.island = Some(false);
    let off = wakes(&mut app, window);
    set_all(&mut app, true);
    app.layout.prefs.perf_bar = Some(true);
    app.layout.prefs.island = Some(true);
    let on = wakes(&mut app, window);
    // Minimized with things open in it.
    let _ = app.update(Message::Settings(Event::Open(
        crate::settings::Section::Performance,
    )));
    app.devtools.open = true;
    let open = wakes(&mut app, window);
    app.shell.minimized = true;
    let minimized = wakes(&mut app, window);
    app.shell.minimized = false;
    app.devtools.open = false;
    let _ = app.update(Message::Settings(Event::Close));
    // The window closed to the tray: nothing shows.
    app.shell.window = None;
    let hidden = wakes(&mut app, window);
    for (name, wakes) in [
        ("as installed", &default),
        ("all off", &off),
        ("all on", &on),
        ("all on, Settings and DevTools open", &open),
        ("all on, both open, minimized", &minimized),
        ("all on, in the tray", &hidden),
    ] {
        println!(
            "{name}: {} subscriptions, {:.2} ticks/s over {:?} {:?}, {} redraws/s, CPU {:.2}% of a core",
            wakes.subscriptions,
            wakes.ticks_per_second(),
            wakes.window,
            wakes.ticks,
            wakes.redraws,
            100.0 * wakes.cpu.as_secs_f64() / wakes.window.as_secs_f64()
        );
    }
}

/// The ticks `subscription` gives in `window` of real time, with no events.
pub(super) fn ticks_of(subscription: iced::Subscription<Message>, window: Duration) -> usize {
    ticks_where(subscription, window, |_| true)
}

/// The Dynamic Island's second ticks among them: the other tests in this
/// process may set going what this app's subscription listens to.
fn seconds_of(subscription: iced::Subscription<Message>, window: Duration) -> usize {
    ticks_where(subscription, window, |message| {
        matches!(message, Message::Island(crate::island::Event::Tick))
    })
}

fn ticks_where(
    subscription: iced::Subscription<Message>,
    window: Duration,
    counted: fn(&Message) -> bool,
) -> usize {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let count = runtime.block_on(async {
        let streams = into_recipes(subscription)
            .into_iter()
            .map(|recipe| recipe.stream(stream::pending().boxed()));
        let mut all = stream::select_all(streams);
        let mut count = 0;
        let end = tokio::time::Instant::now() + window;
        while let Ok(Some(message)) = tokio::time::timeout_at(end, all.next()).await {
            count += usize::from(counted(&message));
        }
        count
    });
    runtime.shutdown_background();
    count
}

/// An account window looks for a voice channel handed over every two
/// seconds: with none, it isn't built again for it.
#[test]
fn an_account_window_wakes_only_for_a_channel_handed_over() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("join.json");
    let looks = |joining| crate::call_tools::join_checks(joining, file.clone());
    let window = Duration::from_millis(2500);
    assert_eq!(ticks_of(looks(false), window), 0, "none handed over");
    assert_eq!(ticks_of(looks(true), window), 1, "joining one");
    std::fs::write(&file, "{}").unwrap();
    assert_eq!(ticks_of(looks(false), window), 1);
}

/// Turns on the card named `name`, as its switch does.
fn turn_on(app: &mut App, name: &str) {
    let flip = switches(app)
        .into_values()
        .find(|switch| switch.name == name && !switch.on)
        .unwrap_or_else(|| panic!("{name}'s card, off"))
        .flip;
    let _ = app.settings_apply(Event::Pref(flip));
}

/// Hop On and Giveaway Joiner wait for what they act on rather than
/// looking twice a second and each second.
#[test]
fn hop_on_and_giveaway_joiner_wake_only_for_what_comes() {
    use crate::settings::{
        automation_extras_page::AutomationExtras,
        automation_extras_page::Setting as AutomationExtrasSetting,
    };
    let (mut app, _folder) = preview();
    turn_on(&mut app, "Hop On");
    let hop = crate::risky_tick::subscription(&app).expect("Hop On listens");
    assert_eq!(
        ticks_of(hop, Duration::from_millis(1200)),
        0,
        "no page, no tick"
    );
    let _ = app.settings_apply(Event::Pref(Pref::AutomationExtras(
        AutomationExtrasSetting::On(AutomationExtras::GiveawayJoiner, true),
    )));
    let giveaways = crate::automation_extras::subscriptions(&app);
    assert_eq!(giveaways.len(), 1, "Giveaway Joiner listens");
    let giveaways = iced::Subscription::batch(giveaways);
    assert_eq!(
        ticks_of(giveaways, Duration::from_millis(1200)),
        0,
        "none seen, no tick"
    );
}

/// The clocks of what goes on for a while woke the window once or twice a
/// second, and built all of it again, with nothing new to show.
#[test]
fn a_look_that_finds_nothing_new_doesnt_wake_the_window() {
    use crate::{
        auto_purge, automation_extras, hardening, inspect_tools, risky_tick, settings::tool_plugins,
    };
    let window = Duration::from_millis(1400);
    let version = backcord_core::local_media::version();
    let later = Instant::now() + Duration::from_secs(60);
    let soon = Duration::from_millis(500);
    let due = backcord_core::clock::now_ms() + 60_000;
    let nothing = iced::Subscription::batch([
        automation_extras::rewrite_ticks((false, 0, 0, 0)),
        tool_plugins::export_ticks((None, None)),
        inspect_tools::media_ticks(version),
        hardening::grant_seconds(later, false),
        auto_purge::looks(soon, due, 0),
    ]);
    assert_eq!(ticks_of(nothing, window), 0, "nothing new");
    // What it shows is behind, or its time came.
    let behind = [
        ("a mass action", risky_tick::mass_ticks((true, 0, 0, 9))),
        (
            "a rewrite",
            automation_extras::rewrite_ticks((true, 3, 0, 0)),
        ),
        (
            "an export",
            tool_plugins::export_ticks((Some((1, None)), None)),
        ),
        ("the player", inspect_tools::media_ticks(version + 1_000)),
        ("a countdown", hardening::grant_seconds(later, true)),
        (
            "a permission's end",
            hardening::grant_seconds(Instant::now(), false),
        ),
        ("a run due", auto_purge::looks(soon, 0, 0)),
        ("the clock put back", auto_purge::looks(soon, due, due)),
    ];
    for (name, ticks) in behind {
        assert!(ticks_of(ticks, window) >= 1, "{name}");
    }
}

/// With no preview playing any more, Music Previews' clock wakes the window.
#[test]
fn a_preview_wakes_the_window_as_it_ends() {
    let ends = crate::outside_services::preview_ends();
    assert!(
        ticks_of(ends, Duration::from_millis(1400)) >= 1,
        "none plays: its button is Play again"
    );
}

/// A voice automation wakes the window once, at its moment, rather than
/// twice a second for as long as the call lasts.
#[test]
fn a_voice_automation_wakes_the_window_once_at_its_moment() {
    let now = backcord_core::clock::now_ms();
    let window = Duration::from_millis(1500);
    assert_eq!(
        ticks_of(crate::risky_tick::wake_at((now + 60_000, 0)), window),
        0,
        "not before"
    );
    let now = backcord_core::clock::now_ms();
    assert_eq!(
        ticks_of(crate::risky_tick::wake_at((now + 200, 1)), window),
        1
    );
}

/// Every `iced::time::every` of the window, by file, how many each has, and
/// what for. Looks that find nothing send no message, so `ticks` doesn't see
/// them, yet each wakes the processor. What tells of itself needs none
/// (`moments::news`), nor does a known moment (`moments::sleep_until`).
const LOOKS: &[(&str, usize, &str)] = &[
    (
        "app/subscription.rs",
        13,
        "updates and an update waiting for a call, Fake Typing, themes and seasons by \
         the clock, plug-ins listed in Settings, the microphone's and sounds' pages, \
         the call's controls, events and reminders ahead",
    ),
    (
        "app_lock.rs",
        1,
        "how long BACKCORD went unused, which only the system knows",
    ),
    ("auto_purge.rs", 1, "a run ahead, or the clock put back"),
    (
        "automation_extras.rs",
        1,
        "a rewrite's count, while one goes",
    ),
    ("backy.rs", 1, "the trail, while its page shows"),
    ("bookmark_shelf.rs", 1, "another try, after one that failed"),
    ("call/details.rs", 1, "the link's figures, while they show"),
    (
        "call_rules.rs",
        1,
        "Sleep Timer and the input mode, in a call",
    ),
    ("call_summary.rs", 1, "the card's time, while it shows"),
    (
        "call_tools.rs",
        2,
        "Quiet Call in Settings; a file another program writes",
    ),
    ("chat_extras.rs", 1, "an animated message's steps"),
    ("compose_extras.rs", 1, "a buzz's short shake"),
    ("composing.rs", 1, "a scheduled message ahead"),
    (
        "developer_tools.rs",
        1,
        "Bot Manager and the portal, while busy or shown",
    ),
    ("devtools.rs", 1, "its figures, while it shows"),
    ("fun_extras.rs", 1, "Idle Games, while its panel shows"),
    (
        "hardening.rs",
        2,
        "Security's logs and a permission's countdown, while they show",
    ),
    ("inbox_to_do.rs", 1, "another try, after one that failed"),
    ("inspect_tools.rs", 1, "Bot Stats, while its dialog shows"),
    (
        "look_extras.rs",
        1,
        "the wallpaper, which another program changes",
    ),
    (
        "memory_table.rs",
        2,
        "the log's debug lines; Settings' Performance, while it shows",
    ),
    ("message_log.rs", 1, "the log, while its window is open"),
    ("outside_services.rs", 1, "the end of the preview playing"),
    (
        "outside_window.rs",
        1,
        "the bridge and the mirror, while their dialog shows",
    ),
    (
        "questify.rs",
        2,
        "quests asked for again, as often as chosen; its own look",
    ),
    ("risky_tick.rs", 1, "a mass action's count, while one goes"),
    (
        "settings/pages/tool_plugins.rs",
        2,
        "the calendar's events; an export's count, while one goes",
    ),
    (
        "small_tools.rs",
        2,
        "Discord's status, asked for; World Clock's minute",
    ),
    ("status_cycler.rs", 1, "the next status, minutes apart"),
    (
        "status_plugins.rs",
        1,
        "games, Steam and the time spent, asked for",
    ),
    (
        "system_tools.rs",
        2,
        "Authenticator's codes, while they show; the memory's ceiling",
    ),
    (
        "tts_panel.rs",
        1,
        "what's being said, while its panel shows",
    ),
    ("uploads.rs", 1, "while files are dragged over the window"),
    ("voice_note.rs", 1, "while a voice message records"),
];

#[test]
fn a_new_timer_has_a_reason() {
    let sources = super::frame_guard::sources();
    let mut wrong = Vec::new();
    for (name, text) in &sources {
        let found = text.matches("time::every(").count();
        let known = LOOKS.iter().find(|(known, ..)| known == name);
        let known = known.map_or(0, |known| known.1);
        if found != known {
            wrong.push(format!("{name}: {found} timers, {known} in LOOKS"));
        }
    }
    for (known, ..) in LOOKS {
        if !sources.iter().any(|(name, _)| name == known) {
            wrong.push(format!("{known}: no such file"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A slowmode's end was looked for each second, and found up to one late.
#[test]
fn a_slowmodes_end_wakes_the_window_at_its_moment() {
    use crate::app::slowmode_over;
    let after = |ms| Instant::now() + Duration::from_millis(ms);
    let window = Duration::from_millis(1200);
    assert_eq!(ticks_of(slowmode_over(after(60_000)), window), 0);
    let window = Duration::from_millis(900);
    assert_eq!(ticks_of(slowmode_over(after(200)), window), 1);
}

/// Stalking listens for its notices only while it's on and stalks someone;
/// how it's woken is the core's test and `moments`'.
#[test]
fn stalking_listens_only_while_it_stalks_someone() {
    let (mut app, _folder) = preview();
    let listens = |app: &App| crate::backy::stalking_subscription(app).is_some();
    app.layout.prefs.stalking = Some(true);
    assert!(!listens(&app), "nobody");
    app.layout.prefs.stalking_targets = Some("6".into());
    assert!(listens(&app));
    app.layout.prefs.stalking = Some(false);
    assert!(!listens(&app), "off");
}

/// The window's second tick runs for the Dynamic Island while the window
/// shows, and not in the tray; Date Viewer's clock and the performance
/// readout redraw themselves with no tick.
#[test]
fn the_second_tick_stops_in_the_tray_and_clocks_redraw_themselves() {
    use crate::settings::view_extras_page::{Setting as ViewExtrasSetting, ViewExtras};
    let (mut app, _folder) = preview();
    let before = into_recipes(app.subscription()).len();
    let _ = app.settings_apply(Event::Pref(Pref::ViewExtras(ViewExtrasSetting::On(
        ViewExtras::DateViewer,
        true,
    ))));
    assert_eq!(
        into_recipes(app.subscription()).len(),
        before,
        "Date Viewer adds no timer"
    );
    app.layout.prefs.island = Some(true);
    assert!(
        seconds_of(app.subscription(), Duration::from_millis(1300)) >= 1,
        "the island's"
    );
    app.shell.minimized = true;
    assert_eq!(
        seconds_of(app.subscription(), Duration::from_millis(1300)),
        0,
        "nor minimized"
    );
    app.shell.minimized = false;
    app.shell.window = None;
    assert_eq!(
        seconds_of(app.subscription(), Duration::from_millis(1300)),
        0,
        "nothing ticks in the tray"
    );
}

/// World Clock's line moves on while the window shows, not in the tray.
#[test]
fn world_clock_ticks_only_while_the_window_shows() {
    use crate::settings::small_tools_page::{self, Setting as SmallToolsSetting, SmallTools};
    let (mut app, _folder) = preview();
    let _ = app.settings_apply(Event::Pref(Pref::SmallTools(SmallToolsSetting::Text(
        small_tools_page::CLOCK_ZONES,
        "Tokyo +9".into(),
    ))));
    let _ = app.settings_apply(Event::Pref(Pref::SmallTools(SmallToolsSetting::On(
        SmallTools::WorldClock,
        true,
    ))));
    assert_eq!(
        crate::small_tools::subscriptions(&app).len(),
        1,
        "its clock, shown"
    );
    app.shell.window = None;
    assert!(
        crate::small_tools::subscriptions(&app).is_empty(),
        "nothing in the tray"
    );
}

/// What tells the subscriptions apart, as iced does: one with another way to
/// tick is another.
fn told_apart(subscriptions: impl IntoIterator<Item = iced::Subscription<Message>>) -> Vec<u64> {
    into_recipes(iced::Subscription::batch(subscriptions))
        .iter()
        .map(|recipe| {
            let mut hasher = iced::advanced::subscription::Hasher::default();
            recipe.hash(&mut hasher);
            hasher.finish()
        })
        .collect()
}

/// Settings with the dialog of `extra` open.
fn open_dialog(app: &mut App, extra: crate::settings::Extra) {
    let _ = app.update(Message::Settings(Event::Open(
        crate::settings::Section::Extras,
    )));
    let _ = app.update(Message::Settings(Event::Extra(Some(extra))));
}

/// Settings, dialogs and panels left open in a minimized window built it again
/// for nobody, up to twice a second. Their clocks stop with it, and in the
/// tray.
#[test]
fn what_only_shows_ticks_only_while_the_window_shows() {
    use crate::settings::{
        Extra, Section, developer_tools_page::DeveloperTools, fun_extras_page::FunExtras,
        inspect_tools_page::InspectTools, outside_window_page::OutsideWindow,
        system_tools_page::SystemTools,
    };
    type Clocks = fn(&App) -> Vec<iced::Subscription<Message>>;
    let page = |app: &mut App, section| {
        let _ = app.update(Message::Settings(Event::Open(section)));
    };
    type Shown<'a> = (&'a str, &'a dyn Fn(&mut App), Clocks);
    let rows: [Shown<'_>; 9] = [
        (
            "Backy's page",
            &|app| page(app, Section::BackyScanner),
            |app| crate::backy::subscription(app).into_iter().collect(),
        ),
        (
            "Performance",
            &|app| page(app, Section::Performance),
            |app| {
                crate::memory_table::page_subscription(app)
                    .into_iter()
                    .collect()
            },
        ),
        (
            "Idle Games",
            &|app| {
                turn_on(app, FunExtras::IdleGames.name());
                let _ = app.update(Message::FunExtras(crate::fun_extras::Event::Open(
                    crate::fun_extras::Panel::Idle,
                )));
            },
            crate::fun_extras::subscriptions,
        ),
        (
            "Authenticator",
            &|app| {
                turn_on(app, SystemTools::Authenticator.name());
                open_dialog(app, Extra::SystemTools(SystemTools::Authenticator));
            },
            crate::system_tools::subscriptions,
        ),
        (
            "Bot Manager",
            &|app| {
                turn_on(app, DeveloperTools::BotManager.name());
                open_dialog(app, Extra::DeveloperTools(DeveloperTools::BotManager));
            },
            crate::developer_tools::subscriptions,
        ),
        (
            "Bot Stats",
            &|app| {
                turn_on(app, InspectTools::BotStats.name());
                open_dialog(app, Extra::InspectTools(InspectTools::BotStats));
            },
            crate::inspect_tools::subscriptions,
        ),
        (
            "System Media Controls",
            &|app| {
                turn_on(app, InspectTools::MediaControls.name());
                open_dialog(app, Extra::InspectTools(InspectTools::MediaControls));
            },
            crate::inspect_tools::subscriptions,
        ),
        (
            "IRC Bridge",
            &|app| open_dialog(app, Extra::OutsideWindow(OutsideWindow::IrcBridge)),
            crate::outside_window::subscriptions,
        ),
        (
            "Security's page",
            &|app| page(app, Section::Security),
            crate::hardening::subscription,
        ),
    ];
    for (name, opens, clocks) in rows {
        let (mut app, _folder) = preview();
        // What it has with nothing open: refused links' listener.
        let least = told_apart(clocks(&app)).len();
        opens(&mut app);
        let count = |app: &App| told_apart(clocks(app)).len();
        assert_eq!(count(&app), least + 1, "{name}, shown");
        app.shell.minimized = true;
        assert_eq!(count(&app), least, "{name}, minimized");
        app.shell.minimized = false;
        assert_eq!(count(&app), least + 1, "{name}, back");
        app.shell.window = None;
        assert_eq!(count(&app), least, "{name}, in the tray");
    }

    // DevTools' keys are heard all the same.
    let (mut app, _folder) = preview();
    app.devtools.open = true;
    let window = Duration::from_millis(750);
    assert!(ticks_of(crate::devtools::subscription(&app), window) >= 1);
    app.shell.minimized = true;
    let devtools = crate::devtools::subscription(&app);
    assert_eq!(told_apart([devtools]).len(), 1, "the keys");
    assert_eq!(ticks_of(crate::devtools::subscription(&app), window), 0);
}

/// What works beside showing goes on in a minimized window, as it does with
/// Settings closed: Memory Ceiling's check and the call's rules.
#[test]
fn what_works_goes_on_quietly_while_the_window_is_hidden() {
    use crate::settings::{
        call_rules_page::CallRules,
        system_tools_page::{self, Setting as SystemToolsSetting, SystemTools},
    };
    let (mut app, _folder, _) = super::calls::in_call();
    turn_on(&mut app, SystemTools::MemoryCeiling.name());
    let _ = app.settings_apply(Event::Pref(Pref::SystemTools(SystemToolsSetting::Text(
        system_tools_page::MEMORY_MB,
        "100000".into(),
    ))));
    app.layout
        .prefs
        .mp4_on
        .insert(CallRules::SleepTimer.key().to_owned(), true);
    let clocks = |app: &App| {
        [
            told_apart(crate::system_tools::subscriptions(app)),
            told_apart(crate::call_rules::subscription(app)),
        ]
    };
    let quiet = clocks(&app);
    assert!(quiet.iter().all(|clock| clock.len() == 1), "{quiet:?}");
    let _ = app.update(Message::Settings(Event::Open(
        crate::settings::Section::Extras,
    )));
    let shown = clocks(&app);
    for (shown, quiet) in shown.iter().zip(&quiet) {
        assert_ne!(shown, quiet, "each second, for Settings");
    }
    app.shell.minimized = true;
    assert_eq!(clocks(&app), quiet, "only for what there is to do");
}

/// With a game in front, the controller's 33 reads a second and its every
/// button woke the window for nothing.
#[test]
fn a_controller_is_read_only_with_the_window_in_front() {
    use crate::settings::look_extras_page::LookExtras;
    let (mut app, _folder) = preview();
    app.shell.focused = true;
    let count = |app: &App| told_apart(crate::look_extras::subscriptions(app)).len();
    assert_eq!(count(&app), 0, "off");
    turn_on(&mut app, LookExtras::Controller.name());
    assert_eq!(count(&app), 1);
    app.shell.focused = false;
    assert_eq!(count(&app), 0, "another program's");
    app.shell.focused = true;
    assert_eq!(count(&app), 1);
}

/// What's read on a clock is read in the very message that brings the window
/// back, minimized or in the tray, so nothing old is drawn.
#[test]
fn a_window_that_is_back_reads_at_once_what_it_shows() {
    use crate::settings::{
        Extra, Section,
        inspect_tools_page::{self, InspectTools},
    };
    let (mut app, _folder) = preview();
    let resized = |app: &mut App, size| {
        let _ = app.update(Message::Shell(crate::shell::Event::Resized(size)));
    };
    let shown = app.shell.frame;
    turn_on(&mut app, InspectTools::BotStats.name());
    open_dialog(&mut app, Extra::InspectTools(InspectTools::BotStats));
    let forget = |app: &mut App| {
        let texts = &mut app.layout.prefs.mq5_text;
        texts.remove(crate::bot_tools::STATS);
    };
    let read = |app: &App| {
        let text = inspect_tools_page::text_of(&app.layout.prefs, crate::bot_tools::STATS);
        !text.is_empty()
    };
    forget(&mut app);
    resized(&mut app, shown);
    assert!(!read(&app), "it only took another size");
    resized(&mut app, iced::Size::ZERO);
    assert!(!read(&app), "minimized");
    resized(&mut app, shown);
    assert!(read(&app), "back");
    forget(&mut app);
    app.shell.window = None;
    let _ = app.open_window();
    assert!(read(&app), "from the tray");

    let _ = app.update(Message::Settings(Event::Open(Section::Performance)));
    let asked = |app: &App| {
        let settings = app.win.settings.get();
        settings.is_some_and(|page| page.usage.asked.is_some())
    };
    resized(&mut app, iced::Size::ZERO);
    assert!(!asked(&app));
    resized(&mut app, shown);
    assert!(asked(&app), "Performance's table");
}
