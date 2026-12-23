//! The Welcome Screen as Discord's page has it: whether it's on, with
//! Preview and the button that turns it on or off, over the screen itself
//! as members see it, edited in place: the server's icon and name, its
//! description, and up to five recommended channels, each with its emoji
//! and what it's for, dragged into order. Preview shows it as members get
//! it.

use backcord_core::{
    application::{CommunityInput, ServerSettings, WelcomePage},
    chat::{WELCOME_CHANNELS, WelcomeChannel},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length,
    widget::{column, container, row, text},
};

use super::{DIALOG, EMOJI, Event, GRIP, Place, community, local, placed, some_words};
use crate::{
    app::Message,
    controls::{Kind, action},
    dialog,
    elide::elide,
    fonts::{BOLD, SEMIBOLD},
    form,
    pictures::Icon,
    reorder::Reorder,
    server_settings::{Drop, Event as Settings, View, message},
    style::{corners, rounded},
    widgets::scroll_view,
};

/// The server's icon at the top, and the description under it at its widest.
const ICON: f32 = 64.0;
const ABOUT: f32 = 440.0;

impl<'a> View<'a> {
    /// The Welcome Screen's page.
    pub(in crate::server_settings) fn welcome_page(
        self,
        core: &'a ServerSettings,
        page: &'a WelcomePage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !core.saving;
        let draft = &page.draft;
        let places = self.places(
            &core.server,
            self.cx.app.settings_text_channels(&core.server),
        );
        let (sunken, raised) = (theme.sunken, theme.raised);
        let editor = column![
            self.welcome_head(&core.server),
            container(
                form::entry(
                    theme,
                    "welcome-description",
                    tr("What's this server about? What do people do here?"),
                    &draft.description,
                )
                .on_input_maybe(ready.then_some(|text: String| {
                    community(CommunityInput::WelcomeDescription(text))
                })),
            )
            .max_width(ABOUT),
            container(form::rule(theme)).padding([form::GAP, 0.0]),
            form::group([
                form::label(theme, tr("Top things to do")),
                form::note(theme, tr("Select up to 5 recommended channels. We suggest channels where people can interact, like channels for discussions, asking questions, reading news, or selecting roles.")),
            ]),
            self.welcome_channels(draft.channels.as_slice(), &places, ready),
        ]
        .push(
            (draft.channels.len() < WELCOME_CHANNELS)
                .then(|| self.welcome_add(&draft.channels, &places, ready)),
        )
        .spacing(form::GAP)
        .align_x(Alignment::Center);
        form::page([
            form::headline(theme, tr("Welcome Screen")),
            self.notice(
                Icon::CircleInfoFilled,
                theme.idle,
                column![
                    form::note_in(
                        tr("Onboarding is Discord's newer version of the Welcome Screen, and replaces it if enabled. Discord may refuse changes to the Welcome Screen."),
                        theme.text,
                    ),
                    row![action(
                        theme,
                        tr("Set up Onboarding"),
                        Kind::Plain,
                        Some(message(Settings::Section(
                            backcord_core::chat::SettingsSection::Onboarding,
                        ))),
                    )
                    .small()],
                ]
                .spacing(12),
            ),
            form::note_in(
                tr("If enabled, this Welcome Screen appears for new members when they join your server. This screen helps new members discover all the cool things they can do in your server!"),
                theme.secondary,
            ),
            column![
                container(self.welcome_status(page, ready))
                    .padding(form::GAP)
                    .width(Length::Fill)
                    .style(move |_| rounded(sunken, corners([8.0, 8.0, 0.0, 0.0]))),
                container(editor)
                    .padding(form::GAP)
                    .width(Length::Fill)
                    .style(move |_| rounded(raised, corners([0.0, 0.0, 8.0, 8.0]))),
            ]
            .into(),
        ])
    }

