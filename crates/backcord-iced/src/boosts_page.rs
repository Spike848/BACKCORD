//! Discord's Server Boosts, in place of a server's conversation, which the
//! Boost Goal bar opens: the three levels and what each unlocks, the perks
//! boosts buy one by one, and beside them how many boosts the server has,
//! has spent and has left, Boost This Server, how boosts work, and who gave
//! them or let them expire. A perk unlocked opens its page of the server's
//! settings, for those who may change it. The pictures on the cards are
//! drawn here. What it shows is the core's (`AppState::boosts_page`).

use backcord_core::{
    application::{Action, BoostsPage, LEVEL_BOOSTS},
    chat::{BoostEvent, BoostWhat, SettingsSection},
};
use backcord_iced_kit::i18n::{grouped, t, tr};
use iced::{
    Alignment, Background, Color, Element, Length, Padding, Point, Task,
    widget::{Space, button, column, container, responsive, row, stack, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{self, Kind, bar},
    ctx::Ctx,
    elide::elide,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    pictures::Icon,
    style::{faded, hex, outlined, rounded},
    widgets::{Hover, scroll_view},
};

/// A card's width, the room between two, and the heights of a level's, a
/// perk's and its picture.
const CARD: f32 = 286.0;
const GAP: f32 = 16.0;
const LEVEL: f32 = 296.0;
const PERK: f32 = 326.0;
const ART: f32 = 180.0;
const INSET: f32 = 16.0;
/// The column beside the cards, and the narrowest page it fits in: under
/// that it comes after them.
const SIDE: f32 = 370.0;
const WIDE: f32 = 960.0;
/// A level's circle, and the line through it.
const CIRCLE: f32 = 36.0;
const LINE: f32 = 7.0;
/// Discord's help on boosting a server.
const HELP: &str = "https://support.discord.com/hc/articles/360028038352";

#[derive(Clone, Debug)]
pub enum Event {
    /// Read it again.
    Retry,
    /// Boost This Server: User Settings' Server Boost.
    Give,
    /// A perk's page of the server's settings.
    Configure(SettingsSection),
    /// How do Boosts work? put away for good.
    PutAway,
    /// Someone's profile, by Discord id.
    Person(String),
    /// This account's boosts are to be read, or a notice of one's end is
    /// due (`boost_ends.rs`).
    Ending,
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Retry => app.client.dispatch(Action::OpenBoosts),
        Event::Give => return app.open_settings(crate::settings::Section::ServerBoost),
        Event::Ending => return crate::boost_ends::came(app),
        Event::Configure(section) => {
            let page = app.client.state().boosts_page.as_ref();
            if let Some(server) = page.map(|page| page.server.clone()) {
                app.client.dispatch(Action::OpenServerSettings(server));
                app.client.dispatch(Action::ServerSettingsSection(section));
            }
        }
        Event::PutAway => {
            app.layout.prefs.boost_help_hidden = Some(true);
            crate::layout::store(app.client.root(), "boost_help_hidden", true);
        }
        Event::Person(user) => app
            .client
            .dispatch(Action::ShowProfile { user, large: true }),
    }
    app.sync()
}

fn message(event: Event) -> Message {
    Message::Boosts(event)
}

/// Server Boosts, while it's open.
pub fn view<'a>(ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let page = ctx.state.boosts_page.as_ref()?;
    let theme = ctx.look.theme;
    let head = container(
        row![
            ctx.look.glyph(Icon::Gem, 20, theme.muted),
            text(tr("Server Boosts"))
                .size(16)
                .font(BOLD)
                .color(theme.text)
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([0, 16])
    .width(Length::Fill)
    .height(crate::header::HEIGHT)
    .align_y(Alignment::Center);
    let body = responsive(move |size| {
        let scrolled = |content: Element<'a, Message>| {
            scroll_view(content)
                .width(Length::Fill)
                .height(Length::Fill)
        };
        if size.width < WIDE {
            return scrolled(
                column![cards(ctx, page), side(ctx, page)]
                    .width(Length::Fill)
                    .into(),
            )
            .into();
        }
        row![
            scrolled(cards(ctx, page)),
            bar(theme.outline_chat, 1, Length::Fill),
            container(scrolled(side(ctx, page))).width(SIDE),
        ]
        .into()
    });
    Some(
        column![head, bar(theme.outline_chat, Length::Fill, 1), body]
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
    )
}

