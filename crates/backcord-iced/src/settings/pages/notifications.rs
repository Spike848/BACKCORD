//! Notifications: desktop and in-app notifications on or off, the taskbar's
//! unread badge and flashing, Focus Mode, and BACKCORD's sounds:
//! Disable All Notification Sounds, their volume, the preset playing, and
//! each sound's own volume and file.

use backcord_core::{extras::NewServerSettings, sounds::Sound};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length,
    widget::{column, container, row},
};

use super::{Pref, accessibility::Setting, pref};
use crate::settings::{Event, NoticeTest, Page};
use crate::{
    app::Message,
    controls::{Kind, action, slider},
    form::{self, switch},
    pictures::Icon,
};

/// The field naming the preset playing.
pub const PRESET_FIELD: &str = "settings-sound-preset";

/// Each of BACKCORD's sounds, in `Sound::ALL`'s order.
pub(in crate::settings) const SOUND_NAMES: [&str; 20] = [
    "Someone joins the call",
    "Someone leaves the call",
    "Muting",
    "Unmuting",
    "Deafening",
    "Undeafening",
    "A message",
    "A mention",
    "Someone starts watching a stream",
    "Someone stops watching a stream",
    "Someone starts streaming",
    "Someone stops streaming",
    "Push to talk pressed",
    "Push to talk let go",
    "Turning your camera on",
    "Turning your camera off",
    "Being moved to another channel",
    "The call disconnecting",
    "An Activity starting",
    "An Activity ending",
];

impl<'a> Page<'a> {
    /// A notification to try them with, and how the last one went.
    fn notice_test(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let shell = |label: &'static str, event| -> Element<'a, Message> {
            action(theme, label, Kind::Plain, Some(Message::Shell(event)))
                .small()
                .into()
        };
        let mut buttons = vec![shell(
            tr("Send a test notification"),
            crate::shell::Event::TestNotification,
        )];
        let went = match self.s.notice_test {
            None => return form::buttons(buttons),
            Some(NoticeTest::Sent) if cfg!(windows) => {
                tr("Sent. If you didn't see it, check that Do Not Disturb is off in Windows.")
            }
            Some(NoticeTest::Sent) => tr("Sent."),
            Some(NoticeTest::Off) => tr("Windows has BACKCORD's notifications turned off."),
            Some(NoticeTest::Missing) => tr("Desktop notifications don't work here."),
        };
        if cfg!(windows) && self.s.notice_test != Some(NoticeTest::Missing) {
            buttons.push(shell(
                tr("Windows' notification settings"),
                crate::shell::Event::NotificationSettings,
            ));
        }
        form::group([form::buttons(buttons), form::note(theme, went)])
    }

