//! The window driven through `iced_test`'s headless simulator, on the
//! core's preview: each test builds the view, clicks and types into it as a
//! person would, and hands the messages that came out to `App::update`, as
//! iced's runtime does. The tasks `update` returns (focus, the clipboard,
//! timers) don't run here, and the simulator keeps widget state only while
//! it lives, so a field is clicked in the same simulator it's typed into.

use std::{
    path::PathBuf,
    sync::{Arc, Once},
};

use backcord_core::{application::Action, runtime::BackgroundRuntime};
use iced::{Point, Settings, mouse, widget::Id};
use iced_test::{Simulator, selector::Candidate};

use crate::{
    app::{App, Message},
    client::Client,
    fonts,
    widgets::press,
};

/// The preview at the window's own size, its data in a folder of its own.
pub(crate) fn preview() -> (App, tempfile::TempDir) {
    let folder = tempfile::tempdir_in(local()).expect("test folder");
    (start(&folder, true), folder)
}

/// The window on `folder`'s data: the preview, or else the sign-in screen
/// of a BACKCORD that has no account yet.
fn start(folder: &tempfile::TempDir, preview: bool) -> App {
    install_fonts();
    let runtime = Arc::new(BackgroundRuntime::new().expect("runtime"));
    let mut client = Client::new(runtime, folder.path().into());
    if preview {
        client.dispatch(Action::Preview);
    }
    let mut app = App::new(client, (1120, 760)).0;
    // Flaming buttons, Neon icons and text and Avatar neon off, as the pixels the
    // tests look for predate them; their own tests turn them on.
    app.layout.prefs.flaming_buttons = Some(false);
    app.layout.prefs.neon_icons = Some(false);
    app.layout.prefs.avatar_neon = Some(false);
    // BACKDOOR's own background and its stronger rings too.
    app.layout.prefs.backdrop_off = Some(true);
    backcord_iced_kit::style::set_glow(backcord_iced_kit::style::DEFAULT_GLOW);
    // Nothing on its way in: the tests look at one frame, as it is at rest.
    backcord_iced_kit::widgets::come::set_arrivals(false);
    backcord_iced_kit::widgets::motion::set_menus(false);
    // The first steps would cover the window; their own tests ask for them.
    app.layout.first_guide = None;
    // As the window opens, in front.
    app.shell.window = Some(iced::window::Id::unique());
    app.shell.focused = true;
    app
}

/// Shows BACKDOOR with green rings, for the tests that look for them by
/// their green: its own are orange, near a badge's red.
fn green_rings(app: &mut App) {
    let mut theme = backcord_core::theme::BACKDOOR;
    theme.live = backcord_core::theme::Colour::rgb(0x23a55a);
    app.show_theme(crate::themes::theme("backdoor", &theme));
}

/// Held by the tests that set Appearance's Corner roundness, which every
/// drawing reads, while they draw at it; the others' drawings ([`drawn`])
/// wait for them. The tests that set the neon glow, as process-wide, hold
/// it too.
pub(crate) static CORNERS_LOCK: CornersLock = CornersLock(std::sync::RwLock::new(()));

/// Appearance's Corner roundness held by one test: [`CornersLock::lock`].
pub(crate) struct CornersLock(std::sync::RwLock<()>);

