//! Discord's badge directory, which a click on a badge of a profile opens:
//! at its left their badges, the one clicked chosen, and View Your Badges,
//! which lists this account's own (those owned, then those it can still
//! unlock) and goes back; at its right the badge chosen, large, its name,
//! what it says of its owner and when it was unlocked, how it's unlocked
//! (with Get Nitro for Nitro's, which opens Discord's page in the browser,
//! for an account without it) and, for one that levels up, every tier with
//! what it takes, a lock on those not reached. What it shows is the core's
//! (`AppState::badges`); its X, Escape or a click outside close it.

use backcord_core::{
    application::{Action, AppState, BadgeDirectory, BadgesOpen},
    chat::DirectoryBadge,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding, Point, Task,
    widget::{Space, button, column, container, mouse_area, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls::{self, Kind, bar},
    ctx::{Ctx, Cx, Focus, Request},
    dialog::dialog,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    pictures::Icon,
    style::{outlined, rounded},
    widgets::{Pic, scroll_view},
};

/// The window's width and height, its list's, and Discord's sizes for a
/// badge in the list, the one chosen and a tier's.
const WIDTH: f32 = 700.0;
const HEIGHT: f32 = 580.0;
const LIST: f32 = 268.0;
const TILE: f32 = 48.0;
const TILE_ICON: u32 = 32;
const LARGE: u32 = 112;
const TIER: u32 = 32;
/// Tiles to a row in the list, and tiers in the progress.
const PER_ROW: usize = 4;
/// Where Get Nitro goes: Discord's own page.
const NITRO_PAGE: &str = "https://discord.com/nitro";

#[derive(Clone, Debug)]
pub enum Event {
    /// A badge clicked on the profile of `user`, by its place there.
    Open {
        user: String,
        at: usize,
    },
    /// Another badge chosen in the list.
    Pick(usize),
    /// View Your Badges, or back to theirs.
    Own(bool),
    Close,
}

pub fn update(event: Event, cx: &mut Cx<'_>) -> Task<Message> {
    match event {
        Event::Open { user, at } => {
            if let Some(open) = opened(cx.client.state(), &user, at) {
                cx.dispatch(Action::ShowBadgeDirectory(open));
                cx.request(Request::Focus(Focus::Nobody));
            }
        }
        Event::Pick(at) => cx.dispatch(Action::PickBadge(at)),
        Event::Own(own) => cx.dispatch(Action::ViewOwnBadges(own)),
        Event::Close => {
            cx.dispatch(Action::CloseBadgeDirectory);
            cx.request(Request::Focus(Focus::Default));
        }
    }
    Task::none()
}

/// What the directory opens with for a badge of `user`'s profile on screen:
/// their name and avatar and the badges their profile shows.
fn opened(state: &AppState, user: &str, at: usize) -> Option<BadgesOpen> {
    let profile = state
        .profile
        .iter()
        .chain(state.panel_profile.iter())
        .map(|view| &view.profile)
        .chain(state.account_profile.as_deref())
        .find(|profile| profile.id == user)?;
    Some(BadgesOpen {
        user: user.to_owned(),
        name: profile.name.clone(),
        avatar: profile.avatar.clone(),
        badges: state.shown_badges(profile).into_owned(),
        clicked: at,
    })
}

/// A profile's badge, which opens the directory at it when clicked.
/// `named` with `ring` for the keys.
pub fn opens<'a>(
    face: Element<'a, Message>,
    user: &str,
    at: usize,
    (named, ring): (&str, iced::Color),
) -> Element<'a, Message> {
    mouse_area(face)
        .interaction(iced::mouse::Interaction::Pointer)
        .on_press(Message::Badges(Event::Open {
            user: user.to_owned(),
            at,
        }))
        .by_keys(named, ring)
}

/// The pictures it shows: their avatar, and each badge's and tier's.
pub fn pictures(state: &AppState) -> Vec<String> {
    let Some(directory) = state.badges.as_ref() else {
        return Vec::new();
    };
    let badges = directory.badges();
    let chosen = badges.get(directory.selected);
    directory
        .avatar
        .iter()
        .cloned()
        .chain(badges.iter().filter_map(|badge| badge.icon.clone()))
        .chain(chosen.and_then(|badge| badge.picture.clone()))
        .chain(
            chosen
                .into_iter()
                .flat_map(|badge| badge.tiers.iter().filter_map(|tier| tier.icon.clone())),
        )
        .collect()
}

