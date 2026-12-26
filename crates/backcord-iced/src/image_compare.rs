//! Image Compare (settings/pages/inspect_tools_page.rs): two pictures of the
//! chat, one over the other, with a slider between them. A picture's menu
//! picks the first, then compares another with it; each shows as the chat
//! has it until its own file comes, asked of its address with nothing of
//! the account.

use std::sync::Arc;

use backcord_core::chat::Picture;
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    ContentFit, Element, Length, Rectangle, Size, Task,
    widget::{Space, container, image, row, slider, text},
};

use crate::app::{App, Message};
use crate::controls::{Kind, action};
use crate::ctx::Ctx;
use crate::inspect_tools::Event;
use crate::menus::{MenuAct, MenuRow};
use crate::settings::inspect_tools_page::InspectTools;
use crate::widgets::press::{Role, press};

/// The slider's end: the split is counted in thousandths.
pub const WHOLE: u32 = 1000;
/// The largest file asked for, and the longest side decoded.
const LIMIT: usize = 24 * 1024 * 1024;
const SIDE: u32 = 4096;
/// The dialog's most room for the pictures.
const MOST: Size = Size::new(900.0, 620.0);

/// One of the two pictures: whose it is, its name, and its pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    pub item: String,
    pub index: usize,
    pub name: String,
    pub picture: Arc<Picture>,
}

/// What's picked and shown.
#[derive(Debug)]
pub struct Compare {
    pub first: Option<Shot>,
    /// The picture compared with the first: the dialog is open while it's
    /// there.
    pub second: Option<Shot>,
    /// Where the slider is, out of [WHOLE]: the first picture's share.
    pub split: u32,
}

impl Default for Compare {
    fn default() -> Self {
        Compare {
            first: None,
            second: None,
            split: WHOLE / 2,
        }
    }
}

/// Whether the dialog is open.
pub fn open(compare: &Compare) -> bool {
    compare.first.is_some() && compare.second.is_some()
}

/// Its rows in a picture's menu, with the plug-in on.
pub fn rows(app: &App, rows: &mut Vec<MenuRow>, item: &str, index: usize, video: bool) {
    if video || !crate::inspect_tools::on(&app.layout.prefs, InspectTools::ImageCompare) {
        return;
    }
    let picked = app.inspect_tools.compare.first.as_ref();
    if picked.is_some_and(|first| first.item != item || first.index != index) {
        rows.push(
            MenuRow::new(
                MenuAct::ImageCompareWith,
                tr("Compare with Picked Picture"),
                crate::pictures::Icon::Image,
            )
            .key(index.to_string()),
        );
    }
    rows.push(
        MenuRow::new(
            MenuAct::ImageComparePick,
            tr("Pick to Compare"),
            crate::pictures::Icon::Image,
        )
        .key(index.to_string()),
    );
}

/// The picture of a message as the chat has it, and its file's address.
fn shot(app: &App, item: &str, index: usize) -> Option<(Shot, Option<String>)> {
    let state = app.client.state();
    let attachment = state.message(item)?.attachments.get(index)?;
    // The viewer's own, if it's open on this picture, else the chat's.
    let viewed = state
        .viewer
        .as_ref()
        .filter(|viewer| viewer.item == item)
        .and_then(|viewer| viewer.pictures.get(&index))
        .and_then(|loaded| loaded.as_ref()?.as_ref().ok());
    let picture = viewed.or(attachment.preview.as_ref())?.clone();
    let link = attachment
        .url
        .as_deref()
        .filter(|link| link.starts_with("https://"))
        .map(str::to_owned);
    Some((
        Shot {
            item: item.to_owned(),
            index,
            name: attachment.name.clone(),
            picture,
        },
        link,
    ))
}

/// The picture's own file, asked for and decoded off the window's thread.
fn fetch(shot: &Shot, link: Option<String>) -> Task<Message> {
    let Some(link) = link else {
        return Task::none();
    };
    let (item, index) = (shot.item.clone(), shot.index);
    Task::perform(
        async move {
            let bytes = backcord_core::backcord_discord::file_fetch::get(link, LIMIT).await?;
            tokio::task::spawn_blocking(move || {
                backcord_core::chat::decode_picture(&bytes, SIDE, SIDE)
                    .filter(|picture| picture.animation.is_none())
                    .map(Arc::new)
            })
            .await
            .ok()
            .flatten()
            .ok_or_else(|| "The picture couldn't be read.".to_owned())
        },
        move |came| Message::InspectTools(Event::CompareCame(item.clone(), index, came)),
    )
}

