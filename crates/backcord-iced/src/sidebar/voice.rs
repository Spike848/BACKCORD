//! Who is in a voice channel, under its row and on its card.

use backcord_core::chat::VoicePerson;
use iced::{
    Alignment, Color, Element, Length, Padding,
    widget::{column, container, mouse_area, row, text, tooltip},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls::{self},
    elide::elide,
    fonts::{BOLD, MEDIUM, SEMIBOLD, shown_name, style_font},
    pictures::Icon,
    style::{faded, rounded},
    widgets::{Drags, RightPress},
};

use super::{Event, PERSON, VOICE_CARD_PEOPLE, VOICE_CARD_WIDTH};

impl<'a> super::View<'a> {
    /// Who is in a busy voice channel, beside its row: a line summing them
    /// up, then each person with their camera and LIVE, the first eight
    /// and how many more. This account on another client is dimmed, without
    /// its marks.
    pub(super) fn voice_channel_card(self, people: &'a [VoicePerson]) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        // Each count ("3 people", "1 live") in the interface's language.
        let summary = backcord_core::voice_roster::Roster::of(people)
            .summary()
            .split(" · ")
            .map(backcord_iced_kit::i18n::t)
            .collect::<Vec<_>>()
            .join(" · ");
        let mut card = column![elide(summary).size(12).font(BOLD).color(theme.secondary)]
            .spacing(4)
            .padding(Padding {
                top: 10.0,
                ..Padding::new(12.0)
            })
            .width(VOICE_CARD_WIDTH);
        for person in people.iter().take(VOICE_CARD_PEOPLE) {
            let opacity = if person.elsewhere { 0.5 } else { 1.0 };
            let mut line = row![
                self.cx
                    .avatar(person.avatar.as_deref(), &person.name, 20.0, 10.0, opacity),
                elide(person.name.as_str())
                    .size(14)
                    .font(MEDIUM)
                    .color(faded(marked_ink(&person.id).unwrap_or(theme.text), opacity)),
            ]
            .spacing(8)
            .height(26)
            .align_y(Alignment::Center);
            if !person.elsewhere {
                if person.video {
                    line = line.push(self.cx.look.glyph(Icon::Video, 16, theme.muted));
                }
                if person.streaming {
                    line = line.push(controls::live_pill(theme, None));
                }
            }
            card = card.push(line);
        }
        let more = people.len().saturating_sub(VOICE_CARD_PEOPLE);
        if more > 0 {
            card = card.push(
                text(backcord_iced_kit::i18n::t(format!("and {more} more")))
                    .size(12)
                    .color(theme.muted),
            );
        }
        container(card).style(controls::tip_style(theme)).into()
    }

