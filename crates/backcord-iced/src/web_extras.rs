//! What the plugins of `settings/pages/web_extras_page.rs` do in the window:
//! Share to a Browser's link buttons, and Page Preview's button and card
//! under a message's links, or its panel beside the chat. Hide My Eyes,
//! Share to a Browser's server and YouTube Ad Block work in the core
//! (`backcord_core::web_extras_*`), set by `web_extras_page::apply`.

use std::{cell::RefCell, collections::HashMap, sync::Arc};

use backcord_core::{
    backcord_discord::plugin_fetch,
    chat::ChatMessage,
    page_preview::{self, PagePreview},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Border, Element, Length, Padding, Point, Task,
    widget::{Column, Id, button, container, image::Handle, operation, row, scrollable, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls,
    ctx::Ctx,
    layout::Prefs,
    pictures::Icon,
    settings::web_extras_page::{self as plugins, WebExtras},
};

/// What Hide My Eyes' dialog says of the picture chosen, for the moment.
pub const EYES_SAID: &str = "~eyes_said";
/// The most links of a message with a Preview Page button, and the most
/// pages kept read while BACKCORD runs.
const LINKS: usize = 3;
const KEPT: usize = 40;
/// The widest a card is.
const WIDEST: f32 = 440.0;
/// What scrolls in the panel beside the chat.
const PAGE: &str = "page-beside";

#[derive(Clone, Debug)]
pub enum Event {
    /// Words to the clipboard.
    Copy(String),
    /// Share to a Browser: a new key, so the old link stops working.
    NewKey,
    /// Page Preview: a link's page read, or its card closed.
    Preview(String),
    /// A page read.
    PageCame(String, Result<Page, String>),
    /// Page Preview: a link's page in the panel beside the chat, or that
    /// panel closed when it's the page there.
    Beside(String),
    CloseBeside,
}

/// A page as its card shows it.
#[derive(Clone, Debug)]
pub struct Page {
    pub preview: PagePreview,
    pub picture: Option<Handle>,
}

/// A link's page, as it goes.
enum Shown {
    Reading,
    Read(Arc<Page>),
    Failed(String),
}

thread_local! {
    /// The pages asked for, by link: the window's, until BACKCORD closes or
    /// Preview Page is turned off.
    static PAGES: RefCell<HashMap<String, Shown>> = RefCell::new(HashMap::new());
    /// The page beside the chat, while its panel is open.
    static BESIDE: RefCell<Option<Beside>> = const { RefCell::new(None) };
}

/// Lets go of the pages read, as Preview Page is turned off.
pub fn let_go_of_pages() {
    PAGES.with_borrow_mut(HashMap::clear);
    BESIDE.set(None);
}

/// The page beside the chat: its link, the room it was opened in, and what
/// it lies over there.
struct Beside {
    link: String,
    room: Option<String>,
    under: Under,
}

/// What has the panel's place without it: the search, a thread or
/// conversation beside, the New Thread form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Under {
    search: Option<String>,
    thread: Option<String>,
    form: bool,
}

impl Under {
    pub(crate) fn of(app: &App) -> Self {
        let state = app.client.state();
        Self {
            search: crate::search::beside(app)
                .then(|| state.search_shown().map(|search| search.query.clone()))
                .flatten(),
            thread: state.aside.as_ref().map(|aside| aside.room.clone()),
            form: state.new_thread().is_some(),
        }
    }

    /// Whether something here wasn't there `before`: it was just opened.
    pub(crate) fn opened_since(&self, before: &Self) -> bool {
        (self.search.is_some() && self.search != before.search)
            || (self.thread.is_some() && self.thread != before.thread)
            || (self.form && !before.form)
    }
}

/// Whether Preview Page opens beside the chat.
pub fn beside_on(prefs: &Prefs) -> bool {
    plugins::is_on(prefs, WebExtras::PagePreview)
        && plugins::text_of(prefs, plugins::PAGE_BESIDE) == "on"
}

/// Whether a page shows beside the chat: in the room it was opened in.
pub fn beside(app: &App) -> bool {
    beside_on(&app.layout.prefs)
        && BESIDE.with_borrow(|open| {
            open.as_ref()
                .is_some_and(|open| open.room == app.client.state().selected)
        })
}

