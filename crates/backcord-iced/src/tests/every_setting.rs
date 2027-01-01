//! Every key of `layout.json` this BACKCORD reads has a place where it's set:
//! a plug-in's card, a row of Settings or one of its pages, found by the
//! search and with its Italian; or a reason to be kept elsewhere. A key added
//! and named in none of these fails here. That each is kept, reset and backed
//! up as the rules say is `settings/backup/every_setting.rs`'s.

use std::collections::{BTreeMap, BTreeSet};

use backcord_iced_kit::i18n;
use serde_json::{Map, Value};

use super::{change, preview};
use crate::{
    app::App,
    settings::{Event, Platform},
};

/// The settings set on a page, by the row, heading or page a search for
/// them finds.
const ROWS: &[(&str, &[&str])] = &[
    (
        "Themes",
        &[
            "theme_system",
            "theme_system_dark",
            "theme_light",
            "theme_dark",
        ],
    ),
    ("Theme", &["theme"]),
    ("Colours", &["custom_themes"]),
    ("Server themes", &["server_themes", "server_wallpapers"]),
    ("Color themes", &["colour_theme"]),
    (
        "Transparency and blur",
        &[
            "menu_opacity",
            "menu_blur",
            "profile_blur",
            "glass_opacity",
            "glass_blur",
        ],
    ),
    (
        "Background",
        &[
            "backdrop",
            "backdrop_x",
            "backdrop_y",
            "backdrop_blur",
            "backdrop_opacity",
            "backdrop_off",
            "panel_blur",
            "home_icon",
        ],
    ),
    ("Icons", &["custom_icons", "icon_pack", "icon_weight"]),
    (
        "Layout",
        &[
            "ui_rail_right",
            "ui_sidebar_right",
            "ui_card_top",
            "ui_voice_apart",
        ],
    ),
    ("Corner roundness", &["corners"]),
    ("Roundness of avatars and icons", &["round"]),
    ("Window corner roundness", &["window_corners"]),
    ("Phoenix animations", &["phoenix_animations"]),
    ("Animate menus and pages", &["menu_motion"]),
    ("Animation speed", &["motion_speed"]),
    ("Speaking lights in profile colours", &["avatar_glow"]),
    ("Flaming buttons", &["flaming_buttons"]),
    (
        "Neon icons and text",
        &[
            "neon_icons",
            "neon_icons_glow",
            "neon_icons_mono",
            "neon_icons_colour",
        ],
    ),
    (
        "Avatar neon",
        &[
            "avatar_neon",
            "avatar_neon_mono",
            "avatar_neon_glow",
            "avatar_neon_colour",
        ],
    ),
    ("Neon ring intensity", &["neon_glow"]),
    (
        "Dynamic Island",
        &[
            "island",
            "island_style",
            "island_opacity",
            "island_glow",
            "island_speed",
            "island_radius",
            "island_border",
            "island_color",
            "island_ink",
        ],
    ),
    ("Performance in the Title Bar", &["perf_bar"]),
    ("Reduce motion", &["reduce_motion"]),
    ("Developer Mode", &["developer_mode"]),
    ("Use the system title bar", &["system_title_bar"]),
    ("Collapse long messages", &["collapse_long"]),
    ("Hide messages from people you blocked", &["hide_blocked"]),
    ("ZOOM LEVEL", &["zoom"]),
    ("Add a Keybind", &["keybinds"]),
    ("Clipping", &["clips"]),
    ("Enable Overlay", &["overlay"]),
    (
        "NOISE SUPPRESSION IN DISCORD CALLS",
        &["noise_suppression", "noise_strength"],
    ),
    ("ECHO REDUCTION", &["echo_reduction"]),
    ("Studio mode", &["studio_voice", "studio_bitrate"]),
    ("Stereo widener", &["stereo_widener", "microphone_width"]),
    ("Panning", &["microphone_pan"]),
    ("Bit depth", &["microphone_bits"]),
    ("Sample rate", &["microphone_rate"]),
    ("Voice pitch (semitones)", &["microphone_pitch"]),
    (
        "INPUT SENSITIVITY IN DISCORD CALLS",
        &["input_sensitivity", "automatic_sensitivity"],
    ),
    ("INPUT PROFILE", &["input_custom", "custom_input"]),
    (
        "Each microphone keeps its own noise settings",
        &["noise_per_microphone", "microphone_noise"],
    ),
    (
        "ATTENUATION",
        &[
            "attenuation",
            "stream_attenuation",
            "attenuate_speaking",
            "attenuate_others",
            "attenuation_spares",
        ],
    ),
    ("Quality of Service", &["quality_of_service"]),
    ("Persistent verification codes", &["persistent_codes"]),
    (
        "INPUT MODE",
        &[
            "input_mode",
            "push_to_talk_key",
            "push_to_talk_release_delay",
        ],
    ),
    ("DEVICE ORDER", &["microphone_order", "speaker_order"]),
    ("Tell me when my voice distorts", &["clip_hint"]),
    ("Microphone volume", &["microphone_volume"]),
    ("Speaker volume", &["speaker_volume"]),
    ("Voice limiter", &["voice_limit"]),
    ("Even out people's volumes", &["voice_level"]),
    (
        "VOICE COMPRESSOR",
        &["voice_compressor", "voice_compressor_preset"],
    ),
    ("De-esser", &["voice_deesser"]),
    (
        "NOISE REDUCTION FOR OTHERS",
        &["voice_denoise", "voice_denoise_low_latency"],
    ),
    (
        "HIGH-PASS FILTER",
        &["voice_high_pass", "voice_high_pass_cutoff"],
    ),
    ("Voice gate", &["voice_gate"]),
    ("Voice expander", &["voice_expander"]),
    ("Advanced mode", &["voice_advanced"]),
    ("Always preview video", &["camera_preview"]),
    ("Show what limits my stream", &["stream_limit_line"]),
    ("LEAVE WHEN ALONE", &["leave_alone_after"]),
    ("Encode streams with the GPU", &["gpu_encoding"]),
    ("Decode streams with the GPU", &["gpu_decoding"]),
    ("Render with the GPU", &["gpu_rendering", "gpu_failures"]),
    ("Prefer the power-saving GPU", &["gpu_low_power"]),
    ("Enable Game Mode", &["game_mode"]),
    ("Trim memory when away", &["trim_memory"]),
    (
        "SOUNDS",
        &[
            "sound_volume",
            "each_sound",
            "sound_presets",
            "sound_preset",
        ],
    ),
    ("Disable All Notification Sounds", &["disable_all_sounds"]),
    ("CLOCK", &["twelve_hour_clock"]),
    ("Show seconds", &["clock_seconds"]),
    ("DATE FORMAT", &["date_format"]),
    ("TEXT SIZE", &["text_size"]),
    ("Show link previews", &["link_previews"]),
    ("Show emoji reactions", &["show_reactions"]),
    ("SHOW SPOILER CONTENT", &["spoilers"]),
    ("OFFICIAL MESSAGE STYLE", &["official_style"]),
    ("CHAT MESSAGE DISPLAY", &["compact"]),
    ("Show boost gems", &["boost_gems"]),
    ("Mention people you reply to", &["reply_ping"]),
    ("Remove tracking from links you send", &["strip_tracking"]),
    (
        "Spellcheck",
        &["spellcheck", "spellcheck_languages", "learned_words"],
    ),
    ("PLAY GIFS, EMOJI AND STICKERS", &["animate"]),
    ("Code block colours", &["code_colours"]),
    ("Fold long code and quotes", &["fold_blocks"]),
    ("Markdown tables", &["markdown_tables"]),
    ("Message Preview", &["message_preview"]),
    ("Mark messages read on Discord", &["sync_discord_reads"]),
    ("Search on This PC", &["search_here"]),
    ("Search Inside Files", &["search_files_here"]),
    ("Pin for Me", &["pin_for_me"]),
    ("Bookmark Folders", &["bookmark_folders"]),
    ("Show nameplates", &["nameplates"]),
    ("Play profile effects", &["profile_effects"]),
    ("Show avatar decorations", &["decorations"]),
    ("Animate decorations and nameplates", &["moving_cosmetics"]),
    ("Show name styles", &["name_styles"]),
    ("Show server tags", &["server_tags"]),
    ("Show profile frames", &["profile_frames"]),
    ("HIGH CONTRAST", &["high_contrast"]),
    ("Saturation", &["saturation"]),
    ("ROLE COLORS", &["role_colours"]),
    ("Always underline links", &["underline_links"]),
    ("Show marks on switches", &["switch_marks"]),
    ("Color-blind mode", &["colour_blind"]),
    ("Easy-reading font", &["easy_font"]),
    (
        "Read new messages to a screen reader",
        &["read_new_messages"],
    ),
    ("SPACE BETWEEN MESSAGE GROUPS", &["group_space"]),
    ("LIST DENSITY", &["list_space"]),
    ("SPACING AND CORNERS", &["shape_own"]),
    ("BIGGER CLICK AREAS", &["touch_areas"]),
    ("SELECT A LANGUAGE", &["language"]),
    (
        "TRANSLATE MESSAGES",
        &[
            "translator",
            "libretranslate_url",
            "libretranslate_key",
            "deepl_key",
            "google_translate_key",
            "translate_to",
            "translate_sent",
            "translate_sent_to",
        ],
    ),
    ("Show desktop notifications", &["notifications"]),
    ("Show in-app notifications", &["in_app_notifications"]),
    ("Enable Unread Message Badge", &["unread_badge"]),
    ("Enable Taskbar Flashing", &["taskbar_flashing"]),
    ("Focus Mode", &["focus_mode"]),
    ("HOW LONG NOTIFICATIONS SHOW", &["notice_time"]),
    ("Friend Gaming Activity", &["friend_games"]),
    ("Warn before a Boost ends", &["boost_ending"]),
    ("NEW SERVERS", &["new_servers"]),
    ("Notifications", &["speak_notifications", "taskbar_places"]),
    ("Copy the settings every day", &["settings_copies"]),
    ("APP ICON", &["custom_icon"]),
    ("Close to tray", &["close_to_tray"]),
    ("Allow multiple windows", &["multiple_windows"]),
    (
        "Allow discord.com to open links in BACKCORD",
        &["discord_pages"],
    ),
    ("Detailed logs", &["detailed_logs"]),
    ("Smaller pictures on disk", &["smaller_previews"]),
    ("LOCAL ACCESS", &["rpc_inviters", "activity_grants"]),
    ("CUSTOM GAMES", &["game_executables"]),
    ("Per-game settings", &["per_game", "per_game_rules"]),
    (
        "Status while playing",
        &["status_while_playing", "playing_status"],
    ),
    (
        "ACTIVITIES SHOWN",
        &[
            "ignored_activities",
            "allowed_activities",
            "only_allowed_activities",
        ],
    ),
    ("Check for updates automatically", &["check_for_updates"]),
    ("Update nightlies", &["update_nightlies"]),
    ("Use a proxy", &["proxy_on", "proxy"]),
    ("ENCRYPTED DNS", &["dns", "dns_custom"]),
    (
        "App Lock",
        &["app_lock", "app_lock_password_hash", "app_lock_after"],
    ),
    ("Invisible Characters", &["invisible_chars"]),
    ("Suspicious Files", &["suspicious_files"]),
    ("Image Metadata", &["strip_metadata"]),
    ("Anonymous File Names", &["anonymous_names"]),
    ("Scam Links", &["scam_links"]),
    ("Encrypted Messages", &["encrypted_messages"]),
    ("Private Bookmarks", &["private_bookmarks"]),
    ("OpSec Autocorrect", &["opsec"]),
    ("Encrypted Archives", &["encrypted_archives"]),
    ("Anon.li Drop", &["anonli", "anonli_api_key", "anonli_days"]),
    ("Clean Delete", &["clean_delete"]),
    ("ATTACHMENTS AND EMBEDS", &["block_embeds", "embed_domains"]),
    (
        "NETWORK PROTECTION",
        &[
            "firewall",
            "firewall_blocked_urls",
            "firewall_allowed_urls",
            "firewall_wildcards",
            "firewall_blocked_patterns",
            "firewall_allowed_patterns",
            "firewall_log_blocks",
        ],
    ),
    (
        "REQUEST LOG",
        &["request_log", "request_log_retention", "request_log_limit"],
    ),
    (
        "MICROPHONE AND MEDIA",
        &[
            "allow_camera",
            "allow_microphone",
            "allow_screen",
            "block_mic_outside_calls",
            "ptt_release_on_blur",
        ],
    ),
    ("PUSH-TO-TALK TIME LIMIT", &["ptt_limit"]),
    ("LINKS", &["block_unsafe_links"]),
    ("OPEN LINKS IN", &["links_browser", "links_browser_path"]),
    ("Data Saver", &["data_saver", "data_month"]),
    ("Battery mode", &["battery_mode"]),
    ("Note slow frames for a week", &["slow_frames"]),
    (
        "Backy Send Trail",
        &[
            "send_trail",
            "send_trail_target",
            "send_trail_protect_dms",
            "send_trail_protected_channels",
            "send_trail_protected_users",
            "backy_activity_button",
        ],
    ),
    (
        "Backy Presence Lab",
        &["presence_lab", "presence_lab_presence"],
    ),
    (
        "Backy Scanner",
        &[
            "mutual_scanner",
            "mutual_scanner_servers",
            "mutual_scanner_bots",
            "mutual_scanner_skip_friends",
        ],
    ),
    (
        "Stalking",
        &[
            "stalking",
            "stalking_warned",
            "stalking_switches",
            "stalking_targets",
        ],
    ),
];