    /// Whether the screen is on, Preview, and Enable or Disable.
    fn welcome_status(self, page: &'a WelcomePage, ready: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let draft = &page.draft;
        let (mark, first, second) = if draft.enabled {
            (
                self.verdict(true, 32.0),
                "Your Welcome Screen is up and running.",
                "New members will be greeted by this screen when they join!",
            )
        } else {
            (
                self.disc(Icon::Pencil, 18, theme.text, 32.0, theme.active),
                "Changes will not take effect until you save.",
                "Don’t forget to enable when you’re finished!",
            )
        };
        let words = row![
            mark,
            column![
                text(tr(first)).size(14).font(SEMIBOLD).color(theme.text),
                text(tr(second)).size(14).color(theme.secondary),
            ]
            .spacing(2)
            .width(Length::Fill),
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let press = ready.then(|| community(CommunityInput::WelcomeEnabled));
        let buttons: Element<'a, Message> = form::buttons(
            (!draft.channels.is_empty())
                .then(|| {
                    action(
                        theme,
                        tr("Preview"),
                        Kind::Plain,
                        Some(local(Event::Preview(Some(0)))),
                    )
                    .into()
                })
                .into_iter()
                .chain([if draft.enabled {
                    action(theme, tr("Disable"), Kind::Danger, press).into()
                } else {
                    action(theme, tr("Enable"), Kind::Primary, press).into()
                }]),
        );
        if self.stacked() {
            column![words, buttons].spacing(12).into()
        } else {
            row![words, buttons]
                .spacing(12)
                .align_y(Alignment::Center)
                .into()
        }
    }