thread_local! {
    /// Whether this test's thread holds [`CORNERS_LOCK`].
    static HOLDS_CORNERS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// [`CORNERS_LOCK`] held, until dropped.
pub(crate) struct CornersHeld(
    #[allow(dead_code, reason = "held")] std::sync::RwLockWriteGuard<'static, ()>,
);

impl Drop for CornersHeld {
    fn drop(&mut self) {
        HOLDS_CORNERS.set(false);
    }
}

impl CornersLock {
    /// Holds Corner roundness for this test, as a `Mutex`'s lock.
    pub(crate) fn lock(&'static self) -> Result<CornersHeld, std::sync::PoisonError<CornersHeld>> {
        let (held, poisoned) = match self.0.write() {
            Ok(held) => (held, false),
            Err(poisoned) => (poisoned.into_inner(), true),
        };
        HOLDS_CORNERS.set(true);
        let held = CornersHeld(held);
        if poisoned {
            Err(std::sync::PoisonError::new(held))
        } else {
            Ok(held)
        }
    }

    /// Waits while another test holds Corner roundness; this one's own
    /// drawings don't.
    fn steady(&'static self) -> Option<std::sync::RwLockReadGuard<'static, ()>> {
        (!HOLDS_CORNERS.get()).then(|| {
            self.0
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        })
    }
}

thread_local! {
    /// [`CORNERS_LOCK`] as a test that set the shapes in Appearance holds
    /// it, until the test's thread ends.
    static SHAPES_HELD: std::cell::RefCell<Option<ShapesHeld>> =
        const { std::cell::RefCell::new(None) };
}

/// [`CORNERS_LOCK`] held for the shapes: let go, they're back as they
/// first were for the tests after.
struct ShapesHeld(#[allow(dead_code, reason = "held")] CornersHeld);

impl Drop for ShapesHeld {
    fn drop(&mut self) {
        backcord_iced_kit::renderer::set_corners(u32::from(crate::layout::CORNERS));
        backcord_iced_kit::renderer::set_rounds(100);
    }
}

/// Holds [`CORNERS_LOCK`] for the rest of this test, unless it holds it
/// already: Appearance's corners or roundness are about to change, which
/// every drawing reads.
pub(crate) fn hold_shapes() {
    if HOLDS_CORNERS.get() {
        return;
    }
    let held = CORNERS_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    SHAPES_HELD.with(|slot| *slot.borrow_mut() = Some(ShapesHeld(held)));
}

/// The window's fonts, once per test run.
pub(crate) fn install_fonts() {
    static FONTS: Once = Once::new();
    FONTS.call_once(|| fonts::install(twemoji()));
}

/// The Twemoji font for the tests that draw or offer emoji: the one the
/// window carries.
pub(crate) fn twemoji() -> &'static [u8] {
    crate::TWEMOJI
}

/// The workspace's ignored `.local`, where tests keep their fixtures.
fn local() -> PathBuf {
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.local");
    std::fs::create_dir_all(&local).expect(".local");
    local
}

/// Builds the view, lets `act` work on it, and applies what came out.
fn interact(app: &mut App, act: impl FnOnce(&mut Simulator<'_, Message>)) {
    let messages: Vec<Message> = {
        let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
        act(&mut ui);
        ui.into_messages().collect()
    };
    for message in messages {
        let _ = app.update(message);
    }
}

/// Waits for the message `wanted` picks among those `task` brings, as work
/// off the window's thread ends with, and hands it to the window.
#[track_caller]
fn bring(app: &mut App, task: iced::Task<Message>, wanted: impl Fn(&Message) -> bool) {
    use iced::futures::StreamExt;
    let mut actions = iced_runtime::task::into_stream(task).expect("a task");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let message = runtime.block_on(async {
        while let Some(action) = actions.next().await {
            if let iced_runtime::Action::Output(message) = action
                && wanted(&message)
            {
                return Some(message);
            }
        }
        None
    });
    let _ = app.update(message.expect("the message waited for"));
}

/// Whether the window shows `text`: some text reading it is inside the
/// window and the lists it's in, and no dimmed layer drawn after it (a
/// dialog's, a settings card's) lies over it.
fn shows(app: &App, text: &str) -> bool {
    let window = iced::Rectangle::with_size(app.shell.frame);
    let mut ui = Simulator::with_size(Settings::default(), window.size(), app.view());
    let dimmed = Id::new(crate::controls::DIMMED);
    // Each text in view that reads it, and whether a dim came after it.
    let mut found: Vec<(iced::Rectangle, bool)> = Vec::new();
    let _ = ui.find(|candidate: Candidate<'_>| {
        let bounds = candidate
            .visible_bounds()
            .and_then(|bounds| bounds.intersection(&window));
        let reads = match &candidate {
            Candidate::Text { content, .. } => *content == text,
            Candidate::TextInput { state, .. } => state.text() == text,
            _ => false,
        };
        match (bounds, &candidate) {
            (Some(bounds), _) if reads => found.push((bounds, false)),
            (Some(bounds), Candidate::Container { id: Some(id), .. }) if **id == dimmed => {
                for (shown, under) in &mut found {
                    *under |= bounds.contains(shown.center());
                }
            }
            _ => {}
        }
        None::<()>
    });
    found.iter().any(|(_, under)| !under)
}

/// How tall the text reading `text` is laid out, all its lines.
fn text_height(app: &App, text: &str) -> f32 {
    let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
    let mut tall: Option<f32> = None;
    let _ = ui.find(|candidate: Candidate<'_>| {
        if let Candidate::Text {
            content, bounds, ..
        } = candidate
            && content == text
        {
            tall = Some(bounds.height);
        }
        None::<()>
    });
    tall.unwrap_or_else(|| panic!("{text:?} isn't there"))
}

/// Whether the window holds `text` anywhere, shown or not: in a list
/// scrolled away, under a dialog, cut off.
fn present(app: &App, text: &str) -> bool {
    let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
    ui.find(text).is_ok()
}

/// The controls the window's keys meet, in its order: each one's words and
/// role, and whether it's in what's topmost, where Tab goes.
fn keyed(app: &App) -> Vec<(String, press::Role, bool)> {
    use iced::advanced::widget::Operation;
    use iced_runtime::user_interface::{Cache, UserInterface};

    #[derive(Default)]
    struct Met {
        scoped: bool,
        controls: Vec<(String, press::Role, bool)>,
    }

    impl Operation for Met {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        fn container(&mut self, id: Option<&Id>, _: iced::Rectangle) {
            let Some(id) = id else {
                return;
            };
            let begins = [
                crate::controls::DIMMED,
                backcord_iced_kit::popover::POPUP,
                crate::app::focus::START,
            ];
            if begins.iter().any(|begin| *id == Id::new(begin)) {
                // Over what came before it.
                for (_, _, topmost) in &mut self.controls {
                    *topmost = false;
                }
                self.scoped = true;
            } else if *id == Id::new(crate::app::focus::END) {
                self.scoped = false;
            }
        }

        fn custom(&mut self, _: Option<&Id>, _: iced::Rectangle, state: &mut dyn std::any::Any) {
            if let Some(said) = state.downcast_ref::<press::Said>() {
                let tab = self.scoped && !matches!(said.role, press::Role::Row { .. });
                self.controls.push((said.words.clone(), said.role, tab));
            }
        }
    }

    let mut renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::Font::with_name("Fira Sans"),
            iced::Pixels(16.0),
            None,
        ),
    )
    .expect("a renderer");
    let mut ui = UserInterface::build(app.view(), app.shell.frame, Cache::default(), &mut renderer);
    let mut met = Met::default();
    ui.operate(&renderer, &mut met);
    met.controls
}

