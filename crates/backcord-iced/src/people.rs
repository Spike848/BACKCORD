//! The pieces every list of people is built from: a person's row (the
//! avatar with its presence and decoration, the name in its style, the line
//! under it), the name itself, the voice channel someone is in, and the
//! small heading over a list. The member list, the DMs, the friends and
//! requests, the profile's mutual friends, Active Now and who reacted all
//! draw their people with these.

use std::{borrow::Cow, cell::RefCell, collections::HashMap, time::Instant};

use backcord_core::{application::AppState, chat::ChatRoom};
use iced::{
    Alignment, Color, Element, Font, Length,
    widget::{Space, button, column, container, row, text, tooltip},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls::{self, ink_style},
    elide::elide,
    fonts::{BOLD, REGULAR, shown_name, style_font},
    looks::{NameLook, Status},
    pictures::{Face, Icon},
    style::faded,
    theme::rgb,
    widgets::Pic,
};

/// How a status line is written: its size, weight, ink and opacity, and
/// whether the activity's icon leads it.
#[derive(Clone, Copy)]
pub struct StatusInk {
    pub size: f32,
    pub font: Font,
    pub ink: Color,
    pub opacity: f32,
    pub icon: bool,
    /// An animated custom emoji plays while pictures do.
    pub plays: bool,
}

impl StatusInk {
    /// The same, its animated emoji playing while `plays`.
    #[must_use]
    pub fn playing(self, plays: bool) -> Self {
        Self { plays, ..self }
    }

    /// Under a name in a list: 12 px in the muted ink, faded by `opacity`,
    /// the activity's icon first.
    pub fn under_name(theme: &crate::theme::Theme, opacity: f32) -> Self {
        Self {
            size: 12.0,
            font: REGULAR,
            ink: theme.muted,
            opacity,
            icon: true,
            plays: true,
        }
    }

    /// An emoji and words alone, at a size, weight and ink of their own.
    pub fn words(size: f32, font: Font, ink: Color) -> Self {
        Self {
            size,
            font,
            ink,
            opacity: 1.0,
            icon: false,
            plays: true,
        }
    }
}

/// The gap between a person's avatar and their name, as Discord's lists
/// leave it.
pub const GAP: f32 = 12.0;

/// A person's row: their face, then their name over the line under it,
/// centred on the face. The caller puts it in its own ground and adds what
/// follows (buttons, counts).
pub struct Person<'a> {
    pub face: Face<'a>,
    pub name: Element<'a, Message>,
    pub sub: Option<Element<'a, Message>>,
    pub gap: f32,
}

impl<'a> Person<'a> {
    pub fn new(face: Face<'a>, name: impl Into<Element<'a, Message>>) -> Self {
        Self {
            face,
            name: name.into(),
            sub: None,
            gap: GAP,
        }
    }

    /// The line under the name.
    pub fn sub(mut self, sub: impl Into<Element<'a, Message>>) -> Self {
        self.sub = Some(sub.into());
        self
    }
}

/// How a name is written: its size, weight and colour, and the style that
/// gives it its font (a server's rows) or its colour too (elsewhere).
#[derive(Clone, Copy)]
pub struct NameInk<'a> {
    pub size: f32,
    pub weight: u16,
    pub color: Color,
    pub style: Option<&'a NameLook>,
    /// A gradient or holographic role's colours, from `color`'s: its second
    /// and a holographic one's third.
    pub gradient: Option<(u32, Option<u32>)>,
    /// The gradient's colours run through the name while pictures play: its
    /// row is pointed at.
    pub flows: bool,
}

impl NameInk<'_> {
    pub fn new(size: f32, weight: u16, color: Color) -> Self {
        Self {
            size,
            weight,
            color,
            style: None,
            gradient: None,
            flows: false,
        }
    }
}

impl<'a> NameInk<'a> {
    pub fn style(mut self, style: Option<&'a NameLook>) -> Self {
        self.style = style;
        self
    }

    /// The name from its colour through a role's gradient: its second
    /// colour and a holographic one's third.
    pub fn gradient(mut self, gradient: Option<(u32, Option<u32>)>) -> Self {
        self.gradient = gradient;
        self
    }

    /// The gradient's colours running through the name while `flows`.
    pub fn flowing(mut self, flows: bool) -> Self {
        self.flows = flows;
        self
    }
}

