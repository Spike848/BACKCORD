//! Server Profile, Engagement and Boost Perks: what the server is called
//! and looks like, beside its profile as others will see it; where system
//! messages go and which, how members who set nothing are notified, where
//! idle members move, its widget; and the pictures, progress bar and link
//! that boosting unlocks. Each edits the core's draft, which the bar saves.

use std::collections::HashMap;

use backcord_core::emoji::table as emojis;
use backcord_core::{
    application::{
        AFK_TIMEOUTS, BANNERS, BOOSTED, BoostPage, DESCRIPTION_LIMIT, EngagementPage, ProfilePage,
        SETUP_TIPS, ServerSettings, SettingsChoice, SettingsText, SettingsToggle, WELCOME,
        WELCOME_STICKER,
    },
    chat::{ServerPicture, ServerTrait},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Background, Color, Element, Length, Padding,
    widget::{Space, button, column, container, row, text, tooltip},
};

use super::View;
use super::{DESCRIPTION, Drop, Event, Screen, message, picture_box};
use crate::{
    app::Message,
    controls::{self, Kind, action},
    elide::elide,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    form,
    looks::Chip,
    pictures::Icon,
    style::{blend, edge, faded, hex, rounded},
    widgets::{Hover, Pic},
};

/// What's between a page's parts and the lines that divide them.
const PART: f32 = 40.0;
/// Server Profile's fields at their widest, and its preview, which a
/// window up to [`PREVIEW_FROM`] wide has no room for.
const FIELDS: f32 = 560.0;
const PREVIEW: f32 = 300.0;
const PREVIEW_FROM: f32 = 1024.0;
/// The preview's banner and icon, and how far the icon's edge stands out.
const COVER: f32 = 120.0;
const ICON: f32 = 64.0;
const ICON_EDGE: f32 = 3.0;
const TRAIT_EMOJI: u32 = 16;
/// A trait's emoji in its field, and the button it's in.
const FIELD_EMOJI: u32 = 20;
const EMOJI_BUTTON: f32 = 28.0;
/// A banner colour's face, and a trait's field, at their narrowest.
const SWATCH: f32 = 100.0;
const SWATCH_HEIGHT: f32 = 64.0;
const TRAIT: f32 = 140.0;
/// What's between the two columns a switch and its example, or a perk's
/// words and its picture, stand in.
const COLUMNS: f32 = 32.0;
/// A boost perk's picture, and the round badge in its corner.
const PICTURE: f32 = 180.0;
const BADGE: f32 = 28.0;
/// Where the Custom Invite Link's code starts in its field, after
/// `discord.gg/`.
const CODE_AT: f32 = 96.0;
/// Discord's boosting colours, which an empty perk's picture and Unlock
/// with Boosting fade between.
const BOOST_FADE: [u32; 2] = [0x4173da, 0xb377f3];
/// Discord's help on the banner, the invite background and the Custom
/// Invite Link.
const BANNER_HELP: &str = "https://support.discord.com/hc/articles/360028716472";
const SPLASH_HELP: &str = "https://support.discord.com/hc/articles/4415841146391";
const VANITY_HELP: &str = "https://support.discord.com/hc/articles/115001542132";
/// The banner colours' names, as [`BANNERS`] lists them.
const BANNER_NAMES: [&str; 9] = [
    "Pink", "Red", "Orange", "Yellow", "Purple", "Blue", "Teal", "Green", "Black",
];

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

/// Whether Server Profile's preview has room in a window `width` wide.
pub(super) fn previews(width: f32) -> bool {
    width > PREVIEW_FROM
}

/// The pictures Server Profile shows: the icon, and its traits' own emoji.
pub(super) fn profile_pictures(page: &ProfilePage) -> Vec<String> {
    page.icon()
        .0
        .map(str::to_owned)
        .into_iter()
        .chain(page.traits.iter().filter_map(|one| {
            backcord_core::discord::custom_emoji_picture(one.emoji_id.as_deref()?, one.animated)
        }))
        .collect()
}