/// Where each control whose words hold `words` is laid out, a list's as if
/// it weren't scrolled.
fn placed(app: &App, words: &str) -> Vec<iced::Rectangle> {
    use iced::advanced::widget::Operation;
    use iced_runtime::user_interface::{Cache, UserInterface};

    struct Place<'a> {
        words: &'a str,
        at: Vec<iced::Rectangle>,
    }

    impl Operation for Place<'_> {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }

        fn custom(&mut self, _: Option<&Id>, at: iced::Rectangle, state: &mut dyn std::any::Any) {
            if let Some(said) = state.downcast_ref::<press::Said>()
                && said.words.contains(self.words)
            {
                self.at.push(at);
            }
        }
    }

    let mut renderer = iced::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            iced::Font::with_name("Fira Sans"),
            iced::Pixels(16.0),
            None,
        ),
    )
    .expect("a renderer");
    let mut ui = UserInterface::build(app.view(), app.shell.frame, Cache::default(), &mut renderer);
    let mut place = Place {
        words,
        at: Vec::new(),
    };
    ui.operate(&renderer, &mut place);
    place.at
}

/// Whether Tab reaches a control in what's topmost whose words hold `words`.
fn tabs_to(app: &App, words: &str) -> bool {
    keyed(app)
        .iter()
        .any(|(said, _, tab)| *tab && said.contains(words))
}

/// The middle of the last text in view that reads `text`.
fn last(ui: &mut Simulator<'_, Message>, text: &str) -> Point {
    let mut found = None;
    let _ = ui.find(|candidate: Candidate<'_>| {
        if let Candidate::Text {
            content,
            visible_bounds: Some(bounds),
            ..
        } = candidate
            && content == text
        {
            found = Some(bounds.center());
        }
        None::<()>
    });
    found.unwrap_or_else(|| panic!("{text:?} isn't in view"))
}

