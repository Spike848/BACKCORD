//! Discord's App Directory, a screen of the DM list: a search sent with
//! Enter, the categories as chips, the apps a page at a time as cards
//! (icon, name, short description, how many servers), and an app's page:
//! its description, screenshots, popular commands and links, with Add to
//! Server and Add to My Apps, which open the authorization dialog, or Add
//! App, which opens an app's own install page. Every text wraps inside its
//! card or column. What it shows is the core's (`AppState::app_directory`);
//! see docs/discord/README.md, "App Directory".

use backcord_core::{
    application::DirectoryInput,
    chat::{DirectoryApp, DirectoryListing},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding, Size,
    widget::{Space, button, column, container, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls::{self, Kind, bar},
    ctx::Ctx,
    fonts::{BOLD, SEMIBOLD},
    media::Shot,
    pictures::Icon,
    style::{outlined, rounded},
    widgets::scroll_view,
};

/// A card's width, an app's icon on its card and on its page, and a
/// screenshot's size at most.
const CARD: f32 = 260.0;
const ICON: f32 = 48.0;
const PAGE_ICON: f32 = 80.0;
const SHOT: Size = Size::new(320.0, 180.0);

fn input(input: DirectoryInput) -> Message {
    Message::AppDirectory(input)
}

/// The screen's list, for the results and an app's page.
const PAGE: &str = "app-directory";

/// The screen back at its top, as another page of it opens.
pub fn to_top() -> iced::Task<Message> {
    iced::widget::operation::snap_to(
        iced::widget::Id::new(PAGE),
        iced::widget::scrollable::RelativeOffset::START,
    )
}

/// The screen back at the results' place, `offset` down, as Back leaves an
/// app's page.
pub fn back_at(offset: f32) -> iced::Task<Message> {
    iced::widget::operation::scroll_to(
        iced::widget::Id::new(PAGE),
        iced::widget::scrollable::AbsoluteOffset {
            x: None,
            y: Some(offset),
        },
    )
}

/// Why it didn't come, and Try Again.
fn failed<'a>(ctx: Ctx<'a>, error: &'a str) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    column![
        words(t(error), 14, theme.muted),
        controls::action(
            theme,
            tr("Try Again"),
            Kind::Plain,
            Some(input(DirectoryInput::Retry))
        ),
    ]
    .spacing(12)
    .into()
}

/// Words that wrap anywhere, so a name with no spaces stays inside.
fn words<'a>(words: impl text::IntoFragment<'a>, size: u32, color: iced::Color) -> text::Text<'a> {
    text(words)
        .size(size)
        .color(color)
        .wrapping(text::Wrapping::WordOrGlyph)
}

/// "Used in 1,200 servers", for a card or a page.
fn servers(count: Option<u64>) -> Option<String> {
    count.map(|count| t(format!("Used in {} servers", crate::shop::grouped(count))))
}

/// The pictures the screen shows: the apps' icons, and the open page's
/// screenshots.
pub fn pictures(ctx: Ctx<'_>) -> Vec<String> {
    let directory = &ctx.state.app_directory;
    let mut urls: Vec<String> = directory
        .results
        .value
        .iter()
        .flat_map(|page| page.apps.iter())
        .filter_map(|app| app.icon.clone())
        .collect();
    if let Some(app) = directory
        .app
        .as_ref()
        .and_then(|(_, page)| page.value.as_ref())
    {
        urls.extend(app.listing.icon.clone());
        urls.extend(app.pictures.iter().cloned());
    }
    urls
}