/// The levels and the perks.
fn cards<'a>(ctx: Ctx<'a>, page: &'a BoostsPage) -> Element<'a, Message> {
    let levels = (1..=3).map(|level| level_card(ctx, page, level));
    let perks = PERKS.iter().map(|perk| perk_card(ctx, page, perk));
    let laid = |cards: Vec<Element<'a, Message>>| {
        iced::widget::Row::with_children(cards)
            .spacing(GAP)
            .wrap()
            .vertical_spacing(GAP)
    };
    column![
        section(
            ctx,
            tr("Levels"),
            tr("Your server will automatically “level up” once it has enough available Boosts."),
        ),
        laid(levels.collect()),
        Space::new().height(28),
        section(
            ctx,
            tr("Additional Perks"),
            tr("Individual perks that can be unlocked using available Boosts. No level required."),
        ),
        laid(perks.collect()),
    ]
    .spacing(16)
    .padding(20)
    .into()
}

fn section<'a>(ctx: Ctx<'a>, title: &'a str, under: &'a str) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    column![
        text(title).size(20).font(SEMIBOLD).color(theme.text),
        text(under).size(14).color(theme.secondary),
    ]
    .spacing(2)
    .into()
}

/// Discord's boosting pink, readable on the theme.
fn pink(ctx: Ctx<'_>) -> Color {
    crate::style::seen(ctx.look.theme, crate::members::BOOST)
}

/// A card's ground, edged in green once it's unlocked.
fn ground<'a>(
    ctx: Ctx<'a>,
    content: impl Into<Element<'a, Message>>,
    height: f32,
    on: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let line = if on {
        faded(crate::style::good(theme), 0.4)
    } else {
        theme.outline
    };
    let face = faded(theme.raised, 0.5);
    container(content)
        .width(CARD)
        .height(height)
        .clip(true)
        .style(move |_| outlined(face, line, 16.0))
        .into()
}

/// A card's foot: what it costs, and that it's unlocked.
fn foot<'a>(ctx: Ctx<'a>, cost: String, on: bool) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let mut foot = row![
        ctx.look.glyph(Icon::Gem, 16, pink(ctx)),
        text(cost).size(14).font(MEDIUM).color(theme.secondary),
        Space::new().width(Length::Fill),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if on {
        let good = crate::style::good(theme);
        foot = foot
            .push(ctx.look.glyph(Icon::CircleCheckFilled, 16, good))
            .push(text(tr("Enabled")).size(14).font(MEDIUM).color(good));
    }
    foot.into()
}