/// Panics unless the text in view reading `label` sits in the middle of
/// its button: of its height, and of its width too when `across`. Its
/// button is the nearest box around it with room above and below (a
/// button, or the box that centres the label in one); iced's buttons lay
/// their content at their top, so a label left as it is fails here.
#[track_caller]
fn centred_in_button(app: &App, label: &str, across: bool) {
    let window = iced::Rectangle::with_size(app.shell.frame);
    let mut ui = Simulator::with_size(Settings::default(), window.size(), app.view());
    let mut words = None;
    let mut boxes = Vec::new();
    let _ = ui.find(|candidate: Candidate<'_>| {
        match candidate {
            Candidate::Text {
                content,
                bounds,
                visible_bounds: Some(_),
                ..
            } if content == label => words = Some(bounds),
            Candidate::Container { bounds, .. } => boxes.push(bounds),
            _ => {}
        }
        None::<()>
    });
    let words = words.unwrap_or_else(|| panic!("{label:?} isn't in view"));
    let inside = |outer: &iced::Rectangle| {
        outer.x <= words.x + 0.5
            && outer.y <= words.y + 0.5
            && outer.x + outer.width >= words.x + words.width - 0.5
            && outer.y + outer.height >= words.y + words.height - 0.5
    };
    let button = boxes
        .iter()
        .filter(|outer| inside(outer) && outer.height > words.height + 1.0)
        .min_by(|a, b| (a.width * a.height).total_cmp(&(b.width * b.height)))
        .unwrap_or_else(|| panic!("{label:?} has no button around it"));
    assert!(
        (button.center_y() - words.center_y()).abs() < 1.0,
        "{label:?} is in the middle of its button's height: {words:?} in {button:?}"
    );
    if across {
        assert!(
            (button.center_x() - words.center_x()).abs() < 1.0,
            "{label:?} is in the middle of its button's width: {words:?} in {button:?}"
        );
    }
}

/// The middle of a text in view that starts with `prefix`.
fn starting(ui: &mut Simulator<'_, Message>, prefix: &str) -> Option<Point> {
    let mut found = None;
    let _ = ui.find(|candidate: Candidate<'_>| {
        if let Candidate::Text {
            content,
            visible_bounds: Some(bounds),
            ..
        } = candidate
            && content.starts_with(prefix)
        {
            found = Some(bounds.center());
        }
        None::<()>
    });
    found
}

/// The window as drawn now: its width and height in pixels (twice its
/// size, as the simulator draws it) and their RGBA.
pub(crate) fn drawn(ui: &mut Simulator<'_, Message>) -> (u32, u32, Vec<u8>) {
    drawn_in(ui, &iced::Theme::Dark)
}

/// [`drawn`] with the window's own theme, whose ink the words without a
/// colour of their own take.
fn drawn_in(ui: &mut Simulator<'_, Message>, theme: &iced::Theme) -> (u32, u32, Vec<u8>) {
    let steady = CORNERS_LOCK.steady();
    let snapshot = ui.snapshot(theme).expect("drawn");
    drop(steady);
    let folder = tempfile::tempdir_in(local()).expect("a folder");
    snapshot
        .matches_image(folder.path().join("drawn.png"))
        .expect("written");
    // Named after the renderer too: the folder's one file.
    let written = std::fs::read_dir(folder.path())
        .expect("the folder")
        .flatten()
        .next()
        .expect("the picture");
    let png = std::fs::read(written.path()).expect("read back");
    let picture = backcord_core::chat::decode_picture(&png, u32::MAX, u32::MAX).expect("a PNG");
    (picture.width, picture.height, picture.rgba.to_vec())
}

/// [`drawn`] once what just opened has come in: a dialog starts from
/// nothing at the first frame it's drawn in.
pub(crate) fn drawn_open(ui: &mut Simulator<'_, Message>) -> (u32, u32, Vec<u8>) {
    let _ = drawn(ui);
    std::thread::sleep(std::time::Duration::from_millis(600));
    drawn(ui)
}