/// The settings in a plug-in's dialog or its card, by the key of its switch.
const PLUGINS: &[(&str, &[&str])] = &[
    (
        "one_ping",
        &["one_ping_places", "one_ping_mentions", "one_ping_excluded"],
    ),
    ("message_notifier", &["notify_people"]),
    ("silence_users", &["silenced_people"]),
    (
        "bypass_dnd",
        &[
            "bypass_dnd_users",
            "bypass_dnd_channels",
            "bypass_dnd_servers",
        ],
    ),
    ("quiet_hours", &["quiet_from", "quiet_to", "quiet_popups"]),
    (
        "keyword_notify",
        &[
            "keywords",
            "keyword_pattern",
            "keyword_case",
            "keyword_ignore_bots",
            "keyword_ignore_own",
            "keyword_excluded",
        ],
    ),
    ("anti_ping", &["anti_ping_servers", "anti_ping_users"]),
    ("gif_collections_on", &["gif_collections"]),
    ("hide_media", &["hidden_media"]),
    ("sticker_blocker", &["blocked_stickers"]),
    ("trigger_warning", &["trigger_words"]),
    ("modes_on", &["modes"]),
    ("profile_sets", &["profile_set_list"]),
    ("stream_bitrate_on", &["stream_bitrate"]),
    ("custom_stream_preview_on", &["custom_stream_preview"]),
    ("soundpad", &["soundpad_sounds"]),
    (
        "status_cycler",
        &["status_cycler_statuses", "status_cycler_minutes"],
    ),
    ("virtual_camera", &["virtual_camera_file"]),
    ("hide_servers", &["hidden_servers", "hidden_servers_folder"]),
    ("server_pinner", &["pinned_servers"]),
    ("unread_count_badge", &["unread_count_muted"]),
    (
        "auto_translate",
        &["auto_translate_rooms", "auto_translate_people"],
    ),
    ("chatwin", &["chatwin_restore", "chatwin_on_top"]),
    ("floating_notes", &["notes_by_room"]),
    ("keyboard_sounds", &["keyboard_switch", "keyboard_volume"]),
    ("sound_triggers", &["sound_trigger_words"]),
    ("husk", &["husk_emoji"]),
    ("punishment_commands", &["punish_prefix"]),
    ("better_ban_reasons", &["ban_reasons"]),
    ("client_block", &["client_blocked"]),
    ("solo_audio", &["solo_people"]),
    ("universal_volume", &["universal_volume_level"]),
    ("ignore_calls", &["ignored_callers"]),
    ("status_presets_on", &["status_presets"]),
    ("timezones", &["user_timezones"]),
    ("custom_user_colors", &["user_colors"]),
    ("quick_reactions_on", &["quick_reactions"]),
    ("content_warning", &["content_warned"]),
    ("url_highlighter", &["url_patterns"]),
    ("emoji_whitelist_on", &["emoji_whitelist"]),
    ("block_keywords", &["blocked_words"]),
    ("custom_commands_on", &["custom_commands", "reply_blanks"]),
    ("signature_on", &["signature"]),
    ("word_guard", &["word_guard_words", "word_guard_blocks"]),
    (
        "secret_guard",
        &[
            "secret_guard_tokens",
            "secret_guard_keys",
            "secret_guard_private_keys",
            "secret_guard_cards",
            "secret_guard_passwords",
            "secret_guard_blocks",
            "secret_guard_patterns",
        ],
    ),
    (
        "undo_send",
        &["undo_send_secs", "undo_send_custom", "undo_send_written"],
    ),
    (
        "confirm_mentions",
        &[
            "confirm_mentions_always",
            "confirm_mentions_roles",
            "confirm_mentions_roles_over",
        ],
    ),
    ("message_burst", &["message_burst_secs"]),
    (
        "voice_alerts",
        &[
            "voice_alerts_friends",
            "voice_alert_people",
            "voice_alerts_together",
            "voice_alerts_anywhere",
        ],
    ),
    ("typing_alerts", &["typing_alert_names"]),
    (
        "status_alerts",
        &[
            "status_alerts_friends",
            "status_alerts_friend_events",
            "status_alert_people",
            "status_alerts_cooldown",
            "status_alerts_sound",
            "status_alerts_dnd",
        ],
    ),
    (
        "invite_defaults",
        &["invite_default_age", "invite_default_uses"],
    ),
    (
        "auto_theme",
        &[
            "day_theme",
            "night_theme",
            "day_from",
            "night_from",
            "seasons",
        ],
    ),
    ("timed_messages", &["timed_after"]),
    ("click_actions", &["click_double", "click_delete"]),
    (
        "reply_ping_control",
        &["reply_ping_mode", "reply_ping_always", "reply_ping_never"],
    ),
    ("silent_toggle", &["silent_toggle_stays"]),
    ("text_replace", &["text_replace_rules"]),
    ("send_timestamps", &["timestamp_keys"]),
    ("local_decoration_on", &["local_decoration"]),
    (
        "larpcord",
        &["larpcord_button", "larpcord_profiles", "larpcord_saved"],
    ),
    (
        "summon_henchmen",
        &[
            "henchmen_skip",
            "henchmen_stay",
            "henchmen_camera",
            "henchmen_live",
            "henchmen_voice_status",
        ],
    ),
    ("show_me_your_name", &["name_format"]),
    (
        "staff_tags",
        &["staff_owner", "staff_admin", "staff_moderator"],
    ),
    ("auto_zip", &["auto_zip_types"]),
    (
        "file_hosts",
        &[
            "file_host",
            "file_host_url",
            "file_host_token",
            "file_host_field",
            "file_host_link",
        ],
    ),
    (
        "message_logger",
        &[
            "message_logger_own",
            "message_log_keep",
            "message_log_files",
            "message_log_space",
            "message_log_ignore_bots",
            "message_log_users",
            "message_log_channels",
            "message_log_servers",
            "ghost_ping_alert",
        ],
    ),
    (
        "auto_voice_status",
        &[
            "auto_voice_status_text",
            "auto_voice_status_plain",
            "auto_voice_status_learn",
            "auto_voice_status_excluded",
        ],
    ),
    ("custom_activity", &["custom_activity_data"]),
    ("emulated_platform", &["emulated_platform_last"]),
    ("music_presence", &["music_presence_data"]),
    ("auto_delete", &["auto_delete_after", "auto_delete_since"]),
    (
        "auto_bump",
        &["auto_bump_channel", "auto_bump_last", "auto_bump_user"],
    ),
    (
        "relationship_notifier",
        &[
            "relationship_friends",
            "relationship_requests",
            "relationship_groups",
            "relationship_servers",
            "relationship_offline",
        ],
    ),
    (
        "fake_nitro",
        &[
            "fake_nitro_size",
            "fake_nitro_masked",
            "fake_nitro_received",
        ],
    ),
    (
        "badge_spoofer",
        &[
            "badge_spoofer_badges",
            "badge_spoofer_houses",
            "badge_spoofer_nitros",
            "badge_spoofer_boosts",
            "badge_spoofer_house",
            "badge_spoofer_nitro",
            "badge_spoofer_boost",
            "badge_spoofer_real",
        ],
    ),
    ("questify", &["questify_settings"]),
    ("view_icons", &["icon_format", "icon_size"]),
    (
        "stream_proof",
        &[
            "stream_proof_location",
            "stream_proof_blackout",
            "stream_proof_blur",
            "stream_proof_auto",
            "stream_proof_programs",
            "stream_proof_private",
            "stream_proof_quiet",
        ],
    ),
    ("sysplus_keep_awake", &["sysplus_awake_display"]),
    ("share_typing", &["hide_others_typing"]),
    ("room_mode", &["room_places", "room_reverb"]),
    ("auto_purge_on", &["auto_purges"]),
];