    /// Someone in a voice channel, under its row: their avatar and name, and
    /// their camera, LIVE (which watches their stream), and mic and
    /// headphone marks. In the call this account is in, `live` says who
    /// speaks, ringed and in the text colour, and who lost their
    /// connection, faint; neither changes the row's size, and who speaks is
    /// read as the row's drawn. A
    /// right click opens their voice menu.
    pub(super) fn voice_person(
        self,
        room: &str,
        person: &'a VoicePerson,
        live: Option<&backcord_core::voice::Participant>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let id = format!("person:{room}:{}", person.id);
        let pointed = self.cx.pointed.side.as_deref() == Some(id.as_str());
        let opacity = if self.s.carried(&person.id) {
            crate::arrange::DIM
        } else if person.elsewhere && !pointed {
            0.5
        } else {
            1.0
        };
        let light = live.and_then(crate::call::light);
        // Role Colors Everywhere: their highest coloured role's, unless
        // they've lost their connection.
        let role = crate::access::role(person.color)
            .filter(|_| backcord_core::extras::role_colors_everywhere())
            .map(role_ink);
        // Mark User: the marked in bright red, over everything else.
        let own_ink = if let Some(marked) = marked_ink(&person.id) {
            Some(marked)
        } else if live.is_some_and(|live| !live.connected) {
            Some(theme.muted)
        } else {
            role
        };
        // Without a colour of their own, their name lights as they speak.
        let lit = light.filter(|_| own_ink.is_none());
        let (quiet_ink, lit_ink) = (
            faded(own_ink.unwrap_or(theme.secondary), opacity),
            faded(theme.text, opacity),
        );
        let avatar = self
            .cx
            .avatar(person.avatar.as_deref(), &person.name, 22.0, 11.0, opacity);
        // The ring of someone speaking, over its edge, at the avatar's own
        // size, so nothing grows when it comes and goes: green, or with
        // Speaking lights in profile colours their profile's, as neon.
        let avatar: Element<'a, Message> = if let Some(light) = light {
            let (top, bottom) =
                crate::call::lights::colours(self.cx, &person.id, person.avatar.as_deref())
                    .unwrap_or((theme.live, theme.live));
            let lamp = crate::call::lights::lamp(light);
            // The neon glow under the avatar, showing around it.
            let glow =
                backcord_iced_kit::tile::Glow::round((top, bottom), 22.0, 11.0, lamp.clone());
            let ring =
                backcord_iced_kit::tile::Ring::new(2.0, 11.0, Some((top, bottom))).lamp(lamp);
            iced::widget::stack![
                container(glow).width(22).height(22),
                avatar,
                container(ring).width(22).height(22),
            ]
            .into()
        } else {
            avatar
        };
        let avatar: Element<'a, Message> = container(avatar).center(28.0).into();
        // The name, then the server tag Discord draws after it.
        // Their display name style's font, as Discord draws it here.
        let look = crate::looks::name_look(
            self.cx.state.cosmetics.style(person.style.as_deref()),
            &person.name,
            true,
            theme.dark,
        );
        let styled = look.as_ref().and_then(crate::looks::NameLook::font);
        let mut shown = shown_name(person.name.as_str(), styled);
        // A guest's name says so, as Discord's client says it.
        if self.cx.app.discord_guest(room, &person.id) {
            shown = std::borrow::Cow::Owned(format!(
                "{shown} {}",
                backcord_iced_kit::i18n::tr("(Guest)")
            ));
        }
        // In the colour of what it's in, below, but while they speak.
        let mut words = elide(shown)
            .size(16)
            .font(match styled {
                Some(_) => style_font(styled, 500),
                None => MEDIUM,
            })
            .inherit();
        if let Some(light) = lit {
            words = words.lit(crate::call::lights::lamp(light), lit_ink);
        }
        let mut name = row![words].spacing(6).align_y(Alignment::Center);
        if let Some(tag) = self.cx.state.cosmetics.tag(person.tag.as_ref()) {
            let size = 15.0 * 0.72;
            name = name.push(self.cx.tag_chip(
                &tag.text,
                tag.badge.as_deref(),
                crate::looks::Chip {
                    size,
                    font: SEMIBOLD,
                    height: size * 1.3333,
                    pad: 4.0,
                    radius: 4.0,
                    fill: crate::style::CHIP,
                    ink: theme.text,
                },
                opacity,
            ));
        }
        // Platform Indicators: where they're online.
        if let Some(platforms) = self.cx.platforms(&person.id, 14, opacity) {
            name = name.push(platforms);
        }
        // Staff Tags' mark, asked only while it marks someone.
        // Staff Scanner marks every kind of staff, Staff Tags or not.
        let tags = crate::name_tags::Shown::of(&self.cx.layout.prefs);
        let scanner = self.cx.layout.prefs.staff_scanner.unwrap_or(false);
        if (scanner || tags.staff.contains(&true))
            && let Some(staff) = self
                .cx
                .app
                .staff(room, &person.id)
                .filter(|staff| scanner || tags.marks(*staff))
        {
            name = name.push(crate::name_tags::staff_mark(
                self.cx.look,
                staff,
                14.0,
                opacity,
            ));
        }
        let name =
            container(name)
                .width(Length::Fill)
                .style(move |_| iced::widget::container::Style {
                    text_color: Some(quiet_ink),
                    ..Default::default()
                });
        // The name takes the room, its marks at the row's end.
        let mut face = row![avatar, name,]
            // The avatar's frame is 6 px wider than it, which this takes back.
            .spacing(2)
            .align_y(Alignment::Center);
        // Call Timer: how long they've been in the channel, each second.
        if crate::call::dock::call_timer(&self.cx.layout.prefs)
            && let Some(since) = self.cx.call.seen.since(room, &person.id)
        {
            face = face.push(
                container(
                    crate::call::dock::clock(since)
                        .figures()
                        .size(12)
                        .color(faded(theme.muted, opacity)),
                )
                .padding([0, 4]),
            );
        }
        if !person.elsewhere {
            if person.video {
                face = face.push(self.cx.look.glyph(Icon::Video, 16, theme.muted));
            }
            if person.streaming {
                let local = live.is_some_and(|live| live.local);
                let watch = (!local).then(|| {
                    Message::Call(crate::call::Event::ShowPerson(
                        room.to_owned(),
                        person.id.clone(),
                    ))
                });
                let pill = controls::live_pill(theme, watch);
                // Stream Peek: the stream's preview over LIVE, asked for
                // as the pointer comes.
                if backcord_core::extras::stream_peek() && !local {
                    let peek = mouse_area(pill).on_enter(Message::Side(Event::Peek(
                        room.to_owned(),
                        person.id.clone(),
                    )));
                    // Bigger Stream Preview: twice as large.
                    let (wide, high) =
                        if self.cx.layout.prefs.bigger_stream_preview.unwrap_or(false) {
                            (640, 360)
                        } else {
                            (320, 180)
                        };
                    let preview: Element<'a, Message> = match self
                        .cx
                        .state
                        .stream_previews
                        .get(&person.id)
                        .and_then(|url| self.cx.picture(url, wide, high, true))
                    {
                        Some(picture) => crate::widgets::Pic::new(
                            picture,
                            iced::Size::new(wide as f32, high as f32),
                        )
                        .radius(6.0)
                        .into(),
                        None => text(backcord_iced_kit::i18n::tr("Loading the stream's preview…"))
                            .size(12)
                            .color(theme.muted)
                            .into(),
                    };
                    face = face.push(
                        tooltip(
                            peek,
                            container(preview)
                                .padding(4)
                                .style(controls::tip_style(theme)),
                            tooltip::Position::Right,
                        )
                        .gap(8),
                    );
                } else {
                    face = face.push(pill);
                }
            }
            // Each mark as Discord's voice state says, so muted, deafened
            // and both tell apart, named in its tooltip; one this account
            // just gave shows at once.
            let asked = &self.cx.state.asked_voice;
            let server = [
                asked.marked(room, &person.id, false, person.server_muted),
                asked.marked(room, &person.id, true, person.server_deafened),
            ];
            for (icon, ink, label) in person_marks(theme, person, server) {
                face = face.push(
                    tooltip(
                        // In Neon icons and text's glow, every channel's.
                        crate::pictures::neon_on(self.cx.look, &self.cx.layout.prefs)
                            .glyph(icon, 16, ink),
                        controls::tip(theme, label),
                        tooltip::Position::Top,
                    )
                    .gap(4),
                );
            }
            let prefs = &self.cx.layout.prefs;
            // Fake Mute Detector: heard while they show as muted.
            if prefs.fake_mute_detector.unwrap_or(false)
                && live.is_some_and(crate::call::stage::fake_muted)
            {
                face = face.push(
                    tooltip(
                        self.cx.look.glyph(Icon::TriangleAlert, 16, theme.danger),
                        controls::tip(theme, backcord_iced_kit::i18n::tr("Speaking while muted")),
                        tooltip::Position::Top,
                    )
                    .gap(4),
                );
            }
            // Voice Buttons: under the pointer, a DM with them and their
            // mute here, a click away.
            if prefs.voice_buttons.unwrap_or(false)
                && pointed
                && !live.is_some_and(|live| live.local)
                && !person.elsewhere
                && !backcord_core::extras::is_me(&person.id)
            {
                let muted = backcord_core::volume::muted(&person.id);
                let button = |icon, tip: &'static str, message| {
                    tooltip(
                        mouse_area(self.cx.look.glyph(icon, 16, theme.secondary))
                            .interaction(iced::mouse::Interaction::Pointer)
                            .on_press(message)
                            .by_keys(backcord_iced_kit::i18n::tr(tip), theme.text),
                        controls::tip(theme, backcord_iced_kit::i18n::tr(tip)),
                        tooltip::Position::Top,
                    )
                    .gap(4)
                };
                face = face.push(button(
                    Icon::Dm,
                    "Message",
                    Message::Call(crate::call::Event::MessagePerson(person.id.clone())),
                ));
                face = face.push(button(
                    if muted { Icon::Volume } else { Icon::VolumeOff },
                    if muted { "Unmute" } else { "Mute" },
                    Message::Call(crate::call::Event::LocalMute(person.id.clone(), !muted)),
                ));
            }
            // Click to Unmute: muted here, a click unmutes them.
            if prefs.click_to_unmute.unwrap_or(false)
                && !live.is_some_and(|live| live.local)
                && backcord_core::volume::muted(&person.id)
            {
                face = face.push(
                    tooltip(
                        mouse_area(self.cx.look.glyph(Icon::VolumeOff, 16, theme.danger))
                            .interaction(iced::mouse::Interaction::Pointer)
                            .on_press(Message::Call(crate::call::Event::LocalMute(
                                person.id.clone(),
                                false,
                            )))
                            .by_keys(backcord_iced_kit::i18n::tr("Unmute"), theme.text),
                        controls::tip(
                            theme,
                            backcord_iced_kit::i18n::tr("Muted for you: click to unmute"),
                        ),
                        tooltip::Position::Top,
                    )
                    .gap(4),
                );
            }
        }
        // Picked with others, its row stays lit as a selected one.
        let picked = crate::picks::picked(self.cx.state, &person.id);
        let ground = if picked {
            theme.active
        } else if pointed {
            theme.hover
        } else {
            Color::TRANSPARENT
        };
        let area = mouse_area(
            container(face)
                .padding(Padding {
                    left: 4.0,
                    right: 8.0,
                    ..Padding::ZERO
                })
                .height(PERSON)
                .width(Length::Fill)
                .align_y(Alignment::Center)
                .style(move |_| rounded(ground, 4)),
        )
        .on_enter(Message::Side(Event::Point(id.clone(), true)))
        .on_exit(Message::Side(Event::Point(id, false)));
        let (room, user) = (room.to_owned(), person.id.clone());
        let spot = self.cx.pressed;
        let menu = {
            let (room, user) = (room.clone(), user.clone());
            RightPress::new(area, move |_| {
                Message::Call(crate::call::Event::Person(
                    room.clone(),
                    user.clone(),
                    spot.get(),
                ))
            })
        };
        // A click opens their card; pressed and moved, they're dragged
        // toward another voice channel, where their menu's Move to offers
        // one.
        // With Ctrl held a press starts the list's selection box instead,
        // but on someone picked already, who drags with the rest; let go
        // without moving, it lets them go.
        // The keys step onto it as onto the list's rows.
        let name = person.name.clone();
        let mut drags = Drags::new(menu)
            .click(Message::Call(crate::call::Event::Click(
                room.clone(),
                user.clone(),
            )))
            .dropped(Message::Arrange(crate::arrange::Event::Drop));
        if picked || !self.cx.modifiers.control() {
            drags = drags.drag(move |_| {
                Message::Arrange(crate::arrange::Event::Take(room.clone(), user.clone()))
            });
        }
        let drags = self
            .keyed(name, false, Some(Message::Side(Event::PressKeyed)))
            .round(4.0, -1.0)
            .wrap(drags);
        if !person.elsewhere {
            return drags;
        }
        // This account, in the call from another client.
        tooltip(
            drags,
            controls::tip(
                theme,
                backcord_iced_kit::i18n::tr("Connected on another client"),
            ),
            tooltip::Position::Top,
        )
        .gap(4)
        .into()
    }
}

