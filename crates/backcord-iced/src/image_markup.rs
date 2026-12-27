//! Edit Image: a picture waiting to go with the next message, from Modify
//! Attachment's Crop and Rotate: cut to a part, turned and mirrored, and
//! with Image Markup, in Plugins, parts covered with a mosaic and frames
//! and arrows drawn on it. Save writes the picture as a
//! PNG beside nothing of the original, and it takes the original's place
//! among the files waiting. The marks are the core's (`image_extras.rs` there),
//! drawn on a small copy as they're made and on the whole picture at Save.

use std::{path::PathBuf, sync::Arc};

use backcord_core::application::Action;
use backcord_core::image_extras::{Mark, Marked, Sheet, Turn};
use backcord_iced_kit::i18n::tr;
use iced::{
    Color, Element, Length, Point, Rectangle, Size, Task, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        image::{self as raster, Handle},
        layout, mouse, renderer,
        widget::{Tree, tree},
    },
    widget::{Space, button, container, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    dialog::buttons,
    form,
};

type Renderer = iced::Renderer;

/// The most room the picture has in the dialog, and the small copy's side.
const ROOM: Size = Size::new(720.0, 460.0);
const SMALL: u32 = 1280;
/// The folder of the system's temporary one the edited pictures wait in,
/// for their upload.
pub(crate) const FOLDER: &str = "backcord-markup";
/// The colours a frame or an arrow is drawn in.
pub const COLOURS: [[u8; 3]; 6] = [
    [237, 66, 69],
    [254, 231, 92],
    [87, 242, 135],
    [88, 101, 242],
    [255, 255, 255],
    [0, 0, 0],
];

/// The dialog while it's open.
pub struct Shown {
    pub aside: bool,
    pub index: usize,
    pub path: PathBuf,
    pub name: String,
    spoiler: bool,
    /// Its description (alt text), which the marked picture keeps.
    description: String,
    /// What Modify Attachment, which it opened from, had written and not
    /// saved: it goes with the edited picture, or the dialog comes back
    /// with it.
    written: Option<crate::modify_attachment::Shown>,
    /// The small copy the marks are tried on; none until it's read.
    small: Option<Arc<Sheet>>,
    /// The small copy with the marks, as last drawn, and the number of the
    /// drawing asked for last: an earlier one that comes late isn't shown.
    drawn: Option<Preview>,
    round: u64,
    pub marks: Vec<Marked>,
    /// How the picture under them is turned; they're placed on it turned.
    pub turn: Turn,
    pub tool: Mark,
    pub colour: [u8; 3],
    /// Why it can't be marked, or that it's being saved.
    pub note: Option<&'static str>,
    saving: bool,
}

/// The small copy with the marks, turned as `turn` says.
#[derive(Clone, Debug)]
pub struct Preview {
    handle: Handle,
    size: Size,
    turn: Turn,
}

impl Preview {
    fn of(small: &Sheet, turn: Turn, marks: &[Marked]) -> Self {
        let sheet = small.turned(turn).with(marks);
        let (width, height) = sheet.size();
        Self {
            handle: crate::paint::straight_handle(width, height, sheet.rgba()),
            size: Size::new(width as f32, height as f32),
            turn,
        }
    }
}

/// The drawings asked for, numbered.
static ROUNDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Clone, Debug)]
pub enum Event {
    /// A tile's brush: the file at this place of the next message, the
    /// thread beside's with `true`.
    Open(bool, usize),
    /// Its small copy, read.
    Opened(PathBuf, Option<Arc<Sheet>>),
    /// The small copy drawn with the marks, by its number.
    Redrawn(u64, Option<Preview>),
    Close,
    Tool(Mark),
    Colour([u8; 3]),
    /// A drag over the picture ended: from where to where, as fractions
    /// of its sides.
    Drawn((f32, f32), (f32, f32)),
    /// A quarter clockwise; mirrored left to right.
    Rotate,
    Flip,
    Undo,
    Reset,
    Save,
    /// Where the marked picture was written.
    Saved(PathBuf, Option<PathBuf>),
}

fn message(event: Event) -> Message {
    Message::ImageExtras(crate::image_extras::Event::Markup(event))
}

/// The marks but the crops, which the small copy shows as an outline.
fn drawn_marks(marks: &[Marked]) -> Vec<Marked> {
    marks
        .iter()
        .filter(|marked| marked.mark != Mark::Crop)
        .copied()
        .collect()
}

