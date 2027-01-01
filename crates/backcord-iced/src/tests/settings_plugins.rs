//! Plugins in Settings: the cards in their sections, the filter, and what
//! the plug-ins' dialogs keep.

use super::{
    change, interact, present, preview,
    settings::{open, stored},
    shows, start,
};
use crate::{
    app::{App, Message},
    settings::{Event, Section},
};

/// Relationship Notifier's card in Extra Features, and its dialog's switch
/// for each removal it tells of, kept across a restart.
#[test]
fn relationship_notifier_chooses_what_it_tells_of_and_keeps_it() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    // The card list is long: the search brings this card into view.
    let _ = app.update(Message::Settings(Event::PluginSearch(
        "Relationship Notifier".into(),
    )));
    assert!(shows(&app, "Relationship Notifier"));
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::RelationshipNotifier,
    ))));
    for name in [
        "Friends",
        "Friend requests",
        "Group DMs",
        "Servers",
        "While offline",
    ] {
        assert!(shows(&app, name), "{name}");
    }
    interact(&mut app, |ui| {
        ui.click("Group DMs").expect("the switch");
    });
    assert_eq!(app.layout.prefs.relationship_groups, Some(false));
    let again = start(&folder, true);
    assert_eq!(again.layout.prefs.relationship_groups, Some(false));
    assert_eq!(stored(&folder)["relationship_groups"], false);
}

/// Fake Nitro's card in Extra Features, off as it starts, and its dialog:
/// the emoji size, masked links and received links as emoji, kept across a
/// restart.
#[test]
fn fake_nitro_starts_off_and_keeps_its_settings() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    // The card list is long: the search brings this card into view.
    let _ = app.update(Message::Settings(Event::PluginSearch("Fake Nitro".into())));
    assert!(shows(&app, "Fake Nitro"));
    assert_eq!(app.layout.prefs.fake_nitro, None, "off unless turned on");
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::FakeNitro,
    ))));
    for name in [
        "EMOJI SIZE",
        "Use masked links",
        "Show received emoji links as emoji",
    ] {
        assert!(shows(&app, name), "{name}");
    }
    interact(&mut app, |ui| {
        ui.click("96").expect("the size");
    });
    interact(&mut app, |ui| {
        ui.click("Use masked links").expect("the switch");
    });
    interact(&mut app, |ui| {
        ui.click("Show received emoji links as emoji")
            .expect("the switch");
    });
    let prefs = &app.layout.prefs;
    assert_eq!(
        (
            prefs.fake_nitro_size,
            prefs.fake_nitro_masked,
            prefs.fake_nitro_received
        ),
        (Some(3), Some(false), Some(false))
    );
    let again = start(&folder, true);
    assert_eq!(again.layout.prefs.fake_nitro_size, Some(3));
    assert_eq!(stored(&folder)["fake_nitro_masked"], false);
    assert_eq!(stored(&folder)["fake_nitro_received"], false);
}

