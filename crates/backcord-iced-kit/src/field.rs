//! The composer's text field, and the picker's search field: a multi-line
//! field that grows with its text up to ten lines, then scrolls to keep the
//! caret in view. Enter sends and Shift+Enter breaks the line; with
//! suggestions over it, Up and Down move through them, Tab or Enter takes
//! one and Escape closes them. Mouse and keyboard selection (a click with
//! Shift held extends it), Ctrl+A, C, X and V, and undo (Ctrl+Z,
//! Ctrl+Shift+Z or Ctrl+Y) by typing runs. Text selected with the pointer
//! becomes the primary selection, which a middle click pastes at the
//! pointer (where the desktop has one, as X11 and Wayland do).
//!
//! iced's `text_editor` has none of the composer's keys, no undo, and draws
//! an input method's preedit as a box over the text at the caret (iced_winit
//! paints it over whatever is there), so this is a widget of its own on
//! iced's editor (`graphics::text::Editor`, cosmic-text's): the preedit goes
//! into the text at the caret, underlined, and comes out again before the
//! committed text goes in, so the draft, undo and the core never see it.
//!
//! A field given a spellcheck ([`Field::spelling`]) draws a wavy line under
//! each word it says is misspelled, but the one the caret is at the end of
//! while it has the keys, as that word is still being typed. A right click
//! puts the caret where it was, unless it's in the selection, so the menu
//! can offer the word's suggestions.
//!
//! The header's search box draws its filters as Discord's does: runs of the
//! text as pills, keys in semibold ([`Field::pills`]), and some removed
//! whole by Backspace or Delete at their edge or inside ([`Field::atoms`]).
//!
//! The composer's field may stand among other parts on its line, in a pill of
//! its own ([`Inline`]), as an app command's option does.

use std::{
    cell::RefCell,
    ops::Range,
    sync::Arc,
    time::{Duration, Instant},
};

use iced::{
    Border, Color, Element, Font, Length, Padding, Point, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, clipboard,
        graphics::text::{Editor, cosmic_text},
        image,
        input_method::{self, InputMethod},
        layout, mouse, renderer,
        text::{
            self, LineHeight, Wrapping,
            editor::{Action, Cursor, Edit, Editor as _, Motion, Position, Selection},
            highlighter::{self, Highlighter, PlainText},
        },
        widget::{Id, Tree, operation, tree},
    },
    keyboard::{self, key},
    window,
};

use iced_wgpu::swap::Shape;

mod inline;

pub use inline::Inline;

use crate::{
    bidi, field_emoji,
    field_markdown::Mark,
    fonts::{REGULAR, SEMIBOLD},
    widgets::parts,
};

type Renderer = iced::Renderer;

/// How many suggestions Page Up and Page Down go over.
pub const PAGE: i32 = 7;

/// What the field tells the app.
#[derive(Clone, Debug)]
pub enum Event {
    /// The text changed: the whole of it and the caret's byte offset.
    Edited(String, usize),
    /// The caret moved without an edit, to this byte offset.
    Moved(usize),
    /// Enter, with nothing over the composer to take it.
    Send,
    /// Up or Down with suggestions shown, one; or Page Up or Page Down,
    /// [`PAGE`].
    Step(i32),
    /// Tab or Enter with suggestions shown.
    Choose,
    /// Escape: closes suggestions, else what the app has open.
    Escape,
    /// Ctrl+E, as Discord's: the emoji picker.
    Emoji,
    /// A right click, at this place in the window.
    Menu(Point),
    /// Up in an empty composer: edit the last message.
    UpFromEmpty,
    /// Shift+Tab: into the messages, to step through them.
    UpToMessages,
    /// Ctrl+V in a field that takes files (`Field::pastes`): the app looks
    /// at the clipboard first, and pastes text itself.
    Paste,
    /// Ctrl+G, as Discord's: the GIF picker.
    Gifs,
    /// Ctrl+B, Ctrl+I or Ctrl+U in a field that shows Markdown
    /// (`Field::markdown`), as Discord's: the selection made bold, italic
    /// or underlined, or the marks put at the caret.
    Format(Format),
    /// Ctrl+Shift+V in a field that takes files (`Field::pastes`), as
    /// Discord's Paste as Plain Text: the clipboard's text alone.
    PastePlain,
    /// The field took the keys, or lost them.
    Focus(bool),
    /// Tab, or with `true` Shift+Tab, in a field that passes them on
    /// (`Field::tabs`): to the next or the last of an app command's options.
    Tab(bool),
    /// Backspace in an empty field that passes Tab on.
    BackFromEmpty,
    /// Left with the caret at the text's start (`true`), or Right at its
    /// end, in a field that passes Tab on: out of the text, to the option
    /// before or the next one's.
    Past(bool),
}

/// What a field's spellcheck asks of the app: the byte ranges of the
/// words of a text that are misspelled, and a number that changes whenever
/// what it says may have.
pub trait Spelling {
    fn misspelled(&self, text: &str) -> Vec<Range<usize>>;
    fn generation(&self) -> u64;
}

/// Keys a field leaves to the window, given whether text is selected in
/// it: the window's own shortcuts.
pub type Passes = fn(&keyboard::Key, keyboard::Modifiers, bool) -> bool;

/// How a run of typing is grouped for undo.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Insert,
    Delete,
    /// Pastes, cuts, line breaks, a picked mention: each its own step.
    Other,
}

/// What undo goes back to.
struct Snapshot {
    text: String,
    caret: usize,
}

struct Inner {
    editor: Editor,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// The last edit's kind and time; a new kind, a space after a word, or a
    /// pause of a second starts a new step.
    last: Option<(Kind, Instant)>,
    /// The input method's text, put into the editor at the caret: its first
    /// and last place, on one line.
    preedit: Option<(Position, Position)>,
    /// The height last laid out, for what opens over the composer.
    height: f32,
    /// The text has styled runs, which a layout without them undoes.
    styled: bool,
    reading: Reading,
    /// The misspelled words' byte ranges, and the spellcheck's generation
    /// and the text's ([`Reading::version`]) they were found for.
    misspelled: Vec<Range<usize>>,
    spelled: Option<(u64, u64)>,
    /// How far a one-line field's text is scrolled left, to keep the caret
    /// in view.
    scroll_x: f32,
}

/// The styled runs of a field's text, by byte offsets in it.
type Styled = Arc<Vec<(Range<usize>, Mark)>>;

/// The editor's text as a layout last read it, and what was read in it: a
/// layout comes with every view, and most find the text as it was.
#[derive(Default)]
struct Reading {
    text: String,
    /// Goes up as `text` changes.
    version: u64,
    /// The styled runs, with whether Markdown was read and the bold pills
    /// they're for.
    runs: Option<(bool, Vec<Range<usize>>, Styled)>,
}

impl Reading {
    /// Reads `editor`'s text again if it changed.
    fn follow(&mut self, editor: &Editor) {
        if self.holds(editor) {
            return;
        }
        self.text = whole(editor);
        self.version += 1;
        self.runs = None;
    }

    /// Whether `editor`'s text is the one read, as [`whole`] gives it.
    fn holds(&self, editor: &Editor) -> bool {
        let mut left = self.text.as_str();
        for (index, line) in editor.buffer().lines.iter().enumerate() {
            let rest = if index > 0 {
                left.strip_prefix('\n')
            } else {
                Some(left)
            };
            let Some(rest) = rest.and_then(|rest| rest.strip_prefix(line.text())) else {
                return false;
            };
            left = rest;
        }
        left.is_empty()
    }

    /// The runs of the text read that `pills` and, with `markdown`, its
    /// Markdown style.
    fn runs(&mut self, pills: &[Pill], markdown: bool) -> Styled {
        let bold: Vec<Range<usize>> = pills
            .iter()
            .filter(|pill| pill.bold)
            .map(|pill| pill.range.clone())
            .collect();
        if let Some((read, had, runs)) = &self.runs
            && *read == markdown
            && *had == bold
        {
            return runs.clone();
        }
        let mut runs: Vec<_> = bold
            .iter()
            .map(|range| held_range(&self.text, range))
            .filter(|range| fits(&self.text, range))
            .map(|range| (range, Mark::Key))
            .collect();
        if markdown {
            runs.extend(crate::field_markdown::runs(&self.text));
        }
        let runs = Arc::new(runs);
        self.runs = Some((markdown, bold, runs.clone()));
        runs
    }

    /// Lets go of the text, as the field takes another room's.
    fn forget(&mut self) {
        self.text = String::new();
        self.version += 1;
        self.runs = None;
    }
}

/// The composer's text and its history, which the app keeps per channel
/// (in the core's draft) and the widget edits in place.
pub struct Draft(RefCell<Inner>);

/// The most undo steps kept: a draft's, so a few KiB at most.
const STEPS: usize = 100;

impl Default for Draft {
    fn default() -> Self {
        Self(RefCell::new(Inner {
            editor: Editor::with_text(""),
            undo: Vec::new(),
            redo: Vec::new(),
            last: None,
            preedit: None,
            height: 48.0,
            styled: false,
            reading: Reading::default(),
            misspelled: Vec::new(),
            spelled: None,
            scroll_x: 0.0,
        }))
    }
}

/// The editor's text as it holds it, custom emoji as their placeholders.
fn whole(editor: &Editor) -> String {
    let mut text = String::new();
    for (index, line) in editor.buffer().lines.iter().enumerate() {
        if index > 0 {
            text.push('\n');
        }
        text.push_str(line.text());
    }
    text
}

/// The selected text, its custom emoji in Discord's form.
fn copied(editor: &Editor) -> Option<String> {
    editor.copy().map(|held| field_emoji::expand(&held))
}

/// A paste of `text`, its custom emoji as their pictures.
fn paste_of(text: &str) -> Edit {
    Edit::Paste(Arc::new(field_emoji::collapse(text)))
}

/// A position's byte offset in the whole text.
fn offset(editor: &Editor, position: Position) -> usize {
    let lines = &editor.buffer().lines;
    lines[..position.line.min(lines.len())]
        .iter()
        .map(|line| line.text().len() + 1)
        .sum::<usize>()
        + position.column
}

/// The position of a byte offset in the whole text.
fn position(text: &str, at: usize) -> Position {
    let at = at.min(text.len());
    let before = &text[..at];
    let line = before.matches('\n').count();
    let column = before.rfind('\n').map_or(at, |newline| at - newline - 1);
    Position { line, column }
}

impl Draft {
    /// The text, without any preedit.
    pub fn text(&self) -> String {
        field_emoji::expand(&whole(&self.0.borrow().editor))
    }

    /// The custom emoji in the text, by the characters that stand for them.
    pub fn emoji(&self) -> Vec<(char, field_emoji::Emoji)> {
        let mut found: Vec<(char, field_emoji::Emoji)> = Vec::new();
        for c in whole(&self.0.borrow().editor).chars() {
            if let Some(emoji) = field_emoji::of(c)
                && !found.iter().any(|(known, _)| *known == c)
            {
                found.push((c, emoji));
            }
        }
        found
    }

    pub fn is_empty(&self) -> bool {
        self.0.borrow().editor.is_empty()
    }

    /// The field's height as last laid out.
    pub fn height(&self) -> f32 {
        self.0.borrow().height
    }

    pub fn caret(&self) -> usize {
        let inner = self.0.borrow();
        let at = offset(&inner.editor, inner.editor.cursor().position);
        field_emoji::outward(&whole(&inner.editor), at)
    }

    /// The selected text.
    pub fn selection(&self) -> Option<String> {
        copied(&self.0.borrow().editor)
    }

    /// Where the selected text is, in bytes of the whole text; none when
    /// nothing is selected.
    pub fn selected(&self) -> Option<std::ops::Range<usize>> {
        let inner = self.0.borrow();
        // The selected text, which a word's or a line's selection (a double
        // or triple click) reaches past its caret and anchor, both inside
        // it: found where it holds the caret.
        let selected = inner
            .editor
            .copy()
            .filter(|selected| !selected.is_empty())?;
        let text = whole(&inner.editor);
        let cursor = inner.editor.cursor();
        let at = offset(&inner.editor, cursor.position);
        let anchor = cursor.selection.map(|other| offset(&inner.editor, other));
        let holds = |start: usize| {
            let end = start + selected.len();
            let inside = |point: usize| start <= point && point <= end;
            inside(at) && anchor.is_none_or(inside)
        };
        text.char_indices()
            .map(|(start, _)| start)
            .find(|&start| holds(start) && text[start..].starts_with(selected.as_str()))
            .map(|start| {
                field_emoji::outward(&text, start)
                    ..field_emoji::outward(&text, start + selected.len())
            })
    }

    /// [`Self::replace`], with `selected` selected afterwards, or the caret
    /// at its end when it's empty: one undo step.
    pub fn replace_selecting(&self, text: &str, selected: std::ops::Range<usize>) {
        self.replace(text, selected.end);
        if !selected.is_empty() {
            self.select(selected);
        }
    }

