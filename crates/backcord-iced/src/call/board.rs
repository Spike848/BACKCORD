//! The whiteboard this account shares as its stream: its pages, what they're
//! drawn with, and the bar of tools over its tile. Everyone in the call
//! watches it as any stream; only this account draws. The pages live in
//! memory alone, until BACKCORD closes; "Save as picture" writes the one
//! shown. The strokes are `backcord_core`'s `ink.rs`, the worker's side
//! `stream_worker/board.rs`, and the drawing hand `stage/pad.rs`.

use backcord_core::{
    application::Action,
    ink::{self, Edit, Sheet, Spot, Stroke, Tool},
    stream_worker::{BOARD, PAPER},
    voice::Command,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Border, Color, Element, Length, Task,
    widget::{button, container, row, text, tooltip},
};

use super::stage::{self, Pen};
use crate::{
    app::{App, Message},
    controls,
    look::Look,
    pictures::Icon,
    style::{hex, rounded},
    tile,
    widgets::press::{Role, press},
};

/// The tools, in the bar's order.
const TOOLS: [(Tool, Icon, &str); 6] = [
    (Tool::Pen, Icon::Pencil, "Pen"),
    (Tool::Line, Icon::Slash, "Line"),
    (Tool::Arrow, Icon::ArrowRight, "Arrow"),
    (Tool::Rectangle, Icon::Square, "Rectangle"),
    (Tool::Ellipse, Icon::Circle, "Ellipse"),
    (Tool::Eraser, Icon::Eraser, "Eraser"),
];

const COLOURS: [(u32, &str); 7] = [
    (0x001E_1F22, "Black"),
    (0x002F_6FED, "Blue"),
    (0x0023_A55A, "Green"),
    (0x00F0_8A24, "Orange"),
    (0x009B_59D0, "Purple"),
    (0x00DA_373C, "Red"),
    (0x00FF_FFFF, "White"),
];

/// In thousandths of the picture's height, each with its dot's size in the
/// bar.
const WIDTHS: [(u16, f32, &str); 3] = [(4, 5.0, "Thin"), (9, 10.0, "Medium"), (22, 16.0, "Thick")];
/// How many times wider the eraser is than a pen as thick.
const RUBBER: u16 = 4;

/// The most pages there may be.
const PAGES: usize = 50;

/// What a press in the drawing tools does, for whatever is drawn on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Tool(Tool),
    Colour(u32),
    Width(u16),
    Undo,
    Redo,
    Clear,
}

/// The pen as it starts.
pub const FIRST: Pen = Pen {
    tool: Tool::Pen,
    colour: COLOURS[0].0,
    width: WIDTHS[1].0,
};

/// `pen` as it draws: an eraser is wider than a pen.
pub fn held(pen: Pen) -> Pen {
    let times = if pen.tool == Tool::Eraser { RUBBER } else { 1 };
    Pen {
        width: pen.width * times,
        ..pen
    }
}

/// Does `pressed` to `pen` or `sheet`; what changed on the sheet.
pub fn pressed(pen: &mut Pen, sheet: &mut Sheet, pressed: Press) -> Option<Edit> {
    match pressed {
        Press::Tool(tool) => pen.tool = tool,
        Press::Colour(colour) => {
            pen.colour = colour;
            // A colour is chosen to draw with it.
            if pen.tool == Tool::Eraser {
                pen.tool = Tool::Pen;
            }
        }
        Press::Width(width) => pen.width = width,
        Press::Undo => return sheet.undo(),
        Press::Redo => return sheet.redo(),
        Press::Clear => return sheet.clear(),
    }
    None
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A stroke on the page, whole or begun, and how it goes on.
    Begin(Stroke),
    More(Vec<Spot>),
    Press(Press),
    /// The page before or after, or a new one past the last.
    Page(bool),
    /// The bar shows whole, or folded into one button.
    Fold(bool),
    Save,
    /// Where it was saved; none when cancelled.
    Saved(Result<Option<String>, String>),
}

/// The whiteboard's pages.
pub struct Board {
    /// Never empty.
    pages: Vec<Sheet>,
    page: usize,
    pen: Pen,
    folded: bool,
    /// It was asked for with nothing shared yet: its tile is made large
    /// once there is one.
    comes: bool,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            pages: vec![Sheet::default()],
            page: 0,
            pen: FIRST,
            folded: false,
            comes: false,
        }
    }
}

impl Board {
    pub fn sheet(&self) -> &Sheet {
        &self.pages[self.page]
    }

    pub fn pen(&self) -> Pen {
        held(self.pen)
    }

