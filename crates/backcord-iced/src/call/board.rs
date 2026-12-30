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
    Border, Color, Element, Length, Task,
    keyboard::{Key, Modifiers},
    widget::{button, container, row, text, tooltip},
};

use super::stage::{self, Pen, Straight};
use crate::{
    app::{App, Message},
    controls,
    look::Look,
    pictures::Icon,
    style::{hex, rounded},
    tile,
    widgets::press::{Role, press},
};

/// White over the bar's glass: a button chosen, and one under the pointer.
const CHOSEN: f32 = 0.26;
const POINTED: f32 = 0.14;
/// The ink of what has nothing to do now.
const IDLE: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.3);
/// Room for "50/50", so nothing moves as pages come.
const PAGE_ROOM: f32 = 46.0;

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
const WIDTHS: [(u16, f32, &str); 3] = [
    (4, 5.0, "Thin"),
    (9, 10.0, "Medium##size"),
    (22, 16.0, "Thick"),
];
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
    /// How the stroke under way goes to the stream.
    pub straight: Straight,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            pages: vec![Sheet::default()],
            page: 0,
            pen: FIRST,
            folded: false,
            comes: false,
            straight: Straight::default(),
        }
    }
}

impl Board {
    /// Takes in what the hand drew since the window last heard of it, which
    /// the stream has.
    fn catch_up(&mut self) {
        if let Some((spots, _)) = self.straight.shut() {
            let _told = self.pages[self.page].more(spots);
        }
    }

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
/// worker, and the call shows with its tile large, ready to draw on.
pub fn started(app: &mut App) {
    app.call.board.catch_up();
    app.client.dispatch(Action::GoToCall);
    app.video.zoom_to(stage::OWN_SCREEN, 1.0, (0.0, 0.0));
    // A tile that isn't there yet can't stay large (`stage::keep_focus`).
    app.call.board.comes = app.client.state().voice.sharing.is_none();
    app.call.focus = Some(stage::Focus::OwnScreen);
    let page = app.call.board.sheet().shown();
    app.client.dispatch(Action::Voice(Command::Board(page)));
}

/// After the call changed: the whiteboard asked for is there, and large.
pub fn follow(app: &mut App) {
    if !shared(app) {
        app.call.board.catch_up();
    }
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
    board.catch_up();
    let page = board.page;
    let begins = matches!(event, Event::Begin(_));
    let draws = begins || matches!(event, Event::More(_));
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
    if draws {
        // The rest of the stroke needs no message.
        let tells = app
            .client
            .tells_ink(|spots| Command::Board(Edit::More(spots)));
        app.call.board.straight.open(tells);
    }
    let synced = app.sync();
    if begins {
        // Out of the composer: the keys undo here from now on.
        return Task::batch([synced, no_field()]);
    }
    synced
}

/// Takes the keys out of the field that has them.
pub fn no_field() -> Task<Message> {
    iced::widget::operation::focus(crate::app::NOBODY)
}

/// Its tools show, whole, over its large tile.
pub fn tools_shown(app: &App) -> bool {
    let sharing = app.client.state().voice.sharing.as_ref();
    let showing = sharing.map(|sharing| sharing.showing);
    showing.is_some_and(|showing| showing.board && !showing.paused) && !app.call.board.folded
}

/// Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y while the whiteboard is large, or the pen
/// out over the stream; none for any other key, or with neither.
pub fn key(app: &mut App, key: &Key, modifiers: Modifiers) -> Option<Task<Message>> {
    if !modifiers.command() || modifiers.alt() || modifiers.logo() {
        return None;
    }
    let Key::Character(letter) = key else {
        return None;
    };
    let press = match (letter.to_lowercase().as_str(), modifiers.shift()) {
        ("z", false) => Press::Undo,
        ("z", true) | ("y", false) => Press::Redo,
        _ => return None,
    };
    if !stage::stage_shown(app) {
        return None;
    }
    if stage::draw::at_hand(app) {
        return Some(stage::draw::update(app, stage::draw::Event::Press(press)));
    }
    let sharing = app.client.state().voice.sharing.as_ref();
    let showing = sharing.map(|sharing| sharing.showing);
    let drawn_on = showing.is_some_and(|showing| showing.board && !showing.paused)
        && app.call.focus == Some(stage::Focus::OwnScreen);
    drawn_on.then(|| update(app, Event::Press(press)))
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

/// One of the bar's round buttons around `inner`: washed in white while it's
/// `chosen`, and with `ring` round it; without a `message` it does nothing,
/// in its place all the same.
fn round<'a, M: Clone + 'a>(
    look: Look<'a>,
    label: &'static str,
    inner: impl Into<Element<'a, M>>,
    (role, chosen, ring): (Role, bool, f32),
    message: Option<M>,
) -> Element<'a, M> {
    let radius = tile::BUTTON / 2.0;
    let face = button(container(inner).center(Length::Fill))
        .padding(0)
        .width(tile::BUTTON)
        .height(tile::BUTTON)
        .on_press_maybe(message.clone())
        .style(move |_, status| button::Style {
            background: Some(wash(chosen, controls::lights(status)).into()),
            border: Border {
                color: Color::WHITE,
                width: ring,
                radius: radius.into(),
            },
            ..Default::default()
        });
    let face = press(label, role, Color::WHITE, message)
        .round(radius, -1.0)
        .wrap(face);
    tooltip(
        face,
        controls::tip(look.theme, label),
        tooltip::Position::Bottom,
    )
    .gap(6)
    .into()
}

/// A button's ground: white alone, whatever the theme's accent is.
fn wash(chosen: bool, pointed: bool) -> Color {
    let white = |alpha| Color {
        a: alpha,
        ..Color::WHITE
    };
    if chosen {
        white(CHOSEN)
    } else if pointed {
        white(POINTED)
    } else {
        Color::TRANSPARENT
    }
}

/// A button with an icon, greyed without a `message`.
pub(super) fn icon<'a, M: Clone + 'a>(
    look: Look<'a>,
    icon: Icon,
    label: &'static str,
    chosen: bool,
    message: Option<M>,
) -> Element<'a, M> {
    let ink = if message.is_some() {
        Color::WHITE
    } else {
        IDLE
    };
    let glyph = look.glyph(icon, 20, ink).boxed(tile::BUTTON);
    round(look, label, glyph, (Role::Button, chosen, 0.0), message)
}

