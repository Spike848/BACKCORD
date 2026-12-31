//! BACKCORD's application state and native network services, independent of the UI.
//! Matrix and Discord are the `matrix` and `discord` Cargo features.
// Matrix sync's encrypted-event futures exceed rustc's default trait depth.
#![recursion_limit = "256"]
#![cfg_attr(
    not(feature = "discord"),
    allow(
        dead_code,
        clippy::needless_pass_by_ref_mut,
        clippy::needless_return,
        clippy::unnecessary_lazy_evaluations,
        reason = "without Discord, what calls, sounds and its settings do is compiled out of the functions that ask for it"
    )
)]

use anyhow::Context;
/// The Discord protocol, for clients that hand the application Discord's
/// state themselves, as the UI's tests do. Built in every build, as the
/// chat model shares its types; the `discord` feature is what connects.
pub use backcord_discord;

pub mod account_counts;
pub mod app_lock_file;
pub mod application;
#[cfg(feature = "discord")]
pub mod attenuation;
mod audio_io;
pub mod auto_purge;
pub use audio_io::{
    Endpoint, Endpoints, Health, glitches, health, set_windows_effects, silence_audio,
    watch_devices, windows_effects,
};
pub mod audio_scope;
pub mod backend;
pub mod badge_spoofer;
pub mod blocks;
pub mod built_in;
pub mod calendar;
pub mod call_details;
#[cfg(feature = "matrix")]
pub mod calls;
pub mod camera;
pub mod chat;
pub mod chat_export;
pub mod cli;
#[cfg(feature = "discord")]
pub mod clip;
#[cfg(feature = "discord")]
pub mod clips;
pub mod clock;
pub mod compose_plus;
#[cfg(feature = "discord")]
mod confine;
pub mod data_package;
pub mod data_saver;
#[cfg(feature = "discord")]
mod declick;
#[cfg(feature = "discord")]
pub mod decode;
pub mod decode_limits;
pub mod dice;
pub mod discord;
#[cfg(feature = "discord")]
pub mod discord_audio;
#[cfg(feature = "discord")]
pub mod discord_link;
#[cfg(feature = "discord")]
pub mod discord_text;
#[cfg(feature = "discord")]
mod discord_video;
#[cfg(feature = "discord")]
mod discord_voice;
pub mod dominant_colour;
#[cfg(any(windows, test))]
pub mod drawer;
pub mod emoji;
pub mod emoji_studio;
#[cfg(feature = "discord")]
pub mod emojiplus_emotes;
#[cfg(feature = "discord")]
pub mod emojiplus_packs;
pub mod emoticons;
#[cfg(feature = "discord")]
pub mod encode;
#[cfg(feature = "matrix")]
pub mod experiment;
pub mod extras;
pub mod fake_nitro;
pub mod frames;
pub mod fun_sounds;
pub mod fun_text;
pub mod hang_watch;
pub mod hardening;
pub mod held;
#[cfg(feature = "discord")]
pub mod invisible_chat;
pub mod keybinds;
pub mod layout_file;
mod left_account;
pub mod links;
pub mod logging;
#[cfg(feature = "discord")]
pub mod look_tools;
#[cfg(feature = "discord")]
mod lottie;
#[cfg(feature = "matrix")]
mod matrix_chat;
#[cfg(feature = "matrix")]
mod matrix_media;
#[cfg(feature = "matrix")]
mod matrix_video;
#[cfg(feature = "matrix")]
mod matrix_voice;
#[cfg(feature = "discord")]
pub mod member_collect;
#[cfg(feature = "discord")]
pub mod member_profiles;
pub mod memory;
pub mod mention;
#[cfg(feature = "discord")]
pub mod message_log;
pub mod message_stats;
pub mod metadata_scan;
pub mod meter;
pub mod mic_gain;
pub mod moving_crop;
#[cfg(feature = "discord")]
pub mod mutual_scanner;
pub mod name_search;
pub mod network;
pub mod new_tags;
pub mod noise;
#[cfg(feature = "discord")]
pub mod noise_trial;
pub mod office;
pub mod on_air;
pub mod opsec;
pub mod picture;
pub mod picture_scale;
#[cfg(feature = "discord")]
pub mod presence_lab;
#[cfg(feature = "discord")]
pub mod preview_worker;
#[cfg(any(windows, test))]
pub mod rounding;
pub mod security;
#[cfg(feature = "discord")]
pub mod send_trail;
pub mod sendguard_secrets;
pub mod shared;
#[cfg(feature = "discord")]
pub mod stalking;
pub mod tweaks;
pub mod video_download;
pub mod wellbeing;
/// Where each person is online; see `backcord_discord::platforms`.
#[cfg(feature = "discord")]
pub use backcord_discord::platforms;
#[cfg(feature = "discord")]
pub mod activity_host;
#[cfg(feature = "discord")]
pub mod alert_history;
pub mod authenticator;
pub mod badge_farm;
pub mod boomerang;
pub mod bot_manager;
#[cfg(feature = "discord")]
pub mod botlogin;
#[cfg(test)]
#[path = "../../backcord-discord/src/broken.rs"]
#[allow(
    dead_code,
    reason = "backcord-discord's file, of which these tests need a part"
)]
mod broken;
#[cfg(test)]
mod broken_readers;
pub mod browser_share;
pub mod camera_image;
#[cfg(feature = "discord")]
pub mod dearrow;
#[cfg(feature = "discord")]
pub mod folder_mirror;
#[cfg(feature = "discord")]
pub mod friend_link;
pub mod gif_converter;
#[cfg(feature = "discord")]
pub mod gif_files;
#[cfg(feature = "discord")]
pub mod headless_mode;
#[cfg(feature = "discord")]
pub mod headless_panel;
pub mod henchmen;
pub mod hide_eyes;
mod icc;
pub mod identity;
pub mod image_extras;
pub mod ink;
pub mod invidious;
#[cfg(feature = "discord")]
pub mod irc_bridge;
pub mod last_notified;
pub mod local_media;
pub mod localedit_status;
pub mod lyrics_status;
#[cfg(feature = "discord")]
pub mod media_sessions;
pub mod memory_ceiling;
#[cfg(feature = "discord")]
pub mod microphone_vst;
pub mod mpris;
pub mod music_level;
#[cfg(feature = "discord")]
pub mod music_preview;
pub mod narrator;
pub mod nat_check;
pub mod outside_window_prefs;
pub mod page_pdf;
pub mod page_preview;
pub mod people_plus;
pub mod perf;
pub mod pitch;
#[cfg(feature = "discord")]
pub mod playback;
#[cfg(feature = "discord")]
mod played;
#[cfg(feature = "discord")]
pub mod playground_sandbox;
#[cfg(feature = "discord")]
pub mod plugin_url;
#[cfg(feature = "discord")]
pub mod plugins;
pub mod priority_ducking;
pub mod problem_report;
pub mod process_memory;
#[cfg(any(windows, test))]
mod process_tree;
pub mod profile_music;
pub mod push_to_talk;
pub mod quests;
pub mod quick_tools;
pub mod quiet_call;
#[cfg(feature = "discord")]
pub mod recorder;
pub mod regex_tester;
#[cfg(windows)]
pub mod registry;
pub mod relationship_alerts;
#[cfg(feature = "discord")]
pub mod ring;
#[cfg(feature = "discord")]
pub mod risky_tools;
pub mod room;
pub mod runtime;
pub mod saved_files;
pub mod saved_replies;
#[cfg(feature = "discord")]
pub mod scriptable_mode;
pub mod search_words;
#[cfg(feature = "matrix")]
pub mod session;
pub mod slow_frames;
#[cfg(feature = "discord")]
pub mod sound_maker;
#[cfg(feature = "discord")]
pub mod soundboard;
pub mod sounds;
pub mod spelling;
pub mod spill;
pub mod split;
pub mod spoiler;
pub mod startup_integrity;
pub mod still;
#[cfg(feature = "discord")]
pub mod stream_audio;
#[cfg(feature = "discord")]
pub mod stream_camera;
pub mod stream_limit;
#[cfg(feature = "discord")]
pub mod stream_media;
#[cfg(feature = "discord")]
pub mod stream_worker;
pub mod studio;
/// Safe Mode's starts and the culprit finder's search.
pub mod sysplus_safe;
/// Windows' own programs by their whole path.
pub mod system_program;
pub mod text_replace;
pub mod theme;
#[cfg(feature = "discord")]
pub mod thumbhash;
pub mod tool_track;
pub mod trace_route;
#[cfg(feature = "discord")]
pub mod tts_mic;
pub mod udp_health;
#[cfg(feature = "discord")]
pub mod video;
#[cfg(feature = "discord")]
mod video_in;
#[cfg(feature = "discord")]
pub mod video_player;
pub mod vless_tunnel;
pub mod voice;
pub mod voice_compressor;
pub mod voice_deesser;
#[cfg(feature = "matrix")]
pub mod voice_demo;
pub mod voice_filters;
pub mod voice_limiter;
#[cfg(feature = "discord")]
mod voice_message;
pub mod voice_roster;
pub mod voice_stats;
pub mod volume;
mod wanted;
pub mod watch_alerts;
pub mod web_video;
#[cfg(windows)]
pub mod windows_ocr;
pub mod youtube_ad_block;
pub mod zoom;

