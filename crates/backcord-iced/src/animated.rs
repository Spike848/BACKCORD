//! A moving picture drawn one to one ([`Animated`]): on each of the
//! window's redraws while it's in view, the frame of the core's picture
//! that has fallen due, decoded by its [`Player`].

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use backcord_core::chat::Picture as CorePicture;
use iced::{
    Element, Length, Point, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, image::Handle, layout, mouse, renderer, widget::Tree,
    },
    window,
};

use crate::{
    pictures::Player,
    widgets::{Renderer, draw_picture},
};

/// A moving picture on screen: its decoder, made on the first redraw that
/// finds it in view, and the frame showing.
pub struct Playing {
    player: Option<Player>,
    frame: Option<Handle>,
}

/// A moving picture by its core picture and the size it's drawn at.
pub type PlayKey = (usize, u32, u32);

/// Moving pictures playing, one player for each picture and size however
/// many places show it, and those the view being built shows: the others'
/// players go as each view ends.
#[derive(Default)]
pub struct Players {
    playing: RefCell<HashMap<PlayKey, Playing>>,
    shown: RefCell<HashSet<PlayKey>>,
}

impl Players {
    /// A view begins: what it shows is noted afresh.
    pub fn begin(&self) {
        self.shown.borrow_mut().clear();
    }

    /// `picture` playing in the view being built, drawn at `at` within a
    /// layout of `size`. Its player starts on the first redraw that finds
    /// it in view.
    pub fn animated(
        &self,
        picture: &Arc<CorePicture>,
        size: Size,
        at: Rectangle,
        cover: bool,
    ) -> Animated<'_> {
        let animated = Animated::new(picture.clone(), size, at, cover, &self.playing);
        self.shown.borrow_mut().insert(animated.key());
        animated
    }

    /// Keeps `picture`'s players, each at the frame it's showing, through
    /// a view that shows the picture but not them: the picture viewer
    /// zoomed in, which draws its still, and which zooming back out shows
    /// playing again at once.
    pub fn keep(&self, picture: &Arc<CorePicture>) {
        let at = Arc::as_ptr(picture) as usize;
        let playing = self.playing.borrow();
        self.shown
            .borrow_mut()
            .extend(playing.keys().filter(|key| key.0 == at));
    }

    /// A view was built: the players of what it didn't show go. A picture
    /// it shows at a new size (the window zoomed or resized) keeps the
    /// frame it was at, stretched, until its player at that size has one,
    /// so its place never goes bare meanwhile.
    pub fn end(&self) {
        let shown = self.shown.borrow();
        let mut playing = self.playing.borrow_mut();
        let mut left = Vec::new();
        playing.retain(|key, entry| {
            let keep = shown.contains(key);
            if !keep && let Some(frame) = entry.frame.take() {
                left.push((key.0, frame));
            }
            keep
        });
        // The picture is the one that went: its player held it until now,
        // so no other picture can have its address.
        for (picture, frame) in left {
            for key in shown.iter().filter(|key| key.0 == picture) {
                playing.entry(*key).or_insert_with(|| Playing {
                    player: None,
                    frame: Some(frame.clone()),
                });
            }
        }
    }

    /// Every player goes.
    pub fn clear(&self) {
        self.playing.borrow_mut().clear();
        self.shown.borrow_mut().clear();
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.playing.borrow().is_empty()
    }

    /// The pictures and sizes playing.
    #[cfg(test)]
    pub fn keys(&self) -> Vec<PlayKey> {
        self.playing.borrow().keys().copied().collect()
    }
}

/// A moving picture: on each of the window's redraws while it's in view, it
/// shows the frame that has fallen due (fitted to the size it's drawn at)
/// and asks for a redraw when the next will. Every moving picture asks the
/// same window, so frames due together cost one repaint.
pub struct Animated<'a> {
    picture: Arc<CorePicture>,
    size: Size,
    at: Rectangle,
    cover: bool,
    radius: [f32; 4],
    opacity: f32,
    /// What shows until the first frame.
    still: Option<Handle>,
    /// It loops whatever count of plays the picture names.
    forever: bool,
    playing: &'a RefCell<HashMap<PlayKey, Playing>>,
}

impl<'a> Animated<'a> {
    pub fn new(
        picture: Arc<CorePicture>,
        size: Size,
        at: Rectangle,
        cover: bool,
        playing: &'a RefCell<HashMap<PlayKey, Playing>>,
    ) -> Self {
        Self {
            picture,
            size,
            at,
            cover,
            radius: [0.0; 4],
            opacity: 1.0,
            still: None,
            forever: false,
            playing,
        }
    }

    /// Loops whatever count of plays the picture names.
    pub fn forever(mut self) -> Self {
        self.forever = true;
        self
    }

    pub fn key(&self) -> PlayKey {
        (
            Arc::as_ptr(&self.picture) as usize,
            self.at.width as u32,
            self.at.height as u32,
        )
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = [radius; 4];
        self
    }