/// What level `level` unlocks, as Discord's page lists it.
fn unlocks(level: u8) -> [(Icon, &'static str); 4] {
    match level {
        1 => [
            (Icon::Smile, "100 Emoji Slots"),
            (Icon::Soundboard, "24 Soundboard Slots"),
            (Icon::Gif, "Animated Server Icon"),
            (Icon::Headphones, "Better Quality Audio"),
        ],
        2 => [
            (Icon::ScreenShare, "HD Streaming"),
            (Icon::File, "50MB File Uploads"),
            (Icon::ShieldUser, "Custom Role Icons"),
            (Icon::Image, "Server Banner"),
        ],
        _ => [
            (Icon::StarFilled, "Custom Server Invite Link"),
            (Icon::File, "100MB File Uploads"),
            (Icon::Headphones, "Highest Quality Audio"),
            (Icon::Gif, "Animated Server Banner"),
        ],
    }
}

/// How much of the way from the level before to `level` the server has
/// come: all of it once there.
fn share(page: &BoostsPage, level: u8) -> f32 {
    if page.tier >= level {
        return 1.0;
    }
    // What's spent isn't known yet: it would fill, then go back.
    if page.found.is_none() && page.loading {
        return 0.0;
    }
    let at = usize::from(level);
    let (from, to) = (LEVEL_BOOSTS[at - 1], LEVEL_BOOSTS[at]);
    // What's spent on other perks doesn't count toward a level.
    let levels = LEVEL_BOOSTS[usize::from(page.tier.min(3))];
    let had = page
        .available()
        .map_or(page.total, |left| left.saturating_add(levels))
        .min(page.total);
    (had.saturating_sub(from) as f32 / (to - from) as f32).min(1.0)
}

fn level_card<'a>(ctx: Ctx<'a>, page: &'a BoostsPage, level: u8) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let on = page.tier >= level;
    let ink = pink(ctx);
    let circle = if on { ink } else { theme.muted };
    let ring = theme.chat;
    let gem = container(
        ctx.look
            .glyph(Icon::Gem, 14 + 3 * u32::from(level), Color::WHITE),
    )
    .center(CIRCLE)
    .style(move |_| rounded(circle, CIRCLE / 2.0).border(crate::style::edge(ring, CIRCLE / 2.0)));
    let line =
        crate::sidebar::boost_line(share(page, level), page.opened, theme.outline, ink, LINE);
    let top = stack![
        container(line).height(CIRCLE).align_y(Alignment::Center),
        container(gem).padding(Padding::ZERO.left(INSET)),
    ];
    let cost = LEVEL_BOOSTS[usize::from(level)] - LEVEL_BOOSTS[usize::from(level) - 1];
    let mut list = column![
        text(t(format!("Level {level}")))
            .size(16)
            .font(SEMIBOLD)
            .color(theme.text),
        Space::new().height(4),
    ]
    .spacing(8);
    for (icon, words) in unlocks(level) {
        list = list.push(
            row![
                ctx.look.glyph(icon, 18, theme.secondary),
                elide(tr(words)).size(14).color(theme.text),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    list = list
        .push(text(tr("…and more!")).size(14).color(theme.secondary))
        .push(Space::new().height(Length::Fill))
        .push(foot(ctx, t(format!("{cost} Boosts")), on));
    let content = column![
        Space::new().height(18),
        top,
        container(list)
            .padding(Padding::new(INSET).top(12))
            .height(Length::Fill),
    ];
    ground(ctx, content, LEVEL, on)
}

/// A perk boosts buy on its own: its words and price, the feature it
/// gives, and the page of the server's settings that sets it up.
struct Perk {
    name: &'static str,
    about: &'static str,
    cost: &'static str,
    feature: &'static str,
    page: Option<SettingsSection>,
    art: Art,
}

#[derive(Clone, Copy)]
enum Art {
    Tags,
    Badges,
    Styles,
    Games,
}

const PERKS: [Perk; 4] = [
    Perk {
        name: "Server Tag",
        about: "Let your members represent your server everywhere on Discord.",
        cost: "3 Boosts",
        feature: "GUILD_TAGS",
        page: Some(SettingsSection::ServerTag),
        art: Art::Tags,
    },
    Perk {
        name: "Server Tag Badge Packs",
        about: "Stand out with special, themed badge packs for your Server Tag.",
        cost: "2+ Boosts",
        feature: "GUILD_TAGS_BADGE_PACK_",
        page: Some(SettingsSection::ServerTag),
        art: Art::Badges,
    },
    Perk {
        name: "Enhanced Role Styles",
        about: "Make certain roles stand out with animated, vibrant gradients.",
        cost: "3 Boosts",
        feature: "ENHANCED_ROLE_COLORS",
        page: Some(SettingsSection::Roles),
        art: Art::Styles,
    },
    Perk {
        name: "Game Servers",
        about: "Hosting made easy. Spin up a server for Minecraft, Hytale, and more in seconds.",
        cost: "3+ Boosts",
        feature: "GAME_SERVERS",
        page: None,
        art: Art::Games,
    },
];

fn perk_card<'a>(ctx: Ctx<'a>, page: &'a BoostsPage, perk: &'static Perk) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let on = page.has(perk.feature);
    let (title, words) = if on {
        (theme.text, theme.text)
    } else {
        (theme.secondary, theme.muted)
    };
    let text_part = column![
        text(tr(perk.name)).size(16).font(SEMIBOLD).color(title),
        text(tr(perk.about))
            .size(14)
            .color(words)
            .wrapping(text::Wrapping::WordOrGlyph),
        Space::new().height(Length::Fill),
        foot(ctx, t(perk.cost), on),
    ]
    .spacing(6);
    let content = column![
        container(art(ctx, perk.art, if on { 1.0 } else { 0.45 }))
            .center_x(Length::Fill)
            .center_y(ART),
        container(text_part)
            .padding(Padding::new(INSET).top(8))
            .height(Length::Fill),
    ];
    let card = ground(ctx, content, PERK, on);
    let may = perk
        .page
        .filter(|section| on && ctx.app.settings_sections(&page.server).contains(section));
    let Some(section) = may else {
        return card;
    };
    let configure = controls::action(
        theme,
        tr("Configure"),
        Kind::Primary,
        Some(message(Event::Configure(section))),
    )
    .wide(40.0);
    Hover::new(
        card,
        container(configure)
            .padding(12)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Alignment::End),
    )
    .into()
}

