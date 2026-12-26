//! Cards that open over the window at what was clicked: a role mentioned in
//! a message (`RoleCard`, who BACKCORD knows has it, a click on one opening
//! their card over it), and a mutual server a profile lists (`ServerCard`,
//! what it is and Go to server), and an emoji in a message's text or a
//! message's sticker (what it is and the server it is from, as
//! `backcord_core::emoji::card` works it out). Each closes on Escape or a
//! click outside; what they show is the core's.

use crate::widgets::scroll_view;
use backcord_core::emoji::table as emojis;
use backcord_core::{
    application::{Action, Application, Navigation, PermissionsOf},
    emoji::card::{self as expression, Target},
};
use iced::{
    Alignment, Element, Length, Padding, Point, Rectangle, Size, Task,
    widget::{button, column, container, opaque, row, stack, text},
};

use crate::{
    app::Message,
    controls::{self, Kind},
    ctx::{Ctx, Cx},
    elide::elide,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    media::{Fit, Shot},
    style::rounded,
    theme::Theme,
    widgets::Place,
};

/// The role card's width, and the most its list of people takes before
/// it scrolls.
const ROLE_WIDTH: f32 = 260.0;
const ROLE_LIST: f32 = 320.0;
/// A person's row on it, and their avatar.
const ROLE_ROW: f32 = 40.0;
const ROLE_AVATAR: f32 = 28.0;
/// The server card's width, its banner's height, and its icon's.
const SERVER_WIDTH: f32 = 300.0;
const SERVER_BANNER: f32 = 90.0;
const SERVER_ICON: f32 = 64.0;
/// The ring round the server's icon, of the card's ground.
const SERVER_RING: f32 = 6.0;
/// An emoji's or sticker's card: its width, the picture's side, the room
/// beside it for the name and description, and the server's icon.
const EXPRESSION_WIDTH: f32 = 288.0;
const EXPRESSION_PICTURE: f32 = 48.0;
const EXPRESSION_WORDS: f32 = 198.0;
const EXPRESSION_ICON: f32 = 32.0;
/// A Unicode emoji Twemoji has no picture of, drawn as text.
const EXPRESSION_GLYPH: f32 = 40.0;

/// What an emoji's or sticker's card is of.
#[derive(Clone, Debug, PartialEq)]
pub enum Expression {
    Emoji(Target),
    /// A message's attachment, by the message's item and its index.
    Sticker(String, usize),
}

/// What's open, and where it was clicked.
#[derive(Default)]
pub struct Cards {
    /// A role card's place.
    pub role_at: Option<Point>,
    /// The role card was opened from a profile (Clickable Roles), so it
    /// shows over it rather than under.
    pub role_over: bool,
    /// A mutual server's card: the server's id and its place.
    pub server: Option<(String, Point)>,
    /// An emoji's or sticker's card, and where in the window what was
    /// clicked is: it opens under it.
    pub expression: Option<(Expression, Rectangle)>,
}

#[derive(Clone, Debug)]
pub enum Event {
    CloseRole,
    /// Permissions Viewer: what the role on the card gives, in its own
    /// window in place of the card.
    RolePermissions,
    /// Someone on the role card, by id: their card, at the press.
    RoleMember(String),
    /// A mutual server in a profile, by id: its card, at the press.
    Server(String),
    CloseServer,
    GoToServer(String),
    /// A message's sticker, by its item and attachment index: its card,
    /// under it.
    Sticker(String, usize),
    CloseExpression,
    /// The server an emoji's or sticker's card names.
    OpenServer(String),
    /// The star on an emoji's card: the emoji joins the account's favourites
    /// or leaves them, by the name they keep it by.
    Favorite(String),
}

/// The frame of a card over the window (`ground`, the theme's edge and the
/// raised shadow), `width` wide, its corners `radius` round.
pub fn frame<'a>(
    theme: &Theme,
    ground: iced::Color,
    width: f32,
    radius: f32,
    child: impl Into<Element<'a, Message>>,
) -> container::Container<'a, Message> {
    let edge = theme.edge;
    container(child)
        .width(width)
        .clip(true)
        .style(move |_| crate::style::panel(ground, edge, radius))
}