/// Badge Spoofer's card in Extra Features, off as it starts, and its
/// dialog's badges, house, Nitro and boost, kept across a restart. On, one's
/// own profile shows the badges chosen, with Discord's pictures asked for,
/// and anyone else's shows what Discord said.
#[test]
fn badge_spoofer_starts_off_and_dresses_only_ones_own_profile() {
    use backcord_core::{
        application::{Action, ProfileView},
        badge_spoofer::{BADGES, NITRO},
        chat::Profile,
    };
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    // The card list is long: the search brings this card into view.
    let _ = app.update(Message::Settings(Event::PluginSearch(
        "Badge Spoofer".into(),
    )));
    assert!(shows(&app, "Badge Spoofer"));
    assert_eq!(app.layout.prefs.badge_spoofer, None, "off unless turned on");
    assert!(!app.client.state().badge_spoofer.on);
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::BadgeSpoofer,
    ))));
    for name in [
        "BADGES",
        "Discord Staff",
        "Completed a Quest",
        "HYPESQUAD HOUSE",
        "NITRO",
        "SERVER BOOSTER",
        "Show my real badges too",
    ] {
        assert!(shows(&app, name), "{name}");
    }
    interact(&mut app, |ui| {
        ui.click("Discord Staff").expect("its box");
    });
    interact(&mut app, |ui| {
        ui.click("Brilliance").expect("the house");
    });
    interact(&mut app, |ui| {
        ui.click("Gold").expect("the Nitro level");
    });
    interact(&mut app, |ui| {
        ui.click("1 year").expect("the boost");
    });
    let prefs = &app.layout.prefs;
    assert_eq!(
        (
            prefs.badge_spoofer_badges,
            prefs.badge_spoofer_houses,
            prefs.badge_spoofer_nitros,
            prefs.badge_spoofer_boosts
        ),
        (Some(1), Some(1 << 1), Some(1 << 3), Some(1 << 5))
    );
    // The core has the choice, still off.
    let spoofer = app.client.state().badge_spoofer;
    assert!(!spoofer.on && spoofer.has(0) && spoofer.nitro == 1 << 3);
    let again = start(&folder, true);
    assert_eq!(
        again.client.state().badge_spoofer,
        spoofer,
        "told as it starts"
    );
    assert_eq!(stored(&folder)["badge_spoofer_houses"], 2);
    // Another house beside it.
    interact(&mut app, |ui| {
        ui.click("Balance").expect("a second house");
    });
    assert_eq!(app.client.state().badge_spoofer.house, 0b110);
    interact(&mut app, |ui| {
        ui.click("Balance").expect("off again");
    });

    // Turned on, with one's own profile and someone else's on screen.
    app.layout.prefs.badge_spoofer = Some(true);
    app.client
        .dispatch(Action::SpoofBadges(app.layout.prefs.badge_spoofer()));
    let view = |id: &str| {
        std::sync::Arc::new(ProfileView {
            profile: Profile {
                id: id.into(),
                name: "Me".into(),
                handle: "me".into(),
                ..Default::default()
            },
            ..Default::default()
        })
    };
    change(&mut app, |state| {
        state.discord_user = Some("42".into());
        state.profile = Some(view("42"));
    });
    let badges = |app: &App| -> Vec<String> {
        app.profiles
            .shown
            .as_ref()
            .expect("the profile")
            .look
            .badges
            .iter()
            .map(|badge| badge.description.clone())
            .collect()
    };
    assert_eq!(
        badges(&app),
        [
            "Discord Staff",
            "HypeSquad Brilliance",
            "Nitro Gold",
            "Server Booster: 1 year"
        ]
    );
    let pictures = crate::profile::profile_pictures(app.ctx());
    for hash in [BADGES[0].hash, NITRO[3].hash] {
        assert!(
            pictures.iter().any(|url| url.contains(hash)),
            "{hash}'s picture is asked for"
        );
    }
    change(&mut app, |state| state.profile = Some(view("7")));
    assert!(
        badges(&app).is_empty(),
        "another's profile is as Discord said"
    );
    // Off again, one's own shows its own.
    change(&mut app, |state| state.profile = Some(view("42")));
    assert_eq!(badges(&app).len(), 4);
    app.layout.prefs.badge_spoofer = Some(false);
    app.client
        .dispatch(Action::SpoofBadges(app.layout.prefs.badge_spoofer()));
    change(&mut app, |_| {});
    assert!(badges(&app).is_empty());
}

/// Game Activity's status while playing: off as it starts, Do Not Disturb
/// once on, another status chosen, all kept and handed to the core.
#[test]
fn status_while_playing_starts_off_and_keeps_its_status() {
    use crate::settings::GameEvent;
    let game = |event| Message::Settings(Event::Game(event));
    let (mut app, folder) = preview();
    open(&mut app, Section::Games);
    assert!(shows(&app, "Status while playing"));
    assert!(!shows(&app, "Do Not Disturb"), "its statuses only once on");
    assert_eq!(app.client.state().status_while_playing, None);
    let _ = app.update(game(GameEvent::StatusWhilePlaying(true)));
    assert!(shows(&app, "Do Not Disturb"));
    assert_eq!(
        app.client.state().status_while_playing.as_deref(),
        Some("dnd")
    );
    let _ = app.update(game(GameEvent::PlayingStatus(1)));
    assert_eq!(
        app.client.state().status_while_playing.as_deref(),
        Some("idle")
    );
    let layout = stored(&folder);
    assert_eq!(layout["status_while_playing"], true);
    assert_eq!(layout["playing_status"], "idle");
    let again = start(&folder, true);
    assert_eq!(
        again.client.state().status_while_playing.as_deref(),
        Some("idle")
    );
    let _ = app.update(game(GameEvent::StatusWhilePlaying(false)));
    assert_eq!(app.client.state().status_while_playing, None);
}

