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
//! place), leaves out of it whatever BACKCORD draws over the list there
//! (iced's overlays, as tooltips and the composer's suggestions, and what
//! [`cover`] marks, as the hover bar and the jump bar), hides it while the
//! picture is out of view or a layer that floats opens over the window's
//! content, and lets it go when another plays, the room changes, the
//! message goes or the window is minimized.

use std::cell::{Cell, RefCell};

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
    /// The pointer is on the web view, which keeps its message pointed at
    /// (its hover bar shows), as the frame in Discord's message does.
    pub pointed: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A card's play button: its message's item and the picture's index.
    Play(String, usize),
    /// The web view opened, or couldn't, when the page opens in the browser
    /// (not with a proxy or tunnel on, which the browser goes around).
    Opened(bool),
    /// Whether the window is minimized, as asked when it moved or resized.
    Minimized(Option<bool>),
    /// The pointer went onto the web view (true), off BACKCORD's window
    /// there, or came back to the window (false).
    Pointed(bool),
}

/// Why a video that couldn't play here didn't go to the browser either.
const AROUND: &str = "The video couldn't play here. Your browser doesn't go through BACKCORD's proxy or tunnel, so it wasn't opened there: use the message's link if you want that.";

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
            // Closed while it was being made: it would play on unseen.
            if app.playback.web.is_none() {
                desktop::desktop().close_web_video();
                forget();
            }
            Task::none()
        }
        Event::Opened(false) => {
            // No web view after all: the page, as without one.
            if let Some(playing) = app.playback.web.take() {
                tracing::warn!("the web view for a video did not open");
                if backcord_core::discord::proxied() {
                    // Pressed to play here, through the proxy.
                    crate::browser::refuse(backcord_iced_kit::i18n::tr(AROUND).to_owned());
                } else {
                    crate::browser::open(&playing.video.page());
                }
            }
            forget();
            Task::none()
        }
        Event::Minimized(Some(true)) => {
            close(app);
            Task::none()
        }
        Event::Minimized(_) => Task::none(),
        Event::Pointed(pointed) => {
            if let Some(playing) = &mut app.playback.web {
                playing.pointed = pointed;
            }
            Task::none()
        }
    }
}