/// The [`ROWS`] only Windows' pages have: elsewhere nothing reads what they
/// set, and no search may find them.
const WINDOWS_ONLY: &[&str] = &["Window corner roundness", "Decode streams with the GPU"];

/// The settings that aren't in Settings, and why.
const ELSEWHERE: &[(&str, &[&str])] = &[
    (
        "Kept by the window as it's used",
        &[
            "first_version",
            "seen_new",
            "first_guide",
            "open_folders",
            "collapsed",
            "last_voice",
            "lost_call",
            "hushed",
            "game_before",
            "boost_warned",
            "channel_tabs",
            "split_chat_room",
            "placement",
            "video_windows",
            "channels",
            "reactions",
            "sticker_uses",
            "search_history",
            "command_uses",
            "mq2_places",
            "ignored_devices",
            "headsets_told",
            "call_summaries",
            "stream_moments",
            "stage_welcomed",
            "skipped_update",
            "dismissed_update",
            "announced_update",
            "ran_before",
            "compared_programs",
            "image_framings",
            "quest_bar_closed",
        ],
    ),
    (
        "Dragged or folded where they show",
        &[
            "sidebar_width",
            "members_width",
            "aside_width",
            "split_chat_width",
            "picker_width",
            "folded_plugin_groups",
            "folded_settings",
            "folded_picker",
            "members_hidden",
            "profile_panel_hidden",
            "activity_cards_hidden",
        ],
    ),
    (
        "Chosen in the lists, the inbox and the picker they're of",
        &[
            "pinned",
            "mention_filters",
            "dm_folders",
            "wishlist_order",
            "friends_list",
            "sticker_favorites",
            "skin_tone",
        ],
    ),
    (
        "Answers to a question asked once",
        &[
            "trusted_domains",
            "age_restricted_servers",
            "spoiler_channels",
            "dave_verified",
            "publish_bump_hidden",
            "skip_call_prompt",
            "skip_switch_prompt",
            "boost_help_hidden",
        ],
    ),
    (
        "Set in the call, its menus and its dock",
        &[
            "unmute_on_join",
            "deafen_on_join",
            "stream_without_sound",
            "stream_pause_picture",
            "stream_pause_heard",
            "stream_pause_locked",
            "stream_camera",
            "stream_camera_corner",
            "stream_camera_size",
            "stream_ink_tool",
            "stream_ink_colour",
            "stream_ink_width",
            "stream_ink_stays",
            "stream_app",
            "effects_bypassed_people",
            "volumes",
            "stream_volumes",
            "pitches",
            "muted_people",
            "soundboard_muted_people",
            "video_off_people",
            "video_on_people",
            "stream_muted_people",
            "show_self_video",
            "show_non_video",
            "hide_tile_names",
            "receive_height",
            "receive_fps",
            "stream_shares",
            "upscale_sharpness",
            "ai_upscale_strength",
        ],
    ),
    (
        "The players' own volumes",
        &["audio_volume", "audio_muted", "video_volume", "video_muted"],
    ),
    (
        "On the Updates page, only where BACKCORD replaces itself",
        &["update_goes_back"],
    ),
    (
        "Read no more, kept so an older BACKCORD finds them",
        &["show_idle", "platform_indicators"],
    ),
];