/// What the line under the chosen badge's name says: what it says of its
/// owner, and when it was unlocked; "Not unlocked yet" for one this
/// account can still unlock.
pub fn dates(badge: &DirectoryBadge) -> String {
    if !badge.owned {
        return tr("Not unlocked yet").to_owned();
    }
    let unlocked = badge
        .unlocked_ms
        .map(|ms| backcord_core::clock::short_day(ms / 1000))
        .filter(|day| !day.is_empty())
        .map(|day| t(format!("Unlocked {day}")));
    [Some(badge.info.clone()), unlocked]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" • ")
}

/// The name it shows in capitals: the badge's with its tier's, as "Nitro
/// Starter".
pub fn title(badge: &DirectoryBadge) -> String {
    let tier = badge
        .current_tier
        .as_deref()
        .and_then(|key| badge.tiers.iter().find(|tier| tier.key == key))
        .map(|tier| tier.name.as_str())
        .filter(|tier| !tier.is_empty() && !badge.name.contains(tier));
    match tier {
        Some(tier) => format!("{} {tier}", badge.name),
        None => badge.name.clone(),
    }
}

/// The window over the dimmed window, while it's open.
pub fn view(cx: Ctx<'_>) -> Option<Element<'_, Message>> {
    let directory = cx.state.badges.as_ref()?;
    let theme = cx.look.theme;
    let width = WIDTH.min(cx.look.window.width - 48.0);
    let height = HEIGHT.min(cx.look.window.height - 96.0);
    let body = row![
        container(list(directory, cx))
            .width(LIST.min(width / 2.0))
            .height(Length::Fill)
            .style(move |_| {
                let mut style = rounded(theme.sidebar, 0);
                style.border.radius = iced::border::Radius::default().left(12.0);
                style
            }),
        details(directory, cx),
    ]
    .height(height);
    Some(dialog(
        theme,
        body.into(),
        width,
        Message::Badges(Event::Close),
    ))
}

/// The left: whose badges, Discord's line under it, the badges as tiles,
/// and View Your Badges at the foot.
fn list<'a>(directory: &'a BadgeDirectory, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let (heading, line) = if directory.own {
        (
            tr("Your badges").to_owned(),
            tr("Browse your badges and discover new ones you can unlock."),
        )
    } else {
        (
            t(format!("{}'s badges", directory.name)),
            tr("Explore their badges, or view your badges to find out what you can unlock next."),
        )
    };
    let mut whose = row![].spacing(8).align_y(Alignment::Center);
    if !directory.own {
        whose = whose.push(cx.avatar(
            directory.avatar.as_deref(),
            &directory.name,
            24.0,
            12.0,
            1.0,
        ));
    }
    whose = whose.push(
        text(heading)
            .size(20)
            .font(BOLD)
            .color(theme.text)
            .width(Length::Fill),
    );
    let mut top = column![whose, text(line).size(14).color(theme.secondary),]
        .spacing(8)
        .padding(Padding {
            top: 24.0,
            left: 24.0,
            right: 24.0,
            bottom: 16.0,
        });
    let badges = directory.badges();
    if directory.loading() && badges.is_empty() {
        top = top.push(crate::form::coming(theme, tr("Loading...")));
    } else if let Some(why) = directory.failed().filter(|_| badges.is_empty()) {
        top = top.push(text(why.to_owned()).size(14).color(theme.muted));
    }
    // Those owned, then under their heading those this account can still unlock.
    let owned = badges.iter().take_while(|badge| badge.owned).count();
    let mut grids = column![tiles(directory, cx, &badges, 0, owned)].spacing(16);
    if owned < badges.len() {
        grids = grids.push(
            text(tr("Available to unlock"))
                .size(14)
                .font(SEMIBOLD)
                .color(theme.secondary),
        );
        grids = grids.push(tiles(directory, cx, &badges, owned, badges.len()));
    }
    let scroll = scroll_view(container(grids).padding(Padding {
        top: 0.0,
        left: 24.0,
        right: 24.0,
        bottom: 16.0,
    }))
    .height(Length::Fill);
    let mut part = column![top, scroll];
    if !directory.own_profile {
        let label = if directory.own {
            t(format!("{}'s Badges", directory.name))
        } else {
            tr("View Your Badges").to_owned()
        };
        part = part.push(bar(theme.line, Length::Fill, 1)).push(
            container(
                controls::action(
                    theme,
                    label,
                    Kind::Plain,
                    Some(Message::Badges(Event::Own(!directory.own))),
                )
                .wide(36.0),
            )
            .padding(16),
        );
    }
    part.into()
}

