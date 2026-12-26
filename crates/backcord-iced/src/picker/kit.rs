//! What the expression picker's tabs share: the tabs over them, the search
//! field, the rail of sections down the left that the grid jumps by, the
//! grid itself (tiles placed at their own boxes, of which only those near
//! the viewport are built), a section's heading, a favourite's star, the
//! foot that names what's pointed at, and the masonry GIFs are placed in.

use crate::widgets::scroll_view;
use iced::{
    Alignment, Element, Length, Padding, Rectangle, Size,
    keyboard::{Key, Modifiers, key::Named},
    widget::{Id, Space, button, column, container, mouse_area, row, text},
};

use super::{Event, Tab};
use crate::{
    app::Message,
    controls::lit_style,
    field::{self, Draft, Field},
    fonts::{BOLD, SEMIBOLD},
    pictures::Icon,
    sync::MARGIN,
    theme::Theme,
    widgets::{
        Rows,
        press::{Role, key_button, key_row},
    },
};

/// The grid's scrollable and the search field, for the app's tasks.
pub const GRID: &str = "picker-grid";
pub const FIELD: &str = "picker-field";
/// The rail's width, and its buttons'.
pub const RAIL: f32 = 48.0;
const RAIL_BUTTON: f32 = 36.0;

/// Where an arrow key goes among the grid's tiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

impl Way {
    pub fn of(named: Named) -> Option<Self> {
        match named {
            Named::ArrowUp => Some(Self::Up),
            Named::ArrowDown => Some(Self::Down),
            Named::ArrowLeft => Some(Self::Left),
            Named::ArrowRight => Some(Self::Right),
            _ => None,
        }
    }
}

/// The keys the search leaves to the grid while no tile is chosen by them:
/// Up and Down, as Left and Right move its caret.
fn passes_rows(key: &Key, modifiers: Modifiers, _: bool) -> bool {
    modifiers.is_empty() && matches!(key, Key::Named(Named::ArrowUp | Named::ArrowDown))
}

/// The same once one is: every arrow, until something's typed.
fn passes_arrows(key: &Key, modifiers: Modifiers, _: bool) -> bool {
    modifiers.is_empty() && matches!(key, Key::Named(named) if Way::of(*named).is_some())
}

/// The arrows a search leaves to what it lists, given whether they have
/// chosen one of it.
pub fn passes(chosen: bool) -> field::Passes {
    if chosen { passes_arrows } else { passes_rows }
}

/// How far the grid is scrolled and how tall it shows.
#[derive(Clone, Copy, Debug)]
pub struct Scroll {
    pub top: f32,
    pub height: f32,
}

impl Default for Scroll {
    fn default() -> Self {
        Self {
            top: 0.0,
            height: 300.0,
        }
    }
}

/// A tile of the grid, in its box from the grid's corner.
pub struct Tile<T> {
    pub at: Rectangle,
    pub item: T,
}

/// A section the rail jumps to: where its tiles start and end down the
/// grid, what its button shows, and its name, which the foot says while
/// the pointer is on the button.
pub struct Section<S> {
    pub top: f32,
    pub end: f32,
    pub mark: S,
    pub name: String,
    /// What it's kept folded by (`folded_picker`), and whether it is: its
    /// heading stands alone.
    pub key: String,
    pub folded: bool,
}

/// A tile known by the key of the section it's in and its own name, to find
/// it again once the grid is laid out anew.
pub type Known = (Option<String>, String);

/// The tiles a tab laid out, its sections, and the grid's height.
pub struct Grid<T, S = ()> {
    pub tiles: Vec<Tile<T>>,
    pub sections: Vec<Section<S>>,
    pub height: f32,
}

impl<T, S> Default for Grid<T, S> {
    fn default() -> Self {
        Self {
            tiles: Vec::new(),
            sections: Vec::new(),
            height: 0.0,
        }
    }
}

impl<T, S> Grid<T, S> {
    pub fn place(&mut self, at: Rectangle, item: T) {
        self.height = self.height.max(at.y + at.height);
        self.tiles.push(Tile { at, item });
    }