/// Ignore Activities: a game turned off is listed and kept, and with only
/// those turned on showing, the list it keeps is the other one.
#[test]
fn games_turned_off_are_kept_and_listed() {
    use crate::settings::GameEvent;
    let game = |event| Message::Settings(Event::Game(event));
    let (mut app, folder) = preview();
    open(&mut app, Section::Games);
    assert!(shows(&app, "Show only the ones turned on"));
    let _ = app.update(game(GameEvent::ShowActivity("Some Game".into(), false)));
    assert_eq!(app.layout.prefs.ignored_activities, ["Some Game"]);
    assert!(shows(&app, "Some Game"), "listed to turn on again");
    let _ = app.update(game(GameEvent::ShowActivity("some game".into(), true)));
    assert!(app.layout.prefs.ignored_activities.is_empty(), "case aside");
    let _ = app.update(game(GameEvent::OnlyAllowed(true)));
    let _ = app.update(game(GameEvent::ShowActivity("Other".into(), true)));
    assert_eq!(app.layout.prefs.allowed_activities, ["Other"]);
    assert!(app.layout.prefs.ignored_activities.is_empty());
    let layout = stored(&folder);
    assert_eq!(layout["only_allowed_activities"], true);
    assert_eq!(layout["allowed_activities"], serde_json::json!(["Other"]));
}

/// Music Rich Presence's card, off as it starts, and its dialog: Last.fm's
/// key only for Last.fm, what's written kept.
#[test]
fn music_rich_presence_starts_off_and_keeps_its_account() {
    use crate::settings::Pref;
    let set = |pref| Message::Settings(Event::Pref(pref));
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    // The card list is long: the search brings this card into view.
    let _ = app.update(Message::Settings(Event::PluginSearch(
        "Music Rich Presence".into(),
    )));
    assert!(shows(&app, "Music Rich Presence"));
    assert_eq!(
        app.layout.prefs.music_presence, None,
        "off unless turned on"
    );
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::MusicPresence,
    ))));
    assert!(shows(&app, "Last.fm API key"));
    assert!(shows(&app, "Spotify first"));
    let _ = app.update(set(Pref::MusicPresence(true)));
    let _ = app.update(set(Pref::MusicPresenceText(0, "someone".into())));
    let _ = app.update(set(Pref::MusicPresenceText(1, "key".into())));
    let rests = |app: &mut App| {
        let settings = app.win.settings.get_mut().expect("open");
        settings.typed[crate::settings::Typing::MusicPresence as usize]
    };
    assert_eq!(
        rests(&mut app),
        2,
        "sent once the typing rests, not each letter"
    );
    let _ = app.update(set(Pref::MusicPresenceSpotifyFirst(false)));
    let data = app.layout.prefs.music_presence_data.clone().expect("kept");
    assert_eq!(
        (data.username.as_str(), data.api_key.as_str()),
        ("someone", "key")
    );
    assert!(!data.spotify_first);
    let _ = app.update(set(Pref::MusicPresenceService(
        backcord_core::extras::LISTENBRAINZ,
    )));
    assert!(!shows(&app, "Last.fm API key"), "ListenBrainz needs none");
    let layout = stored(&folder);
    assert_eq!(layout["music_presence"], true);
    assert_eq!(layout["music_presence_data"]["username"], "someone");
    assert_eq!(layout["music_presence_data"]["service"], 1);
}

/// Auto Delete's card in Extra Features, off as it starts, and its dialog's
/// times, kept across a restart.
#[test]
fn auto_delete_starts_off_and_keeps_its_time() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    assert!(shows(&app, "Auto Delete"));
    assert_eq!(app.layout.prefs.auto_delete, None, "off unless turned on");
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::AutoDelete,
    ))));
    for name in ["DELETE AFTER", "30 seconds", "5 minutes", "7 days"] {
        assert!(shows(&app, name), "{name}");
    }
    interact(&mut app, |ui| {
        ui.click("1 hour").expect("the time");
    });
    assert_eq!(app.layout.prefs.auto_delete_after, Some(4));
    assert_eq!(app.layout.prefs.auto_delete_since, None, "its time alone");
    // Turned on or off, when it was is kept: what was sent before stays.
    let turn = |app: &mut App, on: bool| {
        let _ = app.update(Message::Settings(Event::Pref(
            crate::settings::Pref::AutoDelete(on),
        )));
        app.layout.prefs.auto_delete_since
    };
    assert!(turn(&mut app, true).is_some());
    let since = turn(&mut app, false);
    assert!(since.is_some());
    let again = start(&folder, true);
    assert_eq!(again.layout.prefs.auto_delete_after, Some(4));
    assert_eq!(again.layout.prefs.auto_delete_since, since);
}