/// The badges from `from` to `to` as tiles, four to a row, the chosen one
/// lit.
fn tiles<'a>(
    directory: &BadgeDirectory,
    cx: Ctx<'a>,
    badges: &[DirectoryBadge],
    from: usize,
    to: usize,
) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let mut grid = column![].spacing(8);
    for (row_at, chunk) in badges[from..to].chunks(PER_ROW).enumerate() {
        let mut line = row![].spacing(8);
        for (column_at, badge) in chunk.iter().enumerate() {
            let at = from + row_at * PER_ROW + column_at;
            let picture: Element<'a, Message> = match badge
                .icon
                .as_deref()
                .and_then(|url| cx.sharp_picture(url, TILE_ICON, false))
            {
                Some(picture) => {
                    let picture = Pic::square(picture, TILE_ICON as f32);
                    if badge.owned {
                        picture.into()
                    } else {
                        picture.opacity(0.5).into()
                    }
                }
                None => Space::new().width(TILE_ICON).height(TILE_ICON).into(),
            };
            let chosen = at == directory.selected;
            let (ground, edge) = if chosen {
                (theme.wash(0.08), theme.accent)
            } else {
                (iced::Color::TRANSPARENT, iced::Color::TRANSPARENT)
            };
            let hover = theme.wash(0.06);
            line = line.push(
                button(container(picture).center(TILE))
                    .padding(0)
                    .on_press(Message::Badges(Event::Pick(at)))
                    .style(move |_, status| {
                        let lit = controls::lights(status) && !chosen;
                        let mut style = button::Style::default();
                        let face = outlined(if lit { hover } else { ground }, edge, 8.0);
                        style.background = face.background;
                        style.border = face.border;
                        style
                    })
                    .by_keys_as(
                        badge.name.as_str(),
                        crate::widgets::press::Role::Option { chosen },
                        theme.text,
                        true,
                    ),
            );
        }
        grid = grid.push(line);
    }
    grid.into()
}

/// The right: the badge chosen, large, its name in capitals, its dates, how
/// it's unlocked, and its tiers.
fn details<'a>(directory: &'a BadgeDirectory, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let close = cx
        .look
        .icon_button(Icon::X, tr("Close"), Message::Badges(Event::Close))
        .below();
    let head = row![Space::new().width(Length::Fill), close];
    let badges = directory.badges();
    let Some(badge) = badges.get(directory.selected) else {
        return column![head].padding(12).width(Length::Fill).into();
    };
    let large = badge
        .picture
        .as_deref()
        .and_then(|url| large_picture(cx, url))
        .or_else(|| {
            badge
                .icon
                .as_deref()
                .and_then(|url| cx.sharp_picture(url, LARGE, false))
                .map(|picture| Pic::square(picture, LARGE as f32).into())
        })
        .unwrap_or_else(|| Space::new().height(LARGE).into());
    let centred = |words: String, size: u32, font, ink| {
        text(words)
            .size(size)
            .font(font)
            .color(ink)
            .width(Length::Fill)
            .align_x(Alignment::Center)
    };
    let mut part = column![
        container(large).center_x(Length::Fill),
        centred(title(badge).to_uppercase(), 24, BOLD, theme.text),
    ]
    .spacing(8)
    .padding(Padding {
        top: 0.0,
        left: 24.0,
        right: 24.0,
        bottom: 24.0,
    });
    let dates = dates(badge);
    if !dates.is_empty() {
        part = part.push(centred(dates, 12, MEDIUM, theme.secondary));
    }
    let mut boxed = column![].spacing(16);
    let mut how = row![].spacing(16).align_y(Alignment::Center);
    if !badge.description.is_empty() {
        how = how.push(
            text(badge.description.clone())
                .size(14)
                .color(theme.text)
                .width(Length::Fill),
        );
    }
    let upsell = !backcord_core::tweaks::Tweak::NoNitroUpsell.on()
        && !directory.nitro
        && directory.is_nitro(badge);
    if upsell {
        if badge.description.is_empty() {
            how = how.push(Space::new().width(Length::Fill));
        }
        how = how.push(controls::action(
            theme,
            tr("Get Nitro"),
            Kind::Primary,
            Some(Message::Link(NITRO_PAGE.to_owned(), Point::ORIGIN)),
        ));
    }
    let has_how = !badge.description.is_empty() || upsell;
    if has_how {
        boxed = boxed.push(how);
    }
    if !badge.tiers.is_empty() {
        if has_how {
            boxed = boxed.push(bar(theme.line, Length::Fill, 1));
        }
        let whose = if directory.own {
            tr("Your progress").to_owned()
        } else {
            t(format!("{}'s Progress", directory.name))
        };
        boxed = boxed.push(text(whose).size(14).font(MEDIUM).color(theme.secondary));
        boxed = boxed.push(tiers(badge, cx));
    }
    if has_how || !badge.tiers.is_empty() {
        let ground = theme.wash(0.04);
        part = part.push(Space::new().height(8)).push(
            container(boxed)
                .padding(16)
                .width(Length::Fill)
                .style(move |_| rounded(ground, 12)),
        );
    }
    column![
        container(head).padding(Padding {
            top: 12.0,
            right: 12.0,
            ..Padding::ZERO
        }),
        scroll_view(part).height(Length::Fill),
    ]
    .width(Length::Fill)
    .into()
}