    /// The tiles within a screen's margin of what shows, by their place.
    pub fn in_sight(&self, scroll: Scroll) -> impl Iterator<Item = (usize, &Tile<T>)> {
        self.within(scroll, MARGIN, MARGIN)
    }

    /// The tiles up to `above` over what shows and `below` under it.
    pub fn within(
        &self,
        scroll: Scroll,
        above: f32,
        below: f32,
    ) -> impl Iterator<Item = (usize, &Tile<T>)> {
        let (from, to) = (scroll.top - above, scroll.top + scroll.height + below);
        self.tiles
            .iter()
            .enumerate()
            .filter(move |(_, tile)| tile.at.y + tile.at.height >= from && tile.at.y <= to)
    }

    /// The tile an arrow key goes to from the one at `from`, of those
    /// `takes` says it may: the nearest that way, in the same column first
    /// where the tiles stand in `columns` (the GIFs'). Left and Right go on
    /// to the row before and after. With none chosen yet, Down goes to the
    /// first that shows.
    pub fn step(
        &self,
        from: Option<usize>,
        way: Way,
        scroll: Scroll,
        columns: bool,
        takes: impl Fn(&T) -> bool,
    ) -> Option<usize> {
        let Some((from, at)) = from.and_then(|from| Some((from, self.tiles.get(from)?.at))) else {
            if way != Way::Down {
                return None;
            }
            return self
                .tiles
                .iter()
                .position(|tile| takes(&tile.item) && tile.at.y >= scroll.top - 1.0);
        };
        let nearest = |rank: &dyn Fn(Rectangle) -> Option<(f32, f32)>| {
            self.tiles
                .iter()
                .enumerate()
                .filter(|(index, tile)| *index != from && takes(&tile.item))
                .filter_map(|(index, tile)| Some((index, rank(tile.at)?)))
                .min_by(|(_, a), (_, b)| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
                .map(|(index, _)| index)
        };
        match way {
            Way::Up | Way::Down => nearest(&|tile| {
                let away = if way == Way::Down {
                    tile.y - (at.y + at.height)
                } else {
                    at.y - (tile.y + tile.height)
                };
                let aside = (tile.center_x() - at.center_x()).abs();
                (away >= -1.0).then_some(if columns {
                    (aside, away)
                } else {
                    (away, aside)
                })
            }),
            Way::Left | Way::Right => nearest(&|tile| {
                let away = if way == Way::Right {
                    tile.x - (at.x + at.width)
                } else {
                    at.x - (tile.x + tile.width)
                };
                let level = tile.y < at.y + at.height && at.y < tile.y + tile.height;
                (away >= -1.0 && level).then_some((away, (tile.center_y() - at.center_y()).abs()))
            })
            .or_else(|| {
                if way == Way::Right {
                    (from + 1..self.tiles.len()).find(|index| takes(&self.tiles[*index].item))
                } else {
                    (0..from)
                        .rev()
                        .find(|index| takes(&self.tiles[*index].item))
                }
            }),
        }
    }

    /// How far down the grid scrolls for the tile at `index` to show whole,
    /// with room for a heading over it; none when it does.
    pub fn reveal(&self, index: usize, scroll: Scroll) -> Option<f32> {
        const OVER: f32 = 32.0;
        const UNDER: f32 = 8.0;
        let at = self.tiles.get(index)?.at;
        let over = (at.y - OVER).max(0.0);
        let under = at.y + at.height + UNDER - scroll.height;
        let top = if over < scroll.top {
            over
        } else if under > scroll.top {
            // One taller than the grid shows from its top.
            under.min(over)
        } else {
            return None;
        };
        (top != scroll.top).then_some(top)
    }

    /// The section the grid's top is in.
    pub fn current(&self, scroll: Scroll) -> Option<usize> {
        self.sections
            .iter()
            .position(|section| scroll.top >= section.top - 1.0 && scroll.top < section.end - 1.0)
    }

    /// The section the tile at `index` is in, by its place on the rail.
    pub fn section_of(&self, index: usize) -> Option<usize> {
        let top = self.tiles.get(index)?.at.y;
        self.sections.iter().rposition(|section| section.top <= top)
    }

    /// The key of the section the tile at `index` is in.
    fn section_key(&self, index: usize) -> Option<&str> {
        let section = self.section_of(index)?;
        Some(self.sections[section].key.as_str())
    }

    /// What the tile at `index` is known by, given its own `name`.
    pub fn known(&self, index: usize, name: String) -> Known {
        (self.section_key(index).map(str::to_owned), name)
    }

    /// Where the tile `known` is now, in the same section; `is` says
    /// whether a tile has its name.
    pub fn again(&self, known: &Known, is: impl Fn(&T) -> bool) -> Option<usize> {
        self.tiles
            .iter()
            .enumerate()
            .filter(|(_, tile)| is(&tile.item))
            .map(|(index, _)| index)
            .find(|index| self.section_key(*index) == known.0.as_deref())
    }

    /// The tiles in sight as the grid's list, each built by `tile`; `build`
    /// tells this layout's tiles from another's, whose state they don't take.
    pub fn rows<'a>(
        &'a self,
        scroll: Scroll,
        build: u64,
        tile: impl Fn(usize, &'a T, Size) -> Element<'a, Message>,
    ) -> Rows<'a, Message> {
        let mut rows = Rows::new(self.height);
        for (index, placed) in self.in_sight(scroll) {
            let key = build.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ index as u64;
            rows.place(key, placed.at, tile(index, &placed.item, placed.at.size()));
        }
        rows
    }
}

