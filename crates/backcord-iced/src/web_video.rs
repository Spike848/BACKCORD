//! A YouTube, TikTok or Instagram video playing in its message's card, as
//! Discord's client plays it: the card's picture gives way to the site's
//! own player (`backcord_core::web_video`), in the desktop's web view
//! (`Desktop::open_web_video`, WebView2 on Windows), a window of its own
//! over BACKCORD's that follows the picture's place. Where the desktop has
//! no web view, or Settings > Extra Features turns it off, the video's page
//! opens in the browser as before.
//!
//! One plays at a time. The window works out where its picture is as it
//! hears each event and frame ([`Host`], from the [`Spot`] drawn in its
//! place), hides it while the picture is out of view or something opens
//! over the window's content, and lets it go when another plays, the room
//! changes, the message goes or the window is minimized.

use std::cell::Cell;

use backcord_core::web_video::WebVideo;
use iced::{
    Border, Color, Element, Length, Rectangle, Size, Task, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree},
    },
};

use crate::{
    app::{App, Message},
    desktop::{self, WebPage, WebPlace},
};

/// The video playing in its card: its room, its message, and the card's
/// picture it plays over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Playing {
    pub room: String,
    pub item: String,
    pub index: usize,
    pub video: WebVideo,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A card's play button: its message's item and the picture's index.
    Play(String, usize),
    /// The web view opened, or couldn't, when the page opens in the browser.
    Opened(bool),
    /// Whether the window is minimized, as asked when it moved or resized.
    Minimized(Option<bool>),
}

/// Play videos in messages (Settings > Extra Features), on unless turned off.
pub fn enabled(prefs: &crate::layout::Prefs) -> bool {
    prefs.web_videos.unwrap_or(true)
}

#[cfg(test)]
thread_local! {
    /// Tests stand in for a desktop with a web view.
    pub static TEST_WEB_VIEW: Cell<bool> = const { Cell::new(false) };
}

/// The desktop shows web pages in the window.
fn supported() -> bool {
    #[cfg(test)]
    if TEST_WEB_VIEW.get() {
        return true;
    }
    desktop::desktop().web_videos()
}

/// Whether a card's video at `page` plays in its card here rather than
/// opening in the browser.
pub fn plays_here(ctx: crate::ctx::Ctx<'_>, page: &str) -> bool {
    enabled(&ctx.layout.prefs) && supported() && WebVideo::of(page).is_some()
}

/// The video at the card's picture `index` of `message`, as its card's
/// link and the message's own links give it.
fn video_of(message: &backcord_core::chat::ChatMessage, index: usize) -> Option<WebVideo> {
    let backcord_core::chat::Placement::Embed(place) = message.attachments.get(index)?.placement
    else {
        return None;
    };
    let embed = message.embeds.get(place).filter(|embed| embed.video)?;
    WebVideo::in_message(&embed.url, &message.body)
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Play(item, index) => play(app, item, index),
        // Placed while it was being made, it's placed again now.
        Event::Opened(true) => {
            PLACED.set(None);
            Task::none()
        }
        Event::Opened(false) => {
            // No web view after all: the page, as without one.
            if let Some(playing) = app.playback.web.take() {
                tracing::warn!("the web view for a video did not open");
                crate::browser::open(&playing.video.page());
            }
            forget();
            Task::none()
        }
        Event::Minimized(Some(true)) => {
            close(app);
            Task::none()
        }
        Event::Minimized(_) => Task::none(),
    }
}

fn play(app: &mut App, item: String, index: usize) -> Task<Message> {
    let state = app.client.state();
    let Some(message) = state.message(&item) else {
        return Task::none();
    };
    let Some(video) = video_of(message, index) else {
        return Task::none();
    };
    // The open room's timeline shows it, or its thread beside.
    let room = state.selected.clone().unwrap_or_default();
    if !enabled(&app.layout.prefs) || !supported() {
        crate::browser::open(&video.page());
        return Task::none();
    }
    // One plays at a time: a message's own video pauses.
    if state.video.as_ref().is_some_and(|video| video.playing) {
        app.client
            .dispatch(backcord_core::application::Action::Video(
                backcord_core::chat::VideoCommand::Pause,
            ));
    }
    close(app);
    let page = WebPage {
        html: video.frame_page(),
        folder: app.client.root().join("cache").join("webview"),
        open: crate::browser::open,
    };
    app.playback.web = Some(Playing {
        room,
        item,
        index,
        video,
    });
    let Some(window) = app.shell.window else {
        return Task::none();
    };
    iced::window::run(window, move |window| {
        desktop::desktop().open_web_video(window, page)
    })
    .map(|opened| Message::WebVideo(Event::Opened(opened)))
}

/// Lets the video playing go, and its web view.
pub fn close(app: &mut App) {
    if app.playback.web.take().is_some() {
        desktop::desktop().close_web_video();
        forget();
    }
}

/// Lets the video go once it no longer shows where it played: its room
/// left, its message gone, or Settings turned it off.
pub fn follow(app: &mut App) {
    let Some(playing) = &app.playback.web else {
        return;
    };
    let state = app.client.state();
    let gone = state.selected.as_deref() != Some(playing.room.as_str())
        || state.message(&playing.item).is_none()
        || !enabled(&app.layout.prefs);
    if gone {
        close(app);
    }
}

/// After the window moved or resized: whether it's minimized, which lets
/// the video go.
pub fn placed(app: &App) -> Task<Message> {
    match (app.playback.web.is_some(), app.shell.window) {
        (true, Some(window)) => iced::window::is_minimized(window)
            .map(|minimized| Message::WebVideo(Event::Minimized(minimized))),
        _ => Task::none(),
    }
}