/// A tag as members wear it: a mark and four letters on `face`.
fn tag<'a>(
    ctx: Ctx<'a>,
    (icon, letters): (Icon, &'a str),
    face: Color,
    alpha: f32,
) -> Element<'a, Message> {
    let ink = faded(Color::WHITE, alpha);
    let face = faded(face, alpha);
    container(
        row![
            ctx.look.glyph(icon, 24, ink),
            text(letters)
                .size(24)
                .font(BOLD)
                .color(ink)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([6, 14])
    .style(move |_| rounded(face, 10.0))
    .into()
}

/// A perk's picture, BACKCORD's own, at `alpha`.
fn art<'a>(ctx: Ctx<'a>, art: Art, alpha: f32) -> Element<'a, Message> {
    match art {
        // The stack is as big as its first: the one that reaches furthest,
        // with room under it for the other, which goes behind.
        Art::Tags => stack![
            container(tag(ctx, (Icon::Settings, "BACK"), hex(0x58_65_f2), alpha))
                .padding(Padding::ZERO.left(36).bottom(38)),
        ]
        .push_under(
            container(tag(
                ctx,
                (Icon::HeartFilled, "GGEZ"),
                hex(0xeb_45_9e),
                alpha,
            ))
            .padding(Padding::ZERO.top(38)),
        )
        .into(),
        Art::Badges => tag(ctx, (Icon::Crown, "CORD"), hex(0x3f_40_47), alpha),
        Art::Styles => {
            let face = Background::Color(faded(hex(0x58_65_f2), alpha));
            let stops = [0xff_4d_c4, 0xff_b3_6b, 0x9b_7b_ff]
                .map(|rgb| faded(hex(rgb), alpha))
                .to_vec();
            row![
                container(ctx.look.glyph(Icon::Robot, 36, faded(Color::WHITE, alpha)))
                    .center(60)
                    .style(move |_| container::Style {
                        background: Some(face),
                        border: crate::style::round(30),
                        ..Default::default()
                    }),
                elide("Backy")
                    .size(36)
                    .font(BOLD)
                    .color(faded(Color::WHITE, alpha))
                    .shrink()
                    .gradient(stops),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .into()
        }
        Art::Games => {
            let game = |icon: Icon, face: u32, tall: f32| {
                let face = faded(hex(face), alpha);
                container(ctx.look.glyph(icon, 32, faded(Color::WHITE, alpha)))
                    .center_x(tall * 0.72)
                    .center_y(tall)
                    .style(move |_| rounded(face, 10.0))
            };
            row![
                game(Icon::Trophy, 0x9a_3b_2e, 96.0),
                game(Icon::Gamepad, 0x5b_3b_a6, 118.0),
                game(Icon::Globe, 0x2e_7d_5b, 96.0),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .into()
        }
    }
}

/// The column beside the cards.
fn side<'a>(ctx: Ctx<'a>, page: &'a BoostsPage) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let heading = |words: &'a str| text(words).size(16).font(SEMIBOLD).color(theme.text);
    let learn = button(text(tr("Learn More")).size(14))
        .padding(0)
        .on_press(Message::Link(HELP.into(), Point::ORIGIN))
        .style(controls::ink_style(theme.link, theme.link))
        .by_keys(tr("Learn More"), theme.text);
    let count = |found: Option<u32>| {
        found.map_or_else(|| "–".to_owned(), |count| grouped(u64::from(count)))
    };
    let spent = page.found.as_ref().and_then(|found| found.spent);
    let figure = |shown: String, ink: Color, gem: Color, under: &'a str| {
        let (face, line) = (faded(theme.raised, 0.5), theme.outline);
        container(
            column![
                row![
                    ctx.look.glyph(Icon::Gem, 16, gem),
                    text(shown).size(20).font(SEMIBOLD).color(ink)
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                elide(under).size(14).color(theme.muted).centred(),
            ]
            .spacing(2)
            .align_x(Alignment::Center),
        )
        .center_x(Length::Fill)
        .center_y(76)
        .style(move |_| outlined(face, line, 8.0))
    };
    let gem = ctx.look.icon(Icon::Gem, 18, crate::theme::rgb(pink(ctx)));
    let mut body = column![
        row![
            container(heading(tr("Server Boosts"))).width(Length::Fill),
            learn
        ]
        .align_y(Alignment::Center),
        row![
            figure(
                count(page.available()),
                theme.text,
                pink(ctx),
                tr("Available")
            ),
            figure(count(spent), theme.secondary, theme.muted, tr("Spent")),
            figure(
                count(Some(page.total)),
                theme.secondary,
                theme.muted,
                tr("Total")
            ),
        ]
        .spacing(8),
        controls::action(
            theme,
            tr("Boost This Server"),
            Kind::Plain,
            Some(message(Event::Give))
        )
        .icon(gem)
        .wide(44.0),
    ]
    .spacing(8);
    for part in dates(ctx, page) {
        body = body.push(part);
    }
    if !ctx.layout.prefs.boost_help_hidden.unwrap_or(false) {
        body = body
            .push(container(heading(tr("Notices"))).padding(Padding::ZERO.top(8)))
            .push(help(ctx));
    }
    body = body.push(container(heading(tr("Recent Activity"))).padding(Padding::ZERO.top(16)));
    if let Some(error) = &page.error {
        body = body
            .push(crate::form::error(theme, t(error.as_str())).width(Length::Fill))
            .push(
                controls::action(
                    theme,
                    tr("Try Again"),
                    Kind::Plain,
                    Some(message(Event::Retry)),
                )
                .small(),
            );
    }
    match &page.found {
        Some(found) if found.activity.is_empty() && page.error.is_none() => {
            body = body.push(crate::form::note(
                theme,
                tr("Nobody has boosted this server yet."),
            ));
        }
        Some(found) => {
            for line in &found.activity {
                body = body.push(activity(ctx, line));
            }
            if !found.activity.is_empty() {
                body = body.push(crate::form::note(
                    theme,
                    tr("Of other people's Boosts Discord says only since when, and an end once it's set."),
                ));
            }
        }
        None if page.error.is_none() => {
            body = body.push(crate::form::coming(theme, tr("Loading...")));
        }
        None => {}
    }
    body.padding(INSET).into()
}