/// The tabs over the composer's picker.
pub fn tabs<'a>(theme: &Theme, chosen: Tab) -> Element<'a, Message> {
    let tab = |label: &'static str, tab: Tab| -> Element<'a, Message> {
        let on = tab == chosen;
        let (rest, lit) = (theme.secondary, theme.text);
        let (active, hover) = (theme.active, theme.hover);
        // A button lays its content at its top: the name sits in a box as
        // tall as the tab, centred both ways.
        let face = button(container(text(label).size(14).font(SEMIBOLD)).center(Length::Fill))
            .padding([0, 12])
            .height(30)
            .on_press(Message::Picker(Event::Tab(tab)))
            .style(move |_, status| {
                let lights = crate::controls::lights(status);
                button::Style {
                    // The open one's ground is under it, fading.
                    background: (lights && !on).then(|| hover.into()),
                    text_color: if on || lights { lit } else { rest },
                    border: crate::style::round(6),
                    ..Default::default()
                }
            });
        let face = key_button(
            label,
            theme.text,
            6.0,
            Some(Message::Picker(Event::Tab(tab))),
            face,
        );
        let ground = iced::Color {
            a: if on { active.a } else { 0.0 },
            ..active
        };
        crate::widgets::motion::ground(face, ground, 6.0)
    };
    container(
        row![
            tab(backcord_iced_kit::i18n::tr("GIFs"), Tab::Gifs),
            tab(backcord_iced_kit::i18n::tr("Emoji"), Tab::Emoji),
            tab(backcord_iced_kit::i18n::tr("Stickers"), Tab::Stickers)
        ]
        .spacing(8),
    )
    .padding(Padding::ZERO.top(16).left(16).bottom(12))
    .into()
}

/// The search field, sunken, at the panel's top; `chosen` says the arrows
/// have chosen a tile of the grid.
pub fn search<'a>(
    draft: &'a Draft,
    placeholder: &str,
    chosen: bool,
    theme: &Theme,
) -> Element<'a, Message> {
    container(search_field(draft, placeholder, chosen, theme))
        .padding(Padding::from(10).bottom(6))
        .width(Length::Fill)
        .into()
}