impl Shown {
    /// The small copy drawn again with the marks, off the window's thread:
    /// a mosaic over all of it takes a while. The one before shows till then.
    fn redraw(&mut self) -> Task<Message> {
        let Some(small) = self.small.clone() else {
            return Task::none();
        };
        self.round = ROUNDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let (round, turn, marks) = (self.round, self.turn, drawn_marks(&self.marks));
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || Preview::of(&small, turn, &marks))
                    .await
                    .ok()
            },
            move |drawn| message(Event::Redrawn(round, drawn)),
        )
    }

    /// Whether the copy drawn is turned as the marks are by now: they're
    /// placed on it only then.
    fn settled(&self) -> bool {
        self.drawn
            .as_ref()
            .is_none_or(|drawn| drawn.turn == self.turn)
    }

    /// The part it's cut to, if it is.
    fn crop(&self) -> Option<Marked> {
        self.marks
            .iter()
            .rev()
            .find(|marked| marked.mark == Mark::Crop)
            .copied()
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Open(aside, index) => {
            let state = app.client.state();
            let staged = if aside {
                state.aside_staged()
            } else {
                state.staged()
            };
            let Some(file) = staged.get(index).filter(|file| file.image) else {
                return Task::none();
            };
            let path = file.path.clone();
            let (mut name, mut description, mut spoiler) =
                (file.name.clone(), file.description.clone(), file.spoiler);
            let written = crate::modify_attachment::set_aside(app, &path);
            if let Some(written) = &written {
                // An empty name keeps the file's, as Save there does.
                if !written.name.trim().is_empty() {
                    name.clone_from(&written.name);
                }
                description.clone_from(&written.description);
                spoiler = written.spoiler;
            }
            app.image_extras.markup = Some(Shown {
                aside,
                index,
                path: path.clone(),
                name,
                spoiler,
                description,
                written,
                small: None,
                drawn: None,
                round: 0,
                marks: Vec::new(),
                turn: Turn::default(),
                tool: Mark::Crop,
                colour: COLOURS[0],
                note: None,
                saving: false,
            });
            let read = path.clone();
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        Sheet::open(&read).map(|sheet| Arc::new(sheet.fitted(SMALL)))
                    })
                    .await
                    .ok()
                    .flatten()
                },
                move |small| message(Event::Opened(path, small)),
            )
        }
        Event::Opened(path, small) => {
            if let Some(shown) = app
                .image_extras
                .markup
                .as_mut()
                .filter(|shown| shown.path == path)
            {
                if small.is_none() {
                    shown.note = Some("BACKCORD can't draw on this picture.");
                }
                shown.small = small;
                return shown.redraw();
            }
            Task::none()
        }
        Event::Redrawn(round, drawn) => {
            if let Some(shown) = app
                .image_extras
                .markup
                .as_mut()
                .filter(|shown| shown.round == round)
            {
                if drawn.is_none() {
                    shown.note = Some("BACKCORD can't draw on this picture.");
                }
                shown.drawn = drawn;
            }
            Task::none()
        }
        Event::Close => close(app),
        Event::Tool(tool) => {
            if let Some(shown) = &mut app.image_extras.markup {
                shown.tool = tool;
            }
            Task::none()
        }
        Event::Colour(colour) => {
            if let Some(shown) = &mut app.image_extras.markup {
                shown.colour = colour;
            }
            Task::none()
        }
        Event::Drawn(from, to) => {
            if let Some(shown) = app
                .image_extras
                .markup
                .as_mut()
                .filter(|shown| !shown.saving && shown.settled())
            {
                // A click that went nowhere marks nothing.
                if (from.0 - to.0).abs() < 0.005 && (from.1 - to.1).abs() < 0.005 {
                    return Task::none();
                }
                shown.marks.push(Marked {
                    mark: shown.tool,
                    from,
                    to,
                    colour: shown.colour,
                });
                if shown.tool != Mark::Crop {
                    return shown.redraw();
                }
            }
            Task::none()
        }
        Event::Rotate => {
            if let Some(shown) = app
                .image_extras
                .markup
                .as_mut()
                .filter(|shown| !shown.saving)
            {
                shown.turn = shown.turn.rotated();
                for marked in &mut shown.marks {
                    *marked = marked.rotated();
                }
                return shown.redraw();
            }
            Task::none()
        }
        Event::Flip => {
            if let Some(shown) = app
                .image_extras
                .markup
                .as_mut()
                .filter(|shown| !shown.saving)
            {
                shown.turn = shown.turn.flipped();
                for marked in &mut shown.marks {
                    *marked = marked.flipped();
                }
                return shown.redraw();
            }
            Task::none()
        }
        Event::Undo => {
            if let Some(shown) = app
                .image_extras
                .markup
                .as_mut()
                .filter(|shown| !shown.saving)
            {
                shown.marks.pop();
                return shown.redraw();
            }
            Task::none()
        }
        Event::Reset => {
            if let Some(shown) = app
                .image_extras
                .markup
                .as_mut()
                .filter(|shown| !shown.saving)
            {
                shown.marks.clear();
                shown.turn = Turn::default();
                return shown.redraw();
            }
            Task::none()
        }
        Event::Save => {
            let Some(shown) = app
                .image_extras
                .markup
                .as_mut()
                .filter(|shown| !shown.saving && shown.small.is_some())
            else {
                return Task::none();
            };
            if shown.marks.is_empty() && shown.turn == Turn::default() {
                return close(app);
            }
            shown.saving = true;
            shown.note = Some("Saving…");
            let (path, name, marks) = (shown.path.clone(), shown.name.clone(), shown.marks.clone());
            let turn = shown.turn;
            let folder = std::env::temp_dir().join(FOLDER);
            let from = path.clone();
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        Sheet::open(&from)?
                            .into_turned(turn)
                            .with(&marks)
                            .save(&folder, &name)
                    })
                    .await
                    .ok()
                    .flatten()
                },
                move |written| message(Event::Saved(path, written)),
            )
        }
        Event::Saved(path, written) => {
            let Some(shown) = app.image_extras.markup.take_if(|shown| shown.path == path) else {
                // Closed meanwhile: nothing will send it.
                if let Some(written) = written {
                    discard(&written);
                }
                return Task::none();
            };
            let Some(written) = written else {
                app.image_extras.markup = Some(Shown {
                    saving: false,
                    note: Some("BACKCORD couldn't save the picture."),
                    ..shown
                });
                return Task::none();
            };
            replace(app, &shown, written.clone());
            let waits = |app: &App, path: &std::path::Path| {
                let state = app.client.state();
                state
                    .staged()
                    .iter()
                    .chain(state.aside_staged())
                    .any(|file| file.path == path)
            };
            // The one that doesn't go: the picture just made, or an earlier
            // one of these it took the place of.
            if !waits(app, &written) {
                discard(&written);
            } else if shown.path.starts_with(std::env::temp_dir().join(FOLDER))
                && !waits(app, &shown.path)
            {
                discard(&shown.path);
            }
            let synced = app.sync();
            // A ZIP password typed before is still to be used.
            let again = shown
                .written
                .and_then(|before| crate::modify_attachment::reopen(app, before, &written));
            let focus = match again {
                Some(focus) => focus,
                None => crate::composer::refocus(app),
            };
            Task::batch([synced, focus])
        }
    }
}