/// Whether the pointer is on the web view playing `item`'s video, which
/// keeps the message pointed at.
pub fn pointed_at(ctx: crate::ctx::Ctx<'_>, item: &str) -> bool {
    ctx.playback
        .web
        .as_ref()
        .is_some_and(|playing| playing.pointed && playing.item == item)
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
        open: crate::browser::open_for_page,
    };
    app.playback.web = Some(Playing {
        room,
        item,
        index,
        video,
        pointed: false,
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
        || !enabled(&app.layout.prefs)
        // It's a window of its own over BACKCORD's: App Lock can't cover it.
        || app.lock.locked;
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
    /// What [`Cover`]s were found over, in the window's units, while the
    /// host looks for them (`FINDING`).
    static COVERS: RefCell<Vec<Rectangle>> = const { RefCell::new(Vec::new()) };
    static FINDING: Cell<bool> = const { Cell::new(false) };
    /// Where the web view was last put, as told to the desktop: none
    /// while it's hidden.
    static PLACED: RefCell<Option<WebPlace>> = const { RefCell::new(None) };
}

/// The web view is gone: the next one is placed afresh.
fn forget() {
    PLACED.set(None);
    SEEN.set(None);
}

/// Where the web view goes for the spot `seen` (its bounds and the part
/// in view, in the window's units), in the window's pixels at `scale`,
/// leaving out `over`, what BACKCORD draws over it: none, hiding it,
/// while it's out of view, `covered`, or wholly under one of those.
pub fn placement(
    seen: Option<(Rectangle, Rectangle)>,
    over: &[Rectangle],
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
    if width <= 0 || height <= 0 || shown[2] <= 0 || shown[3] <= 0 {
        return None;
    }
    // Each cut takes in every pixel it touches, so none of the video shows
    // over its edge.
    let mut cuts: Vec<[i32; 4]> = Vec::new();
    for cut in over.iter().filter_map(|cut| cut.intersection(&visible)) {
        let left = (cut.x * scale).floor() as i32 - x;
        let top = (cut.y * scale).floor() as i32 - y;
        let right = ((cut.x + cut.width) * scale).ceil() as i32 - x;
        let bottom = ((cut.y + cut.height) * scale).ceil() as i32 - y;
        let cut = [left, top, right - left, bottom - top];
        if cut[2] > 0 && cut[3] > 0 && !cuts.contains(&cut) {
            cuts.push(cut);
        }
    }
    let [sx, sy, sw, sh] = shown;
    let hidden = cuts
        .iter()
        .any(|&[cx, cy, cw, ch]| cx <= sx && cy <= sy && cx + cw >= sx + sw && cy + ch >= sy + sh);
    (!hidden).then_some(WebPlace {
        x,
        y,
        width,
        height,
        shown,
        cuts,
    })
}

/// Where in the window the overlays laid out as `node` (moved by `at`)
/// draw, in the window's units, `window` large: a group's own (the whole
/// window, with its overlays as its children) are those of its children.
pub fn overlays_over(node: &layout::Node, at: Vector, window: Size, found: &mut Vec<Rectangle>) {
    let bounds = node.bounds() + at;
    let group = bounds.x == 0.0 && bounds.y == 0.0 && bounds.size() == window;
    if group && !node.children().is_empty() {
        for child in node.children() {
            overlays_over(child, Vector::new(bounds.x, bounds.y), window, found);
        }
    } else if bounds.width > 0.0 && bounds.height > 0.0 {
        found.push(bounds);
    }
}

/// Tells the desktop where the web view goes, when that changed.
fn put(place: Option<WebPlace>) {
    PLACED.with_borrow_mut(|placed| {
        if *placed != place {
            tracing::debug!(?place, "a card's video's web view moves");
            desktop::desktop().place_web_video(place.clone());
            *placed = place;
        }
    });
}

/// Where the playing video's web view goes: its card's picture, as large,
/// black under it while it comes or while it's hidden.
pub fn spot<'a>(size: Size) -> Element<'a, Message> {
    Element::new(Spot { size })
}

/// The window's content, which finds where the [`Spot`] of the video
/// `playing` is as events and frames come and puts the web view there,
/// leaving out what's drawn over it: hidden while `covered` by what opens
/// over the content. `scale` is the window's pixels to its units. Always
/// there, playing or not, so the widgets under it keep their state (the
/// lists where they were) as a video starts and stops.
pub fn host<'a>(
    content: impl Into<Element<'a, Message>>,
    playing: Option<&Playing>,
    covered: bool,
    scale: f32,
) -> Element<'a, Message> {
    Element::new(Host {
        content: content.into(),
        playing: playing.is_some(),
        pointed: playing.is_some_and(|playing| playing.pointed),
        covered,
        scale,
    })
}

/// Marks `content` as drawn over the list, where a card's video playing
/// leaves it out of its web view: what floats over the timeline, as the
/// hover bar, the jump bar or the picker. Give it what draws, not a space
/// it's placed in, which would leave out all of that space.
pub fn cover<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(Cover {
        content: content.into(),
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
    pointed: bool,
    covered: bool,
    scale: f32,
}

impl Host<'_> {
    /// Finds the spot where it is now, and what's drawn over it, and puts
    /// the web view there.
    fn follow(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
    ) {
        SEEN.set(None);
        COVERS.with_borrow_mut(Vec::clear);
        FINDING.set(true);
        let mut over = Vec::new();
        // Asked for where the spot and the covers are; what iced draws over
        // the window (tooltips, the composer's suggestions) is laid out to
        // see where, and dropped.
        if let Some(mut overlay) = self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            Vector::ZERO,
        ) && SEEN.get().is_some()
        {
            let node = overlay.as_overlay_mut().layout(renderer, viewport.size());
            overlays_over(&node, Vector::ZERO, viewport.size(), &mut over);
        }
        FINDING.set(false);
        over.extend(COVERS.take());
        put(placement(SEEN.take(), &over, self.covered, self.scale));
    }

    /// The pointer going onto the web view leaves BACKCORD's window there:
    /// its message stays pointed at until the pointer comes back.
    fn follow_pointer(&self, event: &iced::Event, shell: &mut Shell<'_, Message>) {
        let pointed = match event {
            iced::Event::Mouse(mouse::Event::CursorLeft) => desktop::desktop().web_video_pointed(),
            iced::Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorEntered) => {
                false
            }
            _ => return,
        };
        if pointed != self.pointed {
            shell.publish(Message::WebVideo(Event::Pointed(pointed)));
        }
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
            self.follow_pointer(event, shell);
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