impl<'a> View<'a> {
    /// Server Profile: the name, the icon with Change and Remove, the
    /// banner's colour, the traits, the description with how much of it is
    /// left, and who sees it all; its preview beside them.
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
        let mut buttons = vec![
            action(
                theme,
                tr("Change Server Icon"),
                Kind::Primary,
                (ready && !reading).then(|| message(Event::Pick(ServerPicture::Icon))),
            )
            .into(),
        ];
        if url.is_some() || new.is_some() {
            buttons.push(critical(
                theme,
                tr("Remove Icon"),
                ready.then(|| message(Event::Remove(ServerPicture::Icon))),
            ));
        }
        let previews = previews(self.cx.look.window.width);
        let mut width = crate::sheet::page_width(self.cx.look.window.width, previews);
        if previews {
            width -= PREVIEW + PART;
        }
        let width = width.min(FIELDS);
        let left = DESCRIPTION_LIMIT as i64 - page.description.trim().chars().count() as i64;
        let ground = self.banner_colour(page);
        let shown = page.banner.as_deref();
        let swatches = std::iter::once(self.banner_swatch(
            self.icon_colour(page),
            "Server Icon Color",
            shown.is_none(),
            ready.then_some(None),
        ))
        .chain(
            BANNERS
                .iter()
                .zip(BANNER_NAMES)
                .enumerate()
                .map(|(index, (colour, name))| {
                    self.banner_swatch(
                        code(colour),
                        name,
                        shown.is_some_and(|shown| shown.eq_ignore_ascii_case(colour)),
                        ready.then_some(Some(index)),
                    )
                }),
        )
        .collect();
        let traits = page
            .traits
            .iter()
            .enumerate()
            .map(|(index, one)| self.trait_field(index, one, ready))
            .collect();
        let privacy = form::switch(
            tr("Private Profile"),
            page.private,
            (ready && page.may_hide())
                .then(|| message(Event::Toggle(SettingsToggle::PrivateProfile))),
        )
        .description(tr(
            "When enabled, only server members can view profile content. Non-members won't be able to see this content unless they have an invite.",
        ))
        .view(self.cx.look);
        let privacy = form::group([privacy]
            .into_iter()
            .chain(page.original.discoverable.then(|| {
                text(tr(
                    "Discoverable servers cannot have their content hidden. You can change this setting in Access.",
                ))
                .size(12)
                .color(theme.muted)
                .into()
            })));
        let fields = form::divided(
            theme,
            PART,
            [
                column![
                    form::group([
                        form::headline(theme, tr("Server Profile")),
                        form::note_in(
                            tr(
                                "Customize how your server appears in invite links and, if enabled, in Server Discovery and Announcement Channel messages",
                            ),
                            theme.secondary,
                        ),
                    ]),
                    column![
                        form::label(theme, tr("Name")),
                        form::entry(theme, "server-name", "", &page.name).on_input_maybe(
                            ready.then_some(|text| message(Event::Write(SettingsText::Name, text))),
                        ),
                    ]
                    .push(
                        page.problem()
                            .filter(|_| !page.name_fits())
                            .map(|problem| form::error(theme, t(problem)))
                    )
                    .spacing(form::TIGHT),
                ]
                .spacing(PART)
                .into(),
                form::group([
                    form::label(theme, tr("Icon")),
                    form::note(
                        theme,
                        if reading {
                            tr("Reading the picture...")
                        } else {
                            tr("We recommend an image of at least 512x512.")
                        },
                    ),
                    form::buttons(buttons),
                ]),
                form::group([
                    form::label(theme, tr("Banner")),
                    tiled(swatches, width, SWATCH),
                ]),
                form::group([
                    form::label(theme, tr("Traits")),
                    form::note(
                        theme,
                        tr("Add up to 5 traits to show off your server’s interests and personality."),
                    ),
                    tiled(traits, width, TRAIT),
                ]),
                form::group([
                    form::label(theme, tr("Description")),
                    form::note(
                        theme,
                        tr("How did your server get started? Why should people join?"),
                    ),
                    form::area(
                        theme,
                        &screen.description,
                        DESCRIPTION,
                        tr("Tell the world a bit about this server."),
                        left,
                        ready,
                        |event| message(Event::Description(event)),
                    ),
                ]),
                self.columns(privacy, self.private_card(page.private)),
            ],
        );
        let fields = container(fields).max_width(FIELDS).width(Length::Fill);
        if !previews {
            return fields.into();
        }
        row![fields, self.profile_preview(core, page, ground)]
            .spacing(PART)
            .into()
    }

    /// The colour the icon gives the banner: the one that stands out most
    /// in it, once it has come, kept while the icon stays.
    fn icon_colour(self, page: &ProfilePage) -> Color {
        let (url, new) = page.icon();
        let picture = new.or_else(|| self.cx.state.pictures.get(url?));
        let Some(picture) = picture else {
            return self.cx.look.theme.edge;
        };
        let key = std::sync::Arc::as_ptr(picture) as usize;
        let known = self.s.icon_colour.get().filter(|(of, _)| *of == key);
        let colour = known.map_or_else(
            || {
                let colour = backcord_core::dominant_colour::dominant(
                    &picture.rgba,
                    crate::pictures::byte_order(picture),
                );
                self.s.icon_colour.set(Some((key, colour)));
                colour
            },
            |(_, colour)| colour,
        );
        colour.map_or(self.cx.look.theme.edge, hex)
    }

    /// The banner's colour as the draft has it.
    fn banner_colour(self, page: &ProfilePage) -> Color {
        page.banner
            .as_deref()
            .map_or_else(|| self.icon_colour(page), code)
    }

    /// One of the banner's colours, ringed while chosen, named in its tip;
    /// `choice` is its place in [`BANNERS`], or none for the icon's.
    fn banner_swatch(
        self,
        colour: Color,
        name: &'static str,
        chosen: bool,
        choice: Option<Option<usize>>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (line, ring) = (theme.line, theme.accent);
        let face =
            crate::widgets::press::press(
                tr(name),
                crate::widgets::press::Role::Option { chosen },
                theme.text,
                choice.map(|choice| message(Event::Choose(SettingsChoice::ProfileBanner(choice)))),
            )
            .round(8.0, -1.0)
            .wrap(
                button(Space::new())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .on_press_maybe(choice.map(|choice| {
                        message(Event::Choose(SettingsChoice::ProfileBanner(choice)))
                    }))
                    .style(move |_, _| button::Style {
                        background: Some(cover(colour)),
                        border: edge(line, 8),
                        ..Default::default()
                    }),
            );
        // The chosen one stands in a ring, a gap between them.
        let face = container(face)
            .padding(if chosen { 4 } else { 0 })
            .height(SWATCH_HEIGHT)
            .style(move |_| container::Style {
                border: if chosen {
                    edge(ring, 10)
                } else {
                    iced::Border::default()
                },
                ..Default::default()
            });
        tooltip(face, controls::tip(theme, tr(name)), tooltip::Position::Top)
            .gap(6)
            .into()
    }

    /// A trait's field: at its start the button that picks its emoji,
    /// showing it, or a grey smile until it has one; at its end, once it
    /// has words or an emoji, the X that clears both.
    fn trait_field(self, index: usize, one: &'a ServerTrait, ready: bool) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let used = !one.label.is_empty() || one.emoji.is_some() || one.emoji_id.is_some();
        let field = form::entry(
            theme,
            iced::widget::Id::from(format!("server-trait-{index}")),
            "",
            &one.label,
        )
        .padding(Padding {
            top: 9.6,
            right: if used { 34.0 } else { 12.0 },
            bottom: 9.6,
            left: 40.0,
        })
        .on_input_maybe(
            ready.then_some(move |text| message(Event::Write(SettingsText::Trait(index), text))),
        );
        let small = |face: Element<'a, Message>, side: f32, tip: String, event: Event| {
            let press = ready.then(|| message(event));
            let face = crate::widgets::press::key_button(
                tip.as_str(),
                theme.text,
                4.0,
                press.clone(),
                button(container(face).center(side))
                    .padding(0)
                    .on_press_maybe(press)
                    .style(controls::lit_style(None, theme.hover, 4.0)),
            );
            tooltip(face, controls::tip(theme, tip), tooltip::Position::Top).gap(6)
        };
        let face = self
            .trait_emoji(one, FIELD_EMOJI)
            .unwrap_or_else(|| look.glyph(Icon::Smile, FIELD_EMOJI, theme.muted).into());
        let emoji = container(small(
            face,
            EMOJI_BUTTON,
            t(format!("Add emoji for trait {}", index + 1)),
            Event::TraitEmoji(index),
        ))
        .id(iced::widget::Id::from(format!(
            "server-trait-emoji-{index}"
        )));
        let clear = used.then(|| {
            container(small(
                look.glyph(Icon::X, 16, theme.secondary).into(),
                24.0,
                tr("Clear").to_owned(),
                Event::ClearTrait(index),
            ))
            .id(iced::widget::Id::from(format!(
                "server-trait-clear-{index}"
            )))
        });
        iced::widget::stack![
            field,
            row![emoji, Space::new().width(Length::Fill)]
                .push(clear)
                .padding([0, 6])
                .height(Length::Fill)
                .align_y(Alignment::Center)
        ]
        .width(Length::Fill)
        .into()
    }

    /// A trait's emoji `size` across, still, once its picture is there.
    fn trait_emoji(self, one: &ServerTrait, size: u32) -> Option<Element<'a, Message>> {
        let picture = match (&one.emoji_id, &one.emoji) {
            (Some(id), _) => self.cx.picture(
                &backcord_core::discord::custom_emoji_picture(id, one.animated)?,
                size,
                size,
                false,
            ),
            (None, Some(name)) => {
                let (key, _) = backcord_core::emoji::discord_key(name, &HashMap::new())?;
                self.cx.emoji_picture(emojis::get(&key)?.as_str(), size)
            }
            (None, None) => None,
        }?;
        Some(Pic::square(picture, size as f32).into())
    }

    /// What someone outside the server sees of a private profile, faded
    /// while the profile isn't one.
    fn private_card(self, private: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let page = theme.chat;
        let shown = move |colour: Color| {
            if private {
                colour
            } else {
                crate::theme::mix(colour, page, 0.5)
            }
        };
        let (raised, line) = (shown(theme.raised), shown(theme.edge));
        let mark = shown(theme.button_default);
        let icon = container(text("?").size(28).font(BOLD).color(shown(theme.secondary)))
            .center(ICON)
            .style(move |_| rounded(mark, 18));
        container(
            column![
                card_top(Background::Color(shown(theme.sunken)), icon.into(), raised),
                column![
                    text(tr("Private Server"))
                        .size(20)
                        .font(MEDIUM)
                        .color(shown(theme.text)),
                    text(tr("The server has limited who can see this profile."))
                        .size(14)
                        .color(shown(theme.muted)),
                ]
                .spacing(4)
                .padding(Padding {
                    top: 8.0,
                    right: 16.0,
                    bottom: 16.0,
                    left: 16.0,
                })
            ]
            .width(Length::Fill),
        )
        .padding(1)
        .style(move |_| container::Style {
            border: edge(line, 16),
            ..rounded(raised, 16)
        })
        .into()
    }

    /// The server's profile as others see it: the banner, the icon over its
    /// edge, which a click changes, the name with its tick and tag, how
    /// many are in it and when it was made, what it says of itself, and its
    /// traits.
    fn profile_preview(
        self,
        core: &'a ServerSettings,
        page: &'a ProfilePage,
        ground: Color,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (url, new) = page.icon();
        let icon: Element<'a, Message> = match new {
            Some(picture) => picture_box(
                self.cx,
                None,
                Some(picture),
                ICON,
                ICON,
                18.0,
                Space::new().into(),
            ),
            None => self.cx.avatar(url, &page.name, ICON, 18.0, 1.0),
        };
        let raised = theme.raised;
        let over: Element<'a, Message> =
            container(self.cx.look.glyph(Icon::Pencil, 20, Color::WHITE))
                .center(ICON)
                .style(|_| rounded(faded(Color::BLACK, 0.4), 18))
                .into();
        let icon = crate::widgets::press::key_button(
            tr("Change Server Icon"),
            theme.text,
            18.0,
            (!core.saving && core.reading.is_none())
                .then(|| message(Event::Pick(ServerPicture::Icon))),
            button(Hover::new(icon, over))
                .padding(0)
                .on_press_maybe(
                    (!core.saving && core.reading.is_none())
                        .then(|| message(Event::Pick(ServerPicture::Icon))),
                )
                .style(|_, _| button::Style::default()),
        );
        let top = card_top(cover(ground), icon, raised);
        let known = self.known(core);
        let tag = known.and_then(|known| known.tag.as_ref()).map(|tag| {
            self.cx.tag_chip(
                &tag.text,
                tag.badge.as_deref(),
                Chip {
                    size: 12.0,
                    font: SEMIBOLD,
                    height: 18.0,
                    pad: 4.0,
                    radius: 4.0,
                    fill: theme.sunken,
                    ink: theme.text,
                },
                1.0,
            )
        });
        let tick = known
            .is_some_and(|known| known.verified)
            .then(|| self.cx.look.drawn(Icon::Verified, 16));
        let count = |dot: Color, count: u64, words: String| {
            row![
                controls::bar(dot, 8, 8).style(move |_| rounded(dot, 4)),
                text(format!(
                    "{} {words}",
                    backcord_iced_kit::i18n::grouped(count)
                ))
                .size(14)
                .color(theme.muted),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
        };
        let made = backcord_core::clock::month(page.original.created_ms / 1000);
        let names = column![
            row![]
                .push(tick)
                .push(
                    elide(page.name.as_str())
                        .size(16)
                        .font(SEMIBOLD)
                        .color(theme.text),
                )
                .push(tag)
                .spacing(4)
                .align_y(Alignment::Center),
            row![]
                .push(page.original.online.map(|online| count(
                    crate::style::good(theme),
                    online,
                    tr("Online").to_owned()
                )))
                .push(page.original.members.map(|members| {
                    let words = if members == 1 { "Member" } else { "Members" };
                    count(theme.faint, members, tr(words).to_owned())
                }))
                .spacing(8),
        ]
        .push(
            (!made.is_empty()).then(|| text(t(format!("Est. {made}"))).size(14).color(theme.muted)),
        );
        let mut body = column![].spacing(16);
        let said = page.description.trim();
        if !said.is_empty() {
            body = body.push(text(said).size(14).color(theme.muted));
        }
        let line = theme.edge;
        let traits: Vec<Element<'a, Message>> = page
            .shown_traits()
            .map(|one| {
                container(
                    row![]
                        .push(self.trait_emoji(one, TRAIT_EMOJI))
                        .push(text(one.label.as_str()).size(14).color(theme.secondary))
                        .spacing(4)
                        .align_y(Alignment::Center),
                )
                .padding([4, 8])
                .style(move |_| container::Style {
                    border: edge(line, 16.0),
                    ..Default::default()
                })
                .into()
            })
            .collect();
        if !traits.is_empty() {
            body = body.push(row(traits).spacing(4).wrap());
        }
        container(
            column![
                top,
                container(names).padding(Padding {
                    top: 8.0,
                    right: 16.0,
                    bottom: 8.0,
                    left: 16.0,
                }),
                container(body).padding(Padding {
                    top: 0.0,
                    right: 16.0,
                    bottom: 16.0,
                    left: 16.0,
                }),
            ]
            .width(Length::Fill),
        )
        .width(PREVIEW)
        .padding(1)
        .style(move |_| container::Style {
            border: edge(line, 16.0),
            ..rounded(raised, 16)
        })
        .into()
    }

    /// The server as the rail knows it.
    fn known(self, core: &ServerSettings) -> Option<&'a backcord_core::chat::ChatServer> {
        self.cx
            .state
            .servers
            .iter()
            .find(|known| known.id == core.server)
            .map(std::sync::Arc::as_ref)
    }

    /// What marks each of `channels` in a dropdown, as the sidebar does,
    /// after none for its first choice.
    fn channel_marks(
        self,
        core: &ServerSettings,
        channels: &[(String, String)],
        voice: bool,
    ) -> Vec<Option<form::Mark>> {
        let guild = backcord_core::discord::parse_server(&core.server);
        let icons: HashMap<&str, Icon> = self
            .cx
            .state
            .rooms
            .iter()
            .filter_map(|room| {
                let (of, channel) = backcord_core::discord::parse_room(&room.id)?;
                (Some(of) == guild).then(|| (channel, crate::sidebar::room_icon(room)))
            })
            .collect();
        let plain = if voice { Icon::Voice } else { Icon::Hash };
        std::iter::once(None)
            .chain(channels.iter().map(|(id, _)| {
                let icon = icons.get(id.as_str()).copied().unwrap_or(plain);
                Some(form::Mark::Icon(icon))
            }))
            .collect()
    }

    /// Engagement: the system messages' switches (which wait for a channel)
    /// and channel, the default notifications, the inactive channel with
    /// its timeout (which waits for one), and the widget.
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
            tr("No System Messages"),
            &text_channels,
            page.system_channel.as_deref(),
        );
        let afk = channel_list(
            tr("No Inactive Channel"),
            &voice_channels,
            page.afk_channel.as_deref(),
        );
        let system_marks = self.channel_marks(core, &text_channels, false);
        let afk_marks = self.channel_marks(core, &voice_channels, true);
        let open = screen.open;
        let system_drop = form::dropdown(
            system.0,
            system.1,
            open == Some(Drop::SystemChannel),
            message(Event::Drop(Drop::SystemChannel)),
            move |index| {
                let channel = index
                    .checked_sub(1)
                    .and_then(|index| text_channels.get(index))
                    .map(|(id, _)| id.clone());
                message(Event::Choose(SettingsChoice::SystemChannel(channel)))
            },
        )
        .marks(system_marks)
        .enabled(ready);
        let system_drop = named(system_drop, system.1).view(self.cx.look);
        let sends = page.system_channel.is_some();
        let mut system = column![form::group([
            form::label(theme, tr("System Messages")),
            form::note(
                theme,
                tr("Configure system event messages sent to your server."),
            ),
        ])]
        .spacing(form::GAP);
        for (bit, words) in SYSTEM_MESSAGES {
            system = system.push(
                form::switch(
                    tr(words),
                    page.sends(bit),
                    (ready && sends)
                        .then(|| message(Event::Toggle(SettingsToggle::SystemMessage(bit)))),
                )
                .view(self.cx.look),
            );
        }
        let system = system.push(form::halves(
            form::group([
                form::label(theme, tr("System Messages Channel")),
                form::note(
                    theme,
                    tr("This is the channel we send system event messages to."),
                ),
            ]),
            system_drop,
        ));
        let afk_drop = form::dropdown(
            afk.0,
            afk.1,
            open == Some(Drop::AfkChannel),
            message(Event::Drop(Drop::AfkChannel)),
            move |index| {
                let channel = index
                    .checked_sub(1)
                    .and_then(|index| voice_channels.get(index))
                    .map(|(id, _)| id.clone());
                message(Event::Choose(SettingsChoice::AfkChannel(channel)))
            },
        )
        .marks(afk_marks)
        .enabled(ready);
        let afk_drop = named(afk_drop, afk.1).view(self.cx.look);
        // Discord's default, five minutes, for a timeout it doesn't offer.
        let timeout = AFK_TIMEOUTS
            .iter()
            .position(|seconds| *seconds == page.afk_timeout)
            .unwrap_or(1);
        let timeout_drop = form::dropdown(
            TIMEOUTS.iter().map(|name| tr(name).to_owned()).collect(),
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
        let levels = ["All Messages", "Only @mentions"].map(|title| form::Choice {
            title: tr(title).into(),
            description: "".into(),
            colour: None,
            offered: true,
        });
        let mut parts = vec![
            system.into(),
            form::group([
                form::label(theme, tr("Default Notification Settings")),
                form::note(
                    theme,
                    tr(
                        "This will determine whether members who have not explicitly set their notification settings receive a notification for every message sent in this server or not.",
                    ),
                ),
                form::options(
                    theme,
                    levels.into(),
                    Some(usize::from(page.default_notifications.min(1))),
                    ready,
                    |index| message(Event::Choose(SettingsChoice::Notifications(index as u8))),
                ),
                form::note(
                    theme,
                    tr(
                        "We highly recommend setting this to only @mentions for a Community Server.",
                    ),
                ),
            ]),
            form::group([
                form::halves(
                    form::group([form::label(theme, tr("Inactive Channel")), afk_drop]),
                    form::group([form::label(theme, tr("Inactive Timeout")), timeout_drop]),
                ),
                form::note(
                    theme,
                    tr(
                        "Automatically move members to this channel and mute them when they have been idle for longer than the inactive timeout. This does not affect browsers.",
                    ),
                ),
            ]),
        ];
        if let Some(widget) = &page.widget {
            parts.push(self.widget_settings(core, widget, open));
        }
        column![
            form::group([
                form::headline(theme, tr("Engagement")),
                form::note_in(
                    tr("Manage settings that help keep your server active."),
                    theme.secondary,
                ),
            ]),
            form::divided(theme, PART, parts)
        ]
        .spacing(PART)
        .into()
    }

    /// Engagement's Server Widget: its switch and, while it's on, the
    /// channel its invite is to, the server's id and the widget's JSON
    /// address, and the HTML that embeds it beside what it looks like.
    fn widget_settings(
        self,
        core: &'a ServerSettings,
        widget: &'a backcord_core::chat::ServerWidget,
        open: Option<Drop>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !core.saving;
        let mut parts = column![
            form::group([
                form::label(theme, tr("Server Widget")),
                form::note(
                    theme,
                    tr(
                        "Embed an HTML widget on your website to display your online members, voice channels, and invite link.",
                    ),
                ),
            ]),
            form::switch(
                tr("Enable Server Widget"),
                widget.enabled,
                ready.then(|| message(Event::Toggle(SettingsToggle::Widget))),
            )
            .view(self.cx.look)
        ]
        .spacing(form::GAP);
        if widget.enabled {
            let mut channels = self.cx.app.settings_channels(&core.server, false);
            let mut marks = self.channel_marks(core, &channels, false);
            let voice = self.cx.app.settings_channels(&core.server, true);
            marks.extend(self.channel_marks(core, &voice, true).into_iter().skip(1));
            channels.extend(voice);
            let (names, current) =
                channel_list(tr("No Invite"), &channels, widget.channel.as_deref());
            let invite = form::dropdown(
                names,
                current,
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
            .marks(marks)
            .enabled(ready);
            let invite = named(invite, current).view(self.cx.look);
            parts = parts.push(form::group([
                form::label(theme, tr("Invite Channel")),
                form::note(
                    theme,
                    tr(
                        "If a channel is selected then an invite link will be generated with the widget, otherwise only online members and voice channels will be provided.",
                    ),
                ),
                invite,
            ]));
            let id = backcord_core::discord::parse_server(&core.server).unwrap_or_default();
            parts = parts
                .push(self.columns(
                    form::group([
                        form::label(theme, tr("Server ID")),
                        self.copy_field(id.to_owned()),
                    ]),
                    form::group([
                        form::label(theme, tr("JSON API")),
                        self.copy_field(format!(
                            "https://discord.com/api/guilds/{id}/widget.json"
                        )),
                    ]),
                ))
                .push(form::rule(theme))
                .push(self.columns(
                    form::group([
                        form::label(theme, tr("Premade Widget")),
                        form::note(
                            theme,
                            tr("Embed this HTML on your website to use Discord's beautiful pre-made widget."),
                        ),
                        form::note(
                            theme,
                            tr("If you have access to your site's users then you can dynamically add &username= to the querystring."),
                        ),
                        self.copy_field(format!(
                            "<iframe src=\"https://discord.com/widget?id={id}&theme=dark\" width=\"350\" height=\"500\" allowtransparency=\"true\" frameborder=\"0\" sandbox=\"allow-popups allow-popups-to-escape-sandbox allow-same-origin allow-scripts\"></iframe>"
                        )),
                    ]),
                    self.widget_look(core),
                ));
        }
        parts.into()
    }

    /// A text to copy, in a field, its Copy beside it saying so a moment
    /// after.
    fn copy_field(self, words: String) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let copied = self.s.copied.as_deref() == Some(words.as_str());
        let (label, kind) = if copied {
            (tr("Copied!"), Kind::Success)
        } else {
            (tr("Copy"), Kind::Primary)
        };
        let copy = action(
            theme,
            label,
            kind,
            Some(message(Event::CopyEmbed(words.clone()))),
        )
        .small();
        let (sunken, line) = (theme.sunken, theme.wash(controls::INPUT_EDGE));
        container(
            row![
                container(
                    text(words)
                        .size(14)
                        .color(theme.secondary)
                        .wrapping(text::Wrapping::None)
                )
                .width(Length::Fill)
                .clip(true),
                copy
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(Padding {
            top: 6.0,
            right: 6.0,
            bottom: 6.0,
            left: 12.0,
        })
        .style(move |_| container::Style {
            border: edge(line, controls::INPUT_RADIUS),
            ..rounded(sunken, controls::INPUT_RADIUS)
        })
        .into()
    }

    /// What the premade widget looks like: the server's name on Discord's
    /// blurple over members online.
    fn widget_look(self, core: &'a ServerSettings) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let name = self.known(core).map_or("", |known| known.name.as_str());
        let blurple = hex(crate::style::BLURPLE);
        let head = container(
            row![
                self.cx.look.glyph(Icon::Discord, 20, Color::WHITE),
                elide(name).size(14).font(SEMIBOLD).color(Color::WHITE)
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([12, 14])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(blurple.into()),
            border: iced::Border::default().rounded(crate::style::corners([7.0, 7.0, 0.0, 0.0])),
            ..Default::default()
        });
        let (live, muted) = (theme.live, theme.button_default);
        let member = |width: f32| -> Element<'a, Message> {
            row![
                container(Space::new())
                    .width(20)
                    .height(20)
                    .style(move |_| rounded(muted, 10)),
                container(Space::new())
                    .width(width)
                    .height(8)
                    .style(move |_| rounded(muted, 4)),
                container(Space::new())
                    .width(8)
                    .height(8)
                    .style(move |_| rounded(live, 4)),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        };
        let (sunken, line) = (theme.sunken, theme.edge);
        container(column![
            head,
            column![
                text(tr("Online"))
                    .size(12)
                    .font(SEMIBOLD)
                    .color(theme.muted),
                member(96.0),
                member(64.0),
                member(120.0),
                member(80.0),
            ]
            .spacing(10)
            .padding(14)
        ])
        .padding(1)
        .width(Length::Fill)
        .style(move |_| container::Style {
            border: edge(line, 8),
            ..rounded(sunken, 8)
        })
        .into()
    }

    /// Boost Perks: the progress bar's switch, the banner and the invite
    /// background, and the Custom Invite Link, each with the level that
    /// unlocks it.
    pub(super) fn boost_page(
        self,
        core: &'a ServerSettings,
        page: &'a BoostPage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ready = !core.saving && core.reading.is_none();
        let bar = form::switch(
            tr("Show Boost progress bar"),
            page.progress_bar,
            (!core.saving).then(|| message(Event::Toggle(SettingsToggle::ProgressBar))),
        )
        .description(tr(
            "Servers with the Boost progress bar enabled get more Boosts. This progress bar will display in your channel list, attached to your server name (or server banner if you have one set).",
        ))
        .view(self.cx.look);
        let bar = self.columns(bar, self.bar_example(core, page));
        column![
            form::headline(theme, tr("Boost Perks")),
            form::divided(
                theme,
                PART,
                [
                    bar,
                    self.boost_background(
                        page,
                        ServerPicture::Banner,
                        2,
                        tr("Server Banner Background"),
                        [
                            tr("This image will display at the top of your channels list."),
                            tr("The recommended minimum size is 960x540 and recommended aspect ratio is 16:9."),
                        ],
                        BANNER_HELP,
                        ready,
                    ),
                    self.boost_background(
                        page,
                        ServerPicture::Splash,
                        1,
                        tr("Server Invite Background"),
                        [
                            tr("This image will display when your server invite is viewed in a browser, as well as in invite confirmation screens and Server Onboarding."),
                            tr("The recommended minimum size is 1920x1080 and recommended aspect ratio is 16:9."),
                        ],
                        SPLASH_HELP,
                        ready,
                    ),
                    self.vanity(core, page),
                ]
            )
        ]
        .spacing(PART)
        .into()
    }

    /// What the progress bar looks like over the channels: the server's
    /// name, the next level and a bar on its way to it.
    fn bar_example(self, core: &'a ServerSettings, page: &'a BoostPage) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let name = self.known(core).map_or("", |known| known.name.as_str());
        let next = (page.original.premium_tier + 1).min(3);
        let pink = crate::style::seen(theme, crate::members::BOOST);
        let (track, ground, line) = (theme.button_default, theme.sidebar, theme.edge);
        let bar = container(row![
            container(Space::new())
                .width(Length::FillPortion(2))
                .height(8)
                .style(move |_| rounded(pink, 4)),
            Space::new().width(Length::FillPortion(1))
        ])
        .width(Length::Fill)
        .style(move |_| rounded(track, 4));
        let channel = |width: f32| -> Element<'a, Message> {
            row![
                self.cx.look.glyph(Icon::Hash, 16, theme.faint),
                container(Space::new())
                    .width(width)
                    .height(8)
                    .style(move |_| rounded(track, 4))
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        };
        container(
            column![
                row![
                    container(elide(name).size(15).font(SEMIBOLD).color(theme.text))
                        .width(Length::Fill),
                    self.cx.look.glyph(Icon::ChevronDown, 16, theme.secondary)
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                column![
                    row![
                        self.cx.look.glyph(Icon::Gem, 14, pink),
                        text(t(format!("Level {next}")))
                            .size(12)
                            .font(MEDIUM)
                            .color(theme.secondary)
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                    bar
                ]
                .spacing(6),
                channel(96.0),
                channel(128.0),
            ]
            .spacing(12),
        )
        .padding(16)
        .width(Length::Fill)
        .style(move |_| container::Style {
            border: edge(line, 8),
            ..rounded(ground, 8)
        })
        .into()
    }

    /// A perk's name, then that it's unlocked, or the level that unlocks
    /// it, which leads to Server Boost.
    fn perk(self, name: &'static str, level: u8, unlocked: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let words = |ink: Color, words: String| {
            row![
                self.cx.look.glyph(Icon::Gem, 14, ink),
                text(words).size(14).font(MEDIUM)
            ]
            .spacing(4)
            .align_y(Alignment::Center)
        };
        let (face, tip) = if unlocked {
            (
                button(words(
                    crate::style::seen(theme, crate::members::BOOST),
                    tr("Unlocked").to_owned(),
                )),
                tr("Included in Boosting"),
            )
        } else {
            (
                button(words(theme.secondary, t(format!("Level {level}"))))
                    .on_press(message(Event::BoostServer)),
                tr("Click to learn more"),
            )
        };
        let face = crate::widgets::press::key_button(
            format!("{name}: {tip}"),
            theme.text,
            4.0,
            (!unlocked).then(|| message(Event::BoostServer)),
            face.padding(0)
                .style(controls::ink_style(theme.secondary, theme.text)),
        );
        row![
            text(name).size(16).font(MEDIUM).color(theme.text),
            tooltip(face, controls::tip(theme, tip), tooltip::Position::Top).gap(6)
        ]
        .spacing(form::TIGHT)
        .align_y(Alignment::Center)
        .wrap()
        .vertical_spacing(2)
        .into()
    }

    /// Unlock with Boosting, in Discord's boosting colours: User Settings'
    /// Server Boost.
    fn unlock(self) -> Element<'a, Message> {
        let face = row![
            self.cx.look.glyph(Icon::Gem, 18, Color::WHITE),
            text(tr("Unlock with Boosting")).size(15).font(BOLD)
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        crate::widgets::press::key_button(
            tr("Unlock with Boosting"),
            self.cx.look.theme.text,
            6.0,
            Some(message(Event::BoostServer)),
            button(
                container(face)
                    .height(Length::Fill)
                    .align_y(Alignment::Center),
            )
            .padding([0, 16])
            .height(36)
            .on_press(message(Event::BoostServer))
            .style(|_, status| button::Style {
                background: Some(boosting(90.0, controls::lights(status))),
                text_color: Color::WHITE,
                border: iced::Border::default().rounded(6),
                ..Default::default()
            }),
        )
    }

    /// The Custom Invite Link: what it is, then on a card its code after
    /// discord.gg/, how many joined by it, and Remove Custom Invite Link,
    /// with the link it makes under them; only Unlock with Boosting until
    /// the server has it.
    fn vanity(self, core: &'a ServerSettings, page: &'a BoostPage) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let unlocked = page.vanity_unlocked();
        let intro = form::group([
            self.perk(tr("Custom Invite Link"), 3, unlocked),
            form::note(
                theme,
                tr(
                    "Bring others to your server easily with your own customized invite link. Heads up though, anyone with the link can join and you'll need at least one text channel that is open to all server members.",
                ),
            ),
            self.learn(VANITY_HELP),
        ]);
        if !unlocked {
            return column![intro, self.unlock()].spacing(form::GAP).into();
        }
        let ready = !core.saving;
        let kept = page.original.vanity_code.as_deref().unwrap_or_default();
        let field = form::entry(theme, "server-vanity", "", &page.vanity)
            .padding(Padding {
                top: 9.6,
                right: 12.0,
                bottom: 9.6,
                left: CODE_AT,
            })
            .on_input_maybe(
                ready.then_some(|code| message(Event::Write(SettingsText::Vanity, code))),
            );
        let field = iced::widget::stack![
            field,
            container(text("discord.gg/").size(16).color(theme.muted))
                .padding(Padding {
                    left: 12.0,
                    ..Padding::ZERO
                })
                .height(Length::Fill)
                .align_y(Alignment::Center)
        ]
        .width(Length::Fill);
        let uses = page
            .original
            .vanity_uses
            .filter(|_| !page.vanity.is_empty())
            .map(|uses| {
                text(if uses == 1 {
                    tr("1 use").to_owned()
                } else {
                    t(format!("{uses} uses"))
                })
                .size(14)
                .color(theme.muted)
            });
        let mut card = column![
            row![
                container(
                    text(tr("Invite URL"))
                        .size(14)
                        .font(SEMIBOLD)
                        .color(theme.text)
                )
                .width(Length::Fill)
            ]
            .push(uses)
            .align_y(Alignment::Center),
            field,
        ]
        .spacing(form::TIGHT)
        .padding(16);
        if !kept.is_empty() {
            card = card.push(critical(
                theme,
                tr("Remove Custom Invite Link"),
                (ready && !page.vanity.is_empty())
                    .then(|| message(Event::Write(SettingsText::Vanity, String::new()))),
            ));
        }
        let raised = theme.raised;
        column![
            intro,
            container(card)
                .width(Length::Fill)
                .style(move |_| rounded(raised, 8))
        ]
        .push((!kept.is_empty()).then(|| {
            form::note(
                theme,
                t(format!(
                    "This server is now accessible to everyone at discord.gg/{kept}"
                )),
            )
        }))
        .spacing(form::GAP)
        .into()
    }

    /// Two columns of a page's width, half each; one under the other where
    /// half is too narrow for a perk's words and its button.
    fn columns(
        self,
        left: impl Into<Element<'a, Message>>,
        right: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let page = crate::sheet::page_width(self.cx.look.window.width, false);
        if page < ABREAST {
            return column![left.into(), right.into()].spacing(form::GAP).into();
        }
        columns(left, right)
    }

    /// Learn more, which opens a `page` of Discord's help.
    fn learn(self, page: &'static str) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        crate::widgets::press::key_button(
            tr("Learn more"),
            theme.text,
            4.0,
            Some(message(Event::Help(page))),
            button(text(tr("Learn more")).size(14))
                .padding(0)
                .on_press(message(Event::Help(page)))
                .style(controls::ink_style(theme.link, theme.text)),
        )
    }

    /// A banner or invite background: its name, words and Upload (or
    /// Unlock with Boosting until its level), beside the picture, which a
    /// click changes too, over Remove.
    #[allow(
        clippy::too_many_arguments,
        reason = "a perk's own words and picture, each used once"
    )]
    fn boost_background(
        self,
        page: &'a BoostPage,
        kind: ServerPicture,
        level: u8,
        name: &'static str,
        words: [&'static str; 2],
        help: &'static str,
        ready: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (url, new) = page.picture(kind);
        let unlocked = page.unlocked(kind);
        let filled = url.is_some() || new.is_some();
        let press = (ready && unlocked).then(|| message(Event::Pick(kind)));
        let act: Element<'a, Message> = if unlocked {
            action(theme, tr("Upload Background"), Kind::Primary, press.clone()).into()
        } else {
            self.unlock()
        };
        let remove = filled.then(|| {
            container(crate::widgets::press::key_button(
                tr("Remove"),
                theme.text,
                4.0,
                ready.then(|| message(Event::Remove(kind))),
                button(text(tr("Remove")).size(14).font(SEMIBOLD))
                    .padding(0)
                    .on_press_maybe(ready.then(|| message(Event::Remove(kind))))
                    .style(controls::ink_style(theme.secondary, theme.text)),
            ))
            .center_x(Length::Fill)
        });
        self.columns(
            column![
                form::group([
                    self.perk(name, level, unlocked),
                    form::note(theme, words[0]),
                    form::note(theme, words[1]),
                    self.learn(help),
                ]),
                act
            ]
            .spacing(form::GAP),
            column![self.perk_picture(url, new, unlocked, press)]
                .push(remove)
                .spacing(10),
        )
    }

    /// A perk's picture, or its place: in Discord's boosting colours once
    /// unlocked, grey until then. A round badge in its corner and, under
    /// the pointer, words over a shade say a click changes it.
    fn perk_picture(
        self,
        url: Option<&str>,
        new: Option<&std::sync::Arc<backcord_core::chat::Picture>>,
        unlocked: bool,
        press: Option<Message>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        // Half the page, less half of what's between the columns.
        let width =
            ((crate::sheet::page_width(self.cx.look.window.width, false) - COLUMNS) / 2.0).floor();
        let filled = url.is_some() || new.is_some();
        let base = if filled {
            picture_box(self.cx, url, new, width, PICTURE, 8.0, Space::new().into())
        } else {
            let ground = if unlocked {
                boosting(45.0, false)
            } else {
                Background::Color(theme.button_default)
            };
            container(Space::new())
                .width(width)
                .height(PICTURE)
                .style(move |_| container::Style {
                    background: Some(ground),
                    border: iced::Border::default().rounded(8),
                    ..Default::default()
                })
                .into()
        };
        let fade = if unlocked { 1.0 } else { 0.5 };
        let mark = if filled {
            Icon::Pencil
        } else {
            Icon::ImagePlus
        };
        let badge = container(
            container(self.cx.look.glyph(mark, 18, faded(Color::BLACK, fade)))
                .center(BADGE)
                .style(move |_| rounded(faded(Color::WHITE, fade), BADGE / 2.0)),
        )
        .width(width)
        .align_x(Alignment::End)
        .padding(16);
        let face = iced::widget::stack![base, badge];
        if press.is_none() {
            return face.into();
        }
        let hint = if filled {
            tr("Change Background")
        } else {
            tr("Upload Background")
        };
        let over: Element<'a, Message> =
            container(text(hint).size(14).font(SEMIBOLD).color(Color::WHITE))
                .center_x(width)
                .center_y(PICTURE)
                .style(|_| rounded(faded(Color::BLACK, 0.5), 8))
                .into();
        crate::widgets::press::key_button(
            hint,
            self.cx.look.theme.text,
            8.0,
            press.clone(),
            button(Hover::new(face, over))
                .padding(0)
                .on_press_maybe(press)
                .style(|_, _| button::Style::default()),
        )
    }
}