    /// Selects `range` of the text, the caret at its end.
    pub fn select(&self, range: std::ops::Range<usize>) {
        let mut inner = self.0.borrow_mut();
        let held = whole(&inner.editor);
        inner.editor.move_to(Cursor {
            position: position(&held, field_emoji::inward(&held, range.end)),
            selection: Some(position(&held, field_emoji::inward(&held, range.start))),
        });
    }

    /// Takes a new text, as when another channel opens: its history goes.
    pub fn reset(&self, text: &str) {
        let mut inner = self.0.borrow_mut();
        inner.undo.clear();
        inner.redo.clear();
        inner.last = None;
        inner.preedit = None;
        inner.reading.forget();
        inner.editor = Editor::with_text(&field_emoji::collapse(text));
        inner.editor.perform(Action::Move(Motion::DocumentEnd));
    }

    /// Replaces the text, as picking a mention or an emoji does, with the
    /// caret at `caret`: one undo step.
    pub fn replace(&self, text: &str, caret: usize) {
        let mut inner = self.0.borrow_mut();
        inner.remember(Kind::Other);
        let held = field_emoji::collapse(text);
        inner.editor = Editor::with_text(&held);
        let at = position(&held, field_emoji::inward(&held, caret));
        inner.editor.move_to(Cursor {
            position: at,
            selection: None,
        });
    }

    /// Puts the caret at `at` in the text, or at its end past it, nothing
    /// selected.
    pub fn caret_to(&self, at: usize) {
        let mut inner = self.0.borrow_mut();
        let held = whole(&inner.editor);
        inner.editor.move_to(Cursor {
            position: position(&held, field_emoji::inward(&held, at)),
            selection: None,
        });
    }

    /// A key typed while nothing had the keys, at the end of the text, as
    /// the field would take it with its caret there.
    pub fn type_at_end(&self, typed: &Typed) {
        let mut inner = self.0.borrow_mut();
        inner.editor.perform(Action::Move(Motion::DocumentEnd));
        let (kind, edits) = match typed {
            Typed::Text(text) => (Kind::Insert, text.chars().map(Edit::Insert).collect()),
            Typed::Backspace => (Kind::Delete, vec![Edit::Backspace]),
            Typed::Delete => (Kind::Delete, vec![Edit::Delete]),
        };
        for edit in edits {
            inner.remember(kind);
            if matches!(edit, Edit::Backspace) {
                inner.select_emoji_before();
            }
            inner.editor.perform(Action::Edit(edit));
        }
    }

    /// Edits as the composer's menu does: cut, copy, paste or select all.
    pub fn act(&self, edit: MenuEdit, clipboard_text: Option<String>) -> Option<String> {
        let mut inner = self.0.borrow_mut();
        match edit {
            MenuEdit::SelectAll => inner.editor.perform(Action::SelectAll),
            MenuEdit::Copy => return copied(&inner.editor),
            MenuEdit::Cut => {
                let cut = copied(&inner.editor);
                if cut.is_some() {
                    inner.remember(Kind::Other);
                    inner.editor.perform(Action::Edit(Edit::Delete));
                }
                return cut;
            }
            MenuEdit::Paste | MenuEdit::PastePlain => {
                if let Some(text) = clipboard_text {
                    inner.remember(Kind::Other);
                    inner.editor.perform(Action::Edit(paste_of(&text)));
                }
            }
        }
        None
    }
}

/// A key that writes, typed with nothing holding the keys (`App::key`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    Text(String),
    Backspace,
    Delete,
}

impl Typed {
    /// What a key nothing took writes, if it writes: text without Ctrl
    /// (AltGr's is), Space, Backspace or Delete. Enter isn't one: Discord's
    /// sends the draft, which a stray press after a menu closes shouldn't.
    /// A letter is the system's `text` for it, as the field writes it:
    /// `key` is as the layout has it unmodified, without Shift or Caps
    /// Lock.
    pub fn of(key: &key::Key, modifiers: keyboard::Modifiers, text: Option<&str>) -> Option<Self> {
        // Alt alone writes nothing outside macOS, as in the field.
        let alt_alone = modifiers.alt() && !modifiers.control() && !cfg!(target_os = "macos");
        if (modifiers.command() && !modifiers.alt()) || modifiers.logo() || alt_alone {
            return None;
        }
        let writes = |text: &str| !text.is_empty() && text.chars().all(|c| !c.is_control());
        match key.as_ref() {
            key::Key::Character(unmodified) if writes(unmodified) => Some(Self::Text(
                text.filter(|text| writes(text))
                    .unwrap_or(unmodified)
                    .to_owned(),
            )),
            key::Key::Named(key::Named::Space) => Some(Self::Text(" ".to_owned())),
            key::Key::Named(key::Named::Backspace) => Some(Self::Backspace),
            key::Key::Named(key::Named::Delete) => Some(Self::Delete),
            _ => None,
        }
    }
}

/// What the composer's own menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuEdit {
    Cut,
    Copy,
    Paste,
    /// The clipboard's text alone: no files, and no long text made a file.
    PastePlain,
    SelectAll,
}

/// The Markdown a key puts round the selection (`Event::Format`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Underline,
}

impl Inner {
    /// Keeps the text for undo before an edit of `kind`, unless it goes on
    /// the run of typing before it.
    fn remember(&mut self, kind: Kind) {
        let now = Instant::now();
        let continues = self.last.is_some_and(|(last, at)| {
            last == kind && kind != Kind::Other && now.duration_since(at) < Duration::from_secs(1)
        }) && self.editor.copy().is_none();
        self.last = Some((kind, now));
        self.redo.clear();
        if continues {
            return;
        }
        let snapshot = Snapshot {
            text: whole(&self.editor),
            caret: offset(&self.editor, self.editor.cursor().position),
        };
        if self
            .undo
            .last()
            .is_some_and(|last| last.text == snapshot.text)
        {
            return;
        }
        if self.undo.len() == STEPS {
            self.undo.remove(0);
        }
        self.undo.push(snapshot);
    }

    fn restore(&mut self, back: bool) -> bool {
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        let Some(snapshot) = from.pop() else {
            return false;
        };
        to.push(Snapshot {
            text: whole(&self.editor),
            caret: offset(&self.editor, self.editor.cursor().position),
        });
        self.editor = Editor::with_text(&snapshot.text);
        let at = position(&snapshot.text, snapshot.caret);
        self.editor.move_to(Cursor {
            position: at,
            selection: None,
        });
        self.last = None;
        true
    }

    /// Selects the emoji before the caret when several characters make it (a
    /// flag, a family, a skin tone), so Backspace takes it whole.
    fn select_emoji_before(&mut self) {
        use unicode_segmentation::UnicodeSegmentation as _;
        let Position { line, column } = self.editor.cursor().position;
        let start = self.editor.buffer().lines.get(line).and_then(|text| {
            let last = text.text().get(..column)?.graphemes(true).next_back()?;
            let joined = last.chars().nth(1).is_some()
                && last.chars().any(|c| {
                    matches!(
                        u32::from(c),
                        0x200D | 0xFE0F | 0x20E3 | 0x1F1E6..=0x1F1FF | 0x1F3FB..=0x1F3FF
                    )
                });
            joined.then(|| column - last.len())
        });
        if let Some(start) = start {
            self.editor.move_to(Cursor {
                position: Position {
                    line,
                    column: start,
                },
                selection: Some(Position { line, column }),
            });
        }
    }

    /// Takes the preedit out of the text, leaving the caret where it was.
    fn drop_preedit(&mut self) {
        if let Some((start, end)) = self.preedit.take() {
            self.editor.move_to(Cursor {
                position: end,
                selection: Some(start),
            });
            self.editor.perform(Action::Edit(Edit::Delete));
        }
    }
}

// ---------------------------------------------------------------------------
// The widget

pub struct Field<'a, M> {
    draft: &'a Draft,
    id: Id,
    placeholder: String,
    /// Mention suggestions show: the arrows, Tab, Enter and Escape go to them.
    suggesting: bool,
    /// Enter sends though they show ([`Field::enter_sends`]).
    enter_sends: bool,
    stepping: bool,
    font: Font,
    size: f32,
    line: f32,
    /// Room above and below the text, and either side.
    pad: Padding,
    lines: f32,
    /// A search field: one line, no line breaks.
    single: bool,
    /// Enter breaks the line rather than sending, as in a plain text box.
    breaks: bool,
    /// Compose Mode: Enter breaks the line and Ctrl+Enter sends.
    compose: bool,
    /// Ctrl+V asks the app (`Event::Paste`).
    pastes: bool,
    /// Tab, Backspace at its start and the arrows out of it go to the app.
    tabs: bool,
    /// As wide as its text rather than its room: it's in a pill ([`Inline`]).
    hugs: bool,
    /// Takes no input, its text greyed.
    enabled: bool,
    /// Discord's Markdown shows as it's written: its marks greyed, what
    /// they mark styled.
    markdown: bool,
    /// The spellcheck, and the ink of its wavy lines.
    spelling: Option<(&'a dyn Spelling, Color)>,
    /// Keys left to the window.
    passes: Option<Passes>,
    /// Runs drawn as pills, and their inks.
    pills: Vec<Pill>,
    pill_inks: Option<PillInks>,
    /// Runs Backspace and Delete take whole.
    atoms: Vec<Range<usize>>,
    /// The custom emoji's pictures that have come, by their placeholders.
    emoji: Vec<(char, image::Handle)>,
    colors: Colors,
    caret_look: Caret,
    /// The line round it while it has the keys, and its corners.
    ring: Option<Color>,
    radius: f32,
    on: fn(Event) -> M,
}

/// A run of the text, by byte offsets, drawn as a pill: a filter's key, in
/// semibold, or its answer. Runs that meet are one pill, as Discord's
/// search box joins a key and its answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pill {
    pub range: Range<usize>,
    pub bold: bool,
}

/// A pill's ground and outline.
#[derive(Clone, Copy, Debug)]
pub struct PillInks {
    pub ground: Color,
    pub line: Color,
}

/// A pill's height, its corners' radius and the room either side of its
/// text, as Discord's search tokens have (`searchToken`).
const PILL_HEIGHT: f32 = 22.0;
const PILL_RADIUS: f32 = 4.0;
const PILL_PAD: f32 = 1.0;

/// The room past its text a field as wide as it has, for the caret, and the
/// least it's wide.
const HUG_SPARE: f32 = 3.0;
const HUG_LEAST: f32 = 24.0;

/// The room a one-line field lays its text out in: more than any line.
const UNWRAPPED: f32 = 100_000.0;

#[derive(Clone, Copy)]
pub struct Colors {
    pub ground: Color,
    pub text: Color,
    pub placeholder: Color,
    pub selection: Color,
}

/// How the caret looks (Typing Settings): its colour (the text's unless
/// set), whether it blinks, its width, and whether it glides to where it
/// goes rather than jumping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caret {
    pub color: Option<Color>,
    pub blink: bool,
    pub width: f32,
    pub smooth: bool,
}

impl Default for Caret {
    fn default() -> Self {
        Self {
            color: None,
            blink: true,
            width: 1.0,
            smooth: false,
        }
    }
}

/// How long a smooth caret takes to glide to where it goes.
const GLIDE: Duration = Duration::from_millis(90);

/// A smooth caret's glide: from where, to where, since when.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Glide {
    from: Point,
    to: Point,
    start: Instant,
}

impl Glide {
    /// Where the caret shows at `now`: eased from `from` to `to`.
    fn at(&self, now: Instant) -> Point {
        let done = (now.saturating_duration_since(self.start).as_secs_f32() / GLIDE.as_secs_f32())
            .clamp(0.0, 1.0);
        // Ease out: quick at first, settling at the end.
        let eased = 1.0 - (1.0 - done) * (1.0 - done);
        Point::new(
            self.from.x + (self.to.x - self.from.x) * eased,
            self.from.y + (self.to.y - self.from.y) * eased,
        )
    }
}

impl<'a, M: Clone> Field<'a, M> {
    pub fn new(
        draft: &'a Draft,
        id: Id,
        placeholder: String,
        on: fn(Event) -> M,
        colors: Colors,
    ) -> Self {
        Self {
            draft,
            id,
            placeholder,
            suggesting: false,
            enter_sends: false,
            stepping: false,
            font: REGULAR,
            size: 16.0,
            line: 24.0,
            pad: Padding {
                top: 12.0,
                right: 6.0,
                bottom: 12.0,
                left: 6.0,
            },
            lines: 10.0,
            single: false,
            breaks: false,
            compose: false,
            pastes: false,
            tabs: false,
            hugs: false,
            enabled: true,
            markdown: false,
            spelling: None,
            passes: None,
            pills: Vec::new(),
            pill_inks: None,
            atoms: Vec::new(),
            emoji: Vec::new(),
            colors,
            caret_look: Caret::default(),
            ring: None,
            radius: 8.0,
            on,
        }
    }

    /// Ctrl+V asks the app, which may find files or a picture to attach.
    pub fn pastes(mut self) -> Self {
        self.pastes = true;
        self
    }

    /// Tab, Backspace in an empty field, and Left and Right past the text's
    /// ends go to the app.
    pub fn tabs(mut self, tabs: bool) -> Self {
        self.tabs = tabs;
        self
    }

