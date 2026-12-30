//! Channel Gallery, in Plugins: the pictures and videos of the channel or
//! DM open, from its messages loaded, as a grid over the window; a click
//! shows one in the viewer. Scrolling the chat up loads older ones.

use iced::{
    Element, Length, Size, Task,
    widget::{button, column, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    media::{Fit, Shot},
};

/// A tile's side, and how many a row holds at most.
const TILE: f32 = 128.0;
const ACROSS: usize = 5;

#[derive(Clone, Debug)]
pub enum Event {
    Open,
    Close,
    /// A tile: the viewer opens on its message's picture; a video's tile
    /// jumps to its message, where it plays.
    Show(String, usize),
}

impl App {
    pub fn gallery_event(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Open => {
                self.gallery_open = true;
                Task::none()
            }
            Event::Close => {
                self.gallery_open = false;
                Task::none()
            }
            Event::Show(item, index) => {
                self.gallery_open = false;
                let video = self
                    .client
                    .state()
                    .message(&item)
                    .and_then(|message| message.attachments.get(index))
                    .is_some_and(|attachment| !attachment.image);
                if video {
                    // The viewer shows only pictures: a video plays in its
                    // message, which the timeline brings into view.
                    self.client
                        .dispatch(backcord_core::application::Action::Jump(item));
                    return self.sync();
                }
                self.image_event(crate::image_viewer::Event::Open(item, index))
            }
        }
    }
}

/// The gallery, while it's open.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    if !app.gallery_open {
        return None;
    }
    let ctx = app.ctx();
    let theme = ctx.look.theme;
    let state = ctx.state;
    let mut shown = Vec::new();
    for message in state.messages.iter().rev() {
        for (index, attachment) in message.attachments.iter().enumerate() {
            if (attachment.image || attachment.video)
                && message.opens_pictures()
                && !attachment.spoiler
                && !crate::message::attachments::covered(ctx, message, index)
            {
                shown.push((
                    message.item.clone(),
                    index,
                    attachment.preview.as_ref(),
                    attachment.name.as_str(),
                ));
            }
        }
    }
    let head = ctx.look.dialog_head(
        backcord_iced_kit::i18n::tr("Gallery"),
        Message::Gallery(Event::Close),
    );
    let width = ((TILE + 6.0) * ACROSS as f32 + 40.0).min(ctx.look.window.width - 48.0);
    let across = (((width - 40.0) / (TILE + 6.0)) as usize).clamp(1, ACROSS);
    let mut grid = column![].spacing(6);
    for chunk in shown.chunks(across) {
        let mut line = row![].spacing(6);
        for (item, index, preview, name) in chunk {
            let tile = ctx.shot(
                Shot::new(*preview, Size::new(TILE, TILE))
                    .fit(Fit::Cover)
                    .radius(6.0),
            );
            line = line.push(
                button(tile)
                    .padding(0)
                    .style(|_, _| iced::widget::button::Style::default())
                    .on_press(Message::Gallery(Event::Show(item.clone(), *index)))
                    .by_keys(*name, theme.text),
            );
        }
        grid = grid.push(line);
    }
    let body: Element<'_, Message> = if shown.is_empty() {
        text(backcord_iced_kit::i18n::tr(
            "No pictures or videos in the messages loaded. Scroll the chat up to load older ones.",
        ))
        .size(14)
        .color(theme.muted)
        .into()
    } else {
        crate::widgets::scroll_view(grid)
            .height(Length::Fixed(440.0))
            .into()
    };
    Some(crate::dialog::dialog(
        theme,
        column![head, body].spacing(12).padding(20).into(),
        width,
        Message::Gallery(Event::Close),
    ))
}