/// Install the TLS provider before starting Matrix or calling services.
pub fn init_tls() -> anyhow::Result<()> {
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .map_err(|_| anyhow::anyhow!("could not initialize the TLS provider"))
}

/// The folder beside the program that makes BACKCORD portable: while it
/// exists, BACKCORD keeps its data there instead of the user's AppData.
pub const PORTABLE_FOLDER: &str = "BACKCORD-data";

/// The data folder this BACKCORD runs on, once it started.
static DATA_ROOT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// The data folder this BACKCORD runs on.
pub fn data_root() -> Option<&'static std::path::Path> {
    DATA_ROOT.get().map(std::path::PathBuf::as_path)
}

/// The file "Can't log in? Reset everything" leaves in the data folder:
/// the next start empties the folder before it opens anything in it.
const RESET_ASKED: &str = "reset-everything";

/// "Can't log in? Reset everything" on the sign-in screen: the next start
/// empties `root`, as deleting the folder by hand does. Files the running
/// BACKCORD holds open can't go now, so it's done on the way back in.
pub fn ask_reset(root: &std::path::Path) -> anyhow::Result<()> {
    std::fs::write(root.join(RESET_ASKED), b"asked\n")
        .context("could not ask the next start to reset BACKCORD")
}

/// What a reset did: how many entries of the data folder went, and those
/// that stayed (still held open by the BACKCORD that ended, say).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reset {
    pub removed: usize,
    pub kept: Vec<String>,
}