    /// Shows Discord's Markdown as it's written, as its message field does.
    pub fn markdown(mut self) -> Self {
        self.markdown = true;
        self
    }

    /// Marks the words `spelling` says are misspelled with a wavy line of
    /// `ink`.
    pub fn spelling(mut self, spelling: &'a dyn Spelling, ink: Color) -> Self {
        self.spelling = Some((spelling, ink));
        self
    }

    /// Leaves the keys `passes` names to the window, untaken.
    pub fn passes(mut self, passes: Passes) -> Self {
        self.passes = Some(passes);
        self
    }

    /// Draws `pills` behind the text, in `inks`.
    pub fn pills(mut self, pills: Vec<Pill>, inks: PillInks) -> Self {
        self.pills = pills;
        self.pill_inks = Some(inks);
        self
    }

    /// Backspace with the caret inside one of `atoms` or at its end, or
    /// Delete inside or at its start, removes it whole.
    pub fn atoms(mut self, atoms: Vec<Range<usize>>) -> Self {
        self.atoms = atoms;
        self
    }

    /// The pictures of the custom emoji in the text ([`Draft::emoji`]);
    /// one without its picture yet shows as a quiet square.
    pub fn emoji(mut self, emoji: Vec<(char, image::Handle)>) -> Self {
        self.emoji = emoji;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// A line of `ring` round it while it has the keys.
    /// How the caret looks: see [`Caret`].
    pub fn caret_look(mut self, caret: Caret) -> Self {
        self.caret_look = caret;
        self
    }

    pub fn ring(mut self, ring: Color) -> Self {
        self.ring = Some(ring);
        self
    }

    pub fn single(mut self) -> Self {
        self.single = true;
        self.lines = 1.0;
        self
    }

    /// With `on`, Enter breaks the line, as Shift+Enter does, and
    /// Ctrl+Enter sends.
    pub fn compose_mode(mut self, on: bool) -> Self {
        self.compose = on;
        self
    }

    /// Enter breaks the line, as Shift+Enter does, and nothing sends.
    pub fn breaks(mut self) -> Self {
        self.breaks = true;
        self
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub fn suggesting(mut self, suggesting: bool) -> Self {
        self.suggesting = suggesting;
        self
    }

    /// Enter sends though suggestions show, as while nothing in them is lit.
    pub fn enter_sends(mut self, sends: bool) -> Self {
        self.enter_sends = sends;
        self
    }

    /// Up, Down and Enter go to a list the field's search found, as to
    /// suggestions; Tab still leaves the field.
    pub fn stepping(mut self, stepping: bool) -> Self {
        self.stepping = stepping;
        self
    }

    pub fn padding(mut self, pad: Padding) -> Self {
        self.pad = pad;
        self
    }

    pub fn lines(mut self, lines: f32) -> Self {
        self.lines = lines;
        self
    }

    /// Its corners' radius; 8 px without.
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// Each line's height, in pixels; 24 without.
    pub fn line_height(mut self, line: f32) -> Self {
        self.line = line;
        self
    }
}

#[derive(Default)]
struct State {
    focus: Option<Focus>,
    /// Whether the app was last told the field has the keys.
    told: bool,
    last_click: Option<mouse::Click>,
    dragging: bool,
    /// The drag moved the caret, and the app isn't told yet: it is at the
    /// next frame, once however many moves came, as it builds the view.
    owed: bool,
    /// A left or middle press began in the field: its release copies the
    /// selection to the primary selection, or pastes from it.
    pressed: Option<mouse::Button>,
    /// The part of a line the wheel has turned.
    wheel: f32,
    /// The keys held, for Shift with a click.
    modifiers: keyboard::Modifiers,
    /// A smooth caret's glide (`Caret::smooth`).
    glide: Option<Glide>,
    /// The caret, whose blink is painted alone.
    caret: parts::Key,
    /// The placeholder laid out, and what it was laid out from.
    hint: RefCell<Option<(HintLooks, iced::advanced::graphics::text::Paragraph)>>,
}

/// The placeholder's words, room, size and line, font, and the fonts there
/// were: iced's own cache of drawn text doesn't hear of new ones.
type HintLooks = (
    String,
    Size,
    [f32; 2],
    Font,
    iced::advanced::graphics::text::Version,
);

struct Focus {
    updated_at: Instant,
    now: Instant,
    window_focused: bool,
    /// Which taking of the keys this was, of all the fields'.
    taken: u64,
}

thread_local! {
    /// How many times a field has taken the keys. The one that took them
    /// last has them: a right or middle press on another field, which the
    /// first never hears as a press of its own, takes them from it.
    static TAKEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Takes the keys for something that isn't a field (`widgets::Selectable`),
/// so the field that had them lets them go: which taking it was.
pub fn take_keys() -> u64 {
    TAKEN.with(|taken| {
        taken.set(taken.get() + 1);
        taken.get()
    })
}

/// Where `range` of the expanded text (custom emoji as their `<:name:id>`
/// form, as pills and atoms are given) falls in `held`, the field's text
/// with each custom emoji as one placeholder.
fn held_range(held: &str, range: &Range<usize>) -> Range<usize> {
    field_emoji::inward(held, range.start)..field_emoji::inward(held, range.end)
}

/// Whether nothing has taken the keys since `taken` did.
pub fn holds_keys(taken: u64) -> bool {
    TAKEN.with(|now| now.get() == taken)
}

const BLINK: u128 = 500;

/// Whether a caret that blinks since `updated_at` shows at `now`, and how
/// long until it doesn't, or does again.
fn blinks(updated_at: Instant, now: Instant) -> (bool, Duration) {
    let since = now.saturating_duration_since(updated_at).as_millis();
    let left = BLINK - since % BLINK;
    (
        (since / BLINK).is_multiple_of(2),
        Duration::from_millis(left as u64),
    )
}

/// Whether `buffer` has more lines, as they wrap, than the `shown` that a
/// field has room for. One out of view may not be laid out yet.
fn overflows(buffer: &cosmic_text::Buffer, shown: f32) -> bool {
    let mut rows = 0;
    for line in &buffer.lines {
        let Some(laid) = line.layout_opt() else {
            return true;
        };
        rows += laid.len();
        if rows as f32 > shown {
            return true;
        }
    }
    false
}

/// What a paste puts in a field: in a one-line field, its line breaks as
/// spaces.
fn pasted_into(pasted: String, single: bool) -> String {
    if single && pasted.contains(['\n', '\r']) {
        pasted.replace("\r\n", " ").replace(['\n', '\r'], " ")
    } else {
        pasted
    }
}

impl Focus {
    fn now() -> Self {
        let now = Instant::now();
        Self {
            updated_at: now,
            now,
            window_focused: true,
            taken: take_keys(),
        }
    }

    /// Whether no field has taken the keys since.
    fn holds(&self) -> bool {
        holds_keys(self.taken)
    }
}

impl operation::Focusable for State {
    fn is_focused(&self) -> bool {
        self.focus.is_some()
    }

    fn focus(&mut self) {
        self.focus = Some(Focus::now());
    }

    fn unfocus(&mut self) {
        self.focus = None;
        self.dragging = false;
    }
}

impl<M: Clone> Field<'_, M> {
    fn text_bounds(&self, layout: Layout<'_>) -> Rectangle {
        layout.bounds().shrink(self.pad)
    }

    /// Publishes the text and caret after an edit.
    fn edited(&self, inner: &Inner, shell: &mut Shell<'_, M>) {
        let held = whole(&inner.editor);
        let caret = offset(&inner.editor, inner.editor.cursor().position);
        let caret = field_emoji::outward(&held, caret);
        shell.publish((self.on)(Event::Edited(field_emoji::expand(&held), caret)));
    }

    fn moved(&self, inner: &Inner, shell: &mut Shell<'_, M>) {
        let caret = offset(&inner.editor, inner.editor.cursor().position);
        let caret = field_emoji::outward(&whole(&inner.editor), caret);
        shell.publish((self.on)(Event::Moved(caret)));
    }

    /// Scrolls a one-line field's text so the caret shows in `room`.
    fn follow_caret(&self, inner: &mut Inner, room: f32) {
        if !self.single {
            return;
        }
        let room = room.max(1.0);
        let mut scroll = inner.scroll_x;
        if let Some(caret) = self.caret(inner) {
            if caret.x < scroll {
                scroll = caret.x;
            } else if caret.x + 1.0 > scroll + room {
                scroll = caret.x + 1.0 - room;
            }
        }
        let most = (inner.editor.min_bounds().width + 1.0 - room).max(0.0);
        // A line right to left ends at the right of all that room.
        let first = inner.editor.buffer().layout_runs().next();
        let (least, most) = if first.is_some_and(|run| run.rtl) {
            (UNWRAPPED - room - most, UNWRAPPED - room)
        } else {
            (0.0, most)
        };
        inner.scroll_x = scroll.clamp(least, most);
    }

    /// How wide it is round its text, or its placeholder, in `room`.
    fn hug(&self, inner: &Inner, room: f32, rtl: bool) -> f32 {
        use iced::advanced::text::Paragraph as _;
        let text = if !inner.editor.is_empty() || inner.preedit.is_some() {
            // Room for the caret too, after a line's last space. Right to
            // left it's at the right of the whole room.
            let caret = self.caret(inner).filter(|_| !rtl).map_or(0.0, |at| at.x);
            inner.editor.min_bounds().width.max(caret)
        } else if self.placeholder.is_empty() {
            0.0
        } else {
            iced::advanced::graphics::text::Paragraph::with_text(text::Text {
                content: self.placeholder.as_str(),
                bounds: Size::INFINITE,
                size: self.size.into(),
                line_height: LineHeight::Absolute(self.line.into()),
                font: self.font,
                align_x: text::Alignment::Default,
                align_y: iced::alignment::Vertical::Top,
                shaping: text::Shaping::Advanced,
                wrapping: Wrapping::None,
            })
            .min_width()
        };
        (text + HUG_SPARE + self.pad.x())
            .ceil()
            .max(HUG_LEAST)
            .min(room)
    }

    /// Where the text's corner is drawn: the text's room, less the scroll.
    fn origin(&self, inner: &Inner, text_bounds: Rectangle) -> Point {
        Point::new(text_bounds.x - inner.scroll_x, text_bounds.y)
    }

    /// Removes the atom Backspace (`back`) or Delete takes at the caret,
    /// with nothing selected: whether there was one.
    fn take_atom(&self, inner: &mut Inner, back: bool) -> bool {
        if inner.editor.copy().is_some() {
            return false;
        }
        let text = whole(&inner.editor);
        let caret = offset(&inner.editor, inner.editor.cursor().position);
        let atoms: Vec<Range<usize>> = self
            .atoms
            .iter()
            .map(|atom| held_range(&text, atom))
            .collect();
        let Some(atom) = atoms.iter().find(|atom| {
            fits(&text, atom)
                && if back {
                    atom.start < caret && caret <= atom.end
                } else {
                    atom.start <= caret && caret < atom.end
                }
        }) else {
            return false;
        };
        inner.remember(Kind::Other);
        inner.editor.move_to(Cursor {
            position: position(&text, atom.end),
            selection: Some(position(&text, atom.start)),
        });
        inner.editor.perform(Action::Edit(Edit::Delete));
        true
    }

    /// The pills' boxes: runs that meet joined, each line of a run its own.
    fn pill_boxes(&self, inner: &Inner, origin: Point) -> Vec<Rectangle> {
        if inner.preedit.is_some() {
            return Vec::new();
        }
        let text = whole(&inner.editor);
        let mut runs: Vec<Range<usize>> = Vec::new();
        for range in self
            .pills
            .iter()
            .map(|pill| held_range(&text, &pill.range))
            .filter(|range| fits(&text, range))
        {
            match runs.last_mut() {
                Some(last) if last.end == range.start => last.end = range.end,
                _ => runs.push(range),
            }
        }
        let mut boxes = Vec::new();
        for range in runs {
            let (start, end) = (position(&text, range.start), position(&text, range.end));
            let from = cosmic_text::Cursor::new(start.line, start.column);
            let to = cosmic_text::Cursor::new(end.line, end.column);
            for run in inner
                .editor
                .buffer()
                .layout_runs()
                .filter(|run| (start.line..=end.line).contains(&run.line_i))
            {
                for (x, width) in bidi::marked(&run, from, to) {
                    let y = run.line_top + (self.line - PILL_HEIGHT) / 2.0;
                    boxes.push(Rectangle::new(
                        Point::new(origin.x + x - PILL_PAD, origin.y + y),
                        Size::new(width + 2.0 * PILL_PAD, PILL_HEIGHT),
                    ));
                }
            }
        }
        boxes
    }

    /// Where each custom emoji is drawn: a square in its placeholder's room.
    fn emoji_boxes(&self, inner: &Inner, origin: Point) -> Vec<(char, Rectangle)> {
        let mut boxes = Vec::new();
        for run in inner.editor.buffer().layout_runs() {
            for glyph in run.glyphs {
                let Some(c) = run.text[glyph.start..glyph.end]
                    .chars()
                    .next()
                    .filter(|&c| field_emoji::is_placeholder(c))
                else {
                    continue;
                };
                let side = glyph.w.min(self.line).max(1.0) - 1.0;
                let at = Point::new(
                    origin.x + glyph.x + (glyph.w - side) / 2.0,
                    origin.y + run.line_top + (self.line - side) / 2.0,
                );
                boxes.push((c, Rectangle::new(at, Size::new(side, side))));
            }
        }
        boxes
    }

    /// The caret's place, from the text's corner.
    fn caret(&self, inner: &Inner) -> Option<Point> {
        match bidi::selection(&inner.editor) {
            Selection::Caret(point) => Some(point),
            Selection::Range(ranges) => ranges
                .first()
                .map(|range| Point::new(range.x + range.width, range.y)),
        }
    }
}

impl<M: Clone> Widget<M, Theme, Renderer> for Field<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = limits.max().width;
        // As many lines as it shows, and no taller than its room.
        let most = (self.lines * self.line)
            .min(limits.max().height - self.pad.y())
            .max(self.line);
        let mut inner = self.draft.0.borrow_mut();
        // A one-line field's text runs on past its end, scrolled to the
        // caret, as a search box's does.
        let (room, wrapping) = if self.single {
            (UNWRAPPED, Wrapping::None)
        } else {
            ((width - self.pad.x()).max(1.0), Wrapping::WordOrGlyph)
        };
        inner.editor.update(
            Size::new(room, most),
            self.font,
            self.size.into(),
            LineHeight::Absolute(self.line.into()),
            wrapping,
            &mut PlainText::new(&()),
        );
        // Keys in semibold and Markdown styled, or back to regular once
        // there are none; not while an input method composes, which moves
        // the text. A line whose looks didn't change isn't shaped again.
        let styles = self.markdown || self.pills.iter().any(|pill| pill.bold);
        let mut runs = None;
        if inner.preedit.is_none() && (styles || self.spelling.is_some()) {
            let Inner {
                editor, reading, ..
            } = &mut *inner;
            reading.follow(editor);
            if styles {
                runs = Some(reading.runs(&self.pills, self.markdown));
            }
        }
        let runs = runs.filter(|runs| !runs.is_empty());
        if runs.is_some() || inner.styled {
            inner.styled = runs.is_some();
            let runs = runs.unwrap_or_default();
            let (font, syntax) = (self.font, self.colors.placeholder);
            inner
                .editor
                .highlight(font, &mut Runs::new(&runs), |mark| match *mark {
                    Mark::Key => highlighter::Format {
                        color: None,
                        font: Some(SEMIBOLD),
                    },
                    Mark::Syntax => highlighter::Format {
                        color: Some(syntax),
                        font: None,
                    },
                    Mark::Style { bold, italic, code } => highlighter::Format {
                        color: None,
                        font: Some(if code {
                            Font::MONOSPACE
                        } else {
                            Font {
                                weight: if bold {
                                    iced::font::Weight::Bold
                                } else {
                                    font.weight
                                },
                                style: if italic {
                                    iced::font::Style::Italic
                                } else {
                                    font.style
                                },
                                ..font
                            }
                        }),
                    },
                });
        }
        // The misspelled words, found again only as the text or the
        // spellcheck changes.
        match self.spelling {
            Some((spelling, _)) if inner.preedit.is_none() => {
                let key = (spelling.generation(), inner.reading.version);
                if inner.spelled != Some(key) {
                    let found = spelling.misspelled(&inner.reading.text);
                    inner.misspelled = found;
                    inner.spelled = Some(key);
                }
            }
            Some(_) => {}
            None => {
                inner.misspelled = Vec::new();
                inner.spelled = None;
            }
        }
        let width = if self.hugs {
            let first = inner.editor.buffer().layout_runs().next();
            let rtl = first.is_some_and(|run| run.rtl);
            let hugged = self.hug(&inner, width, rtl);
            // Right to left, a text is at the right of the room it's laid
            // out in.
            if rtl && hugged < width {
                inner.editor.update(
                    Size::new((hugged - self.pad.x()).max(1.0), most),
                    self.font,
                    self.size.into(),
                    LineHeight::Absolute(self.line.into()),
                    wrapping,
                    &mut PlainText::new(&()),
                );
            }
            hugged
        } else {
            width
        };
        let content = inner.editor.min_bounds().height.clamp(self.line, most);
        self.follow_caret(&mut inner, width - self.pad.x());
        inner.height = content + self.pad.y();
        layout::Node::new(Size::new(width, content + self.pad.y()))
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn operation::Operation,
    ) {
        let state = tree.state.downcast_mut::<State>();
        operation.focusable(Some(&self.id), layout.bounds(), state);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        if !self.enabled || state.focus.as_ref().is_some_and(|focus| !focus.holds()) {
            state.focus = None;
            state.dragging = false;
        }
        // Focus moves by the app's tasks as well as by presses: the next
        // event after it tells the app.
        if state.focus.is_some() != state.told {
            state.told = state.focus.is_some();
            shell.publish((self.on)(Event::Focus(state.told)));
            // An input method composing as the focus went tells no one of
            // its end: what it was writing goes here, or the keys would
            // go nowhere once the focus is back.
            let mut inner = self.draft.0.borrow_mut();
            if !state.told && inner.preedit.is_some() {
                inner.drop_preedit();
                shell.invalidate_layout();
                shell.request_redraw();
            }
        }
        if !self.enabled {
            return;
        }
        let bounds = layout.bounds();
        let text_bounds = self.text_bounds(layout);
        match event {
            iced::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
            }
            iced::Event::Window(window::Event::Unfocused) => {
                // The button's release may go to another window: the
                // selection doesn't follow the pointer once it's back.
                state.dragging = false;
                state.pressed = None;
                if let Some(focus) = &mut state.focus {
                    focus.window_focused = false;
                }
            }
            iced::Event::Window(window::Event::Focused) => {
                if let Some(focus) = &mut state.focus {
                    focus.window_focused = true;
                    focus.updated_at = Instant::now();
                    shell.request_redraw();
                }
            }
            iced::Event::Window(window::Event::RedrawRequested(now)) => {
                if std::mem::take(&mut state.owed) {
                    self.moved(&self.draft.0.borrow(), shell);
                }
                // The caret's blink, the only thing the window does at rest.
                if let Some(focus) = &mut state.focus
                    && focus.window_focused
                {
                    focus.now = *now;
                    let inner = self.draft.0.borrow();
                    // With text selected no caret shows, and none blinks.
                    if self.caret_look.blink
                        && matches!(bidi::selection(&inner.editor), Selection::Caret(_))
                    {
                        let (_, left) = blinks(focus.updated_at, *now);
                        let next = window::RedrawRequest::At(*now + left);
                        parts::ticks(&state.caret, shell, *now, next);
                    }
                    // A smooth caret starts gliding when it moved, and the
                    // window draws again until it's there, on the animations'
                    // even clock.
                    if self.caret_look.smooth
                        && let Selection::Caret(to) = bidi::selection(&inner.editor)
                    {
                        let now = crate::widgets::motion::frame_time(*now);
                        let glide = match state.glide {
                            Some(glide) if glide.to == to => glide,
                            // Not where a one-line text's direction turns:
                            // the other side is all its room away.
                            Some(glide) if (glide.to.x - to.x).abs() < UNWRAPPED / 2.0 => Glide {
                                from: glide.at(now),
                                to,
                                start: now,
                            },
                            _ => Glide {
                                from: to,
                                to,
                                start: now,
                            },
                        };
                        state.glide = Some(glide);
                        if now.saturating_duration_since(glide.start) < GLIDE {
                            crate::widgets::go_on(shell, event);
                        }
                    }
                    if let Some(caret) = self.caret(&inner) {
                        // The input method's window goes at the caret.
                        let at = caret + (self.origin(&inner, text_bounds) - Point::ORIGIN);
                        shell.request_input_method(&InputMethod::<&str>::Enabled {
                            cursor: Rectangle::new(at, Size::new(1.0, self.line)),
                            purpose: input_method::Purpose::Normal,
                            // Drawn here, in the text; not iced_winit's box.
                            preedit: None,
                        });
                    }
                }
                return;
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(at) = cursor.position_in(text_bounds.expand(self.pad)) else {
                    state.focus = None;
                    state.dragging = false;
                    state.pressed = None;
                    return;
                };
                let mut inner = self.draft.0.borrow_mut();
                let at = at - Vector::new(self.pad.left - inner.scroll_x, self.pad.top);
                let click = mouse::Click::new(at, mouse::Button::Left, state.last_click);
                inner.drop_preedit();
                inner.editor.perform(match click.kind() {
                    // With Shift held, the selection runs from where it
                    // was anchored (or the caret) to the click.
                    mouse::click::Kind::Single if state.modifiers.shift() => Action::Drag(at),
                    mouse::click::Kind::Single => Action::Click(at),
                    mouse::click::Kind::Double => Action::SelectWord,
                    mouse::click::Kind::Triple => Action::SelectLine,
                });
                state.last_click = Some(click);
                state.dragging = click.kind() == mouse::click::Kind::Single;
                state.pressed = Some(mouse::Button::Left);
                state.focus = Some(Focus::now());
                self.moved(&inner, shell);
                shell.capture_event();
                shell.request_redraw();
                return;
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                if let Some(at) = cursor.position_over(bounds) {
                    // The caret goes where the click was, unless text is
                    // selected, which the menu may cut or copy.
                    let mut inner = self.draft.0.borrow_mut();
                    if inner.preedit.is_none()
                        && inner.editor.copy().is_none()
                        && let Some(inside) = cursor.position_in(text_bounds.expand(self.pad))
                    {
                        let inside =
                            inside - Vector::new(self.pad.left - inner.scroll_x, self.pad.top);
                        inner.editor.perform(Action::Click(inside));
                        self.moved(&inner, shell);
                    }
                    drop(inner);
                    state.focus = Some(Focus::now());
                    shell.publish((self.on)(Event::Menu(at)));
                    shell.capture_event();
                }
                return;
            }
            // A middle press takes the keys, and no autoscroll starts
            // under it; its release pastes the primary selection there.
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Middle)) => {
                if cursor.is_over(bounds) {
                    state.focus = Some(Focus::now());
                    state.pressed = Some(mouse::Button::Middle);
                    shell.capture_event();
                    shell.request_redraw();
                }
                return;
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Middle)) => {
                if state.pressed.take() != Some(mouse::Button::Middle) {
                    return;
                }
                let Some(at) = cursor.position_in(text_bounds.expand(self.pad)) else {
                    return;
                };
                let mut inner = self.draft.0.borrow_mut();
                let at = at - Vector::new(self.pad.left - inner.scroll_x, self.pad.top);
                inner.drop_preedit();
                inner.editor.perform(Action::Click(at));
                match clipboard.read(clipboard::Kind::Primary) {
                    Some(pasted) => {
                        let pasted = pasted_into(pasted, self.single);
                        inner.remember(Kind::Other);
                        inner.editor.perform(Action::Edit(paste_of(&pasted)));
                        self.edited(&inner, shell);
                    }
                    None => self.moved(&inner, shell),
                }
                shell.capture_event();
                shell.request_redraw();
                return;
            }
            // Text selected with the pointer becomes the primary
            // selection, as the desktop's other fields do.
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.dragging = false;
                if std::mem::take(&mut state.owed) {
                    self.moved(&self.draft.0.borrow(), shell);
                }
                if state.pressed.take() == Some(mouse::Button::Left)
                    && let Some(selection) = self.draft.selection()
                {
                    clipboard.write(clipboard::Kind::Primary, selection);
                }
                return;
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) if state.dragging => {
                // Past the edge of a list it's in too, where a scrollable
                // lifts the pointer.
                if let Some(at) = cursor.land().position() {
                    let mut inner = self.draft.0.borrow_mut();
                    let at = at - (self.origin(&inner, text_bounds) - Point::ORIGIN);
                    let before = inner.editor.cursor();
                    inner.editor.perform(Action::Drag(at));
                    if inner.editor.cursor() != before {
                        state.owed = true;
                        shell.request_redraw();
                    }
                }
                return;
            }
            iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) if cursor.is_over(bounds) => {
                let mut inner = self.draft.0.borrow_mut();
                // With nothing hidden the wheel is the list's it's in.
                if !self.single && overflows(inner.editor.buffer(), self.lines) {
                    let lines = match delta {
                        mouse::ScrollDelta::Lines { y, .. } => -y * 3.0,
                        mouse::ScrollDelta::Pixels { y, .. } => -y / self.line,
                    };
                    // A touchpad moves by less than a line at a time: what's
                    // left of one waits for the next.
                    state.wheel += lines;
                    let whole = state.wheel.trunc();
                    state.wheel -= whole;
                    if whole != 0.0 {
                        inner.editor.perform(Action::Scroll {
                            lines: whole as i32,
                        });
                        shell.request_redraw();
                    }
                    shell.capture_event();
                }
                return;
            }
            _ => {}
        }
        let Some(focus) = &mut state.focus else {
            return;
        };
        match event {
            iced::Event::InputMethod(event) => {
                let mut inner = self.draft.0.borrow_mut();
                match event {
                    input_method::Event::Opened => {}
                    input_method::Event::Closed => inner.drop_preedit(),
                    input_method::Event::Preedit(content, selection) => {
                        inner.drop_preedit();
                        if !content.is_empty() {
                            if inner.editor.copy().is_some() {
                                inner.remember(Kind::Delete);
                                inner.editor.perform(Action::Edit(Edit::Delete));
                                self.edited(&inner, shell);
                            }
                            let start = inner.editor.cursor().position;
                            inner
                                .editor
                                .perform(Action::Edit(Edit::Paste(Arc::new(content.clone()))));
                            let end = inner.editor.cursor().position;
                            if let Some(selection) = selection {
                                let column = start.column + selection.end.min(content.len());
                                inner.editor.move_to(Cursor {
                                    position: Position { column, ..start },
                                    selection: None,
                                });
                            }
                            inner.preedit = Some((start, end));
                        }
                    }
                    input_method::Event::Commit(content) => {
                        inner.drop_preedit();
                        inner.remember(Kind::Other);
                        inner
                            .editor
                            .perform(Action::Edit(Edit::Paste(Arc::new(content.clone()))));
                        self.edited(&inner, shell);
                    }
                }
                focus.updated_at = Instant::now();
                shell.capture_event();
                // A preedit publishes nothing, so nothing else lays the
                // text out again before it's drawn (iced's editor needs its
                // lines laid out to place the caret).
                shell.invalidate_layout();
                shell.request_redraw();
            }
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modified_key,
                physical_key,
                modifiers,
                text,
                ..
            }) => {
                let mut inner = self.draft.0.borrow_mut();
                // The input method has the keys while it composes.
                if inner.preedit.is_some() {
                    shell.capture_event();
                    return;
                }
                if let Some(passes) = self.passes
                    && passes(key, *modifiers, inner.editor.copy().is_some())
                {
                    return;
                }
                let command = modifiers.command();
                let named = match modified_key {
                    keyboard::Key::Named(named) => Some(*named),
                    _ => None,
                };
                let publish = |shell: &mut Shell<'_, M>, event| {
                    shell.publish((self.on)(event));
                    shell.capture_event();
                };
                if self.suggesting || self.stepping {
                    match named {
                        Some(key::Named::ArrowUp) => return publish(shell, Event::Step(-1)),
                        Some(key::Named::ArrowDown) => return publish(shell, Event::Step(1)),
                        Some(key::Named::PageUp) if self.suggesting => {
                            return publish(shell, Event::Step(-PAGE));
                        }
                        Some(key::Named::PageDown) if self.suggesting => {
                            return publish(shell, Event::Step(PAGE));
                        }
                        Some(key::Named::Enter) if !modifiers.shift() && !self.enter_sends => {
                            return publish(shell, Event::Choose);
                        }
                        Some(key::Named::Tab) if self.suggesting && !modifiers.shift() => {
                            return publish(shell, Event::Choose);
                        }
                        Some(key::Named::Escape) => return publish(shell, Event::Escape),
                        _ => {}
                    }
                }
                // Ctrl+Alt writes, as AltGr does: € on an Italian keyboard.
                let latin = key
                    .to_latin(*physical_key)
                    .filter(|_| !(command && modifiers.alt()));
                let edit = |inner: &mut Inner, kind: Kind, action: Action| {
                    inner.remember(kind);
                    inner.editor.perform(action);
                };
                match (named, latin) {
                    (Some(key::Named::Enter), _) => {
                        if self.compose && command && !self.single {
                            return publish(shell, Event::Send);
                        } else if (modifiers.shift() || self.breaks || self.compose) && !self.single
                        {
                            edit(&mut inner, Kind::Other, Action::Edit(Edit::Enter));
                            self.edited(&inner, shell);
                        } else if !command && !modifiers.alt() {
                            return publish(shell, Event::Send);
                        }
                    }
                    (Some(key::Named::Escape), _) => return publish(shell, Event::Escape),
                    (Some(key::Named::Tab), _) if self.tabs => {
                        return publish(shell, Event::Tab(modifiers.shift()));
                    }
                    // Shift+Tab: out of the field, up into the messages.
                    (Some(key::Named::Tab), _) if modifiers.shift() && !self.single => {
                        return publish(shell, Event::UpToMessages);
                    }
                    (Some(key::Named::Tab), _) => return,
                    (Some(key::Named::Backspace), _) if self.tabs && inner.editor.is_empty() => {
                        return publish(shell, Event::BackFromEmpty);
                    }
                    (_, Some('v')) if command && !modifiers.alt() && self.pastes => {
                        return publish(
                            shell,
                            if modifiers.shift() {
                                Event::PastePlain
                            } else {
                                Event::Paste
                            },
                        );
                    }
                    (_, Some(letter @ ('b' | 'i' | 'u')))
                        if command && !modifiers.shift() && !modifiers.alt() && self.markdown =>
                    {
                        return publish(
                            shell,
                            Event::Format(match letter {
                                'b' => Format::Bold,
                                'i' => Format::Italic,
                                _ => Format::Underline,
                            }),
                        );
                    }
                    (_, Some('g')) if command && !modifiers.shift() && !self.single => {
                        return publish(shell, Event::Gifs);
                    }
                    (_, Some('c')) if command => {
                        // Nothing selected here: the timeline's selection may be.
                        let Some(selection) = copied(&inner.editor) else {
                            return;
                        };
                        clipboard.write(clipboard::Kind::Standard, selection);
                    }
                    (_, Some('x')) if command => {
                        if let Some(selection) = copied(&inner.editor) {
                            clipboard.write(clipboard::Kind::Standard, selection);
                            edit(&mut inner, Kind::Other, Action::Edit(Edit::Delete));
                            self.edited(&inner, shell);
                        }
                    }
                    (_, Some('v')) if command && !modifiers.alt() => {
                        if let Some(pasted) = clipboard.read(clipboard::Kind::Standard) {
                            let pasted = pasted_into(pasted, self.single);
                            edit(&mut inner, Kind::Other, Action::Edit(paste_of(&pasted)));
                            self.edited(&inner, shell);
                        }
                    }
                    (_, Some('a')) if command => {
                        inner.editor.perform(Action::SelectAll);
                        self.moved(&inner, shell);
                    }
                    (_, Some('z')) if command => {
                        if inner.restore(!modifiers.shift()) {
                            self.edited(&inner, shell);
                        }
                    }
                    (_, Some('y')) if command => {
                        if inner.restore(false) {
                            self.edited(&inner, shell);
                        }
                    }
                    (_, Some('e')) if command && !modifiers.shift() => {
                        return publish(shell, Event::Emoji);
                    }
                    (Some(key::Named::Backspace), _)
                        if !command && self.take_atom(&mut inner, true) =>
                    {
                        self.edited(&inner, shell);
                    }
                    (Some(key::Named::Delete), _)
                        if !command && self.take_atom(&mut inner, false) =>
                    {
                        self.edited(&inner, shell);
                    }
                    (Some(key::Named::Backspace), _) => {
                        inner.remember(Kind::Delete);
                        if inner.editor.copy().is_none() {
                            if command {
                                inner.editor.perform(Action::Select(Motion::WordLeft));
                            } else {
                                inner.select_emoji_before();
                            }
                        }
                        inner.editor.perform(Action::Edit(Edit::Backspace));
                        self.edited(&inner, shell);
                    }
                    (Some(key::Named::Delete), _) => {
                        inner.remember(Kind::Delete);
                        if command && inner.editor.copy().is_none() {
                            inner.editor.perform(Action::Select(Motion::WordRight));
                        }
                        inner.editor.perform(Action::Edit(Edit::Delete));
                        self.edited(&inner, shell);
                    }
                    (Some(key::Named::ArrowUp), _)
                        if inner.editor.is_empty() && !modifiers.shift() && !command =>
                    {
                        return publish(shell, Event::UpFromEmpty);
                    }
                    (Some(arrow @ (key::Named::ArrowLeft | key::Named::ArrowRight)), _)
                        if self.tabs
                            && !modifiers.shift()
                            && !command
                            && !modifiers.alt()
                            && at_edge(&inner, arrow == key::Named::ArrowLeft) =>
                    {
                        return publish(shell, Event::Past(arrow == key::Named::ArrowLeft));
                    }
                    (Some(named), _) if motion(named).is_some() => {
                        let motion = motion(named).expect("checked");
                        let motion = if command { motion.widen() } else { motion };
                        inner.editor.perform(if modifiers.shift() {
                            Action::Select(motion)
                        } else {
                            Action::Move(motion)
                        });
                        self.moved(&inner, shell);
                    }
                    _ => {
                        // Alt alone types nothing outside macOS, where it's
                        // Option: Alt+R is the composer's Record Voice
                        // Message. AltGr comes as Ctrl+Alt on Windows.
                        let alt_alone =
                            modifiers.alt() && !modifiers.control() && !cfg!(target_os = "macos");
                        let Some(text) = text
                            .as_ref()
                            .filter(|_| (!command || modifiers.alt()) && !alt_alone)
                        else {
                            return;
                        };
                        let typed: Vec<char> = text.chars().filter(|c| !c.is_control()).collect();
                        if typed.is_empty() {
                            return;
                        }
                        // A space after a word ends a step, as a word is undone whole.
                        let kind = Kind::Insert;
                        if typed.iter().any(|c| c.is_whitespace()) {
                            inner.last = None;
                        }
                        for c in typed {
                            edit(&mut inner, kind, Action::Edit(Edit::Insert(c)));
                        }
                        self.edited(&inner, shell);
                    }
                }
                focus.updated_at = Instant::now();
                shell.capture_event();
                shell.request_redraw();
            }
            _ => {}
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
        use iced::advanced::{
            Renderer as _,
            image::Renderer as _,
            text::{Paragraph as _, Renderer as _},
        };
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let text_bounds = self.text_bounds(layout);
        let border = match self.ring.filter(|_| state.focus.is_some()) {
            Some(ring) => {
                crate::high_contrast_focus::focused(crate::style::edge(ring, self.radius))
            }
            None => state
                .focus
                .as_ref()
                .and_then(|_| crate::high_contrast_focus::bare(self.radius))
                .unwrap_or_else(|| Border::default().rounded(self.radius)),
        };
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border,
                ..Default::default()
            },
            self.colors.ground,
        );
        let mut inner = self.draft.0.borrow_mut();
        self.follow_caret(&mut inner, text_bounds.width);
        let inner = inner;
        if inner.editor.is_empty() && inner.preedit.is_none() {
            let fonts = iced::advanced::graphics::text::font_system()
                .read()
                .expect("font system")
                .version();
            let looks: HintLooks = (
                self.placeholder.clone(),
                text_bounds.size(),
                [self.size, self.line],
                self.font,
                fonts,
            );
            let mut hint = state.hint.borrow_mut();
            if hint.as_ref().is_none_or(|(had, _)| *had != looks) {
                // A field a line tall cuts it there with "…"; a taller one
                // wraps it.
                let one = text_bounds.height < 2.0 * self.line;
                let lay = |content: &str| {
                    iced::advanced::graphics::text::Paragraph::with_text(text::Text {
                        content,
                        bounds: if one {
                            Size::INFINITE
                        } else {
                            text_bounds.size()
                        },
                        size: self.size.into(),
                        line_height: LineHeight::Absolute(self.line.into()),
                        font: self.font,
                        align_x: text::Alignment::Default,
                        align_y: iced::alignment::Vertical::Top,
                        shaping: text::Shaping::Advanced,
                        wrapping: if one {
                            Wrapping::None
                        } else {
                            Wrapping::WordOrGlyph
                        },
                    })
                };
                let room = text_bounds.width;
                let whole = lay(&looks.0);
                let laid = if one && whole.min_width() > room + 0.5 {
                    let tail = lay("…").min_width();
                    crate::elide::cut_to(&looks.0, &whole, room, tail, lay).1
                } else {
                    whole
                };
                *hint = Some((looks, laid));
            }
            if let Some((_, laid)) = &*hint {
                renderer.fill_paragraph(
                    laid,
                    text_bounds.position(),
                    self.colors.placeholder,
                    text_bounds,
                );
            }
        }
        let origin = self.origin(&inner, text_bounds);
        let translation = origin - Point::ORIGIN;
        if let Some(inks) = self.pill_inks {
            for pill in self.pill_boxes(&inner, origin) {
                if let Some(pill) = bounds.intersection(&pill) {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: pill,
                            border: Border {
                                color: inks.line,
                                width: 1.0,
                                radius: PILL_RADIUS.into(),
                            },
                            ..Default::default()
                        },
                        inks.ground,
                    );
                }
            }
        }
        // The selection under the text.
        if state.focus.is_some()
            && let Selection::Range(ranges) = bidi::selection(&inner.editor)
        {
            for range in ranges
                .into_iter()
                .filter_map(|range| text_bounds.intersection(&(range + translation)))
            {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: range,
                        ..Default::default()
                    },
                    self.colors.selection,
                );
            }
        }
        if !inner.editor.is_empty() {
            renderer.fill_editor(&inner.editor, origin, self.colors.text, text_bounds);
            for (c, square) in self.emoji_boxes(&inner, origin) {
                if !square.intersects(&text_bounds) {
                    continue;
                }
                match self.emoji.iter().find(|(known, _)| *known == c) {
                    Some((_, handle)) => renderer.draw_image(
                        image::Image {
                            handle: handle.clone(),
                            filter_method: image::FilterMethod::Linear,
                            rotation: iced::Radians(0.0),
                            border_radius: Default::default(),
                            opacity: 1.0,
                            snap: true,
                        },
                        square,
                        text_bounds,
                    ),
                    None => renderer.fill_quad(
                        renderer::Quad {
                            bounds: square,
                            border: Border::default().rounded(4.0),
                            ..Default::default()
                        },
                        self.colors.selection,
                    ),
                }
            }
        }
        // The misspelled words' wavy lines, but under the word being typed.
        if let Some((_, ink)) = self.spelling
            && !inner.misspelled.is_empty()
        {
            let typing = state
                .focus
                .is_some()
                .then(|| offset(&inner.editor, inner.editor.cursor().position));
            waves(&inner, typing, origin, text_bounds.expand(4.0), |dot| {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: dot,
                        ..Default::default()
                    },
                    ink,
                );
            });
        }
        // The preedit, underlined where it sits in the text.
        if let Some((start, end)) = inner.preedit {
            let from = cosmic_text::Cursor::new(start.line, start.column);
            let to = cosmic_text::Cursor::new(end.line, end.column);
            for run in inner
                .editor
                .buffer()
                .layout_runs()
                .filter(|run| run.line_i == start.line)
            {
                for (x, width) in bidi::marked(&run, from, to) {
                    let line = Rectangle::new(
                        Point::new(origin.x + x, origin.y + run.line_y + 3.0),
                        Size::new(width, 1.0),
                    );
                    if let Some(line) = text_bounds.expand(4.0).intersection(&line) {
                        renderer.fill_quad(
                            renderer::Quad {
                                bounds: line,
                                ..Default::default()
                            },
                            self.colors.text,
                        );
                    }
                }
            }
        }
        if let Some(focus) = &state.focus
            && focus.window_focused
            && let Selection::Caret(point) = bidi::selection(&inner.editor)
        {
            let point = match state.glide {
                Some(glide) if self.caret_look.smooth && glide.to == point => {
                    glide.at(crate::widgets::motion::draw_time())
                }
                _ => point,
            };
            let caret = Rectangle::new(
                point + translation,
                Size::new(self.caret_look.width, self.line),
            );
            let seen = text_bounds
                .expand(self.caret_look.width)
                .intersection(&caret);
            // Scrolled out of the field it keeps its place, or its blinks
            // would have the whole window drawn.
            let ink = match seen {
                Some(_) => self.caret_look.color.unwrap_or(self.colors.text),
                None => Color::TRANSPARENT,
            };
            let quad = renderer::Quad {
                bounds: seen.unwrap_or(Rectangle::new(text_bounds.position(), Size::new(1.0, 1.0))),
                ..Default::default()
            };
            let shape = move |shown: bool| {
                let ink = if shown { ink } else { Color::TRANSPARENT };
                vec![Shape::Quad(quad, ink.into())]
            };
            let since = focus.updated_at;
            let shown = !self.caret_look.blink || blinks(since, focus.now).0;
            if (shown && seen.is_some()) || parts::drawn_alone(&state.caret) {
                parts::draw(&state.caret, renderer, shape(shown), || {
                    std::rc::Rc::new(move |now| {
                        let (shown, left) = blinks(since, now);
                        parts::Painted {
                            shapes: shape(shown),
                            due: Some(now + left),
                        }
                    })
                });
            }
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
            mouse::Interaction::Text
        } else {
            mouse::Interaction::default()
        }
    }
}

