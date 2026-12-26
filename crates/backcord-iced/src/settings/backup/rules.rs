//! What Settings Backup may take from a file, setting by setting. A file
//! may be someone else's, so nothing is taken unless it's named here:
//! [`Rule::Safe`] settings are restored as they are, [`Rule::Ask`] ones
//! (what acts by itself, opens a door on this computer, weakens a
//! protection, or names a place) wait for a choice each, off until made, and
//! [`Rule::Here`] ones never leave this computer nor come to it: a program
//! or library BACKCORD starts, and an address a secret kept here is sent to.
//! A setting named nowhere is taken as `Here`, and this module's tests fail
//! until it's named.

use Rule::{Ask, Here, Safe};

/// What a backup may do with a setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Safe,
    Ask,
    Here,
}

/// The settings kept as a map of plugins: each plugin's switch in `on`, and
/// its settings as written in `text` (some keep a choice in `on` too).
struct Family {
    on: &'static str,
    text: &'static str,
    plugins: &'static [Plugin],
}

/// A plugin's key, its switch's rule, and its settings with theirs; a key
/// ending in `*` is every one that begins so.
type Plugin = (&'static str, Rule, &'static [(&'static str, Rule)]);

const FAMILIES: &[Family] = &[
    Family {
        on: "tools_on",
        text: "tools_text",
        plugins: &[
            (
                "webhook_send",
                Safe,
                &[
                    ("webhook_url", Here),
                    ("webhook_username", Safe),
                    ("webhook_avatar", Safe),
                    ("webhook_history", Here),
                ],
            ),
            (
                "embed_builder",
                Safe,
                &[
                    ("embed_title", Safe),
                    ("embed_description", Safe),
                    ("embed_url", Safe),
                    ("embed_color", Safe),
                    ("embed_author", Safe),
                    ("embed_footer", Safe),
                    ("embed_image", Safe),
                    ("embed_thumbnail", Safe),
                ],
            ),
            (
                "calendar",
                Safe,
                &[("calendar_events", Safe), ("calendar_remind", Safe)],
            ),
            ("member_export", Safe, &[("member_export_profiles", Safe)]),
            ("fetch_timer", Safe, &[]),
            ("message_stats", Safe, &[("message_goal", Safe)]),
            (
                "obs_remote",
                Ask,
                &[
                    ("obs_port", Safe),
                    ("obs_password", Here),
                    ("obs_scene", Safe),
                ],
            ),
            ("plugin_stars", Safe, &[]),
            ("recent_dms", Safe, &[]),
            ("search_utility", Safe, &[]),
            (
                "socket",
                Ask,
                &[("socket_port", Ask), ("socket_token", Here)],
            ),
            (
                "surveillance",
                Ask,
                &[("watch_people", Ask), ("watch_servers", Ask)],
            ),
            ("plugin_installer", Safe, &[]),
        ],
    },
    Family {
        on: "presence_on",
        text: "presence_text",
        plugins: &[
            ("dearrow", Safe, &[]),
            (
                "wellbeing",
                Safe,
                &[("wellbeing_break_minutes", Safe), ("wellbeing_day", Here)],
            ),
            (
                "media_status",
                Ask,
                &[
                    ("jellyfin_url", Here),
                    ("jellyfin_key", Here),
                    ("jellyfin_user", Here),
                    ("plex_url", Here),
                    ("plex_token", Here),
                    ("plex_user", Here),
                ],
            ),
            (
                "navidrome_rpc",
                Ask,
                &[
                    ("navidrome_url", Here),
                    ("navidrome_user", Here),
                    ("navidrome_password", Here),
                ],
            ),
            (
                "rich_presence",
                Ask,
                &[
                    ("abs_url", Here),
                    ("abs_token", Here),
                    ("abs_user", Here),
                    ("statsfm_user", Ask),
                    ("osu_address", Here),
                ],
            ),
            ("soundcloud_rpc", Ask, &[("soundcloud_browsers", Ask)]),
            ("better_activities", Safe, &[]),
            ("rpc_editor", Ask, &[("rpc_editor_rules", Ask)]),
            ("rpc_mirror", Ask, &[]),
            ("spotify_activity_toggle", Safe, &[("spotify_hidden", Safe)]),
            ("steam_status_sync", Ask, &[]),
        ],
    },
    Family {
        on: "mp1_on",
        text: "mp1_text",
        plugins: &[
            ("collapse_repeats", Safe, &[("repeats_secs", Safe)]),
            ("hide_unusable", Safe, &[]),
            ("tenor_gif", Safe, &[]),
            ("embed_links", Safe, &[("embed_host", Ask)]),
            ("animated_messages", Safe, &[("animated_ms", Safe)]),
            ("hide_embed_links", Safe, &[]),
            ("sticker_preview", Safe, &[]),
            ("sticker_size", Safe, &[]),
            ("double_send", Safe, &[("double_secs", Safe)]),
            ("wrong_channel", Safe, &[("wrong_secs", Safe)]),
            ("zalgo", Safe, &[("zalgo_marks", Safe)]),
            ("hidden_emoji", Safe, &[]),
            ("search_reply", Safe, &[]),
            (
                "auto_spoiler",
                Safe,
                &[
                    ("spoiler_pictures", Safe),
                    ("spoiler_videos", Safe),
                    ("spoiler_all", Safe),
                    ("spoiler_where", Safe),
                ],
            ),
        ],
    },
    Family {
        on: "mp2_on",
        text: "mp2_text",
        plugins: &[
            ("ansi_colours", Safe, &[]),
            ("custom_quote", Safe, &[("quote_format", Safe)]),
            ("external_editor", Safe, &[("editor_command", Here)]),
            ("highlight_words", Safe, &[("highlight_colour", Safe)]),
            ("local_message_edit", Safe, &[]),
            (
                "skip_confirmations",
                Ask,
                &[("keep_delete_question", Ask), ("keep_block_question", Ask)],
            ),
            (
                "confirm_first",
                Safe,
                &[
                    ("no_reaction_question", Safe),
                    ("no_call_question", Safe),
                    ("confirm_reaction_days", Safe),
                ],
            ),
            ("script_badge", Safe, &[("scripts_read", Safe)]),
            ("greentext", Safe, &[]),
            ("bridge_names", Safe, &[("bridge_origins", Safe)]),
            ("autosave_files", Ask, &[("autosave_folder", Ask)]),
            ("colour_text", Safe, &[]),
        ],
    },
    Family {
        on: "mp3_on",
        text: "mp3_text",
        plugins: &[
            ("small_window", Safe, &[]),
            ("date_viewer", Safe, &[("date_seconds", Safe)]),
            ("account_zoom", Safe, &[("zoom:*", Safe)]),
            ("chat_bubbles", Safe, &[]),
            ("server_labels", Safe, &[]),
            ("confetti", Safe, &[("confetti_words", Safe)]),
            ("color_labels", Safe, &[("label:*", Safe)]),
            (
                "muted_badges",
                Safe,
                &[
                    ("muted_no_channel_mentions", Safe),
                    ("muted_no_server_mentions", Safe),
                    ("muted_server_unread", Safe),
                    ("muted_server_voice", Safe),
                ],
            ),
            ("gif_roulette", Safe, &[]),
            ("audio_scope", Safe, &[]),
        ],
    },
    Family {
        on: "mp4_on",
        text: "mp4_text",
        plugins: &[
            ("call_sleep_timer", Ask, &[("sleep_minutes", Ask)]),
            ("input_mode_per_channel", Ask, &[("input_mode:*", Ask)]),
            ("unmirrored_camera", Safe, &[]),
            (
                "sort_friends_by_date",
                Safe,
                &[("friends_order", Safe), ("friends_dates_hidden", Safe)],
            ),
            ("change_hypesquad", Safe, &[]),
            ("fake_connections", Safe, &[]),
            (
                "local_fakes",
                Safe,
                &[
                    ("fake_verified_servers", Safe),
                    ("fake_request_count", Safe),
                ],
            ),
            ("forum_new_first", Safe, &[]),
            ("automod_context", Safe, &[]),
        ],
    },
    Family {
        on: "mp5_on",
        text: "mp5_text",
        plugins: &[
            ("backread", Safe, &[("backread_count", Safe)]),
            ("invidious", Ask, &[("invidious_instance", Ask)]),
            ("lookalike", Safe, &[]),
            ("private_info", Safe, &[]),
            (
                "mention_shield",
                Safe,
                &[
                    ("mention_shield_count", Safe),
                    ("mention_shield_spares_everyone", Safe),
                ],
            ),
            ("gift_redeem", Ask, &[("gift_webhook", Here)]),
        ],
    },
    Family {
        on: "mp6_on",
        text: "mp6_text",
        plugins: &[
            ("discord_status", Safe, &[("status_over", Safe)]),
            ("world_clock", Safe, &[("clock_zones", Safe)]),
            ("voice_export", Ask, &[("voice_path", Ask)]),
            ("spotify_copy", Safe, &[]),
            ("colour_picker", Safe, &[]),
        ],
    },
    Family {
        on: "mq1_on",
        text: "mq1_text",
        plugins: &[
            ("upload_details", Safe, &[]),
            (
                "image_lens",
                Safe,
                &[("lens_zoom", Safe), ("lens_size", Safe)],
            ),
            ("fake_messages", Safe, &[]),
            ("odd_images", Safe, &[]),
            (
                "gif_provider",
                Safe,
                &[("gif_from", Safe), ("tenor_key", Here), ("giphy_key", Here)],
            ),
            ("image_commands", Safe, &[]),
            ("image_markup", Safe, &[]),
        ],
    },
    Family {
        on: "mq2_on",
        text: "mq2_text",
        plugins: &[
            ("auto_code_block", Safe, &[]),
            ("reading_place", Safe, &[]),
            ("json_tree", Safe, &[]),
            ("math_preview", Safe, &[]),
            ("buzz", Safe, &[("buzz_sound", Safe), ("buzz_shake", Safe)]),
            ("image_folder", Safe, &[("folder", Ask)]),
            (
                "gif_converter",
                Safe,
                &[("gif_side", Safe), ("gif_fps", Safe)],
            ),
        ],
    },
    Family {
        on: "mq3_on",
        text: "mq3_text",
        plugins: &[
            ("reply_quote", Safe, &[]),
            ("speech_file", Safe, &[("speech_voice", Safe)]),
            ("gif_frames", Safe, &[]),
            (
                "mermaid",
                Safe,
                &[("mermaid_server", Ask), ("mermaid_look", Safe)],
            ),
            ("game_mentions", Safe, &[]),
            ("saved_groups", Safe, &[]),
        ],
    },
    Family {
        on: "mq4_on",
        text: "mq4_text",
        plugins: &[
            ("anime_search", Safe, &[("anime_source", Safe)]),
            ("aurora", Ask, &[("aurora_port", Ask)]),
            ("dm_by_id", Safe, &[]),
            ("ocr", Safe, &[("ocr_language", Ask)]),
            ("music_preview", Safe, &[]),
            ("stream_deck", Ask, &[]),
            ("mcp", Ask, &[("mcp_port", Ask), ("mcp_token", Here)]),
        ],
    },
    Family {
        on: "mq5_on",
        text: "mq5_text",
        plugins: &[
            ("regex_tester", Safe, &[]),
            (
                "api_explorer",
                Safe,
                &[("api_method", Ask), ("api_path", Ask), ("api_body", Ask)],
            ),
            ("bot_stats", Safe, &[]),
            ("image_compare", Safe, &[]),
            (
                "lyric_status",
                Ask,
                &[("lyrics_mark", Ask), ("lyrics_before", Here)],
            ),
            ("media_controls", Safe, &[]),
            ("archive", Ask, &[("archive_room", Ask)]),
        ],
    },
    Family {
        on: "mq6_on",
        text: "mq6_text",
        plugins: &[
            ("soundboard_log", Safe, &[]),
            (
                "priority_ducking",
                Safe,
                &[("duck_step", Safe), ("duck_levels", Safe)],
            ),
            ("network_diagnostic", Safe, &[]),
        ],
    },
    Family {
        on: "mq7_on",
        text: "mq7_text",
        plugins: &[
            (
                "stream_crop",
                Safe,
                &[("crop_shape", Safe), ("crop_cameras", Safe)],
            ),
            (
                "camera_image",
                Safe,
                &[("exposure", Safe), ("saturation", Safe)],
            ),
            ("place_sounds", Safe, &[("sound:*", Safe)]),
            (
                "trophies",
                Safe,
                &[("trophy:*", Here), ("trophy_friend", Safe)],
            ),
            ("thumbar", Safe, &[]),
        ],
    },
    Family {
        on: "mq8b_on",
        text: "mq8b_text",
        plugins: &[
            ("channel_stats", Safe, &[]),
            ("channel_preview", Safe, &[("preview_count", Safe)]),
            ("summaries", Safe, &[]),
            ("server_hub", Safe, &[]),
            ("local_roles", Safe, &[("roles:*", Safe)]),
            (
                "profile_music",
                Safe,
                &[
                    ("music_source", Ask),
                    ("music_volume", Safe),
                    ("music_start", Safe),
                    ("music_fade", Safe),
                    ("music_loop", Safe),
                ],
            ),
        ],
    },
    Family {
        on: "mq9_on",
        text: "mq9_text",
        plugins: &[
            (
                "custom_menu",
                Ask,
                &[("menu_label_*", Ask), ("menu_action_*", Ask)],
            ),
            ("share_setup", Safe, &[("share_pictures", Safe)]),
            (
                "channel_bridge",
                Ask,
                &[("bridge_sources_*", Ask), ("bridge_webhook_*", Here)],
            ),
            (
                "giveaway_joiner",
                Ask,
                &[("giveaway_only_tell", Ask), ("giveaway_servers", Ask)],
            ),
            ("mod_import", Safe, &[]),
            (
                "soften",
                Safe,
                &[
                    ("soften_count", Safe),
                    ("llm_url", Here),
                    ("llm_model", Ask),
                    ("llm_api_key", Here),
                    ("llm_prompt", Ask),
                ],
            ),
        ],
    },
    Family {
        on: "mq10_on",
        text: "mq10_text",
        plugins: &[
            (
                "focus_ring",
                Safe,
                &[("focus_colour", Safe), ("focus_width", Safe)],
            ),
            ("settings_theme", Safe, &[("settings_dim", Safe)]),
            ("nitro_themes", Safe, &[("nitro_preset", Safe)]),
            ("wallpaper_colours", Safe, &[("wall_source", Safe)]),
            (
                "window_material",
                Safe,
                &[("material", Safe), ("material_solid", Safe)],
            ),
            ("controller", Safe, &[]),
        ],
    },
    Family {
        on: "mq11_on",
        text: "mq11_text",
        plugins: &[
            ("cli_actions", Ask, &[]),
            ("authenticator", Safe, &[("totp_keys", Here)]),
            (
                "memory_ceiling",
                Ask,
                &[("memory_mb", Ask), ("memory_hard", Ask)],
            ),
            ("startup_integrity", Safe, &[]),
            (
                "vless_tunnel",
                Ask,
                &[
                    ("vless_link", Here),
                    ("vless_xray", Here),
                    ("vless_port", Ask),
                ],
            ),
        ],
    },
    Family {
        on: "mr1_on",
        text: "mr1_text",
        plugins: &[
            (
                "double_call",
                Ask,
                &[("double_account", Ask), ("double_muted", Ask)],
            ),
            ("mic_vst", Ask, &[("vst_list", Here)]),
            ("quiet_call", Safe, &[]),
            (
                "voice_relay",
                Ask,
                &[("relay_mode", Ask), ("relay_server", Here)],
            ),
        ],
    },
    Family {
        on: "mr2_on",
        text: "mr2_text",
        plugins: &[
            ("hide_eyes", Safe, &[("eyes_picture", Ask)]),
            (
                "browser_share",
                Ask,
                &[
                    ("share_port", Ask),
                    ("share_key", Here),
                    ("share_password", Here),
                    ("share_fps", Ask),
                ],
            ),
            ("youtube_ad_block", Safe, &[]),
            ("page_preview", Ask, &[]),
        ],
    },
    Family {
        on: "mr3_on",
        text: "mr3_text",
        plugins: &[
            ("animated_background", Safe, &[("fx_*", Safe)]),
            ("messenger_skin", Safe, &[("msn_*", Safe)]),
            ("retro_discord", Safe, &[("retro_*", Safe)]),
            ("idle_games", Safe, &[]),
            (
                "plugin_playground",
                Safe,
                &[("play_name", Safe), ("play_perms", Ask), ("play_code", Ask)],
            ),
        ],
    },
    Family {
        on: "mr4_on",
        text: "mr4_text",
        plugins: &[
            ("script_cli", Ask, &[]),
            ("headless", Ask, &[("panel_port", Ask), ("panel_bind", Ask)]),
            ("folder_mirror", Ask, &[("mirror_folder", Ask)]),
            (
                "irc_bridge",
                Ask,
                &[
                    ("irc_port", Ask),
                    ("irc_password", Here),
                    ("irc_rules", Ask),
                    ("irc_history", Ask),
                ],
            ),
        ],
    },
    Family {
        on: "mr5_on",
        text: "mr5_text",
        plugins: &[
            ("bot_manager", Safe, &[("bots", Here)]),
            ("dev_portal", Safe, &[]),
        ],
    },
    Family {
        on: "look_on",
        text: "look_text",
        plugins: &[
            ("custom_folder_icons", Safe, &[("folder_icon:*", Ask)]),
            (
                "font_loader",
                Safe,
                &[("font_family", Safe), ("font_applied", Safe)],
            ),
            ("freeze_presence", Safe, &[("freeze_all_online", Safe)]),
            ("living_accent", Safe, &[]),
            ("metadata_scanner", Safe, &[]),
            ("panel_layout", Safe, &[("panel_*", Safe)]),
            ("smooth_messages", Safe, &[]),
            ("typing_settings", Safe, &[("caret_*", Safe)]),
            ("invisible_chat", Safe, &[("invisible_passwords", Here)]),
            ("login_with_qr", Safe, &[]),
            ("password_protect", Here, &[("locked_places", Here)]),
            (
                "emoji_packs",
                Safe,
                &[("emojiplus_pack_file", Ask), ("emojiplus_pack", Safe)],
            ),
            (
                "twitch_emotes",
                Safe,
                &[
                    ("emojiplus_channels_typed", Safe),
                    ("emojiplus_channels", Safe),
                    ("emojiplus_emotes_reload", Safe),
                    ("emojiplus_emotes_loose", Safe),
                    ("emojiplus_emotes_any_case", Safe),
                ],
            ),
        ],
    },
    Family {
        on: "people_plus",
        text: "",
        plugins: &[
            ("user_pfp", Safe, &[]),
            ("edit_users", Safe, &[]),
            ("disguise", Safe, &[]),
            ("friend_tags", Safe, &[]),
            ("streaks", Safe, &[]),
            ("user_messages_pronouns", Safe, &[]),
            ("message_listening_cover", Safe, &[]),
            ("server_profiles_toolbox", Safe, &[]),
            ("account_panel_server_profile", Safe, &[]),
            ("i_remember_you", Safe, &[]),
            ("better_image_editor", Safe, &[]),
            ("unlocked_avatar_zoom", Safe, &[]),
        ],
    },
    Family {
        on: "tweaks",
        text: "tweak_texts",
        plugins: &[
            ("custom_timestamps", Safe, &[]),
            ("hide_chat_buttons", Safe, &[]),
            ("irc_colors", Safe, &[]),
            ("loading_quotes", Safe, &[]),
            ("mac_buttons", Safe, &[]),
            ("plain_folder_icon", Safe, &[]),
            ("plugins_button", Safe, &[]),
            ("theme_switcher", Safe, &[]),
            ("window_title", Safe, &[]),
            ("home_typing", Safe, &[]),
            ("online_count", Safe, &[]),
            ("no_nitro_upsell", Safe, &[]),
            ("view_raw", Safe, &[]),
            ("decode_base64", Safe, &[]),
            ("unit_converter", Safe, &[]),
            ("search_selection", Safe, &[]),
            ("custom_idle", Safe, &[]),
            ("no_rpc", Safe, &[]),
            ("icon_export", Safe, &[]),
            ("bot_accounts", Safe, &[]),
        ],
    },
];

/// The risky plug-ins' two maps: every key asks.
const RISKY: [&str; 2] = ["risky_on", "risky_text"];

/// The settings of `layout.json` restored as they are.
const SAFE: &[&str] = &[
    "theme",
    "custom_themes",
    "colour_theme",
    "members_hidden",
    "focus_view",
    "developer_mode",
    "deafen_on_join",
    "collapse_long",
    "age_restricted_servers",
    "spoiler_channels",
    "publish_bump_hidden",
    "pinned",
    "mention_filters",
    "dm_folders",
    "wishlist_order",
    "friends_list",
    "profile_panel_hidden",
    "hide_blocked",
    "activity_cards_hidden",
    "sidebar_width",
    "members_width",
    "aside_width",
    "picker_width",
    "zoom",
    "system_title_bar",
    "sticker_favorites",
    "keybinds",
    "audio_volume",
    "audio_muted",
    "overlay",
    "noise_suppression",
    "noise_strength",
    "echo_reduction",
    "studio_voice",
    "studio_bitrate",
    "stereo_widener",
    "microphone_width",
    "microphone_pan",
    "microphone_bits",
    "stream_without_sound",
    "stream_app",
    "microphone_pitch",
    "microphone_rate",
    "input_sensitivity",
    "automatic_sensitivity",
    "input_custom",
    "custom_input",
    "attenuation",
    "stream_attenuation",
    "attenuate_speaking",
    "attenuate_others",
    "attenuation_spares",
    "quality_of_service",
    "persistent_codes",
    "push_to_talk_key",
    "push_to_talk_release_delay",
    "microphone_volume",
    "speaker_volume",
    "voice_limit",
    "voice_level",
    "voice_compressor",
    "voice_compressor_preset",
    "voice_deesser",
    "voice_denoise",
    "voice_denoise_low_latency",
    "voice_high_pass",
    "voice_high_pass_cutoff",
    "voice_gate",
    "voice_expander",
    "effects_bypassed_people",
    "volumes",
    "stream_volumes",
    "pitches",
    "muted_people",
    "soundboard_muted_people",
    "video_off_people",
    "video_on_people",
    "show_self_video",
    "show_non_video",
    "hide_tile_names",
    "stream_muted_people",
    "gpu_encoding",
    "gpu_decoding",
    "receive_height",
    "receive_fps",
    "upscale_sharpness",
    "ai_upscale_strength",
    "room_places",
    "room_reverb",
    "sound_volume",
    "each_sound",
    "sound_presets",
    "sound_preset",
    "gif_collections_on",
    "gif_collections",
    "quest_bar_closed",
    "office_preview",
    "fix_file_extensions",
    "copy_file_contents",
    "voice_download",
    "image_filename",
    "no_mosaic",
    "gif_transfer",
    "hide_media",
    "hidden_media",
    "sticker_blocker",
    "blocked_stickers",
    "trigger_warning",
    "trigger_words",
    "modes_on",
    "modes",
    "profile_sets",
    "profile_set_list",
    "twelve_hour_clock",
    "clock_seconds",
    "date_format",
    "text_size",
    "link_previews",
    "show_reactions",
    "spoilers",
    "official_style",
    "skin_tone",
    "compact",
    "boost_gems",
    "boost_help_hidden",
    "reply_ping",
    "strip_tracking",
    "share_typing",
    "spellcheck",
    "spellcheck_languages",
    "learned_words",
    "animate",
    "nameplates",
    "profile_effects",
    "decorations",
    "moving_cosmetics",
    "name_styles",
    "server_tags",
    "profile_frames",
    "language",
    "translate_to",
    "phoenix_animations",
    "menu_motion",
    "theme_system",
    "theme_system_dark",
    "theme_light",
    "theme_dark",
    "reduce_motion",
    "high_contrast",
    "saturation",
    "role_colours",
    "underline_links",
    "switch_marks",
    "group_space",
    "list_space",
    "notice_time",
    "speak_notifications",
    "taskbar_places",
    "detailed_logs",
    "flaming_buttons",
    "neon_icons",
    "neon_icons_glow",
    "neon_icons_mono",
    "neon_icons_colour",
    "avatar_neon",
    "avatar_neon_mono",
    "avatar_neon_glow",
    "avatar_neon_colour",
    "neon_glow",
    "glass_opacity",
    "glass_blur",
    "avatar_glow",
    "island",
    "perf_bar",
    "island_style",
    "island_opacity",
    "island_glow",
    "island_speed",
    "island_radius",
    "island_border",
    "island_color",
    "island_ink",
    "corners",
    "round",
    "backdrop_x",
    "backdrop_y",
    "backdrop_blur",
    "backdrop_opacity",
    "backdrop_off",
    "panel_blur",
    "menu_opacity",
    "menu_blur",
    "profile_blur",
    "window_corners",
    "notifications",
    "friend_games",
    "new_servers",
    "disable_all_sounds",
    "in_app_notifications",
    "unread_badge",
    "taskbar_flashing",
    "focus_mode",
    "message_notifier",
    "notify_people",
    "silence_users",
    "silenced_people",
    "one_ping",
    "one_ping_places",
    "one_ping_mentions",
    "one_ping_excluded",
    "bypass_dnd",
    "bypass_dnd_users",
    "bypass_dnd_channels",
    "bypass_dnd_servers",
    "quiet_hours",
    "quiet_from",
    "quiet_to",
    "quiet_popups",
    "keyword_notify",
    "keywords",
    "keyword_pattern",
    "keyword_case",
    "keyword_ignore_bots",
    "keyword_ignore_own",
    "keyword_excluded",
    "anti_ping",
    "anti_ping_servers",
    "anti_ping_users",
    "game_mode",
    "leave_alone_after",
    "gpu_low_power",
    "trim_memory",
    "close_to_tray",
    "multiple_windows",
    "show_hidden_channels",
    "sync_discord_reads",
    "show_idle",
    "game_executables",
    "status_while_playing",
    "playing_status",
    "ignored_activities",
    "allowed_activities",
    "only_allowed_activities",
    "voice_advanced",
    "hide_others_typing",
    "no_push_to_talk",
    "message_logger",
    "invisible_chars",
    "anonymous_names",
    "private_bookmarks",
    "anonli",
    "screen_share_alert",
    "silent_calls",
    "copy_anything",
    "voice_watch",
    "call_timer",
    "voice_channel_search",
    "friends_in_voice",
    "vc_panel_settings",
    "video_download",
    "new_channel_alerts",
    "hidden_flags",
    "name_history",
    "local_nicknames",
    "mark_users",
    "soundboard_everywhere",
    "bulk_actions",
    "free_voice_activity",
    "stream_bitrate_on",
    "stream_bitrate",
    "typing_friends",
    "anonli_days",
    "split_long_messages",
    "original_images",
    "reverse_image_search",
    "save_all_attachments",
    "zip_preview",
    "pdf_preview",
    "link_check",
    "picture_in_picture",
    "split_files",
    "shrink_files",
    "account_windows",
    "reveal_links",
    "long_as_file",
    "stream_peek",
    "hide_servers",
    "hidden_servers",
    "hidden_servers_folder",
    "server_pinner",
    "pinned_servers",
    "folded_plugin_groups",
    "folded_settings",
    "folded_picker",
    "unread_count_badge",
    "unread_count_muted",
    "message_peek",
    "user_voice_show",
    "channel_gallery",
    "chatwin",
    "chatwin_restore",
    "chatwin_on_top",
    "floating_notes",
    "notes_by_room",
    "fun_commands",
    "keyboard_sounds",
    "ui_rail_right",
    "ui_sidebar_right",
    "ui_card_top",
    "ui_voice_apart",
    "icon_pack",
    "keyboard_switch",
    "keyboard_volume",
    "moyai",
    "sound_triggers",
    "animalese",
    "husk",
    "snowfall",
    "cursor_buddy",
    "ghosted",
    "sound_trigger_words",
    "husk_emoji",
    "punishment_commands",
    "better_ban_reasons",
    "voice_chat_utilities",
    "staff_scanner",
    "punish_prefix",
    "ban_reasons",
    "client_block",
    "client_blocked",
    "fast_pfp",
    "always_expand_roles",
    "always_expand_profiles",
    "better_joined_date",
    "friendship_ranks",
    "no_profile_themes",
    "mutual_group_dms",
    "relationship_indicators",
    "user_notes",
    "user_flags",
    "better_role_dot",
    "last_online",
    "show_connections",
    "blur_nsfw",
    "open_in_app",
    "force_mono",
    "solo_audio",
    "solo_people",
    "universal_volume",
    "universal_volume_level",
    "stereo_guard",
    "ignore_calls",
    "ignored_callers",
    "camera_sounds",
    "fake_mute_detector",
    "disable_cameras",
    "voice_double_click",
    "full_avatar_tiles",
    "click_to_unmute",
    "random_voice",
    "mic_test_button",
    "record_mic",
    "bigger_stream_preview",
    "voice_buttons",
    "favorite_media",
    "collapsible_ui",
    "collapse_channels",
    "collapse_card",
    "status_presets_on",
    "status_presets",
    "timezones",
    "user_timezones",
    "custom_user_colors",
    "user_colors",
    "no_edited",
    "pin_icon",
    "word_count",
    "reply_timestamp",
    "tone_indicators",
    "magnet_cards",
    "song_link",
    "sort_reactions",
    "quick_reactions_on",
    "quick_reactions",
    "all_message_buttons",
    "quick_mention",
    "export_message",
    "silent_edit",
    "find_reply",
    "hide_messages",
    "last_active",
    "content_warning",
    "content_warned",
    "url_highlighter",
    "url_patterns",
    "unindent",
    "more_jumbo",
    "message_colors",
    "floor_relative",
    "image_link",
    "emoji_whitelist_on",
    "emoji_whitelist",
    "server_info",
    "block_keywords",
    "blocked_words",
    "custom_commands_on",
    "custom_commands",
    "more_commands",
    "word_guard",
    "word_guard_words",
    "word_guard_blocks",
    "undo_send",
    "undo_send_secs",
    "undo_send_custom",
    "undo_send_written",
    "plus_reacts",
    "sed_edit",
    "message_burst",
    "message_burst_secs",
    "repeat_message",
    "compose_mode",
    "gif_paste",
    "gif_favorites_first",
    "better_upload",
    "chat_buttons",
    "keep_picker_open",
    "favorite_emoji_first",
    "no_server_emoji",
    "new_user_indicator",
    "mute_all_servers",
    "channel_badges",
    "clean_channel_names",
    "cleaner_channel_groups",
    "no_role_headers",
    "member_count_voice",
    "no_pending_count",
    "no_dm_while_streaming",
    "xs_overlay",
    "voice_alerts",
    "voice_alerts_friends",
    "voice_alert_people",
    "anti_mod",
    "typing_alerts",
    "typing_alert_names",
    "status_alerts",
    "status_alerts_friends",
    "status_alerts_friend_events",
    "status_alert_people",
    "status_alerts_cooldown",
    "status_alerts_sound",
    "status_alerts_dnd",
    "local_edits",
    "invite_defaults",
    "invite_default_age",
    "invite_default_uses",
    "compact_compose",
    "auto_theme",
    "day_theme",
    "night_theme",
    "day_from",
    "night_from",
    "quote_image",
    "quick_reply",
    "reply_ping_control",
    "reply_ping_mode",
    "reply_ping_always",
    "reply_ping_never",
    "silent_toggle",
    "silent_toggle_stays",
    "scheduled_messages",
    "send_timestamps",
    "timestamp_keys",
    "game_activity_toggle",
    "local_decoration_on",
    "local_decoration",
    "larpcord",
    "larpcord_button",
    "word_suggestions",
    "context_larp",
    "larpcord_profiles",
    "larpcord_saved",
    "backy_activity_button",
    "role_colors_everywhere",
    "code_colours",
    "markdown_tables",
    "show_me_your_name",
    "name_format",
    "roles_in_chat",
    "staff_tags",
    "staff_owner",
    "staff_admin",
    "staff_moderator",
    "message_preview",
    "voice_narrator",
    "voice_stats",
    "auto_zip",
    "auto_zip_types",
    "message_logger_own",
    "anti_antilog",
    "message_log_keep",
    "message_log_files",
    "message_log_space",
    "message_log_ignore_bots",
    "message_log_users",
    "message_log_channels",
    "message_log_servers",
    "ghost_ping_alert",
    "platform_indicators",
    "show_platforms",
    "follow_voice",
    "room_mode",
    "message_link_previews",
    "web_videos",
    "relationship_notifier",
    "relationship_friends",
    "relationship_requests",
    "relationship_groups",
    "relationship_servers",
    "relationship_offline",
    "fake_nitro",
    "fake_nitro_size",
    "fake_nitro_masked",
    "fake_nitro_received",
    "badge_spoofer",
    "badge_spoofer_badges",
    "badge_spoofer_houses",
    "badge_spoofer_nitros",
    "badge_spoofer_boosts",
    "badge_spoofer_house",
    "badge_spoofer_nitro",
    "badge_spoofer_boost",
    "badge_spoofer_real",
    "clickable_roles",
    "permissions_viewer",
    "view_icons",
    "icon_format",
    "icon_size",
    "stream_proof",
    "stream_proof_location",
    "stream_proof_blackout",
    "stream_proof_blur",
    "stream_proof_auto",
    "stream_proof_programs",
    "stream_proof_private",
    "stream_proof_quiet",
    "auto_jump_to_message",
    "dead_members",
    "reaction_tracker",
    "show_badges_in_chat",
    "time_a_log",
    "save_user_gifs",
    "better_invites",
    "boost_counts",
    "mutual_server_members",
    "server_pruner",
    "context_menu_select_fix",
    "who_reacted",
    "sysplus_keep_awake",
    "sysplus_awake_display",
    "request_log",
    "request_log_retention",
    "request_log_limit",
    "ptt_release_on_blur",
    "ptt_limit",
];

/// Those that ask first.
const ASK: &[&str] = &[
    "proxy",
    "proxy_on",
    "dns",
    "dns_custom",
    "trusted_domains",
    "allow_camera",
    "allow_microphone",
    "allow_screen",
    "block_mic_outside_calls",
    "block_unsafe_links",
    "block_embeds",
    "embed_domains",
    "firewall",
    "firewall_blocked_urls",
    "firewall_allowed_urls",
    "firewall_wildcards",
    "firewall_blocked_patterns",
    "firewall_allowed_patterns",
    "firewall_log_blocks",
    "secret_guard",
    "secret_guard_tokens",
    "secret_guard_keys",
    "secret_guard_private_keys",
    "secret_guard_cards",
    "secret_guard_passwords",
    "secret_guard_blocks",
    "secret_guard_patterns",
    "confirm_mentions",
    "confirm_mentions_always",
    "confirm_mentions_roles",
    "confirm_mentions_roles_over",
    "suspicious_files",
    "scam_links",
    "strip_metadata",
    "encrypted_messages",
    "encrypted_archives",
    "opsec",
    "app_lock",
    "app_lock_after",
    "check_for_updates",
    "update_nightlies",
    "skip_call_prompt",
    "skip_switch_prompt",
    "unmute_on_join",
    "input_mode",
    "camera_preview",
    "rejoin_voice",
    "instant_screenshare",
    "clips",
    "fake_typing",
    "auto_delete",
    "auto_delete_after",
    "auto_bump",
    "auto_bump_channel",
    "auto_purge_on",
    "auto_purge_text",
    "auto_purges",
    "status_cycler",
    "status_cycler_statuses",
    "status_cycler_minutes",
    "auto_voice_status",
    "auto_voice_status_text",
    "auto_voice_status_plain",
    "auto_voice_status_learn",
    "auto_voice_status_excluded",
    "keep_nickname",
    "anti_group_call",
    "anti_disconnect",
    "auto_unmute",
    "questify",
    "questify_settings",
    "badge_farmer",
    "summon_henchmen",
    "henchmen_skip",
    "henchmen_stay",
    "henchmen_camera",
    "henchmen_live",
    "henchmen_voice_status",
    "stalking",
    "stalking_warned",
    "stalking_switches",
    "stalking_targets",
    "send_trail",
    "send_trail_target",
    "send_trail_protect_dms",
    "send_trail_protected_channels",
    "send_trail_protected_users",
    "presence_lab",
    "presence_lab_presence",
    "mutual_scanner",
    "mutual_scanner_servers",
    "mutual_scanner_bots",
    "mutual_scanner_skip_friends",
    "send_queue",
    "timed_messages",
    "timed_after",
    "clean_delete",
    "translator",
    "translate_sent",
    "translate_sent_to",
    "auto_translate",
    "auto_translate_rooms",
    "auto_translate_people",
    "file_hosts",
    "file_host",
    "custom_icon",
    "custom_icons",
    "virtual_camera",
    "virtual_camera_file",
    "custom_stream_preview",
    "custom_stream_preview_on",
    "soundpad",
    "soundpad_sounds",
    "discord_pages",
    "emulated_platform",
    "text_replace",
    "text_replace_rules",
    "signature_on",
    "signature",
    "auto_vaporwave",
    "sent_from",
    "custom_activity",
    "custom_activity_data",
    "music_presence",
    "music_presence_data",
    "fast_delete_channels",
    "quick_delete",
    "click_actions",
    "click_double",
    "click_delete",
    "unlock_embeds",
    "embedded_urls",
];

/// Those that stay on this computer: what verified a person here, a
/// picture's place on it, the addresses its own keys are sent to, the
/// programs let send game invites, and the Activities let use an account.
const HERE: &[&str] = &[
    "dave_verified",
    "libretranslate_url",
    "file_host_url",
    "file_host_field",
    "file_host_link",
    "image_framings",
    "rpc_inviters",
    "activity_grants",
];

/// Whether `key` of `layout.json` is a map of plugins, each of its keys
/// with a rule of its own.
pub fn family(key: &str) -> bool {
    RISKY.contains(&key)
        || FAMILIES
            .iter()
            .any(|family| family.on == key || (!family.text.is_empty() && family.text == key))
}

/// Whether `name` is what `pattern` says.
fn fits(pattern: &str, name: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(start) => name.starts_with(start),
        None => pattern == name,
    }
}

/// The plugin of the map `key` that `inner` belongs to, and its rule.
fn plugin(key: &str, inner: &str) -> Option<(&'static str, Rule)> {
    let family = FAMILIES
        .iter()
        .find(|family| family.on == key || family.text == key)?;
    // A plugin's own key first: some name their one setting as themselves.
    family
        .plugins
        .iter()
        .find(|(name, ..)| *name == inner)
        .map(|(name, rule, _)| (*name, *rule))
        .or_else(|| {
            family.plugins.iter().find_map(|(name, _, texts)| {
                let (_, rule) = texts.iter().find(|(pattern, _)| fits(pattern, inner))?;
                Some((*name, *rule))
            })
        })
}

/// The rule named for `key` of `layout.json`, or for `inner` of the map of
/// plugins `key`; none for one named nowhere.
fn named(key: &str, inner: Option<&str>) -> Option<Rule> {
    if super::secret(inner.unwrap_or(key)) {
        return Some(Here);
    }
    match inner {
        Some(_) if RISKY.contains(&key) => Some(Ask),
        Some(inner) => plugin(key, inner).map(|(_, rule)| rule),
        None if SAFE.contains(&key) => Some(Safe),
        None if ASK.contains(&key) => Some(Ask),
        None if HERE.contains(&key) => Some(Here),
        None => None,
    }
}

/// What a backup may do with `key` of `layout.json`, or with `inner` of the
/// map of plugins `key`: nothing, unless it's named.
pub fn rule(key: &str, inner: Option<&str>) -> Rule {
    named(key, inner).unwrap_or(Here)
}

/// What a choice is about: the plugin `inner` belongs to, or the setting
/// the others of its kind are named after (`auto_bump` for
/// `auto_bump_channel`), so one choice takes them together.
pub fn subject(key: &str, inner: Option<&str>) -> String {
    let Some(inner) = inner else {
        return ASK
            .iter()
            .filter(|first| {
                key.strip_prefix(**first)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
            })
            .min_by_key(|first| first.len())
            .map_or_else(|| key.to_owned(), |first| (*first).to_owned());
    };
    if RISKY.contains(&key) {
        return risky(inner).map_or_else(|| inner.to_owned(), |risky| risky.key().to_owned());
    }
    plugin(key, inner).map_or_else(|| inner.to_owned(), |(name, _)| name.to_owned())
}

/// The risky plug-in `inner` is the switch or a setting of.
fn risky(inner: &str) -> Option<crate::settings::Risky> {
    crate::settings::Risky::ALL.into_iter().find(|risky| {
        risky.key() == inner || risky.fields().iter().any(|(field, ..)| *field == inner)
    })
}

/// The name Plugins shows for the plugin `inner` of the map `key` belongs
/// to, in English for `i18n::tr`.
pub fn plugin_name(key: &str, inner: &str) -> Option<&'static str> {
    use crate::settings::{
        automation_extras_page, call_extras_page, call_rules_page, call_tools_page,
        channel_extras_page, chat_extras_page, compose_extras_page, developer_tools_page,
        fun_extras_page, guard_extras_page, image_extras_page, inspect_tools_page,
        look_extras_page, look_plugins, outside_services_page, outside_window_page, people_plus,
        presence_plugins, reply_extras_page, small_tools_page, sound_extras_page,
        system_tools_page, text_extras_page, tool_plugins, view_extras_page, web_extras_page,
    };
    if RISKY.contains(&key) {
        return risky(inner).map(|risky| risky.name());
    }
    let (owner, _) = plugin(key, inner)?;
    macro_rules! name {
        ($all:expr) => {
            $all.into_iter()
                .find(|plugin| plugin.key() == owner)
                .map(|plugin| plugin.name())
        };
    }
    match key {
        "mp1_on" | "mp1_text" => chat_extras_page::Switch::ALL
            .into_iter()
            .find(|switch| switch.key() == owner)
            .map(|switch| switch.card().0),
        "people_plus" => people_plus::ALL
            .into_iter()
            .find(|switch| switch.key() == owner)
            .map(|switch| switch.card().0),
        "tweaks" | "tweak_texts" => name!(backcord_core::tweaks::Tweak::ALL),
        "tools_on" | "tools_text" => name!(tool_plugins::Tool::ALL),
        "presence_on" | "presence_text" => name!(presence_plugins::Plugin::ALL),
        "look_on" | "look_text" => name!(look_plugins::Look::ALL),
        "mp2_on" | "mp2_text" => name!(text_extras_page::TextExtras::ALL),
        "mp3_on" | "mp3_text" => name!(view_extras_page::ViewExtras::ALL),
        "mp4_on" | "mp4_text" => name!(call_rules_page::CallRules::ALL),
        "mp5_on" | "mp5_text" => name!(guard_extras_page::GuardExtras::ALL),
        "mp6_on" | "mp6_text" => name!(small_tools_page::SmallTools::ALL),
        "mq1_on" | "mq1_text" => name!(image_extras_page::ImageExtras::ALL),
        "mq2_on" | "mq2_text" => name!(compose_extras_page::ComposeExtras::ALL),
        "mq3_on" | "mq3_text" => name!(reply_extras_page::ReplyExtras::ALL),
        "mq4_on" | "mq4_text" => name!(outside_services_page::OutsideServices::ALL),
        "mq5_on" | "mq5_text" => name!(inspect_tools_page::InspectTools::ALL),
        "mq6_on" | "mq6_text" => name!(call_extras_page::CallExtras::ALL),
        "mq7_on" | "mq7_text" => name!(sound_extras_page::SoundExtras::ALL),
        "mq8b_on" | "mq8b_text" => name!(channel_extras_page::ChannelExtras::ALL),
        "mq9_on" | "mq9_text" => name!(automation_extras_page::AutomationExtras::ALL),
        "mq10_on" | "mq10_text" => name!(look_extras_page::LookExtras::ALL),
        "mq11_on" | "mq11_text" => name!(system_tools_page::SystemTools::ALL),
        "mr1_on" | "mr1_text" => name!(call_tools_page::CallTools::ALL),
        "mr2_on" | "mr2_text" => name!(web_extras_page::WebExtras::ALL),
        "mr3_on" | "mr3_text" => name!(fun_extras_page::FunExtras::ALL),
        "mr4_on" | "mr4_text" => name!(outside_window_page::OutsideWindow::ALL),
        "mr5_on" | "mr5_text" => name!(developer_tools_page::DeveloperTools::ALL),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fields `layout.json` keeps of `name`, a struct of `layout.rs`.
    fn kept(name: &str) -> Vec<String> {
        let source = include_str!("../../layout.rs").replace('\r', "");
        let start = format!("\npub struct {name} {{\n");
        let body = source.split_once(&start).expect("the struct").1;
        let body = body.split_once("\n}\n").expect("its end").0;
        let mut fields = Vec::new();
        let mut marks = String::new();
        for line in body.lines().map(str::trim) {
            if line.starts_with("#[") {
                marks.push_str(line);
            } else if let Some((field, _)) = line
                .strip_prefix("pub ")
                .and_then(|line| line.split_once(':'))
            {
                let renamed = marks
                    .split_once("rename = \"")
                    .and_then(|(_, rest)| rest.split_once('"'))
                    .map(|(name, _)| name);
                if !marks.contains("(skip)") && !marks.contains("(flatten)") {
                    fields.push(renamed.unwrap_or(field).to_owned());
                }
                marks.clear();
            }
        }
        fields
    }

    /// A setting added to `layout.json` must be named in one of the lists
    /// above: whether a file someone shared may set it is a decision.
    #[test]
    fn every_setting_is_named() {
        let mut fields = kept("Layout");
        fields.extend(kept("Voice"));
        fields.extend(kept("Prefs"));
        assert!(fields.len() > 700, "{}", fields.len());
        let forgotten: Vec<&String> = fields
            .iter()
            .filter(|field| {
                !super::super::LEFT_OUT.contains(&field.as_str())
                    && !family(field)
                    && named(field, None).is_none()
            })
            .collect();
        assert!(
            forgotten.is_empty(),
            "name these in SAFE, ASK or HERE: {forgotten:?}"
        );
        for key in SAFE.iter().chain(ASK).chain(HERE) {
            assert!(
                fields.iter().any(|field| field == key),
                "{key} is no setting"
            );
            let lists = [SAFE, ASK, HERE];
            let times = lists.iter().filter(|list| list.contains(key)).count();
            assert_eq!(times, 1, "{key}");
        }
    }

    /// So must a plugin added to one of the maps, by its switch's key.
    #[test]
    fn every_plugin_is_named() {
        use crate::settings::{
            Risky, automation_extras_page, call_extras_page, call_rules_page, call_tools_page,
            channel_extras_page, chat_extras_page, compose_extras_page, developer_tools_page,
            fun_extras_page, guard_extras_page, image_extras_page, inspect_tools_page,
            look_extras_page, look_plugins, outside_services_page, outside_window_page,
            people_plus, presence_plugins, reply_extras_page, small_tools_page, sound_extras_page,
            system_tools_page, text_extras_page, tool_plugins, view_extras_page, web_extras_page,
        };
        macro_rules! check {
            ($map:expr, $all:expr) => {
                for plugin in $all {
                    let key = plugin.key();
                    assert!(named($map, Some(key)).is_some(), "name {key} of {}", $map);
                    if rule($map, Some(key)) != Here {
                        assert!(plugin_name($map, key).is_some(), "{key}");
                    }
                }
            };
        }
        check!("tools_on", tool_plugins::Tool::ALL);
        check!("presence_on", presence_plugins::Plugin::ALL);
        check!("mp1_on", chat_extras_page::Switch::ALL);
        check!("look_on", look_plugins::Look::ALL);
        check!("people_plus", people_plus::ALL);
        check!("tweaks", backcord_core::tweaks::Tweak::ALL);
        check!("mp2_on", text_extras_page::TextExtras::ALL);
        check!("mp3_on", view_extras_page::ViewExtras::ALL);
        check!("mp4_on", call_rules_page::CallRules::ALL);
        check!("mp5_on", guard_extras_page::GuardExtras::ALL);
        check!("mp6_on", small_tools_page::SmallTools::ALL);
        check!("mq1_on", image_extras_page::ImageExtras::ALL);
        check!("mq2_on", compose_extras_page::ComposeExtras::ALL);
        check!("mq3_on", reply_extras_page::ReplyExtras::ALL);
        check!("mq4_on", outside_services_page::OutsideServices::ALL);
        check!("mq5_on", inspect_tools_page::InspectTools::ALL);
        check!("mq6_on", call_extras_page::CallExtras::ALL);
        check!("mq7_on", sound_extras_page::SoundExtras::ALL);
        check!("mq8b_on", channel_extras_page::ChannelExtras::ALL);
        check!("mq9_on", automation_extras_page::AutomationExtras::ALL);
        check!("mq10_on", look_extras_page::LookExtras::ALL);
        check!("mq11_on", system_tools_page::SystemTools::ALL);
        check!("mr1_on", call_tools_page::CallTools::ALL);
        check!("mr2_on", web_extras_page::WebExtras::ALL);
        check!("mr3_on", fun_extras_page::FunExtras::ALL);
        check!("mr4_on", outside_window_page::OutsideWindow::ALL);
        check!("mr5_on", developer_tools_page::DeveloperTools::ALL);
        for risky in Risky::ALL {
            assert_ne!(rule("risky_on", Some(risky.key())), Safe);
            for (field, ..) in risky.fields() {
                assert_ne!(rule("risky_text", Some(field)), Safe);
            }
        }
    }

    /// And a plugin's setting: every key written in its page's source, but
    /// for the few that are no setting's.
    #[test]
    fn every_plugins_setting_is_named() {
        const OTHERS: &[&str] = &[
            "mq2_places",
            // Columns of Member Export, and fields of Discord's answers.
            "server_id",
            "display_name",
            "server_tag",
            "boosting_since",
            "timed_out_until",
            "mutual_servers",
            "mutual_friends",
            "read_only",
            "owner_user_id",
            "global_name",
            "membership_state",
        ];
        let a_key = |word: &str| {
            word.contains('_')
                && word.starts_with(|c: char| c.is_ascii_lowercase())
                && !word.ends_with('_')
                && word
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        };
        for (map, source) in [
            ("tools_on", include_str!("../pages/tool_plugins.rs")),
            ("presence_on", include_str!("../pages/presence_plugins.rs")),
            ("mp1_on", include_str!("../pages/chat_extras_page.rs")),
            ("look_on", include_str!("../pages/look_plugins.rs")),
            ("mp2_on", include_str!("../pages/text_extras_page.rs")),
            ("mp3_on", include_str!("../pages/view_extras_page.rs")),
            ("mp4_on", include_str!("../pages/call_rules_page.rs")),
            ("mp5_on", include_str!("../pages/guard_extras_page.rs")),
            ("mp6_on", include_str!("../pages/small_tools_page.rs")),
            ("mq1_on", include_str!("../pages/image_extras_page.rs")),
            ("mq2_on", include_str!("../pages/compose_extras_page.rs")),
            ("mq3_on", include_str!("../pages/reply_extras_page.rs")),
            ("mq4_on", include_str!("../pages/outside_services_page.rs")),
            ("mq5_on", include_str!("../pages/inspect_tools_page.rs")),
            ("mq6_on", include_str!("../pages/call_extras_page.rs")),
            ("mq7_on", include_str!("../pages/sound_extras_page.rs")),
            ("mq8b_on", include_str!("../pages/channel_extras_page.rs")),
            ("mq9_on", include_str!("../pages/automation_extras_page.rs")),
            ("mq10_on", include_str!("../pages/look_extras_page.rs")),
            ("mq11_on", include_str!("../pages/system_tools_page.rs")),
            ("mr1_on", include_str!("../pages/call_tools_page.rs")),
            ("mr2_on", include_str!("../pages/web_extras_page.rs")),
            ("mr3_on", include_str!("../pages/fun_extras_page.rs")),
            ("mr4_on", include_str!("../pages/outside_window_page.rs")),
            ("mr5_on", include_str!("../pages/developer_tools_page.rs")),
        ] {
            let source = source.replace('\r', "");
            let source = source.split("#[cfg(test)]\nmod tests").next().unwrap_or("");
            for line in source.lines().map(str::trim) {
                if line.starts_with("//") {
                    continue;
                }
                let pieces: Vec<&str> = line.split('"').collect();
                for word in pieces.iter().take(pieces.len() - 1).skip(1) {
                    let constant = line.contains(": &str = \"") && !word.starts_with('~');
                    let prefix = constant && word.strip_suffix(':').is_some_and(a_key);
                    if (a_key(word) || prefix) && !family(word) && !OTHERS.contains(word) {
                        assert!(named(map, Some(*word)).is_some(), "name {word} of {map}");
                    }
                }
            }
        }
        for key in [
            "panel_bind",
            "panel_port",
            "irc_port",
            "irc_rules",
            "irc_history",
        ] {
            assert_eq!(rule("mr4_text", Some(key)), Ask, "{key}");
        }
    }

    /// What starts a program or a library, and an address a secret kept
    /// here goes to, never comes from a file.
    #[test]
    fn programs_and_addresses_of_secrets_stay_here() {
        for (map, key) in [
            ("mr1_text", "vst_list"),
            ("mr1_text", "relay_server"),
            ("mr5_text", "bots"),
            ("mp2_text", "editor_command"),
            ("mq9_text", "llm_url"),
            ("mq11_text", "vless_xray"),
            ("presence_text", "jellyfin_url"),
            ("presence_text", "plex_url"),
            ("presence_text", "navidrome_url"),
            ("presence_text", "abs_url"),
            ("mq2_text", "made_up_tomorrow"),
        ] {
            assert_eq!(rule(map, Some(key)), Here, "{key}");
        }
        for key in [
            "file_host_url",
            "libretranslate_url",
            "links_browser_path",
            "made_up_tomorrow",
        ] {
            assert_eq!(rule(key, None), Here, "{key}");
        }
    }

    /// A file without one, or with it off, turned it off unasked: messages in
    /// the chats that have a password then went in the clear.
    #[test]
    fn a_file_turns_no_encryption_off_unasked() {
        for key in ["encrypted_messages", "encrypted_archives", "opsec"] {
            assert_eq!(rule(key, None), Ask, "{key}");
        }
    }

    /// One choice takes a switch with its settings, under Plugins' name.
    #[test]
    fn a_choice_takes_a_plugin_whole() {
        assert_eq!(
            subject("mr4_text", Some("mirror_folder")),
            subject("mr4_on", Some("folder_mirror"))
        );
        assert_eq!(
            subject("risky_text", Some("auto_reply_rules")),
            subject("risky_on", Some("auto_reply"))
        );
        assert_eq!(subject("auto_bump_channel", None), "auto_bump");
        assert_eq!(subject("proxy_on", None), "proxy");
        assert_eq!(
            plugin_name("risky_text", "share_permissions_grants"),
            Some("Share Permissions")
        );
        assert_eq!(
            plugin_name("mr1_on", "mic_vst"),
            Some("Microphone VST Plugins")
        );
    }
}