/// Whether hovering `at` draws something in `area` that wasn't there: a
/// tooltip, which no operation finds (iced's tooltip overlay reports none).
fn hover_draws(ui: &mut Simulator<'_, Message>, at: Point, area: iced::Rectangle) -> bool {
    let away = Point::new(1.0, 1.0);
    ui.point_at(away);
    ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved {
        position: away,
    })]);
    let (width, _, before) = drawn(ui);
    ui.point_at(at);
    ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved {
        position: at,
    })]);
    let (_, _, after) = drawn(ui);
    let scale = 2.0;
    let rows = (area.y * scale) as usize..((area.y + area.height) * scale) as usize;
    let columns = (area.x * scale) as usize..((area.x + area.width) * scale) as usize;
    rows.flat_map(|y| columns.clone().map(move |x| (y * width as usize + x) * 4))
        .any(|at| before.get(at..at + 4) != after.get(at..at + 4))
}

/// A right click on the message reading `text`.
fn right_click(ui: &mut Simulator<'_, Message>, text: &str) {
    let body = ui.find(text).expect("the message");
    ui.point_at(body.visible_bounds().expect("in view").center());
    ui.simulate([
        iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Right)),
    ]);
}

/// The core's state, changed as the backend would, then taken in.
fn change(app: &mut App, change: impl FnOnce(&mut backcord_core::application::AppState)) {
    change(&mut app.client.app.state);
    app.client.app.state.list_changes += 1;
    app.client.app.state.people_changed();
    let _ = app.sync();
}

/// The open room holding one message, Sam's, with an 800 by 600 picture,
/// which shows smaller: a copy the window makes. That copy made.
fn a_picture_shown(app: &mut App) -> Arc<backcord_core::chat::Picture> {
    use backcord_core::chat::{Attachment, ChatMessage, Picture, Pixels, Placement};
    let picture = Arc::new(Picture {
        width: 800,
        height: 600,
        rgba: Pixels::new(800, 600, vec![128; 800 * 600 * 4]),
        ..Default::default()
    });
    let shown = picture.clone();
    change(app, |state| {
        state.messages = Arc::new(vec![Arc::new(ChatMessage {
            item: "i0".into(),
            author: "Sam".into(),
            attachments: vec![Attachment {
                name: "a.png".into(),
                size: None,
                image: true,
                dimensions: Some((800, 600)),
                preview: Some(shown),
                preview_failed: false,
                placeholder: None,
                shown_size: None,
                placement: Placement::Message,
                gif: None,
                spoiler: false,
                video: false,
                url: None,
                description: None,
                ..Default::default()
            }],
            ..Default::default()
        })]);
    });
    drop(app.view());
    app.win.pictures.fitter.borrow_mut().make_asked(&picture);
    drop(app.view());
    assert!(
        !app.win.pictures.fitter.borrow().is_empty(),
        "the copy kept"
    );
    picture
}

#[test]
fn a_large_picture_drawn_small_is_copied_off_the_views_thread() {
    use backcord_core::chat::{Picture, Pixels};
    let (app, _folder) = preview();
    let large = Arc::new(Picture {
        width: 2000,
        height: 2000,
        rgba: Pixels::new(2000, 2000, vec![200; 2000 * 2000 * 4]),
        ..Default::default()
    });
    let small = Arc::new(Picture {
        width: 128,
        height: 128,
        rgba: Pixels::new(128, 128, vec![200; 128 * 128 * 4]),
        ..Default::default()
    });
    let before = crate::perf::fits_in_view();
    assert!(
        app.ctx().fit(&large, 64, 64, true).is_none(),
        "its ground shows until the copy comes"
    );
    assert_eq!(
        crate::perf::fits_in_view(),
        before,
        "nothing scaled in the view"
    );
    app.win.pictures.fitter.borrow_mut().make_asked(&large);
    assert!(
        app.ctx().fit(&large, 64, 64, true).is_some(),
        "then the copy"
    );
    assert!(
        app.ctx().fit(&small, 32, 32, true).is_some(),
        "an avatar at once"
    );
    assert_eq!(crate::perf::fits_in_view(), before + 1);
}