/// Empties `root` when [`ask_reset`] asked, before anything opens a file in
/// it, and forgets the linked Discord login and every saved account's on this
/// computer (Discord isn't told: nothing signs out there). The folder itself stays, so a portable
/// BACKCORD stays portable. None when no reset was asked. Called before
/// logging starts, so it returns what it did for the log.
pub fn reset_if_asked(root: &std::path::Path) -> Option<Reset> {
    if !root.join(RESET_ASKED).is_file() {
        return None;
    }
    // The pictures moved to another disk go with the folder that names it.
    #[cfg(feature = "discord")]
    backcord_discord::cache::forget_media_place(root);
    // The BACKCORD that asked may still be ending, holding its log.
    let mut reset = Reset::default();
    for attempt in 0..10 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        reset.kept.clear();
        let Ok(entries) = std::fs::read_dir(root) else {
            break;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_name() == RESET_ASKED {
                continue;
            }
            let gone = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            match gone {
                Ok(()) => reset.removed += 1,
                Err(_) => reset
                    .kept
                    .push(entry.file_name().to_string_lossy().into_owned()),
            }
        }
        if reset.kept.is_empty() {
            break;
        }
    }
    let _ = std::fs::remove_file(root.join(RESET_ASKED));
    // Never in tests: the credential store is this computer's own.
    #[cfg(all(feature = "discord", not(test)))]
    if backcord_discord::client::test_server().is_none() {
        use backcord_discord::token;
        // An account's own window empties its own folder alone.
        if std::env::var_os(token::WINDOW_ACCOUNT).is_none_or(|id| id.is_empty()) {
            let _ = token::forget();
            token::forget_all_saved();
        }
    }
    Some(reset)
}

/// BACKCORD's program as a path to start again. Linux names one that a
/// package's upgrade replaced while it ran `/usr/bin/backcord (deleted)`,
/// which nothing can start: a restart after an upgrade used to close
/// BACKCORD for good. The file in its place is the new version.
pub fn program_path() -> std::io::Result<std::path::PathBuf> {
    std::env::current_exe().map(replaced)
}

/// `program`, or the file that took its place when it was deleted.
fn replaced(program: std::path::PathBuf) -> std::path::PathBuf {
    let new = program
        .to_str()
        .and_then(|name| name.strip_suffix(" (deleted)"))
        .map(std::path::PathBuf::from)
        .filter(|new| !program.exists() && new.is_file());
    new.unwrap_or(program)
}