/// Closes the page beside the chat, if one is; it stays read.
pub fn close_beside() {
    BESIDE.set(None);
}

/// After each message: the page beside goes with its room, and gives its
/// place to a search or a thread opened since.
pub fn settle(app: &App) {
    if BESIDE.with_borrow(Option::is_none) {
        return;
    }
    let shows = beside(app);
    let now = Under::of(app);
    BESIDE.with_borrow_mut(|open| {
        if let Some(page) = open {
            if !shows || now.opened_since(&page.under) {
                *open = None;
            } else {
                page.under = now;
            }
        }
    });
}

/// Asks for `link`'s page, which it's said to be reading till it comes.
fn ask(link: String) -> Task<Message> {
    PAGES.with_borrow_mut(|pages| {
        if pages.len() >= KEPT {
            pages.retain(|_, shown| matches!(shown, Shown::Reading));
        }
        pages.insert(link.clone(), Shown::Reading);
    });
    Task::perform(read(link.clone()), move |came| {
        Message::WebExtras(Event::PageCame(link, came))
    })
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Copy(words) => iced::clipboard::write(words),
        Event::NewKey => {
            let prefs = &mut app.layout.prefs;
            prefs.mr2_text.insert(
                plugins::SHARE_KEY.to_owned(),
                backcord_core::browser_share::new_key(),
            );
            plugins::keep_text(app.client.root(), &app.layout.prefs);
            plugins::apply(&mut app.layout.prefs);
            app.sync()
        }
        Event::Preview(link) => {
            if !plugins::is_on(&app.layout.prefs, WebExtras::PagePreview) {
                return Task::none();
            }
            let asks = PAGES.with_borrow_mut(|pages| match pages.get(&link) {
                Some(Shown::Reading) => false,
                Some(_) => {
                    pages.remove(&link);
                    false
                }
                None => true,
            });
            if !asks {
                return Task::none();
            }
            ask(link)
        }
        Event::Beside(link) => {
            if !beside_on(&app.layout.prefs) {
                return Task::none();
            }
            let there = beside(app)
                && BESIDE.with_borrow(|open| open.as_ref().is_some_and(|open| open.link == link));
            if there {
                return update(app, Event::CloseBeside);
            }
            BESIDE.set(Some(Beside {
                link: link.clone(),
                room: app.client.state().selected.clone(),
                under: Under::of(app),
            }));
            // One read before is there at once; one that failed is asked
            // for again.
            let has = PAGES.with_borrow(|pages| {
                matches!(pages.get(&link), Some(Shown::Reading | Shown::Read(_)))
            });
            let read = if has { Task::none() } else { ask(link) };
            Task::batch([
                read,
                app.sync(),
                operation::snap_to(Id::new(PAGE), scrollable::RelativeOffset::START),
            ])
        }
        Event::CloseBeside => {
            close_beside();
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::PageCame(link, came) => {
            if !plugins::is_on(&app.layout.prefs, WebExtras::PagePreview) {
                return Task::none();
            }
            PAGES.with_borrow_mut(|pages| {
                // Its `Reading` entry is still there: none is let go while
                // it's read.
                let shown = match came {
                    Ok(page) => Shown::Read(Arc::new(page)),
                    Err(error) => Shown::Failed(error),
                };
                pages.insert(link, shown);
            });
            Task::none()
        }
    }
}

/// The address a link's page is read from: over HTTPS, as BACKCORD reads
/// nothing over plain HTTP.
pub fn address(link: &str) -> String {
    match link.strip_prefix("http://") {
        Some(rest) => format!("https://{rest}"),
        None => link.to_owned(),
    }
}

/// Reads `link`'s page, and its picture.
async fn read(link: String) -> Result<Page, String> {
    let address = address(&link);
    let bytes = plugin_fetch::get_up_to(address.clone(), page_preview::PAGE_BYTES).await?;
    let html = String::from_utf8_lossy(&bytes).into_owned();
    let preview = page_preview::read(&html, &address);
    let picture = match preview.picture.clone() {
        Some(picture) => {
            match plugin_fetch::get_up_to(picture, page_preview::PICTURE_BYTES).await {
                Ok(bytes) => tokio::task::spawn_blocking(move || page_preview::picture(&bytes))
                    .await
                    .ok()
                    .flatten()
                    .map(|(width, height, rgba)| {
                        crate::paint::straight_handle(width, height, rgba)
                    }),
                Err(_) => None,
            }
        }
        None => None,
    };
    Ok(Page { preview, picture })
}

