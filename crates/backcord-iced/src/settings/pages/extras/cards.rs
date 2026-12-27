//! Every plug-in's card, in the order Plugins lists them.

use super::*;

impl<'a> Page<'a> {
    pub(super) fn plugin_cards(self) -> Vec<Card<'a>> {
        let prefs = &self.cx.layout.prefs;
        let tr = backcord_iced_kit::i18n::tr;
        let roles = prefs.clickable_roles.unwrap_or(true);
        let permissions = prefs.permissions_viewer.unwrap_or(true);
        let icons = prefs.view_icons.unwrap_or(true);
        let proof = prefs.stream_proof.unwrap_or(true);
        let logger = prefs.message_logger.unwrap_or(true);
        let split_long = prefs.split_long_messages.unwrap_or(true);
        let send_queue = prefs.send_queue.unwrap_or(true);
        let original_images = prefs.original_images.unwrap_or(true);
        let reverse_image_search = prefs.reverse_image_search.unwrap_or(false);
        let save_all_attachments = prefs.save_all_attachments.unwrap_or(true);
        let zip_preview = prefs.zip_preview.unwrap_or(true);
        let split_files = prefs.split_files.unwrap_or(false);
        let shrink_files = prefs.shrink_files.unwrap_or(true);
        let account_windows = prefs.account_windows.unwrap_or(false);
        let reveal_links = prefs.reveal_links.unwrap_or(false);
        let show_names = prefs.show_me_your_name.unwrap_or(false);
        let roles_in_chat = prefs.roles_in_chat.unwrap_or(false);
        let staff_tags = prefs.staff_tags.unwrap_or(false);
        let long_as_file = prefs.long_as_file.unwrap_or(false);
        let stream_peek = prefs.stream_peek.unwrap_or(false);
        let quote_image = prefs.quote_image.unwrap_or(false);
        let timed = prefs.timed_messages.unwrap_or(false);
        let local_decoration = prefs.local_decoration_on.unwrap_or(false);
        let larpcord = crate::larpcord::on(prefs);
        let context_larp = crate::larpcord::context_larp_on(prefs);
        let role_colors = prefs.role_colors_everywhere.unwrap_or(false);
        let voice_narrator = prefs.voice_narrator.unwrap_or(false);
        let voice_stats = prefs.voice_stats.unwrap_or(false);
        let call_timer = prefs.call_timer.unwrap_or(true);
        let voice_search = prefs.voice_channel_search.unwrap_or(false);
        let friends_in_voice = prefs.friends_in_voice.unwrap_or(false);
        let vc_panel = prefs.vc_panel_settings.unwrap_or(false);
        let auto_zip = prefs.auto_zip.unwrap_or(false);
        let file_hosts = prefs.file_hosts.unwrap_or(false);
        let pdf_preview = prefs.pdf_preview.unwrap_or(true);
        let link_check = prefs.link_check.unwrap_or(true);
        let picture_in_picture = prefs.picture_in_picture.unwrap_or(true);
        let silent = !prefs.share_typing.unwrap_or(false);
        let no_ptt = prefs.no_push_to_talk.unwrap_or(true);
        let platforms = prefs.show_platforms.unwrap_or(true);
        let emulating = prefs.emulated_platform.unwrap_or(0) != 0;
        let anti_disconnect = prefs.anti_disconnect.unwrap_or(false);
        let rejoin_voice = prefs.rejoin_voice.unwrap_or(true);
        let follow = prefs.follow_voice.unwrap_or(true);
        let auto_unmute = prefs.auto_unmute.unwrap_or(false);
        let auto_status = prefs.auto_voice_status.unwrap_or(false);
        let custom_activity = prefs.custom_activity.unwrap_or(false);
        let music_presence = prefs.music_presence.unwrap_or(false);
        let keep_nickname = prefs.keep_nickname.unwrap_or(false);
        let anti_group_call = prefs.anti_group_call.unwrap_or(false);
        let room_mode = prefs.room_mode.unwrap_or(false);
        let summon_henchmen = prefs.summon_henchmen.unwrap_or(false);
        let auto_delete = prefs.auto_delete.unwrap_or(false);
        let auto_bump = prefs.auto_bump.unwrap_or(false);
        let message_links = prefs.message_link_previews.unwrap_or(true);
        let web_videos = crate::web_video::enabled(prefs);
        let hidden = prefs.show_hidden_channels;
        let relationships = prefs.relationship_notifier.unwrap_or(true);
        let fake_nitro = prefs.fake_nitro.unwrap_or(false);
        let badge_spoofer = prefs.badge_spoofer.unwrap_or(false);
        let share_alert = prefs.screen_share_alert.unwrap_or(false);
        let silent_calls = prefs.silent_calls.unwrap_or(false);
        let virtual_camera = prefs.virtual_camera.unwrap_or(false);
        let unlock_embeds = prefs.unlock_embeds.unwrap_or(false);
        let copy_anything = prefs.copy_anything.unwrap_or(true);
        let voice_watch = prefs.voice_watch.unwrap_or(false);
        let video_download = prefs.video_download.unwrap_or(false);
        let new_channel_alerts = prefs.new_channel_alerts.unwrap_or(false);
        let hidden_flags = prefs.hidden_flags.unwrap_or(false);
        let fake_typing = prefs.fake_typing.unwrap_or(false);
        let name_history = prefs.name_history.unwrap_or(false);
        let local_nicknames = prefs.local_nicknames.unwrap_or(false);
        let mark_users = prefs.mark_users.unwrap_or(true);
        let soundboard_everywhere = prefs.soundboard_everywhere.unwrap_or(false);
        let bulk_actions = prefs.bulk_actions.unwrap_or(false);
        let free_voice_activity = prefs.free_voice_activity.unwrap_or(false);
        let stream_bitrate = prefs.stream_bitrate_on.unwrap_or(false);
        let stream_preview = prefs.custom_stream_preview_on.unwrap_or(false);
        let soundpad = prefs.soundpad.unwrap_or(false);
        let status_cycler = prefs.status_cycler.unwrap_or(false);
        let typing_friends = prefs.typing_friends.unwrap_or(false);
        let hide_servers = prefs.hide_servers.unwrap_or(false);
        let server_pinner = prefs.server_pinner.unwrap_or(false);
        let unread_counts = prefs.unread_count_badge.unwrap_or(false);
        let message_peek = prefs.message_peek.unwrap_or(false);
        let user_voice_show = prefs.user_voice_show.unwrap_or(false);
        let channel_gallery = prefs.channel_gallery.unwrap_or(true);
        let media_wall = prefs.media_wall.unwrap_or(false);
        let missed_panel = prefs.missed_panel.unwrap_or(false);
        let auto_translate = prefs.auto_translate.unwrap_or(false);
        let floating_notes = prefs.floating_notes.unwrap_or(false);
        let fun_commands = prefs.fun_commands.unwrap_or(false);
        let sent_from = prefs.sent_from.unwrap_or(false);
        let keyboard_sounds = prefs.keyboard_sounds.unwrap_or(false);
        let moyai = prefs.moyai.unwrap_or(false);
        let sound_triggers = prefs.sound_triggers.unwrap_or(false);
        let animalese = prefs.animalese.unwrap_or(false);
        let husk = prefs.husk.unwrap_or(false);
        let snowfall = prefs.snowfall.unwrap_or(false);
        let cursor_buddy = prefs.cursor_buddy.unwrap_or(false);
        let ghosted = prefs.ghosted.unwrap_or(false);
        let punishment_commands = prefs.punishment_commands.unwrap_or(false);
        let better_ban_reasons = prefs.better_ban_reasons.unwrap_or(false);
        let fast_delete_channels = prefs.fast_delete_channels.unwrap_or(false);
        let voice_chat_utilities = prefs.voice_chat_utilities.unwrap_or(false);
        let staff_scanner = prefs.staff_scanner.unwrap_or(false);
        let fast_pfp = prefs.fast_pfp.unwrap_or(false);
        let blur_nsfw = prefs.blur_nsfw.unwrap_or(false);
        let open_in_app = prefs.open_in_app.unwrap_or(false);
        let gif_collections_on = prefs.gif_collections_on.unwrap_or(false);
        let favorite_media = prefs.favorite_media.unwrap_or(false);
        let office_preview = prefs.office_preview.unwrap_or(true);
        let fix_file_extensions = prefs.fix_file_extensions.unwrap_or(true);
        let copy_file_contents = prefs.copy_file_contents.unwrap_or(true);
        let voice_download = prefs.voice_download.unwrap_or(true);
        let image_filename = prefs.image_filename.unwrap_or(true);
        let no_mosaic = prefs.no_mosaic.unwrap_or(false);
        let gif_transfer = prefs.gif_transfer.unwrap_or(false);
        let hide_media = prefs.hide_media.unwrap_or(false);
        let sticker_blocker = prefs.sticker_blocker.unwrap_or(false);
        let trigger_warning = prefs.trigger_warning.unwrap_or(false);
        let modes_on = prefs.modes_on.unwrap_or(false);
        let profile_sets = prefs.profile_sets.unwrap_or(false);
        let status_presets_on = prefs.status_presets_on.unwrap_or(false);
        let instant_screenshare = prefs.instant_screenshare.unwrap_or(false);
        let embedded_urls = prefs.embedded_urls.unwrap_or(false);
        let server_info = prefs.server_info.unwrap_or(false);
        let block_keywords = prefs.block_keywords.unwrap_or(false);
        let custom_user_colors = prefs.custom_user_colors.unwrap_or(false);
        let timezones = prefs.timezones.unwrap_or(false);
        let collapsible_ui = prefs.collapsible_ui.unwrap_or(false);
        let client_block = prefs.client_block.unwrap_or(false);
        let force_mono = prefs.force_mono.unwrap_or(false);
        let solo_audio = prefs.solo_audio.unwrap_or(false);
        let universal_volume = prefs.universal_volume.unwrap_or(false);
        let stereo_guard = prefs.stereo_guard.unwrap_or(false);
        let ignore_calls = prefs.ignore_calls.unwrap_or(false);
        let camera_sounds = prefs.camera_sounds.unwrap_or(false);
        let fake_mute_detector = prefs.fake_mute_detector.unwrap_or(false);
        let disable_cameras = prefs.disable_cameras.unwrap_or(false);
        let voice_double_click = prefs.voice_double_click.unwrap_or(false);
        let full_avatar_tiles = prefs.full_avatar_tiles.unwrap_or(false);
        let click_to_unmute = prefs.click_to_unmute.unwrap_or(false);
        let random_voice = prefs.random_voice.unwrap_or(false);
        let mic_test_button = prefs.mic_test_button.unwrap_or(true);
        let record_mic = prefs.record_mic.unwrap_or(false);
        let bigger_stream_preview = prefs.bigger_stream_preview.unwrap_or(false);
        let voice_buttons = prefs.voice_buttons.unwrap_or(false);
        let new_user_indicator = prefs.new_user_indicator.unwrap_or(true);
        let mute_all_servers = prefs.mute_all_servers.unwrap_or(false);
        let questify = crate::questify::on(prefs);
        let badge_farmer = prefs.badge_farmer.unwrap_or(false);
        let cards: Vec<Card<'a>> = [
            self.plugin(
                tr("Questify"),
                tr("Enhances Quests: a Quests button with the count of unclaimed Quests, notifications of new and completed Quests, tile colours, sorting by status, ignored Quests and auto-enroll."),
                questify,
                Pref::Questify(!questify),
                Some(Extra::Questify),
            ),
            self.plugin(
                tr("BadgeFarmer"),
                tr("Discord's Game Time and Game Variety badges: shows games as played with the heartbeats Discord counts, claims unused games for Variety, and shows your progress on all three activity badges."),
                badge_farmer,
                Pref::BadgeFarmer(!badge_farmer),
                Some(Extra::BadgeFarmer),
            ),
            self.plugin(
                tr("Platform Indicators"),
                tr("Shows the platforms people are online on (desktop, phone, web, console, VR) beside their names in the member list, DMs, friends, messages, profiles and voice channels, coloured by their status."),
                platforms,
                Pref::PlatformIndicators(!platforms),
                None,
            ),
            self.plugin(
                tr("Emulate Platforms"),
                tr("Chooses the platform Discord sees you on."),
                emulating,
                Pref::EmulatePlatforms(!emulating),
                Some(Extra::EmulatePlatforms),
            ),
            self.plugin(
                tr("Anti-Disconnect"),
                tr("Joins the voice channel you were disconnected from again at once, while it's still there and you may join it."),
                anti_disconnect,
                Pref::AntiDisconnect(!anti_disconnect),
                None,
            ),
            self.plugin(
                tr("Rejoin Voice"),
                tr("When BACKCORD restarts, crashes or is closed while you're in a server's voice channel, it joins that channel again as soon as Discord is connected. Leaving the channel yourself forgets it."),
                rejoin_voice,
                Pref::RejoinVoice(!rejoin_voice),
                None,
            ),
            self.plugin(
                tr("Follow"),
                tr("Adds Follow to people's menus: you join each voice channel they go to, in servers you share with them, until you turn it off."),
                follow,
                Pref::FollowVoice(!follow),
                None,
            ),
            self.plugin(
                tr("Auto Unmute"),
                tr("When a server mutes or deafens you in a voice channel where you may mute and deafen members, undoes it at once."),
                auto_unmute,
                Pref::AutoUnmute(!auto_unmute),
                None,
            ),
            self.plugin(
                tr("Custom Activity"),
                tr("Shows a Rich Presence you make on your profile: a game, a stream, music, a show or a match, with two lines, times, pictures, a party and two buttons."),
                custom_activity,
                Pref::CustomActivity(!custom_activity),
                Some(Extra::CustomActivity),
            ),
            self.plugin(
                tr("Music Rich Presence"),
                tr("Shows the song Last.fm or ListenBrainz says you're listening to as Listening on your profile, with its artist, album, cover and a button to it, gone once you stop."),
                music_presence,
                Pref::MusicPresence(!music_presence),
                Some(Extra::MusicPresence),
            ),
            self.plugin(
                tr("Auto Voice Status"),
                tr("Whenever the status of the voice channel you're in is empty or changed, puts back the one you chose, with its emoji and formatting, where you may set it."),
                auto_status,
                Pref::AutoVoiceStatus(!auto_status),
                Some(Extra::AutoVoiceStatus),
            ),
            self.plugin(
                tr("Anti Nickname Change"),
                tr("When someone else changes your nickname in a server where you may change your own, sets it back at once. A change you make on another device is set back too."),
                keep_nickname,
                Pref::KeepNickname(!keep_nickname),
                None,
            ),
            self.plugin(
                tr("Anti Group Call"),
                tr("Group DM calls don't ring you. When a call starts in a group DM, you leave the call and the group at once, without a message saying you left. Turn it off to call a group yourself."),
                anti_group_call,
                Pref::AntiGroupCall(!anti_group_call),
                None,
            ),
            self.plugin(
                tr("Room mode"),
                tr("Hear the people in a call from where you put them around you: a button in the call opens a square where you drag their faces left, right, ahead or behind, with a room's reverb under it. Works best with headphones."),
                room_mode,
                Pref::RoomMode(!room_mode),
                None,
            ),
            self.plugin(
                tr("Summon Henchmen"),
                tr("A button in Discord calls, beside the soundboard: your other saved accounts join your voice channel to keep you company, and a press again dismisses them. A right click chooses who comes, and whether they stay, show a camera or go live. In a message's menu they also react with all its reactions at once, or take them back."),
                summon_henchmen,
                Pref::SummonHenchmen(!summon_henchmen),
                None,
            ),
            self.plugin(
                tr("Auto Delete"),
                tr("Deletes the messages you send, anywhere, once they're as old as you choose. Those due while BACKCORD is closed go when it next connects."),
                auto_delete,
                Pref::AutoDelete(!auto_delete),
                Some(Extra::AutoDelete),
            ),
            self.plugin(
                tr("Auto-bump"),
                tr("Sends DISBOARD's /bump in the channel you choose every two hours, while you're connected. Against Discord's and DISBOARD's terms: use it at your own risk."),
                auto_bump,
                Pref::AutoBump(!auto_bump),
                Some(Extra::AutoBump),
            ),
            self.plugin(
                tr("Show Hidden Channels"),
                tr("Shows the channels you can't access, with a lock: their names, and who's in the voice ones."),
                hidden,
                Pref::ShowHiddenChannels(!hidden),
                None,
            ),
            self.plugin(
                tr("Clickable Roles"),
                tr("Click on roles in user profiles to see which members have them."),
                roles,
                Pref::ClickableRoles(!roles),
                None,
            ),
            self.plugin(
                tr("Permissions Viewer"),
                tr("Adds Permissions to the menus of members, servers and channels, and to a role's card: what they may do there, and which role or channel override gives or takes each permission."),
                permissions,
                Pref::PermissionsViewer(!permissions),
                None,
            ),
            self.plugin(
                tr("No Push To Talk"),
                tr("Bypasses the push-to-talk requirement for voice activity in channels that enforce it."),
                no_ptt,
                Pref::NoPushToTalk(!no_ptt),
                None,
            ),
            self.plugin(
                tr("Message Logger"),
                tr("Logs deleted and edited messages, wherever they were, in a log you can search."),
                logger,
                Pref::MessageLogger(!logger),
                Some(Extra::MessageLogger),
            ),
            self.plugin(
                tr("Anti Antilog"),
                tr("With Message Logger: a message edited to hide what it said just before it's deleted, or emptied to a dot, is logged with what it said before, marked Hidden by an edit."),
                prefs.anti_antilog.unwrap_or(false),
                Pref::AntiAntilog(!prefs.anti_antilog.unwrap_or(false)),
                None,
            ),
            self.plugin(
                tr("Split Long Messages"),
                tr("Sends a message longer than Discord allows (2,000 characters, 4,000 with Nitro) as several, cut at line ends and spaces, keeping code blocks whole."),
                split_long,
                Pref::SplitLongMessages(!split_long),
                None,
            ),
            self.plugin(
                tr("Word Suggestions"),
                tr("As a phone's keyboard does, shows up to three words over the message box, under the preview, that finish the word you're typing or come next; a click puts one in. They're learned on this computer from your own messages; nothing is sent anywhere."),
                crate::predict::on(prefs),
                Pref::WordSuggestions(!crate::predict::on(prefs)),
                None,
            ),
            self.plugin(
                tr("Send Queue"),
                tr("When Discord asks to slow down, a message waits as long as Discord asks and goes again by itself, in order, instead of failing. During a slowmode, Enter queues the message and it goes when the slowmode ends. The message box shows how many are waiting; each can be cancelled under it."),
                send_queue,
                Pref::SendQueue(!send_queue),
                None,
            ),
            self.plugin(
                tr("Original Images"),
                tr("The image viewer shows pictures as they were sent, at full quality, instead of the smaller copy Discord makes. Large pictures take longer to open."),
                original_images,
                Pref::OriginalImages(!original_images),
                None,
            ),
            self.plugin(
                tr("Reverse Image Search"),
                tr("A picture's menu gets Search Image, which looks it up with Google Lens, Bing, Yandex or TinEye in your browser."),
                reverse_image_search,
                Pref::ReverseImageSearch(!reverse_image_search),
                None,
            ),
            self.plugin(
                tr("Save All Attachments"),
                tr("A message with several files gets Save All Attachments in its menu: pick a folder and they're all saved there, each with its own name."),
                save_all_attachments,
                Pref::SaveAllAttachments(!save_all_attachments),
                None,
            ),
            self.plugin(
                tr("ZIP Preview"),
                tr("A ZIP's card gets the arrow text files have: it lists the files inside with their sizes, without unpacking anything. Up to 64 MB."),
                zip_preview,
                Pref::ZipPreview(!zip_preview),
                None,
            ),
            self.plugin(
                tr("Picture in Picture"),
                tr("A video playing in a message gets a button in its controls that moves it to a small window floating above other apps, which keeps playing while BACKCORD is minimized. Click it to pause; Return to BACKCORD puts it back."),
                picture_in_picture,
                Pref::PictureInPicture(!picture_in_picture),
                None,
            ),
            self.plugin(
                tr("Link Check"),
                tr("A message with links gets Check Links in its menu: each link is followed redirect by redirect without opening it, showing where it really ends, whether it's encrypted with a valid certificate, lookalike domains, and whether the AntiScam list names it."),
                link_check,
                Pref::LinkCheck(!link_check),
                None,
            ),
            self.plugin(
                tr("PDF Preview"),
                tr("A PDF's card gets the arrow text files have: it shows the first three pages, drawn on this computer. Up to 32 MB; encrypted PDFs aren't shown."),
                pdf_preview,
                Pref::PdfPreview(!pdf_preview),
                None,
            ),
            self.plugin(
                tr("Auto ZIP"),
                tr("Files of the types you list are sent packed in a ZIP, as name.zip. Discord can't block or scan what's inside, and people open it with any archive manager."),
                auto_zip,
                Pref::AutoZip(!auto_zip),
                Some(Extra::AutoZip),
            ),
            self.plugin(
                tr("Compress Large Files"),
                tr("A picture or a video larger than the channel takes is made smaller until it fits, before it waits to go: a picture as a JPEG, a video encoded again as an MP4 at the quality its length allows. What still doesn't fit is split, with Split Large Files on."),
                shrink_files,
                Pref::ShrinkFiles(!shrink_files),
                None,
            ),
            self.plugin(
                tr("Split Large Files"),
                tr("A file larger than the channel takes is cut in parts that fit (name.001, name.002…), up to 10, sent in one message. 7-Zip opens the first part and joins them; on Windows, copy /b also does."),
                split_files,
                Pref::SplitFiles(!split_files),
                None,
            ),
            self.plugin(
                tr("Local Decoration"),
                tr("Wear any avatar decoration from the Shop for free, seen only by you in BACKCORD: open a decoration in the Shop and choose Wear Locally. Others still see your real one."),
                local_decoration,
                Pref::LocalDecoration(!local_decoration),
                None,
            ),
            self.plugin(
                tr("Role Colors Everywhere"),
                tr("Mentions of people in messages, and names in voice channels and on call tiles, take the colour of their highest role, as their names in chat do."),
                role_colors,
                Pref::RoleColorsEverywhere(!role_colors),
                None,
            ),
            self.plugin(
                tr("Account Windows"),
                tr("Switch Accounts shows a + beside each saved account that opens it in a window of its own, beside this one, each with its own account at the same time."),
                account_windows,
                Pref::AccountWindows(!account_windows),
                None,
            ),
            self.plugin(
                tr("Quote as Image"),
                tr("A message's menu offers Quote as Image: a picture of it, with the avatar, the name and the text, ready to send in the composer."),
                quote_image,
                Pref::QuoteImage(!quote_image),
                None,
            ),
            self.plugin(
                tr("Timed Messages"),
                tr("A clock beside the composer: while it's lit, each message you send is deleted after the time you choose, even with BACKCORD closed meanwhile (it goes when it next connects)."),
                timed,
                Pref::TimedMessages(!timed),
                Some(Extra::TimedMessages),
            ),
        ]
        .into_iter()
        .chain(
            super::super::composing::cards(prefs)
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::super::compose_plus::cards(prefs)
                .into_iter()
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::super::sendguard_settings::cards(prefs)
                .into_iter()
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::super::chat_extras_page::cards(prefs)
                .into_iter()
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::super::quick_tools::cards(prefs)
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::super::chatwin_page::cards(prefs)
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::super::profile_plugins::cards(prefs)
                .into_iter()
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::super::people_plus::cards(prefs)
                .into_iter()
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::super::localedit::cards(prefs)
                .into_iter()
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain(
            super::super::server_plugins::cards(prefs)
                .into_iter()
                .map(|(name, description, on, flip, settings)| {
                    self.plugin(name, description, on, flip, settings)
                }),
        )
        .chain([
            self.plugin(
                tr("Reveal Links"),
                tr("A masked link, whose text hides its address, shows the site it really goes to beside it, so a link that says one site and opens another shows."),
                reveal_links,
                Pref::RevealLinks(!reveal_links),
                None,
            ),
            self.plugin(
                tr("Show Me Your Name"),
                tr("Beside the name on each message, the person's other names in brackets: their username, their display name or both, as you choose, when they aren't the name shown already."),
                show_names,
                Pref::ShowMeYourName(!show_names),
                Some(Extra::ShowMeYourName),
            ),
            self.plugin(
                tr("Show Roles in Chat"),
                tr("Beside the name on each message in a server, the author's highest role, in its colour."),
                roles_in_chat,
                Pref::RolesInChat(!roles_in_chat),
                None,
            ),
            self.plugin(
                tr("Staff Tags"),
                tr("Marks a server's staff by their name on messages, in the member list, on profiles and in voice channels: the owner's crown, ADMIN for administrators and MOD for those who may delete messages, kick, ban or time out."),
                staff_tags,
                Pref::StaffTags(!staff_tags),
                Some(Extra::StaffTags),
            ),
            self.plugin(
                tr("Long Messages as Files"),
                tr("A message you type past Discord's limit goes as message.txt instead of being refused, as a long paste already does."),
                long_as_file,
                Pref::LongAsFile(!long_as_file),
                None,
            ),
            self.plugin(
                tr("Stream Peek"),
                tr("Hovering someone streaming in a voice channel's list shows their stream's preview, without joining the call."),
                stream_peek,
                Pref::StreamPeek(!stream_peek),
                None,
            ),
            self.plugin(
                tr("Voice Narrator"),
                tr("A voice says aloud who joins and who leaves the voice channel you're in: Loquendo's Roberto when Windows has it, else Windows' own."),
                voice_narrator,
                Pref::VoiceNarrator(!voice_narrator),
                None,
            ),
            self.plugin(
                tr("Voice Stats"),
                tr("Counts how long you spend in voice, by channel and by day, and with each person, only on this PC. Its panel shows today, the last 7 days, the total, your top channels and the people you spend the most time with."),
                voice_stats,
                Pref::VoiceStats(!voice_stats),
                Some(Extra::VoiceStats),
            ),
            self.plugin(
                tr("Call Timer"),
                tr("Shows how long you've been in the call beside its dock's status, and beside each person in a voice channel how long they've been in it, since BACKCORD saw them join."),
                call_timer,
                Pref::CallTimer(!call_timer),
                None,
            ),
            self.plugin(
                tr("Voice Channel Search"),
                tr("Type ! in the quick switcher (Ctrl+K) to list the voice channels of all your servers, those with people first, with who's in each and Join. The search also finds a channel by the people in it."),
                voice_search,
                Pref::VoiceChannelSearch(!voice_search),
                None,
            ),
            self.plugin(
                tr("Friends in Voice"),
                tr("The Friends list gets an In Voice button: it lists your friends in voice channels, with the channel and server, and a click joins them."),
                friends_in_voice,
                Pref::FriendsInVoice(!friends_in_voice),
                None,
            ),
            self.plugin(
                tr("VC Panel Settings"),
                tr("While you're in a call, its dock shows your input and output volumes as sliders, and the devices in use, which open the device menus to choose another, without opening Settings."),
                vc_panel,
                Pref::VcPanelSettings(!vc_panel),
                None,
            ),
            self.plugin(
                tr("External Upload"),
                tr("The + in the composer offers Upload to the host you choose: the file goes there and its link goes in your message. Catbox keeps files up to 200 MB; Litterbox takes up to 1 GB and deletes them after the time chosen. No account needed; anyone with the link can download it."),
                file_hosts,
                Pref::FileHosts(!file_hosts),
                Some(Extra::FileHost),
            ),
            self.plugin(
                tr("Silent Typing"),
                tr("Hide that you are typing."),
                silent,
                Pref::ShareTyping(silent),
                Some(Extra::SilentTyping),
            ),
            self.plugin(
                tr("View Icons"),
                tr("Makes avatars and banners in user profiles clickable, and adds View Avatar and View Icon to the menus of people and servers."),
                icons,
                Pref::ViewIcons(!icons),
                Some(Extra::ViewIcons),
            ),
            self.plugin(
                tr("Stream Proof"),
                tr("Hides messages on your screen while you stream, until you show one. Turn it on and off with its button."),
                proof,
                Pref::StreamProof(!proof),
                Some(Extra::StreamProof),
            ),
            self.plugin(
                tr("Message Link Previews"),
                tr("Shows the Discord messages a message links to in a card under it: who wrote them, where, and what they say. Click one to go there."),
                message_links,
                Pref::MessageLinkPreviews(!message_links),
                None,
            ),
            self.plugin(
                tr("Play videos in messages"),
                tr("YouTube, TikTok and Instagram videos play inside their message, with the site's own player, as in Discord's app. Off, they open in the browser."),
                web_videos,
                Pref::WebVideos(!web_videos),
                None,
            ),
            self.plugin(
                tr("Relationship Notifier"),
                tr("Tells you when a friend removes you, a friend request ends, or you're removed from a group DM or a server, and lists it in the inbox's Friend Alerts."),
                relationships,
                Pref::RelationshipNotifier(!relationships),
                Some(Extra::RelationshipNotifier),
            ),
            self.plugin(
                tr("Fake Nitro"),
                tr("Lets you pick any server's emoji and stickers without Nitro: those you can't use are sent as links to their pictures, and such links you receive show as emoji."),
                fake_nitro,
                Pref::FakeNitro(!fake_nitro),
                Some(Extra::FakeNitro),
            ),
            self.plugin(
                tr("LarpCord"),
                tr("One panel, from the pencil by the Inbox, for how your own account shows on this computer: name, avatar, banner, bio, colours, badges, connections, email and phone, for each account. A person's menu imports their profile. Nothing is sent to Discord; Stream Proof shows the real profile but for the email and phone."),
                larpcord,
                Pref::LarpCord(!larpcord),
                Some(Extra::LarpCord),
            ),
            self.plugin(
                tr("Context Larp"),
                tr("Adds joke roleplay actions to the menus of people and messages: Kill, Crucify, Skin Alive, Doxx, Rape, Impregnate, Fuck, Inform Israel and Exterminate. Each only shows a made-up notice here, as if it happened; nothing is sent to anyone."),
                context_larp,
                Pref::ContextLarp(!context_larp),
                None,
            ),
            self.plugin(
                tr("Badge Spoofer"),
                tr("Shows the Discord badges you choose on your own profile, as if you had them. Only you see them, in BACKCORD on this computer: nothing is sent to Discord."),
                badge_spoofer,
                Pref::BadgeSpoofer(!badge_spoofer),
                Some(Extra::BadgeSpoofer),
            ),
            self.plugin(
                tr("Screen Share Alert"),
                tr("A notification tells you when someone in your call starts sharing their screen."),
                share_alert,
                Pref::ScreenShareAlert(!share_alert),
                None,
            ),
            self.plugin(
                tr("Free Voice Activity"),
                tr("Voice channels that require push to talk let you use voice activity anyway: Discord's own client is what holds you to it."),
                free_voice_activity,
                Pref::FreeVoiceActivity(!free_voice_activity),
                None,
            ),
            self.plugin(
                tr("Bulk Actions"),
                tr("Close every DM, ignore every friend request, or leave many servers at once. Discord gets them one a second, so it doesn't refuse them for coming too fast."),
                bulk_actions,
                Pref::BulkActions(!bulk_actions),
                Some(Extra::BulkActions),
            ),
            self.plugin(
                tr("Soundboard Everywhere"),
                tr("Every server's soundboard sounds show in any call, even without Nitro or Use Soundboard. Those Discord wouldn't play for you, or refuses, go through your microphone, as SoundPad does, even while you're muted."),
                soundboard_everywhere,
                Pref::SoundboardEverywhere(!soundboard_everywhere),
                None,
            ),
            self.plugin(
                tr("Local Nicknames"),
                tr("Adds Local nickname to people's menus: a name of your choice shown in place of theirs everywhere in BACKCORD, only to you. Discord isn't told."),
                local_nicknames,
                Pref::LocalNicknames(!local_nicknames),
                None,
            ),
            self.plugin(
                tr("Mark user"),
                tr("Adds Mark user to people's menus: the marked show in bright red in voice, and keep the name they had when marked, their local nickname included, even if they change it. Only you see it."),
                mark_users,
                Pref::MarkUsers(!mark_users),
                None,
            ),
            self.plugin(
                tr("Name History"),
                tr("Keeps the names and usernames BACKCORD sees people go by, from when it's turned on, and adds Name history to their menus."),
                name_history,
                Pref::NameHistory(!name_history),
                None,
            ),
            self.plugin(
                tr("Fake Typing"),
                tr("While it's on, you show as typing in the Discord channel or DM you have open, for as long as you leave it on."),
                fake_typing,
                Pref::FakeTyping(!fake_typing),
                None,
            ),
            self.plugin(
                tr("Hidden Flags"),
                tr("Adds Account Flags to profiles: every flag Discord sends for the account, also those its client doesn't show, such as Likely spammer or Provisional account."),
                hidden_flags,
                Pref::HiddenFlags(!hidden_flags),
                None,
            ),
            self.plugin(
                tr("New Channel Alerts"),
                tr("Notifies you when a channel appears in one of your servers, text or voice; a click opens it."),
                new_channel_alerts,
                Pref::NewChannelAlerts(!new_channel_alerts),
                None,
            ),
            self.plugin(
                tr("Video Download"),
                tr("Adds Download Video to a link's menu in messages: YouTube, TikTok, Instagram, X and the many sites yt-dlp knows, saved in Downloads. Needs yt-dlp.exe beside BACKCORD.exe or on the PATH."),
                video_download,
                Pref::VideoDownload(!video_download),
                None,
            ),
            self.plugin(
                tr("Voice Watch"),
                tr("Shows who is live or on camera right now in all your servers, and keeps a log of who joins, leaves or moves between voice channels and turns their mute, deafen, stream or camera on or off, with when. Kept while BACKCORD runs."),
                voice_watch,
                Pref::VoiceWatch(!voice_watch),
                Some(Extra::VoiceWatch),
            ),
            self.plugin(
                tr("Copy Anything"),
                tr("Adds Copy Name, Copy Username, Copy Status, Copy Mention, Copy Status Link and Copy Profile Colors to people's menus, for text Discord doesn't let you select. Bios copy with a right click on them."),
                copy_anything,
                Pref::CopyAnything(!copy_anything),
                None,
            ),
            self.plugin(
                tr("Unlock Embeds"),
                tr("Pictures and videos linked where Discord shows no preview, such as servers that don't allow embeds, show anyway. BACKCORD fetches them from the site itself, which sees your IP address. Messages already loaded change once they load again."),
                unlock_embeds,
                Pref::UnlockEmbeds(!unlock_embeds),
                None,
            ),
            self.plugin(
                tr("Virtual Camera"),
                tr("Sends a picture or an animated GIF of your choice in place of your camera, in calls and Go Live. Pick it in the plug-in's settings; it takes over from the next time your camera turns on."),
                virtual_camera,
                Pref::VirtualCamera(!virtual_camera),
                Some(Extra::VirtualCamera),
            ),
            self.plugin(
                tr("Silent Calls"),
                tr("Starting a call in a DM or a group doesn't ring anyone: they see the call and join when they like."),
                silent_calls,
                Pref::SilentCalls(!silent_calls),
                None,
            ),
            self.plugin(
                tr("Stream Bitrate"),
                tr("Lets your screen share use up to the bit rate you choose, from 2 to 20 Mbit/s. Your connection still sets the limit."),
                stream_bitrate,
                Pref::StreamBitrateOn(!stream_bitrate),
                Some(Extra::StreamBitrate),
            ),
            self.plugin(
                tr("Custom Stream Preview"),
                tr("The preview others see of your stream is a picture you choose, not your screen."),
                stream_preview,
                Pref::StreamPreviewOn(!stream_preview),
                Some(Extra::StreamPreview),
            ),
            self.plugin(
                tr("SoundPad"),
                tr("Plays sound files of yours into the call through your microphone, from this feature's settings."),
                soundpad,
                Pref::SoundPad(!soundpad),
                Some(Extra::SoundPad),
            ),
            self.plugin(
                tr("Status Cycler"),
                tr("Your custom status changes to the next of the statuses you list, every few minutes, round and round."),
                status_cycler,
                Pref::StatusCycler(!status_cycler),
                Some(Extra::StatusCycler),
            ),
            self.plugin(
                tr("Typing Friends"),
                tr("The Friends list shows who's typing to you in your DM, in place of their status."),
                typing_friends,
                Pref::TypingFriends(!typing_friends),
                None,
            ),
            self.plugin(
                tr("Hide Servers"),
                tr("Adds Hide Server to a server's menu: it leaves the server list and the quick switcher. Its settings list them to show them again, and can keep them in a Hidden servers folder at the end of the list."),
                hide_servers,
                Pref::HideServers(!hide_servers),
                Some(Extra::HideServers),
            ),
            self.plugin(
                tr("Server Pinner"),
                tr("Adds Pin to Top to a server's menu: pinned servers stay at the top of the server list, under the DMs, in the order you pinned them, out of their folders. Only on this PC: Discord's order doesn't change."),
                server_pinner,
                Pref::ServerPinner(!server_pinner),
                Some(Extra::ServerPinner),
            ),
            self.plugin(
                tr("Unread Count Badge"),
                tr("Shows how many messages are unread beside each channel, not only mentions. Discord doesn't say how many, so BACKCORD counts those that come while it's open: a channel already unread before shows the count with a +."),
                unread_counts,
                Pref::UnreadCountBadge(!unread_counts),
                Some(Extra::UnreadCountBadge),
            ),
            self.plugin(
                tr("Message Peek"),
                tr("Shows each DM's latest message under its name in the DM list, with its time; yours start with You. The latest DMs' are loaded once, one message each; the others show as messages come."),
                message_peek,
                Pref::MessagePeek(!message_peek),
                None,
            ),
            self.plugin(
                tr("User Voice Show"),
                tr("Shows a speaker beside people in the member list who are in a voice channel you can see. Point at it for the channel and its server; click it to go there."),
                user_voice_show,
                Pref::UserVoiceShow(!user_voice_show),
                None,
            ),
            self.plugin(
                tr("Mute All Servers"),
                tr("Adds Mute All Servers and Unmute All Servers to a server's menu: every server is muted and marked as read, or unmuted again, in one click. Each server can still be changed from its own menu."),
                mute_all_servers,
                Pref::MuteAllServers(!mute_all_servers),
                None,
            ),
            self.plugin(
                tr("New User Indicator"),
                tr("Marks accounts created in the last two weeks with NEW beside their name in chat; point at it for how many days old the account is."),
                new_user_indicator,
                Pref::NewUserIndicator(!new_user_indicator),
                None,
            ),
            self.plugin(
                tr("Block Keywords"),
                tr(BLOCK_KEYWORDS_ABOUT),
                block_keywords,
                Pref::BlockKeywords(!block_keywords),
                Some(Extra::BlockKeywords),
            ),
            self.plugin(
                tr("Server Info"),
                tr("Adds Server Info to a server's menu: when it was made, its owner, how many members, channels, categories and roles it has, and whether it's verified or a Community. Click a line to copy it."),
                server_info,
                Pref::ServerInfo(!server_info),
                None,
            ),
            self.plugin(
                tr("Embedded URLs"),
                tr("Links you send to X, Twitter, Bluesky and Reddit posts go as fixupx, fxtwitter, fxbsky and rxddit links, which show the post, its pictures and videos embedded in Discord."),
                embedded_urls,
                Pref::EmbeddedUrls(!embedded_urls),
                None,
            ),
            self.plugin(
                tr("Instant Screenshare"),
                tr("Starts sharing your screen as soon as you join a voice channel, at your stream quality: what you shared last in this run, else your whole screen. Not in DM calls."),
                instant_screenshare,
                Pref::InstantScreenshare(!instant_screenshare),
                None,
            ),
            self.plugin(
                tr("Custom User Colors"),
                tr(USER_COLORS_ABOUT),
                custom_user_colors,
                Pref::CustomUserColors(!custom_user_colors),
                Some(Extra::CustomUserColors),
            ),
            self.plugin(
                tr("Timezones"),
                tr(TIMEZONES_ABOUT),
                timezones,
                Pref::Timezones(!timezones),
                Some(Extra::Timezones),
            ),
            self.plugin(
                tr("Status Presets"),
                tr("Adds Saved Statuses to the custom status dialog: keep the status you wrote with Save as preset, then set any kept one again with a click."),
                status_presets_on,
                Pref::StatusPresets(!status_presets_on),
                None,
            ),
            self.plugin(
                tr("Collapsible UI"),
                tr(COLLAPSIBLE_ABOUT),
                collapsible_ui,
                Pref::CollapsibleUi(!collapsible_ui),
                Some(Extra::CollapsibleUi),
            ),
            self.plugin(
                tr("Profile Sets"),
                tr("Adds Profile Presets to the profile editor: keep its name, pronouns, bio and colours with Save as preset, then load any kept one into the editor with a click and save it. Pictures aren't kept."),
                profile_sets,
                Pref::ProfileSets(!profile_sets),
                None,
            ),
            self.plugin(
                tr("Modes"),
                tr("Adds Modes to your account's popover: Save Current as Mode keeps your status, custom status and Focus Mode together, and a click on a mode sets them all again."),
                modes_on,
                Pref::Modes(!modes_on),
                None,
            ),
            self.plugin(
                tr("Favorite Media"),
                tr("Puts the favourites star on every picture and video in chat, not only GIFs: they join your favourite GIFs, in the GIF picker's Favorites. Discord's links to attachments can stop working after a while."),
                favorite_media,
                Pref::FavoriteMedia(!favorite_media),
                None,
            ),
            self.plugin(
                tr("GIF Collections"),
                tr("Sorts your favourite GIFs into collections, which work as tags: a GIF can be in several. In the GIF picker's Favorites, + New makes one named as the search box reads, the + on a GIF puts it in the collection last chosen and − takes it out, a right click ticks any of them, Ctrl and a click on a second collection shows the GIFs in both, and the search finds collections by name. A GIF in a message has Tags in its menu."),
                gif_collections_on,
                Pref::GifCollections(!gif_collections_on),
                None,
            ),
            self.plugin(
                tr("GIF Transfer"),
                tr(GIF_TRANSFER_ABOUT),
                gif_transfer,
                Pref::GifTransfer(!gif_transfer),
                Some(Extra::GifTransfer),
            ),
            self.plugin(
                tr("Office Preview"),
                tr("Word, Excel, PowerPoint and OpenDocument files get the arrow text files have: their card shows the words inside (paragraphs, cells, slides), read on this computer without running anything. Up to 16 MB."),
                office_preview,
                Pref::OfficePreview(!office_preview),
                None,
            ),
            self.plugin(
                tr("Copy File Contents"),
                tr("A text file's preview gets a Copy button that puts what it shows on the clipboard."),
                copy_file_contents,
                Pref::CopyFileContents(!copy_file_contents),
                None,
            ),
            self.plugin(
                tr("Voice Download"),
                tr("Voice messages get a Save button beside their speed, to keep the recording as a file."),
                voice_download,
                Pref::VoiceDownload(!voice_download),
                None,
            ),
            self.plugin(
                tr("Fix File Extensions"),
                tr("Files you send with an extension Discord doesn't preview go named with the usual one for the same format: .jfif as .jpg, .apng as .png, .m4v as .mp4, .oga as .ogg."),
                fix_file_extensions,
                Pref::FixFileExtensions(!fix_file_extensions),
                None,
            ),
            self.plugin(
                tr("Image Filename"),
                tr("Shows a picture's or video's file name when the pointer rests on it; a GIF from Tenor, Giphy or Klipy shows the name in its link instead of just GIF."),
                image_filename,
                Pref::ImageFilename(!image_filename),
                None,
            ),
            self.plugin(
                tr("No Mosaic"),
                tr("A message's pictures show one under the other, each whole at its own size, instead of cut into Discord's mosaic."),
                no_mosaic,
                Pref::NoMosaic(!no_mosaic),
                None,
            ),
            self.plugin(
                tr("Hide Media"),
                tr("Adds Hide Media to a message's menu: its pictures, videos, files, stickers and link previews fold away, here only, until Show Media brings them back."),
                hide_media,
                Pref::HideMedia(!hide_media),
                None,
            ),
            self.plugin(
                tr("Sticker Blocker"),
                tr(STICKER_BLOCKER_ABOUT),
                sticker_blocker,
                Pref::StickerBlocker(!sticker_blocker),
                Some(Extra::StickerBlocker),
            ),
            self.plugin(
                tr("Trigger Warning"),
                tr(TRIGGER_WARNING_ABOUT),
                trigger_warning,
                Pref::TriggerWarning(!trigger_warning),
                Some(Extra::TriggerWarning),
            ),
            self.plugin(
                tr("Open in App"),
                tr("Spotify and Steam links you click open in the Spotify and Steam apps rather than the browser, when they're installed."),
                open_in_app,
                Pref::OpenInApp(!open_in_app),
                None,
            ),
            self.plugin(
                tr("Blur NSFW"),
                tr("Covers every picture and video in age-restricted (NSFW) channels, as a spoiler is: a click shows it."),
                blur_nsfw,
                Pref::BlurNsfw(!blur_nsfw),
                None,
            ),
            self.plugin(
                tr("Fast PFP"),
                tr("Adds Set as Avatar and Set as Banner to a picture's menu in chat: the profile editor opens with it, to save there."),
                fast_pfp,
                Pref::FastPfp(!fast_pfp),
                None,
            ),
            self.plugin(
                tr("Client Side Block"),
                tr(CLIENT_BLOCK_ABOUT),
                client_block,
                Pref::ClientBlock(!client_block),
                Some(Extra::ClientBlock),
            ),
            self.plugin(
                tr("Floating Notes"),
                tr("Adds a pencil to the chat's header: it opens a notepad over the chat with your notes for that channel or DM. Notes in the menu of a server, a channel or a DM does the same for it, and a server's first line shows under its name on the server list. Kept only on this PC, sealed."),
                floating_notes,
                Pref::FloatingNotes(!floating_notes),
                None,
            ),
            self.plugin(
                tr("Auto Translate"),
                tr("Adds Auto Translate to a channel's or DM's menu: there, the newest messages of others are translated as they come, with the translation service chosen in Settings → Language; those already in your language are left alone."),
                auto_translate,
                Pref::AutoTranslate(!auto_translate),
                Some(Extra::AutoTranslate),
            ),
            self.plugin(
                tr("Channel Gallery"),
                tr("Adds Gallery to a channel's or DM's menu: its pictures and videos in a grid, the newest first, from the messages loaded; a click shows one large."),
                channel_gallery,
                Pref::ChannelGallery(!channel_gallery),
                None,
            ),
            self.plugin(
                tr("Media Wall"),
                tr("Adds Media Wall to a channel's or DM's menu: its pictures, videos and files by month, found with Discord's search a page at a time as you scroll. A picture opens large, a video or a file jumps to its message. A person's menu gets Their files and links: what they sent in that server or DM."),
                media_wall,
                Pref::MediaWall(!media_wall),
                None,
            ),
            self.plugin(
                tr("What did I miss"),
                tr("Adds a button to the bar over a channel's unread messages, when they're many: the ones that mention you, reply to you or have the most reactions, among the messages loaded."),
                missed_panel,
                Pref::MissedPanel(!missed_panel),
                None,
            ),
            self.plugin(
                tr("No Edited Timestamp"),
                tr("Hides the (edited) mark under every edited message."),
                TcSwitch::NoEdited.on(prefs),
                Pref::Tc(TcSwitch::NoEdited, !TcSwitch::NoEdited.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Pin Icon"),
                tr("Puts a pin under the messages pinned in their channel."),
                TcSwitch::PinIcon.on(prefs),
                Pref::Tc(TcSwitch::PinIcon, !TcSwitch::PinIcon.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Word Count"),
                tr("Shows how many words a message has, small, under it."),
                TcSwitch::WordCount.on(prefs),
                Pref::Tc(TcSwitch::WordCount, !TcSwitch::WordCount.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Reply Timestamp"),
                tr("Shows when the message a reply answers was sent, on the line that quotes it."),
                TcSwitch::ReplyTimestamp.on(prefs),
                Pref::Tc(TcSwitch::ReplyTimestamp, !TcSwitch::ReplyTimestamp.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Tone Indicators"),
                tr("Under a message with tone indicators such as /srs or /j, says what each means."),
                TcSwitch::ToneIndicators.on(prefs),
                Pref::Tc(TcSwitch::ToneIndicators, !TcSwitch::ToneIndicators.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Rich Magnet Links"),
                tr("Shows each magnet link in a message as a card with its name and size, to copy or open."),
                TcSwitch::MagnetCards.on(prefs),
                Pref::Tc(TcSwitch::MagnetCards, !TcSwitch::MagnetCards.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Song Link"),
                tr("Under Spotify, Apple Music, YouTube Music, Deezer, Tidal and SoundCloud links, a button that opens the song on song.link, for every other streaming service."),
                TcSwitch::SongLink.on(prefs),
                Pref::Tc(TcSwitch::SongLink, !TcSwitch::SongLink.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Sort Reactions"),
                tr("Shows a message's reactions with the most used first."),
                TcSwitch::SortReactions.on(prefs),
                Pref::Tc(TcSwitch::SortReactions, !TcSwitch::SortReactions.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Custom Quick Reactions"),
                tr("The hover bar and a message's menu offer the reactions you choose, more than three, instead of your most used."),
                TcSwitch::QuickReactions.on(prefs),
                Pref::Tc(TcSwitch::QuickReactions, !TcSwitch::QuickReactions.on(prefs)),
                Some(Extra::QuickReactions),
            ),
            self.plugin(
                tr("Show All Message Buttons"),
                tr("A message's hover bar always shows Pin, Create Thread and Reply too, without holding Shift."),
                TcSwitch::AllMessageButtons.on(prefs),
                Pref::Tc(TcSwitch::AllMessageButtons, !TcSwitch::AllMessageButtons.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Quick Mention"),
                tr("Adds a button to a message's hover bar that mentions its author in the composer."),
                TcSwitch::QuickMention.on(prefs),
                Pref::Tc(TcSwitch::QuickMention, !TcSwitch::QuickMention.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Export Message"),
                tr("Adds Export Message to a message's menu: its text, author, time and attachments' links saved to a file in Downloads."),
                TcSwitch::ExportMessage.on(prefs),
                Pref::Tc(TcSwitch::ExportMessage, !TcSwitch::ExportMessage.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Silent Edit"),
                tr("Adds Silent Edit to your own messages' menu: the new text is sent as a new message that notifies nobody, answering what the old one answered, and the old one is deleted, so no \"(edited)\" shows. Messages with files keep the plain edit."),
                TcSwitch::SilentEdit.on(prefs),
                Pref::Tc(TcSwitch::SilentEdit, !TcSwitch::SilentEdit.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Find Reply"),
                tr("Adds Find Reply to a message's menu: it jumps to the first reply to it among the messages loaded."),
                TcSwitch::FindReply.on(prefs),
                Pref::Tc(TcSwitch::FindReply, !TcSwitch::FindReply.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Hide Messages"),
                tr("Adds Hide Message to a message's menu: it leaves the chat here only, until BACKCORD closes or this is turned off."),
                TcSwitch::HideMessages.on(prefs),
                Pref::Tc(TcSwitch::HideMessages, !TcSwitch::HideMessages.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Last Active"),
                tr("Adds Author's Last Message to a message's menu: it jumps to the newest loaded message of the same person."),
                TcSwitch::LastActive.on(prefs),
                Pref::Tc(TcSwitch::LastActive, !TcSwitch::LastActive.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Content Warning"),
                tr("Covers the messages that say one of the words you choose with a blur: a click shows them."),
                TcSwitch::ContentWarning.on(prefs),
                Pref::Tc(TcSwitch::ContentWarning, !TcSwitch::ContentWarning.on(prefs)),
                Some(Extra::ContentWarning),
            ),
            self.plugin(
                tr("URL Highlighter"),
                tr("Highlights the links whose address has one of the words you choose."),
                TcSwitch::UrlHighlighter.on(prefs),
                Pref::Tc(TcSwitch::UrlHighlighter, !TcSwitch::UrlHighlighter.on(prefs)),
                Some(Extra::UrlHighlighter),
            ),
            self.plugin(
                tr("Unindent"),
                tr("Takes off the indent all the lines of a code block share, so pasted code starts at the edge."),
                TcSwitch::Unindent.on(prefs),
                Pref::Tc(TcSwitch::Unindent, !TcSwitch::Unindent.on(prefs)),
                None,
            ),
            self.plugin(
                tr("More Jumbo Emoji"),
                tr("A message of nothing but emoji shows them large up to 200 rather than Discord's 30."),
                TcSwitch::MoreJumbo.on(prefs),
                Pref::Tc(TcSwitch::MoreJumbo, !TcSwitch::MoreJumbo.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Message Colors"),
                tr("Puts a square of the colour after each #rrggbb colour code written in a message."),
                TcSwitch::MessageColors.on(prefs),
                Pref::Tc(TcSwitch::MessageColors, !TcSwitch::MessageColors.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Don't Round My Timestamps"),
                tr("Relative times in messages count whole units, rounded down: 7.6 years read as 7 years, not 8."),
                TcSwitch::FloorRelative.on(prefs),
                Pref::Tc(TcSwitch::FloorRelative, !TcSwitch::FloorRelative.on(prefs)),
                None,
            ),
            self.plugin(
                tr("ImageLink"),
                tr("A message of nothing but a picture's link keeps the link over the picture, rather than leaving it out as Discord does. For messages that come from now on."),
                TcSwitch::ImageLink.on(prefs),
                Pref::Tc(TcSwitch::ImageLink, !TcSwitch::ImageLink.on(prefs)),
                None,
            ),
            self.plugin(
                tr("Whitelisted Emojis"),
                tr(WHITELIST_ABOUT),
                TcSwitch::WhitelistedEmojis.on(prefs),
                Pref::Tc(
                    TcSwitch::WhitelistedEmojis,
                    !TcSwitch::WhitelistedEmojis.on(prefs),
                ),
                Some(Extra::WhitelistedEmojis),
            ),
            self.plugin(
                tr("Force Mono"),
                tr("Your Discord calls play the same sound in both ears, for one earbud or a mono speaker: voices panned or in stereo are folded to the middle."),
                force_mono,
                Pref::ForceMono(!force_mono),
                None,
            ),
            self.plugin(
                tr("Solo Audio"),
                tr(SOLO_AUDIO_ABOUT),
                solo_audio,
                Pref::SoloAudio(!solo_audio),
                Some(Extra::SoloAudio),
            ),
            self.plugin(
                tr("Universal Volume"),
                tr(UNIVERSAL_VOLUME_ABOUT),
                universal_volume,
                Pref::UniversalVolume(!universal_volume),
                Some(Extra::UniversalVolume),
            ),
            self.plugin(
                tr("Keep Awake in Calls"),
                tr(super::super::sysplus_system::KEEP_AWAKE_ABOUT),
                prefs.sysplus_keep_awake.unwrap_or(true),
                Pref::SysplusKeepAwake(!prefs.sysplus_keep_awake.unwrap_or(true)),
                Some(Extra::SysplusKeepAwake),
            ),
            self.plugin(
                tr("Stereo Guard"),
                tr("Silences, only for you, anyone in your Discord calls whose sound comes in stereo, panned or widened, as earrape and soundboard tricks often do, for 3 seconds after the last such sound."),
                stereo_guard,
                Pref::StereoGuard(!stereo_guard),
                None,
            ),
            self.plugin(
                tr("Ignore Calls"),
                tr(IGNORE_CALLS_ABOUT),
                ignore_calls,
                Pref::IgnoreCalls(!ignore_calls),
                Some(Extra::IgnoreCalls),
            ),
            self.plugin(
                tr("Camera Sounds"),
                tr("Plays a sound when someone in your call turns their camera on or off, as when a stream starts or stops."),
                camera_sounds,
                Pref::CameraSounds(!camera_sounds),
                None,
            ),
            self.plugin(
                tr("Fake Mute Detector"),
                tr("Marks, in the call and under the voice channel, anyone BACKCORD hears speaking while they show as muted or deafened: their client still sends their voice."),
                fake_mute_detector,
                Pref::FakeMuteDetector(!fake_mute_detector),
                None,
            ),
            self.plugin(
                tr("Disable Cameras"),
                tr("Others' cameras in calls stay off for you, as Disable Video does, until you choose Enable Video in someone's menu. You don't receive them, which saves bandwidth."),
                disable_cameras,
                Pref::DisableCameras(!disable_cameras),
                None,
            ),
            self.plugin(
                tr("Voice Double Click"),
                tr("A voice channel in the channel list joins only with a double click, so a stray click doesn't put you in a call."),
                voice_double_click,
                Pref::VoiceDoubleClick(!voice_double_click),
                None,
            ),
            self.plugin(
                tr("Full Avatar Tiles"),
                tr("A call's tile without a camera is filled by the person's avatar, with rounded corners, in place of a small circle."),
                full_avatar_tiles,
                Pref::FullAvatarTiles(!full_avatar_tiles),
                None,
            ),
            self.plugin(
                tr("Click to Unmute"),
                tr("Someone you muted for yourself shows a red mark under the voice channel; a click on it unmutes them."),
                click_to_unmute,
                Pref::ClickToUnmute(!click_to_unmute),
                None,
            ),
            self.plugin(
                tr("Voice Buttons"),
                tr("Someone under the pointer in a voice channel's list shows two buttons: Message, which opens your DM with them, and Mute or Unmute, only for you."),
                voice_buttons,
                Pref::VoiceButtons(!voice_buttons),
                None,
            ),
            self.plugin(
                tr("Random Voice"),
                tr("Adds Join a Random Voice Channel to the command palette (Ctrl+Shift+K): it joins one of the open server's voice channels you may join, one with people in it when there is."),
                random_voice,
                Pref::RandomVoice(!random_voice),
                None,
            ),
            self.plugin(
                tr("Mic Test Button"),
                tr("Adds a button to your account card, by Settings, that opens Voice & Video and starts the mic test: you hear your microphone back as others would. A second click stops it."),
                mic_test_button,
                Pref::MicTestButton(!mic_test_button),
                None,
            ),
            self.plugin(
                tr("Record My Mic"),
                tr("Adds Record My Microphone to the command palette (Ctrl+Shift+K): it records your microphone, in or out of calls, until you choose it again, up to 20 minutes, and saves it in Downloads as an .ogg file. Only your own voice is recorded."),
                record_mic,
                Pref::RecordMic(!record_mic),
                None,
            ),
            self.plugin(
                tr("Bigger Stream Preview"),
                tr("The stream's preview that Stream Peek shows over LIVE in the channel list is twice as large: 640 by 360."),
                bigger_stream_preview,
                Pref::BiggerStreamPreview(!bigger_stream_preview),
                None,
            ),
            self.plugin(
                tr("Fun Commands"),
                tr("Adds playful commands to type in a Discord chat, done here before the message goes: /clap, /ington, /native (no capitals or punctuation), /uwu or /nya, /kitten, /reverse, /ship name and name, /vibe, and /whispers, which passes the text through many languages with the translation service chosen in Settings → Language and puts the result back in the composer."),
                fun_commands,
                Pref::FunCommands(!fun_commands),
                None,
            ),
            self.plugin(
                tr("Sent From My Uname"),
                tr("Signs each message you send in Discord with a small line under it: your username and the system you write from."),
                sent_from,
                Pref::SentFromMyUname(!sent_from),
                None,
            ),
            self.plugin(
                tr("Keyboard Sounds"),
                tr("Plays a key's sound as you write in the composer: Classic's soft click, or real mechanical switches (Cherry MX Blue, Brown, Red, Black, Topre, Everglide), each with its own space bar, Enter and Backspace."),
                keyboard_sounds,
                Pref::KeyboardSounds(!keyboard_sounds),
                Some(Extra::KeyboardSounds),
            ),
            self.plugin(
                tr("Moyai"),
                tr("Plays a deep boom when someone's new message in the chat you have open says 🗿."),
                moyai,
                Pref::Moyai(!moyai),
                None,
            ),
            self.plugin(
                tr("Sound Triggers"),
                tr("Plays a chime when someone's new message in the chat you have open says one of the words or emoji you choose."),
                sound_triggers,
                Pref::SoundTriggers(!sound_triggers),
                Some(Extra::SoundTriggers),
            ),
            self.plugin(
                tr("Animalese"),
                tr("Babbles each new message of others in the chat you have open, in Animal Crossing's animalese: a short blip for each letter."),
                animalese,
                Pref::Animalese(!animalese),
                None,
            ),
            self.plugin(
                tr("Husk"),
                tr("Adds a reaction button with one emoji of your choice (💀 unless chosen) to every message's hover bar, to react with it in one click."),
                husk,
                Pref::Husk(!husk),
                Some(Extra::Husk),
            ),
            self.plugin(
                tr("Snowfall"),
                tr("Lets snow fall gently over the window. It doesn't take clicks, and stops while moving pictures are paused."),
                snowfall,
                Pref::Snowfall(!snowfall),
                None,
            ),
            self.plugin(
                tr("Cursor Buddy"),
                tr("A little round friend in your accent colour follows the pointer around the window, a step behind, looking where it goes."),
                cursor_buddy,
                Pref::CursorBuddy(!cursor_buddy),
                None,
            ),
            self.plugin(
                tr("Ghosted"),
                tr("Puts a little ghost on DMs where the other person wrote last and you haven't answered. It uses the DMs' latest messages, as Message Peek does."),
                ghosted,
                Pref::Ghosted(!ghosted),
                None,
            ),
            self.plugin(
                tr("Punishment Commands"),
                tr("Adds Bot Commands to people's menus in a server: Warn, Mute, Kick or Ban writes your moderation bot's command about them in the composer (!ban @them, or the prefix you choose), for you to finish and send."),
                punishment_commands,
                Pref::PunishmentCommands(!punishment_commands),
                Some(Extra::PunishmentCommands),
            ),
            self.plugin(
                tr("Better Ban Reasons"),
                tr("Adds your own reasons to the ban dialog, after Discord's, to pick in one click."),
                better_ban_reasons,
                Pref::BetterBanReasons(!better_ban_reasons),
                Some(Extra::BetterBanReasons),
            ),
            self.plugin(
                tr("Fast Delete Channels"),
                tr("Puts a trash can on a channel's row under the pointer, where you may delete it: a click asks, then deletes it."),
                fast_delete_channels,
                Pref::FastDeleteChannels(!fast_delete_channels),
                None,
            ),
            self.plugin(
                tr("Voice Chat Utilities"),
                tr("Adds Disconnect All, Server Mute All, Server Unmute All and Move All to My Channel to a voice channel's menu, as your permissions allow: each acts on everyone else in it when you click it."),
                voice_chat_utilities,
                Pref::VoiceChatUtilities(!voice_chat_utilities),
                None,
            ),
            self.plugin(
                tr("Staff Scanner"),
                tr("Marks a server's owner, administrators and moderators in its voice channels, and tells you with a notice and a chime when one joins the voice channel you're in."),
                staff_scanner,
                Pref::StaffScanner(!staff_scanner),
                None,
            ),
        ])
        .chain(self.notify_cards())
        .chain(self.tweak_cards())
        .chain(self.ui_tweak_cards())
        .chain(self.risky_cards())
        .chain(self.look_cards())
        .chain(self.batch_cards(..Batch::SmallTools))
        .chain(self.tool_cards())
        .chain(self.batch_cards(Batch::SmallTools..Batch::AutomationExtras))
        .chain(self.purge_cards())
        .chain(self.batch_cards(Batch::AutomationExtras..))
        .chain(self.presence_cards())
        .flatten()
        .collect();
        cards
    }
}