/// The large picture, as wide as its shape makes it at its height.
fn large_picture<'a>(cx: Ctx<'a>, url: &str) -> Option<Element<'a, Message>> {
    let picture = cx
        .state
        .pictures
        .get(url)
        .filter(|picture| picture.height > 0)?;
    let width = (LARGE as f32 * picture.width as f32 / picture.height as f32)
        .round()
        .max(1.0);
    let handle = cx.fit(picture, width as u32, LARGE, false)?;
    Some(Pic::new(handle, iced::Size::new(width, LARGE as f32)).into())
}

/// Each tier: its picture, its name, and a lock with what it takes when it
/// isn't reached; four to a row.
fn tiers<'a>(badge: &DirectoryBadge, cx: Ctx<'a>) -> Element<'a, Message> {
    let theme = cx.look.theme;
    let mut grid = column![].spacing(16);
    for chunk in badge.tiers.chunks(PER_ROW) {
        // A last row short of four keeps the others' widths, centred.
        let short = (PER_ROW - chunk.len()) as u16;
        let side = || Space::new().width(Length::FillPortion(short));
        let mut line = row![].spacing(8);
        if short > 0 {
            line = line.push(side());
        }
        for tier in chunk {
            let picture: Element<'a, Message> = match tier
                .icon
                .as_deref()
                .and_then(|url| cx.sharp_picture(url, TIER, false))
            {
                Some(picture) => Pic::square(picture, TIER as f32).into(),
                None => Space::new().width(TIER).height(TIER).into(),
            };
            let (font, ink) = if tier.owned {
                (SEMIBOLD, theme.text)
            } else {
                (MEDIUM, theme.secondary)
            };
            let mut cell = column![
                picture,
                text(tier.name.clone()).size(12).font(font).color(ink),
            ]
            .spacing(4)
            .align_x(Alignment::Center)
            .width(Length::FillPortion(2));
            if !tier.owned {
                let mut takes = row![cx.look.glyph(Icon::Lock, 10, theme.muted)]
                    .spacing(3)
                    .align_y(Alignment::Center);
                if !tier.milestone.is_empty() {
                    takes = takes.push(
                        text(tier.milestone.clone())
                            .size(12)
                            .color(theme.muted)
                            .wrapping(text::Wrapping::None),
                    );
                }
                cell = cell.push(takes);
            }
            line = line.push(cell);
        }
        if short > 0 {
            line = line.push(side());
        }
        grid = grid.push(line);
    }
    grid.into()
}

#[cfg(test)]
mod tests {
    use backcord_core::chat::{DirectoryBadge, DirectoryTier};

    use super::{dates, title};

    #[test]
    fn a_badges_name_and_dates_read_as_discords() {
        let mut nitro = DirectoryBadge {
            name: "Nitro".into(),
            info: "Subscriber since 11/19/26".into(),
            owned: true,
            current_tier: Some("starter".into()),
            tiers: vec![DirectoryTier {
                key: "starter".into(),
                name: "Starter".into(),
                owned: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(title(&nitro), "Nitro Starter");
        assert_eq!(dates(&nitro), "Subscriber since 11/19/26");
        nitro.unlocked_ms = Some(1_795_082_400_000);
        let both = dates(&nitro);
        assert!(
            both.starts_with("Subscriber since 11/19/26 • Unlocked "),
            "{both}"
        );
        let quest = DirectoryBadge {
            name: "Quest".into(),
            ..Default::default()
        };
        assert_eq!(title(&quest), "Quest");
        assert_eq!(dates(&quest), "Not unlocked yet");
    }
}
