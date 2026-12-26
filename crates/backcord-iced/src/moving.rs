//! A GIF or a video of the person's own that plays forth and back
//! ([`Moving`]): the window's background and the DM home's icon, both chosen
//! in Themes. The core keeps its pictures ([`Boomerang`]); a thread turns
//! the one due into the renderer's, and the widget draws the newest there
//! is, so the window never waits for one. It holds still with Reduce Motion,
//! in Game Mode and while the other moving pictures do, and asks for no frame while
//! it's out of view. With the GPU each picture takes the last one's place without
//! the rest of the window drawn (`swaps.rs`).

use std::{
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, Mutex,
        mpsc::{SyncSender, sync_channel},
    },
    time::{Duration, Instant},
};

use backcord_core::boomerang::Boomerang;
use iced::{
    Element, Length, Point, Rectangle, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        image::{self as raster, Handle, Renderer as _},
        layout, mouse, renderer,
        widget::Tree,
    },
    window,
};

use crate::{
    swaps::{self, Name, Step},
    widgets::{Renderer, game_mode, motion::reduce_motion, sparing},
};

/// How often it asks for a frame, and with the processor drawing, which
/// draws the whole window again for each.
const EVERY: Duration = Duration::from_millis(33);
const SLOW: Duration = Duration::from_millis(100);
/// And while Battery mode spares the battery: half as often.
const SPARED: Duration = Duration::from_millis(66);
/// The longest it goes without a look at what's due.
const LONGEST: Duration = Duration::from_millis(500);

/// One playing, wherever it shows.
#[derive(Clone)]
pub struct Moving(Arc<Playing>);

struct Playing {
    size: Size,
    /// When it was last asked for one, and how long it had played by then:
    /// time it was held still for doesn't count.
    clock: Mutex<(Option<Instant>, Duration)>,
    /// Its first picture, let go of once one is made, which shows from then
    /// on.
    first: Mutex<Option<Handle>>,
    pictures: Arc<Boomerang>,
    /// The newest made, and which.
    made: Arc<Mutex<Option<(usize, Handle)>>>,
    /// Asks its thread for one; the thread ends with it.
    ask: SyncSender<usize>,
}

impl std::fmt::Debug for Moving {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Moving({} pictures)", self.0.pictures.len())
    }
}

impl Moving {
    /// The bytes of its pictures in memory: the first or the newest made, and
    /// those not on the disk.
    pub fn held(&self) -> usize {
        let made = self.0.made.lock().expect("the picture");
        let made = made
            .as_ref()
            .map_or(0, |(_, handle)| crate::canvas::pixels(handle));
        let first = self.0.first.lock().expect("the first picture");
        let first = first.as_ref().map_or(0, crate::canvas::pixels);
        first + made + self.0.pictures.in_memory()
    }

    /// The one in `file`, as [`Boomerang::read`] reads it, off the
    /// window's thread; none for a still.
    pub async fn read(
        file: PathBuf,
        within: (u32, u32),
        each: impl Fn(&mut Vec<u8>, u32, u32) + Send + 'static,
    ) -> Option<Self> {
        let read = move || Boomerang::read(&file, within.0, within.1, each);
        tokio::task::spawn_blocking(move || Self::play(read()?))
            .await
            .ok()?
    }

    fn play(pictures: Boomerang) -> Option<Self> {
        let mut first = pictures.frame(0)?;
        crate::paint::to_native(&mut first);
        let first = Handle::from_rgba(pictures.width, pictures.height, first);
        let pictures = Arc::new(pictures);
        let made: Arc<Mutex<Option<(usize, Handle)>>> = Arc::default();
        let (ask, asked) = sync_channel::<usize>(1);
        let (from, to) = (pictures.clone(), made.clone());
        std::thread::Builder::new()
            .name("moving-background".into())
            .spawn(move || {
                while let Ok(index) = asked.recv() {
                    let Some(mut rgba) = from.frame(index) else {
                        continue;
                    };
                    crate::paint::to_native(&mut rgba);
                    let handle = Handle::from_rgba(from.width, from.height, rgba);
                    *to.lock().expect("the picture") = Some((index, handle));
                }
            })
            .ok()?;
        Some(Self(Arc::new(Playing {
            size: Size::new(pictures.width as f32, pictures.height as f32),
            clock: Mutex::default(),
            first: Mutex::new(Some(first)),
            pictures,
            made,
            ask,
        })))
    }