/// Zoomed or resized, a large picture's copy at its new size is made off
/// the view's thread too: until it comes, the copy the last view drew
/// stands in, stretched, so its place never shows bare for a frame.
#[test]
fn a_picture_drawn_at_a_new_size_shows_its_last_copy_until_the_new_one_comes() {
    use backcord_core::chat::{Picture, Pixels};
    let (app, _folder) = preview();
    let large = Arc::new(Picture {
        width: 900,
        height: 600,
        rgba: Pixels::new(900, 600, vec![200; 900 * 600 * 4]),
        ..Default::default()
    });
    let pictures = &app.win.pictures;
    let view = |width: u32, height: u32| {
        let _view = pictures.view();
        app.ctx().fit(&large, width, height, false)
    };
    assert!(
        view(300, 200).is_none(),
        "drawn for the first time: its ground"
    );
    pictures.fitter.borrow_mut().make_asked(&large);
    let copy = view(300, 200).expect("its copy");
    // A step of the zoom: the copy at 315 by 210 is on its way.
    let size = |handle: Option<iced::advanced::image::Handle>| match handle {
        Some(iced::advanced::image::Handle::Rgba { width, height, .. }) => Some((width, height)),
        _ => None,
    };
    let stand_in = view(315, 210);
    assert_eq!(stand_in.as_ref().map(|handle| handle.id()), Some(copy.id()));
    assert_eq!(
        size(view(315, 210)),
        Some((300, 200)),
        "and in each view until the new one comes"
    );
    pictures.fitter.borrow_mut().make_asked(&large);
    assert_eq!(size(view(315, 210)), Some((315, 210)), "then the new one");
    assert_eq!(
        pictures.fitter.borrow().last_drawn(&large, false),
        Some((315, 210))
    );
    // Drawn whole at its own size, the picture itself stands in.
    let whole = view(900, 600).expect("its own pixels");
    assert_eq!(view(855, 570).map(|handle| handle.id()), Some(whole.id()));
    // Neither a much smaller copy nor one of another shape stands in: a
    // spoiler's blur isn't the picture, and stretched it would show.
    let _ = view(60, 40);
    pictures.fitter.borrow_mut().make_asked(&large);
    assert_eq!(size(view(60, 40)), Some((60, 40)));
    assert!(view(200, 133).is_none(), "from 60 by 40");
    pictures.fitter.borrow_mut().make_asked(&large);
    assert!(view(200, 133).is_some());
    assert!(view(200, 200).is_none(), "from 200 by 133");
}

/// Marks a room unread with `mentions` of this account.
fn unread(app: &mut App, id: &str, mentions: u64) {
    change(app, |state| {
        let room = state
            .rooms
            .iter_mut()
            .map(Arc::make_mut)
            .find(|room| room.id == id)
            .expect("the room");
        room.unread = mentions.max(1);
        room.mentions = mentions;
    });
}

/// The open room's messages made `count` long, each its own, the newest
/// last; returns their items.
fn long_history(app: &mut App, count: usize) -> Vec<String> {
    let mut items = Vec::new();
    change(app, |state| {
        let template = (*state.messages[0]).clone();
        let messages: Vec<_> = (0..count)
            .map(|index| {
                let item = format!("long-{index}");
                items.push(item.clone());
                Arc::new(backcord_core::chat::ChatMessage {
                    id: item.clone(),
                    item,
                    body: format!("Message number {index}"),
                    timestamp: template.timestamp + index as u64 * 600,
                    reply: None,
                    own: false,
                    reactions: Vec::new(),
                    attachments: Vec::new(),
                    ..template.clone()
                })
            })
            .collect();
        state.messages = Arc::new(messages);
    });
    items
}

/// Scrolls the timeline `pixels` up from where the window shows it, as
/// a touchpad does over it.
fn scroll_up(app: &mut App, pixels: f32) {
    let middle = Point::new(
        crate::rail::WIDTH + crate::sidebar::WIDTH + 200.0,
        app.window.height / 2.0,
    );
    interact(app, |ui| {
        ui.point_at(middle);
        ui.simulate(crate::widgets::swipe(pixels));
    });
}

/// The message at the view's top, and how far into it the view starts.
fn at_top(app: &App) -> (String, f32) {
    crate::timeline::scroll::reading(app).expect("reading earlier messages")
}