/// Auto-bump's card in Extra Features, off as it starts, and its dialog: the
/// warning under its switch, the channel's ID checked as it's written, what
/// Discord's side says of it, and when it last bumped, kept across a
/// restart.
#[test]
fn auto_bump_starts_off_warns_and_checks_its_channel() {
    use backcord_core::chat::AutoBumpStatus;
    let set = |pref| Message::Settings(Event::Pref(pref));
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::PluginSearch("Auto-bump".into())));
    assert!(shows(&app, "Auto-bump"));
    assert_eq!(app.layout.prefs.auto_bump, None, "off unless turned on");
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::AutoBump,
    ))));
    for words in [
        "Bump automatically",
        "Automating commands from a user account goes against Discord's and DISBOARD's terms, and may get your account or your server penalised. Use it at your own risk.",
        "Last bump",
        "Never",
        "Next bump",
        "Not planned",
    ] {
        assert!(shows(&app, words), "{words}");
    }
    let bad =
        "This isn't a channel ID: it's 17 to 20 digits, as Copy ID in the channel's menu gives it.";
    let _ = app.update(set(crate::settings::Pref::AutoBumpChannel(
        "general".into(),
    )));
    assert!(shows(&app, bad));
    let _ = app.update(set(crate::settings::Pref::AutoBumpChannel(
        "1400000000000000102".into(),
    )));
    assert!(!shows(&app, bad));
    interact(&mut app, |ui| {
        ui.click("Bump automatically").expect("its switch");
    });
    assert_eq!(app.layout.prefs.auto_bump, Some(true));
    // Discord's side bumped, and found DISBOARD gone since.
    change(&mut app, |state| {
        state.auto_bump = AutoBumpStatus {
            last_ms: Some(1_790_000_000_000),
            error: Some("DISBOARD isn't in this channel's server.".into()),
            ..AutoBumpStatus::default()
        };
    });
    assert!(shows(&app, "DISBOARD isn't in this channel's server."));
    assert!(!shows(&app, "Never"));
    assert_eq!(app.layout.prefs.auto_bump_last, Some(1_790_000_000_000));
    let again = start(&folder, true);
    let prefs = &again.layout.prefs;
    assert_eq!(prefs.auto_bump, Some(true));
    assert_eq!(
        prefs.auto_bump_channel.as_deref(),
        Some("1400000000000000102")
    );
    assert_eq!(prefs.auto_bump_last, Some(1_790_000_000_000));
}

/// Auto-bump is the account's that turned it on or wrote its channel, kept
/// with it: a switch of account alone doesn't make it the other's.
#[test]
fn auto_bump_is_kept_with_the_account_that_set_it_up() {
    let set = |pref| Message::Settings(Event::Pref(pref));
    let (mut app, folder) = preview();
    change(&mut app, |state| state.discord_user = Some("42".into()));
    open(&mut app, Section::Extras);
    let _ = app.update(set(crate::settings::Pref::AutoBumpChannel(
        "1400000000000000102".into(),
    )));
    let _ = app.update(set(crate::settings::Pref::AutoBump(true)));
    let stored = || {
        crate::layout::Layout::read(folder.path())
            .prefs
            .auto_bump_user
    };
    assert_eq!(stored().as_deref(), Some("42"));
    change(&mut app, |state| state.discord_user = Some("43".into()));
    assert_eq!(app.layout.prefs.auto_bump_user.as_deref(), Some("42"));
    open(&mut app, Section::Extras);
    let _ = app.update(set(crate::settings::Pref::AutoBump(false)));
    assert_eq!(stored().as_deref(), Some("42"), "off is nobody's claim");
    let _ = app.update(set(crate::settings::Pref::AutoBump(true)));
    assert_eq!(stored().as_deref(), Some("43"));
}