/// Someone's muted and deafened marks under a voice channel, as Phoenix's
/// list draws them: grey where they set them, red where a server's
/// moderator did, muted then deafened as `server` says, with each one's
/// tooltip.
pub(crate) fn person_marks(
    theme: &crate::theme::Theme,
    person: &VoicePerson,
    server: [bool; 2],
) -> impl Iterator<Item = (Icon, iced::Color, &'static str)> {
    let (danger, grey) = (theme.danger, theme.muted);
    crate::call::voice_marks(person.muted, server[0], person.deafened, server[1])
        .map(move |(icon, server, label)| (icon, if server { danger } else { grey }, label))
}

/// Mark User: the colour of someone's name in voice while they're marked.
pub(crate) fn marked_ink(user: &str) -> Option<iced::Color> {
    backcord_core::backcord_discord::local_names::marked(user).then_some(MARKED_RED)
}

/// The name of someone marked (Mark User), in voice.
const MARKED_RED: iced::Color = iced::Color::from_rgb(1.0, 0.1, 0.1);

/// A role's colour, `0xRRGGBB`, as a name is drawn in it.
pub(crate) fn role_ink(color: u32) -> iced::Color {
    iced::Color::from_rgb8((color >> 16) as u8, (color >> 8) as u8, color as u8)
}