/// Closes it with the picture as it was: Modify Attachment comes back when
/// something written there isn't saved.
fn close(app: &mut App) -> Task<Message> {
    let shown = app.image_extras.markup.take();
    app.modify_attachment = shown.and_then(|shown| shown.written);
    if app.modify_attachment.is_some() {
        return Task::none();
    }
    crate::composer::refocus(app)
}

/// Deletes an edited picture nothing will send, and the folder made for it.
fn discard(written: &std::path::Path) {
    std::fs::remove_file(written).ok();
    // Only an empty one goes.
    if let Some(folder) = written.parent() {
        std::fs::remove_dir(folder).ok();
    }
}

/// The marked picture takes the original's place among the files waiting,
/// covered as it was.
fn replace(app: &mut App, shown: &Shown, written: PathBuf) {
    let staged = |app: &App| {
        let state = app.client.state();
        if shown.aside {
            state.aside_staged().len()
        } else {
            state.staged().len()
        }
    };
    let still = {
        let state = app.client.state();
        let files = if shown.aside {
            state.aside_staged()
        } else {
            state.staged()
        };
        files
            .get(shown.index)
            .is_some_and(|file| file.path == shown.path)
    };
    if !still {
        return;
    }
    let before = staged(app);
    if shown.aside {
        app.client.dispatch(Action::UnstageAside(shown.index));
        app.client.dispatch(Action::StageAside(vec![written]));
    } else {
        app.client.dispatch(Action::Unstage(shown.index));
        app.client.dispatch(Action::Stage(vec![written]));
    }
    // An empty name keeps the marked file's own, made of the original's.
    let mut name = String::new();
    // The marked one couldn't go (a PNG can be larger than the room takes):
    // the original stays, and the notice says why.
    if staged(app) != before {
        let why = app.client.state().notice.clone();
        let original = vec![shown.path.clone()];
        app.client.dispatch(if shown.aside {
            Action::StageAside(original)
        } else {
            Action::Stage(original)
        });
        if why.is_some() {
            app.client.app.state.notice = why;
        }
        if staged(app) != before {
            return;
        }
        name.clone_from(&shown.name);
    }
    // It came last: back to where the original was.
    for index in (shown.index + 1..before).rev() {
        app.client.dispatch(Action::MoveStaged {
            aside: shown.aside,
            index,
            later: false,
        });
    }
    // Covered and described as the original was.
    if shown.spoiler || !shown.description.is_empty() || !name.is_empty() {
        app.client.dispatch(Action::ModifyStaged {
            aside: shown.aside,
            index: shown.index,
            name,
            description: shown.description.clone(),
            spoiler: shown.spoiler,
        });
    }
}