/// The narrowest page two columns stand side by side in.
const ABREAST: f32 = 560.0;

/// Two columns of a page's width, half each.
fn columns<'a>(
    left: impl Into<Element<'a, Message>>,
    right: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    row![
        container(left).width(Length::FillPortion(1)),
        container(right).width(Length::FillPortion(1))
    ]
    .spacing(COLUMNS)
    .into()
}

/// A neutral button whose words are red: it takes something away that
/// saving still keeps.
fn critical<'a>(
    theme: &crate::theme::Theme,
    label: &'static str,
    press: Option<Message>,
) -> Element<'a, Message> {
    let ink = faded(theme.danger_text, if press.is_some() { 1.0 } else { 0.5 });
    action(theme, "", Kind::Plain, press)
        .said(label)
        .lead(text(label).size(15).font(BOLD).color(ink))
        .into()
}

/// A profile card's top: its banner, and the icon in a frame of the card's
/// `ground` standing over the banner's foot.
fn card_top<'a>(
    banner: Background,
    icon: Element<'a, Message>,
    ground: Color,
) -> Element<'a, Message> {
    let up = COVER - ICON / 2.0 - 2.0;
    let icon = container(icon)
        .padding(ICON_EDGE)
        .style(move |_| rounded(ground, 21));
    let banner = container(Space::new())
        .width(Length::Fill)
        .height(COVER)
        .style(move |_| container::Style {
            background: Some(banner),
            border: iced::Border::default().rounded(iced::border::Radius {
                bottom_right: 0.0,
                bottom_left: 0.0,
                ..iced::border::Radius::from(15)
            }),
            ..Default::default()
        });
    iced::widget::stack![
        container(banner)
            .width(Length::Fill)
            .height(up + ICON + 2.0 * ICON_EDGE),
        container(icon).padding(Padding {
            top: up,
            left: 16.0,
            ..Padding::ZERO
        })
    ]
    .into()
}