/// The search field alone, for a header of its own.
pub fn search_field<'a>(
    draft: &'a Draft,
    placeholder: &str,
    chosen: bool,
    theme: &Theme,
) -> Element<'a, Message> {
    search_input(draft, FIELD, placeholder, theme, |event| {
        Message::Picker(Event::Field(event))
    })
    .passes(passes(chosen))
    .into()
}

/// A picker's search field, `id` and telling `on` what's done in it: the
/// expression picker's, and the soundboard's.
pub fn search_input<'a>(
    draft: &'a Draft,
    id: &'static str,
    placeholder: &str,
    theme: &Theme,
    on: fn(field::Event) -> Message,
) -> Field<'a, Message> {
    Field::new(
        draft,
        Id::new(id),
        placeholder.into(),
        on,
        field::Colors {
            ground: theme.sunken,
            text: theme.text,
            placeholder: theme.muted,
            selection: theme.selection,
        },
    )
    // The field's ring while it has the keys.
    .ring(crate::style::faded(theme.accent, 0.8))
    .single()
    .size(16.0)
    .padding(Padding::from([5, 10]))
}

/// The rail: a button per section, its mark in it, the one the grid's top
/// is in lit; a press jumps there, and the pointer on one tells the picker,
/// whose foot names it. To the keys it's a list of pages: Tab comes to it
/// once, at the one lit, Up and Down go through it, and each says its name.
pub fn rail<'a>(
    marks: impl IntoIterator<Item = (&'a str, Element<'a, Message>)>,
    current: Option<usize>,
    theme: &Theme,
) -> Element<'a, Message> {
    let (wash, active, panel) = (theme.wash(0.12), theme.active, theme.panel);
    let mut rail = column![]
        .spacing(4)
        .padding(Padding::ZERO.top(4))
        .align_x(Alignment::Center)
        .width(RAIL);
    for (index, (name, mark)) in marks.into_iter().enumerate() {
        let section = button(container(mark).center(RAIL_BUTTON))
            .padding(0)
            .width(RAIL_BUTTON)
            .height(RAIL_BUTTON)
            .on_press(Message::Picker(Event::Jump(index)))
            .style(lit_style(
                (current == Some(index)).then_some(active),
                wash,
                6.0,
            ));
        rail = rail.push(key_row(
            name,
            Role::Page {
                selected: current == Some(index),
            },
            theme.text,
            Some(Message::Picker(Event::Jump(index))),
            mouse_area(section)
                .on_enter(Message::Picker(Event::RailHover(index)))
                .on_exit(Message::Picker(Event::RailLeft(index))),
        ));
    }
    // It scrolls when its sections outgrow it, with no bar.
    container(scroll_view(rail))
        .width(RAIL)
        .height(Length::Fill)
        .style(move |_| crate::style::fill(panel))
        .into()
}

/// The sections folded shut, as part of what a grid was built for; 0 for
/// none.
pub fn folds(folded: &[String]) -> u64 {
    use std::hash::{Hash, Hasher};
    if folded.is_empty() {
        return 0;
    }
    let mut hasher = std::hash::DefaultHasher::new();
    folded.hash(&mut hasher);
    hasher.finish()
}