/// This account's boosts on the page's server, each with when it renews or
/// ends and from when it can move, then the power-ups Discord gives an end
/// for; nothing without any.
fn dates<'a>(ctx: Ctx<'a>, page: &'a BoostsPage) -> Vec<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let now = backcord_core::clock::now_ms();
    let heading = |words: &'static str| -> Element<'a, Message> {
        container(text(words).size(16).font(SEMIBOLD).color(theme.text))
            .padding(Padding::ZERO.top(8))
            .into()
    };
    let line = |ink: Color, words: iced::widget::Column<'a, Message>| -> Element<'a, Message> {
        row![
            ctx.look.glyph(Icon::Gem, 16, ink),
            words.spacing(2).width(Length::Fill)
        ]
        .spacing(8)
        .into()
    };
    let mut parts: Vec<Element<'a, Message>> = Vec::new();
    let boosts = &ctx.state.inventory.boosts;
    let mine: Vec<_> = boosts
        .value
        .iter()
        .flatten()
        .filter(|slot| slot.server.as_ref() == Some(&page.server))
        .collect();
    if !mine.is_empty() {
        parts.push(heading(tr("Your Boosts on this server")));
    }
    for slot in mine {
        let term = crate::boost_ends::term_words(slot, now);
        let mut words = column![text(term).size(14).color(theme.text)];
        if let Some(moves) = crate::boost_ends::move_words(slot, now) {
            words = words.push(text(moves).size(12).color(theme.muted));
        }
        parts.push(line(pink(ctx), words));
    }
    if let (None, Some(error)) = (&boosts.value, &boosts.error) {
        parts.push(crate::form::error(theme, t(error.as_str())).into());
    }
    let power_ups = page.found.iter().flat_map(|found| &found.power_ups);
    let mut power_ups = power_ups.peekable();
    if power_ups.peek().is_some() {
        parts.push(heading(tr("Power-ups with an end date")));
    }
    for one in power_ups {
        let words = crate::boost_ends::power_up_words(one, now);
        parts.push(line(
            theme.muted,
            column![text(words).size(14).color(theme.text)],
        ));
    }
    parts
}