/// Discord's boosting colours at `degrees`, lighter while `lit`.
fn boosting(degrees: f32, lit: bool) -> Background {
    let [from, to] = BOOST_FADE.map(|colour| {
        let colour = hex(colour);
        if lit {
            blend(colour, faded(Color::WHITE, 0.12))
        } else {
            colour
        }
    });
    Background::Gradient(
        iced::gradient::Linear::new(iced::Degrees(degrees))
            .add_stop(0.0, from)
            .add_stop(1.0, to)
            .into(),
    )
}

/// `tiles` in rows as wide as the page, as many to a row as fit `least`
/// wide in `width`.
fn tiled<'a>(tiles: Vec<Element<'a, Message>>, width: f32, least: f32) -> Element<'a, Message> {
    let across = (((width + form::TIGHT) / (least + form::TIGHT)) as usize).max(1);
    let mut rows = column![].spacing(form::TIGHT);
    let mut tiles = tiles.into_iter().peekable();
    while tiles.peek().is_some() {
        rows = rows.push(
            row((0..across).map(|_| {
                container(tiles.next().unwrap_or_else(|| Space::new().into()))
                    .width(Length::Fill)
                    .into()
            }))
            .spacing(form::TIGHT),
        );
    }
    rows.into()
}

/// A banner's `#rrggbb` as a colour.
fn code(colour: &str) -> Color {
    hex(u32::from_str_radix(colour.trim_start_matches('#'), 16).unwrap_or_default())
}