/// A section's heading over its tiles: its mark, if it has one, its name,
/// and at its end the arrow that says whether `fold`, the section's place
/// and whether it's folded, is open; a click folds it or opens it, and so do
/// the keys where `said` names it to them.
pub fn heading<'a>(
    look: crate::look::Look<'_>,
    mark: Option<Element<'a, Message>>,
    name: &str,
    fold: Option<(usize, bool)>,
    said: Option<&str>,
) -> Element<'a, Message> {
    let theme = look.theme;
    let mut line = row![].spacing(6).align_y(Alignment::Center);
    if let Some(mark) = mark {
        line = line.push(mark);
    }
    line = line.push(
        container(
            crate::elide::elide(name.to_owned())
                .size(14)
                .font(BOLD)
                .color(theme.secondary),
        )
        .width(Length::Fill),
    );
    if let Some((_, folded)) = fold {
        let arrow = if folded {
            Icon::ChevronRight
        } else {
            Icon::ChevronDown
        };
        line = line.push(look.glyph(arrow, 14, theme.secondary));
    }
    let line = container(line)
        .padding(Padding::ZERO.left(10).bottom(2).right(8))
        .height(Length::Fill)
        .width(Length::Fill)
        .clip(true)
        .align_y(Alignment::End);
    let Some((section, folded)) = fold else {
        return line.into();
    };
    let heading = button(line)
        .padding(0)
        .width(Length::Fill)
        .height(Length::Fill)
        .on_press(Message::Picker(Event::Fold(section)))
        .style(lit_style(None, theme.wash(0.06), 6.0));
    let Some(said) = said else {
        return heading.into();
    };
    let does = if folded { "Expand" } else { "Collapse" };
    key_button(
        format!("{}, {said}", backcord_iced_kit::i18n::tr(does)),
        theme.text,
        6.0,
        Some(Message::Picker(Event::Fold(section))),
        heading,
    )
}

/// A small thing at a corner of the tile it's stacked over, `inset` in.
pub fn pinned<'a>(
    child: impl Into<Element<'a, Message>>,
    x: Alignment,
    y: Alignment,
    inset: f32,
) -> Element<'a, Message> {
    container(child)
        .padding(inset)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(x)
        .align_y(y)
        .into()
}

/// The ring round the tile the arrows chose, stacked over it.
pub fn ring<'a>(radius: f32, theme: &Theme) -> Element<'a, Message> {
    let ink = theme.accent;
    container(Space::new())
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            border: iced::Border {
                color: ink,
                width: 2.0,
                radius: radius.into(),
            },
            ..Default::default()
        })
        .into()
}

/// The grid's scrollable, reporting where it's scrolled to.
pub fn grid<'a>(rows: Rows<'a, Message>) -> Element<'a, Message> {
    // Tiles that only pass under the pointer say nothing.
    crate::widgets::Settle::with(
        scroll_view(rows)
            .id(Id::new(GRID))
            .on_scroll(|viewport| Message::Picker(Event::Scrolled(viewport)))
            .width(Length::Fill)
            .height(Length::Fill),
        |message| match message {
            Message::Picker(Event::Scrolled(viewport)) => Some(viewport),
            _ => None,
        },
        |message| match message {
            Message::Picker(Event::Hover(tile)) => Some(crate::widgets::Pointed {
                of: *tile as u64,
                entered: true,
            }),
            Message::Picker(Event::Left(tile)) => Some(crate::widgets::Pointed {
                of: *tile as u64,
                entered: false,
            }),
            _ => None,
        },
        0.0,
    )
    .into()
}

/// What the grid says in place of tiles.
pub fn note<'a>(words: String, theme: &Theme) -> Element<'a, Message> {
    container(
        text(words)
            .size(16)
            .color(theme.muted)
            .align_x(Alignment::Center),
    )
    .padding(Padding::from([40, 24]))
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(Alignment::Center)
    .into()
}

/// The foot that names what the pointer is on, or what a click does.
pub fn foot<'a>(
    content: impl Into<Element<'a, Message>>,
    height: f32,
    theme: &Theme,
) -> Element<'a, Message> {
    let panel = theme.panel;
    container(content)
        .padding([0, 14])
        .height(height)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .clip(true)
        .style(move |_| crate::style::fill(panel))
        .into()
}

/// The foot's words: a name, bold, or a hint, muted.
pub fn foot_words<'a>(words: String, named: bool, theme: &Theme) -> Element<'a, Message> {
    crate::elide::elide(words)
        .size(16)
        .font(if named { BOLD } else { crate::fonts::REGULAR })
        .color(if named { theme.text } else { theme.muted })
        .into()
}

