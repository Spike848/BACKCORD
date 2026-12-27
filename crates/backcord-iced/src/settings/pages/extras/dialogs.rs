//! A plug-in's settings, in a dialog over Settings, which Escape, Close or a
//! click outside closes.

use super::{column, *};

mod account;
mod calls;
mod messages;
mod people;

/// A dialog's name, what its plug-in does, and its settings.
type Options<'a> = (&'a str, &'a str, Vec<Element<'a, Message>>);

impl<'a> Page<'a> {
    /// A feature's settings, in a dialog over Settings: its name and Close,
    /// what it does, and its settings on a sunken ground.
    pub(in crate::settings) fn extra_dialog(self, extra: Extra) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let look = self.cx.look;
        let tr = backcord_iced_kit::i18n::tr;
        let (name, description, options): Options<'a> = match extra {
            Extra::OnePing
            | Extra::BypassDnd
            | Extra::QuietHours
            | Extra::KeywordNotify
            | Extra::MessageNotifier
            | Extra::SilenceUsers
            | Extra::AntiPing => self.notify_extra(extra),
            Extra::Tweak(tweak) => self.tweak_extra(tweak),
            Extra::Risky(risky) => self.risky_extra(risky),
            Extra::Look(look) => self.look_extra(look),
            batch @ plugin_batches!(any_batch Extra) => self.batch_extra(batch),
            Extra::Tool(tool) => self.tool_extra(tool),
            Extra::AutoPurge(mode) => self.purge_extra(mode),
            Extra::Presence(plugin) => self.presence_extra(plugin),
            Extra::KeyboardSounds => self.keyboard_sounds_dialog(),
            Extra::EmulatePlatforms => self.emulate_platforms_dialog(),
            Extra::MessageLogger => self.message_logger_dialog(),
            Extra::SilentTyping => self.silent_typing_dialog(),
            Extra::ViewIcons => self.view_icons_dialog(),
            Extra::LarpCord => self.larp_cord_dialog(),
            Extra::StreamProof => self.stream_proof_dialog(),
            Extra::AutoDelete => self.auto_delete_dialog(),
            Extra::AutoBump => self.auto_bump_dialog(),
            Extra::FakeNitro => self.fake_nitro_dialog(),
            Extra::BadgeSpoofer => self.badge_spoofer_dialog(),
            Extra::StreamBitrate => self.stream_bitrate_dialog(),
            Extra::StreamPreview => self.stream_preview_dialog(),
            Extra::SoundPad => self.sound_pad_dialog(),
            Extra::PluginConsole => self.plugin_console_dialog(),
            Extra::ShowMeYourName => self.show_me_your_name_dialog(),
            Extra::StaffTags => self.staff_tags_dialog(),
            Extra::ClickActions
            | Extra::ReplyPings
            | Extra::SilentToggle
            | Extra::TextReplace
            | Extra::ScheduledMessages => {
                super::super::composing::dialog(self.cx, &self.s.composing, extra)
            }
            Extra::SendTimestamps => super::super::quick_tools::dialog(self.cx),
            Extra::ChatWin => super::super::chatwin_page::dialog(self.cx),
            Extra::CustomCommands => {
                super::super::saved_replies_page::dialog(self.cx, &self.s.saved_replies)
            }
            Extra::Signature | Extra::WordGuard | Extra::MessageBurst => {
                super::super::compose_plus::dialog(self.cx, extra)
            }
            Extra::SecretGuard | Extra::UndoSend | Extra::ConfirmMentions => {
                super::super::sendguard_settings::dialog(self.cx, extra)
            }
            Extra::ChatExtras(switch) => super::super::chat_extras_page::dialog(self.cx, switch),
            Extra::TimedMessages => self.timed_messages_dialog(),
            Extra::VoiceStats => self.voice_stats_dialog(),
            Extra::QuickReactions => self.quick_reactions_dialog(),
            Extra::ContentWarning => self.content_warning_dialog(),
            Extra::UrlHighlighter => self.url_highlighter_dialog(),
            Extra::AutoTranslate => self.auto_translate_dialog(),
            Extra::WhitelistedEmojis => self.whitelisted_emojis_dialog(),
            Extra::SoloAudio => self.solo_audio_dialog(),
            Extra::IgnoreCalls => self.ignore_calls_dialog(),
            Extra::UniversalVolume => self.universal_volume_dialog(),
            Extra::UiTweak(tweak) => self.ui_tweak_extra(tweak),
            Extra::SysplusKeepAwake => self.sysplus_awake_extra(),
            Extra::RememberYou => {
                super::super::people_plus::dialog(self.cx, self.s.remembered.as_deref())
            }
            Extra::Birthdays => crate::birthdays::dialog(self.cx),
            Extra::StatusAlerts => super::super::localedit::status_dialog(self.cx),
            Extra::LocalEdits => super::super::localedit::edits_dialog(self.cx),
            Extra::ClientBlock => self.client_block_dialog(),
            Extra::SoundTriggers => self.sound_triggers_dialog(),
            Extra::Husk => self.husk_dialog(),
            Extra::PunishmentCommands => self.punishment_commands_dialog(),
            Extra::BetterBanReasons => self.better_ban_reasons_dialog(),
            Extra::CollapsibleUi => self.collapsible_ui_dialog(),
            Extra::Timezones => self.timezones_dialog(),
            Extra::CustomUserColors => self.custom_user_colors_dialog(),
            Extra::StickerBlocker => self.sticker_blocker_dialog(),
            Extra::TriggerWarning => self.trigger_warning_dialog(),
            Extra::GifTransfer => self.gif_transfer_dialog(),
            Extra::BlockKeywords => self.block_keywords_dialog(),
            Extra::AutoZip => self.auto_zip_dialog(),
            Extra::FileHost => self.file_host_dialog(),
            Extra::StatusCycler => self.status_cycler_dialog(),
            Extra::AutoVoiceStatus => self.auto_voice_status_dialog(),
            Extra::CustomActivity => self.custom_activity_dialog(),
            Extra::MusicPresence => self.music_presence_dialog(),
            Extra::BulkActions => self.bulk_actions_dialog(),
            Extra::VirtualCamera => self.virtual_camera_dialog(),
            Extra::HideServers => self.hide_servers_dialog(),
            Extra::ServerPinner => self.server_pinner_dialog(),
            Extra::UnreadCountBadge => self.unread_count_badge_dialog(),
            Extra::VoiceWatch => self.voice_watch_dialog(),
            Extra::BadgeFarmer => (
                tr("BadgeFarmer"),
                tr(
                    "Discord's Game Time and Game Variety badges: shows games as played with the heartbeats Discord counts, claims unused games for Variety, and shows your progress on all three activity badges.",
                ),
                self.badge_farm_options(),
            ),
            Extra::Questify => (
                tr("Questify"),
                tr(
                    "Enhances Quests: a Quests button with the count of unclaimed Quests, notifications of new and completed Quests, tile colours, sorting by status, ignored Quests and auto-enroll.",
                ),
                self.questify_options(),
            ),
            Extra::RelationshipNotifier => self.relationship_notifier_dialog(),
        };
        let sunken = theme.sidebar;
        let settings = container(column(options).spacing(12))
            .padding(16)
            .width(Length::Fill)
            .style(move |_| crate::style::rounded(sunken, 8));
        // A long list of settings scrolls in a window too short for it.
        let settings = container(crate::widgets::scroll_view(settings))
            .max_height((look.window.height - 240.0).max(160.0));
        let body = column![
            row![
                text(name)
                    .size(20)
                    .font(BOLD)
                    .color(theme.text)
                    .width(Length::Fill),
                look.icon_button(Icon::X, tr("Close"), show(None))
                    .size(32.0, 18)
            ]
            .align_y(Alignment::Center),
            text(description)
                .size(14)
                .color(theme.secondary)
                .width(Length::Fill),
            text(tr("Settings")).size(16).font(BOLD).color(theme.text),
            settings,
        ]
        .spacing(12)
        .padding(24)
        .width(DIALOG);
        let ground = theme.panel;
        let edge = theme.edge;
        let card = container(body).style(move |_| {
            crate::style::rounded(ground, 12)
                .border(iced::Border {
                    color: edge,
                    width: 1.0,
                    radius: 12.0.into(),
                })
                .shadow(crate::style::raised_shadow())
        });
        opaque(stack![
            backcord_iced_kit::controls::dimmed(show(None), crate::sheet::DIM),
            container(crate::widgets::motion::grow(opaque(card)))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
        ])
    }
}