    pub fn radius_each(mut self, radius: [f32; 4]) -> Self {
        self.radius = radius;
        self
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    pub fn still(mut self, still: Option<Handle>) -> Self {
        self.still = still;
        self
    }
}

impl<M> Widget<M, Theme, Renderer> for Animated<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(
            Length::Fixed(self.size.width),
            Length::Fixed(self.size.height),
        )
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(self.size)
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let iced::Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        if let Some(due) = self.step(layout.position(), viewport, *now) {
            shell.request_redraw_at(due);
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        self.paint(renderer, layout.position());
    }
}

/// In a piece of text, over a custom emoji's span.
impl crate::piece::Moving for Animated<'_> {
    fn redraw(&self, at: Point, viewport: &Rectangle, now: Instant) -> Option<Instant> {
        self.step(at, viewport, now)
    }

    fn draw(&self, renderer: &mut Renderer, at: Point) {
        self.paint(renderer, at);
    }
}

impl Animated<'_> {
    /// A redraw at `now`, laid out at `origin`: the frame that fell due is
    /// made, and when the next falls due is said. One out of `viewport`
    /// makes nothing and asks for nothing.
    fn step(&self, origin: Point, viewport: &Rectangle, now: Instant) -> Option<Instant> {
        // Rows built in the margin around the viewport don't play.
        let bounds = self.at + Vector::new(origin.x, origin.y);
        if !bounds.intersects(viewport) {
            return None;
        }
        let key = self.key();
        let mut playing = self.playing.borrow_mut();
        let made = playing
            .get(&key)
            .is_some_and(|entry| entry.player.is_some());
        if !made {
            let player = Player::drawn(
                &self.picture,
                (self.at.width as u32, self.at.height as u32),
                self.cover,
            )?;
            let player = if self.forever {
                player.forever()
            } else {
                player
            };
            playing
                .entry(key)
                .or_insert(Playing {
                    player: None,
                    frame: None,
                })
                .player = Some(player);
        }
        let entry = playing.get_mut(&key)?;
        let player = entry.player.as_mut()?;
        if let Some(due) = player.due()
            && due <= now + Duration::from_millis(4)
            && let Some(rgba) = player.next(due.max(now))
        {
            // In the renderer's order and fitted to the size drawn already,
            // so it's copied in one to one.
            let (width, height) = player.size();
            entry.frame = Some(Handle::from_rgba(width, height, rgba));
        }
        player.due()
    }

    /// The frame showing, or the still until there is one, laid out at
    /// `origin`.
    fn paint(&self, renderer: &mut Renderer, origin: Point) {
        let bounds = self.at + Vector::new(origin.x, origin.y);
        let playing = self.playing.borrow();
        let frame = playing
            .get(&self.key())
            .and_then(|entry| entry.frame.as_ref())
            .or(self.still.as_ref());
        if let Some(frame) = frame {
            draw_picture(renderer, frame, bounds, self.radius, self.opacity);
        }
    }
}

impl<'a, M: 'a> From<Animated<'a>> for Element<'a, M> {
    fn from(animated: Animated<'a>) -> Self {
        Element::new(animated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Zoomed or resized, a moving picture drawn at a new size has a new
    /// player, whose first frame a large picture's thread makes: until it
    /// comes, the frame the picture was at shows, so it never goes bare.
    #[test]
    fn a_moving_picture_at_a_new_size_shows_its_frame_until_its_player_has_one() {
        let gif = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/gifs/hello.gif"
        );
        let picture = Arc::new(
            backcord_core::chat::decode_picture_at(std::path::Path::new(gif), 220, 165)
                .expect("decoded"),
        );
        let players = Players::default();
        let viewport = Rectangle::new(Point::ORIGIN, Size::new(1000.0, 1000.0));
        let at = |width: f32, height: f32| Rectangle::with_size(Size::new(width, height));
        let frame = |key: &PlayKey| {
            players
                .playing
                .borrow()
                .get(key)
                .and_then(|entry| entry.frame.as_ref().map(Handle::id))
        };
        players.begin();
        let first = players.animated(&picture, at(220.0, 165.0).size(), at(220.0, 165.0), false);
        players.end();
        let started = Instant::now();
        while frame(&first.key()).is_none() {
            let _ = first.step(Point::ORIGIN, &viewport, Instant::now());
            assert!(started.elapsed() < Duration::from_secs(2), "a frame came");
            std::thread::sleep(Duration::from_millis(5));
        }
        let shown = frame(&first.key());
        // A step of the zoom: drawn 231 by 173.
        players.begin();
        let zoomed = players.animated(&picture, at(231.0, 173.0).size(), at(231.0, 173.0), false);
        players.end();
        assert_eq!(frame(&zoomed.key()), shown, "the frame it was at");
        assert_eq!(players.keys(), [zoomed.key()], "its old player gone");
        // Its own player starts, and its first frame replaces that one.
        let started = Instant::now();
        while frame(&zoomed.key()) == shown {
            let _ = zoomed.step(Point::ORIGIN, &viewport, Instant::now());
            assert!(started.elapsed() < Duration::from_secs(2), "its own came");
            std::thread::sleep(Duration::from_millis(5));
        }
        // Kept through views that don't draw it, as the viewer zoomed in.
        let kept = frame(&zoomed.key());
        players.begin();
        players.keep(&picture);
        players.end();
        assert_eq!(frame(&zoomed.key()), kept);
    }
}