/// `app`'s settings as `layout.json` would have all of them.
fn written(app: &App) -> Map<String, Value> {
    match serde_json::to_value(&app.layout).expect("a layout serializes") {
        Value::Object(keys) => keys,
        other => panic!("a layout is an object, not {other}"),
    }
}

/// What the switch of each plug-in's card changes: the key of
/// `layout.json`, and the names of the cards that do.
fn switched(app: &mut App) -> BTreeMap<String, Vec<String>> {
    let mut by_key: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut done: BTreeSet<String> = BTreeSet::new();
    let mut before = written(app);
    // Twice: a card another one's switch turned meanwhile flips the second
    // time.
    for _ in 0..2 {
        for card in crate::settings::plugin_switches(app.ctx()) {
            if done.contains(&card.name) {
                continue;
            }
            let _ = app.settings_apply(Event::Pref(card.flip));
            let after = written(app);
            for (key, _) in after
                .iter()
                .filter(|(key, value)| before.get(*key) != Some(*value))
            {
                by_key
                    .entry(key.clone())
                    .or_default()
                    .push(card.name.clone());
                done.insert(card.name.clone());
            }
            before = after;
        }
    }
    by_key
}

#[test]
fn every_setting_is_found_and_has_its_italian() {
    let (mut app, _folder) = preview();
    change(&mut app, |state| state.discord_linked = true);
    let platform = Platform {
        autostart: Some(false),
    };
    // Every page there is, not the preview's few; only laid out so, as
    // nothing here may think it's on Discord.
    app.client.app.state.preview = false;
    let index = crate::settings::index(platform, app.ctx());
    let cards: BTreeSet<String> = index.cards().into_iter().map(|card| card.name).collect();
    let mut found: BTreeSet<String> = index.rows().into_iter().map(|row| row.label).collect();
    for (page, title, _) in crate::settings::pages() {
        if index.finds(page) {
            found.insert(title.to_owned());
        }
    }
    app.client.app.state.preview = true;
    let keys: Vec<String> = written(&app).keys().cloned().collect();
    let switches = switched(&mut app);

    let mut wrong = Vec::new();
    for (label, keys) in ROWS {
        let here = cfg!(windows) || !WINDOWS_ONLY.contains(label);
        if here && !found.contains(*label) {
            wrong.push(format!("no search finds {label:?}, for {keys:?}"));
        }
        if !here && found.contains(*label) {
            wrong.push(format!("{label:?} is found, and only Windows has it"));
        }
        if !i18n::known(label) {
            wrong.push(format!("{label:?} has no Italian"));
        }
    }
    for (switch, keys) in PLUGINS {
        if !switches.contains_key(*switch) {
            wrong.push(format!("no plug-in's switch is {switch}, for {keys:?}"));
        }
    }
    for card in switches.values().flatten() {
        if !cards.contains(card) {
            wrong.push(format!("no search finds the plug-in {card:?}"));
        }
        if !i18n::known(card) {
            wrong.push(format!("the plug-in {card:?} has no Italian"));
        }
    }

    let named: BTreeSet<&str> = ROWS
        .iter()
        .chain(PLUGINS)
        .chain(ELSEWHERE)
        .flat_map(|(_, keys)| keys.iter().copied())
        .collect();
    for key in &keys {
        // What's written in a plug-in's dialog goes by its switches' map.
        let map = match key.as_str() {
            "tweak_texts" => Some("tweaks".to_owned()),
            key => key.strip_suffix("_text").map(|map| format!("{map}_on")),
        };
        let has = |key: &str| named.contains(key) || switches.contains_key(key);
        if !has(key) && !map.is_some_and(|map| has(&map)) {
            wrong.push(format!(
                "{key} is set nowhere: name it in ROWS, PLUGINS or ELSEWHERE"
            ));
        }
    }
    for key in named {
        if !keys.iter().any(|kept| kept == key) {
            wrong.push(format!("{key} is no setting"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