    /// How its windows know it.
    fn name(&self) -> Name {
        Name::Own(Arc::as_ptr(&self.0) as usize)
    }

    /// Whether one of its pictures was made, which shows from then on, held
    /// still or not: what stood in for it shows no more.
    pub fn begun(&self) -> bool {
        self.0.made.lock().expect("the picture").is_some()
    }

    /// Asks for the picture due at `now`, if it isn't the one made, and
    /// says how long until another may be due, looked at each `every`.
    pub(crate) fn ask(&self, now: Instant, every: Duration) -> Duration {
        let gone = {
            let mut clock = self.0.clock.lock().expect("the clock");
            if let Some(last) = clock.0.replace(now) {
                clock.1 += now.saturating_duration_since(last).min(LONGEST);
            }
            clock.1
        };
        let at = |played: Duration| self.0.pictures.at(played.as_millis() as u64);
        let index = at(gone);
        let made = self.0.made.lock().expect("the picture");
        if made.is_some() {
            *self.0.first.lock().expect("the first picture") = None;
        }
        if made.as_ref().is_none_or(|(made, _)| *made != index) {
            // Busy with one still: the next frame asks again.
            self.0.ask.try_send(index).ok();
            return every;
        }
        let mut wait = every;
        while wait + every <= LONGEST && at(gone + wait) == index {
            wait += every;
        }
        wait
    }

    /// It drawn over all of its room, cut round `focus` (0 to 1 across and
    /// down), with `still` until a picture is made, or its first; it plays
    /// while moving pictures do (`plays`, [`crate::pictures::plays`]).
    pub fn view<'a, M: 'a>(
        &self,
        focus: (f32, f32),
        still: Option<Handle>,
        plays: bool,
    ) -> Element<'a, M> {
        Element::new(Cover {
            moving: self.clone(),
            focus,
            still,
            plays,
        })
    }
}

/// One drawn in a window by the GPU, for its next pictures to take the place
/// of `drawn`.
struct Playback {
    moving: Moving,
    /// What showed as the window was drawn: it stays until one is made.
    drawn: Handle,
}

impl swaps::Source for Playback {
    fn step(&self, now: Instant) -> Step {
        let every = if sparing() { SPARED } else { EVERY };
        Step::Next(Some(now + self.moving.ask(now, every)))
    }

    fn shown(&self) -> Option<Handle> {
        let made = self.moving.0.made.lock().expect("the picture");
        let made = made.as_ref().map(|(_, handle)| handle.clone());
        Some(made.unwrap_or_else(|| self.drawn.clone()))
    }
}

struct Cover {
    moving: Moving,
    focus: (f32, f32),
    /// What shows until a picture is made, else its first.
    still: Option<Handle>,
    plays: bool,
}

/// Where a picture of `size` is drawn to cover `room`, round `focus`.
fn covering(size: Size, room: Rectangle, focus: (f32, f32)) -> Rectangle {
    let scale = (room.width / size.width.max(1.0)).max(room.height / size.height.max(1.0));
    let drawn = Size::new(size.width * scale, size.height * scale);
    Rectangle::new(
        Point::new(
            room.x - (drawn.width - room.width) * focus.0.clamp(0.0, 1.0),
            room.y - (drawn.height - room.height) * focus.1.clamp(0.0, 1.0),
        ),
        drawn,
    )
}