/// The wavy lines under the misspelled words, but the one that ends at
/// `typing`: a zigzag a pixel at a time, two pixels high, each dot of it that
/// shows in `room`. The text's corner is at `origin`.
fn waves(
    inner: &Inner,
    typing: Option<usize>,
    origin: Point,
    room: Rectangle,
    mut dot: impl FnMut(Rectangle),
) {
    let text = whole(&inner.editor);
    let words: Vec<&Range<usize>> = inner
        .misspelled
        .iter()
        .filter(|range| fits(&text, range) && typing != Some(range.end))
        .collect();
    let buffer = inner.editor.buffer();
    // A line's number, and where it starts in the whole text.
    let (mut line, mut start) = (0, 0);
    for run in buffer.layout_runs() {
        while line < run.line_i {
            start += buffer.lines[line].text().len() + 1;
            line += 1;
        }
        let end = start + run.text.len();
        let base = origin.y + run.line_y + 2.0;
        if base > room.y + room.height || base + 4.0 < room.y {
            continue;
        }
        for word in words
            .iter()
            .filter(|word| word.start < end && word.end > start)
        {
            let last = if word.end > end {
                usize::MAX
            } else {
                word.end - start
            };
            let from = cosmic_text::Cursor::new(run.line_i, word.start.saturating_sub(start));
            let to = cosmic_text::Cursor::new(run.line_i, last);
            for (x, width) in bidi::marked(&run, from, to) {
                let left = origin.x + x;
                // Those out of the room at its sides are passed over.
                let first = (room.x - left - 2.0).max(0.0) as u32;
                let past = (room.x + room.width - left + 2.0).max(0.0) as u32;
                for step in first..past.min(width.max(0.0) as u32) {
                    let rise = [0.0, 1.0, 2.0, 1.0][step as usize % 4];
                    let at = Point::new(left + step as f32, base + rise);
                    if let Some(shown) = room.intersection(&Rectangle::new(at, Size::new(1.0, 1.0)))
                    {
                        dot(shown);
                    }
                }
            }
        }
    }
}

