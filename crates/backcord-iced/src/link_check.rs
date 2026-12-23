//! Link Check, in Plugins: a message's menu offers Check Links, which
//! follows its links (`backcord_discord::link_check`) and shows in a
//! dialog where each really goes. Escape or a click outside closes it.

use backcord_core::backcord_discord::link_check::{Report, links, trace};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element, Length, Task,
    widget::{column, text},
};

use crate::{
    app::{App, Message},
    ctx::Ctx,
};

const WIDTH: f32 = 560.0;

/// The dialog while it's open: each link and, once checked, its report.
#[derive(Debug, Default)]
pub struct Shown {
    /// The message checked, which a report must be of to show.
    item: String,
    pub links: Vec<(String, Option<Report>)>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Check Links on the message `item`.
    Open(String),
    /// A link checked: its message, its place among the message's links,
    /// and where it went.
    Done(String, usize, Report),
    Close,
}

fn message(event: Event) -> Message {
    Message::LinkCheck(event)
}

/// Whether the message's menu offers Check Links.
pub fn offered(content: &str) -> bool {
    backcord_core::extras::link_check() && !links(content).is_empty()
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Open(item) => {
            let found = app
                .client
                .state()
                .message(&item)
                .map(|message| links(&message.body))
                .unwrap_or_default();
            if found.is_empty() {
                return Task::none();
            }
            let tasks = found
                .iter()
                .cloned()
                .enumerate()
                .map(|(at, link)| {
                    let item = item.clone();
                    Task::perform(async move { trace(&link).await }, move |report| {
                        message(Event::Done(item, at, report))
                    })
                })
                .collect::<Vec<_>>();
            app.link_check = Some(Shown {
                item,
                links: found.into_iter().map(|link| (link, None)).collect(),
            });
            Task::batch(tasks)
        }
        Event::Done(item, at, report) => {
            // Another message's, checked before this dialog opened, isn't
            // this one's.
            if let Some(shown) = &mut app.link_check
                && shown.item == item
                && let Some((_, slot)) = shown.links.get_mut(at)
            {
                *slot = Some(report);
            }
            Task::none()
        }
        Event::Close => {
            app.link_check = None;
            Task::none()
        }
    }
}

/// The dialog, over everything.
pub fn view<'a>(shown: Option<&'a Shown>, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = shown?;
    let theme = ctx.look.theme;
    let mut body: Vec<Element<'a, Message>> = vec![
        ctx.look
            .dialog_head(tr("Check Links"), message(Event::Close)),
    ];
    for (link, report) in &shown.links {
        let mut block = column![
            text(link.as_str())
                .size(14)
                .color(theme.text)
                .wrapping(text::Wrapping::Glyph)
        ]
        .spacing(4);
        match report {
            None => block = block.push(text(tr("Checking…")).size(12).color(theme.muted)),
            Some(report) => {
                for (step, hop) in report.hops.iter().enumerate().skip(1) {
                    let status = hop
                        .status
                        .map_or_else(String::new, |code| format!(" ({code})"));
                    block = block.push(
                        text(format!("{}→ {}{status}", "  ".repeat(step.min(6)), hop.url))
                            .size(12)
                            .color(theme.secondary)
                            .wrapping(text::Wrapping::Glyph),
                    );
                }
                if let Some(last) = report.hops.last() {
                    let host = last
                        .url
                        .split("://")
                        .nth(1)
                        .and_then(|rest| rest.split(['/', '?', '#']).next())
                        .unwrap_or_default();
                    block = block.push(
                        text(t(format!("Ends at: {host}")))
                            .size(13)
                            .color(theme.text),
                    );
                }
                for scam in &report.scams {
                    block = block.push(
                        text(t(format!("Listed as a scam: {scam}")))
                            .size(13)
                            .color(theme.danger_text),
                    );
                }
                for warning in &report.warnings {
                    block = block.push(text(tr(warning)).size(12).color(theme.danger_text));
                }
                if let Some(why) = report.failed {
                    block = block.push(text(tr(why)).size(12).color(theme.muted));
                } else if report.scams.is_empty() && report.warnings.is_empty() {
                    block = block.push(
                        text(tr("Nothing suspicious found."))
                            .size(12)
                            .color(theme.muted),
                    );
                }
            }
        }
        body.push(block.width(Length::Fill).into());
    }
    body.push(
        text(tr("The links are followed without opening them; the sites see the check (through Security's proxy, if you set one)."))
            .size(12)
            .color(theme.muted)
            .into(),
    );
    Some(ctx.look.framed(body, WIDTH, message(Event::Close)))
}