    /// The server's icon over "Welcome to" it.
    fn welcome_head(self, server: &str) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let known = self
            .cx
            .state
            .servers
            .iter()
            .find(|known| known.id == server);
        let name = known.map(|known| known.name.as_str()).unwrap_or_default();
        let icon = known.and_then(|known| known.icon.as_deref());
        column![
            self.cx.avatar(icon, name, ICON, 16.0, 1.0),
            text(t(format!("Welcome to {name}")))
                .size(24)
                .font(BOLD)
                .color(theme.text)
                .align_x(Alignment::Center),
        ]
        .spacing(form::GAP)
        .align_x(Alignment::Center)
        .width(Length::Fill)
        .into()
    }

    /// The recommended channels, each with its emoji's button, what it's
    /// for, the channel it is, and Remove, dragged by its dots.
    fn welcome_channels(
        self,
        channels: &'a [WelcomeChannel],
        places: &[Place],
        ready: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ground = theme.chat;
        let rows: Vec<Element<'a, Message>> = channels
            .iter()
            .enumerate()
            .map(|(at, channel)| {
                let (icon, name) = placed(places, &channel.channel);
                let words = column![
                    form::entry(
                        theme,
                        iced::widget::Id::from(format!("welcome-channel-{at}")),
                        tr("Description"),
                        &channel.description,
                    )
                    .on_input_maybe(ready.then_some(move |text: String| {
                        community(CommunityInput::WelcomeChannelDescription(at, text))
                    })),
                    self.channel_line(icon, name.to_owned()),
                ]
                .spacing(6)
                .width(Length::Fill);
                let card = row![
                    self.grip(),
                    self.emoji_button(
                        at,
                        channel.emoji_id.as_deref(),
                        channel.emoji_name.as_deref(),
                        ready,
                    ),
                    words,
                    self.cx
                        .look
                        .icon_button(
                            Icon::Trash,
                            tr("Remove Channel"),
                            ready.then(|| community(CommunityInput::WelcomeRemove(at))),
                        )
                        .size(32.0, 20)
                        .danger(None),
                ]
                .spacing(12)
                .align_y(Alignment::Center);
                // The room under a card is in its row, so they drag evenly.
                container(
                    container(card)
                        .padding([12, 8])
                        .width(Length::Fill)
                        .style(move |_| rounded(ground, 8)),
                )
                .padding(iced::Padding::ZERO.bottom(form::TIGHT))
                .into()
            })
            .collect();
        let movable = vec![ready; rows.len()];
        Reorder::new(rows, movable, GRIP + 8.0, |from, to| {
            community(CommunityInput::WelcomeMove(from, to))
        })
        .into()
    }

    /// Add a Channel, of those not recommended yet.
    fn welcome_add(
        self,
        chosen: &[WelcomeChannel],
        places: &[Place],
        ready: bool,
    ) -> Element<'a, Message> {
        let free: Vec<&Place> = places
            .iter()
            .filter(|place| !chosen.iter().any(|known| known.channel == place.id))
            .collect();
        let ids: Vec<String> = free.iter().map(|place| place.id.clone()).collect();
        form::dropdown(
            free.iter().map(|place| place.name.clone()).collect(),
            None,
            self.s.open == Some(Drop::WelcomeAdd),
            message(Settings::Drop(Drop::WelcomeAdd)),
            move |index| community(CommunityInput::WelcomeAdd(ids[index].clone())),
        )
        .marks(free.iter().map(|place| Some(form::Mark::Icon(place.icon))))
        .face(tr("Add a Channel").to_owned())
        .enabled(ready)
        .view(self.cx.look)
    }

    /// A channel's kind and name, small, under what's said of it.
    pub(super) fn channel_line(self, icon: Icon, name: String) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        row![
            self.cx.look.glyph(icon, 14, theme.muted),
            elide(name).size(12).color(theme.muted),
        ]
        .spacing(4)
        .width(Length::Shrink)
        .align_y(Alignment::Center)
        .into()
    }

    /// Preview: the screen as a new member gets it.
    pub(in crate::server_settings) fn welcome_preview(
        self,
        core: &'a ServerSettings,
        page: &'a WelcomePage,
    ) -> Option<Element<'a, Message>> {
        self.s.community.preview?;
        let theme = self.cx.look.theme;
        let places = self.places(
            &core.server,
            self.cx.app.settings_text_channels(&core.server),
        );
        let raised = theme.raised;
        let mut list = column![].spacing(form::TIGHT);
        for channel in &page.draft.channels {
            let (icon, name) = placed(&places, &channel.channel);
            let emoji = self.emoji_pic(
                channel.emoji_id.as_deref(),
                channel.emoji_name.as_deref(),
                EMOJI,
            );
            let mark: Element<'a, Message> = match emoji {
                Some(emoji) => emoji.into(),
                None => self.cx.look.glyph(icon, EMOJI, theme.secondary).into(),
            };
            list = list.push(
                container(
                    row![
                        mark,
                        column![
                            text(channel.description.as_str())
                                .size(16)
                                .font(SEMIBOLD)
                                .color(theme.text),
                            self.channel_line(icon, name.to_owned()),
                        ]
                        .spacing(2)
                        .width(Length::Fill),
                        self.cx.look.glyph(Icon::ChevronRight, 20, theme.secondary),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .padding([12, 16])
                .width(Length::Fill)
                .style(move |_| rounded(raised, 8)),
            );
        }
        let body = column![self.welcome_head(&core.server)]
            .push(some_words(&page.draft.description).map(|words| {
                text(words)
                    .size(16)
                    .color(theme.secondary)
                    .align_x(Alignment::Center)
            }))
            .push(
                container(form::label(theme, tr("First things to do in the server")))
                    .width(Length::Fill),
            )
            .push(list)
            .push(dialog::buttons([action(
                theme,
                tr("Close"),
                Kind::Plain,
                Some(local(Event::Preview(None))),
            )
            .into()]))
            .spacing(form::GAP)
            .padding(24)
            .align_x(Alignment::Center);
        Some(self.preview_panel(body.into()))
    }

    /// A preview's dialog, which scrolls in a low window.
    pub(super) fn preview_panel(self, body: Element<'a, Message>) -> Element<'a, Message> {
        let look = self.cx.look;
        let body = container(
            scroll_view(body)
                .width(Length::Fill)
                .style(crate::style::scrollbar(look.theme)),
        )
        .max_height((look.window.height - 48.0).max(200.0));
        dialog::panel(
            look.theme,
            body.into(),
            DIALOG.min((look.window.width - 32.0).max(200.0)),
            None,
            local(Event::Preview(None)),
        )
    }
}