/// Messages like those of [`long_history`], numbered `from..to`.
fn numbered(app: &App, from: usize, to: usize) -> Vec<Arc<backcord_core::chat::ChatMessage>> {
    let template = app.client.state().messages.last().expect("a message");
    (from..to)
        .map(|index| {
            let item = format!("long-{index}");
            Arc::new(backcord_core::chat::ChatMessage {
                id: item.clone(),
                item,
                body: format!("Message number {index}"),
                timestamp: template.timestamp + 600,
                ..(**template).clone()
            })
        })
        .collect()
}

/// An animated custom emoji's picture, a GIF as Discord serves one,
/// decoded as the core decodes it.
fn animated_emoji() -> Arc<backcord_core::chat::Picture> {
    let gif = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testing/fixtures/gifs/hello.gif"
    ))
    .expect("the fixture");
    let picture = backcord_core::chat::decode_picture(&gif, 64, 64).expect("decoded");
    assert!(picture.animation.is_some(), "it moves");
    Arc::new(picture)
}

/// The window drawn once more, `now`: the moving pictures in view take
/// the frame due.
fn redraw(app: &App) {
    let mut ui = Simulator::with_size(Settings::default(), app.shell.frame, app.view());
    ui.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
        std::time::Instant::now(),
    ))]);
}

mod account_left;
mod account_lock;
mod alert_extras;
mod all_events;
mod arrange;
mod auto_purge;
mod automation_extras;
mod backy;
mod badges;
mod billing;
mod birthdays;
mod boost_ends;
mod botlogin;
mod call_comforts;
mod call_extras;
mod call_rules;
mod call_tools;
mod calls;
mod calls_glow;
mod calls_kept;
mod calls_menus;
mod calls_side;
mod calls_soundboard;
mod calls_tiles;
mod cards;
mod channel_extras;
mod channel_settings;
mod chat_export;
mod chat_extras;
mod chatwin;
mod compose_extras;
mod composing;
mod copy_rights;
mod crowd;
mod developer_tools;
mod devtools;
mod dialogs;
mod discord_changes;
mod dm_folders;
mod editor;
mod emojiplus;
mod event_batches;
mod every_setting;
mod favorites;
mod feature_list;
mod first_steps;
mod flicker;
mod fold_blocks;
mod frame_cost;
mod frame_guard;
mod fun_extras;
mod game_rules;
mod gif_tags;
mod guard_extras;
mod hardening;
mod header;
mod help;
mod hench_identity;
mod idle;
mod image_extras;
mod inbox_to_do;
mod inspect_tools;
mod key_screens;
mod keyboard;
mod labels;
mod larpcord;
mod link_dialogs;
mod localedit;
mod look_extras;
mod media;
mod media_wall;
mod menus;
mod message_changes;
mod message_log;
mod microphone_noise;
mod missed;
mod mod_board;
mod mod_view;
mod mute_topics;
mod navigation;
mod notify_plugins;
mod old_layouts;
mod on_air;
mod on_stream;
mod outside_services;
mod outside_window;
mod own_order;
mod panel_windows;
mod people;
mod permissions;
mod person_wall;
mod pickers;
mod place_tools;
mod plugin_audit;
mod plugin_batches;
mod pointer_moves;
mod polls;
mod predict;
mod profile_plugins;
mod quick_tools;
mod quiet_chats;
mod reading;
mod reply_chain;
mod reply_extras;
mod reporting;
mod role_check;
mod role_lists;
mod rows;
mod saved_replies;
mod screen_cost;
mod screen_reader;
mod search_speed;
mod seasons;
mod sendguard;
mod server;
mod server_dialogs;
mod server_list;
mod server_themes;
mod server_wallpapers;
mod settings;
mod settings_account;
mod settings_glow;
mod settings_plugins;
mod settings_search;
mod settings_themes;
mod settings_voice;
mod shell;
mod shop;
mod shortcuts;
mod signin;
mod small_screens;
mod small_tools;
mod sound_extras;
mod sound_maker;
mod split;
mod stream_draw;
mod stream_words;
mod switching;
mod sysplus_system;
mod system_tools;
mod text_extras;
mod theme_ways;
mod threads;
mod timeline;
mod translate;
mod trust;
mod tts_panel;
mod upscale;
mod vc_tools;
mod view_extras;
mod vim_keys;
mod ways_around;
mod web_extras;
mod whiteboard;
mod widgets;
mod wishlist;
mod writing;

/// The time now, in Unix milliseconds.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}