    /// Whether there's a page after this one, or room for a new one: not
    /// after an empty last one.
    fn goes_on(&self) -> bool {
        let last = self.page + 1 == self.pages.len();
        !last || (self.pages.len() < PAGES && !self.sheet().is_empty())
    }

    fn turn(&mut self, on: bool) -> Option<Edit> {
        if on {
            if !self.goes_on() {
                return None;
            }
            self.pages[self.page].lift();
            self.page += 1;
            if self.page == self.pages.len() {
                self.pages.push(Sheet::default());
            }
        } else {
            let before = self.page.checked_sub(1)?;
            self.pages[self.page].lift();
            self.page = before;
        }
        Some(self.sheet().shown())
    }
}

/// This account shares the whiteboard now.
pub fn shared(app: &App) -> bool {
    let sharing = app.client.state().voice.sharing.as_ref();
    sharing.is_some_and(|sharing| sharing.showing.board)
}

/// The whiteboard was just asked for as the stream: the page goes to its
/// worker, and its tile is large, ready to draw on.
pub fn started(app: &mut App) {
    app.video.zoom_to(stage::OWN_SCREEN, 1.0, (0.0, 0.0));
    // A tile that isn't there yet can't stay large (`stage::keep_focus`).
    app.call.board.comes = app.client.state().voice.sharing.is_none();
    app.call.focus = Some(stage::Focus::OwnScreen);
    let page = app.call.board.sheet().shown();
    app.client.dispatch(Action::Voice(Command::Board(page)));
}

/// After the call changed: the whiteboard asked for is there, and large.
pub fn follow(app: &mut App) {
    let voice = &app.client.state().voice;
    if voice.active() && voice.sharing.is_none() {
        return;
    }
    if std::mem::take(&mut app.call.board.comes) && shared(app) {
        app.call.focus = Some(stage::Focus::OwnScreen);
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let board = &mut app.call.board;
    let page = board.page;
    let edit = match event {
        Event::Begin(stroke) => Some(board.pages[page].begin(stroke)),
        Event::More(spots) => board.pages[page].more(spots),
        Event::Press(press) => {
            // The wheel's zoom from before would keep the pen off the page.
            app.video.zoom_to(stage::OWN_SCREEN, 1.0, (0.0, 0.0));
            pressed(&mut board.pen, &mut board.pages[page], press)
        }
        Event::Page(on) => board.turn(on),
        Event::Fold(folded) => {
            board.folded = folded;
            None
        }
        Event::Save => {
            return save(board.sheet().strokes().to_vec(), page + 1);
        }
        Event::Saved(saved) => {
            let notice = match saved {
                Ok(None) => return Task::none(),
                Ok(Some(path)) => t(format!("Whiteboard saved to {path}")),
                Err(error) => t(error),
            };
            app.client.dispatch(Action::Notice(notice));
            return app.sync();
        }
    };
    let Some(edit) = edit.filter(|_| shared(app)) else {
        return Task::none();
    };
    app.client.dispatch(Action::Voice(Command::Board(edit)));
    app.sync()
}

/// Asks where, then draws the page there as a PNG, beside the window.
fn save(strokes: Vec<Stroke>, page: usize) -> Task<Message> {
    Task::perform(
        async move {
            let mut asked = crate::file_dialog::new()
                .set_title(tr("Save as picture"))
                .set_file_name(format!("{} {page}.png", tr("Whiteboard")))
                .add_filter(tr("Images"), &["png"]);
            if let Some(folder) = backcord_core::chat_export::downloads() {
                asked = asked.set_directory(folder);
            }
            let Some(file) = asked.save_file().await else {
                return Ok(None);
            };
            let path = file.path().to_owned();
            tokio::task::spawn_blocking(move || {
                let made = ink::png(&strokes, BOARD, PAPER)?;
                backcord_core::saved_files::write(&path, made)
                    .map(|()| Some(path.display().to_string()))
                    .map_err(|_| "Could not write the file. Choose another folder.".to_owned())
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()))
        },
        |saved| Message::Call(super::Event::Board(Event::Saved(saved))),
    )
}

/// `face`, a round button of the bar, lit round while it's `chosen`.
pub(super) fn lit<'a, M: 'a>(
    face: impl Into<Element<'a, M>>,
    chosen: bool,
    accent: Color,
) -> Element<'a, M> {
    let ground = if chosen { accent } else { Color::TRANSPARENT };
    container(face)
        .padding(2)
        .style(move |_| rounded(ground, 18))
        .into()
}