/// The mutual server whose card is open, as the profile lists it.
fn card_server<'a>(
    cards: &Cards,
    profiles: &'a crate::profile::Profiles,
) -> Option<&'a backcord_core::chat::ProfileServer> {
    let (id, _) = cards.server.as_ref()?;
    let shown = profiles.shown.as_ref()?;
    shown
        .look
        .profile()
        .servers
        .iter()
        .find(|server| &server.id == id)
}

/// What the open emoji's or sticker's card says, from the core.
fn expression_card(app: &Application, expression: &Expression) -> Option<expression::Card> {
    match expression {
        Expression::Emoji(target) => Some(expression::emoji_for(app, target)),
        Expression::Sticker(item, index) => expression::sticker(&app.state, item, *index),
    }
}

impl Cards {
    /// What's done on the cards. Someone on a role's card, a mutual
    /// server's and a sticker's open at the press, which the root has
    /// (`App::info_event`).
    pub fn update(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        match event {
            Event::CloseRole => {
                self.role_at = None;
                cx.dispatch(Action::CloseRole);
            }
            Event::RolePermissions => {
                let state = cx.state();
                let shown = state.role.as_ref().map(|role| role.id.clone());
                let place = state.selected.clone();
                self.role_at = None;
                cx.dispatch(Action::CloseRole);
                if let (Some(role), Some(place)) = (shown, place) {
                    cx.dispatch(Action::ShowPermissions(PermissionsOf::Role { place, role }));
                }
            }
            Event::CloseServer => self.server = None,
            Event::CloseExpression => self.expression = None,
            Event::OpenServer(server) => {
                self.expression = None;
                cx.dispatch(Action::Navigate(Navigation::Server(server)));
            }
            Event::Favorite(name) => cx.dispatch(Action::FavoriteEmoji(name)),
            Event::GoToServer(server) => {
                self.server = None;
                cx.dispatch(Action::CloseProfile);
                cx.dispatch(Action::Navigate(Navigation::Server(server)));
            }
            Event::RoleMember(_) | Event::Server(_) | Event::Sticker(..) => {}
        }
        cx.touch();
        Task::none()
    }

    /// A role mention clicked at `at`: its card there.
    pub fn show_role(&mut self, role: String, at: Point, cx: &mut Cx<'_>) -> Task<Message> {
        cx.dispatch(Action::ShowRole(role));
        self.role_at = Some(Point::new(at.x + 8.0, at.y - 8.0));
        self.role_over = false;
        iced::widget::operation::focus(crate::app::NOBODY)
    }

    /// An emoji's or sticker's card under `spot`, in the window: its
    /// server's card asks Discord how many are online there, and shows it
    /// when it answers.
    pub fn show_expression(
        &mut self,
        expression: Expression,
        spot: Rectangle,
        cx: &mut Cx<'_>,
    ) -> Task<Message> {
        let card = expression_card(&cx.client.app, &expression);
        if let Some(server) = card.and_then(|card| card.server) {
            cx.dispatch(Action::PreviewServer(server.id));
        }
        self.expression = Some((expression, spot));
        iced::widget::operation::focus(crate::app::NOBODY)
    }

    /// Lets go of the cards whose subject went (a sticker's message
    /// deleted, the profile listing a mutual server closed): drawn as
    /// nothing, they'd still hold the keys and take the next Escape.
    pub fn sync(&mut self, app: &Application, profiles: &crate::profile::Profiles) {
        if let Some((expression, _)) = &self.expression
            && expression_card(app, expression).is_none()
        {
            self.expression = None;
        }
        if self.server.is_some() && card_server(self, profiles).is_none() {
            self.server = None;
        }
    }

    /// The pictures the cards show, for the pictures asked for.
    pub fn pictures(&self, app: &Application, profiles: &crate::profile::Profiles) -> Vec<String> {
        let mut urls = Vec::new();
        if let Some(role) = &app.state.role {
            urls.extend(
                role.members
                    .iter()
                    .flatten()
                    .filter_map(|member| member.avatar.clone()),
            );
        }
        if let Some(server) = card_server(self, profiles) {
            urls.extend(server.icon.clone());
            urls.extend(server.banner.clone());
        }
        if let Some((expression, _)) = &self.expression
            && let Some(card) = expression_card(app, expression)
        {
            // A sticker's picture is its message's, which the timeline has.
            if matches!(expression, Expression::Emoji(_)) {
                urls.extend(card.picture);
            }
            urls.extend(card.server.and_then(|server| server.icon));
        }
        urls
    }
}