thread_local! {
    /// Where the [`Spot`] was last found, in the window's units: its whole
    /// bounds and the part of them in view.
    static SEEN: Cell<Option<(Rectangle, Rectangle)>> = const { Cell::new(None) };
    /// Where the web view was last put, as told to the desktop: none
    /// while it's hidden.
    static PLACED: Cell<Option<WebPlace>> = const { Cell::new(None) };
}

/// The web view is gone: the next one is placed afresh.
fn forget() {
    PLACED.set(None);
    SEEN.set(None);
}

/// Where the web view goes for the spot `seen` (its bounds and the part
/// in view, in the window's units), in the window's pixels at `scale`:
/// none, hiding it, while it's out of view or `covered`.
pub fn placement(
    seen: Option<(Rectangle, Rectangle)>,
    covered: bool,
    scale: f32,
) -> Option<WebPlace> {
    let (bounds, visible) = seen.filter(|_| !covered)?;
    let pixel = |value: f32| (value * scale).round() as i32;
    let (x, y) = (pixel(bounds.x), pixel(bounds.y));
    let width = pixel(bounds.x + bounds.width) - x;
    let height = pixel(bounds.y + bounds.height) - y;
    let shown = [
        pixel(visible.x) - x,
        pixel(visible.y) - y,
        pixel(visible.x + visible.width) - pixel(visible.x),
        pixel(visible.y + visible.height) - pixel(visible.y),
    ];
    (width > 0 && height > 0 && shown[2] > 0 && shown[3] > 0).then_some(WebPlace {
        x,
        y,
        width,
        height,
        shown,
    })
}

/// Tells the desktop where the web view goes, when that changed.
fn put(place: Option<WebPlace>) {
    if PLACED.get() != place {
        tracing::debug!(?place, "a card's video's web view moves");
        PLACED.set(place);
        desktop::desktop().place_web_video(place);
    }
}

/// Where the playing video's web view goes: its card's picture, as large,
/// black under it while it comes or while it's hidden.
pub fn spot<'a>(size: Size) -> Element<'a, Message> {
    Element::new(Spot { size })
}

/// The window's content, which finds where the [`Spot`] of the video
/// `playing` is as events and frames come and puts the web view there:
/// hidden while `covered` by what opens over the content. `scale` is the
/// window's pixels to its units. Always there, playing or not, so the
/// widgets under it keep their state (the lists where they were) as a
/// video starts and stops.
pub fn host<'a>(
    content: impl Into<Element<'a, Message>>,
    playing: bool,
    covered: bool,
    scale: f32,
) -> Element<'a, Message> {
    Element::new(Host {
        content: content.into(),
        playing,
        covered,
        scale,
    })
}

/// The rounding of a card's picture's corners, which the spot keeps.
const CELL_RADIUS: f32 = 4.0;

struct Spot {
    size: Size,
}

impl Widget<Message, Theme, iced::Renderer> for Spot {
    fn size(&self) -> Size<Length> {
        Size::new(
            Length::Fixed(self.size.width),
            Length::Fixed(self.size.height),
        )
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.resolve(
            Length::Fixed(self.size.width),
            Length::Fixed(self.size.height),
            self.size,
        ))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        renderer.fill_quad(
            renderer::Quad {
                bounds: layout.bounds(),
                border: Border::default().rounded(CELL_RADIUS),
                ..renderer::Quad::default()
            },
            Color::BLACK,
        );
    }

    /// Where it is in the window, which only overlays are told: its bounds
    /// moved by the lists it's in, and the part of them they show.
    fn overlay<'b>(
        &'b mut self,
        _tree: &'b mut Tree,
        layout: Layout<'b>,
        _renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        let bounds = layout.bounds() + translation;
        if let Some(visible) = bounds.intersection(viewport) {
            SEEN.set(Some((bounds, visible)));
        }
        None
    }
}

struct Host<'a> {
    content: Element<'a, Message>,
    playing: bool,
    covered: bool,
    scale: f32,
}

impl Host<'_> {
    /// Finds the spot where it is now and puts the web view there.
    fn follow(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
    ) {
        SEEN.set(None);
        // Only asked for where the spot is: what it gives is dropped.
        let _ = self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            Vector::ZERO,
        );
        put(placement(SEEN.take(), self.covered, self.scale));
    }
}

impl Widget<Message, Theme, iced::Renderer> for Host<'_> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        // After the lists moved on this event or frame.
        if self.playing {
            self.follow(tree, layout, renderer, viewport);
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle::new(iced::Point::new(x, y), Size::new(width, height))
    }

    #[test]
    fn the_web_view_goes_over_its_spot_in_the_windows_pixels() {
        let whole = rect(100.0, 50.0, 400.0, 225.0);
        assert_eq!(
            placement(Some((whole, whole)), false, 1.5),
            Some(WebPlace {
                x: 150,
                y: 75,
                width: 600,
                height: 338,
                shown: [0, 0, 600, 338],
            })
        );
        // Half scrolled under the list's top: only what the list shows.
        let shown = rect(100.0, 162.5, 400.0, 112.5);
        assert_eq!(
            placement(Some((whole, shown)), false, 1.0).map(|place| place.shown),
            Some([0, 113, 400, 112])
        );
    }

    #[test]
    fn it_hides_out_of_view_or_under_what_opens_over_it() {
        let whole = rect(0.0, 0.0, 400.0, 225.0);
        assert_eq!(placement(None, false, 1.0), None, "out of view");
        assert_eq!(placement(Some((whole, whole)), true, 1.0), None, "covered");
        assert_eq!(
            placement(Some((whole, rect(0.0, 225.0, 400.0, 0.0))), false, 1.0),
            None,
            "nothing of it shows"
        );
    }
}