/// The Dynamic Island: off unless turned on, and then while something
/// shows: a call's tabs with no Spotify linked too, the player only with one.
#[test]
fn the_dynamic_island_shows_spotify_only_when_on_and_linked() {
    let (mut app, _folder) = preview();
    let song = backcord_core::chat::NowPlaying {
        title: "Europe (Hardtekk)".into(),
        artists: "Gxnrc, DJ Yamazora".into(),
        cover: None,
        playing: true,
        likeable: true,
        liked: Some(false),
    };
    change(&mut app, |state| {
        state.spotify_linked = true;
        state.spotify = Some(song.clone());
    });
    assert!(!crate::island::shown(&app), "off unless turned on");
    assert!(!shows(&app, "Europe (Hardtekk)"));
    open(&mut app, Section::Appearance);
    let _ = app.update(Message::Settings(Event::Pref(
        crate::settings::Pref::Island(true),
    )));
    assert!(
        !present(&app, "Glow intensity"),
        "its look waits under More options"
    );
    let _ = app.update(crate::settings::appearance_event(
        crate::settings::ThemeEvent::More(crate::settings::appearance::MORE_ISLAND),
    ));
    assert!(
        present(&app, "Glow intensity"),
        "its look's settings show once on and opened"
    );
    let _ = app.update(Message::Settings(Event::Close));
    assert!(crate::island::shown(&app));
    assert!(shows(&app, "Europe (Hardtekk)"));
    assert!(shows(&app, "Gxnrc, DJ Yamazora"));
    assert_eq!(crate::island::tabs(&app), [crate::island::Tab::Player]);
    change(&mut app, |state| state.spotify_linked = false);
    assert!(
        !crate::island::shown(&app),
        "the player only with a Spotify linked"
    );
    change(&mut app, |state| {
        state.voice.room = Some("lounge".into());
        state.voice.phase = backcord_core::voice::Phase::Connected;
    });
    assert!(
        crate::island::shown(&app),
        "a call shows it with no Spotify linked"
    );
    assert_eq!(
        crate::island::tabs(&app),
        [crate::island::Tab::Controls, crate::island::Tab::Status]
    );
    change(&mut app, |state| state.spotify_linked = true);
    assert_eq!(crate::island::tabs(&app).len(), 3, "Spotify's player stays");
    change(&mut app, |state| {
        state.voice.room = None;
        state.voice.phase = backcord_core::voice::Phase::Disconnected;
    });
    change(&mut app, |state| {
        state.spotify_linked = true;
        state.spotify = None;
    });
    assert!(!crate::island::shown(&app), "nothing playing and no call");
}

/// Streamer Mode's switch is Stream Proof itself, and says to turn it on
/// first where Plugins has it off.
#[test]
fn streamer_mode_turns_stream_proof_on() {
    let (mut app, folder) = preview();
    open(&mut app, Section::StreamerMode);
    interact(&mut app, |ui| {
        ui.click("Enable Streamer Mode").expect("the switch");
    });
    assert!(app.stream_proof.active);
    interact(&mut app, |ui| {
        ui.click("Hold Back Notifications").expect("the switch");
    });
    assert_eq!(stored(&folder)["stream_proof_quiet"], false);
    interact(&mut app, |ui| {
        ui.click("Enable Streamer Mode").expect("the switch");
    });
    assert!(!app.stream_proof.active);
    let _ = app.update(Message::Settings(Event::Pref(
        crate::settings::Pref::StreamProof(false),
    )));
    assert!(!present(&app, "Enable Streamer Mode"));
    assert!(shows(&app, "Stream Proof"));
}

/// OBS or XSplit running turns Stream Proof on only where that's chosen,
/// and off with them; what was done by hand stays, as does what this
/// account's own stream still needs.
#[test]
fn streamer_mode_follows_obs_only_where_chosen() {
    use crate::stream_proof::Event as Proof;
    let (mut app, folder) = preview();
    let runs = |on| Message::StreamProof(Proof::Broadcasting(on));
    let _ = app.update(runs(true));
    assert!(!app.stream_proof.active, "off unless chosen");
    assert!(crate::stream_proof::subscription(&app).is_none());
    open(&mut app, Section::StreamerMode);
    interact(&mut app, |ui| {
        ui.click("Turn On with OBS or XSplit").expect("the switch");
    });
    assert_eq!(stored(&folder)["stream_proof_programs"], true);
    assert!(crate::stream_proof::subscription(&app).is_some());
    let _ = app.update(runs(true));
    assert!(app.stream_proof.active);
    let _ = app.update(runs(false));
    assert!(!app.stream_proof.active, "off as it closes");
    // Turned off by hand while it runs, it stays off.
    let _ = app.update(runs(true));
    let _ = app.update(Message::StreamProof(Proof::Toggle));
    let _ = app.update(runs(true));
    assert!(!app.stream_proof.active);
    let _ = app.update(runs(false));
    // Turned on by hand, it stays on.
    let _ = app.update(Message::StreamProof(Proof::Toggle));
    let _ = app.update(runs(true));
    let _ = app.update(runs(false));
    assert!(app.stream_proof.active);
    let _ = app.update(Message::StreamProof(Proof::Toggle));
    // The switch off takes back what it did.
    let _ = app.update(runs(true));
    assert!(app.stream_proof.active);
    let _ = app.update(Message::Settings(Event::Pref(
        crate::settings::Pref::StreamProofPrograms(false),
    )));
    assert!(!app.stream_proof.active);
}