/// The portable data folder beside the program, while there is one.
pub fn portable_directory() -> Option<std::path::PathBuf> {
    let program = std::env::current_exe().ok()?;
    let folder = program.parent()?.join(PORTABLE_FOLDER);
    folder.is_dir().then_some(folder)
}

/// Makes BACKCORD portable from its next start: the folder beside the
/// program, with the settings, lists and folders kept in `root` copied in
/// (plug-ins, packs, dictionaries, Matrix's stores and the rest). The
/// caches stay behind and fill again; the logins stay in the system's
/// credential store.
pub fn make_portable(root: &std::path::Path) -> anyhow::Result<std::path::PathBuf> {
    // An account's own window kept its own folder at the restart, while the
    // next usual start ran on a copy of it in place of the usual data.
    anyhow::ensure!(
        is_usual_folder(root),
        "this BACKCORD runs on a data folder of its own"
    );
    let program = std::env::current_exe().context("could not find BACKCORD's program")?;
    let beside = program
        .parent()
        .context("BACKCORD's program is in no folder")?;
    portable_in(root, beside)
}

/// [`make_portable`] for a program in the folder `beside`.
fn portable_in(
    root: &std::path::Path,
    beside: &std::path::Path,
) -> anyhow::Result<std::path::PathBuf> {
    let folder = beside.join(PORTABLE_FOLDER);
    if folder.is_dir() {
        return Ok(folder);
    }
    // Filled under another name first: the folder's being there is what
    // makes the next start portable, so one half copied must not be.
    let part = folder.with_file_name("BACKCORD-data.part");
    if part.exists() {
        std::fs::remove_dir_all(&part).context("could not clear an earlier try")?;
    }
    let made = copy_kept(root, &part).and_then(|()| {
        std::fs::rename(&part, &folder).context("could not make the portable folder")
    });
    if let Err(error) = made {
        let _ = std::fs::remove_dir_all(&part);
        return Err(error);
    }
    Ok(folder)
}

/// Copies what `from` keeps into `to`, folders and all, leaving out the
/// caches, logs, crash reports and the files that lock a running
/// BACKCORD, for [`make_portable`]. The portable folder, when it sits
/// inside `from`, isn't copied into itself.
fn copy_kept(from: &std::path::Path, to: &std::path::Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(to).with_context(|| format!("could not make {}", to.display()))?;
    for entry in std::fs::read_dir(from).context("could not read the data folder")? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            let cache = matches!(
                &*name,
                "cache" | "discord-media" | "discord-pictures" | "discord-videos"
            );
            if !cache && path != to {
                copy_kept(&path, &to.join(entry.file_name()))?;
            }
        } else if kind.is_file() {
            let skipped = name.starts_with("instance.")
                || name.starts_with("crash-")
                || name.ends_with(".log")
                || name.ends_with(".lock")
                // Where this folder's pictures were moved to: the copy would
                // share them, and one would delete the other's.
                || name == "discord-media-place.json";
            if !skipped {
                std::fs::copy(&path, to.join(entry.file_name()))
                    .with_context(|| format!("could not copy {name}"))?;
            }
        }
    }
    Ok(())
}

/// Where BACKCORD keeps its sessions and local settings unless given
/// --data-dir: the portable folder beside the program when there is one.
pub fn default_directory() -> anyhow::Result<std::path::PathBuf> {
    if let Some(folder) = portable_directory() {
        return Ok(folder);
    }
    system_directory()
}

/// The user's own data folder, where BACKCORD's data is while it isn't
/// portable.
fn system_directory() -> anyhow::Result<std::path::PathBuf> {
    directories::ProjectDirs::from("io.github", "Spike848", "BACKCORD")
        .map(|dirs| dirs.data_local_dir().to_owned())
        .context("could not find an application data directory; pass --data-dir")
}

/// Whether `root` is a folder BACKCORD runs on unless given --data-dir, as
/// an account's own window is: the user's own, or the portable one.
pub fn is_usual_folder(root: &std::path::Path) -> bool {
    [system_directory().ok(), portable_directory()]
        .into_iter()
        .flatten()
        .any(|usual| same_folder(root, &usual))
}

/// Whether two paths are one folder, however they're written: through a
/// link, with a separator at the end, or in other letter case on Windows.
fn same_folder(one: &std::path::Path, other: &std::path::Path) -> bool {
    match (one.canonicalize(), other.canonicalize()) {
        (Ok(one), Ok(other)) => one == other,
        // One that isn't there yet has only its path.
        _ => one == other,
    }
}