/// The panel the picker is drawn on: raised, edged and shadowed.
pub fn frame<'a>(
    content: impl Into<Element<'a, Message>>,
    size: Size,
    theme: &Theme,
) -> Element<'a, Message> {
    let (raised, edge) = (theme.raised, theme.edge);
    // The frosted window under its see-through ground, as the menus'.
    backcord_iced_kit::widgets::frost::Frost::new(
        [10.0; 4],
        container(content)
            .width(size.width)
            .height(size.height)
            .clip(true)
            .style(move |_| crate::style::panel(raised, edge, 10.0)),
    )
    .into()
}

/// What the star of the tile called `name` is to the keys: what it does,
/// `on` being whether it's a favourite.
pub fn star_words(on: bool, name: Option<String>) -> String {
    let does = backcord_iced_kit::i18n::tr(if on {
        "Remove from Favorites"
    } else {
        "Add to Favorites"
    });
    match name {
        Some(name) => format!("{does}, {name}"),
        None => does.to_owned(),
    }
}

/// A favourite's star, `side` across with its `glyph` in it, on the
/// panel's ground: gold while it's a favourite. Tab comes to it where `said`
/// names it, which the tile the arrows chose does: one for each favourite
/// would put them all in the way.
pub fn star<'a>(
    look: crate::look::Look<'_>,
    on: bool,
    side: f32,
    glyph: u32,
    said: Option<String>,
    message: Message,
) -> Element<'a, Message> {
    let theme = look.theme;
    let (icon, tint) = if on {
        (
            Icon::StarFilled,
            crate::style::seen(theme, crate::style::CROWN),
        )
    } else {
        (Icon::Star, theme.text)
    };
    let panel = theme.panel;
    let star = button(container(look.glyph(icon, glyph, tint)).center(side))
        .padding(0)
        .width(side)
        .height(side)
        .on_press(message.clone())
        .style(move |_, _| button::Style {
            background: Some(panel.into()),
            border: crate::style::round(side / 6.0),
            ..Default::default()
        });
    match said {
        Some(said) => key_button(said, theme.text, side / 6.0, Some(message), star),
        None => star.into(),
    }
}

/// Places tiles in the shortest of its columns, leftmost on ties, as
/// Discord's GIF picker does: columns about 200 px wide, 12 px apart and
/// from the edges, at most eight.
pub struct Masonry {
    columns: Vec<f32>,
    pub width: f32,
}

impl Masonry {
    pub const GUTTER: f32 = 12.0;
    const DESIRED: f32 = 200.0;
    const MOST: f32 = 8.0;

    /// The columns of a grid `width` wide, less its gutters at the sides.
    pub fn new(width: f32) -> Self {
        let count = (width / Self::DESIRED).floor().clamp(1.0, Self::MOST);
        Self {
            columns: vec![Self::GUTTER; count as usize],
            width: (width - Self::GUTTER * (count - 1.0)) / count,
        }
    }