/// The links of `message` whose page can be previewed: web links in its
/// words, and its HTML files.
pub fn links(message: &ChatMessage) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let words = message
        .body
        .split_whitespace()
        .map(|word| word.trim_matches(['<', '>', '(', ')', '[', ']', '"', '\'', ',']));
    for word in words {
        if page_preview::previewable(word) && !found.iter().any(|link| link == word) {
            found.push(word.to_owned());
        }
    }
    for attachment in &message.attachments {
        let name = attachment.name.to_ascii_lowercase();
        if (name.ends_with(".html") || name.ends_with(".htm"))
            && let Some(url) = &attachment.url
            && url.starts_with("https://")
        {
            found.push(url.to_string());
        }
    }
    found.truncate(LINKS);
    found
}

/// What Page Preview draws under `message`: a button for each link, or
/// its page's card. With pages beside the chat, the button stays.
pub fn under<'a>(ctx: Ctx<'a>, message: &'a ChatMessage) -> Vec<Element<'a, Message>> {
    if !plugins::is_on(&ctx.layout.prefs, WebExtras::PagePreview)
        || message.deleted
        || message.notice.is_some()
    {
        return Vec::new();
    }
    let theme = ctx.look.theme;
    let beside = beside_on(&ctx.layout.prefs);
    PAGES.with_borrow(|pages| {
        links(message)
            .into_iter()
            .map(|link| match pages.get(&link).filter(|_| !beside) {
                None => {
                    let host = page_preview::host(&link).unwrap_or_default().to_owned();
                    let words = t(format!("Preview Page: {host}"));
                    button(
                        row![
                            ctx.look.glyph(Icon::Link, 14, theme.link),
                            text(words.clone()).size(13)
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    )
                    .padding(0)
                    .on_press(Message::WebExtras(if beside {
                        Event::Beside(link)
                    } else {
                        Event::Preview(link)
                    }))
                    .style(controls::ink_style(theme.link, theme.text))
                    .by_keys(words, theme.text)
                }
                Some(Shown::Reading) => text(tr("Reading the page…"))
                    .size(13)
                    .color(theme.muted)
                    .into(),
                Some(Shown::Failed(error)) => row![
                    text(t(format!(
                        "The page couldn't be read: {}",
                        t(error.clone())
                    )))
                    .size(13)
                    .color(theme.muted),
                    close(ctx, link),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
                Some(Shown::Read(page)) => card(ctx, link, page),
            })
            .collect()
    })
}

fn close<'a>(ctx: Ctx<'a>, link: String) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    button(text(tr("Close")).size(12))
        .padding(0)
        .on_press(Message::WebExtras(Event::Preview(link)))
        .style(controls::ink_style(theme.link, theme.text))
        .by_keys(tr("Close"), theme.text)
}