/// The dialog, while it's open.
pub fn view<'a>(shown: Option<&'a Shown>, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let shown = shown?;
    let theme = ctx.look.theme;
    // Image Markup, in Plugins, draws on it too.
    let draws = crate::image_extras::markup(&ctx.layout.prefs);
    let title = if draws {
        tr("Image Markup")
    } else {
        tr("Edit Image")
    };
    let mut body = vec![ctx.look.dialog_head(title, message(Event::Close))];
    let tool = |label: &'static str, mark: Mark| -> Element<'a, Message> {
        action(
            theme,
            tr(label),
            if shown.tool == mark {
                Kind::Primary
            } else {
                Kind::Plain
            },
            Some(message(Event::Tool(mark))),
        )
        .small()
        .into()
    };
    let turns = !shown.saving && shown.small.is_some();
    let turn = |icon, label: &'static str, event: Event| {
        ctx.look
            .icon_button::<Message>(icon, tr(label), turns.then(|| message(event)))
            .size(32.0, 20)
    };
    let mut tools = row![].spacing(6).align_y(iced::Alignment::Center);
    if draws {
        tools = tools
            .push(tool("Crop", Mark::Crop))
            .push(tool("Mosaic", Mark::Blur))
            .push(tool("Box", Mark::Frame))
            .push(tool("Arrow", Mark::Arrow));
    }
    tools = tools
        .push(turn(crate::pictures::Icon::Rotate, "Rotate", Event::Rotate))
        .push(turn(crate::pictures::Icon::Flip, "Flip", Event::Flip));
    if matches!(shown.tool, Mark::Frame | Mark::Arrow) {
        for colour in COLOURS {
            let ink = Color::from_rgb8(colour[0], colour[1], colour[2]);
            let edge = if shown.colour == colour {
                theme.text
            } else {
                theme.edge
            };
            tools = tools.push(
                button(Space::new().width(18).height(18))
                    .padding(0)
                    .on_press(message(Event::Colour(colour)))
                    .style(move |_, _| button::Style {
                        background: Some(ink.into()),
                        border: iced::Border {
                            color: edge,
                            width: 2.0,
                            radius: 9.0.into(),
                        },
                        ..button::Style::default()
                    })
                    .by_keys_as(
                        format!("#{:02X}{:02X}{:02X}", colour[0], colour[1], colour[2]),
                        crate::widgets::press::Role::Option {
                            chosen: shown.colour == colour,
                        },
                        theme.text,
                        true,
                    ),
            );
        }
    }
    body.push(tools.into());
    match &shown.drawn {
        Some(Preview { handle, size, .. }) => {
            let scale = (ROOM.width / size.width)
                .min(ROOM.height / size.height)
                .min(1.0);
            let fitted = Size::new(
                (size.width * scale).round().max(1.0),
                (size.height * scale).round().max(1.0),
            );
            let area: Element<'a, Message> = Element::new(Area {
                handle: handle.clone(),
                size: fitted,
                tool: shown.tool,
                crop: shown
                    .crop()
                    .filter(|_| shown.settled())
                    .map(|crop| (crop.from, crop.to)),
                ink: Color::from_rgb8(shown.colour[0], shown.colour[1], shown.colour[2]),
                on_drawn: Box::new(|from, to| message(Event::Drawn(from, to))),
            });
            body.push(
                container(area)
                    .width(Length::Fill)
                    .align_x(iced::Alignment::Center)
                    .into(),
            );
        }
        None if shown.note.is_none() => body.push(form::note(theme, tr("Loading…"))),
        None => {}
    }
    if let Some(note) = shown.note {
        body.push(form::note(theme, tr(note)));
    } else {
        body.push(
            text(tr(match shown.tool {
                Mark::Crop => "Drag over the part to keep. The rest is cut away when you save.",
                Mark::Blur => "Drag over a part to cover it with a mosaic.",
                Mark::Frame => "Drag to draw a box.",
                Mark::Arrow => "Drag from the arrow's tail to its tip.",
            }))
            .size(12)
            .color(theme.muted)
            .into(),
        );
    }
    let idle = !shown.saving;
    let marked = !shown.marks.is_empty() && idle;
    let changed = marked || (idle && shown.turn != Turn::default());
    body.push(buttons([
        action(
            theme,
            tr("Undo"),
            Kind::Plain,
            marked.then(|| message(Event::Undo)),
        )
        .into(),
        action(
            theme,
            tr("Reset"),
            Kind::Plain,
            changed.then(|| message(Event::Reset)),
        )
        .into(),
        action(
            theme,
            tr("Cancel"),
            Kind::Plain,
            Some(message(Event::Close)),
        )
        .into(),
        action(
            theme,
            tr("Save"),
            Kind::Primary,
            (idle && shown.small.is_some()).then(|| message(Event::Save)),
        )
        .into(),
    ]));
    Some(
        ctx.look
            .framed(body, ROOM.width + 48.0, message(Event::Close)),
    )
}