struct Cover<'a> {
    content: Element<'a, Message>,
}

impl Widget<Message, Theme, iced::Renderer> for Cover<'_> {
    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        self.content.as_widget().state()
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
        self.content.as_widget_mut().layout(tree, renderer, limits)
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
            .operate(tree, layout, renderer, operation);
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
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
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
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    /// Notes where it is in the window, as far as the lists it's in show
    /// it, and gives its content's overlays.
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        if FINDING.get()
            && let Some(shown) = (layout.bounds() + translation).intersection(viewport)
        {
            COVERS.with_borrow_mut(|covers| covers.push(shown));
        }
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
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
            placement(Some((whole, whole)), &[], false, 1.5),
            Some(WebPlace {
                x: 150,
                y: 75,
                width: 600,
                height: 338,
                shown: [0, 0, 600, 338],
                cuts: Vec::new(),
            })
        );
        // Half scrolled under the list's top: only what the list shows.
        let shown = rect(100.0, 162.5, 400.0, 112.5);
        assert_eq!(
            placement(Some((whole, shown)), &[], false, 1.0).map(|place| place.shown),
            Some([0, 113, 400, 112])
        );
    }

    #[test]
    fn it_hides_out_of_view_or_under_what_opens_over_it() {
        let whole = rect(0.0, 0.0, 400.0, 225.0);
        assert_eq!(placement(None, &[], false, 1.0), None, "out of view");
        assert_eq!(
            placement(Some((whole, whole)), &[], true, 1.0),
            None,
            "covered"
        );
        assert_eq!(
            placement(Some((whole, rect(0.0, 225.0, 400.0, 0.0))), &[], false, 1.0),
            None,
            "nothing of it shows"
        );
    }

    #[test]
    fn what_backcord_draws_over_it_is_left_out_of_it() {
        let whole = rect(100.0, 50.0, 400.0, 225.0);
        // The hover bar over its top right corner, a tooltip under it, and
        // the jump bar out past the list, where none of it shows.
        let over = [
            rect(420.0, 34.0, 120.0, 32.0),
            rect(120.5, 200.25, 50.0, 20.0),
            rect(0.0, 0.0, 600.0, 40.0),
        ];
        let shown = rect(100.0, 50.0, 400.0, 200.0);
        let place = placement(Some((whole, shown)), &over, false, 1.5).expect("it shows");
        assert_eq!(place.shown, [0, 0, 600, 300]);
        // Only the part over what the list shows, each pixel it touches
        // taken in, from the place's corner.
        assert_eq!(place.cuts, vec![[480, 0, 120, 24], [30, 225, 76, 31]]);
    }

    #[test]
    fn it_hides_under_what_covers_all_it_shows() {
        let whole = rect(0.0, 0.0, 400.0, 225.0);
        let dialog = [rect(-10.0, -10.0, 1000.0, 1000.0)];
        assert_eq!(placement(Some((whole, whole)), &dialog, false, 1.0), None);
        // Over part of it only: the rest shows.
        let half = [rect(0.0, 0.0, 200.0, 225.0)];
        assert_eq!(
            placement(Some((whole, whole)), &half, false, 1.0).map(|place| place.cuts),
            Some(vec![[0, 0, 200, 225]])
        );
    }

    #[test]
    fn the_overlays_over_the_window_are_found_inside_their_groups() {
        use iced::advanced::layout::Node;
        let window = Size::new(800.0, 600.0);
        let tooltip = Node::new(Size::new(80.0, 24.0)).move_to((300.0, 200.0));
        let popover = Node::with_children(
            Size::new(200.0, 100.0),
            vec![Node::new(Size::new(200.0, 100.0))],
        )
        .move_to((10.0, 400.0));
        let inner = Node::with_children(window, vec![popover]);
        let group = Node::with_children(window, vec![tooltip, inner, Node::new(Size::ZERO)]);
        let mut found = Vec::new();
        overlays_over(&group, Vector::ZERO, window, &mut found);
        assert_eq!(
            found,
            vec![
                rect(300.0, 200.0, 80.0, 24.0),
                rect(10.0, 400.0, 200.0, 100.0)
            ]
        );
        // One that fills the window with nothing in it covers all of it.
        let mut found = Vec::new();
        overlays_over(&Node::new(window), Vector::ZERO, window, &mut found);
        assert_eq!(found, vec![rect(0.0, 0.0, 800.0, 600.0)]);
    }
}