/// Pick to Compare: the first picture.
pub fn pick(app: &mut App, item: &str, index: usize) -> Task<Message> {
    let Some((shot, link)) = shot(app, item, index) else {
        return Task::none();
    };
    let task = fetch(&shot, link);
    app.client
        .dispatch(backcord_core::application::Action::Notice(t(format!(
            "{} picked: choose Compare with Picked Picture on another.",
            shot.name
        ))));
    app.inspect_tools.compare = Compare {
        first: Some(shot),
        ..Compare::default()
    };
    task
}

/// Compare with Picked Picture: the second, and the dialog opens.
pub fn with(app: &mut App, item: &str, index: usize) -> Task<Message> {
    if app.inspect_tools.compare.first.is_none() {
        return Task::none();
    }
    let Some((shot, link)) = shot(app, item, index) else {
        return Task::none();
    };
    let task = fetch(&shot, link);
    let compare = &mut app.inspect_tools.compare;
    compare.second = Some(shot);
    compare.split = WHOLE / 2;
    task
}

/// A picture's own file came: shown in place of the chat's, if it's still
/// picked. It's looked for on both sides, since Swap may have moved it
/// while it was on its way.
pub fn came(app: &mut App, item: &str, index: usize, came: Result<Arc<Picture>, String>) {
    let compare = &mut app.inspect_tools.compare;
    let shot = [compare.first.as_mut(), compare.second.as_mut()]
        .into_iter()
        .flatten()
        .find(|shot| shot.item == item && shot.index == index);
    if let (Some(shot), Ok(picture)) = (shot, came)
        && picture.width > 0
        && picture.height > 0
    {
        shot.picture = picture;
    }
}

/// The slider moved.
pub fn split(app: &mut App, split: u32) {
    app.inspect_tools.compare.split = split.min(WHOLE);
}

/// Swap: the two change sides.
pub fn swap(app: &mut App) {
    let compare = &mut app.inspect_tools.compare;
    std::mem::swap(&mut compare.first, &mut compare.second);
}

/// Closed: the first stays picked, for another to compare with.
pub fn close(app: &mut App) {
    app.inspect_tools.compare.second = None;
}

/// The box both pictures are drawn in: the first one's shape, within the
/// window and [MOST].
pub fn room(first: &Picture, window: Size) -> Size {
    let most = Size::new(
        MOST.width.min(window.width - 120.0).max(160.0),
        MOST.height.min(window.height - 280.0).max(120.0),
    );
    let (width, height) = (first.width.max(1) as f32, first.height.max(1) as f32);
    let scale = (most.width / width).min(most.height / height);
    Size::new((width * scale).round(), (height * scale).round())
}

/// Where the arrows take the split, back and on: none past its ends.
fn split_steps(split: u32) -> (Option<u32>, Option<u32>) {
    const STEP: u32 = WHOLE / 20;
    (
        (split > 0).then(|| split.saturating_sub(STEP)),
        (split < WHOLE).then(|| (split + STEP).min(WHOLE)),
    )
}

/// The part of a picture left of the split, or right of it, as pixels of
/// its own, and how wide it draws in a box that wide.
pub fn part(picture: &Picture, split: u32, right: bool, width: f32) -> (Rectangle<u32>, f32) {
    let share = split.min(WHOLE) as f32 / WHOLE as f32;
    let at = (picture.width as f32 * share).round() as u32;
    let across = (width * share).round();
    if right {
        (
            Rectangle {
                x: at,
                y: 0,
                width: picture.width - at,
                height: picture.height,
            },
            width - across,
        )
    } else {
        (
            Rectangle {
                x: 0,
                y: 0,
                width: at,
                height: picture.height,
            },
            across,
        )
    }
}