/// Whether `range` is a run of `text`, on its characters' edges.
fn fits(text: &str, range: &Range<usize>) -> bool {
    range.start < range.end
        && range.end <= text.len()
        && text.is_char_boundary(range.start)
        && text.is_char_boundary(range.end)
}

/// Marks the pills' keys and Markdown for the editor, from the first line
/// on: runs by byte offsets in the whole text, cut to each line.
struct Runs {
    runs: Styled,
    line: usize,
    /// Where the next line starts in the whole text.
    start: usize,
}

impl Highlighter for Runs {
    type Settings = Styled;
    type Highlight = Mark;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, Mark)>;

    fn new(runs: &Self::Settings) -> Self {
        Self {
            runs: runs.clone(),
            line: 0,
            start: 0,
        }
    }

    fn update(&mut self, runs: &Self::Settings) {
        *self = Self::new(runs);
    }

    fn change_line(&mut self, _line: usize) {
        self.line = 0;
        self.start = 0;
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let (start, end) = (self.start, self.start + line.len());
        self.line += 1;
        self.start = end + 1;
        self.runs
            .iter()
            .filter(|(run, _)| run.start < end && run.end > start)
            .map(|(run, mark)| {
                (
                    run.start.max(start) - start..run.end.min(end) - start,
                    *mark,
                )
            })
            .collect::<Vec<_>>()
            .into_iter()
    }

    fn current_line(&self) -> usize {
        self.line
    }
}