/// A page's card: its site, title, picture, description and the first of
/// its paragraphs.
fn card<'a>(ctx: Ctx<'a>, link: String, page: &Page) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let head = row![
        text(page.preview.site.clone())
            .size(12)
            .color(theme.muted)
            .width(Length::Fill)
            .wrapping(text::Wrapping::WordOrGlyph),
        close(ctx, link.clone()),
    ]
    .align_y(Alignment::Center);
    let lines = Column::new().spacing(6).push(head).extend(told(
        ctx,
        &link,
        page,
        page.preview.in_card().collect(),
    ));
    container(lines)
        .padding(10)
        .max_width(WIDEST)
        .style(move |_| container::Style {
            background: Some(theme.raised.into()),
            border: Border {
                color: theme.link,
                width: 0.0,
                radius: 6.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

/// The panel beside the chat, while a page is there ([`beside`]): over it
/// the link's own site, whatever the page calls itself, and what it says,
/// longer than a card's.
pub fn beside_view<'a>(ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let link = BESIDE.with_borrow(|open| open.as_ref().map(|open| open.link.clone()))?;
    let page = PAGES.with_borrow(|pages| match pages.get(&link) {
        Some(Shown::Read(page)) => Some(Ok(page.clone())),
        Some(Shown::Failed(error)) => Some(Err(error.clone())),
        Some(Shown::Reading) | None => None,
    });
    let site = page_preview::host(&link).unwrap_or_default().to_owned();
    let head = row![
        ctx.look.glyph(Icon::Globe, 18, theme.muted),
        container(
            crate::elide::elide(site)
                .size(16)
                .font(crate::fonts::BOLD)
                .color(theme.text)
        )
        .width(Length::Fill),
        ctx.look
            .icon_button(
                Icon::Link,
                tr("Open Link"),
                Message::Link(link.clone(), Point::ORIGIN),
            )
            .below(),
        ctx.look
            .icon_button(Icon::X, tr("Close"), Message::WebExtras(Event::CloseBeside),)
            .below(),
    ];
    let small = |words: String| -> Element<'a, Message> {
        text(words)
            .size(14)
            .color(theme.muted)
            .wrapping(text::Wrapping::WordOrGlyph)
            .into()
    };
    let lines = match page {
        None => vec![small(tr("Reading the page…").to_owned())],
        Some(Err(error)) => vec![small(t(format!("The page couldn't be read: {}", t(error))))],
        Some(Ok(page)) => told(ctx, &link, &page, page.preview.paragraphs.clone()),
    };
    let lines = Column::with_children(lines)
        .spacing(10)
        .width(Length::Fill)
        .padding(Padding::new(16.0));
    let body = Column::new()
        .push(crate::thread::panel_head(ctx, head))
        .push(
            crate::widgets::scroll_view(lines)
                .id(Id::new(PAGE))
                .width(Length::Fill)
                .height(Length::Fill),
        );
    Some(crate::thread::panel(ctx, body.into()))
}

/// What a page says: its title, picture, description and `paragraphs`.
fn told<'a>(
    ctx: Ctx<'a>,
    link: &str,
    page: &Page,
    paragraphs: Vec<String>,
) -> Vec<Element<'a, Message>> {
    let theme = ctx.look.theme;
    let preview = &page.preview;
    let mut lines: Vec<Element<'a, Message>> = Vec::new();
    let title = if preview.title.is_empty() {
        link.to_owned()
    } else {
        preview.title.clone()
    };
    // The page words its own title: it asks before it opens.
    let leads = backcord_core::links::labelled(&title, link);
    lines.push(
        button(
            text(title.clone())
                .size(15)
                .font(iced::Font {
                    weight: iced::font::Weight::Bold,
                    ..iced::Font::DEFAULT
                })
                .wrapping(text::Wrapping::WordOrGlyph),
        )
        .padding(0)
        .on_press(Message::Link(leads, Point::ORIGIN))
        .style(controls::ink_style(theme.link, theme.text))
        .by_keys(title, theme.text),
    );
    if let Some(picture) = &page.picture {
        lines.push(
            iced::widget::image(picture.clone())
                .width(Length::Shrink)
                .into(),
        );
    }
    if !preview.description.is_empty() {
        lines.push(
            text(preview.description.clone())
                .size(13)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph)
                .into(),
        );
    }
    if preview.description.is_empty() && paragraphs.is_empty() {
        lines.push(
            text(tr(
                "The page has no words to show: it may be made by its scripts.",
            ))
            .size(13)
            .color(theme.muted)
            .into(),
        );
    }
    for paragraph in paragraphs {
        lines.push(
            text(paragraph)
                .size(13)
                .color(theme.secondary)
                .wrapping(text::Wrapping::WordOrGlyph)
                .into(),
        );
    }
    lines
}

/// Puts a page in as read, for the tests.
#[cfg(test)]
pub fn set_read(link: &str, preview: PagePreview) {
    PAGES.with_borrow_mut(|pages| {
        pages.insert(
            link.to_owned(),
            Shown::Read(Arc::new(Page {
                preview,
                picture: None,
            })),
        );
    });
}

/// Whether `link`'s page is being read, for the tests.
#[cfg(test)]
pub fn reading(link: &str) -> bool {
    PAGES.with_borrow(|pages| matches!(pages.get(link), Some(Shown::Reading)))
}
