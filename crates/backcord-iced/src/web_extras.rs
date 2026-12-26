//! What the plugins of `settings/pages/web_extras_page.rs` do in the window:
//! Share to a Browser's link buttons, and Page Preview's button and card
//! under a message's links. Hide My Eyes, Share to a Browser's server and
//! YouTube Ad Block work in the core (`backcord_core::web_extras_*`), set by
//! `web_extras_page::apply`.

use std::{cell::RefCell, collections::HashMap, sync::Arc};

use backcord_core::{
    backcord_discord::plugin_fetch,
    chat::ChatMessage,
    page_preview::{self, PagePreview},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Border, Element, Length, Point, Task,
    widget::{button, column, container, image::Handle, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls,
    ctx::Ctx,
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
}

/// Lets go of the pages read, as Preview Page is turned off.
pub fn let_go_of_pages() {
    PAGES.with_borrow_mut(HashMap::clear);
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
            let ask = PAGES.with_borrow_mut(|pages| {
                match pages.get(&link) {
                    Some(Shown::Reading) => return false,
                    Some(_) => {
                        pages.remove(&link);
                        return false;
                    }
                    None => {}
                }
                if pages.len() >= KEPT {
                    pages.retain(|_, shown| matches!(shown, Shown::Reading));
                }
                pages.insert(link.clone(), Shown::Reading);
                true
            });
            if !ask {
                return Task::none();
            }
            Task::perform(read(link.clone()), move |came| {
                Message::WebExtras(Event::PageCame(link, came))
            })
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
/// its page's card.
pub fn under<'a>(ctx: Ctx<'a>, message: &'a ChatMessage) -> Vec<Element<'a, Message>> {
    if !plugins::is_on(&ctx.layout.prefs, WebExtras::PagePreview)
        || message.deleted
        || message.notice.is_some()
    {
        return Vec::new();
    }
    let theme = ctx.look.theme;
    PAGES.with_borrow(|pages| {
        links(message)
            .into_iter()
            .map(|link| match pages.get(&link) {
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
                    .on_press(Message::WebExtras(Event::Preview(link)))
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

/// A page's card: its site, title, picture, description and paragraphs.
fn card<'a>(ctx: Ctx<'a>, link: String, page: &Page) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let preview = &page.preview;
    let mut lines = column![].spacing(6);
    lines = lines.push(
        row![
            text(preview.site.clone())
                .size(12)
                .color(theme.muted)
                .width(Length::Fill)
                .wrapping(text::Wrapping::WordOrGlyph),
            close(ctx, link.clone()),
        ]
        .align_y(Alignment::Center),
    );
    let title = if preview.title.is_empty() {
        link.clone()
    } else {
        preview.title.clone()
    };
    // The page words its own title: it asks before it opens.
    let leads = backcord_core::links::labelled(&title, &link);
    lines = lines.push(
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
        lines = lines.push(iced::widget::image(picture.clone()).width(Length::Shrink));
    }
    if !preview.description.is_empty() {
        lines = lines.push(
            text(preview.description.clone())
                .size(13)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph),
        );
    }
    for paragraph in &preview.paragraphs {
        lines = lines.push(
            text(paragraph.clone())
                .size(13)
                .color(theme.secondary)
                .wrapping(text::Wrapping::WordOrGlyph),
        );
    }
    if preview.description.is_empty() && preview.paragraphs.is_empty() {
        lines = lines.push(
            text(tr(
                "The page has no words to show: it may be made by its scripts.",
            ))
            .size(13)
            .color(theme.muted),
        );
    }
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