/// Keeps the cookies Discord sets, and the account as last seen, in `root`
/// across restarts. A missing `root` is made readable only by its owner
/// first, as the Matrix session store asks of it; the caches' folders
/// would otherwise make it with the default permissions.
#[cfg(feature = "discord")]
pub fn keep_discord_files(root: &std::path::Path) {
    let _ = DATA_ROOT.set(root.to_owned());
    let mut folder = std::fs::DirBuilder::new();
    folder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    if let Err(error) = folder.create(root) {
        tracing::warn!(%error, "could not create the data folder");
    }
    backcord_discord::cookies::keep_in(root.join("discord-cookies.json"));
    backcord_discord::cache::keep_in(root.join("discord-account.json"));
    backcord_discord::explore::keep_in(root.join("disboard-servers.json"));
    backcord_discord::scam_links::keep_in(root.join("scam-links.txt"));
}

/// The pictures and previews Discord accounts keep on disk, as Settings ›
/// Advanced shows and sets them: what they take, how much they may, and
/// clearing them.
#[cfg(feature = "discord")]
pub mod media_cache {
    pub use backcord_discord::cache::{
        MEDIA_BUDGETS as BUDGETS, MediaClearing as Clearing, MediaKind as Kind,
        MediaKinds as Kinds, MediaNotMoved as NotMoved, MediaPlace as Place, MediaUsage as Usage,
        clear_media as clear, media_budget as budget, media_kinds as kinds, media_place as place,
        media_usage as usage, move_media as move_to, set_media_budget as set_budget,
    };
}

/// Check linked native services without a session, network request or audio device.
pub async fn check_build() {
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    #[cfg(feature = "matrix")]
    {
        calls::check_native_build();
        let _ = matrix_sdk::Client::builder();
    }
    #[cfg(feature = "discord")]
    {
        let _ = backcord_discord::voice::live_microphone();
        check_opus();
    }
}

/// Encodes a tone with Opus and decodes it again. Discord calls' Opus is the
/// libopus inside libwebrtc's archive, called directly, so this checks it
/// links and works on each platform.
#[cfg(feature = "discord")]
fn check_opus() {
    const RATE: u32 = 48_000;
    const FRAME: usize = RATE as usize / 50;
    let tone: Vec<f32> = (0..FRAME)
        .flat_map(|at| {
            let sample = 0.5 * (at as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin();
            [sample, sample]
        })
        .collect();
    let mut encoder = backcord_discord::opus::Encoder::new(
        2,
        backcord_discord::opus::Application::Audio,
        128_000,
    )
    .expect("an Opus encoder");
    let mut decoder = backcord_discord::opus::Decoder::new(2).expect("an Opus decoder");
    let mut packet = [0u8; 4000];
    let mut decoded = vec![0i16; FRAME * 2];
    // The first frames are mostly the encoder's lookahead.
    for _ in 0..5 {
        let size = encoder
            .encode_float(&tone, &mut packet)
            .expect("Opus encodes");
        let frames = decoder
            .decode(&packet[..size], &mut decoded, false)
            .expect("Opus decodes");
        assert_eq!(frames, FRAME, "Opus decoded the wrong length");
    }
    let peak = decoded.iter().fold(0f32, |peak, &sample| {
        peak.max(f32::from(sample).abs() / 32_768.0)
    });
    assert!(peak > 0.3, "Opus lost the tone: its peak is {peak}");
}

/// Cargo runs library tests from the crate directory; retain workspace-local fixtures.
#[cfg(all(test, feature = "matrix"))]
fn test_data_directory() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(".local")
}

#[cfg(test)]
mod program_tests {
    #[test]
    fn a_program_an_upgrade_replaced_is_the_file_in_its_place() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("backcord");
        let deleted = folder.path().join("backcord (deleted)");
        assert_eq!(super::replaced(deleted.clone()), deleted, "none took it");
        std::fs::write(&program, "new").unwrap();
        assert_eq!(super::replaced(deleted.clone()), program);
        assert_eq!(super::replaced(program.clone()), program);
        // A file that really has that name is itself.
        std::fs::write(&deleted, "odd").unwrap();
        assert_eq!(super::replaced(deleted.clone()), deleted);
    }
}