/// A banner's fill: its colour, lighter towards its foot.
fn cover(colour: Color) -> Background {
    let light = |channel: f32| channel + (1.0 - channel) * 0.35;
    let foot = Color {
        r: light(colour.r),
        g: light(colour.g),
        b: light(colour.b),
        a: colour.a,
    };
    Background::Gradient(
        iced::gradient::Linear::new(iced::Degrees(180.0))
            .add_stop(0.2, colour)
            .add_stop(1.0, foot)
            .into(),
    )
}

/// A list of channels as a page's dropdown shows it, `none` first, and the
/// place of `chosen` in it: no place for a channel it doesn't have, one
/// deleted or of a kind it leaves out.
fn channel_list(
    none: &str,
    channels: &[(String, String)],
    chosen: Option<&str>,
) -> (Vec<String>, Option<usize>) {
    let names = std::iter::once(none.to_owned())
        .chain(channels.iter().map(|(_, name)| name.clone()))
        .collect();
    let index = match chosen {
        None => Some(0),
        Some(chosen) => channels
            .iter()
            .position(|(id, _)| id == chosen)
            .map(|index| index + 1),
    };
    (names, index)
}

/// `drop`, saying so when the channel set isn't one it lists, which is
/// not the same as none set.
fn named<'a>(
    drop: form::Dropdown<'a, Message>,
    current: Option<usize>,
) -> form::Dropdown<'a, Message> {
    if current.is_some() {
        drop
    } else {
        drop.face(tr("Unknown channel").to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_not_listed_isnt_shown_as_none_set() {
        let channels = [("1".to_owned(), "general".to_owned())];
        assert_eq!(
            channel_list("None", &channels, None),
            (vec!["None".to_owned(), "general".to_owned()], Some(0))
        );
        assert_eq!(channel_list("None", &channels, Some("1")).1, Some(1));
        assert_eq!(channel_list("None", &channels, Some("2")).1, None);
    }
}
