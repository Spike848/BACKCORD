//! Server Profile, Engagement and Boost Perks: what the server is called
//! and looks like, where system messages go and which, how members who set
//! nothing are notified, where idle members move, and the pictures and
//! progress bar that boosting unlocks. Each edits the core's draft, which
//! the bar saves.

use backcord_core::{
    application::{
        AFK_TIMEOUTS, BOOSTED, BoostPage, DESCRIPTION_LIMIT, EngagementPage, ProfilePage,
        SETUP_TIPS, ServerSettings, SettingsChoice, SettingsText, SettingsToggle, WELCOME,
        WELCOME_STICKER,
    },
    chat::ServerPicture,
};
use iced::{
    Alignment, Element, Length,
    widget::{column, row, text},
};

use super::View;
use super::{DESCRIPTION, Drop, Event, Screen, message, picture_box};
use crate::{
    app::Message,
    controls::{Kind, action},
    fonts::{BOLD, SEMIBOLD},
    form,
};

/// The inactive timeouts' names, as [`AFK_TIMEOUTS`] lists them.
const TIMEOUTS: [&str; 5] = [
    "1 minute",
    "5 minutes",
    "15 minutes",
    "30 minutes",
    "1 hour",
];

/// Engagement's switches: each system message's bit and words.
const SYSTEM_MESSAGES: [(u64, &str); 4] = [
    (
        WELCOME,
        "Send a random welcome message when someone joins this server.",
    ),
    (
        WELCOME_STICKER,
        "Prompt members to reply to welcome messages with a sticker.",
    ),
    (BOOSTED, "Send a message when someone boosts this server."),
    (SETUP_TIPS, "Send helpful tips for server setup."),
];