impl<M> Widget<M, Theme, Renderer> for Cover {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fill)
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
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event
            && self.plays
            && !reduce_motion()
            && !game_mode()
            && viewport.intersects(&layout.bounds())
        {
            let every = if !backcord_iced_kit::renderer::gpu() {
                SLOW
            } else if sparing() {
                SPARED
            } else {
                EVERY
            };
            let due = *now + self.moving.ask(*now, every);
            if let Some(due) = swaps::asks(|| self.moving.name(), due) {
                shell.request_redraw_at(due);
            }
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
        let made = self.moving.0.made.lock().expect("the picture");
        let made = made.as_ref().map(|(_, handle)| handle.clone());
        let first = || {
            self.moving
                .0
                .first
                .lock()
                .expect("the first picture")
                .clone()
        };
        let Some(handle) = made.or_else(|| self.still.clone()).or_else(first) else {
            return;
        };
        swaps::drew(self.moving.name(), &handle, || {
            Rc::new(Playback {
                moving: self.moving.clone(),
                drawn: handle.clone(),
            })
        });
        let room = layout.bounds();
        renderer.draw_image(
            raster::Image {
                handle,
                filter_method: raster::FilterMethod::Linear,
                rotation: iced::Radians(0.0),
                border_radius: 0.0.into(),
                opacity: 1.0,
                snap: true,
            },
            covering(self.moving.0.size, room, self.focus),
            room,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_covers_its_room_round_the_point_chosen() {
        let room = Rectangle::new(Point::new(10.0, 0.0), Size::new(100.0, 100.0));
        let at = |x: f32| covering(Size::new(400.0, 200.0), room, (x, 0.5));
        assert_eq!(
            at(0.0),
            Rectangle::new(Point::new(10.0, 0.0), Size::new(200.0, 100.0))
        );
        assert_eq!(at(1.0).x, -90.0);
    }

    #[test]
    fn its_thread_makes_the_picture_asked_for() {
        let gif = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/gifs/hello.gif"
        );
        let read = Boomerang::read(std::path::Path::new(gif), 90, 90, |_, _, _| {});
        let moving = Moving::play(read.expect("it moves")).expect("it plays");
        let start = Instant::now();
        assert!(!moving.begun());
        let first = || moving.0.first.lock().expect("the first picture").is_some();
        assert_eq!(moving.ask(start, EVERY), EVERY);
        assert!(first(), "it shows until one is made");
        let until = Instant::now() + Duration::from_secs(5);
        while moving.0.made.lock().expect("the picture").is_none() {
            assert!(Instant::now() < until, "none came");
            std::thread::sleep(Duration::from_millis(5));
        }
        let made = moving.0.made.lock().expect("the picture");
        assert_eq!(made.as_ref().map(|(index, _)| *index), Some(0));
        drop(made);
        assert!(moving.begun());
        // Held still a long while, it goes on from where it was.
        moving.ask(start + Duration::from_secs(60), EVERY);
        assert!(!first(), "one made shows from now on");
        assert_eq!(moving.0.clock.lock().expect("the clock").1, LONGEST);
    }

    /// Each picture made takes the last one's place: the window isn't drawn
    /// whole, but where the still it began with was of another size.
    #[test]
    fn it_plays_with_no_whole_frame() {
        let gif = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/gifs/hello.gif"
        );
        let read = Boomerang::read(std::path::Path::new(gif), 90, 90, |_, _, _| {});
        let moving = Moving::play(read.expect("it moves")).expect("it plays");
        let first = moving.0.first.lock().expect("the first picture").clone();
        let first = first.expect("none was made yet");
        let start = Instant::now();
        let frame = |drawn: &Handle| {
            let source = Rc::new(Playback {
                moving: moving.clone(),
                drawn: drawn.clone(),
            });
            swaps::rehearsed(moving.name(), drawn, source, start)
        };
        assert!(frame(&first).is_some(), "no whole frame");
        let until = Instant::now() + Duration::from_secs(5);
        while !moving.begun() {
            assert!(Instant::now() < until, "none came");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(frame(&first), Some(true), "it takes its place");
        let still = Handle::from_rgba(1, 1, vec![0; 4]);
        assert_eq!(frame(&still), None, "of another size");
    }
}