/// Whether nothing is selected and the caret can't go further left, or
/// right: at the text's start or its end, as the text runs.
fn at_edge(inner: &Inner, left: bool) -> bool {
    if inner.editor.copy().is_some() {
        return false;
    }
    let first = inner.editor.buffer().layout_runs().next();
    let rtl = first.is_some_and(|run| run.rtl);
    let at = offset(&inner.editor, inner.editor.cursor().position);
    if left != rtl {
        at == 0
    } else {
        at == whole(&inner.editor).len()
    }
}

fn motion(key: key::Named) -> Option<Motion> {
    Some(match key {
        key::Named::ArrowLeft => Motion::Left,
        key::Named::ArrowRight => Motion::Right,
        key::Named::ArrowUp => Motion::Up,
        key::Named::ArrowDown => Motion::Down,
        key::Named::Home => Motion::Home,
        key::Named::End => Motion::End,
        key::Named::PageUp => Motion::PageUp,
        key::Named::PageDown => Motion::PageDown,
        _ => return None,
    })
}

impl<'a, M: Clone + 'a> From<Field<'a, M>> for Element<'a, M> {
    fn from(field: Field<'a, M>) -> Self {
        Element::new(field)
    }
}

#[cfg(test)]
mod paste_tests {
    use super::pasted_into;

    #[test]
    fn a_one_line_field_takes_a_paste_on_one_line() {
        assert_eq!(pasted_into("foo\nbar\r\nbaz".into(), true), "foo bar baz");
        assert_eq!(pasted_into("foo\nbar".into(), false), "foo\nbar");
    }
}

/// What a layout keeps of the text, and the wavy lines, each beside the way
/// it was worked out before.
#[cfg(test)]
mod reading_tests {
    use std::cell::Cell;

    use iced::{
        Color, Font, Pixels, Point, Rectangle, Size,
        advanced::{
            graphics::text::cosmic_text,
            renderer::Headless as _,
            text::{editor::Action, editor::Editor as _},
            widget::Id,
        },
        widget::container,
    };
    use iced_test::runtime::{UserInterface, user_interface::Cache};

    use super::{
        Colors, Draft, Field, Inner, Mark, Pill, PillInks, Range, Spelling, bidi, fits, position,
        waves, whole,
    };
    use crate::testing::{Message, install_fonts};

    const SIZE: Size = Size::new(400.0, 300.0);

