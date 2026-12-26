//! A direct message's row: the person's face, styled name and tag, what
//! they're up to, and Wave on a new one.

use iced::{
    Alignment, Element, Length, Point,
    widget::{button, container, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls::{self, ROW_COUNT, count_pill},
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    people::StatusInk,
    people::{NameInk, Person},
    pictures::{Face, Icon},
    style::rounded,
};

use super::{CHAT_BUTTON, Event, ROW_RADIUS, Room, dm_tall};

impl<'a> super::View<'a> {
    /// A DM's row: the person's face with its decoration and presence, the
    /// name in its style with the server tag or OFFICIAL, what they're up
    /// to or the voice channel they're in, Wave for a DM nobody wrote in
    /// yet, the call, pin and mentions; the nameplate behind it always,
    /// playing, as in a member list (Discord's client draws it only pointed
    /// at or selected).
    pub(super) fn dm_row(self, room: &'a Room) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        // The Terminal theme's tree: its branch, the presence's dot and the
        // name, on one line, as endcord's.
        if crate::terminal::on(theme) {
            use crate::terminal::{LINES, words};
            use backcord_core::chat::Presence;
            let pointed = self.cx.pointed.side.as_deref() == Some(room.id.as_str());
            let (ink, opacity) = self.row_ink(room, pointed);
            let lead = self.s.tree.get(&room.id).map_or("├── ", String::as_str);
            let dot = match room.presence {
                Some(Presence::Online | Presence::Mobile) => Some(crate::style::good(theme)),
                Some(Presence::Idle) => Some(theme.idle),
                Some(Presence::DoNotDisturb) => Some(theme.dnd),
                _ => None,
            };
            let mut line = row![words(lead, 15.0, crate::style::faded(LINES, opacity))]
                .align_y(Alignment::Center);
            if let Some(dot) = dot {
                line = line.push(words(
                    crate::access::presence_mark(room.presence),
                    15.0,
                    dot,
                ));
            }
            let font = if room.unread && !room.selected {
                crate::fonts::BOLD
            } else {
                crate::fonts::MEDIUM
            };
            line = line.push(
                container(
                    backcord_iced_kit::elide::elide(room.name.as_str())
                        .size(15)
                        .font(font)
                        .color(ink),
                )
                .width(Length::Fill)
                .clip(true),
            );
            if !room.badge.is_empty() {
                line = line.push(words(format!("({})", room.badge), 15.0, theme.danger_text));
            }
            let ground = if room.selected {
                theme.active
            } else if pointed {
                theme.hover
            } else {
                iced::Color::TRANSPARENT
            };
            let body = container(line)
                .height(super::room_tall())
                .width(Length::Fill)
                .align_y(Alignment::Center)
                .style(move |_| crate::style::fill(ground));
            // Pointed, its menu on a right click and a tab on a middle
            // one, as every theme's row; a left click is the list's drag.
            return self.row_presses(room.id.clone(), body.into(), None, Some(room.id.clone()));
        }
        let pointed = self.cx.pointed.side.as_deref() == Some(room.id.as_str());
        let (ink, opacity) = self.row_ink(room, pointed);
        let row_ground = if room.selected {
            theme.active
        } else if pointed {
            theme.hover
        } else {
            theme.sidebar
        };
        let face = Face::new(room.avatar.as_deref(), &room.name, 32.0)
            .key(Some(&room.id))
            .opacity(opacity)
            .decoration(room.decoration.as_deref(), true)
            .dot(room.presence.map(|presence| {
                (
                    presence,
                    crate::theme::rgb(row_ground),
                    Point::new(20.0, 20.0),
                )
            }));
        let mut name = row![self.cx.person_name(
            &room.name,
            NameInk::new(15.0, 500, ink).style(room.style.as_ref()),
        )]
        .spacing(4)
        .align_y(Alignment::Center);
        if let Some((letters, badge)) = &room.tag {
            name = name.push(self.cx.tag_chip(
                letters,
                badge.as_deref(),
                crate::looks::Chip {
                    size: 12.0,
                    font: SEMIBOLD,
                    height: 16.0,
                    pad: 4.0,
                    radius: 4.0,
                    fill: crate::style::CHIP,
                    ink: theme.text,
                },
                opacity,
            ));
        }
        if room.official {
            name = name.push(self.official_tag());
        }
        // Platform Indicators: where the person of a DM is online.
        if let Some(platforms) = room
            .person
            .as_deref()
            .and_then(|user| self.cx.platforms(user, 14, opacity))
        {
            name = name.push(platforms);
        }
        let mut person = Person::new(face, name);
        // Their voice channel in full when nothing else is said, else a
        // speaker before what is, as the friends list has it.
        let spot = room
            .voice_spot
            .as_ref()
            .map(|(id, channel, server)| (id.as_str(), channel.as_str(), server.as_str()));
        let mut line = row![].spacing(4).align_y(Alignment::Center);
        // Message Peek: the latest message in place of the status, the
        // voice channel as its speaker alone.
        let peek = room.peek.as_ref().map(|(words, _)| words.as_str());
        if let Some(spot) = spot {
            line = line.push(self.cx.voice_spot(
                spot,
                12.0,
                !room.status.is_empty() || peek.is_some(),
            ));
        }
        if let Some(words) = peek {
            line = line.push(self.cx.inline_emoji_line(
                &[],
                words,
                &room.peek_emoji,
                crate::markdown::Look {
                    size: 12.0,
                    line_height: 16.0,
                    ink: crate::style::faded(theme.muted, opacity),
                },
                16,
                true,
            ));
        } else if !room.status.is_empty() {
            line = line.push(self.cx.status_line(
                &room.status,
                StatusInk::under_name(self.cx.look.theme, opacity),
            ));
        } else if room.official && spot.is_none() {
            line = line.push(
                crate::elide::elide(backcord_iced_kit::i18n::tr("Official Discord Message"))
                    .size(12)
                    .color(theme.muted),
            );
        } else if let Some(at) = room.last_online.filter(|_| spot.is_none()) {
            // Last Online: when they were last seen online.
            line = line.push(
                crate::elide::elide(super::rows::last_online_words(
                    at,
                    backcord_core::clock::now_ms(),
                ))
                .size(12)
                .color(crate::style::faded(theme.muted, opacity)),
            );
        }
        let last_online = room.last_online.is_some() && spot.is_none();
        if spot.is_some()
            || !room.status.is_empty()
            || room.official
            || peek.is_some()
            || last_online
        {
            person = person.sub(line);
        }
        let mut face = self.cx.person(person);
        // When the peeked message came, at the row's end.
        if let Some((_, time)) = room.peek.as_ref().filter(|_| !pointed && !room.selected) {
            face = face.push(text(time.as_str()).size(11).color(theme.muted));
        }
        if let Some(user) = room.wave.as_ref().filter(|_| pointed || room.selected) {
            face = face.push(self.wave_button(user));
        }
        if let Some(label) = room.close.filter(|_| pointed || room.selected) {
            face = face.push(
                self.cx
                    .look
                    .icon_button(
                        Icon::X,
                        label,
                        Message::Side(Event::CloseDm(room.id.clone())),
                    )
                    .size(CHAT_BUTTON, 16),
            );
        }
        // Someone else typing in the DM or group, who in the dots' tooltip.
        if let Some(dots) = crate::typing::row_typing(&self.cx, &room.id, theme.secondary) {
            face = face.push(dots);
        }
        if room.call {
            face = face.push(self.cx.look.glyph(Icon::Phone, 16, theme.live));
        }
        // Streaks: the days in a row you both wrote here.
        if let Some(days) = room.streak {
            face = face.push(iced::widget::tooltip(
                text(format!("🔥{days}")).size(12).color(theme.secondary),
                controls::tip(
                    theme,
                    backcord_iced_kit::i18n::tr("Days in a row you both wrote here"),
                ),
                iced::widget::tooltip::Position::Top,
            ));
        }
        // Ghosted: they wrote last, and haven't had an answer.
        if room.ghost {
            face = face.push(iced::widget::tooltip(
                text("👻").size(14),
                controls::tip(
                    theme,
                    backcord_iced_kit::i18n::tr("They're waiting for your answer"),
                ),
                iced::widget::tooltip::Position::Top,
            ));
        }
        if room.pinned {
            face = face.push(self.cx.look.glyph(Icon::Pin, 14, theme.faint));
        }
        if !room.badge.is_empty() {
            face = face.push(count_pill(theme, &room.badge, ROW_COUNT, None));
        }
        // Those picked along with it while it's carried.
        if let Some(more) = self
            .s
            .dm_moving
            .as_ref()
            .filter(|moving| moving.held == room.id)
            .map(|moving| moving.rooms.len() - 1)
            .filter(|more| *more > 0)
        {
            face = face.push(
                text(format!("+{more}"))
                    .size(14)
                    .font(BOLD)
                    .color(theme.text),
            );
        }
        // A click is its `Drags`' (`folders::dm_drags`), which a drag isn't.
        let select = None;
        let Some((url, palette)) = &room.nameplate else {
            return self.row_face(
                room.id.clone(),
                face.into(),
                dm_tall(),
                room.selected,
                select,
                Some(room.id.clone()),
            );
        };
        // The plate fills the row to its edges and corners, so the row's
        // inset is its face's own, and the plate lies behind all of it. Its
        // frames are kept: a list of them would decode without end.
        let _thrifty = self.cx.pictures.players.thrifty(crate::shop::FRAME_GAP);
        let plate = crate::members::nameplate(
            self.cx,
            url,
            (dm_tall(), ROW_RADIUS),
            pointed,
            room.selected,
            1.0,
        );
        let plated = crate::widgets::PlateRow::new(
            face.width(Length::Fill).padding([0, 8]).height(dm_tall()),
            plate,
            palette.map(crate::style::hex),
            row_ground,
            crate::members::plate_end(pointed, room.selected),
            1.0,
        )
        .radius(ROW_RADIUS);
        let body = container(plated)
            .width(Length::Fill)
            .height(dm_tall())
            .clip(true)
            .style(move |_| rounded(row_ground, ROW_RADIUS));
        self.row_presses(room.id.clone(), body.into(), select, Some(room.id.clone()))
    }

    /// Discord's OFFICIAL badge by its own account's name: blurple, a
    /// check and the word.
    pub(super) fn official_tag(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let accent = theme.accent;
        container(
            row![
                self.cx.look.glyph(Icon::Check, 12, theme.on_accent),
                text(backcord_iced_kit::i18n::tr("OFFICIAL"))
                    .size(10)
                    .font(BOLD)
                    .color(theme.on_accent),
            ]
            .spacing(2)
            .align_y(Alignment::Center),
        )
        .padding([0, 4])
        .height(16)
        .align_y(Alignment::Center)
        .style(move |_| rounded(accent, 4))
        .into()
    }

    /// Wave, which Discord offers in a DM nobody has written in yet: it
    /// sends a waving hand.
    pub(super) fn wave_button(self, user: &str) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (rest, lit, on) = (theme.accent, theme.accent_hover, theme.on_accent);
        button(
            container(
                row![
                    self.cx.look.glyph(Icon::Hand, 14, on),
                    text(backcord_iced_kit::i18n::tr("Wave"))
                        .size(12)
                        .font(MEDIUM)
                        .color(on),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .padding([0, 8])
            .height(24)
            .align_y(Alignment::Center),
        )
        .padding(0)
        .on_press(Message::Side(Event::Wave(user.to_owned())))
        .style(controls::lit_style(Some(rest), lit, 4.0))
        .by_keys(backcord_iced_kit::i18n::tr("Wave"), theme.on_accent)
    }
}