/// How boosts work, until it's put away; a click reads more.
fn help<'a>(ctx: Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let banner = container(ctx.look.glyph(Icon::Gem, 72, Color::WHITE))
        .center_x(Length::Fill)
        .center_y(150)
        .style(|_| container::Style {
            background: Some(Background::Gradient(
                iced::gradient::Linear::new(iced::Degrees(135.0))
                    .add_stop(0.0, hex(0x2b_1a_6e))
                    .add_stop(0.6, hex(0x7a_2b_a8))
                    .add_stop(1.0, hex(0xe0_3f_a8))
                    .into(),
            )),
            border: crate::style::round(8),
            ..Default::default()
        });
    let words = column![
        text(tr("How do Boosts work?"))
            .size(16)
            .font(SEMIBOLD)
            .color(theme.text),
        text(tr(
            "Members of this server can pay to Boost it, and admins use those Boosts to unlock new features."
        ))
        .size(14)
        .color(theme.secondary)
        .align_x(Alignment::Center),
    ]
    .spacing(4)
    .width(Length::Fill)
    .align_x(Alignment::Center);
    let card = button(column![banner, container(words).padding([12, 8])])
        .padding(8)
        .width(Length::Fill)
        .on_press(Message::Link(HELP.into(), Point::ORIGIN))
        .style(controls::lit_style(None, theme.hover, 16.0))
        .by_keys(tr("Learn More"), theme.text);
    let line = theme.outline;
    let away = ctx
        .look
        .icon_button(Icon::X, tr("Dismiss"), message(Event::PutAway))
        .size(28.0, 18);
    container(stack![
        card,
        container(away)
            .padding(14)
            .width(Length::Fill)
            .align_x(Alignment::End),
    ])
    .style(move |_| outlined(Color::TRANSPARENT, line, 16.0))
    .into()
}

/// A line of Recent Activity: whose boost, what became of it, and when.
fn activity<'a>(ctx: Ctx<'a>, line: &'a BoostEvent) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let when = backcord_core::clock::short_day(line.at);
    let (gem, words) = match line.what {
        BoostWhat::Gave => (theme.muted, tr("gave 1 boost.")),
        BoostWhat::Expired => (theme.danger_text, tr("1 boost expired.")),
        BoostWhat::Expiring => (
            crate::style::seen(theme, crate::style::CROWN),
            tr("boost expiring"),
        ),
    };
    let color = crate::access::role(line.color);
    let mut name = elide(line.name.as_str())
        .size(14)
        .font(SEMIBOLD)
        .color(color.map_or(theme.text, hex));
    if let (Some(first), Some(gradient)) = (color, crate::access::role_gradient(line.gradient)) {
        name = name.gradient(crate::people::role_stops(hex(first), gradient));
    }
    let name = button(container(name).max_width(120))
        .padding(0)
        .on_press(message(Event::Person(line.user.clone())))
        .style(controls::ink_style(theme.text, theme.text))
        .by_keys_as(
            line.name.as_str(),
            crate::widgets::press::Role::Link,
            theme.text,
            true,
        );
    row![
        ctx.look.glyph(Icon::Gem, 16, gem),
        name,
        container(elide(words).size(14).color(theme.text)).width(Length::Fill),
        text(when)
            .size(12)
            .color(theme.muted)
            .wrapping(text::Wrapping::None),
    ]
    .spacing(6)
    .height(20)
    .align_y(Alignment::Center)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use backcord_core::chat::ServerBoosts;

    #[test]
    fn a_levels_line_fills_with_the_boosts_not_spent_elsewhere() {
        let page = |total, tier, spent| BoostsPage {
            server: "discord:10".into(),
            total,
            tier,
            loading: false,
            error: None,
            found: Some(ServerBoosts {
                spent,
                ..Default::default()
            }),
            opened: std::time::Instant::now(),
            stale: false,
        };
        let all = page(31, 3, Some(20));
        assert_eq!([1, 2, 3].map(|level| share(&all, level)), [1.0; 3]);
        assert_eq!(all.available(), Some(11));
        // Seven boosts, two on level 1 and three on a tag: two left of the
        // five level 2 takes.
        let some = page(7, 1, Some(5));
        assert!((share(&some, 2) - 0.4).abs() < 1e-6);
        assert_eq!(share(&some, 3), 0.0);
        let unknown = page(1, 0, None);
        assert_eq!((share(&unknown, 1), unknown.available()), (0.5, None));
    }
}