/// Status Cycler starts off; its dialog adds statuses, which are kept
/// across a restart, and removes them.
#[test]
fn status_cycler_keeps_the_statuses_added() {
    use crate::status_cycler::Event as Cycle;
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    assert_eq!(app.layout.prefs.status_cycler, None, "off unless turned on");
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::StatusCycler,
    ))));
    assert!(shows(&app, "STATUSES"));
    for status in ["  Studying  ", "Gaming"] {
        let _ = app.update(Message::StatusCycler(Cycle::Draft(status.into())));
        let _ = app.update(Message::StatusCycler(Cycle::Add));
    }
    // Nothing typed adds nothing.
    let _ = app.update(Message::StatusCycler(Cycle::Add));
    assert_eq!(
        app.layout.prefs.status_cycler_statuses.as_deref(),
        Some(&["Studying".to_owned(), "Gaming".to_owned()][..])
    );
    let _ = app.update(Message::Settings(Event::Pref(
        crate::settings::Pref::StatusCyclerRemove(0),
    )));
    let again = start(&folder, true);
    assert_eq!(
        again.layout.prefs.status_cycler_statuses,
        Some(vec!["Gaming".to_owned()])
    );
}

/// Messages' Code block colours and Markdown tables (both on) as they
/// start, each switched and kept.
#[test]
fn code_colours_and_markdown_tables_switch_from_messages() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Messages);
    assert!(shows(&app, "Code block colours") && shows(&app, "Markdown tables"));
    assert!(crate::highlight::on() && crate::markdown::tables());
    interact(&mut app, |ui| {
        ui.click("Markdown tables").expect("the switch");
    });
    interact(&mut app, |ui| {
        ui.click("Code block colours").expect("the switch");
    });
    assert_eq!(app.layout.prefs.markdown_tables, Some(false));
    assert_eq!(app.layout.prefs.code_colours, Some(false));
    assert!(!crate::markdown::tables() && !crate::highlight::on());
    assert_eq!(stored(&folder)["markdown_tables"], false);
    assert_eq!(stored(&folder)["code_colours"], false);
    crate::markdown::set_tables(true);
    crate::highlight::set_on(true);
}

/// Show Me Your Name, Show Roles in Chat and Staff Tags in Extra Features,
/// off as they start; Show Me Your Name's format and the staff Staff Tags
/// marks, kept.
#[test]
fn name_tags_start_off_and_keep_their_settings() {
    let (mut app, folder) = preview();
    open(&mut app, Section::Extras);
    for name in ["Show Me Your Name", "Show Roles in Chat", "Staff Tags"] {
        let _ = app.update(Message::Settings(Event::PluginSearch(name.into())));
        assert!(shows(&app, name), "{name}");
    }
    let _ = app.update(Message::Settings(Event::PluginSearch(String::new())));
    let prefs = &app.layout.prefs;
    assert_eq!(
        (
            prefs.show_me_your_name,
            prefs.roles_in_chat,
            prefs.staff_tags
        ),
        (None, None, None),
        "off unless turned on"
    );
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::ShowMeYourName,
    ))));
    assert!(shows(&app, "Name (username)"));
    interact(&mut app, |ui| {
        ui.click("Name (display name, username)")
            .expect("the format");
    });
    assert_eq!(app.layout.prefs.name_format, Some(2));
    let _ = app.update(Message::Settings(Event::Extra(Some(
        crate::settings::Extra::StaffTags,
    ))));
    for name in ["Owner", "Administrators", "Moderators"] {
        assert!(shows(&app, name), "{name}");
    }
    interact(&mut app, |ui| {
        ui.click("Moderators").expect("the switch");
    });
    assert_eq!(app.layout.prefs.staff_moderator, Some(false));
    assert_eq!(stored(&folder)["staff_moderator"], false);
    assert_eq!(stored(&folder)["name_format"], 2);
}