    /// New Server Settings: Discord's notification switches to set in each
    /// server this account joins.
    fn new_server_parts(self) -> Vec<Element<'a, Message>> {
        let chosen = self.cx.layout.prefs.new_servers;
        let theme = self.cx.look.theme;
        let toggle = |label: &'static str, on: bool, change: fn(&mut NewServerSettings)| {
            let mut next = chosen;
            change(&mut next);
            switch(tr(label), on, Some(pref(Pref::NewServers(next)))).view(self.cx.look)
        };
        vec![
            form::heading(theme, tr("NEW SERVERS")),
            form::note(
                theme,
                tr(
                    "Set in each server you join from now on, as soon as you join it. Servers you're already in, and those you create, keep their own.",
                ),
            ),
            toggle("Mute Server", chosen.mute, |next| next.mute = !next.mute),
            toggle(
                "Suppress @everyone and @here",
                chosen.suppress_everyone,
                |next| next.suppress_everyone = !next.suppress_everyone,
            ),
            toggle(
                "Suppress All Role @mentions",
                chosen.suppress_roles,
                |next| next.suppress_roles = !next.suppress_roles,
            ),
            toggle("Mute New Events", chosen.mute_events, |next| {
                next.mute_events = !next.mute_events;
            }),
            toggle(
                "Mobile Push Notifications",
                !chosen.no_mobile_push,
                |next| next.no_mobile_push = !next.no_mobile_push,
            ),
        ]
    }

    pub(in crate::settings) fn notifications_page(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let prefs = &self.cx.layout.prefs;
        let on = prefs.notifications.unwrap_or(true);
        let rules = if cfg!(feature = "matrix") && self.linked() {
            tr(
                "Each Discord server's notification settings and your Matrix notification rules decide",
            )
        } else if cfg!(feature = "matrix") {
            tr("Your Matrix notification rules decide")
        } else {
            tr("Each Discord server's notification settings decide")
        };
        let voice = &self.cx.layout.voice;
        let volume = u32::from(voice.sound_volume.unwrap_or(100));
        let preset = voice.preset();
        let mut names = vec![tr("Discord")];
        names.extend(
            voice
                .sound_presets
                .iter()
                .map(|preset| preset.name.as_str()),
        );
        let chosen = voice
            .sound_preset
            .filter(|_| preset.is_some())
            .map_or(0, |index| index + 1);
        let mut buttons = row![
            action(
                theme,
                tr("New preset"),
                Kind::Plain,
                Some(pref(Pref::NewPreset))
            )
            .small()
        ]
        .spacing(8);
        let pack = |label: &'static str, event| {
            action(
                theme,
                label,
                Kind::Plain,
                Some(Message::Settings(Event::SoundPack(event))),
            )
            .small()
        };
        buttons = buttons.push(pack(tr("Import Pack"), super::sound_pack::Event::Import));
        if preset.is_some() {
            buttons = buttons
                .push(pack(tr("Export Pack"), super::sound_pack::Event::Export))
                .push(
                    action(
                        theme,
                        tr("Delete preset"),
                        Kind::Danger,
                        Some(pref(Pref::DeletePreset)),
                    )
                    .small(),
                );
        }
        let mut group = vec![
            form::heading(theme, tr("PRESET")),
            crate::controls::choices_within(theme, &names, chosen, 520.0, |index| {
                pref(Pref::SoundPreset(index))
            }),
        ];
        if let Some(preset) = preset {
            group.push(
                form::field(theme, PRESET_FIELD, tr("Preset name"), &preset.name)
                    .on_input(|name| pref(Pref::PresetName(name)))
                    .into(),
            );
        }
        group.push(buttons.wrap().into());
        let mut parts: Vec<Element<'a, Message>> = vec![
            form::title(theme, tr("Notifications")),
            switch(
                tr("Show desktop notifications"),
                on,
                Some(pref(Pref::Notifications(!on))),
            )
            .description(backcord_iced_kit::i18n::t(format!(
                "For new messages while BACKCORD isn't in front. {rules} which: usually DMs and mentions. Clicking one opens the conversation."
            )))
            .view(self.cx.look),
            {
                let in_app = prefs.in_app_notifications.unwrap_or(true);
                switch(
                    tr("Show in-app notifications"),
                    in_app,
                    Some(pref(Pref::InAppNotifications(!in_app))),
                )
                .description(tr(
                    "While BACKCORD is in front on another conversation, a message that notifies shows in a card in the window's corner. Clicking it opens the conversation.",
                ))
                .view(self.cx.look)
            },
            {
                let badge = prefs.unread_badge.unwrap_or(true);
                switch(
                    tr("Enable Unread Message Badge"),
                    badge,
                    Some(pref(Pref::UnreadBadge(!badge))),
                )
                .description(tr(
                    "Shows a red badge on the app icon when you have unread messages.",
                ))
                .view(self.cx.look)
            },
            {
                let flashing = prefs.taskbar_flashing.unwrap_or(true);
                switch(
                    tr("Enable Taskbar Flashing"),
                    flashing,
                    Some(pref(Pref::TaskbarFlashing(!flashing))),
                )
                .description(tr(
                    "Flashes the app in your taskbar when you have new notifications.",
                ))
                .view(self.cx.look)
            },
            switch(
                tr("Focus Mode"),
                prefs.focus_mode,
                Some(pref(Pref::FocusMode(!prefs.focus_mode))),
            )
            .description(tr("Disables desktop notifications & message sounds."))
            .view(self.cx.look),
            form::group([
                form::heading(theme, tr("HOW LONG NOTIFICATIONS SHOW")),
                crate::controls::choices_within(
                    theme,
                    &[
                        tr("4 seconds"),
                        tr("6 seconds"),
                        tr("12 seconds"),
                        tr("Until closed"),
                    ],
                    crate::access::notice_choice(prefs),
                    520.0,
                    |place| pref(Pref::Access(Setting::NoticeTime(place))),
                ),
                form::note(
                    theme,
                    tr("In-app notifications. With the last two, Windows also keeps desktop ones up longer, about 25 seconds."),
                ),
            ]),
            self.notice_test(),
        ];
        if cfg!(windows) {
            parts.push(self.flip(
                tr("Read notifications aloud"),
                tr("A Windows voice reads who wrote and what, when the message's sound would play. One every 5 seconds at most."),
                prefs.speak_notifications,
                |on| Pref::Access(Setting::SpeakNotifications(on)),
            ));
            parts.push(self.flip(
                tr("Recent conversations in the taskbar's menu"),
                tr("Right-click BACKCORD's taskbar icon to go back to one. Hidden while App Lock or Stream Proof is on."),
                prefs.taskbar_places.unwrap_or(true),
                |on| Pref::Access(Setting::TaskbarPlaces(on)),
            ));
        }
        // Discord's own, kept with the account, which notifies here too.
        if self.linked() {
            let games = prefs.friend_games;
            parts.push(
                switch(
                    tr("Friend Gaming Activity"),
                    games,
                    Some(pref(Pref::FriendGames(!games))),
                )
                .description(tr(
                    "A notification when a friend starts playing a game, such as \"Sam started playing Minecraft!\"",
                ))
                .view(self.cx.look),
            );
            parts.push(self.flip(
                tr("Warn before a Boost ends"),
                tr("A notification 7 days before one of your Server Boosts ends, and another the day before. Boosts that renew have none."),
                prefs.boost_ending.unwrap_or(true),
                |on| Pref::Access(Setting::BoostEnding(on)),
            ));
            parts.push(form::group(vec![
                form::heading(theme, tr("Someone reacts to my messages")),
                crate::controls::choices_within(
                    theme,
                    &[tr("All Messages"), tr("Only Direct Messages"), tr("Never")],
                    usize::from(self.cx.state.reaction_notifications.min(2)),
                    520.0,
                    |index| pref(Pref::ReactionNotifications(index as u8)),
                ),
            ]));
            parts.extend(self.new_server_parts());
            parts.extend(self.email_parts());
        }
        let silent = prefs.disable_all_sounds;
        parts.extend([
            form::heading(theme, tr("SOUNDS")),
            switch(
                tr("Disable All Notification Sounds"),
                silent,
                Some(pref(Pref::DisableAllSounds(!silent))),
            )
            .description(tr(
                "Disables all notification sounds, including voice & video sound effects. Your individual sound preferences will be saved and restored if you turn this on.",
            ))
            .view(self.cx.look),
            form::note(
                theme,
                tr(
                    "They play on the speakers chosen for calls, and a message's not for the conversation in front of you. Choose a file for a sound below to play your own: that makes a preset.",
                ),
            ),
            slider(tr("Volume"), volume, 200, |value| {
                pref(Pref::SoundVolume(value, false))
            })
            .on_release(pref(Pref::SoundVolume(volume, true)))
            .view(theme),
            form::group(group),
        ]);
        if let Some(why) = &self.s.sound_note {
            parts.push(form::error(theme, why.as_str()).into());
        }
        // Its button is an icon alone, in each sound's row.
        form::note_name(tr("Make a sound"));
        let mut each = column![].spacing(12);
        for (index, (name, sound)) in SOUND_NAMES.iter().zip(Sound::ALL).enumerate() {
            let value = u32::from(voice.sound_percent(sound));
            // Whose it is with no file chosen.
            let (own, own_again) = if sound.discord_file().is_some() {
                (tr("Discord's"), tr("Play Discord's"))
            } else {
                (tr("BACKCORD's"), tr("Play BACKCORD's"))
            };
            let file = preset.and_then(|preset| preset.files.get(&sound));
            // Its switch: off is its volume at 0%, on its own again.
            let (icon, label, switched) = if value == 0 {
                let on = u32::from(sound.default_percent());
                (
                    Icon::VolumeOff,
                    tr("Turn on"),
                    if on == 0 { 100 } else { on },
                )
            } else {
                (Icon::Volume, tr("Turn off"), 0)
            };
            let mut controls = row![
                self.cx
                    .look
                    .icon_button(icon, label, pref(Pref::EachSound(index, switched, true)))
                    .size(32.0, 18),
                container(
                    slider(tr(name), value, 100, move |value| {
                        pref(Pref::EachSound(index, value, false))
                    })
                    .on_release(pref(Pref::EachSound(index, value, true)))
                    .view(theme)
                )
                .width(Length::Fill),
                self.cx
                    .look
                    .icon_button(Icon::Play, tr("Play"), pref(Pref::PlaySound(index)))
                    .size(32.0, 18),
                self.cx
                    .look
                    .icon_button(
                        Icon::Folder,
                        tr("Choose a sound"),
                        Message::Settings(Event::PickSound(index)),
                    )
                    .size(32.0, 18),
                self.cx
                    .look
                    .icon_button(
                        Icon::Music,
                        tr("Make a sound"),
                        Message::Settings(Event::SoundMaker(super::sound_maker::Event::Open(
                            index,
                        ))),
                    )
                    .size(32.0, 18),
            ]
            .spacing(12)
            .align_y(Alignment::Center);
            if file.is_some() {
                controls = controls.push(
                    self.cx
                        .look
                        .icon_button(Icon::Refresh, own_again, pref(Pref::ClearSound(index)))
                        .size(32.0, 18),
                );
            }
            let source = file.map_or(own, |file| file.name.as_str());
            let maker = self
                .s
                .sound_maker
                .as_ref()
                .filter(|maker| maker.index == index);
            each = each.push(
                column![
                    controls,
                    crate::elide::elide(source).size(12).color(theme.muted)
                ]
                .spacing(2)
                .push(maker.map(|maker| self.sound_maker(maker))),
            );
        }
        parts.push(each.into());
        parts.extend(self.homed_plugins(crate::settings::Section::Notifications));
        parts.push(self.page_reset(crate::settings::Section::Notifications));
        form::page(parts)
    }
}