/// A name's colours through a gradient role's: `first`, whole, then its
/// second and a holographic one's third.
pub fn role_stops(first: Color, (second, third): (u32, Option<u32>)) -> Vec<Color> {
    std::iter::once(Color { a: 1.0, ..first })
        .chain([second].into_iter().chain(third).map(crate::style::hex))
        .collect()
}

/// Where each person in a voice channel of the account's servers is, by
/// their id: the channel's room id, its name, and its server's name, as the
/// DMs and friends mark them.
pub fn voice_spots(state: &AppState) -> HashMap<&str, (&str, &str, &str)> {
    // Looked up for each channel of every server.
    let rooms: rustc_hash::FxHashMap<&str, &ChatRoom> = state
        .rooms
        .iter()
        .filter(|room| room.voice && !room.people.is_empty())
        .map(|room| (room.id.as_str(), &**room))
        .collect();
    let mut spots = HashMap::new();
    if rooms.is_empty() {
        return spots;
    }
    for server in &state.servers {
        for channel in &server.channels {
            let Some(room) = rooms.get(channel.as_str()) else {
                continue;
            };
            for person in &room.people {
                spots.insert(
                    person.id.as_str(),
                    (room.id.as_str(), room.name.as_str(), server.name.as_str()),
                );
            }
        }
    }
    spots
}

impl<'a> crate::ctx::Ctx<'a> {
    /// What someone is up to on one line: the activity's icon (the game
    /// controller in the online green) and a bullet, a custom emoji's
    /// picture, then the words, cut with "…" where the row ends.
    pub fn status_line(
        self,
        status: impl Into<Cow<'a, Status>>,
        look: StatusInk,
    ) -> Element<'a, Message> {
        let status = status.into();
        let theme = &self.look.theme;
        let mut line = row![].spacing(4).align_y(Alignment::Center);
        let side = (look.size + 3.0).round();
        let ink = faded(look.ink, look.opacity);
        if look.icon
            && let Some(icon) = Icon::activity(status.icon)
        {
            let color = rgb(if icon == Icon::Gamepad {
                crate::style::good(theme)
            } else {
                theme.muted
            });
            let icon = self.look.icons.coloured(icon, side as u32, color);
            line = line.push(Pic::square(icon, side).opacity(look.opacity));
            if status.bullet {
                line = line.push(text("\u{2022}").size(look.size).color(ink));
            }
        }
        if let Some(emoji) = &status.emoji {
            let playing = look
                .plays
                .then(|| self.playing_emoji(emoji, side as u32, &self.pictures.players))
                .flatten();
            line = line.push(match playing {
                // Looped whatever count of plays the emoji names: one that
                // plays once would stop on its last frame for good.
                Some(playing) => Element::from(playing.forever().opacity(look.opacity)),
                None => match self.sharp_picture(emoji, side as u32, false) {
                    Some(picture) => {
                        Element::from(Pic::square(picture, side).opacity(look.opacity))
                    }
                    None => Space::new().width(side).height(side).into(),
                },
            });
        }
        if !status.words.is_empty() {
            let words: Cow<'a, str> = match status {
                Cow::Borrowed(status) => Cow::Borrowed(status.words.as_str()),
                Cow::Owned(status) => Cow::Owned(status.words),
            };
            line = line.push(elide(words).size(look.size).font(look.font).color(ink));
        }
        line.into()
    }

    /// A person's row: the face, then the name over its line.
    pub fn person(self, person: Person<'a>) -> iced::widget::Row<'a, Message> {
        let mut lines = column![person.name].width(Length::Fill);
        if let Some(sub) = person.sub {
            lines = lines.push(sub);
        }
        row![self.face(person.face), lines]
            .spacing(person.gap)
            .align_y(Alignment::Center)
    }
}