/// A role's card over a layer that closes it on a click outside.
pub fn role_layers<'a>(
    cards: &'a Cards,
    profiles: &'a crate::profile::Profiles,
    cx: Ctx<'a>,
) -> Option<[Element<'a, Message>; 2]> {
    View {
        s: cards,
        profiles,
        cx,
    }
    .role_card_layers()
}

/// A mutual server's card, the same way.
pub fn server_layers<'a>(
    cards: &'a Cards,
    profiles: &'a crate::profile::Profiles,
    cx: Ctx<'a>,
) -> Option<[Element<'a, Message>; 2]> {
    View {
        s: cards,
        profiles,
        cx,
    }
    .server_card_layers()
}

/// An emoji's or sticker's card, the same way.
pub fn expression_layers<'a>(
    cards: &'a Cards,
    profiles: &'a crate::profile::Profiles,
    cx: Ctx<'a>,
) -> Option<[Element<'a, Message>; 2]> {
    View {
        s: cards,
        profiles,
        cx,
    }
    .expression_card_layers()
}

/// The cards' state and what they read, as their parts draw them.
#[derive(Clone, Copy)]
struct View<'a> {
    s: &'a Cards,
    profiles: &'a crate::profile::Profiles,
    cx: Ctx<'a>,
}

impl<'a> View<'a> {
    /// An emoji's or sticker's card, the same way.
    fn expression_card_layers(self) -> Option<[Element<'a, Message>; 2]> {
        let card = self.expression_view()?;
        Some([
            controls::outside(Message::Info(Event::CloseExpression), false),
            card,
        ])
    }