impl<'a> View<'a> {
    /// Server Profile: the name, the icon with Change and Remove, and the
    /// description with how much of it is left.
    pub(super) fn server_profile_page(
        self,
        core: &'a ServerSettings,
        page: &'a ProfilePage,
        screen: &'a Screen,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !core.saving;
        let reading = core.reading.is_some();
        let (url, new) = page.icon();
        let icon: Element<'a, Message> = match new {
            Some(picture) => picture_box(
                self.cx,
                None,
                Some(picture),
                80.0,
                80.0,
                40.0,
                column![].into(),
            ),
            None => self.cx.avatar(url, &page.name, 80.0, 40.0, 1.0),
        };
        let mut buttons = vec![
            action(
                theme,
                backcord_iced_kit::i18n::tr("Change Server Icon"),
                Kind::Plain,
                (ready && !reading).then(|| message(Event::Pick(ServerPicture::Icon))),
            )
            .into(),
        ];
        if url.is_some() || new.is_some() {
            buttons.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Remove Icon"),
                    Kind::Ghost,
                    ready.then(|| message(Event::Remove(ServerPicture::Icon))),
                )
                .into(),
            );
        }
        let left = DESCRIPTION_LIMIT as i64 - page.description.trim().chars().count() as i64;
        form::page([
            form::title(theme, backcord_iced_kit::i18n::tr("Server Profile")),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Customize how your server appears in invite links and, if enabled, in Server Discovery and Announcement Channel messages.",
                ),
            ),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("NAME")),
                form::entry(theme, "server-name", "", &page.name)
                    .on_input_maybe(
                        ready.then_some(|text| message(Event::Write(SettingsText::Name, text))),
                    )
                    .into(),
            ]),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("ICON")),
                row![
                    icon,
                    column![
                        form::note(
                            theme,
                            if reading {
                                backcord_iced_kit::i18n::tr("Reading the picture...")
                            } else {
                                backcord_iced_kit::i18n::tr(
                                    "We recommend an image of at least 512x512.",
                                )
                            }
                        ),
                        form::buttons(buttons)
                    ]
                    .spacing(form::TIGHT)
                ]
                .spacing(form::GAP)
                .align_y(Alignment::Center)
                .into(),
            ]),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("DESCRIPTION")),
                form::area(
                    theme,
                    &screen.description,
                    DESCRIPTION,
                    backcord_iced_kit::i18n::tr("Tell people what your server is about."),
                    left,
                    ready,
                    |event| message(Event::Description(event)),
                ),
            ]),
        ])
    }

    /// Engagement: the system messages' channel and switches (which wait
    /// for a channel), the default notifications, and the inactive channel
    /// with its timeout (which waits for one).
    pub(super) fn engagement_page(
        self,
        core: &'a ServerSettings,
        page: &'a EngagementPage,
        screen: &'a Screen,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !core.saving;
        let app = &self.cx.app;
        let text_channels = app.settings_channels(&core.server, false);
        let voice_channels = app.settings_channels(&core.server, true);
        let system = channel_list(
            backcord_iced_kit::i18n::tr("No System Messages"),
            &text_channels,
            page.system_channel.as_deref(),
        );
        let afk = channel_list(
            backcord_iced_kit::i18n::tr("No Inactive Channel"),
            &voice_channels,
            page.afk_channel.as_deref(),
        );
        let open = screen.open;
        let system_channels = text_channels;
        let system_drop = form::dropdown(
            system.0,
            Some(system.1),
            open == Some(Drop::SystemChannel),
            message(Event::Drop(Drop::SystemChannel)),
            move |index| {
                let channel = index
                    .checked_sub(1)
                    .and_then(|index| system_channels.get(index))
                    .map(|(id, _)| id.clone());
                message(Event::Choose(SettingsChoice::SystemChannel(channel)))
            },
        )
        .enabled(ready)
        .view(self.cx.look);
        let mut parts = vec![
            form::title(theme, backcord_iced_kit::i18n::tr("Engagement")),
            form::group([
                form::heading(
                    theme,
                    backcord_iced_kit::i18n::tr("SYSTEM MESSAGES CHANNEL"),
                ),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "This is the channel we send system event messages to. These can be turned off at any time.",
                    ),
                ),
                system_drop,
            ]),
        ];
        let sends = page.system_channel.is_some();
        for (bit, words) in SYSTEM_MESSAGES {
            parts.push(
                form::switch(
                    backcord_iced_kit::i18n::tr(words),
                    page.sends(bit),
                    (ready && sends)
                        .then(|| message(Event::Toggle(SettingsToggle::SystemMessage(bit)))),
                )
                .view(self.cx.look),
            );
        }
        let voice = voice_channels;
        let afk_drop = form::dropdown(
            afk.0,
            Some(afk.1),
            open == Some(Drop::AfkChannel),
            message(Event::Drop(Drop::AfkChannel)),
            move |index| {
                let channel = index
                    .checked_sub(1)
                    .and_then(|index| voice.get(index))
                    .map(|(id, _)| id.clone());
                message(Event::Choose(SettingsChoice::AfkChannel(channel)))
            },
        )
        .enabled(ready)
        .view(self.cx.look);
        // Discord's default, five minutes, for a timeout it doesn't offer.
        let timeout = AFK_TIMEOUTS
            .iter()
            .position(|seconds| *seconds == page.afk_timeout)
            .unwrap_or(1);
        let timeout_drop = form::dropdown(
            TIMEOUTS
                .iter()
                .map(|name| backcord_iced_kit::i18n::tr(name).to_owned())
                .collect(),
            Some(timeout),
            open == Some(Drop::AfkTimeout),
            message(Event::Drop(Drop::AfkTimeout)),
            |index| {
                message(Event::Choose(SettingsChoice::AfkTimeout(
                    AFK_TIMEOUTS[index],
                )))
            },
        )
        .enabled(ready && page.afk_channel.is_some())
        .view(self.cx.look);
        parts.extend([
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("DEFAULT NOTIFICATION SETTINGS")),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr("This will determine whether members who have not explicitly set their notification settings receive a notification for every message sent in this server or not."),
                ),
                crate::controls::choices(
                    theme,
                    &[backcord_iced_kit::i18n::tr("All Messages"), backcord_iced_kit::i18n::tr("Only @mentions")],
                    usize::from(page.default_notifications.min(1)),
                    |index| message(Event::Choose(SettingsChoice::Notifications(index as u8))),
                ),
            ]),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("INACTIVE CHANNEL")),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr("Automatically move members to this channel and mute them when they have been idle for longer than the inactive timeout. This does not affect browsers."),
                ),
                row![
                    // The row is shared out 19 to 13.
                    iced::widget::container(afk_drop).width(Length::FillPortion(19)),
                    iced::widget::container(timeout_drop).width(Length::FillPortion(13))
                ]
                .spacing(form::GAP)
                .into(),
            ]),
        ]);
        if let Some(widget) = &page.widget {
            parts.push(self.widget_settings(core, widget, open));
        }
        form::page(parts)
    }

    /// Engagement's Server Widget: its switch and the channel its invite is
    /// to.
    fn widget_settings(
        self,
        core: &'a ServerSettings,
        widget: &'a backcord_core::chat::ServerWidget,
        open: Option<Drop>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !core.saving;
        let channels = self.cx.app.settings_channels(&core.server, false);
        let (names, current) = channel_list(
            backcord_iced_kit::i18n::tr("No Invite"),
            &channels,
            widget.channel.as_deref(),
        );
        let invite = form::dropdown(
            names,
            Some(current),
            open == Some(Drop::ServerWidgetChannel),
            message(Event::Drop(Drop::ServerWidgetChannel)),
            move |index| {
                let channel = index
                    .checked_sub(1)
                    .and_then(|index| channels.get(index))
                    .map(|(id, _)| id.clone());
                message(Event::Choose(SettingsChoice::WidgetChannel(channel)))
            },
        )
        .enabled(ready && widget.enabled)
        .view(self.cx.look);
        form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("SERVER WIDGET")),
            form::switch(
                backcord_iced_kit::i18n::tr("Enable Server Widget"),
                widget.enabled,
                ready.then(|| message(Event::Toggle(SettingsToggle::Widget))),
            )
            .description(backcord_iced_kit::i18n::tr(
                "Embed an HTML widget on your website to display your online members, voice channels, and invite link.",
            ))
            .view(self.cx.look),
            form::heading(theme, backcord_iced_kit::i18n::tr("INVITE CHANNEL")),
            invite,
        ])
    }

    /// Boost Perks: the level, the progress bar's switch, and the banner
    /// and invite background, each with the level that unlocks it.
    pub(super) fn boost_page(
        self,
        core: &'a ServerSettings,
        page: &'a BoostPage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !core.saving && core.reading.is_none();
        let level = match page.original.premium_tier {
            0 => backcord_iced_kit::i18n::tr("No Level").to_owned(),
            tier => backcord_iced_kit::i18n::t(format!("Level {tier}")),
        };
        form::page([
            row![
                iced::widget::container(form::title(theme, backcord_iced_kit::i18n::tr("Boost Perks"))).width(Length::Fill),
                text(level).size(14).font(BOLD).color(theme.muted)
            ]
            .align_y(Alignment::Center)
            .into(),
            form::switch(
                backcord_iced_kit::i18n::tr("Show Boost progress bar"),
                page.progress_bar,
                (!core.saving).then(|| message(Event::Toggle(SettingsToggle::ProgressBar))),
            )
            .description(
                backcord_iced_kit::i18n::tr("This progress bar will display in your channel list, attached to your server name (or server banner if you have one set)."),
            )
            .view(self.cx.look),
            self.boost_background(
                page,
                ServerPicture::Banner,
                2,
                backcord_iced_kit::i18n::tr("SERVER BANNER BACKGROUND"),
                backcord_iced_kit::i18n::tr("The recommended minimum size is 960x540 and recommended aspect ratio is 16:9."),
                ready,
            ),
            self.boost_background(
                page,
                ServerPicture::Splash,
                1,
                backcord_iced_kit::i18n::tr("SERVER INVITE BACKGROUND"),
                backcord_iced_kit::i18n::tr("Servers who reach Boosting Level 1 and above get unique invite embeds with custom Server Invite Backgrounds. The recommended minimum size is 1920x1080 and recommended aspect ratio is 16:9."),
                ready,
            ),
            self.vanity(core, page),
        ])
    }

    /// The Custom Invite Link: discord.gg/ and its code, how many joined
    /// by it, and Remove Custom Invite Link; the level that unlocks it
    /// until the server has it.
    fn vanity(self, core: &'a ServerSettings, page: &'a BoostPage) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let heading = form::heading(theme, backcord_iced_kit::i18n::tr("INVITE URL"));
        if !page.vanity_unlocked() {
            return form::group([
                heading,
                form::note(theme, backcord_iced_kit::i18n::t("Unlocks at Level 3")),
            ]);
        }
        let ready = !core.saving;
        let field = form::entry(theme, "server-vanity", "", &page.vanity).on_input_maybe(
            ready.then_some(|code| message(Event::Write(SettingsText::Vanity, code))),
        );
        let mut parts = vec![
            heading,
            row![
                text("discord.gg/").size(16).color(theme.muted),
                iced::widget::container(field).width(Length::Fill)
            ]
            .spacing(form::TIGHT)
            .align_y(Alignment::Center)
            .into(),
        ];
        if let Some(uses) = page.original.vanity_uses {
            parts.push(form::note(
                theme,
                if uses == 1 {
                    backcord_iced_kit::i18n::tr("1 use").to_owned()
                } else {
                    backcord_iced_kit::i18n::t(format!("{uses} uses"))
                },
            ));
        }
        if !page.vanity.is_empty() {
            parts.push(form::buttons([action(
                theme,
                backcord_iced_kit::i18n::tr("Remove Custom Invite Link"),
                Kind::Ghost,
                ready.then(|| message(Event::Write(SettingsText::Vanity, String::new()))),
            )
            .into()]));
        }
        form::group(parts)
    }

    /// A banner or invite background: the picture at 16 by 9 (or the level
    /// that unlocks it), with Upload and Remove.
    fn boost_background(
        self,
        page: &'a BoostPage,
        kind: ServerPicture,
        level: u8,
        heading: &'a str,
        words: &'a str,
        ready: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (url, new) = page.picture(kind);
        let unlocked = page.unlocked(kind);
        let empty = text(if unlocked {
            backcord_iced_kit::i18n::tr("No image").to_owned()
        } else {
            backcord_iced_kit::i18n::t(format!("Unlocks at Level {level}"))
        })
        .size(14)
        .font(SEMIBOLD)
        .color(theme.muted);
        let mut buttons = column![action(
            theme,
            backcord_iced_kit::i18n::tr("Upload Background"),
            Kind::Plain,
            (ready && unlocked).then(|| message(Event::Pick(kind))),
        )]
        .spacing(form::TIGHT);
        if url.is_some() || new.is_some() {
            buttons = buttons.push(action(
                theme,
                backcord_iced_kit::i18n::tr("Remove Background"),
                Kind::Ghost,
                ready.then(|| message(Event::Remove(kind))),
            ));
        }
        form::group([
            form::heading(theme, heading),
            form::note(theme, words),
            row![
                picture_box(self.cx, url, new, 240.0, 135.0, 8.0, empty.into()),
                buttons
            ]
            .spacing(form::GAP)
            .align_y(Alignment::Center)
            .into(),
        ])
    }
}

/// A list of channels as a page's dropdown shows it, `none` first, and the
/// place of `chosen` in it.
fn channel_list(
    none: &str,
    channels: &[(String, String)],
    chosen: Option<&str>,
) -> (Vec<String>, usize) {
    let names = std::iter::once(none.to_owned())
        .chain(channels.iter().map(|(_, name)| name.clone()))
        .collect();
    let index = chosen
        .and_then(|chosen| channels.iter().position(|(id, _)| id == chosen))
        .map_or(0, |index| index + 1);
    (names, index)
}