    /// Where a tile `height` tall goes: its left and top.
    pub fn place(&mut self, height: f32) -> (f32, f32) {
        let (column, top) = self
            .columns
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(column, top)| (column, *top))
            .unwrap_or((0, Self::GUTTER));
        self.columns[column] = top + height + Self::GUTTER;
        (
            Self::GUTTER + column as f32 * (self.width + Self::GUTTER),
            top,
        )
    }

    pub fn bottom(&self) -> f32 {
        self.columns.iter().copied().fold(0.0, f32::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masonry_fills_the_shortest_column_first() {
        let mut masonry = Masonry::new(474.0);
        assert_eq!(masonry.columns.len(), 2);
        assert_eq!(masonry.width, 231.0);
        assert_eq!(masonry.place(100.0), (12.0, 12.0));
        assert_eq!(masonry.place(300.0), (255.0, 12.0));
        // The left column is shorter, so it takes the next two.
        assert_eq!(masonry.place(50.0), (12.0, 124.0));
        assert_eq!(masonry.place(50.0), (12.0, 186.0));
        assert_eq!(masonry.bottom(), 324.0);
        assert_eq!(Masonry::new(2400.0).columns.len(), 8);
    }

    fn grid(tiles: &[(f32, f32, f32, f32)]) -> Grid<bool> {
        let mut grid = Grid::default();
        for (x, y, width, height) in tiles {
            let at = Rectangle::new(iced::Point::new(*x, *y), Size::new(*width, *height));
            // A heading is a tile the arrows pass over.
            grid.place(at, *height > 28.0);
        }
        grid
    }

    #[test]
    fn the_arrows_go_among_the_tiles_and_over_the_headings() {
        // A heading, three cells and one, a heading, two cells.
        let cells = grid(&[
            (0.0, 0.0, 168.0, 28.0),
            (0.0, 28.0, 56.0, 56.0),
            (56.0, 28.0, 56.0, 56.0),
            (112.0, 28.0, 56.0, 56.0),
            (0.0, 84.0, 56.0, 56.0),
            (0.0, 140.0, 168.0, 28.0),
            (0.0, 168.0, 56.0, 56.0),
            (56.0, 168.0, 56.0, 56.0),
        ]);
        let scroll = Scroll::default();
        let step = |from, way| cells.step(from, way, scroll, false, |cell| *cell);
        assert_eq!(step(None, Way::Down), Some(1), "over the heading");
        assert_eq!(step(None, Way::Up), None);
        assert_eq!(step(Some(1), Way::Right), Some(2));
        assert_eq!(step(Some(3), Way::Right), Some(4), "on to the next row");
        assert_eq!(step(Some(4), Way::Left), Some(3), "and back");
        assert_eq!(step(Some(3), Way::Down), Some(4), "a short row's nearest");
        assert_eq!(step(Some(4), Way::Down), Some(6), "the next section's");
        assert_eq!(step(Some(7), Way::Down), None);
        assert_eq!(step(Some(2), Way::Up), None, "out of the grid");
        // What's shown whole stays; one below comes up to show.
        let short = Scroll {
            top: 0.0,
            height: 100.0,
        };
        assert_eq!(cells.reveal(1, short), None);
        assert_eq!(cells.reveal(6, short), Some(132.0));
        assert_eq!(
            cells.reveal(
                1,
                Scroll {
                    top: 132.0,
                    ..short
                }
            ),
            Some(0.0),
            "with its heading"
        );
    }

    #[test]
    fn a_tile_is_found_again_in_its_own_section() {
        // The same name in two sections, as a favourite's is.
        let mut names: Grid<&str> = Grid::default();
        for (top, name) in [(0.0, "joy"), (56.0, "wave"), (112.0, "joy")] {
            let at = Rectangle::new(iced::Point::new(0.0, top), Size::new(56.0, 56.0));
            names.place(at, name);
        }
        for (key, top, end) in [("favorites", 0.0, 56.0), ("people", 56.0, 168.0)] {
            names.sections.push(Section {
                top,
                end,
                mark: (),
                name: key.into(),
                key: key.into(),
                folded: false,
            });
        }
        assert_eq!(names.section_of(0), Some(0));
        assert_eq!(names.section_of(2), Some(1));
        let known = names.known(2, "joy".into());
        assert_eq!(names.again(&known, |name| *name == known.1), Some(2));
        let gone = names.known(1, "smile".into());
        assert_eq!(names.again(&gone, |name| *name == gone.1), None);
    }

    #[test]
    fn the_arrows_keep_to_a_column_of_gifs() {
        let gifs = grid(&[
            (12.0, 12.0, 231.0, 100.0),
            (255.0, 12.0, 231.0, 300.0),
            (12.0, 124.0, 231.0, 50.0),
            (12.0, 186.0, 231.0, 50.0),
            (255.0, 324.0, 231.0, 50.0),
        ]);
        let step = |from, way| gifs.step(from, way, Scroll::default(), true, |gif| *gif);
        assert_eq!(step(Some(1), Way::Down), Some(4));
        assert_eq!(step(Some(0), Way::Down), Some(2));
        assert_eq!(step(Some(2), Way::Right), Some(1), "the one level with it");
        assert_eq!(step(Some(4), Way::Up), Some(1));
    }
}