/// A choice drawn as a dot `across` wide in `ink`, ringed while chosen if
/// it's a colour.
fn dot<'a, M: Clone + 'a>(
    look: Look<'a>,
    label: &'static str,
    (ink, across): (Color, f32),
    (chosen, colour): (bool, bool),
    message: M,
) -> Element<'a, M> {
    let dot = container(iced::widget::Space::new().width(across).height(across)).style(move |_| {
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
    let ring = if chosen && colour { 1.5 } else { 0.0 };
    let look_of = (Role::Option { chosen }, chosen, ring);
    round(look, label, dot, look_of, Some(message))
}

/// The tools, the colours, the widths, undo, redo and clear, as round
/// buttons for [`glass`]: for the whiteboard, and for whatever else is drawn
/// on with a [`Pen`] and a [`Sheet`]. All are always there, each in its
/// place; what has nothing to do is greyed.
pub fn tools<'a, M: Clone + 'a>(
    look: Look<'a>,
    pen: Pen,
    sheet: &Sheet,
    message: impl Fn(Press) -> M,
) -> Vec<Element<'a, M>> {
    let mut buttons = Vec::new();
    for (tool, glyph, label) in TOOLS {
        let press = message(Press::Tool(tool));
        buttons.push(icon(look, glyph, tr(label), pen.tool == tool, Some(press)));
    }
    for (colour, label) in COLOURS {
        let chosen = pen.tool != Tool::Eraser && pen.colour == colour;
        let ink = (hex(colour), 18.0);
        let press = message(Press::Colour(colour));
        buttons.push(dot(look, tr(label), ink, (chosen, true), press));
    }
    for (width, across, label) in WIDTHS {
        let chosen = pen.width == width;
        let press = message(Press::Width(width));
        let ink = (Color::WHITE, across);
        buttons.push(dot(look, tr(label), ink, (chosen, false), press));
    }
    for (able, glyph, label, press) in [
        (sheet.can_undo(), Icon::Undo, "Undo", Press::Undo),
        (sheet.can_redo(), Icon::Redo, "Redo", Press::Redo),
        (!sheet.is_empty(), Icon::Trash, "Clear", Press::Clear),
    ] {
        let press = able.then(|| message(press));
        buttons.push(icon(look, glyph, tr(label), false, press));
    }
    buttons
}

/// The bar the buttons are on, `width` wide at most.
pub(super) fn glass(buttons: Vec<Element<'_, Message>>, width: f32) -> Element<'_, Message> {
    let bar = container(row(buttons).spacing(1).wrap().vertical_spacing(2))
        .padding(4)
        .max_width(width)
        .style(|_| rounded(tile::GLASS, 20));
    iced::widget::opaque(bar)
}

/// The bar over the whiteboard's large tile, `width` wide at most.
pub fn bar(app: &App, width: f32) -> Element<'_, Message> {
    let look = app.look();
    let board = &app.call.board;
    let told = |event| Message::Call(super::Event::Board(event));
    let round =
        |glyph, label, event: Option<Event>| icon(look, glyph, label, false, event.map(told));
    if board.folded {
        let shows = round(Icon::Pencil, tr("Show tools"), Some(Event::Fold(false)));
        return glass(vec![shows], width);
    }
    let press = |press| told(Event::Press(press));
    let mut buttons = tools(look, board.pen, board.sheet(), press);
    let before = (board.page > 0).then_some(Event::Page(false));
    buttons.push(round(Icon::ChevronLeft, tr("Previous page"), before));
    let (page, pages) = (board.page + 1, board.pages.len());
    let said = text(format!("{page}/{pages}"))
        .size(13)
        .color(Color::WHITE)
        .wrapping(text::Wrapping::None);
    let said = container(said)
        .width(PAGE_ROOM)
        .height(tile::BUTTON)
        .center_x(PAGE_ROOM)
        .center_y(tile::BUTTON);
    let whole = controls::tip(look.theme, t(format!("Page {page} of {pages}")));
    let said = tooltip(said, whole, tooltip::Position::Bottom).gap(6);
    buttons.push(said.into());
    let (glyph, label) = if page == pages {
        (Icon::Plus, tr("New page"))
    } else {
        (Icon::ChevronRight, tr("Next page"))
    };
    let after = board.goes_on().then_some(Event::Page(true));
    buttons.push(round(glyph, label, after));
    buttons.push(round(
        Icon::Download,
        tr("Save as picture"),
        Some(Event::Save),
    ));
    buttons.push(round(
        Icon::ChevronUp,
        tr("Hide tools"),
        Some(Event::Fold(true)),
    ));
    glass(buttons, width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_is_lit_in_white_alone() {
        for (chosen, pointed) in [(true, false), (true, true), (false, true)] {
            let Color { r, g, b, a } = wash(chosen, pointed);
            assert_eq!((r, g, b), (1.0, 1.0, 1.0));
            assert!(a > 0.0 && a < 0.5);
        }
        assert_eq!(wash(false, false).a, 0.0);
        assert!(wash(true, false).a > wash(false, true).a);
    }
}