/// The screen, which takes the whole column.
pub fn screen(ctx: Ctx<'_>) -> Element<'_, Message> {
    let theme = ctx.look.theme;
    let head = container(
        row![
            ctx.look.glyph(Icon::Explore, 22, theme.channel_read),
            words(tr("App Directory"), 16, theme.channel_white).font(SEMIBOLD),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([0, 16])
    .height(48)
    .align_y(Alignment::Center);
    let line = bar(theme.line, Length::Fill, 1);
    let directory = &ctx.state.app_directory;
    let body = match &directory.app {
        Some((_, page)) => match (&page.value, &page.error) {
            (Some(app), _) => app_page(ctx, app),
            (None, Some(error)) => back_and(ctx, failed(ctx, error)),
            (None, None) => back_and(ctx, crate::form::coming(theme, tr("Loading..."))),
        },
        None => results(ctx),
    };
    column![
        head,
        line,
        crate::widgets::Settle::new(
            scroll_view(container(body).padding(16).width(Length::Fill))
                .id(PAGE)
                .on_scroll(Message::AppDirectoryScrolled)
                .height(Length::Fill),
            |message| match message {
                Message::AppDirectoryScrolled(viewport) => Some(viewport),
                _ => None,
            },
        )
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// Back to the results, above `below`.
fn back_and<'a>(ctx: Ctx<'a>, below: Element<'a, Message>) -> Element<'a, Message> {
    column![
        controls::action(
            ctx.look.theme,
            tr("Back"),
            Kind::Plain,
            Some(input(DirectoryInput::Open(None)))
        ),
        below
    ]
    .spacing(12)
    .into()
}

/// A category's chip, lit when chosen.
fn chip<'a>(ctx: Ctx<'a>, label: String, on: bool, message: Message) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (lit, hover) = (theme.wash(0.1), theme.hover);
    let named = label.clone();
    button(
        words(label, 14, if on { theme.text } else { theme.secondary }).font(crate::fonts::MEDIUM),
    )
    .padding([4, 12])
    .on_press(message)
    .style(move |_, status| {
        let fill = if on {
            lit
        } else if controls::lights(status) {
            hover
        } else {
            iced::Color::TRANSPARENT
        };
        let mut style = button::Style::default().with_background(fill);
        style.border = iced::Border {
            radius: 16.0.into(),
            ..Default::default()
        };
        style
    })
    .by_keys(named, theme.text)
}

/// The search, the categories, a page of apps and the pager.
fn results(ctx: Ctx<'_>) -> Element<'_, Message> {
    let theme = ctx.look.theme;
    let directory = &ctx.state.app_directory;
    let (ink, hint, selection) = (theme.text, theme.muted, theme.selection);
    let field = iced::widget::text_input(tr("Search apps"), &directory.query)
        .size(16)
        .padding(0)
        .on_input(|typed| input(DirectoryInput::Type(typed)))
        .on_submit(input(DirectoryInput::Search))
        .style(move |_, _| iced::widget::text_input::Style {
            background: iced::Color::TRANSPARENT.into(),
            border: iced::Border::default(),
            icon: ink,
            placeholder: hint,
            value: ink,
            selection,
        });
    let ground = theme.sunken;
    let search = container(
        row![ctx.look.glyph(Icon::Search, 16, theme.secondary), field]
            .spacing(8)
            .align_y(Alignment::Center),
    )
    .padding([0, 14])
    .height(40)
    .width(Length::Fill)
    .align_y(Alignment::Center)
    .style(move |_| outlined(ground, iced::Color::TRANSPARENT, 8.0));
    let mut chips = row![chip(
        ctx,
        tr("All").to_owned(),
        directory.category.is_none(),
        input(DirectoryInput::Category(None)),
    )]
    .spacing(6);
    for category in directory.categories.value.iter().flatten() {
        chips = chips.push(chip(
            ctx,
            category.name.clone(),
            directory.category == Some(category.id),
            input(DirectoryInput::Category(Some(category.id))),
        ));
    }
    let mut list = column![search, chips.wrap().vertical_spacing(6)].spacing(12);
    match (&directory.results.value, &directory.results.error) {
        (Some(page), _) if page.apps.is_empty() => {
            list = list.push(words(tr("No results found"), 14, theme.muted));
        }
        (Some(page), _) => {
            let mut cards = row![].spacing(12);
            for app in &page.apps {
                cards = cards.push(card(ctx, app));
            }
            list = list.push(cards.wrap().vertical_spacing(12));
            if page.pages > 1 {
                let at = directory.page();
                list = list.push(
                    row![
                        controls::action(
                            theme,
                            tr("Previous"),
                            Kind::Plain,
                            (at > 1).then(|| input(DirectoryInput::Page(at - 1)))
                        ),
                        container(words(
                            t(format!("Page {} of {}", at, page.pages)),
                            14,
                            theme.secondary
                        ))
                        .padding([6, 0]),
                        controls::action(
                            theme,
                            tr("Next"),
                            Kind::Plain,
                            (at < page.pages).then(|| input(DirectoryInput::Page(at + 1)))
                        ),
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center)
                    .wrap(),
                );
            }
        }
        (None, Some(error)) => list = list.push(failed(ctx, error)),
        (None, None) => list = list.push(crate::form::coming(theme, tr("Loading..."))),
    }
    list.into()
}

/// An app's card, which opens its page.
fn card<'a>(ctx: Ctx<'a>, app: &'a DirectoryListing) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let mut about = column![words(app.name.as_str(), 16, theme.text).font(SEMIBOLD)].spacing(2);
    if let Some(servers) = servers(app.servers) {
        about = about.push(words(servers, 12, theme.muted));
    }
    let face = column![
        row![
            ctx.avatar(app.icon.as_deref(), &app.name, ICON, 12.0, 1.0),
            container(about).width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        words(app.summary.as_str(), 14, theme.secondary),
    ]
    .spacing(8)
    .padding(12);
    let (ground, hover) = (theme.raised, theme.hover);
    button(face)
        .width(CARD)
        .padding(0)
        .on_press(input(DirectoryInput::Open(Some(app.id.clone()))))
        .style(move |_, status| {
            let fill = if controls::lights(status) {
                hover
            } else {
                ground
            };
            let mut style = button::Style::default().with_background(fill);
            style.border = iced::Border {
                radius: 8.0.into(),
                ..Default::default()
            };
            style
        })
        .by_keys(app.name.as_str(), theme.text)
}

/// An app's page: its icon and name, how to add it, what it says of
/// itself, its screenshots, popular commands and links.
fn app_page<'a>(ctx: Ctx<'a>, app: &'a DirectoryApp) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let listing = &app.listing;
    let mut title = column![words(listing.name.as_str(), 24, theme.text).font(BOLD)].spacing(4);
    if !listing.summary.is_empty() {
        title = title.push(words(listing.summary.as_str(), 14, theme.secondary));
    }
    if let Some(servers) = servers(listing.servers) {
        title = title.push(words(servers, 12, theme.muted));
    }
    let mut tags = row![].spacing(4);
    for category in &listing.categories {
        let wash = theme.wash(0.08);
        tags = tags.push(
            container(words(category.as_str(), 12, theme.secondary).font(SEMIBOLD))
                .padding([1, 6])
                .style(move |_| rounded(wash, 4)),
        );
    }
    title = title.push(tags.wrap().vertical_spacing(4));
    let head = row![
        ctx.avatar(listing.icon.as_deref(), &listing.name, PAGE_ICON, 20.0, 1.0),
        container(title).width(Length::Fill),
    ]
    .spacing(16)
    .align_y(Alignment::Center);
    let mut adds: Vec<Element<'a, Message>> = Vec::new();
    if app.install.query(&listing.id, false).is_some() {
        adds.push(
            controls::action(
                theme,
                tr("Add to Server"),
                Kind::Primary,
                Some(input(DirectoryInput::Add { account: false })),
            )
            .into(),
        );
    }
    if app.install.query(&listing.id, true).is_some() {
        adds.push(
            controls::action(
                theme,
                tr("Add to My Apps"),
                Kind::Plain,
                Some(input(DirectoryInput::Add { account: true })),
            )
            .into(),
        );
    }
    if adds.is_empty() {
        match &app.install.custom_url {
            Some(url) => adds.push(
                controls::action(
                    theme,
                    tr("Add App"),
                    Kind::Primary,
                    Some(input(DirectoryInput::Link(url.clone()))),
                )
                .into(),
            ),
            None => adds.push(
                words(
                    tr("This app can't be added from the directory."),
                    14,
                    theme.muted,
                )
                .into(),
            ),
        }
    }
    let mut page = column![
        head,
        iced::widget::Row::with_children(adds)
            .spacing(8)
            .wrap()
            .vertical_spacing(8),
        heading(ctx, tr("About")),
        words(app.description.as_str(), 16, theme.text),
    ]
    .spacing(12);
    if !app.pictures.is_empty() {
        let mut shots = row![].spacing(8);
        for url in &app.pictures {
            shots = shots
                .push(ctx.shot(Shot::new(ctx.state.pictures.get(url.as_str()), SHOT).radius(8.0)));
        }
        page = page.push(shots.wrap().vertical_spacing(8));
    }
    if !app.commands.is_empty() {
        page = page.push(heading(ctx, tr("Popular Commands")));
        for command in &app.commands {
            let mut line =
                column![words(format!("/{}", command.name), 14, theme.text).font(SEMIBOLD)];
            if !command.description.is_empty() {
                line = line.push(words(command.description.as_str(), 14, theme.secondary));
            }
            let wash = theme.wash(0.04);
            page = page.push(
                container(line.spacing(2))
                    .padding(Padding::from([8, 12]))
                    .width(Length::Fill)
                    .style(move |_| rounded(wash, 8)),
            );
        }
    }
    if !app.links.is_empty() {
        page = page.push(heading(ctx, tr("Links")));
        let mut links = row![].spacing(8);
        for (name, url) in &app.links {
            links = links.push(controls::action(
                theme,
                name.as_str(),
                Kind::Plain,
                Some(input(DirectoryInput::Link(url.clone()))),
            ));
        }
        page = page.push(links.wrap().vertical_spacing(8));
    }
    back_and(ctx, page.push(Space::new().height(16)).into())
}

fn heading<'a>(ctx: Ctx<'a>, label: &'a str) -> Element<'a, Message> {
    words(label, 12, ctx.look.theme.secondary).font(BOLD).into()
}