/// The picture in the dialog: a drag over it says from where to where,
/// as fractions of its sides, and shows as it goes; the part it's cut to
/// is outlined, the rest dimmed.
struct Area<'a> {
    handle: Handle,
    size: Size,
    tool: Mark,
    crop: Option<((f32, f32), (f32, f32))>,
    ink: Color,
    on_drawn: Box<dyn Fn(Share, Share) -> Message + 'a>,
}

/// A point of the picture, as fractions of its sides.
type Share = (f32, f32);

#[derive(Default)]
struct Drag {
    from: Option<Point>,
    to: Point,
}

fn share(at: Point, bounds: Rectangle) -> (f32, f32) {
    (
        ((at.x - bounds.x) / bounds.width).clamp(0.0, 1.0),
        ((at.y - bounds.y) / bounds.height).clamp(0.0, 1.0),
    )
}

/// The box between two points, whichever corners they are.
fn between(a: Point, b: Point) -> Rectangle {
    Rectangle::new(
        Point::new(a.x.min(b.x), a.y.min(b.y)),
        Size::new((a.x - b.x).abs(), (a.y - b.y).abs()),
    )
}

impl Widget<Message, Theme, Renderer> for Area<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(
            Length::Fixed(self.size.width),
            Length::Fixed(self.size.height),
        )
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Drag>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Drag::default())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(self.size)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let drag = tree.state.downcast_mut::<Drag>();
        let bounds = layout.bounds();
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(at) = cursor.position_over(bounds) {
                    drag.from = Some(at);
                    drag.to = at;
                    shell.capture_event();
                }
            }
            // The event's own position is the window's; the cursor's is where
            // this area lies, under BACKCORD's own title bar.
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if drag.from.is_some()
                    && let Some(at) = cursor.position()
                {
                    drag.to = at;
                    shell.request_redraw();
                }
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some(from) = drag.from.take() {
                    shell.publish((self.on_drawn)(share(from, bounds), share(drag.to, bounds)));
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Crosshair
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        use iced::advanced::image::Renderer as _;
        let drag = tree.state.downcast_ref::<Drag>();
        let bounds = layout.bounds();
        renderer.draw_image(
            raster::Image {
                handle: self.handle.clone(),
                filter_method: raster::FilterMethod::Linear,
                rotation: iced::Radians(0.0),
                border_radius: iced::border::Radius::default(),
                opacity: 1.0,
                snap: true,
            },
            bounds,
            bounds,
        );
        let point = |(x, y): (f32, f32)| {
            Point::new(bounds.x + x * bounds.width, bounds.y + y * bounds.height)
        };
        let outline = |renderer: &mut Renderer, part: Rectangle, ink: Color| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: part,
                    border: iced::Border {
                        color: ink,
                        width: 2.0,
                        radius: 0.0.into(),
                    },
                    ..Default::default()
                },
                Color::TRANSPARENT,
            );
        };
        renderer.with_layer(bounds, |renderer| {
            // What a crop leaves out, dimmed: above, below, left and right.
            let dragging = drag
                .from
                .map(|from| between(from, drag.to))
                .and_then(|part| part.intersection(&bounds));
            let kept = match (self.tool, dragging) {
                (Mark::Crop, Some(part)) => Some(part),
                _ => self.crop.map(|(from, to)| between(point(from), point(to))),
            };
            if let Some(kept) = kept {
                let dim = Color::from_rgba8(0, 0, 0, 0.55);
                let right = kept.x + kept.width;
                let bottom = kept.y + kept.height;
                for part in [
                    Rectangle::new(
                        bounds.position(),
                        Size::new(bounds.width, kept.y - bounds.y),
                    ),
                    Rectangle::new(
                        Point::new(bounds.x, bottom),
                        Size::new(bounds.width, bounds.y + bounds.height - bottom),
                    ),
                    Rectangle::new(
                        Point::new(bounds.x, kept.y),
                        Size::new(kept.x - bounds.x, kept.height),
                    ),
                    Rectangle::new(
                        Point::new(right, kept.y),
                        Size::new(bounds.x + bounds.width - right, kept.height),
                    ),
                ] {
                    if part.width > 0.0 && part.height > 0.0 {
                        renderer.fill_quad(
                            renderer::Quad {
                                bounds: part,
                                ..Default::default()
                            },
                            dim,
                        );
                    }
                }
                outline(renderer, kept, Color::WHITE);
            }
            if let (Some(part), Some(_)) = (dragging, drag.from)
                && self.tool != Mark::Crop
            {
                let ink = match self.tool {
                    Mark::Blur => Color::WHITE,
                    _ => self.ink,
                };
                outline(renderer, part, ink);
                // An arrow's tip, where the pointer is.
                if self.tool == Mark::Arrow {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: Rectangle::new(
                                Point::new(drag.to.x - 5.0, drag.to.y - 5.0),
                                Size::new(10.0, 10.0),
                            ),
                            border: iced::Border::default().rounded(5.0),
                            ..Default::default()
                        },
                        ink,
                    );
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_discarded_picture_takes_only_its_own_empty_folder() {
        let folder = tempfile::tempdir().expect("a folder");
        let made = folder.path().join("made");
        std::fs::create_dir(&made).expect("made");
        let (one, other) = (made.join("a.png"), made.join("b.png"));
        std::fs::write(&one, b"a").expect("written");
        std::fs::write(&other, b"b").expect("written");
        discard(&one);
        assert!(!one.exists() && other.exists(), "the other stays");
        discard(&other);
        assert!(!made.exists());
    }

    /// On the CPU, which the tests draw with, a picture is BGRA.
    #[test]
    fn the_marked_copy_keeps_its_colours() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("red.png");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255]))
            .save(&path)
            .expect("written");
        let small = Sheet::open(&path).expect("a picture");
        let Handle::Rgba { pixels, .. } = Preview::of(&small, Turn::default(), &[]).handle else {
            panic!("not drawn");
        };
        assert_eq!(&pixels[..4], &[0, 0, 255, 255]);
    }

    #[test]
    fn a_drag_is_told_in_shares_of_the_picture() {
        let bounds = Rectangle::new(Point::new(100.0, 50.0), Size::new(400.0, 200.0));
        assert_eq!(share(Point::new(300.0, 100.0), bounds), (0.5, 0.25));
        assert_eq!(
            share(Point::new(0.0, 900.0), bounds),
            (0.0, 1.0),
            "held inside"
        );
        let part = between(Point::new(30.0, 40.0), Point::new(10.0, 70.0));
        assert_eq!(
            part,
            Rectangle::new(Point::new(10.0, 40.0), Size::new(20.0, 30.0))
        );
    }

    #[test]
    fn crops_are_outlined_not_drawn_on_the_small_copy() {
        let mark = |mark| Marked {
            mark,
            from: (0.0, 0.0),
            to: (0.5, 0.5),
            colour: COLOURS[0],
        };
        let drawn = drawn_marks(&[mark(Mark::Crop), mark(Mark::Frame), mark(Mark::Blur)]);
        assert_eq!(drawn.len(), 2);
        assert!(drawn.iter().all(|marked| marked.mark != Mark::Crop));
    }
}