    fn field(draft: &Draft) -> Field<'_, Message> {
        let colors = Colors {
            ground: Color::BLACK,
            text: Color::WHITE,
            placeholder: Color::WHITE,
            selection: Color::WHITE,
        };
        let on = |_| Message::Nothing;
        Field::new(draft, Id::new("field"), String::new(), on, colors)
    }

    /// Lays each field out in turn, as a view after another does.
    fn lay<'a>(fields: impl IntoIterator<Item = Field<'a, Message>>) {
        install_fonts();
        let made = iced::Renderer::new(Font::DEFAULT, Pixels(16.0), None);
        let mut renderer =
            iced_test::futures::futures::executor::block_on(made).expect("a headless renderer");
        for field in fields {
            let view = container(field).width(SIZE.width).height(SIZE.height);
            let ui: UserInterface<'_, Message, iced::Theme, iced::Renderer> =
                UserInterface::build(view, SIZE, Cache::default(), &mut renderer);
            drop(ui);
        }
    }

    /// A spellcheck that knows no word, and how often it was asked.
    #[derive(Default)]
    struct Unknown(Cell<u32>);

    impl Spelling for Unknown {
        fn misspelled(&self, text: &str) -> Vec<Range<usize>> {
            self.0.set(self.0.get() + 1);
            let mut at = 0;
            let words = text.split([' ', '\n']).map(|word| {
                let range = at..at + word.len();
                at = range.end + 1;
                range
            });
            words.filter(|range| !range.is_empty()).collect()
        }

        fn generation(&self) -> u64 {
            1
        }
    }

    /// The runs kept are the text's own after each change, and the same ones
    /// while nothing changed.
    #[test]
    fn a_layout_reads_the_text_again_only_as_it_changes() {
        let draft = Draft::default();
        let unknown = Unknown::default();
        let kept = || {
            let markdown = field(&draft).markdown().spelling(&unknown, Color::WHITE);
            lay([markdown]);
            let inner = draft.0.borrow();
            let text = whole(&inner.editor);
            assert_eq!(inner.reading.text, text);
            assert_eq!(inner.misspelled, Unknown::default().misspelled(&text));
            let (_, _, runs) = inner.reading.runs.as_ref().expect("read");
            assert_eq!(**runs, crate::field_markdown::runs(&text), "{text:?}");
            assert_eq!(inner.styled, !runs.is_empty());
            runs.clone()
        };
        draft.reset("a **bold** wrod");
        let (first, asked) = (kept(), unknown.0.get());
        assert!(!first.is_empty());
        assert!(std::sync::Arc::ptr_eq(&first, &kept()), "the same text");
        assert_eq!(unknown.0.get(), asked, "nor spelled again");
        for text in [
            "a **bold** wrod\n",
            "a **bold**\nwrod",
            "\n",
            "",
            "*a*",
            "*a* ",
        ] {
            draft.replace(text, 0);
            kept();
        }
        draft.reset("*a* ");
        kept();
        draft.act(super::MenuEdit::Paste, Some("`x` ".into()));
        kept();
    }

    /// Another pill, or Markdown shown or not, is another reading.
    #[test]
    fn the_runs_kept_are_the_pills_own() {
        let draft = Draft::default();
        draft.reset("from: *me*");
        let runs = |bold: Option<Range<usize>>, markdown: bool| {
            let pills = bold.into_iter().map(|range| Pill { range, bold: true });
            let inks = PillInks {
                ground: Color::BLACK,
                line: Color::WHITE,
            };
            let made = field(&draft).pills(pills.collect(), inks);
            lay([if markdown { made.markdown() } else { made }]);
            let inner = draft.0.borrow();
            inner
                .reading
                .runs
                .as_ref()
                .map(|(_, _, runs)| runs.to_vec())
        };
        let key = |range: Range<usize>| Some(vec![(range, Mark::Key)]);
        assert_eq!(runs(Some(0..5), false), key(0..5));
        assert_eq!(runs(Some(0..4), false), key(0..4));
        let both = runs(Some(0..4), true).expect("read");
        assert_eq!(both.len(), 4, "the key, the stars and what's in them");
        assert_eq!(runs(Some(0..4), false), key(0..4));
        // A field with neither takes the styles off.
        assert!(draft.0.borrow().styled);
        lay([field(&draft)]);
        assert!(!draft.0.borrow().styled);
    }

    /// The wavy lines as they were drawn: each word looked for from the
    /// text's top, in every line.
    fn waves_before(
        inner: &Inner,
        typing: Option<usize>,
        origin: Point,
        room: Rectangle,
    ) -> Vec<Rectangle> {
        let mut dots = Vec::new();
        let text = whole(&inner.editor);
        for range in inner
            .misspelled
            .iter()
            .filter(|range| fits(&text, range) && typing != Some(range.end))
        {
            let (start, end) = (position(&text, range.start), position(&text, range.end));
            let from = cosmic_text::Cursor::new(start.line, start.column);
            let to = cosmic_text::Cursor::new(end.line, end.column);
            let runs = inner.editor.buffer().layout_runs();
            for run in runs.filter(|run| (start.line..=end.line).contains(&run.line_i)) {
                for (x, width) in bidi::marked(&run, from, to) {
                    let left = origin.x + x;
                    let base = origin.y + run.line_y + 2.0;
                    for step in 0..width.max(0.0) as u32 {
                        let rise = [0.0, 1.0, 2.0, 1.0][step as usize % 4];
                        let at = Point::new(left + step as f32, base + rise);
                        let dot = Rectangle::new(at, Size::new(1.0, 1.0));
                        dots.extend(room.intersection(&dot));
                    }
                }
            }
        }
        dots
    }

    /// Dots in an order of their own, to the bit: the same ones paint the
    /// same pixels at any scale.
    fn exact(dots: &[Rectangle]) -> Vec<[u32; 4]> {
        let mut exact: Vec<[u32; 4]> = dots
            .iter()
            .map(|dot| [dot.y, dot.x, dot.width, dot.height].map(f32::to_bits))
            .collect();
        exact.sort_unstable();
        exact
    }

    #[test]
    fn the_wavy_lines_are_the_ones_drawn_before() {
        let long = "wrod annd anothr lnog lin of mny wrds that wrps ".repeat(12);
        let lines = ["frist lin", "", "secnd", "thrid of thm al"]
            .join("\n")
            .repeat(8);
        let mut drawn = 0;
        for (text, single) in [
            ("wrod", false),
            (long.as_str(), false),
            (long.as_str(), true),
            (lines.as_str(), false),
            ("שלום wrod עולם annd", false),
            ("שלום עולם", true),
        ] {
            let draft = Draft::default();
            let unknown = Unknown::default();
            let made = || {
                let made = field(&draft).lines(4.0).spelling(&unknown, Color::WHITE);
                if single { made.single() } else { made }
            };
            draft.replace(text, 0);
            lay([made()]);
            for down in [0, 1, 3] {
                draft
                    .0
                    .borrow_mut()
                    .editor
                    .perform(Action::Scroll { lines: down });
                let inner = draft.0.borrow();
                let ends = [None, Some(4), Some(text.len())];
                for (typing, sideways) in ends.into_iter().zip([0.0, 37.25, 900.5]) {
                    let origin = Point::new(12.4 - sideways, 8.6);
                    // As tall as the field's room, and cut through a line.
                    for height in [88.0, 30.5] {
                        let corner = Point::new(8.4, 4.6);
                        let room = Rectangle::new(corner, Size::new(200.0, height));
                        let mut now = Vec::new();
                        waves(&inner, typing, origin, room, |dot| now.push(dot));
                        let before = waves_before(&inner, typing, origin, room);
                        assert_eq!(exact(&now), exact(&before), "{text:?} {down} {typing:?}");
                        drawn += now.len();
                    }
                }
            }
        }
        assert!(drawn > 1000, "{drawn} dots");
    }

    /// What the wavy lines of 100 words cost at each draw, as they were and
    /// as they are, and what a layout reads again of a draft of 4,000
    /// letters that didn't change.
    #[test]
    #[ignore = "measures what a draft costs; run it by name with --ignored --nocapture"]
    fn draft_cost() {
        const ROUNDS: u32 = 500;
        let time = |work: &dyn Fn()| {
            let started = std::time::Instant::now();
            for _ in 0..ROUNDS {
                work();
            }
            started.elapsed() / ROUNDS
        };
        let draft = Draft::default();
        let unknown = Unknown::default();
        draft.replace(&"misspeled ".repeat(100), 0);
        lay([field(&draft).spelling(&unknown, Color::WHITE)]);
        let inner = draft.0.borrow();
        let (origin, room) = (Point::ORIGIN, Rectangle::with_size(SIZE));
        let before = time(&|| {
            std::hint::black_box(waves_before(&inner, None, origin, room));
        });
        let now = time(&|| {
            waves(&inner, None, origin, room, |dot| {
                std::hint::black_box(dot);
            });
        });
        eprintln!("the waves of 100 words: {before:?} as they were, {now:?} now");

        let draft = Draft::default();
        draft.replace(&"some **bold** and _more_ words, ".repeat(125), 0);
        lay([field(&draft).markdown()]);
        let inner = draft.0.borrow();
        let before = time(&|| {
            let text = whole(&inner.editor);
            std::hint::black_box(crate::field_markdown::runs(&text));
            std::hint::black_box(whole(&inner.editor));
        });
        let now = time(&|| assert!(inner.reading.holds(&inner.editor)));
        eprintln!("4,000 letters read at a layout: {before:?} as it was, {now:?} now");
    }
}

#[cfg(test)]
mod pointer_tests {
    use iced::{
        Color, Event, Font, Pixels, Point, Size,
        advanced::{Clipboard, clipboard, renderer::Headless as _, widget::Id},
        keyboard, mouse,
        widget::container,
    };
    use iced_test::runtime::{UserInterface, user_interface::Cache};

    use super::{Colors, Draft, Field, Pill, PillInks};
    use crate::testing::{Message, install_fonts};

    /// The desktop's clipboards, as a field reads and writes them.
    #[derive(Default)]
    struct Clipboards {
        standard: Option<String>,
        primary: Option<String>,
    }

    impl Clipboard for Clipboards {
        fn read(&self, kind: clipboard::Kind) -> Option<String> {
            match kind {
                clipboard::Kind::Standard => self.standard.clone(),
                clipboard::Kind::Primary => self.primary.clone(),
            }
        }

        fn write(&mut self, kind: clipboard::Kind, contents: String) {
            match kind {
                clipboard::Kind::Standard => self.standard = Some(contents),
                clipboard::Kind::Primary => self.primary = Some(contents),
            }
        }
    }

    /// A field holding `draft` in a 400 by 100 window, and `events` given
    /// to it with the pointer at each `Point` before its events.
    fn run(draft: &Draft, clipboards: &mut Clipboards, steps: &[(Point, Vec<Event>)]) {
        run_fields(&[draft], clipboards, steps);
    }

    /// The same of a field for each of `drafts`, one under the other, each
    /// 50 px of the window.
    fn run_fields(drafts: &[&Draft], clipboards: &mut Clipboards, steps: &[(Point, Vec<Event>)]) {
        install_fonts();
        let mut renderer = iced_test::futures::futures::executor::block_on(iced::Renderer::new(
            Font::DEFAULT,
            Pixels(16.0),
            None,
        ))
        .expect("a headless renderer");
        let colors = Colors {
            ground: Color::BLACK,
            text: Color::WHITE,
            placeholder: Color::WHITE,
            selection: Color::WHITE,
        };
        let fields = drafts.iter().map(|draft| {
            let field = Field::new(
                draft,
                Id::new("field"),
                String::new(),
                |_| Message::Nothing,
                colors,
            );
            container(field).width(400).height(50).into()
        });
        let mut ui = UserInterface::build(
            iced::widget::column(fields),
            Size::new(400.0, 100.0),
            Cache::default(),
            &mut renderer,
        );
        let mut messages = Vec::new();
        for (at, events) in steps {
            let cursor = mouse::Cursor::Available(*at);
            let mut all = vec![Event::Mouse(mouse::Event::CursorMoved { position: *at })];
            all.extend(events.iter().cloned());
            let _ = ui.update(&all, cursor, &mut renderer, clipboards, &mut messages);
        }
    }