/// Plugins shows its cards in sections, and every card has one: a card
/// added with no section fails here until [`PluginGroup::of`] names it.
#[test]
fn every_plugin_card_is_in_a_section() {
    let (mut app, _folder) = preview();
    open(&mut app, Section::Extras);
    assert!(shows(&app, "Writing and sending"));
    // A section folds shut on a click on its heading, kept, and opens again.
    interact(&mut app, |ui| {
        ui.click("Writing and sending").expect("the heading");
    });
    assert_eq!(app.layout.prefs.folded_plugin_groups, ["writing"]);
    assert!(!shows(&app, "Send Queue"), "folded shut");
    assert!(shows(&app, "Clickable Roles"), "the next section moves up");
    interact(&mut app, |ui| {
        ui.click("Writing and sending").expect("the heading");
    });
    assert!(app.layout.prefs.folded_plugin_groups.is_empty());
    let switches = crate::settings::plugin_switches(app.ctx());
    assert!(switches.len() > 80, "the cards are listed");
    // The title counts the cards on and all of them, whatever the search.
    let on = switches.iter().filter(|switch| switch.on).count();
    let count = format!("{on} on, {} in all", switches.len());
    assert!(shows(&app, &count), "{count}");
    let missing: Vec<String> = switches
        .into_iter()
        .filter(|switch| crate::settings::PluginGroup::of(&switch.flip).is_none())
        .map(|switch| switch.name)
        .collect();
    assert!(missing.is_empty(), "no section for {missing:?}");
}

/// Plugins' filter shows only the plugins on or only those off, wherever
/// their cards are at home, and leaves the list of switches whole.
#[test]
fn plugins_filter_by_on_and_off() {
    use crate::settings::PluginFilter;
    let (mut app, _folder) = preview();
    open(&mut app, Section::Extras);
    let all = crate::settings::plugin_switches(app.ctx()).len();
    // In small letters, as the search box itself would read the same.
    let _ = app.update(Message::Settings(Event::PluginSearch("fake nitro".into())));
    assert!(shows(&app, "Fake Nitro"));
    let _ = app.update(Message::Settings(Event::PluginFilter(PluginFilter::On)));
    assert!(!shows(&app, "Fake Nitro"), "it's off");
    let _ = app.update(Message::Settings(Event::PluginFilter(PluginFilter::Off)));
    assert!(shows(&app, "Fake Nitro"));
    assert_eq!(crate::settings::plugin_switches(app.ctx()).len(), all);
    let _ = app.update(Message::Settings(Event::PluginSearch("qqzzqq".into())));
    assert!(shows(&app, "No plugins found."));
}

#[test]
fn the_everyday_plugins_start_on_and_the_others_off() {
    let (app, _folder) = preview();
    let switches = crate::settings::plugin_switches(app.ctx());
    let on = |name: &str| {
        switches
            .iter()
            .find(|switch| switch.name == name)
            .unwrap_or_else(|| panic!("{name} is listed"))
            .on
    };
    for name in [
        "Platform Indicators",
        "Rejoin Voice",
        "Clickable Roles",
        "Permissions Viewer",
        "View Icons",
        "Message Link Previews",
        "Play videos in messages",
        "Original Images",
        "Save All Attachments",
        "ZIP Preview",
        "Link Check",
        "PDF Preview",
        "Office Preview",
        "Copy File Contents",
        "Fix File Extensions",
        "Copy Anything",
        "Find Reply",
        "Reply from Search",
        "Remember Reading Position",
        "ANSI Colours",
        "Mass Mention Shield",
        "Secret Guard",
        "Startup Integrity Check",
        "Better Joined Date",
        "Relationship Indicators",
        "Show Connections",
        "Context Menu Select Fix",
        "Keep Awake in Calls",
        "Mic Test Button",
        "No Nitro Upsell",
    ] {
        assert!(on(name), "{name} starts on");
    }
    for name in [
        "Fake Nitro",
        "Emulate Platforms",
        "Giveaway Joiner",
        "Undo Send",
    ] {
        assert!(!on(name), "{name} starts off");
    }
    let prefs = &app.layout.prefs;
    assert!(prefs.suspicious_files.unwrap_or(true) && prefs.scam_links.unwrap_or(true));
    assert!(prefs.markdown_tables.unwrap_or(true));
}