/// The dialog, over everything.
pub fn view<'a>(compare: &'a Compare, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let (first, second) = (compare.first.as_ref()?, compare.second.as_ref()?);
    let theme = ctx.look.theme;
    let room = room(&first.picture, ctx.look.window);
    let side = |shot: &Shot, right: bool| -> Option<Element<'a, Message>> {
        let (region, across) = part(&shot.picture, compare.split, right, room.width);
        // The renderer draws a cropped picture whole, moved so the part
        // asked for lands in its box: drawn as a stack's upper layer, which
        // a clipping stack cuts to its own box, the rest is cut off.
        (region.width > 0 && across >= 1.0).then(|| {
            // One handle kept for each picture: a new one each view would
            // be uploaded whole again at every step of the slider.
            let handle = ctx
                .pictures
                .previews
                .borrow_mut()
                .get(&shot.picture, crate::pictures::shared);
            iced::widget::stack![
                Space::new().width(across).height(room.height),
                image(handle)
                    .crop(region)
                    .content_fit(ContentFit::Fill)
                    .width(across)
                    .height(room.height),
            ]
            .width(across)
            .height(room.height)
            .clip(true)
            .into()
        })
    };
    let mut pictures = row![].height(room.height);
    if let Some(left) = side(first, false) {
        pictures = pictures.push(left);
    }
    if let Some(right) = side(second, true) {
        pictures = pictures.push(right);
    }
    // The line between them, over the pictures at the split.
    let share = compare.split.min(WHOLE) as f32 / WHOLE as f32;
    let accent = theme.accent;
    let line = row![
        Space::new().width((room.width * share - 1.0).max(0.0)),
        container(Space::new().width(2).height(room.height))
            .style(move |_| container::Style::default().background(accent)),
    ];
    let names = row![
        text(first.name.clone()).size(13).color(theme.secondary),
        Space::new().width(Length::Fill),
        text(second.name.clone()).size(13).color(theme.secondary),
    ]
    .width(room.width);
    let bar = slider(0..=WHOLE, compare.split, |split| {
        Message::InspectTools(Event::CompareSplit(split))
    })
    .width(room.width);
    // The arrows move it by a twentieth.
    let (less, more) = split_steps(compare.split);
    let split = |to| Message::InspectTools(Event::CompareSplit(to));
    let bar = press(
        format!(
            "{}, {}%",
            tr("Image Compare"),
            compare.split.min(WHOLE) / 10
        ),
        Role::Slider,
        theme.text,
        None,
    )
    .choices(less.map(split), more.map(split))
    .round(4.0, 2.0)
    .wrap(bar);
    let body: Vec<Element<'a, Message>> = vec![
        ctx.look.dialog_head(
            tr("Image Compare"),
            Message::InspectTools(Event::CompareClose),
        ),
        container(iced::widget::stack![pictures, line])
            .width(room.width)
            .height(room.height)
            .into(),
        bar,
        names.into(),
        crate::form::buttons([
            action(
                theme,
                tr("Swap"),
                Kind::Plain,
                Some(Message::InspectTools(Event::CompareSwap)),
            )
            .into(),
            action(
                theme,
                tr("Close"),
                Kind::Primary,
                Some(Message::InspectTools(Event::CompareClose)),
            )
            .into(),
        ]),
    ];
    Some(ctx.look.framed(
        body,
        room.width + 40.0,
        Message::InspectTools(Event::CompareClose),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrows_move_the_split_up_to_its_ends() {
        assert_eq!(split_steps(500), (Some(450), Some(550)));
        assert_eq!(split_steps(0), (None, Some(50)));
        assert_eq!(split_steps(20).0, Some(0));
        assert_eq!(split_steps(WHOLE), (Some(950), None));
    }

    #[test]
    fn the_box_keeps_the_first_pictures_shape() {
        let wide = Picture {
            width: 2000,
            height: 1000,
            ..Default::default()
        };
        assert_eq!(
            room(&wide, Size::new(1280.0, 800.0)),
            Size::new(900.0, 450.0)
        );
        let tall = Picture {
            width: 500,
            height: 1000,
            ..Default::default()
        };
        assert_eq!(
            room(&tall, Size::new(1280.0, 800.0)),
            Size::new(260.0, 520.0)
        );
    }

    #[test]
    fn the_split_cuts_each_picture_at_its_own_width() {
        let picture = Picture {
            width: 200,
            height: 100,
            ..Default::default()
        };
        let (left, across) = part(&picture, 250, false, 400.0);
        assert_eq!((left.x, left.width, across), (0, 50, 100.0));
        let (right, across) = part(&picture, 250, true, 400.0);
        assert_eq!((right.x, right.width, across), (50, 150, 300.0));
        assert_eq!(part(&picture, 0, false, 400.0).0.width, 0);
        assert_eq!(part(&picture, WHOLE, true, 400.0).0.width, 0);
    }
}