impl<'a> crate::ctx::Ctx<'a> {
    /// A name on one line, in its style's font and, outside a server, its
    /// style's first colour, as the lists draw a styled name.
    pub fn person_name(self, name: &'a str, ink: NameInk<'a>) -> Element<'a, Message> {
        // A style beyond one flat colour (a gradient, a stroke, neon and
        // the like) painted whole, as on the profile's card.
        if let Some(style) = ink.style.filter(|style| {
            !style.colors.is_empty() && (style.effect != 1 || style.colors.len() > 1)
        }) {
            return styled_picture(style, name, ink.size, ink.weight, ink.color.a);
        }
        let color = match ink.style {
            Some(style) if !style.colors.is_empty() => {
                crate::style::hex(style.main).scale_alpha(ink.color.a)
            }
            _ => ink.color,
        };
        let mut line = crate::elide::elide(shown_name(name, ink.style.and_then(NameLook::font)))
            .size(ink.size)
            .font(style_font(ink.style.and_then(NameLook::font), ink.weight));
        // A style's own colours come before a role's gradient.
        if let Some((second, third)) = ink
            .gradient
            .filter(|_| ink.style.is_none_or(|style| style.colors.is_empty()))
        {
            line = line
                .gradient(role_stops(ink.color, (second, third)))
                .flowing(ink.flows && self.plays);
        }
        line.color(color).into()
    }

    /// The voice channel someone is in: a speaker in the live green and the
    /// channel with its server, which brightens under the pointer; compact,
    /// the speaker alone, the place in its tooltip. A click goes there.
    pub fn voice_spot(
        self,
        (room, channel, server): (&str, &str, &str),
        size: f32,
        compact: bool,
    ) -> Element<'a, Message> {
        let theme = self.look.theme;
        let place = format!("{channel} — {server}");
        let speaker = self
            .look
            .glyph(Icon::Volume, (size + 1.0) as u32, theme.live);
        let go = Message::Side(crate::sidebar::Event::Open(room.to_owned()));
        if compact {
            let spot = button(speaker)
                .padding(0)
                .on_press(go)
                .style(ink_style(theme.muted, theme.text))
                .by_keys(place.as_str(), theme.text);
            return tooltip(spot, controls::tip(theme, place), tooltip::Position::Top)
                .gap(6)
                .into();
        }
        button(
            row![speaker, crate::elide::elide(place.clone()).size(size)]
                .spacing(4)
                .align_y(Alignment::Center),
        )
        .padding(0)
        .on_press(go)
        .style(ink_style(theme.muted, theme.text))
        .by_keys(place, theme.text)
    }

    /// A list's small heading: 12 px bold capitals in the muted ink, 36 px
    /// tall.
    pub fn list_heading(self, heading: String) -> Element<'a, Message> {
        container(
            text(heading)
                .size(12)
                .font(BOLD)
                .color(self.look.theme.muted),
        )
        .padding([0, 8])
        .height(36)
        .align_y(Alignment::Center)
        .into()
    }
}

/// The styled names drawn, each with when it was last, and their bytes.
type Styled = (HashMap<String, (crate::paint::NamePicture, Instant)>, usize);

thread_local! {
    static STYLED: RefCell<Styled> =
        RefCell::new((HashMap::new(), 0));
}

/// The bytes of the styled names kept, and how many there are.
pub fn styled_held() -> (usize, usize) {
    STYLED.with_borrow(|(kept, bytes)| (*bytes, kept.len()))
}

/// The styled names not drawn for `unused` before the last one was go.
pub fn rest_styled(unused: std::time::Duration) {
    STYLED.with_borrow_mut(|(kept, bytes)| {
        crate::sleep_parts::unused_go(kept, unused, |name| *bytes -= name.bytes());
    });
}

/// `name` painted in `style` at `size`, at `opacity`: each painted once
/// and kept, as a list draws the same names every frame.
fn styled_picture<'a>(
    style: &crate::looks::NameLook,
    name: &str,
    size: f32,
    weight: u16,
    opacity: f32,
) -> Element<'a, Message> {
    /// The most bytes of names kept: at a large size on a sharp display
    /// one takes fifty kilobytes.
    const MOST_BYTES: usize = 8 * 1024 * 1024;
    let version = iced::advanced::graphics::text::font_system()
        .read()
        .expect("font system")
        .version();
    let key = format!("{name}\u{0}{size}\u{0}{weight}\u{0}{version:?}\u{0}{style:?}");
    STYLED.with(|kept| {
        let (kept, bytes) = &mut *kept.borrow_mut();
        if !kept.contains_key(&key) {
            // A few hundred names at most: forget them all past that.
            if kept.len() >= 512 || *bytes >= MOST_BYTES {
                kept.clear();
                *bytes = 0;
            }
            let picture = crate::paint::NamePicture::new(style, name, size, weight);
            *bytes += picture.bytes();
            kept.insert(key.clone(), (picture, Instant::now()));
        }
        let (picture, used) = kept.get_mut(&key).expect("just made");
        *used = Instant::now();
        iced::widget::container(picture.view_faded(opacity))
            .clip(true)
            .into()
    })
}