    /// A key press that writes `letter`, or a named key's.
    fn key(key: keyboard::Key, text: Option<&str>) -> Event {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            repeat: false,
            text: text.map(Into::into),
        })
    }

    #[test]
    fn a_press_elsewhere_drops_what_an_input_method_was_composing() {
        let draft = Draft::default();
        let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        let composing = Event::InputMethod(iced::advanced::input_method::Event::Preedit(
            "ni".to_owned(),
            None,
        ));
        let within = (Point::new(10.0, 10.0), vec![press.clone(), composing]);
        run(
            &draft,
            &mut Clipboards::default(),
            std::slice::from_ref(&within),
        );
        assert!(draft.0.borrow().preedit.is_some(), "composing");
        draft.reset("");
        let elsewhere = Point::new(10.0, 90.0);
        run(
            &draft,
            &mut Clipboards::default(),
            &[within, (elsewhere, vec![press]), (elsewhere, Vec::new())],
        );
        assert!(draft.0.borrow().preedit.is_none());
    }

    /// A selection dragged tells the app where the caret is once a frame,
    /// however many moves come between two, and nothing when it's there
    /// already: each message has the whole view built.
    #[test]
    fn a_drag_over_the_text_tells_of_the_caret_once_a_frame() {
        install_fonts();
        let mut renderer = iced_test::futures::futures::executor::block_on(iced::Renderer::new(
            Font::DEFAULT,
            Pixels(16.0),
            None,
        ))
        .expect("a headless renderer");
        let draft = Draft::default();
        draft.reset("hello world, and all who read this");
        let colors = Colors {
            ground: Color::BLACK,
            text: Color::WHITE,
            placeholder: Color::WHITE,
            selection: Color::WHITE,
        };
        // Whether each message tells where the caret moved.
        let field = Field::new(
            &draft,
            Id::new("field"),
            String::new(),
            |event| matches!(event, super::Event::Moved(_)),
            colors,
        );
        let mut ui = UserInterface::build(
            container(field).width(400).height(50),
            Size::new(400.0, 100.0),
            Cache::default(),
            &mut renderer,
        );
        let mut told = |at: Point, event: Event| {
            let mut messages: Vec<bool> = Vec::new();
            let _ = ui.update(
                &[event],
                mouse::Cursor::Available(at),
                &mut renderer,
                &mut Clipboards::default(),
                &mut messages,
            );
            messages.into_iter().filter(|moved| *moved).count()
        };
        let frame = || {
            Event::Window(iced::window::Event::RedrawRequested(
                std::time::Instant::now(),
            ))
        };
        assert_eq!(told(START, press(mouse::Button::Left)), 1, "the press");
        let mut at = START;
        for _ in 0..8 {
            at.x += 10.0;
            let moved = Event::Mouse(mouse::Event::CursorMoved { position: at });
            assert_eq!(told(at, moved), 0, "not yet");
        }
        assert_eq!(told(at, frame()), 1, "at the frame");
        assert_eq!(told(at, frame()), 0, "once");
        at.x += 40.0;
        let moved = Event::Mouse(mouse::Event::CursorMoved { position: at });
        assert_eq!(told(at, moved), 0);
        assert_eq!(told(at, release(mouse::Button::Left)), 1, "as it's let go");
        assert_eq!(told(at, frame()), 0);
        assert!(draft.selection().is_some_and(|text| text.len() > 8));
    }

    #[test]
    fn backspace_and_delete_take_an_atom_whole_and_pills_keep_the_text() {
        install_fonts();
        let mut renderer = iced_test::futures::futures::executor::block_on(iced::Renderer::new(
            Font::DEFAULT,
            Pixels(16.0),
            None,
        ))
        .expect("a headless renderer");
        let draft = Draft::default();
        draft.reset("hi has: image");
        let colors = Colors {
            ground: Color::BLACK,
            text: Color::WHITE,
            placeholder: Color::WHITE,
            selection: Color::WHITE,
        };
        let backspace = keyboard::Key::Named(keyboard::key::Named::Backspace);
        let delete = keyboard::Key::Named(keyboard::key::Named::Delete);
        let home = keyboard::Key::Named(keyboard::key::Named::Home);
        let right = keyboard::Key::Named(keyboard::key::Named::ArrowRight);
        let left = mouse::Button::Left;
        let click = || [press(left), release(left)];
        // Each step's UI is new, so a click gives it the keys again; the
        // last starts over and deletes from inside the key.
        let steps: [(Option<&str>, Vec<Event>); 3] = [
            (
                None,
                [click().as_slice(), &[key(backspace.clone(), None)]].concat(),
            ),
            (None, [click().as_slice(), &[key(backspace, None)]].concat()),
            (
                Some("hi has: image"),
                [
                    click().as_slice(),
                    &[
                        key(home, None),
                        key(right.clone(), None),
                        key(right.clone(), None),
                        key(right, None),
                        key(delete, None),
                    ],
                ]
                .concat(),
            ),
        ];
        let texts = ["hi has:", "hi ", "hi  image"];
        let mut clipboards = Clipboards::default();
        for ((reset, events), want) in steps.iter().zip(texts) {
            if let Some(text) = reset {
                draft.reset(text);
            }
            let text = draft.text();
            // The app's pills and atoms for the text as it is.
            let atoms: Vec<_> = [3..7, 7..13]
                .into_iter()
                .filter(|atom| atom.end <= text.len())
                .collect();
            let pills = atoms
                .iter()
                .map(|range| Pill {
                    range: range.clone(),
                    bold: range.start == 3,
                })
                .collect();
            let field = Field::new(
                &draft,
                Id::new("field"),
                String::new(),
                |_| Message::Nothing,
                colors,
            )
            .single()
            .pills(
                pills,
                PillInks {
                    ground: Color::BLACK,
                    line: Color::WHITE,
                },
            )
            .atoms(atoms);
            let mut ui = UserInterface::build(
                container(field).width(400).height(50),
                Size::new(400.0, 100.0),
                Cache::default(),
                &mut renderer,
            );
            let cursor = mouse::Cursor::Available(END);
            let mut all = vec![Event::Mouse(mouse::Event::CursorMoved { position: END })];
            all.extend(events.iter().cloned());
            let _ = ui.update(
                &all,
                cursor,
                &mut renderer,
                &mut clipboards,
                &mut Vec::new(),
            );
            assert_eq!(draft.text(), want);
        }
    }

    /// Its text was at the far end of the room a one-line field lays out in,
    /// out of sight.
    #[test]
    fn a_one_line_field_shows_text_right_to_left_at_its_right() {
        install_fonts();
        let draft = Draft::default();
        let colors = Colors {
            ground: Color::BLACK,
            text: Color::WHITE,
            placeholder: Color::WHITE,
            selection: Color::WHITE,
        };
        let mut renderer = iced_test::futures::futures::executor::block_on(iced::Renderer::new(
            Font::DEFAULT,
            Pixels(16.0),
            None,
        ))
        .expect("a headless renderer");
        for words in ["שלום", &"שלום עולם ".repeat(20)] {
            draft.reset(words);
            let field = Field::new(
                &draft,
                Id::new("field"),
                String::new(),
                |_| Message::Nothing,
                colors,
            )
            .single();
            let _ = UserInterface::build(
                container(field).width(200).height(50),
                Size::new(200.0, 100.0),
                Cache::default(),
                &mut renderer,
            );
            let inner = draft.0.borrow();
            let run = inner.editor.buffer().layout_runs().next().expect("a line");
            let shown = run
                .glyphs
                .iter()
                .filter(|glyph| {
                    let x = glyph.x - inner.scroll_x;
                    x >= 0.0 && x + glyph.w <= 200.0
                })
                .count();
            assert!(shown >= 4, "{shown} letters of {words:?} in sight");
        }
    }

    #[test]
    fn a_one_line_field_scrolls_sideways_to_the_caret() {
        install_fonts();
        let mut renderer = iced_test::futures::futures::executor::block_on(iced::Renderer::new(
            Font::DEFAULT,
            Pixels(16.0),
            None,
        ))
        .expect("a headless renderer");
        let draft = Draft::default();
        draft.reset(&"word ".repeat(40));
        let colors = Colors {
            ground: Color::BLACK,
            text: Color::WHITE,
            placeholder: Color::WHITE,
            selection: Color::WHITE,
        };
        let left = mouse::Button::Left;
        let mut scrolls = Vec::new();
        for named in [keyboard::key::Named::End, keyboard::key::Named::Home] {
            let field = Field::new(
                &draft,
                Id::new("field"),
                String::new(),
                |_| Message::Nothing,
                colors,
            )
            .single();
            let mut ui = UserInterface::build(
                container(field).width(400).height(50),
                Size::new(400.0, 100.0),
                Cache::default(),
                &mut renderer,
            );
            let events = [
                Event::Mouse(mouse::Event::CursorMoved { position: START }),
                press(left),
                release(left),
                key(keyboard::Key::Named(named), None),
            ];
            let _ = ui.update(
                &events,
                mouse::Cursor::Available(START),
                &mut renderer,
                &mut Clipboards::default(),
                &mut Vec::new(),
            );
            // Laid out again, as the app's view is after the message.
            let field = Field::new(
                &draft,
                Id::new("field"),
                String::new(),
                |_| Message::Nothing,
                colors,
            )
            .single();
            let _ = UserInterface::build(
                container(field).width(400).height(50),
                Size::new(400.0, 100.0),
                ui.into_cache(),
                &mut renderer,
            );
            scrolls.push(draft.0.borrow().scroll_x);
        }
        assert!(scrolls[0] > 1000.0, "at the end: {scrolls:?}");
        assert_eq!(scrolls[1], 0.0, "back at the start");
    }

    fn press(button: mouse::Button) -> Event {
        Event::Mouse(mouse::Event::ButtonPressed(button))
    }

    fn release(button: mouse::Button) -> Event {
        Event::Mouse(mouse::Event::ButtonReleased(button))
    }

    fn shift(held: bool) -> Event {
        Event::Keyboard(keyboard::Event::ModifiersChanged(if held {
            keyboard::Modifiers::SHIFT
        } else {
            keyboard::Modifiers::empty()
        }))
    }

    /// The caret that rests in a field has the window draw nothing but it,
    /// each time it blinks; a field without the keys has it draw nothing.
    #[test]
    fn a_blinking_caret_asks_for_no_whole_frame() {
        use crate::widgets::parts::rehearsal::Rehearsal;
        use iced::window::RedrawRequest;

        install_fonts();
        let colors = Colors {
            ground: Color::BLACK,
            text: Color::WHITE,
            placeholder: Color::WHITE,
            selection: Color::WHITE,
        };
        let draft = Draft::default();
        draft.reset("hello world");
        let view = || {
            let on = |_| Message::Nothing;
            let field = Field::new(&draft, Id::new("field"), String::new(), on, colors);
            container(field).width(400).height(50)
        };
        let size = Size::new(400.0, 100.0);
        let mut window = Rehearsal::default();
        let still = window.draws(view(), size, None);
        assert_eq!((still.whole, still.parts), (RedrawRequest::Wait, None));

        let rests = window.draws(view(), size, Some(START));
        assert_eq!(rests.whole, RedrawRequest::Wait);
        let mut due = rests.parts.expect("it blinks");
        assert!(due <= rests.now + std::time::Duration::from_millis(500));
        let mut inks = Vec::new();
        for _ in 0..4 {
            let (new, next) = window.frame(due).expect("no whole frame");
            let [caret] = new.as_slice() else {
                panic!("the caret alone: {new:?}");
            };
            let [super::Shape::Quad(_, iced::Background::Color(ink))] = &caret[..] else {
                panic!("one box: {caret:?}");
            };
            inks.push(*ink);
            due = next.expect("it goes on");
        }
        let gone = Color::TRANSPARENT;
        assert_eq!(inks, [gone, Color::WHITE, gone, Color::WHITE]);
    }

    /// The text's first line, from its start to well past its end.
    const START: Point = Point::new(7.0, 24.0);
    const END: Point = Point::new(380.0, 24.0);

    #[test]
    fn a_shift_click_extends_the_selection_which_becomes_the_primary_one() {
        let draft = Draft::default();
        draft.reset("hello world");
        let mut clipboards = Clipboards::default();
        let left = mouse::Button::Left;
        run(
            &draft,
            &mut clipboards,
            &[
                (START, vec![press(left), release(left)]),
                (
                    END,
                    vec![shift(true), press(left), release(left), shift(false)],
                ),
            ],
        );
        assert_eq!(draft.selection().as_deref(), Some("hello world"));
        assert_eq!(clipboards.primary.as_deref(), Some("hello world"));
        assert_eq!(clipboards.standard, None, "the clipboard is left alone");
    }

    #[test]
    fn a_selection_dragged_stops_as_the_window_loses_the_focus() {
        let draft = Draft::default();
        draft.reset("hello world");
        let within = Point::new(START.x + 40.0, START.y);
        run(
            &draft,
            &mut Clipboards::default(),
            &[
                (START, vec![press(mouse::Button::Left)]),
                (within, vec![Event::Window(iced::window::Event::Unfocused)]),
                (END, Vec::new()),
            ],
        );
        let selected = draft.selection().expect("some of it");
        assert!(selected.len() < "hello world".len(), "{selected}");
    }

    /// A touchpad's slow moves, each less than a line, add up.
    #[test]
    fn a_long_draft_scrolls_by_parts_of_a_line() {
        install_fonts();
        let mut renderer = iced_test::futures::futures::executor::block_on(iced::Renderer::new(
            Font::DEFAULT,
            Pixels(16.0),
            None,
        ))
        .expect("a headless renderer");
        let draft = Draft::default();
        draft.replace(&["line"; 20].join("\n"), 0);
        let field = Field::new(
            &draft,
            Id::new("field"),
            String::new(),
            |_| Message::Nothing,
            Colors {
                ground: Color::BLACK,
                text: Color::WHITE,
                placeholder: Color::WHITE,
                selection: Color::WHITE,
            },
        )
        .lines(2.0);
        let mut ui = UserInterface::build(
            container(field).width(400).height(100),
            Size::new(400.0, 100.0),
            Cache::default(),
            &mut renderer,
        );
        let before = draft.0.borrow().editor.buffer().scroll();
        let slow = Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Lines { x: 0.0, y: -0.1 },
        });
        for _ in 0..10 {
            let _ = ui.update(
                std::slice::from_ref(&slow),
                mouse::Cursor::Available(START),
                &mut renderer,
                &mut Clipboards::default(),
                &mut Vec::new(),
            );
        }
        assert_ne!(draft.0.borrow().editor.buffer().scroll(), before);
    }

    /// A field with all its text in view took the wheel and did nothing with
    /// it, so the list it's in stayed still under the pointer.
    #[test]
    fn a_field_with_nothing_hidden_leaves_the_wheel_to_its_list() {
        install_fonts();
        let mut renderer = iced_test::futures::futures::executor::block_on(iced::Renderer::new(
            Font::DEFAULT,
            Pixels(16.0),
            None,
        ))
        .expect("a headless renderer");
        let mut takes = |lines: usize, single: bool| {
            let draft = Draft::default();
            draft.replace(&vec!["line"; lines].join("\n"), 0);
            let colors = Colors {
                ground: Color::BLACK,
                text: Color::WHITE,
                placeholder: Color::WHITE,
                selection: Color::WHITE,
            };
            let on = |_| Message::Nothing;
            let mut field = Field::new(&draft, Id::new("field"), String::new(), on, colors);
            field = if single {
                field.single()
            } else {
                field.lines(2.0)
            };
            let mut ui = UserInterface::build(
                container(field).width(400).height(100),
                Size::new(400.0, 100.0),
                Cache::default(),
                &mut renderer,
            );
            let (_, statuses) = ui.update(
                &[Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
                })],
                mouse::Cursor::Available(START),
                &mut renderer,
                &mut Clipboards::default(),
                &mut Vec::new(),
            );
            statuses == [iced::event::Status::Captured]
        };
        assert!(!takes(1, true), "a one-line field");
        assert!(!takes(1, false));
        assert!(!takes(2, false), "full, and all of it in view");
        assert!(takes(3, false), "one line hidden");
        assert!(takes(20, false));
    }

    #[test]
    fn a_middle_click_pastes_the_primary_selection_at_the_pointer() {
        let draft = Draft::default();
        draft.reset("world");
        let mut clipboards = Clipboards {
            primary: Some("hello ".into()),
            standard: Some("not this".into()),
        };
        let middle = mouse::Button::Middle;
        run(
            &draft,
            &mut clipboards,
            &[(START, vec![press(middle), release(middle)])],
        );
        assert_eq!(draft.text(), "hello world");
    }

    #[test]
    fn a_middle_or_right_press_on_another_field_takes_the_keys_from_the_first() {
        let key = |letter: &str| {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Character(letter.into()),
                modified_key: keyboard::Key::Character(letter.into()),
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::empty(),
                repeat: false,
                text: Some(letter.into()),
            })
        };
        let second = Point::new(START.x, START.y + 50.0);
        let left = mouse::Button::Left;
        for button in [mouse::Button::Middle, mouse::Button::Right] {
            let (above, below) = (Draft::default(), Draft::default());
            run_fields(
                &[&above, &below],
                &mut Clipboards::default(),
                &[
                    (START, vec![press(left), release(left), key("a")]),
                    (second, vec![press(button), release(button)]),
                    (second, vec![key("b")]),
                ],
            );
            assert_eq!(above.text(), "a", "{button:?}");
            assert_eq!(below.text(), "b", "{button:?}");
        }
    }
}