#[cfg(test)]
mod portable_tests {
    #[test]
    fn making_portable_copies_kept_folders_but_not_caches() {
        let from = tempfile::tempdir().unwrap();
        let to = tempfile::tempdir().unwrap();
        let root = from.path();
        std::fs::create_dir_all(root.join("plugins/hello")).unwrap();
        std::fs::write(root.join("plugins/hello/main.lua"), "print(1)").unwrap();
        std::fs::create_dir_all(root.join("cache")).unwrap();
        std::fs::write(root.join("cache/x"), "x").unwrap();
        std::fs::write(root.join("settings.json"), "{}").unwrap();
        std::fs::write(root.join("instance.lock"), "").unwrap();
        super::copy_kept(root, to.path()).unwrap();
        assert!(to.path().join("plugins/hello/main.lua").is_file());
        assert!(to.path().join("settings.json").is_file());
        assert!(!to.path().join("cache").exists());
        assert!(!to.path().join("instance.lock").exists());
    }

    /// An account's own window, on a folder inside the usual one, can't make
    /// BACKCORD portable: the usual start would have run on its copy.
    #[test]
    fn only_the_usual_data_folder_becomes_the_portable_one() {
        let usual = super::system_directory().unwrap();
        assert!(super::is_usual_folder(&usual));
        let window = usual.join("windows").join("42");
        assert!(!super::is_usual_folder(&window));
        assert!(super::make_portable(&window).is_err());
    }

    #[test]
    fn a_folder_is_the_same_however_its_path_is_written() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().join("Data");
        std::fs::create_dir_all(data.join("windows")).unwrap();
        assert!(super::same_folder(&data, &data.join("")));
        assert!(super::same_folder(&data, &data.join("windows").join("..")));
        assert!(!super::same_folder(&data, &data.join("windows")));
        #[cfg(windows)]
        assert!(super::same_folder(&data, &folder.path().join("dATA")));
        #[cfg(unix)]
        {
            let link = folder.path().join("link");
            std::os::unix::fs::symlink(&data, &link).unwrap();
            assert!(super::same_folder(&data, &link));
        }
    }

    /// The folder takes its name only once whole: a try cut short is begun
    /// again, one that fails leaves nothing, and one there stays as it is.
    #[test]
    fn a_portable_folder_is_there_only_once_whole() {
        let data = tempfile::tempdir().unwrap();
        let program = tempfile::tempdir().unwrap();
        let root = data.path();
        let folder = program.path().join(super::PORTABLE_FOLDER);
        let part = program.path().join("BACKCORD-data.part");
        assert!(super::portable_in(&root.join("none"), program.path()).is_err());
        assert!(!folder.exists() && !part.exists());

        std::fs::create_dir_all(root.join("discord-videos")).unwrap();
        for name in [
            "layout.json",
            "backcord.log",
            "store.lock",
            "discord-media-place.json",
        ] {
            std::fs::write(root.join(name), "new").unwrap();
        }
        std::fs::create_dir_all(&part).unwrap();
        std::fs::write(part.join("half"), "old").unwrap();
        assert_eq!(super::portable_in(root, program.path()).unwrap(), folder);
        let names: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["layout.json"]);
        assert!(!part.exists());

        std::fs::write(folder.join("layout.json"), "its own").unwrap();
        super::portable_in(root, program.path()).unwrap();
        let kept = std::fs::read_to_string(folder.join("layout.json")).unwrap();
        assert_eq!(kept, "its own");
    }

    /// "Can't log in? Reset everything" empties the folder on the next
    /// start, and only when asked; the folder itself stays.
    #[test]
    fn a_reset_asked_empties_the_data_folder_on_the_next_start() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        std::fs::write(root.join("discord-cookies.json"), "{}").unwrap();
        std::fs::create_dir_all(root.join("cache/pictures")).unwrap();
        std::fs::write(root.join("cache/pictures/a"), "a").unwrap();
        assert_eq!(super::reset_if_asked(root), None, "nothing asked");
        assert!(root.join("discord-cookies.json").is_file());

        super::ask_reset(root).unwrap();
        let reset = super::reset_if_asked(root).expect("asked");
        assert_eq!(reset.removed, 2);
        assert!(reset.kept.is_empty());
        assert!(root.is_dir());
        assert_eq!(
            std::fs::read_dir(root).unwrap().count(),
            0,
            "emptied, the request too"
        );
        assert_eq!(super::reset_if_asked(root), None, "once");
    }
}