/// A choice drawn as a dot `across` wide in `ink`.
fn dot<'a, M: Clone + 'a>(
    look: Look<'a>,
    label: &'static str,
    (ink, across): (Color, f32),
    chosen: bool,
    message: M,
) -> Element<'a, M> {
    let theme = look.theme;
    let round =
        container(iced::widget::Space::new().width(across).height(across)).style(move |_| {
            container::Style {
                background: Some(ink.into()),
                border: Border {
                    color: Color::from_rgba(1.0, 1.0, 1.0, 0.45),
                    width: 1.0,
                    radius: (across / 2.0).into(),
                },
                ..Default::default()
            }
        });
    let face = button(container(round).center(Length::Fill))
        .padding(0)
        .width(tile::BUTTON)
        .height(tile::BUTTON)
        .on_press(message.clone())
        .style(|_, _| button::Style {
            background: Some(tile::GLASS.into()),
            border: Border::default().rounded(tile::BUTTON / 2.0),
            ..Default::default()
        });
    let keys = press(label, Role::Option { chosen }, Color::WHITE, Some(message));
    let face = keys.round(tile::BUTTON / 2.0, -1.0).wrap(face);
    lit(
        tooltip(face, controls::tip(theme, label), tooltip::Position::Bottom).gap(6),
        chosen,
        theme.accent,
    )
}

/// The tools, the colours, the widths, undo, redo and clear, as round glass
/// buttons to put in a row that wraps: for the whiteboard, and for whatever
/// else is drawn on with a [`Pen`] and a [`Sheet`].
pub fn tools<'a, M: Clone + 'a>(
    look: Look<'a>,
    pen: Pen,
    sheet: &Sheet,
    message: impl Fn(Press) -> M,
) -> Vec<Element<'a, M>> {
    let accent = look.theme.accent;
    let mut buttons = Vec::new();
    for (tool, icon, label) in TOOLS {
        let face = tile::glass_button(look, icon, tr(label), message(Press::Tool(tool)));
        buttons.push(lit(face, pen.tool == tool, accent));
    }
    for (colour, label) in COLOURS {
        let chosen = pen.tool != Tool::Eraser && pen.colour == colour;
        let ink = (hex(colour), 18.0);
        let press = message(Press::Colour(colour));
        buttons.push(dot(look, tr(label), ink, chosen, press));
    }
    for (width, across, label) in WIDTHS {
        let press = message(Press::Width(width));
        let ink = (Color::WHITE, across);
        buttons.push(dot(look, tr(label), ink, pen.width == width, press));
    }
    // What has nothing to do is left out rather than dead.
    for (shown, icon, label, press) in [
        (sheet.can_undo(), Icon::Undo, "Undo", Press::Undo),
        (sheet.can_redo(), Icon::Redo, "Redo", Press::Redo),
        (!sheet.is_empty(), Icon::Trash, "Clear", Press::Clear),
    ] {
        if shown {
            let face = tile::glass_button(look, icon, tr(label), message(press));
            buttons.push(lit(face, false, accent));
        }
    }
    buttons
}

/// The bar over the whiteboard's large tile, `width` wide at most.
pub fn bar(app: &App, width: f32) -> Element<'_, Message> {
    let look = app.look();
    let board = &app.call.board;
    let told = |event| Message::Call(super::Event::Board(event));
    let round = |icon, label, event| {
        lit(
            tile::glass_button(look, icon, label, told(event)),
            false,
            Color::TRANSPARENT,
        )
    };
    let mut buttons = Vec::new();
    if board.folded {
        buttons.push(round(Icon::Pencil, tr("Show tools"), Event::Fold(false)));
    } else {
        let press = |press| told(Event::Press(press));
        buttons = tools(look, board.pen, board.sheet(), press);
        if board.page > 0 {
            let before = Event::Page(false);
            buttons.push(round(Icon::ChevronLeft, tr("Previous page"), before));
        }
        if board.pages.len() > 1 {
            let (page, pages) = (board.page + 1, board.pages.len());
            let said = text(t(format!("Page {page} of {pages}")))
                .size(14)
                .color(Color::WHITE);
            buttons.push(
                container(said)
                    .height(tile::BUTTON + 4.0)
                    .padding([0, 6])
                    .align_y(Alignment::Center)
                    .into(),
            );
        }
        if board.goes_on() {
            let new = board.page + 1 == board.pages.len();
            let (icon, label) = if new {
                (Icon::Plus, tr("New page"))
            } else {
                (Icon::ChevronRight, tr("Next page"))
            };
            buttons.push(round(icon, label, Event::Page(true)));
        }
        buttons.push(round(Icon::Download, tr("Save as picture"), Event::Save));
        buttons.push(round(Icon::ChevronUp, tr("Hide tools"), Event::Fold(true)));
    }
    let tools = container(row(buttons).spacing(2).wrap().vertical_spacing(2))
        .padding(4)
        .max_width(width)
        .style(|_| rounded(tile::GLASS, 22));
    iced::widget::opaque(tools)
}