    fn expression_view(self) -> Option<Element<'a, Message>> {
        let (expression, spot) = self.s.expression.as_ref()?;
        let card = expression_card(self.cx.app, expression)?;
        let theme = self.cx.look.theme;
        let state = self.cx.state;
        let side = EXPRESSION_PICTURE;
        let size = Size::new(side, side);
        let picture: Element<'a, Message> = match expression {
            Expression::Emoji(Target::Unicode(emoji)) => {
                match emojis::get(emoji).map(emojis::Emoji::as_str) {
                    Some(key) if let Some(picture) = self.cx.emoji_picture(key, side as u32) => {
                        crate::widgets::Pic::square(picture, side).into()
                    }
                    _ => container(text(emoji.clone()).size(EXPRESSION_GLYPH))
                        .center(side)
                        .into(),
                }
            }
            Expression::Emoji(Target::Custom(_)) => {
                let url = card.picture.as_deref();
                let players = &self.cx.pictures.players;
                // An animated one plays, as in its message.
                match url.and_then(|url| self.cx.playing_emoji(url, side as u32, players)) {
                    Some(playing) => playing.into(),
                    None => {
                        let picture = url.and_then(|url| state.pictures.get(url));
                        self.cx
                            .shot(Shot::new(picture, size).fit(Fit::Contain).bare())
                    }
                }
            }
            Expression::Sticker(item, index) => {
                let picture = state
                    .message(item)
                    .and_then(|message| message.attachments.get(*index))
                    .and_then(|attachment| attachment.preview.as_ref());
                self.cx
                    .shot(Shot::new(picture, size).fit(Fit::Contain).bare())
            }
        };
        let star = self.favorite_star(expression, card.server.is_some());
        // The name ends before the star.
        let beside = if star.is_some() { 24.0 } else { 0.0 };
        let words = column![
            container(elide(card.name).size(16).font(BOLD).color(theme.text))
                .height(20)
                .padding(Padding::ZERO.right(beside))
                .align_y(Alignment::Center),
            text(backcord_iced_kit::i18n::tr(card.description))
                .size(14)
                .color(theme.secondary)
                .width(Length::Fill),
        ]
        .width(EXPRESSION_WORDS);
        let top = row![container(picture).padding(Padding::ZERO.top(4)), words]
            .spacing(10)
            .padding(16);
        let top: Element<'a, Message> = match star {
            Some(star) => stack![
                top,
                container(star)
                    .width(Length::Fill)
                    .align_x(Alignment::End)
                    .padding(Padding::ZERO.top(12).right(10))
            ]
            .into(),
            None => top.into(),
        };
        let mut body = column![top];
        if let Some(server) = card.server {
            let sticker = matches!(expression, Expression::Sticker(..));
            body = body.push(self.expression_server(server, sticker));
        }
        let card = frame(theme, theme.raised, EXPRESSION_WIDTH, 8.0, body);
        // 4 px under it, or above it without room.
        let anchor = crate::widgets::Anchor::Span(spot.height);
        Some(
            Place::new(
                crate::widgets::motion::grow(opaque(card)),
                spot.position(),
                8.0,
            )
            .anchor(anchor)
            .into(),
        )
    }

    /// The star of an emoji's card, lit while it's one of the account's
    /// favourites: none for a sticker, nor for an emoji of a server this
    /// account can't reach (`known`), which it couldn't pick.
    fn favorite_star(self, expression: &Expression, known: bool) -> Option<Element<'a, Message>> {
        use crate::pictures::Icon;
        use backcord_iced_kit::i18n::tr;
        let name = match expression {
            Expression::Emoji(Target::Unicode(emoji)) => backcord_core::emoji::discord_name(emoji)?,
            Expression::Emoji(Target::Custom(id)) if known => id.clone(),
            _ => return None,
        };
        // Kept by another of its names or in a skin tone, it's one too.
        let mut favorites = self.cx.state.discord_emojis.favorites.iter();
        let kept = favorites.any(|known| backcord_core::emoji::same_favorite(known, &name));
        let (icon, label) = if kept {
            (Icon::StarFilled, tr("Remove from Favorites"))
        } else {
            (Icon::Star, tr("Add to Favorites"))
        };
        Some(
            self.cx
                .look
                .icon_button(icon, label, Message::Info(Event::Favorite(name)))
                .size(26.0, 16)
                .into(),
        )
    }

    /// The server an emoji's or sticker's card names, on the panel's
    /// ground at its foot: a click opens it.
    fn expression_server(
        &self,
        server: expression::CardServer,
        sticker: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let icon_side = EXPRESSION_ICON;
        let picture = server
            .icon
            .as_deref()
            .and_then(|url| self.cx.state.pictures.get(url));
        // A sticker's card shows the icon as it is, or a round letter; an
        // emoji's rounds the icon's corners.
        let (radius, ground, weight) = if sticker {
            (icon_side / 2.0, theme.overlay, SEMIBOLD)
        } else {
            (8.0, theme.field, BOLD)
        };
        let icon: Element<'a, Message> = match picture {
            Some(picture) => self.cx.shot(
                Shot::new(Some(picture), Size::new(icon_side, icon_side))
                    .fit(if sticker { Fit::Contain } else { Fit::Cover })
                    .radius(if sticker { 0.0 } else { radius })
                    .bare(),
            ),
            None => container(
                text(crate::pictures::initials(&server.name))
                    .size(14)
                    .font(weight)
                    .color(theme.text),
            )
            .center(icon_side)
            .style(move |_| rounded(ground, radius))
            .into(),
        };
        // As `CardServer::counts`, each part in the window's language.
        let counts = [server.online.as_str(), server.note]
            .into_iter()
            .filter(|part| !part.is_empty())
            .map(backcord_iced_kit::i18n::t)
            .collect::<Vec<_>>()
            .join(" · ");
        let mut lines = column![
            container(
                elide(server.name.clone())
                    .size(16)
                    .font(BOLD)
                    .color(theme.text)
            )
            .height(20)
            .align_y(Alignment::Center)
        ]
        .spacing(2);
        if !counts.is_empty() {
            lines = lines.push(
                container(elide(counts).size(12).color(theme.text))
                    .height(16)
                    .align_y(Alignment::Center),
            );
        }
        let hover = theme.hover;
        let open = Message::Info(Event::OpenServer(server.id));
        let row = button(row![icon, lines].spacing(8).align_y(Alignment::Center))
            .padding(0)
            .width(Length::Fill)
            .on_press(open.clone())
            .style(crate::controls::lit_style(None, hover, 6.0));
        let row = crate::widgets::press::key_button(server.name, theme.text, 6.0, Some(open), row);
        let heading = if sticker {
            expression::STICKER_FROM
        } else {
            expression::EMOJI_FROM
        };
        let panel = theme.panel;
        container(
            column![
                elide(backcord_iced_kit::i18n::tr(heading))
                    .size(12)
                    .font(MEDIUM)
                    .color(theme.muted),
                row
            ]
            .spacing(8)
            .padding(16),
        )
        .width(Length::Fill)
        .style(move |_| rounded(panel, crate::style::corners([0.0, 0.0, 7.0, 7.0])))
        .into()
    }

    /// A role's card over a layer that closes it on a click outside.
    fn role_card_layers(self) -> Option<[Element<'a, Message>; 2]> {
        let card = self.role_card()?;
        Some([
            controls::outside(Message::Info(Event::CloseRole), false),
            card,
        ])
    }

    /// A mutual server's card, the same way.
    fn server_card_layers(self) -> Option<[Element<'a, Message>; 2]> {
        let card = self.server_card()?;
        Some([
            controls::outside(Message::Info(Event::CloseServer), false),
            card,
        ])
    }

    fn role_card(self) -> Option<Element<'a, Message>> {
        let role = self.cx.state.role.as_ref()?;
        let at = self.s.role_at?;
        let theme = self.cx.look.theme;
        let ink = role.color.map(crate::style::hex);
        let place = self.cx.state.selected.as_deref();
        // A gradient or holographic role's other colours.
        let gradient = place.zip(ink).and_then(|(place, _)| {
            self.cx
                .app
                .role_gradient(place, std::slice::from_ref(&role.id))
        });
        let dot = controls::bar(ink.unwrap_or(theme.muted), 12, 12).style({
            let ink = ink.unwrap_or(theme.muted);
            let paint = crate::access::role_paint(ink, gradient, 1.0);
            move |_| container::Style {
                background: Some(paint),
                ..rounded(ink, 6)
            }
        });
        let mut name = elide(format!("@{}", role.name))
            .size(16)
            .font(BOLD)
            .color(ink.unwrap_or(theme.text));
        if let (Some(ink), Some(gradient)) = (ink, crate::access::role_gradient(gradient)) {
            name = name.gradient(crate::people::role_stops(ink, gradient));
        }
        let mut card = column![
            container(row![dot, name].spacing(8).align_y(Alignment::Center)).padding(Padding {
                bottom: 4.0,
                ..Padding::ZERO
            })
        ]
        .spacing(4)
        .padding(12);
        let note = match &role.members {
            None => Some(backcord_iced_kit::i18n::tr("Loading...")),
            Some(members) if members.is_empty() => Some(backcord_iced_kit::i18n::tr(
                "BACKCORD hasn't seen anyone with this role yet.",
            )),
            Some(_) => None,
        };
        if let Some(note) = note {
            card = card.push(
                text(backcord_iced_kit::i18n::t(note))
                    .size(14)
                    .color(theme.muted),
            );
        }
        if let Some(members) = role.members.as_ref().filter(|members| !members.is_empty()) {
            let hover = theme.hover;
            let mut list = column![];
            for member in members {
                let color = crate::access::role(member.color);
                let mut called = elide(member.name.as_str())
                    .size(16)
                    .font(MEDIUM)
                    .color(color.map_or(theme.text, crate::style::hex));
                if let (Some(first), Some(place)) = (color, place)
                    && let Some(gradient) = crate::access::role_gradient(
                        self.cx.app.role_gradient(place, &member.roles),
                    )
                {
                    called = called.gradient(crate::people::role_stops(
                        crate::style::hex(first),
                        gradient,
                    ));
                }
                let face = row![
                    self.cx.avatar(
                        member.avatar.as_deref(),
                        &member.name,
                        ROLE_AVATAR,
                        ROLE_AVATAR / 2.0,
                        1.0
                    ),
                    called,
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .height(Length::Fill);
                let open = Message::Info(Event::RoleMember(member.id.clone()));
                let face = button(face)
                    .padding([0, 6])
                    .height(ROLE_ROW)
                    .width(Length::Fill)
                    .on_press(open.clone())
                    .style(crate::controls::lit_style(None, hover, 6.0));
                list = list.push(crate::widgets::press::key_button(
                    member.name.as_str(),
                    theme.text,
                    6.0,
                    Some(open),
                    face,
                ));
            }
            let tall = (members.len() as f32 * ROLE_ROW).min(ROLE_LIST);
            card = card.push(scroll_view(list).height(tall));
        }
        // Permissions Viewer: what the role gives.
        if self.cx.layout.prefs.permissions_viewer.unwrap_or(true)
            && self
                .cx
                .state
                .selected
                .as_deref()
                .is_some_and(|place| self.cx.app.offers_permissions(place))
        {
            card = card.push(
                container(
                    controls::action(
                        theme,
                        backcord_iced_kit::i18n::tr("Permissions"),
                        Kind::Plain,
                        Some(Message::Info(Event::RolePermissions)),
                    )
                    .small()
                    .wide(32.0),
                )
                .padding(Padding {
                    top: 8.0,
                    ..Padding::ZERO
                }),
            );
        }
        let limit = self.cx.look.window.height - 16.0;
        let card = frame(theme, theme.raised, ROLE_WIDTH, 8.0, card).max_height(limit);
        Some(Place::new(crate::widgets::motion::grow(opaque(card)), at, 8.0).into())
    }

    fn server_card(self) -> Option<Element<'a, Message>> {
        let server = card_server(self.s, self.profiles)?;
        let (_, at) = self.s.server.as_ref()?;
        let theme = self.cx.look.theme;
        let picture = |url: Option<&str>| url.and_then(|url| self.cx.state.pictures.get(url));
        let banner_size = Size::new(SERVER_WIDTH - 2.0, SERVER_BANNER);
        let raised = theme.raised;
        let banner: Element<'a, Message> = match picture(server.banner.as_deref()) {
            Some(banner) => self.cx.shot(Shot {
                picture: Some(banner),
                placeholder: None,
                size: banner_size,
                fit: Fit::Cover,
                radius: 0.0,
                cover: None,
                ground: true,
                comes: None,
            }),
            None => controls::bar(raised, banner_size.width, banner_size.height).into(),
        };
        let icon: Element<'a, Message> = match picture(server.icon.as_deref()) {
            Some(icon) => self.cx.shot(Shot {
                picture: Some(icon),
                placeholder: None,
                size: Size::new(SERVER_ICON, SERVER_ICON),
                fit: Fit::Cover,
                radius: 18.0,
                cover: None,
                ground: true,
                comes: None,
            }),
            None => container(
                text(crate::pictures::initials(&server.name))
                    .size(24)
                    .font(BOLD)
                    .color(theme.text),
            )
            .center(SERVER_ICON)
            .style(move |_| rounded(raised, 18))
            .into(),
        };
        let ground = theme.sidebar;
        let ring = container(icon)
            .center(SERVER_ICON + 2.0 * SERVER_RING)
            .style(move |_| rounded(ground, 22));
        let top = stack![
            column![banner],
            controls::placed(ring, 10.0, SERVER_BANNER - 32.0 - SERVER_RING),
        ]
        .height(SERVER_BANNER + 32.0 + 8.0);
        let faint = theme.faint;
        let count = |words: String| {
            row![
                controls::bar(faint, 8, 8).style(move |_| rounded(faint, 4)),
                text(words).size(14).color(theme.secondary)
            ]
            .spacing(6)
            .align_y(Alignment::Center)
        };
        let mut counts = row![].spacing(14);
        if let Some(members) = server.members {
            counts = counts.push(count(count_of(members, "member", "members")));
        }
        counts = counts.push(count(count_of(
            server.channels as u64,
            "channel",
            "channels",
        )));
        let mut body = column![
            column![
                elide(server.name.as_str())
                    .size(20)
                    .font(BOLD)
                    .color(theme.text),
                counts
            ]
            .spacing(4)
        ]
        .spacing(14)
        .padding(Padding {
            left: 16.0,
            right: 16.0,
            bottom: 16.0,
            top: 0.0,
        });
        if let Some(nick) = &server.nick {
            body = body.push(
                column![
                    text(backcord_iced_kit::i18n::tr("THEIR NICKNAME"))
                        .size(12)
                        .font(BOLD)
                        .color(theme.muted),
                    elide(nick.as_str()).size(14).color(theme.text),
                ]
                .spacing(4),
            );
        }
        body = body.push(
            controls::action(
                theme,
                backcord_iced_kit::i18n::tr("Go to server"),
                Kind::Primary,
                Some(Message::Info(Event::GoToServer(server.id.clone()))),
            )
            .wide(36.0),
        );
        let card = frame(theme, ground, SERVER_WIDTH, 12.0, column![top, body]);
        let at = Point::new(at.x + 8.0, at.y - 8.0);
        Some(Place::new(crate::widgets::motion::grow(opaque(card)), at, 8.0).into())
    }
}

/// "1 member", "12 members".
fn count_of(count: u64, one: &str, many: &str) -> String {
    backcord_iced_kit::i18n::t(format!("{count} {}", if count == 1 { one } else { many }))
}