#[test]
fn plugins_about_a_page_show_on_it_and_plugins_search_still_finds_them() {
    let (mut app, _folder) = preview();
    let scratch = crate::settings::Settings::default();
    for (section, card) in [
        (Section::Appearance, "Window Material"),
        (Section::Voice, "Force Mono"),
        (Section::Messages, "Undo Send"),
        (Section::Notifications, "Quiet Hours"),
        (Section::Privacy, "Silent Typing"),
        (Section::Security, "Secret Guard"),
        (Section::Advanced, "Skip Confirmations"),
        (Section::Tools, "World Clock"),
    ] {
        {
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(900.0, 20000.0),
                iced::widget::column(crate::settings::homed_plugins(&scratch, app.ctx(), section)),
            );
            assert!(ui.find(card).is_ok(), "{card} on its page");
        }
        // The page draws with them.
        open(&mut app, section);
        open(&mut app, Section::Extras);
        assert!(!shows(&app, card), "{card} not among Plugins' sections");
        let _ = app.update(Message::Settings(Event::PluginSearch(card.into())));
        assert!(shows(&app, card), "{card} found by Plugins' search");
        let _ = app.update(Message::Settings(Event::PluginSearch(String::new())));
    }
    // The rest stay in Plugins.
    assert_eq!(
        crate::settings::plugin_homes::home(&crate::settings::Pref::FakeNitro(true)),
        None
    );
}

/// Bulk Actions deletes in servers only what it counted, and says what a
/// run didn't reach.
#[test]
fn deleting_in_servers_counts_first_and_names_what_it_missed() {
    use crate::settings::Extra;
    use backcord_core::application::{MissedWhy, ServerMiss, ServersRun};
    let (mut app, _folder) = preview();
    app.layout.prefs.bulk_actions = Some(true);
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::BulkActions))));
    assert!(present(&app, "Count my messages"));
    assert!(!present(&app, "Delete these messages"), "nothing counted");

    let run = ServersRun {
        total: 2,
        done: 2,
        deleted: 5,
        missed: vec![ServerMiss {
            server: "Club".into(),
            channels: vec!["general".into()],
            messages: 3,
            why: MissedWhy::Messages,
        }],
        ended: true,
        ..ServersRun::default()
    };
    app.client.app.state.wipe_servers.run = Some(run.clone());
    assert!(present(
        &app,
        "Last run: 2 of 2 servers done, 5 messages deleted"
    ));
    assert!(present(
        &app,
        "Club: 3 messages Discord wouldn't delete, in #general"
    ));
    // Paused, it goes on or is cancelled before another is asked for.
    app.client.app.state.wipe_servers.run = Some(ServersRun {
        error: Some("No connection.".into()),
        ..run
    });
    assert!(present(&app, "Go on now"));
    assert!(!present(&app, "Count my messages"));
}

/// With many servers the list stays short, and a field finds one by name;
/// Select All goes meanwhile, as it would tick those out of sight.
#[test]
fn deleting_in_servers_finds_a_server_among_many() {
    use crate::settings::Extra;
    use backcord_core::chat::ChatServer;
    let (mut app, _folder) = preview();
    app.layout.prefs.bulk_actions = Some(true);
    app.client.app.state.servers = (0..200)
        .map(|at| {
            std::sync::Arc::new(ChatServer {
                id: format!("discord:{at}"),
                name: format!("Guild number {at}"),
                discord: true,
                ..ChatServer::default()
            })
        })
        .collect();
    open(&mut app, Section::Extras);
    let _ = app.update(Message::Settings(Event::Extra(Some(Extra::BulkActions))));
    assert!(present(&app, "Servers ticked: 0"));
    let _ = app.update(Message::Settings(Event::ServersFind("NUMBER 137".into())));
    assert!(present(&app, "Guild number 137"));
    assert!(!present(&app, "Guild number 13"));
}

/// Custom Activity's texts are sent once the typing rests, not each letter.
#[test]
fn custom_activity_waits_for_the_typing_to_rest() {
    use crate::settings::Pref;
    let (mut app, _folder) = preview();
    let _ = app.update(Message::Settings(Event::Open(Section::Extras)));
    let set = |pref| Message::Settings(Event::Pref(pref));
    let _ = app.update(set(Pref::CustomActivity(true)));
    let _ = app.update(set(Pref::CustomActivityText(0, "Ch".into())));
    let _ = app.update(set(Pref::CustomActivityText(0, "Chess".into())));
    let settings = app.win.settings.get_mut().expect("open");
    assert!(settings.typed.contains(&2), "{:?}", settings.typed);
    let _ = app.update(set(Pref::CustomActivity(false)));
}
